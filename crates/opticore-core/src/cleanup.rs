//! Cleanup of temporary files and caches.
//!
//! Deletion is irreversible, so it is defensive (the app runs elevated):
//! * roots come from Known Folders, never from `%TEMP%`/`%TMP%`, and each
//!   root must end in the expected folder name;
//! * symbolic links and junctions are never followed or deleted;
//! * only files untouched for [`MIN_AGE`] are removed from temp folders, so
//!   running installers are not disturbed;
//! * the user sees the total before anything is deleted, and only the files
//!   in that scan are deleted, each re-checked first;
//! * files in use are skipped silently and counted.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// Files modified more recently than this are left alone.
pub const MIN_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupTarget {
    /// `%LOCALAPPDATA%\Temp`
    UserTemp,
    /// `C:\Windows\Temp`
    WindowsTemp,
    /// `thumbcache_*.db` in `%LOCALAPPDATA%\Microsoft\Windows\Explorer`
    ThumbnailCache,
    /// Windows Error Reporting archives and queue under `%ProgramData%`.
    ErrorReports,
    /// The Recycle Bin (emptied through the Shell API, not file by file).
    RecycleBin,
    /// Disk caches of Chromium browsers (Chrome, Edge, Brave) and Firefox.
    /// Only caches: cookies, history, passwords and settings are never
    /// touched. A browser that is open is skipped.
    BrowserCache,
    /// DirectX and GPU driver shader caches (rebuilt by games and drivers).
    ShaderCache,
}

impl CleanupTarget {
    pub const ALL: [CleanupTarget; 7] = [
        CleanupTarget::UserTemp,
        CleanupTarget::WindowsTemp,
        CleanupTarget::ThumbnailCache,
        CleanupTarget::ErrorReports,
        CleanupTarget::BrowserCache,
        CleanupTarget::ShaderCache,
        CleanupTarget::RecycleBin,
    ];

    /// Selected by default when it has something to delete. Shader caches
    /// are not: games stutter briefly while they are rebuilt.
    pub fn preselected(self) -> bool {
        self != CleanupTarget::ShaderCache
    }

    pub fn name_key(self) -> &'static str {
        match self {
            CleanupTarget::UserTemp => "cleanup.user_temp",
            CleanupTarget::WindowsTemp => "cleanup.windows_temp",
            CleanupTarget::ThumbnailCache => "cleanup.thumbnails",
            CleanupTarget::ErrorReports => "cleanup.error_reports",
            CleanupTarget::RecycleBin => "cleanup.recycle_bin",
            CleanupTarget::BrowserCache => "cleanup.browser_cache",
            CleanupTarget::ShaderCache => "cleanup.shader_cache",
        }
    }

    pub fn description_key(self) -> &'static str {
        match self {
            CleanupTarget::UserTemp => "cleanup.user_temp.desc",
            CleanupTarget::WindowsTemp => "cleanup.windows_temp.desc",
            CleanupTarget::ThumbnailCache => "cleanup.thumbnails.desc",
            CleanupTarget::ErrorReports => "cleanup.error_reports.desc",
            CleanupTarget::RecycleBin => "cleanup.recycle_bin.desc",
            CleanupTarget::BrowserCache => "cleanup.browser_cache.desc",
            CleanupTarget::ShaderCache => "cleanup.shader_cache.desc",
        }
    }

    /// The folder name each root of this target must end with.
    fn expected_leaf(self) -> &'static [&'static str] {
        match self {
            CleanupTarget::UserTemp | CleanupTarget::WindowsTemp => &["temp"],
            CleanupTarget::ThumbnailCache => &["explorer"],
            CleanupTarget::ErrorReports => &["reportarchive", "reportqueue"],
            CleanupTarget::RecycleBin => &[],
            CleanupTarget::BrowserCache => &["cache", "code cache", "gpucache", "cache2"],
            CleanupTarget::ShaderCache => {
                &["d3dscache", "dxcache", "glcache", "vkcache", "shadercache"]
            }
        }
    }

    /// Thumbnail cache: only `thumbcache_*.db` directly in the folder.
    fn recursive(self) -> bool {
        self != CleanupTarget::ThumbnailCache
    }

    fn min_age(self) -> Duration {
        match self {
            // Explorer recreates the cache; age does not matter (files in
            // use are skipped anyway).
            CleanupTarget::ThumbnailCache
            | CleanupTarget::BrowserCache
            | CleanupTarget::ShaderCache => Duration::ZERO,
            _ => MIN_AGE,
        }
    }

    fn accepts(self, file_name: &str) -> bool {
        match self {
            CleanupTarget::ThumbnailCache => {
                let n = file_name.to_lowercase();
                n.starts_with("thumbcache_") && n.ends_with(".db")
            }
            _ => true,
        }
    }
}

/// Root folders per target.
#[derive(Debug, Clone, Default)]
pub struct CleanupRoots {
    pub user_temp: Option<PathBuf>,
    pub windows_temp: Option<PathBuf>,
    pub thumbnails: Option<PathBuf>,
    pub error_reports: Vec<PathBuf>,
    /// Drive roots whose Recycle Bin is included; empty disables the target
    /// (e.g. when running as another administrator: the Shell API only
    /// empties the process user's bins).
    pub recycle_bin_drives: Vec<String>,
    /// Browser cache folders with the browser's program name.
    pub browser_caches: Vec<(PathBuf, &'static str)>,
    pub shader_caches: Vec<PathBuf>,
}

/// Chromium browsers: (User Data folder under %LOCALAPPDATA%, program).
const CHROMIUM: &[(&[&str], &str)] = &[
    (&["Google", "Chrome", "User Data"], "chrome.exe"),
    (&["Microsoft", "Edge", "User Data"], "msedge.exe"),
    (
        &["BraveSoftware", "Brave-Browser", "User Data"],
        "brave.exe",
    ),
];

/// Cache folders inside one browser profile.
const CHROMIUM_CACHES: &[&str] = &["Cache", "Code Cache", "GPUCache"];

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .filter(|e| {
                    std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir() && !is_link(&m))
                })
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

fn browser_caches(local: &Path) -> Vec<(PathBuf, &'static str)> {
    let mut out = Vec::new();
    for (parts, exe) in CHROMIUM {
        let data = parts.iter().fold(local.to_path_buf(), |p, s| p.join(s));
        for profile in subdirs(&data) {
            let name = profile
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if name == "default" || name.starts_with("profile ") || name == "guest profile" {
                for c in CHROMIUM_CACHES {
                    out.push((profile.join(c), *exe));
                }
            }
        }
    }
    let ff = local.join("Mozilla").join("Firefox").join("Profiles");
    for profile in subdirs(&ff) {
        out.push((profile.join("cache2"), "firefox.exe"));
    }
    out
}

fn shader_caches(local: &Path) -> Vec<PathBuf> {
    vec![
        local.join("D3DSCache"),
        local.join("NVIDIA").join("DXCache"),
        local.join("NVIDIA").join("GLCache"),
        local.join("AMD").join("DxCache"),
        local.join("AMD").join("GLCache"),
        local.join("AMD").join("VkCache"),
        local.join("Intel").join("ShaderCache"),
    ]
}

impl CleanupRoots {
    pub fn detect() -> Self {
        use crate::sys::known_folders::{KnownFolder, get};
        let local = get(KnownFolder::LocalAppData).ok();
        let program_data = get(KnownFolder::ProgramData).ok();
        Self {
            user_temp: local.as_ref().map(|l| l.join("Temp")),
            windows_temp: get(KnownFolder::Windows).ok().map(|w| w.join("Temp")),
            thumbnails: local
                .as_ref()
                .map(|l| l.join("Microsoft").join("Windows").join("Explorer")),
            browser_caches: local.as_deref().map(browser_caches).unwrap_or_default(),
            shader_caches: local.as_deref().map(shader_caches).unwrap_or_default(),
            error_reports: program_data
                .map(|p| {
                    let wer = p.join("Microsoft").join("Windows").join("WER");
                    vec![wer.join("ReportArchive"), wer.join("ReportQueue")]
                })
                .unwrap_or_default(),
            recycle_bin_drives: crate::sys::shell::fixed_drive_roots(),
        }
    }

    pub fn for_target(&self, t: CleanupTarget) -> Vec<PathBuf> {
        match t {
            CleanupTarget::UserTemp => self.user_temp.iter().cloned().collect(),
            CleanupTarget::WindowsTemp => self.windows_temp.iter().cloned().collect(),
            CleanupTarget::ThumbnailCache => self.thumbnails.iter().cloned().collect(),
            CleanupTarget::ErrorReports => self.error_reports.clone(),
            CleanupTarget::RecycleBin => Vec::new(),
            CleanupTarget::BrowserCache => {
                self.browser_caches.iter().map(|(p, _)| p.clone()).collect()
            }
            CleanupTarget::ShaderCache => self.shader_caches.clone(),
        }
    }

    /// Program that must be closed before `root` is cleaned, if any.
    fn owner_of(&self, root: &Path) -> Option<&'static str> {
        self.browser_caches
            .iter()
            .find(|(p, _)| p == root)
            .map(|(_, exe)| *exe)
    }
}

/// Lower-case names of running programs.
fn running_programs() -> std::collections::HashSet<String> {
    let mut s = match sysinfo::System::new().ok() {
        Some(s) => s,
        None => return Default::default(),
    };
    s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    s.processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_lowercase())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanItem {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, Default)]
pub struct TargetScan {
    pub target: Option<CleanupTarget>,
    pub roots: Vec<PathBuf>,
    pub files: Vec<ScanItem>,
    pub total_bytes: u64,
    /// Too recent to delete.
    pub skipped_recent: usize,
    /// Links/junctions that were not followed.
    pub skipped_links: usize,
    /// Roots that were rejected or unreadable (with the reason).
    pub problems: Vec<String>,
    /// Programs that were open, so their caches were skipped.
    pub skipped_open: Vec<String>,
    /// Number of items (files, or Recycle Bin entries).
    pub item_count: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CleanupResult {
    pub deleted_files: usize,
    pub deleted_bytes: u64,
    /// In use or access denied.
    pub skipped_locked: usize,
    /// Changed or replaced since the scan.
    pub skipped_changed: usize,
    pub removed_dirs: usize,
}

impl CleanupResult {
    pub fn add(&mut self, o: &CleanupResult) {
        self.deleted_files += o.deleted_files;
        self.deleted_bytes += o.deleted_bytes;
        self.skipped_locked += o.skipped_locked;
        self.skipped_changed += o.skipped_changed;
        self.removed_dirs += o.removed_dirs;
    }
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Checks that a root is safe to clean: absolute, deep enough, ends with the
/// expected folder name, exists, and is not itself a link.
pub fn validate_root(target: CleanupTarget, root: &Path) -> Result<(), String> {
    if !root.is_absolute() || root.components().count() < 3 {
        return Err(format!("{}: not an expected location", root.display()));
    }
    let leaf = root
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !target.expected_leaf().contains(&leaf.as_str()) {
        return Err(format!("{}: unexpected folder name", root.display()));
    }
    let meta = std::fs::symlink_metadata(root).map_err(|e| format!("{}: {e}", root.display()))?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(format!("{}: is a link or not a folder", root.display()));
    }
    Ok(())
}

/// Lists what would be deleted. Read-only.
pub fn scan(target: CleanupTarget, roots: &CleanupRoots, now: SystemTime) -> TargetScan {
    let mut out = TargetScan {
        target: Some(target),
        roots: roots.for_target(target),
        ..Default::default()
    };
    if target == CleanupTarget::RecycleBin {
        if let Some((bytes, items)) = crate::sys::shell::recycle_bin_info(&roots.recycle_bin_drives)
        {
            out.total_bytes = bytes;
            out.item_count = items;
        }
        tracing::info!(
            bytes = out.total_bytes,
            items = out.item_count,
            "recycle bin scan"
        );
        return out;
    }
    let running = if target == CleanupTarget::BrowserCache {
        running_programs()
    } else {
        Default::default()
    };
    for root in out.roots.clone() {
        if !root.exists() {
            continue;
        }
        if let Some(exe) = roots.owner_of(&root)
            && running.contains(exe)
        {
            if !out.skipped_open.iter().any(|e| e == exe) {
                out.skipped_open.push(exe.to_owned());
            }
            continue;
        }
        if let Err(e) = validate_root(target, &root) {
            tracing::warn!(?target, error = %e, "cleanup root rejected");
            out.problems.push(e);
            continue;
        }
        walk(target, &root, now, &mut out);
    }
    out.total_bytes = out.files.iter().map(|f| f.size).sum();
    out.item_count = out.files.len() as u64;
    tracing::info!(
        ?target,
        files = out.files.len(),
        bytes = out.total_bytes,
        "cleanup scan"
    );
    out
}

fn walk(target: CleanupTarget, dir: &Path, now: SystemTime, out: &mut TargetScan) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&meta) {
            out.skipped_links += 1;
            continue;
        }
        if meta.is_dir() {
            if target.recursive() {
                walk(target, &path, now, out);
            }
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !meta.is_file() || !target.accepts(&name) {
            continue;
        }
        let modified = meta.modified().ok();
        let age = modified
            .and_then(|m| now.duration_since(m).ok())
            .unwrap_or(Duration::ZERO);
        if age < target.min_age() {
            out.skipped_recent += 1;
            continue;
        }
        out.files.push(ScanItem {
            path,
            size: meta.len(),
            modified,
        });
    }
}

/// Deletes the files found by `scan` (re-checking each one), then removes
/// folders left empty inside the roots. Never deletes a root itself.
pub fn clean(scan: &TargetScan) -> CleanupResult {
    let mut r = CleanupResult::default();
    if scan.target == Some(CleanupTarget::RecycleBin) {
        if scan.item_count == 0 {
            return r;
        }
        match crate::sys::shell::empty_recycle_bin() {
            Ok(()) => {
                r.deleted_files = usize::try_from(scan.item_count).unwrap_or(usize::MAX);
                r.deleted_bytes = scan.total_bytes;
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot empty recycle bin");
                r.skipped_locked = usize::try_from(scan.item_count).unwrap_or(usize::MAX);
            }
        }
        tracing::info!(?r, "recycle bin emptied");
        return r;
    }
    for item in &scan.files {
        let Ok(meta) = std::fs::symlink_metadata(&item.path) else {
            // Already gone.
            continue;
        };
        if is_link(&meta) || !meta.is_file() || meta.modified().ok() != item.modified {
            r.skipped_changed += 1;
            continue;
        }
        match remove_file(&item.path, &meta) {
            Ok(()) => {
                r.deleted_files += 1;
                r.deleted_bytes += item.size;
                tracing::debug!(path = %item.path.display(), "deleted");
            }
            Err(e) => {
                r.skipped_locked += 1;
                tracing::debug!(path = %item.path.display(), error = %e, "skipped (in use?)");
            }
        }
    }
    if scan.target.is_some_and(CleanupTarget::recursive) {
        for root in &scan.roots {
            if let Some(t) = scan.target
                && validate_root(t, root).is_ok()
            {
                r.removed_dirs += remove_empty_dirs(root, true);
            }
        }
    }
    tracing::info!(target = ?scan.target, ?r, "cleanup done");
    r
}

fn remove_file(path: &Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                && meta.permissions().readonly() =>
        {
            let mut p = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            std::fs::set_permissions(path, p)?;
            std::fs::remove_file(path)
        }
        other => other,
    }
}

/// Removes empty sub-folders bottom-up; returns how many were removed.
fn remove_empty_dirs(dir: &Path, is_root: bool) -> usize {
    let mut removed = 0;
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if let Ok(meta) = std::fs::symlink_metadata(&path)
                && meta.is_dir()
                && !is_link(&meta)
            {
                removed += remove_empty_dirs(&path, false);
            }
        }
    }
    // remove_dir only succeeds on an empty folder.
    if !is_root && std::fs::remove_dir(dir).is_ok() {
        removed += 1;
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("opticore-cleanup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn file(path: &Path, bytes: usize, age: Duration) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - age).unwrap();
    }

    const OLD: Duration = Duration::from_secs(3 * 24 * 3600);

    #[test]
    fn browser_cache_only_touches_caches() {
        let b = base("browser");
        let local = b.join("Local");
        let profile = local
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default");
        file(
            &profile.join("Cache").join("Cache_Data").join("data_1"),
            300,
            Duration::ZERO,
        );
        file(&profile.join("GPUCache").join("data_0"), 20, Duration::ZERO);
        file(&profile.join("Cookies"), 5, OLD);
        file(&profile.join("History"), 7, OLD);
        let ff = local
            .join("Mozilla")
            .join("Firefox")
            .join("Profiles")
            .join("abc.default");
        file(
            &ff.join("cache2").join("entries").join("X"),
            40,
            Duration::ZERO,
        );
        file(&ff.join("places.sqlite"), 9, OLD);
        let roots = CleanupRoots {
            browser_caches: browser_caches(&local),
            ..Default::default()
        };
        let s = scan(CleanupTarget::BrowserCache, &roots, SystemTime::now());
        assert_eq!(s.total_bytes, 360);
        clean(&s);
        assert!(profile.join("Cookies").exists());
        assert!(profile.join("History").exists());
        assert!(ff.join("places.sqlite").exists());
        assert!(
            !profile
                .join("Cache")
                .join("Cache_Data")
                .join("data_1")
                .exists()
        );
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn temp_scan_and_clean() {
        let b = base("temp");
        let temp = b.join("Local").join("Temp");
        file(&temp.join("old.tmp"), 100, OLD);
        file(&temp.join("sub").join("deep").join("old2.log"), 50, OLD);
        file(&temp.join("fresh.tmp"), 10, Duration::from_secs(60));
        let roots = CleanupRoots {
            user_temp: Some(temp.clone()),
            ..Default::default()
        };
        let s = scan(CleanupTarget::UserTemp, &roots, SystemTime::now());
        assert_eq!(s.files.len(), 2);
        assert_eq!(s.total_bytes, 150);
        assert_eq!(s.skipped_recent, 1);

        let r = clean(&s);
        assert_eq!(r.deleted_files, 2);
        assert_eq!(r.deleted_bytes, 150);
        assert_eq!(r.removed_dirs, 2);
        assert!(temp.join("fresh.tmp").exists());
        assert!(temp.exists(), "root must survive");
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn files_changed_after_scan_are_kept() {
        let b = base("changed");
        let temp = b.join("Local").join("Temp");
        file(&temp.join("a.tmp"), 10, OLD);
        let roots = CleanupRoots {
            user_temp: Some(temp.clone()),
            ..Default::default()
        };
        let s = scan(CleanupTarget::UserTemp, &roots, SystemTime::now());
        file(&temp.join("a.tmp"), 20, Duration::from_secs(1));
        let r = clean(&s);
        assert_eq!(r.deleted_files, 0);
        assert_eq!(r.skipped_changed, 1);
        assert!(temp.join("a.tmp").exists());
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        let b = base("links");
        let temp = b.join("Local").join("Temp");
        let precious = b.join("precious");
        file(&precious.join("keep.txt"), 10, OLD);
        std::fs::create_dir_all(&temp).unwrap();
        std::os::unix::fs::symlink(&precious, temp.join("link")).unwrap();
        std::os::unix::fs::symlink(precious.join("keep.txt"), temp.join("filelink")).unwrap();
        let roots = CleanupRoots {
            user_temp: Some(temp.clone()),
            ..Default::default()
        };
        let s = scan(CleanupTarget::UserTemp, &roots, SystemTime::now());
        assert!(s.files.is_empty());
        assert_eq!(s.skipped_links, 2);
        clean(&s);
        assert!(precious.join("keep.txt").exists());

        // A root that is itself a link is rejected.
        let link_root = b.join("x").join("Temp");
        std::fs::create_dir_all(link_root.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&precious, &link_root).unwrap();
        let roots = CleanupRoots {
            user_temp: Some(link_root),
            ..Default::default()
        };
        let s = scan(CleanupTarget::UserTemp, &roots, SystemTime::now());
        assert!(s.files.is_empty());
        assert_eq!(s.problems.len(), 1);
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn unexpected_roots_are_rejected() {
        let b = base("roots");
        let sys = b.join("Windows").join("System32");
        file(&sys.join("kernel.dll"), 10, OLD);
        let roots = CleanupRoots {
            windows_temp: Some(sys.clone()),
            ..Default::default()
        };
        let s = scan(CleanupTarget::WindowsTemp, &roots, SystemTime::now());
        assert!(s.files.is_empty());
        assert_eq!(s.problems.len(), 1);
        assert!(validate_root(CleanupTarget::UserTemp, Path::new("/Temp")).is_err());
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn thumbnail_cache_only_matching_files_not_recursive() {
        let b = base("thumbs");
        let ex = b.join("Windows").join("Explorer");
        file(&ex.join("thumbcache_256.db"), 30, Duration::from_secs(5));
        file(&ex.join("iconcache_16.db"), 30, OLD);
        file(&ex.join("sub").join("thumbcache_1.db"), 30, OLD);
        let roots = CleanupRoots {
            thumbnails: Some(ex.clone()),
            ..Default::default()
        };
        let s = scan(CleanupTarget::ThumbnailCache, &roots, SystemTime::now());
        assert_eq!(s.files.len(), 1);
        let r = clean(&s);
        assert_eq!(r.deleted_files, 1);
        assert_eq!(r.removed_dirs, 0);
        assert!(ex.join("sub").exists());
        std::fs::remove_dir_all(&b).unwrap();
    }
}
