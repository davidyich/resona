mod support;
use resona_library::{
    Error, Library, Result,
    crypto::{Envelope, Kind},
    sync::{Manifest, revision},
};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn reference(action: &str, root: &Path) {
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/interop.mjs", action])
        .arg(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "Runs the original TypeScript via Node and tsx. Use cargo test --release --test interop -- --ignored"]
fn beta16_reads_native_writes_and_native_reads_beta16() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let local = root.join("vault");
    let password = "Синтетический пароль β16";
    reference("create", root);
    let read = |name: &str| fs::read(root.join(name));
    let text = |name: &str| fs::read_to_string(root.join(name));
    let id = "2e47760e-20b2-4c0a-aad7-f5b9c9b9f1c8";
    let name = "mic-000001.flac";
    assert!(matches!(Library::open(&local), Err(Error::Locked)));
    let reader = Library::open_with_password(&local, &text("direct")?)?;
    assert_eq!(
        reader.get(id).unwrap().readable_transcript(),
        text("transcript")?
    );
    let mut lib = Library::open_writable_with_password(&local, password)?;
    assert_eq!(
        revision(&serde_json::to_value(lib.get(id).unwrap())?),
        text("revision")?
    );
    assert_eq!(lib.read_audio(id, name)?, b"fLaC sample data");
    assert_eq!(&*lib.library_password()?, password);
    lib.disable_encryption()?;
    let expected: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&read("objects")?)?;
    let actual = lib
        .managed_files()?
        .into_iter()
        .filter(|f| f.ends_with(".md"))
        .map(|name| Ok((name.clone(), fs::read_to_string(local.join(name))?)))
        .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
    assert_eq!(actual.len(), 2);
    assert_eq!(actual, expected);
    lib.enable_encryption(&support::TestKeychain, Some(&text("direct")?))?;
    lib.use_archive_password("replaced test password")?;
    lib.update(id, json!({"title":"После Rust"}))?;
    lib.write_audio(id, name, b"fLaC replaced")?;
    lib.update_settings(json!({"uiLanguage":"ru"}))?;
    let bytes = read("manifest")?;
    let envelope = Envelope::open(true, password, Some(&bytes))?;
    let mut manifest = Manifest::decode(&bytes, &envelope)?;
    let audio = manifest.read_audio(&envelope, id, name, |_| Ok(read("track")?))?;
    assert!(envelope.unpack(&bytes, Kind::Audio).is_err());
    manifest.items[0].0 = serde_json::to_value(lib.get(id).unwrap())?;
    fs::write(root.join("next"), manifest.encode(&envelope)?)?;
    fs::write(root.join("next-track"), envelope.pack(&audio, Kind::Audio)?)?;
    reference("check", root);
    let path = local.join(format!("{id}.box"));
    let mut corrupt = fs::read(&path)?;
    corrupt[13] ^= 1;
    fs::write(&path, corrupt)?;
    assert!(matches!(
        Library::open_with_password(&local, &text("direct")?),
        Err(Error::Authentication)
    ));
    Ok(())
}

#[test]
#[ignore = "Runs the original TypeScript via Node and tsx"]
fn recording_details_attachment_limits_and_metadata_survive_a_round_trip() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = "2e47760e-20b2-4c0a-aad7-f5b9c9b9f1c8";
    let target = "13c3aa9a-afda-43a8-88df-791175e1c20d";
    reference("recording-files", root);
    let local = root.join("vault");
    let password = fs::read_to_string(root.join("direct"))?;
    let mut lib = Library::open_writable_with_password(&local, &password)?;
    let mut topics = lib.get(source).unwrap().objects.clone();
    let expected: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(root.join("attached"))?)?;
    assert_eq!(topics, expected);
    let mut entry = resona_library::Entry::new("meeting", "Rust copy");
    entry.id = target.into();
    lib.put(entry)?;
    let writer = lib.attachment_writer(target)?;
    for topic in &mut topics {
        let reader = lib.attachment_source(source, topic["id"].as_str().unwrap())?;
        assert_eq!(reader.name(), topic["file"]["name"]);
        let data = reader.read(false)?.unwrap();
        let thumb = reader.read(true)?;
        assert_eq!(data.len(), topic["file"]["size"]);
        let key = uuid::Uuid::new_v4().to_string();
        writer.write(&key, &data, thumb.as_deref())?;
        topic["id"] = key.clone().into();
        topic["file"]["id"] = key.into();
    }
    lib.update(target, json!({"status":"ready","objects":topics}))?;
    assert!(matches!(
        writer.write(target, b"late", None),
        Err(Error::Changed)
    ));
    drop(writer);
    drop(lib);
    reference("verify-recording-files", root);
    Ok(())
}

#[test]
#[ignore = "Runs the original TypeScript via Node and tsx"]
fn beta16_encrypted_media_edits_and_plain_conversion() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let local = root.join("vault");
    let id = "2e47760e-20b2-4c0a-aad7-f5b9c9b9f1c8";
    let md = "080a92de-1257-4423-bd2a-40208c17ea34";
    let image = "8d063415-baeb-41ed-b316-0e450bf10011";
    let binary = "13c3aa9a-afda-43a8-88df-791175e1c20d";
    reference("write-attachments", root);
    let password = fs::read_to_string(root.join("direct"))?;
    let mut lib = Library::open_writable_with_password(&local, &password)?;
    let doc = lib.read_markdown_attachment(id, md)?;
    assert_eq!(doc.text, "\u{feff}# Совещание\r\n\r\nПлан\r\n");
    assert!(doc.editable);
    assert_eq!(lib.attachment(id, image, false)?.unwrap(), [1, 0, 255]);
    assert_eq!(lib.attachment(id, image, true)?.unwrap(), [9, 0, 8]);
    assert!(
        lib.save_markdown_attachment(id, md, doc.revision - 1, "stale")
            .is_err()
    );
    lib.save_markdown_attachment(id, md, doc.revision, "# Rust\n\nテスト\n")?;
    assert!(
        !local
            .join(id)
            .join(format!("attachment-{md}.bin.box"))
            .exists()
    );
    let first = lib.get(id).unwrap().objects[0]["file"]["id"].clone();
    let mut record = resona_library::Entry::new("meeting", "Binary");
    record.id = binary.into();
    lib.put(record)?;
    lib.add_attachment(binary, binary, &[0, 128, 12, 255], Some(&[45, 70]))?;
    lib.update(
        binary,
        json!({"status":"ready","objects":[{"id":binary,"type":"file","title":"Binary","at":0,
          "file":{"id":binary,"name":"Binary.png","mime":"image/png","size":4}}]}),
    )?;
    drop(lib);
    reference("edit-attachments", root);
    let mut lib = Library::open_writable_with_password(&local, &password)?;
    let doc = lib.get(id).unwrap().objects[0].clone();
    let next = doc["file"]["id"].as_str().unwrap();
    assert_ne!(next, first);
    assert_eq!(
        lib.read_markdown_attachment(id, next)?.text,
        "\u{feff}# β16\r\n\r\nИтог\r\n"
    );
    lib.disable_encryption()?;
    lib.update(id, json!({"objects":[doc]}))?;
    for extension in ["thumb", "bin"] {
        let name = format!("attachment-{image}.{extension}");
        assert!(!local.join(id).join(&name).exists());
        assert!(!local.join(id).join(format!("{name}.box")).exists());
    }
    drop(lib);
    reference("read-plain-attachments", root);
    Ok(())
}
