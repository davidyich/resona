//! Windows CUDA pack 0.6.0 / 12.8.1. The source and file checksums are from
//! speech/cuda-pack.ts. Extract only after authenticating the whole archive.
//! The caller owns the HTTPS client. No network or loading DLLs in this module.
use super::{ModelStore, Result, SpeechError, bundle, trash};
use crate::capture::command;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

const DIR: &str = "cuda-0.6.0-12.8.1";
#[derive(Deserialize)]
struct Entry {
    entry: String,
    dest: String,
}
#[derive(Deserialize)]
struct Archive {
    url: String,
    size: u64,
    sha256: String,
    entries: Vec<Entry>,
}
static ARCHIVES: LazyLock<Vec<Archive>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("cuda-archives.json")).expect("pinned CUDA package")
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unavailable,
    Missing,
    Installed,
    Damaged,
}

pub fn bytes() -> u64 {
    ARCHIVES.iter().map(|a| a.size).sum()
}

pub(super) fn system() -> Result<PathBuf> {
    let mut buffer = [0; 512];
    // SAFETY: the OS writes at most the length of the supplied UTF-16 buffer.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(SpeechError::Path);
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..len]));
    if !path.is_absolute() {
        return Err(SpeechError::Path);
    }
    Ok(path)
}

pub fn status(store: &ModelStore) -> Status {
    if !system().is_ok_and(|dir| dir.join("nvcuda.dll").is_file()) {
        return Status::Unavailable;
    }
    let dir = store.dir().join(DIR);
    if !dir.exists() {
        Status::Missing
    } else if bundle::cuda(&dir, false).is_ok() {
        Status::Installed
    } else {
        Status::Damaged
    }
}

pub fn verify(store: &ModelStore) -> Result<()> {
    bundle::cuda(&store.dir().join(DIR), true)
}

pub fn remove(store: &ModelStore) -> Result<()> {
    let dir = store.dir().join(DIR);
    if !dir.is_absolute()
        || !bundle::ordinary(store.dir())?.is_dir()
        || !bundle::ordinary(&dir)?.is_dir()
    {
        return Err(SpeechError::Path);
    }
    Ok(trash::recycle(&dir)?)
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(SpeechError::Canceled)
    } else {
        Ok(())
    }
}

fn archive(
    target: &Path,
    spec: &Archive,
    mut stream: impl Read,
    cancel: &AtomicBool,
    mut receive: impl FnMut(u64),
) -> Result<fs::File> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(1)
        .open(target)?;
    let mut buffer = vec![0; 1024 * 1024];
    let mut size = 0;
    loop {
        check(cancel)?;
        let len = stream.read(&mut buffer)?;
        if len == 0 {
            break;
        }
        size += len as u64;
        if size > spec.size {
            return Err(SpeechError::Checksum);
        }
        file.write_all(&buffer[..len])?;
        receive(len as u64);
    }
    if size != spec.size {
        return Err(SpeechError::Checksum);
    }
    file.sync_all()?;
    // Deny replacement, write and delete until OS extraction completes.
    // Reopen for reading to be compatible with the extractor's sharing mode.
    let locked = OpenOptions::new().read(true).share_mode(3).open(target)?;
    drop(file);
    let sealed = OpenOptions::new().read(true).share_mode(1).open(target)?;
    drop(locked);
    // Hash only after dropping the write handle. Never pass an
    // unverified stream to the system extractor, even if a writer raced us.
    let mut reader = &sealed;
    let mut hash = Sha256::new();
    loop {
        check(cancel)?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    if format!("{:x}", hash.finalize()) != spec.sha256 {
        return Err(SpeechError::Checksum);
    }
    Ok(sealed)
}

fn unpack(
    spec: &Archive,
    source: &Path,
    work: &Path,
    stage: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    check(cancel)?;
    fs::create_dir(work)?;
    let mut child = command(&system()?.join("tar.exe"))
        .arg("-xf")
        .arg(source)
        .arg("-C")
        .arg(work)
        .args(spec.entries.iter().map(|e| &e.entry))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SpeechError::Canceled);
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(SpeechError::Abi);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    for entry in &spec.entries {
        let src = work.join(&entry.entry);
        let dest = stage.join(&entry.dest);
        if !bundle::ordinary(&src)?.is_file() {
            return Err(SpeechError::Path);
        }
        fs::create_dir_all(dest.parent().ok_or(SpeechError::Path)?)?;
        fs::rename(src, dest)?;
    }
    Ok(())
}

pub fn install<R: Read>(
    store: &ModelStore,
    cancel: &AtomicBool,
    mut open: impl FnMut(&str) -> io::Result<R>,
    mut progress: impl FnMut(f64, f64),
) -> Result<()> {
    check(cancel)?;
    if !store.dir().is_absolute() {
        return Err(SpeechError::Path);
    }
    fs::create_dir_all(store.dir())?;
    if !bundle::ordinary(store.dir())?.is_dir() {
        return Err(SpeechError::Path);
    }
    let target = store.dir().join(DIR);
    if target.try_exists()? {
        verify(store)?;
        progress(1., 0.);
        return Ok(());
    }
    let temp = tempfile::Builder::new()
        .prefix(".cuda-install-")
        .tempdir_in(store.dir())?;
    let stage = temp.path().join("ready");
    fs::create_dir(&stage)?;
    let total = bytes() as f64;
    let started = Instant::now();
    let mut published = started;
    let mut received = 0u64;
    for (index, spec) in ARCHIVES.iter().enumerate() {
        check(cancel)?;
        let path = temp.path().join(format!("archive-{index}"));
        let stream = open(&spec.url)?;
        let _verified = archive(&path, spec, stream, cancel, |n| {
            received += n;
            if published.elapsed() >= Duration::from_millis(300) {
                published = Instant::now();
                progress(
                    (received as f64 / total).min(0.99),
                    received as f64 / started.elapsed().as_secs_f64().max(0.001),
                );
            }
        })?;
        unpack(
            spec,
            &path,
            &temp.path().join(format!("unpack-{index}")),
            &stage,
            cancel,
        )?;
    }
    check(cancel)?;
    bundle::cuda(&stage, true)?;
    check(cancel)?;
    if target.try_exists()? {
        return Err(SpeechError::Path);
    }
    fs::rename(stage, target)?;
    progress(1., 0.);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_and_canceled_downloads_do_not_publish_or_overwrite() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = ModelStore::new(root.path());
        let cancel = AtomicBool::new(true);
        let run = || install(&store, &cancel, |_| Ok(&b"bad"[..]), |_, _| {});
        assert!(matches!(run(), Err(SpeechError::Canceled)));
        cancel.store(false, Ordering::Release);
        assert!(matches!(run(), Err(SpeechError::Checksum)));
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        let existing = root.path().join(DIR);
        fs::create_dir(&existing)?;
        fs::write(existing.join("contract.json"), b"keep")?;
        assert!(run().is_err());
        assert_eq!(fs::read(existing.join("contract.json"))?, b"keep");
        Ok(())
    }

    #[test]
    fn system_tar_extracts_only_the_listed_verified_entry() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tmp = root.path();
        fs::write(tmp.join("outside"), b"omitted")?;
        fs::write(tmp.join("included"), b"fake-license")?;
        let tar = system()?.join("tar.exe");
        for (index, format) in ["-czf", "-acf"].into_iter().enumerate() {
            let dest = tmp.join(if index == 0 { "test.tgz" } else { "test.zip" });
            let status = command(&tar)
                .arg(format)
                .arg(&dest)
                .arg("-C")
                .arg(tmp)
                .args(["included", "outside"])
                .status()?;
            assert!(status.success());
            let bytes = fs::read(&dest)?;
            let spec = Archive {
                url: String::new(),
                size: bytes.len() as u64,
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                entries: vec![Entry {
                    entry: "included".into(),
                    dest: "licenses/test".into(),
                }],
            };
            let path = tmp.join(format!("copy-{index}"));
            let cancel = AtomicBool::new(false);
            let _locked = archive(&path, &spec, &bytes[..], &cancel, |_| {})?;
            let work = tmp.join(format!("work-{index}"));
            let stage = tmp.join(format!("stage-{index}"));
            unpack(&spec, &path, &work, &stage, &cancel)?;
            assert!(!work.join("outside").exists());
            assert_eq!(fs::read(stage.join("licenses/test"))?, b"fake-license");
        }
        Ok(())
    }
}
