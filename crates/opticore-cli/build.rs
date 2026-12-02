use std::error::Error;
use std::path::PathBuf;

/// Embeds the asInvoker manifest, the icon and version information.
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=res/cli.manifest");
    println!("cargo:rerun-if-changed=../opticore-app/res/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    let fwd = |p: PathBuf| p.display().to_string().replace('\\', "/");
    let manifest = fwd(dir.join("res").join("cli.manifest"));
    let icon = fwd(dir
        .join("..")
        .join("opticore-app")
        .join("res")
        .join("icon.ico"));
    let version = std::env::var("CARGO_PKG_VERSION")?;
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let name = opticore_core::APP_NAME;
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "{name} (command line)"
      VALUE "ProductName", "{name}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "pwr-opticore-cli.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let rc_path = out.join("cli.rc");
    std::fs::write(&rc_path, rc)?;
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .map_err(|e| format!("failed to embed Windows resources: {e}"))?;
    Ok(())
}
