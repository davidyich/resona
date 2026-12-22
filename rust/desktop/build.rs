use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn component(text: &str) -> u16 {
    let number: u16 = text.parse().expect("Invalid bundle version component");
    assert_eq!(number.to_string(), text, "Noncanonical version component");
    number
}

fn main() {
    // Cached build scripts can move between checkouts. Resolve the current
    // manifest at execution time. The cross-check uses an absolute build.rs.
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = Path::new(file!())
        .parent()
        .filter(|p| p.is_absolute())
        .unwrap_or(&manifest)
        .join("../..");
    let package = root.join("package.json");
    println!("cargo:rerun-if-changed={}", package.display());
    println!("cargo:rerun-if-changed=build.rs");
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&package).expect("Missing package.json"))
            .expect("Invalid package.json");
    let test = env::var_os("CARGO_FEATURE_TEST_CHANNEL").is_some();
    let (version, base, iteration) = if test {
        let version = env!("CARGO_PKG_VERSION");
        let (base, iteration) = version
            .split_once("-beta.")
            .expect("Expected Test version X.Y.Z-beta.N");
        let iteration = component(iteration);
        assert!(iteration > 0, "Test builds start at beta.1");
        (version, base, iteration)
    } else {
        let version = json["version"].as_str().expect("Missing stable version");
        (version, version, 0)
    };
    let parts: Vec<_> = base.split('.').map(component).collect();
    assert_eq!(parts.len(), 3, "Expected stable version X.Y.Z");
    println!("cargo:rustc-env=RESONA_VERSION={version}");
    let source = root.join(format!("releases/v{version}.md"));
    println!("cargo:rerun-if-changed={}", source.display());
    let notes = match fs::read_to_string(&source) {
        Ok(notes) => notes,
        // A public source draft intentionally has no private beta notes.
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && env::var("PROFILE").as_deref() == Ok("debug") =>
        {
            String::new()
        }
        Err(e) => panic!("Missing release notes for {version}: {e}"),
    };
    if env::var("PROFILE").as_deref() != Ok("debug") || !notes.is_empty() {
        let normalized = notes.replace("\r\n", "\n");
        let (english, russian) = normalized
            .trim_start()
            .strip_prefix("## English\n")
            .and_then(|s| s.split_once("\n## Русский\n"))
            .expect("Expected English then Russian release notes");
        for section in [english, russian] {
            assert!(
                !section
                    .lines()
                    .any(|line| matches!(line, "## English" | "## Русский")),
                "Expected English then Russian release notes"
            );
            assert!(
                section.lines().any(|line| line
                    .strip_prefix("- ")
                    .is_some_and(|s| !s.trim().is_empty())),
                "Missing release notes for {version}"
            );
        }
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(output.join("release.md"), notes).expect("Could not embed release notes");
    let numbers = format!("{},{},{},{}", parts[0], parts[1], parts[2], iteration);
    #[cfg(windows)]
    resources(test, version, &numbers);
    #[cfg(not(windows))]
    let _ = numbers;
}

#[cfg(windows)]
fn resources(test: bool, version: &str, numbers: &str) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let (name, file) = if test {
        ("Resona Test", "icon-gpui.ico")
    } else {
        ("Resona", "icon.ico")
    };
    let icon = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../dist")
        .join(file);
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = if icon.exists() {
        format!(
            "1 ICON \"{}\"",
            icon.display().to_string().replace('\\', "/")
        )
    } else {
        String::new()
    };
    let resource = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("resona.rc");
    fs::write(
        &resource,
        format!(
            r#"#pragma code_page(65001)
{icon}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "ProductName", "{name}\0"
   VALUE "ProductVersion", "{version}\0"
   VALUE "FileDescription", "{name}\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "InternalName", "resona\0"
   VALUE "OriginalFilename", "resona.exe\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    embed_resource::compile_for(resource, ["resona"], embed_resource::NONE)
        .manifest_required()
        .expect("Windows SDK resource compiler");
}
