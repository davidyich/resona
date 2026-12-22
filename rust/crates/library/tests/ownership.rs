use resona_library::{Entry, Error, Library, Result, library_location};
use serde_json::json;
use std::{
    fs,
    path::Path,
    sync::{Arc, Barrier},
};
use tempfile::tempdir;

fn open(root: &Path) -> Result<Library> {
    Library::open_exclusive(root, || Library::open_writable(root))
}

#[test]
fn one_native_writer_and_detached_attachments_hold_until_done() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("vault");
    fs::create_dir(&root)?;
    let start = Arc::new(Barrier::new(8));
    let owners = (0..8)
        .map(|_| {
            let start = start.clone();
            let root = root.clone();
            std::thread::spawn(move || {
                start.wait();
                open(&root)
            })
        })
        .collect::<Vec<_>>();
    let mut winners = vec![];
    for task in owners {
        match task.join().unwrap() {
            Ok(lib) => winners.push(lib),
            Err(Error::InUse) => {}
            Err(e) => return Err(e),
        }
    }
    assert_eq!(winners.len(), 1);
    let mut lib = winners.pop().unwrap();
    let recording = Entry::new("meeting", "Temporary");
    let id = recording.id.clone();
    lib.put(recording)?;
    let attachment = lib.attachment_writer(&id)?;
    let writer = lib.take_writer()?;
    let readonly = Library::open(&root)?;
    assert!(!lib.is_writable() && !readonly.is_writable());
    drop(writer);
    assert!(matches!(open(&root.canonicalize()?), Err(Error::InUse)));
    assert_eq!(readonly.get(&id).unwrap().status, "recording");
    drop(attachment);
    // Read-only snapshots do not retain the writer claim.
    let resumed = open(&root)?;
    assert_eq!(resumed.get(&id).unwrap().status, "pending");
    Ok(())
}

#[test]
fn exclusive_claim_precedes_repair_in_other_process() -> Result<()> {
    const NAME: &str = "RESONA_SYNTHETIC_OWNERSHIP_TEST";
    if let Some(path) = std::env::var_os(NAME) {
        let path = Path::new(&path);
        assert!(path.starts_with(std::env::temp_dir()) && path.is_dir() && path.ends_with("vault"));
        assert!(matches!(
            Library::open_exclusive(path, || panic!("a second writer could run recovery")),
            Err(Error::InUse)
        ));
        return Ok(());
    }
    let dir = tempdir()?;
    let root = dir.path().join("vault");
    let mut owner = open(&root)?;
    let entry = Entry::new("note", "Synthetic");
    let id = entry.id.clone();
    owner.put(entry)?;
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "exclusive_claim_precedes_repair_in_other_process",
            "--nocapture",
        ])
        .env(NAME, &root)
        .output()?;
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    assert_eq!(Library::open(&root)?.get(&id).unwrap().status, "recording");
    drop(owner);
    assert_eq!(open(&root)?.get(&id).unwrap().status, "pending");
    Ok(())
}

#[test]
fn move_holds_source_until_commit_then_hands_off_to_destination() -> Result<()> {
    let dir = tempdir()?;
    let profile = dir.path().join("profile");
    let app = dir.path().join("app");
    let root = dir.path().join("source");
    let target = dir.path().join("target");
    for path in [&app, &profile] {
        fs::create_dir(path)?;
    }
    let mut library = open(&root)?;
    library.remember_location(&profile)?;
    library.update_settings(json!({"uiLanguage":"ru","modelsReviewed":true}))?;
    let destination = open(&target)?;
    assert!(matches!(
        library.relocate(&profile, &target, &app),
        Err(Error::InUse)
    ));
    assert_eq!(library_location(&profile, None)?, root);
    assert!(matches!(open(&root), Err(Error::InUse)));
    drop(destination);
    assert!(library.relocate(&profile, &target, &app)?);
    assert!(matches!(open(&target), Err(Error::InUse)));
    assert!(open(&root)?.is_empty());
    assert_eq!(library_location(&profile, None)?, target);
    drop(library);
    assert_eq!(open(&target)?.settings()["uiLanguage"], "ru");
    Ok(())
}
