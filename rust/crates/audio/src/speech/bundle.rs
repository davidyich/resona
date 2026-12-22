//! The standard packages are pinned by package-lock.json. bundles.json records
//! the SHA-256 of each file in those SHA-512 verified archives. The CUDA set
//! comes from the same signed-off file list as speech/cuda-pack.ts.
use super::{Backend, Result, SpeechError, native::Runtime};
use crate::Kind;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Read,
    path::Path,
};

#[derive(Deserialize)]
struct DigestInfo {
    size: u64,
    sha256: String,
}

type Manifest = BTreeMap<String, DigestInfo>;

pub(super) fn ordinary(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(crate::Error::Io)?;
    if meta.is_symlink() {
        return Err(SpeechError::Abi);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reject junctions and other reparse points, including directory links.
        if meta.file_attributes() & 0x400 != 0 {
            return Err(SpeechError::Abi);
        }
    }
    Ok(meta)
}

fn inspect(dir: &Path, manifest: &Manifest, checksum: bool) -> Result<Vec<File>> {
    if !dir.is_absolute() || !ordinary(dir)?.is_dir() {
        return Err(SpeechError::Path);
    }
    let mut buffer = vec![0; if checksum { 1024 * 1024 } else { 0 }];
    let mut files = Vec::new();
    let mut count = 0;
    for prefix in ["", "licenses/"] {
        let path = dir.join(prefix);
        if !ordinary(&path)?.is_dir() {
            return Err(SpeechError::Abi);
        }
        for item in fs::read_dir(&path).map_err(crate::Error::Io)? {
            let item = item.map_err(crate::Error::Io)?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| SpeechError::Abi)?;
            if prefix.is_empty() && name == "licenses" {
                continue;
            }
            let expected = manifest
                .get(&format!("{prefix}{name}"))
                .ok_or(SpeechError::Abi)?;
            let meta = ordinary(&item.path())?;
            if !meta.is_file() || meta.len() != expected.size {
                return Err(SpeechError::Abi);
            }
            count += 1;
            if !checksum {
                continue;
            }
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1); // FILE_SHARE_READ only through initialization
            }
            let mut file = options.open(item.path()).map_err(crate::Error::Io)?;
            let mut hash = Sha256::new();
            loop {
                let read = file.read(&mut buffer).map_err(crate::Error::Io)?;
                if read == 0 {
                    break;
                }
                hash.update(&buffer[..read]);
            }
            if format!("{:x}", hash.finalize()) != expected.sha256 {
                return Err(SpeechError::Abi);
            }
            files.push(file);
        }
    }
    if count != manifest.len() {
        return Err(SpeechError::Abi);
    }
    Ok(files)
}

fn verify(dir: &Path, manifest: &Manifest) -> Result<Vec<File>> {
    inspect(dir, manifest, true)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn cuda(dir: &Path, checksum: bool) -> Result<()> {
    let manifests: BTreeMap<String, Manifest> =
        serde_json::from_str(include_str!("bundles.json")).map_err(|_| SpeechError::Abi)?;
    let _locked = inspect(
        dir,
        manifests.get("cuda").ok_or(SpeechError::Abi)?,
        checksum,
    )?;
    if checksum {
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("contract.json"))?)
                .map_err(|_| SpeechError::Abi)?;
        if value["header_hash"] != "bbf5386cbd965136"
            || value["version"] != "0.6.0"
            || !value["backends"]
                .as_array()
                .is_some_and(|backends| backends.iter().any(|b| b == "cuda"))
        {
            return Err(SpeechError::Abi);
        }
    }
    Ok(())
}

impl Runtime {
    /// Resolve only relative to the application, never the current directory.
    pub fn bundled() -> Result<Self> {
        Self::verified(&Self::bundled_dir()?)
    }

    pub fn bundled_dir() -> Result<std::path::PathBuf> {
        let exe = std::env::current_exe().map_err(crate::Error::Io)?;
        let base = exe.parent().ok_or(SpeechError::Path)?;
        let dir = if cfg!(target_os = "macos") {
            base.parent()
                .ok_or(SpeechError::Path)?
                .join("Resources/speech")
        } else {
            base.join("speech")
        };
        Ok(dir)
    }

    /// The absolute directory must contain exactly a 0.6.0 platform package
    /// or the supported Windows CUDA pack. Reject extra plugins before loading.
    pub fn verified(dir: &Path) -> Result<Self> {
        Self::verified_for(dir, Kind::Meeting, Backend::Auto)
    }

    /// Keep package verification identical even for CPU-only dictation.
    pub fn verified_for(dir: &Path, kind: Kind, backend: Backend) -> Result<Self> {
        let target = if cfg!(all(windows, target_arch = "x86_64")) {
            if dir.join("ggml-cuda.dll").is_file() {
                "cuda"
            } else {
                "win32-x64-cpu-vulkan"
            }
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "darwin-arm64-metal"
        } else {
            return Err(SpeechError::Unavailable);
        };
        let manifests: BTreeMap<String, Manifest> =
            serde_json::from_str(include_str!("bundles.json")).map_err(|_| SpeechError::Abi)?;
        let _verified = verify(dir, manifests.get(target).ok_or(SpeechError::Abi)?)?;
        let cpu_only =
            target == "win32-x64-cpu-vulkan" && kind == Kind::Dictation && backend == Backend::Cpu;
        // SAFETY: pinned package files, target and ABI contract have been
        // checked. Windows handles deny writes and replacement during loading.
        unsafe { Self::open(dir, cpu_only) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_tampering_extra_plugins_and_relative_locations() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.dll");
        fs::create_dir(dir.path().join("licenses")).unwrap();
        let manifest = BTreeMap::from([(
            "test.dll".into(),
            DigestInfo {
                size: 2,
                sha256: format!("{:x}", Sha256::digest(b"ok")),
            },
        )]);
        fs::write(&file, b"ok").unwrap();
        assert!(verify(dir.path(), &manifest).is_ok());
        fs::write(&file, b"no").unwrap();
        assert!(verify(dir.path(), &manifest).is_err());
        fs::write(&file, b"ok").unwrap();
        fs::write(dir.path().join("other.dll"), b"ok").unwrap();
        assert!(verify(dir.path(), &manifest).is_err());
        assert!(verify(Path::new("."), &manifest).is_err());
    }
}
