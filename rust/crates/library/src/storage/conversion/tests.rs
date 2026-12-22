use super::*;
use crate::Entry;
use serde_json::json;
use std::io::{Error as IoError, ErrorKind, Write};

#[test]
fn disk_full_before_master_leaves_only_the_previous_format() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut lib = Library::open_writable(root)?;
    lib.update_settings(json!({"markdownObjects":false,"uiLanguage":"ru"}))?;
    let mut record = Entry::new("meeting", "Синтетическая запись");
    let id = record.id.clone();
    record.status = "ready".into();
    lib.put(record)?;
    let track = "mic-000001.flac";
    let audio = vec![42; 192 * 1024];
    lib.write_audio(&id, track, &audio)?;
    let password = URL_SAFE_NO_PAD.encode([17u8; 32]);
    let key = || {
        Some((
            crypto::direct_key(&password).unwrap(),
            b"SYNTHETIC".to_vec(),
        ))
    };

    for (encrypted, master) in [(false, false), (false, true), (true, false)] {
        if encrypted {
            lib.storage.convert(key())?;
        }
        let files = lib.managed_files()?;
        let original = files
            .iter()
            .map(|name| fs::read(root.join(name)))
            .collect::<std::io::Result<Vec<_>>>()?;
        let target = if encrypted { None } else { key() };
        let result = lib.storage.convert_using(target, |path, data| {
            let fail = if master {
                path.ends_with("master.key")
            } else {
                data.len() > 65536
            };
            if fail {
                // Simulate the OS refusing the next write, on an actual
                // temporary file. The volume is never filled by the test.
                let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
                out.write_all(&data[..data.len() / 2])?;
                return Err(IoError::from(ErrorKind::StorageFull).into());
            }
            atomic(path, data, false)
        });
        assert!(matches!(result,Err(Error::Io(e)) if e.kind()==ErrorKind::StorageFull));
        assert_eq!(lib.encrypted(), encrypted);
        assert_eq!(root.join("master.key").exists(), encrypted);
        assert!(!root.join(JOURNAL).exists());
        assert_eq!(lib.managed_files()?, files);
        for (name, bytes) in files.iter().zip(original) {
            assert_eq!(fs::read(root.join(name))?, bytes);
        }
        let reopened = if encrypted {
            Library::open_with_password(root, &password)?
        } else {
            Library::open(root)?
        };
        assert!(reopened.read_audio(&id, track)? == audio);
        assert_eq!(reopened.get(&id).unwrap().title, "Синтетическая запись");
    }
    lib.disable_encryption()?;
    assert!(Library::open(root)?.read_audio(&id, track)? == audio);
    Ok(())
}
