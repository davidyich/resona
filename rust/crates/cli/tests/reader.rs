use std::process::Command;

#[test]
#[ignore = "runs Git and the original Node reader on synthetic commits"]
fn archive_reader_works_with_legacy_and_encrypted_commits() {
    let dir = tempfile::tempdir().unwrap();
    let result = Command::new("node")
        .args([
            "--import",
            "tsx",
            "tests/reader.mjs",
            env!("CARGO_BIN_EXE_resona-read"),
        ])
        .arg(dir.path())
        .env_remove("RESONA_PASSPHRASE")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
