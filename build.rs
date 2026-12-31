use std::path::Path;
use std::{env, fs};

fn main() {
    let config = slint_build::CompilerConfiguration::new().with_edition((1, 19));
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI must compile");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resources("respectacle", "Respectacle");
        embed_resources("respectacle-editor", "Respectacle Editor");
    }
}

/// Gives a program its icon, manifest and version details. Windows shows the description
/// in Task Manager and in the list of startup apps.
fn embed_resources(program: &str, description: &str) {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let part = |name| env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let numbers = [part("MAJOR"), part("MINOR"), part("PATCH"), "0".into()].join(",");
    let files = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("windows").display().to_string();
    let files = files.replace('\\', "/");
    println!("cargo:rerun-if-changed=windows");

    let script = format!(
        r#"1 ICON "{files}/icon.ico"
1 24 "{files}/app.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "{program}.exe"
      VALUE "ProductName", "Respectacle"
      VALUE "ProductVersion", "{version}"
      VALUE "LegalCopyright", "GPL-3.0-only"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let path = Path::new(&env::var("OUT_DIR").unwrap()).join(format!("{program}.rc"));
    fs::write(&path, script).unwrap();
    embed_resource::compile_for(&path, [program], embed_resource::NONE).manifest_required().unwrap();
}
