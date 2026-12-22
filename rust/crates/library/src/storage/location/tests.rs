use super::*;
use crate::Entry;
use std::io::{Error as IoError, ErrorKind};
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::tempdir;

#[test]
fn interrupted_copy_keeps_source_and_releases_destination_for_retry() -> Result<()> {
    let temp = tempdir()?;
    let profile = temp.path().join("profile");
    let app = temp.path().join("app");
    let selected = temp.path().join("selected");
    for path in [&profile, &app, &selected] {
        fs::create_dir(path)?;
    }
    let root = profile.join("vault");
    let mut lib = Library::open_exclusive(&root, || Library::open_writable(&root))?;
    lib.remember_location(&profile)?;
    let mut recording = Entry::new("meeting", "Temporary");
    recording.status = "ready".into();
    let id = recording.id.clone();
    lib.put(recording)?;
    let audio = vec![42; 192 * 1024];
    let name = "mic-000001.flac";
    lib.write_audio(&id, name, &audio)?;
    fs::write(root.join("foreign"), b"unrelated")?;
    fs::write(selected.join("foreign"), b"unrelated")?;
    let pointer = fs::read(profile.join(POINTER))?;
    let destination = selected.join("Resona");

    // Interrupt a nested file after its parent folder has been created.
    // The test writes a real partial file but never fills the machine's disk.
    let result = lib.relocate_using(&profile, &selected, &app, 4, |input, output| {
        if input.metadata()?.len() == audio.len() as u64 {
            std::io::copy(&mut input.take(65536), output)?;
            return Err(IoError::from(ErrorKind::StorageFull).into());
        }
        copy_digest(input, output)
    });
    assert!(matches!(result,Err(Error::Io(e)) if e.kind()==ErrorKind::StorageFull));
    assert_eq!(lib.root(), root);
    assert_eq!(fs::read(profile.join(POINTER))?, pointer);
    assert_eq!(lib.read_audio(&id, name)?, audio);
    assert!(!destination.exists());

    // A replacement may have the original size, bytes and timestamp. The
    // physical identity must still change and prevent committing the pointer.
    let path = root.join(&id).join(name);
    let replaced = AtomicBool::new(false);
    let modified = path.metadata()?.modified()?;
    let result = lib.relocate_using(&profile, &selected, &app, 1, |input, output| {
        let hash = copy_digest(input, output)?;
        // Windows holds a read handle during the transfer itself. Replace
        // this file while the next file is in progress, before verification.
        if input.metadata()?.len() == 36 {
            let mut other = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            other.write_all(&audio)?;
            other.as_file().set_modified(modified)?;
            other.persist(&path).map_err(|e| e.error)?;
            replaced.store(true, Ordering::Relaxed);
        }
        Ok(hash)
    });
    assert!(
        replaced.load(Ordering::Relaxed) && matches!(result, Err(Error::Changed)),
        "replaced={replaced:?}, result={result:?}"
    );
    assert_eq!(fs::read(profile.join(POINTER))?, pointer);
    assert_eq!(lib.read_audio(&id, name)?, audio);
    assert!(!destination.exists());

    assert!(lib.relocate(&profile, &selected, &app)?);
    assert_eq!(library_location(&profile, None)?, destination);
    assert_eq!(lib.read_audio(&id, name)?, audio);
    assert_eq!(fs::read(root.join("foreign"))?, b"unrelated");
    assert_eq!(fs::read(selected.join("foreign"))?, b"unrelated");
    Ok(())
}
