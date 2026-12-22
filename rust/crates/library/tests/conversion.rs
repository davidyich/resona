mod support;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use resona_library::{Entry, Keychain, Library, Result};
use serde_json::json;
use std::fs;
use support::TestKeychain;
use tempfile::tempdir;

struct BadStore;
impl Keychain for BadStore {
    fn encrypt_string(&self, _: &str) -> Result<Vec<u8>> {
        Ok(vec![0; 32])
    }
    fn decrypt_string(&self, _: &[u8]) -> Result<String> {
        Ok("invalid".into())
    }
}

#[test]
fn convert_only_managed_files_and_rollback_on_collision_or_damage() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    let password = lib.library_password()?;
    assert_eq!(fs::read_dir(root)?.count(), 0);
    let mut entry = Entry::new("meeting", "Пример");
    let id = entry.id.clone();
    entry.status = "ready".into();
    entry.objects = vec![
        json!({"id":"a","type":"custom","customType":"Private type","title":"Private term","at":1}),
    ];
    lib.put(entry)?;
    lib.update_settings(json!({"uiLanguage":"ru"}))?;
    lib.write_audio(&id, "mic-000003.flac", b"sample")?;
    let files = lib.managed_files()?;
    let markdown = files.iter().find(|f| f.ends_with(".md")).unwrap();
    let original = fs::read(root.join(markdown))?;
    let transcript = root.join(&id).join("transcript.txt");
    let person = root.join(&id).join("personal.txt");
    fs::write(&person, b"untouched")?;
    assert!(lib.enable_encryption(&BadStore, None).is_err());
    let collision = root.join(format!("{id}.box"));
    fs::write(&collision, "foreign")?;
    assert!(lib.enable_encryption(&TestKeychain, None).is_err());
    assert_eq!(fs::read(&collision)?, b"foreign");
    fs::remove_file(&collision)?;
    lib.enable_encryption(&TestKeychain, Some(&password))?;
    assert!(!transcript.exists());
    assert_eq!(
        lib.managed_files()?
            .iter()
            .filter(|n| n.starts_with("Objects/resona-") && n.ends_with(".box"))
            .count(),
        1
    );
    assert!(!root.join(markdown).exists());
    assert!(
        fs::read_dir(root.join("Objects"))?.all(|f| !f
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("private"))
    );
    assert_eq!(fs::read(&person)?, b"untouched");
    assert_eq!(lib.library_password()?, password);
    let mut opened = Library::open_with_keychain(root, &TestKeychain, true)?;
    let audio = root.join(&id).join("mic-000003.flac.box");
    let bytes = fs::read(&audio)?;
    fs::write(&audio, b"broken")?;
    assert!(opened.disable_encryption().is_err());
    assert!(opened.encrypted());
    assert!(root.join("master.key").exists());
    assert!(!root.join(format!("{id}.json")).exists());
    assert!(!root.join(".resona-convert").exists());
    fs::write(&audio, bytes)?;
    opened.update(&id, json!({"notes":"protected"}))?;
    opened.disable_encryption()?;
    assert!(fs::read_to_string(transcript)?.contains("protected"));
    assert_eq!(fs::read(root.join(markdown))?, original);
    assert_eq!(fs::read(person)?, b"untouched");
    assert_eq!(opened.read_audio(&id, "mic-000003.flac")?, b"sample");
    assert!(!root.join("master.key").exists());
    opened.update(&id, json!({"notes":"changed"}))?;
    Ok(())
}

#[test]
fn journal_validates_the_whole_inventory_before_cleaning_up() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    let mut note = Entry::new("note", "Review");
    note.status = "ready".into();
    let id = note.id.clone();
    lib.put(note)?;
    let journal = root.join(".resona-convert");
    let plain = root.join(format!("{id}.json"));
    let encrypted = root.join(format!("{id}.box"));
    let transcript = root.join(&id).join("transcript.txt");
    let text = fs::read(&transcript)?;
    let inventory = serde_json::to_vec(&json!([id, format!("{id}/transcript.txt")]))?;
    fs::write(&encrypted, "incomplete")?;
    fs::write(
        &journal,
        serde_json::to_vec(&json!([id, "Objects/term/personal.md"]))?,
    )?;
    assert!(Library::open_writable(root).is_err());
    assert_eq!(fs::read(&encrypted)?, b"incomplete");
    fs::write(&journal, &inventory)?;
    assert!(Library::open(root).is_err());
    let mut restored = Library::open_writable(root)?;
    assert!(plain.exists() && !encrypted.exists() && transcript.exists());
    restored.enable_encryption(&TestKeychain, None)?;
    fs::write(&plain, b"incomplete cleanup")?;
    fs::write(&transcript, text)?;
    fs::write(&journal, &inventory)?;
    assert!(Library::open_with_keychain(root, &TestKeychain, false).is_err());
    let protected = Library::open_with_keychain(root, &TestKeychain, true)?;
    assert_eq!(protected.get(&id).unwrap().title, "Review");
    assert!(encrypted.exists() && !plain.exists() && !transcript.exists());
    Ok(())
}

#[test]
fn legacy_key_migrates_on_write_only() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    lib.update_settings(json!({"uiLanguage":"ru"}))?;
    let key = [42; 32];
    let password = URL_SAFE_NO_PAD.encode(key);
    lib.enable_encryption(&TestKeychain, Some(&password))?;
    fs::write(
        root.join("master.key"),
        [b"resona/local-key/1\0".as_slice(), &key].concat(),
    )?;
    assert!(Library::open(root)?.encrypted());
    assert!(matches!(
        resona_library::ImportSource::from_folder(root),
        Err(resona_library::Error::LegacyImport)
    ));
    assert!(root.join("settings.box").exists());
    let plain = Library::open_writable(root)?;
    assert!(!plain.encrypted());
    assert_eq!(plain.settings()["uiLanguage"], "ru");
    assert!(!root.join("master.key").exists());
    assert!(!root.join("settings.box").exists());
    Ok(())
}
