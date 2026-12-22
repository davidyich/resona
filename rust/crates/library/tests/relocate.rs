use resona_library::{Entry, Library, Result, library_location};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::Instant,
};

#[test]
#[ignore = "Paired 64 MiB relocation benchmark with the beta.16 TypeScript implementation"]
fn paired_moves_preserve_audio_and_pointer() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-transfer-")
        .tempdir()?;
    let base = temp.path();
    let session = uuid::Uuid::new_v4().to_string();
    fs::write(base.join("session"), &session)?;
    let profile = base.join("profile");
    let app = base.join("app");
    let a = base.join("a");
    let b = base.join("b");
    for path in [&app, &profile, &a, &b] {
        fs::create_dir(path)?;
    }
    let mut lib = Library::open_writable(&a)?;
    lib.remember_location(&profile)?;
    let mut entry = Entry::new("meeting", "Temporary");
    let id = entry.id.clone();
    entry.status = "ready".into();
    lib.put(entry)?;
    let mut data = vec![0; 4 * 1024 * 1024];
    let mut state = 123456789u64;
    for chunk in data.as_chunks_mut::<8>().0 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *chunk = state.to_le_bytes();
    }
    let names = ["mic", "system"]
        .into_iter()
        .flat_map(|channel| (1..=8).map(move |i| format!("{channel}-{i:06}.flac")))
        .collect::<Vec<_>>();
    for (i, name) in names.iter().enumerate() {
        data[0] = i as u8;
        lib.write_audio(&id, name, &data)?;
    }
    drop(lib);
    let mut ts_ms = Vec::new();
    let mut rust_ms = Vec::new();
    // Keep both processes warm, alternate the order and compare every byte
    // after each transfer. Startup, opening the vault and independent checks
    // are outside the measured interval for both implementations.
    let mut node = Command::new("node")
        .args(["--import", "tsx", "tests/relocate.mjs"])
        .arg(base)
        .env("RESONA_TRANSFER_TEST", &session)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut writer = node.stdin.take().unwrap();
    let mut reader = BufReader::new(node.stdout.take().unwrap());
    for round in 0..7 {
        for (src, dest, native) in [(&a, &b, round % 2 == 0), (&b, &a, round % 2 == 1)] {
            if native {
                let mut lib = Library::open_exclusive(src, || Library::open_writable(src))?;
                let start = Instant::now();
                assert!(lib.relocate(&profile, dest, &app)?);
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                if round > 0 {
                    rust_ms.push(elapsed);
                }
            } else {
                writeln!(writer, "move")?;
                let mut line = String::new();
                assert!(reader.read_line(&mut line)? > 0, "TypeScript worker exited");
                if round > 0 {
                    ts_ms.push(line.trim().parse::<f64>().unwrap());
                }
            }
            assert_eq!(library_location(&profile, None)?.as_path(), dest);
            assert_eq!(fs::read_dir(src)?.count(), 0);
            let lib = Library::open(dest)?;
            for (i, name) in names.iter().enumerate() {
                data[0] = i as u8;
                assert!(lib.read_audio(&id, name)? == data);
            }
        }
    }
    drop(writer);
    assert!(node.wait()?.success());
    println!(
        "64 MiB, same volume, 1 warmup + 6 alternating pairs, beta16_ms={ts_ms:.2?} rust_ms={rust_ms:.2?}"
    );
    Ok(())
}
