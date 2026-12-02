use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    compile_ui()?;
    embed_windows_resources()?;
    Ok(())
}

fn compile_ui() -> Result<(), Box<dyn Error>> {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config)?;
    Ok(())
}

/// Embeds the application manifest (requireAdministrator, DPI awareness)
/// and version information into the Windows executable.
fn embed_windows_resources() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=res/opticore.manifest");
    println!("cargo:rerun-if-changed=res/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);
    let manifest = manifest_dir.join("res").join("opticore.manifest");
    let icon = manifest_dir.join("res").join("icon.ico");

    // The .rc file is generated so the product name comes from the single
    // APP_NAME constant in opticore-core and the version from Cargo.toml.
    let version = std::env::var("CARGO_PKG_VERSION")?;
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0))
        .chain(std::iter::repeat(0));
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
      VALUE "FileDescription", "{name}"
      VALUE "ProductName", "{name}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "pwr-opticore.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        manifest = manifest.display().to_string().replace('\\', "/"),
        icon = icon.display().to_string().replace('\\', "/"),
    );
    let rc_path = out_dir.join("opticore.rc");
    std::fs::write(&rc_path, rc)?;

    // The manifest carries requireAdministrator: never ship without it.
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .map_err(|e| format!("failed to embed Windows resources: {e}"))?;
    Ok(())
}
