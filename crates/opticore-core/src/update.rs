//! Update check against the project's GitHub releases.
//!
//! This is the only network access of the application. It is a single
//! HTTPS GET of the public releases list (no identifiers, no telemetry),
//! made at start-up unless the user turned it off, or from Settings. Nothing
//! is downloaded or installed automatically: the user is shown the new
//! version and decides whether to open the download.

use std::cmp::Ordering;

use serde::Deserialize;

use crate::APP_VERSION;

/// `owner/name` of the GitHub repository releases are published in.
/// Override at build time with `OPTICORE_UPDATE_REPO`.
pub const REPO: &str = match option_env!("OPTICORE_UPDATE_REPO") {
    Some(r) => r,
    None => "BagwelPower/PwR-OptiCore",
};

const API_HOST: &str = "api.github.com";

/// The project's page on GitHub.
pub fn project_url() -> String {
    format!("https://github.com/{REPO}")
}

/// Where problems are reported (GitHub issues).
pub fn issues_url() -> String {
    format!("https://github.com/{REPO}/issues")
}

/// A newer release than the running one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Version without the leading `v`.
    pub version: String,
    /// Release page on github.com.
    pub page_url: String,
    /// Direct link to the installer, if the release has one.
    pub installer_url: Option<String>,
}

/// Checks for a newer release. `Ok(None)`: up to date.
pub fn check() -> Result<Option<UpdateInfo>, String> {
    let path = format!("/repos/{REPO}/releases?per_page=20");
    let agent = format!("PwR-OptiCore/{APP_VERSION}");
    tracing::info!(host = API_HOST, %path, "checking for updates");
    let body = crate::sys::http::get(API_HOST, &path, &agent, "application/vnd.github+json")
        .map_err(|e| e.to_string())?;
    let found = pick(&body, APP_VERSION, REPO)?;
    tracing::info!(?found, "update check finished");
    Ok(found)
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// Picks the newest release above `current` from a GitHub releases list.
/// Pre-releases are only offered to people already running one. Links that
/// do not point into `repo` on github.com are ignored, so a tampered
/// response cannot send the user elsewhere.
pub fn pick(json: &[u8], current: &str, repo: &str) -> Result<Option<UpdateInfo>, String> {
    let current_v = Version::parse(current).ok_or_else(|| format!("bad version {current}"))?;
    let releases: Vec<ApiRelease> =
        serde_json::from_slice(json).map_err(|e| format!("unexpected response: {e}"))?;
    // GitHub treats owner and repository names case-insensitively.
    let page_prefix = format!("https://github.com/{repo}/releases/").to_ascii_lowercase();
    let download_prefix =
        format!("https://github.com/{repo}/releases/download/").to_ascii_lowercase();
    let under = |url: &str, prefix: &str| url.to_ascii_lowercase().starts_with(prefix);

    let best = releases
        .into_iter()
        .filter(|r| !r.draft && (!r.prerelease || current_v.is_pre()))
        .filter(|r| under(&r.html_url, &page_prefix))
        .filter_map(|r| Version::parse(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, _)| *v > current_v)
        .max_by(|a, b| a.0.cmp(&b.0));

    Ok(best.map(|(v, r)| UpdateInfo {
        version: v.to_string(),
        installer_url: r
            .assets
            .iter()
            .find(|a| {
                a.name.to_ascii_lowercase().ends_with("-setup.exe")
                    && under(&a.browser_download_url, &download_prefix)
            })
            .map(|a| a.browser_download_url.clone()),
        page_url: r.html_url,
    }))
}

/// Semantic version (`1.2.3` or `1.2.3-rc.1`, optional leading `v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next().unwrap_or(s); // build metadata is ignored
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let v = [parts.next()??, parts.next()??, parts.next()??];
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            Some(p) if p.is_empty() || p.split('.').any(str::is_empty) => return None,
            Some(p) => p.split('.').map(str::to_owned).collect(),
            None => Vec::new(),
        };
        Some(Self { core: v, pre })
    }

    pub fn is_pre(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.core;
        write!(f, "{a}.{b}.{c}")?;
        if self.is_pre() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // 1.0.0 > 1.0.0-rc.1
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn version_order_follows_semver() {
        let order = [
            "0.9.9",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-beta",
            "1.0.0-rc.1",
            "1.0.0-rc.2",
            "1.0.0-rc.10",
            "1.0.0",
            "1.0.1",
            "1.10.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(v("v1.2.3"), v("1.2.3+build.5"));
        assert_eq!(v("1.0.0-rc.1").to_string(), "1.0.0-rc.1");
        for bad in ["", "1", "1.2", "1.2.3.4", "1.x.3", "1.2.3-", "1.2.3-a..b"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    const REPO: &str = "owner/app";

    fn release(tag: &str, pre: bool, extra: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/owner/app/releases/tag/{tag}",
               "draft":false,"prerelease":{pre},"assets":[
               {{"name":"PwR-OptiCore-{tag}-setup.exe",
                 "browser_download_url":"https://github.com/owner/app/releases/download/{tag}/x-setup.exe"}}]{extra}}}"#
        )
    }

    #[test]
    fn picks_newest_stable_release() {
        let json = format!(
            "[{},{},{}]",
            release("v1.1.0-rc.1", true, ""),
            release("v1.0.1", false, ""),
            release("v1.0.0", false, "")
        );
        let u = pick(json.as_bytes(), "1.0.0", REPO).unwrap().unwrap();
        assert_eq!(u.version, "1.0.1");
        assert_eq!(
            u.installer_url.as_deref(),
            Some("https://github.com/owner/app/releases/download/v1.0.1/x-setup.exe")
        );
        assert!(pick(json.as_bytes(), "1.0.1", REPO).unwrap().is_none());
    }

    #[test]
    fn prereleases_only_for_prerelease_users() {
        let json = format!("[{}]", release("v1.0.0-rc.2", true, ""));
        assert!(pick(json.as_bytes(), "0.9.0", REPO).unwrap().is_none());
        let u = pick(json.as_bytes(), "1.0.0-rc.1", REPO).unwrap().unwrap();
        assert_eq!(u.version, "1.0.0-rc.2");
        // Owner/name case does not matter.
        assert!(
            pick(json.as_bytes(), "1.0.0-rc.1", "Owner/App")
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn foreign_links_are_ignored() {
        let evil = r#"[{"tag_name":"v9.0.0","html_url":"https://evil.example/x","assets":[]},
            {"tag_name":"v2.0.0","html_url":"https://github.com/owner/app/releases/tag/v2.0.0",
             "assets":[{"name":"a-setup.exe","browser_download_url":"https://evil.example/a-setup.exe"}]}]"#;
        let u = pick(evil.as_bytes(), "1.0.0", REPO).unwrap().unwrap();
        assert_eq!(u.version, "2.0.0");
        assert_eq!(u.installer_url, None);
    }

    #[test]
    fn drafts_and_garbage_are_skipped() {
        let json = r#"[{"tag_name":"v5.0.0","html_url":"https://github.com/owner/app/releases/tag/v5.0.0","draft":true},
                       {"tag_name":"nightly","html_url":"https://github.com/owner/app/releases/tag/nightly"}]"#;
        assert!(pick(json.as_bytes(), "1.0.0", REPO).unwrap().is_none());
        assert!(pick(b"{not json", "1.0.0", REPO).is_err());
    }
}
