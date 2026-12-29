use super::*;
use std::{io, sync::atomic::Ordering};

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Vec<ModelSpec>) {
    let root = tempfile::tempdir().unwrap();
    // macOS's system temporary path can itself use the /var symlink. The
    // importer deliberately accepts ordinary directories only.
    let base = root.path().canonicalize().unwrap();
    let source = base.join("Electron/models");
    let target = base.join("Rust/models");
    fs::create_dir_all(&source).unwrap();
    let catalog = CATALOG
        .iter()
        .map(|spec| {
            let body = format!("GGUF synthetic {}", spec.id.as_str());
            fs::write(source.join(&spec.filename), &body).unwrap();
            ModelSpec {
                id: spec.id,
                filename: spec.filename.clone(),
                bytes: body.len() as u64,
                sha256: format!("{:x}", Sha256::digest(body.as_bytes())),
                url: spec.url.clone(),
                append: vec![],
            }
        })
        .collect();
    (root, source, target, catalog)
}

fn names(path: &Path) -> Vec<String> {
    let mut list: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    list.sort();
    list
}

#[test]
fn imports_every_025_weight_without_settings_or_executable_resources() -> Result<()> {
    let (_root, source, target, catalog) = fixture();
    fs::write(source.join("worker.exe"), b"untrusted executable")?;
    fs::write(source.join("unknown.gguf"), b"GGUF unknown")?;
    fs::write(source.join("unfinished.gguf.partial"), b"GGUF partial")?;
    fs::write(source.join(".detached-gigaam4"), b"")?;
    let cuda = source.join("cuda-0.6.0-12.8.1");
    fs::create_dir(&cuda)?;
    fs::write(cuda.join("transcribe.dll"), b"untrusted library")?;
    let originals: Vec<_> = catalog
        .iter()
        .filter(|spec| !matches!(spec.id, ModelId::Tinyasr | ModelId::CohereNano))
        .map(|spec| {
            (
                spec.filename.clone(),
                fs::read(source.join(&spec.filename)).unwrap(),
            )
        })
        .collect();
    let source_names = names(&source);
    let store = ModelStore::new(&target);
    let cancel = AtomicBool::new(false);
    assert_eq!(
        store.import_catalog(&source, &cancel, &catalog)?,
        vec![
            ModelId::Silero,
            ModelId::Sortformer,
            ModelId::Whisper,
            ModelId::WhisperTurbo,
            ModelId::WhisperSmall,
            ModelId::Parakeet,
            ModelId::Gigaam,
            ModelId::Gigaam4
        ]
    );
    assert_eq!(names(&target).len(), 8);
    // A file named after a newer model in an old profile must be ignored.
    for id in [ModelId::Tinyasr, ModelId::CohereNano] {
        assert!(!target.join(&id.spec().unwrap().filename).exists());
    }
    for (name, body) in originals {
        assert_eq!(fs::read(source.join(&name))?, body);
        assert_eq!(fs::read(target.join(&name))?, body);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(target.join(&name))?.permissions().mode() & 0o777,
                0o600
            );
        }
    }
    assert_eq!(names(&source), source_names);
    assert!(store.import_catalog(&source, &cancel, &catalog)?.is_empty());
    // A profile migrated by an older Rust build can pick up missing models.
    let missing = &catalog[5];
    fs::remove_file(target.join(&missing.filename))?;
    assert_eq!(
        store.import_catalog(&source, &cancel, &catalog)?,
        vec![missing.id]
    );
    assert_eq!(names(&target).len(), 8);
    Ok(())
}

#[test]
fn existing_targets_and_invalid_sources_are_preserved() -> Result<()> {
    let (_root, source, target, catalog) = fixture();
    fs::create_dir_all(&target)?;
    let existing = target.join(&catalog[0].filename);
    fs::write(&existing, b"existing installation, never replace")?;
    // Equal size, wrong hash; correct magic is not enough.
    let corrupt = source.join(&catalog[1].filename);
    let mut body = fs::read(&corrupt)?;
    *body.last_mut().unwrap() ^= 1;
    fs::write(&corrupt, &body)?;
    // Exact catalog hash with unsupported magic must still be rejected.
    let mut catalog = catalog;
    let bad_magic = source.join(&catalog[2].filename);
    let body = vec![b'x'; catalog[2].bytes as usize];
    fs::write(&bad_magic, &body)?;
    catalog[2].sha256 = format!("{:x}", Sha256::digest(&body));
    fs::write(source.join(&catalog[3].filename), b"GGUF short")?;
    let oversized = source.join(&catalog[4].filename);
    File::options()
        .write(true)
        .open(&oversized)?
        .set_len(catalog[4].bytes + 1)?;
    fs::remove_file(source.join(&catalog[5].filename))?;
    fs::create_dir(source.join(&catalog[5].filename))?;
    let installed =
        ModelStore::new(&target).import_catalog(&source, &AtomicBool::new(false), &catalog)?;
    assert_eq!(installed, vec![ModelId::Gigaam, ModelId::Gigaam4]);
    assert_eq!(fs::read(existing)?, b"existing installation, never replace");
    assert_eq!(fs::read(corrupt)?, {
        let mut original = format!("GGUF synthetic {}", catalog[1].id.as_str()).into_bytes();
        *original.last_mut().unwrap() ^= 1;
        original
    });
    assert_eq!(names(&target).len(), 3);
    Ok(())
}

#[test]
fn missing_source_cancellation_and_overlaps_do_not_write_source() -> Result<()> {
    let (_root, source, target, catalog) = fixture();
    let store = ModelStore::new(&target);
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        store.import_catalog(&source, &cancel, &catalog),
        Err(SpeechError::Canceled)
    ));
    assert!(!target.exists());
    cancel.store(false, Ordering::Release);
    assert!(
        store
            .import_verified_from(&source.join("missing"), &cancel)?
            .is_empty()
    );
    assert!(!target.exists());
    assert!(
        ModelStore::new(&source)
            .import_catalog(&source, &cancel, &catalog)
            .is_err()
    );
    assert!(
        ModelStore::new(source.join("nested"))
            .import_catalog(&source, &cancel, &catalog)
            .is_err()
    );
    assert!(!source.join("nested").exists());
    let original_count = names(&source).len();
    assert!(
        ModelStore::new(source.parent().unwrap())
            .import_catalog(&source, &cancel, &catalog)
            .is_err()
    );
    assert_eq!(names(&source).len(), original_count);
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_files_and_directories_are_never_imported_or_written_through() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (root, source, target, catalog) = fixture();
    let cancel = AtomicBool::new(false);
    let outside = root.path().canonicalize()?.join("outside");
    fs::create_dir(&outside)?;
    let path = source.join(&catalog[0].filename);
    let original = outside.join("original.gguf");
    fs::rename(&path, &original)?;
    symlink(&original, &path)?;
    fs::create_dir_all(target.parent().unwrap())?;
    symlink(&outside, &target)?;
    assert!(
        ModelStore::new(&target)
            .import_catalog(&source, &cancel, &catalog)
            .is_err()
    );
    assert_eq!(names(&outside), vec!["original.gguf"]);
    fs::remove_file(&target)?;
    let store = ModelStore::new(&target);
    assert_eq!(store.import_catalog(&source, &cancel, &catalog)?.len(), 7);
    assert!(!target.join(&catalog[0].filename).exists());
    let linked_source = source.parent().unwrap().join("linked");
    symlink(&source, &linked_source)?;
    assert!(
        store
            .import_catalog(&linked_source, &cancel, &catalog)
            .is_err()
    );
    let linked_parent = source.parent().unwrap().join("linked-parent");
    symlink(source.parent().unwrap(), &linked_parent)?;
    assert!(
        store
            .import_catalog(&linked_parent.join("models"), &cancel, &catalog)
            .is_err()
    );
    // A target entry that is already a link remains untouched.
    symlink(&original, target.join(&catalog[0].filename))?;
    assert!(store.import_catalog(&source, &cancel, &catalog)?.is_empty());
    assert!(fs::symlink_metadata(target.join(&catalog[0].filename))?.is_symlink());
    Ok(())
}

#[test]
fn interrupted_or_failed_copy_does_not_publish_a_weight() -> Result<()> {
    struct Fail<'a> {
        cancel: &'a AtomicBool,
        fail: bool,
        first: bool,
    }
    impl Read for Fail<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.first {
                self.first = false;
                buf[..4].copy_from_slice(b"GGUF");
                if !self.fail {
                    self.cancel.store(true, Ordering::Release);
                }
                Ok(4)
            } else {
                Err(io::Error::from(io::ErrorKind::StorageFull))
            }
        }
    }
    let (_root, _source, target, catalog) = fixture();
    fs::create_dir_all(&target)?;
    for fail in [false, true] {
        let cancel = AtomicBool::new(false);
        let mut stage = tempfile::NamedTempFile::new_in(&target)?;
        let mut input = Fail {
            cancel: &cancel,
            fail,
            first: true,
        };
        let result = copy_verified(&mut input, stage.as_file_mut(), &catalog[0], &cancel);
        if fail {
            assert!(
                matches!(result, Err(SpeechError::Io(e)) if e.kind() == io::ErrorKind::StorageFull)
            );
        } else {
            assert!(matches!(result, Err(SpeechError::Canceled)));
        }
        drop(stage);
        assert!(names(&target).is_empty());
    }
    Ok(())
}
