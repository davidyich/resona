mod import;
mod reference;
use super::{Backend, Models, Result, SpeechError, native::Runtime};
use crate::Kind;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    str::FromStr,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) const SPEECH_LANGUAGES: &[&str] = &["ru", "en", "uk", "es", "pt", "zh"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelId {
    Silero,
    Sortformer,
    Whisper,
    WhisperTurbo,
    WhisperSmall,
    Parakeet,
    CohereNano,
    Gigaam,
    Gigaam4,
    Tinyasr,
    Openai,
}

impl FromStr for ModelId {
    type Err = SpeechError;
    fn from_str(s: &str) -> Result<Self> {
        Self::deserialize(serde_json::Value::String(s.into())).map_err(|_| SpeechError::Model)
    }
}

impl ModelId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Silero => "silero",
            Self::Sortformer => "sortformer",
            Self::Whisper => "whisper",
            Self::WhisperTurbo => "whisperTurbo",
            Self::WhisperSmall => "whisperSmall",
            Self::Parakeet => "parakeet",
            Self::CohereNano => "cohereNano",
            Self::Gigaam => "gigaam",
            Self::Gigaam4 => "gigaam4",
            Self::Tinyasr => "tinyasr",
            Self::Openai => "openai",
        }
    }

    pub fn supports(self, kind: Kind) -> bool {
        match self {
            Self::Silero | Self::Sortformer => false,
            Self::Parakeet | Self::Tinyasr | Self::CohereNano => kind == Kind::Dictation,
            Self::Openai | Self::Whisper => kind != Kind::Dictation,
            Self::Gigaam | Self::Gigaam4 | Self::WhisperTurbo | Self::WhisperSmall => true,
        }
    }

    /// Coverage of the languages exposed in Resona. A model must cover every
    /// code in a selection. This is separate from forcing a native hint.
    pub fn supports_language(self, language: &str) -> bool {
        let supported: &[&str] = match self {
            Self::Silero | Self::Sortformer => return false,
            Self::Gigaam => &["ru"],
            Self::Gigaam4 => &["ru", "en"],
            Self::Tinyasr => &["ru", "en", "uk"],
            Self::Parakeet => &["ru", "en", "uk", "es", "pt"],
            Self::CohereNano => &["en", "es", "pt", "zh"],
            Self::Whisper | Self::WhisperTurbo | Self::WhisperSmall | Self::Openai => {
                SPEECH_LANGUAGES
            }
        };
        language == "auto" || language.split(',').all(|code| supported.contains(&code))
    }

    pub fn recommended(kind: Kind, language: &str, ui_language: &str) -> Self {
        let effective = if language == "auto" {
            ui_language
        } else {
            language
        };
        if effective == "ru"
            || (ui_language == "ru"
                && effective.split(',').any(|code| code == "ru")
                && Self::Gigaam4.supports_language(effective))
        {
            Self::Gigaam4
        } else if kind == Kind::Dictation
            && !Self::Gigaam4.supports_language(effective)
            && let Some(id) = reference::recommended(effective)
        {
            id
        } else if kind == Kind::Dictation && Self::Parakeet.supports_language(effective) {
            Self::Parakeet
        } else {
            Self::WhisperTurbo
        }
    }

    /// Changing interface language must not replace a manual choice, a cloud
    /// opt-in, or a working local model with a missing download.
    pub fn for_language(
        self,
        kind: Kind,
        chosen: bool,
        language: &str,
        ui_language: &str,
        models: &[ModelInfo],
    ) -> Self {
        let preferred = Self::recommended(kind, language, ui_language);
        let installed = |id| models.iter().any(|m| m.id == id && m.installed);
        if !self.supports(kind) || !self.supports_language(language) {
            // A manual language change can invalidate even a pinned model.
            // Prefer a compatible local download; never opt into cloud here.
            return [
                preferred,
                Self::Gigaam4,
                Self::Parakeet,
                Self::CohereNano,
                Self::Tinyasr,
                Self::WhisperTurbo,
                Self::WhisperSmall,
                Self::Whisper,
            ]
            .into_iter()
            .find(|&id| id.supports(kind) && id.supports_language(language) && installed(id))
            .unwrap_or(preferred);
        }
        if chosen || self == Self::Openai || (installed(self) && !installed(preferred)) {
            self
        } else {
            preferred
        }
    }

    pub fn spec(self) -> Option<&'static ModelSpec> {
        CATALOG.iter().find(|spec| spec.id == self)
    }

    pub fn backend(
        self,
        kind: Kind,
        windows: bool,
        cuda: bool,
        requested: Option<Backend>,
    ) -> Backend {
        if self == Self::Tinyasr {
            Backend::Cpu
        } else if self == Self::Gigaam4 {
            Backend::gigaam4(kind, windows, cuda, requested)
        } else {
            Backend::Auto
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ModelSpec {
    pub id: ModelId,
    pub filename: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: String,
    /// Ordered gzip members. Size and digest cover the complete installation.
    #[serde(default)]
    pub append: Vec<String>,
}

static CATALOG: LazyLock<Vec<ModelSpec>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("models.json")).expect("static model specifications")
});

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ModelInfo {
    pub id: ModelId,
    pub bytes: u64,
    pub installed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub borrowed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub detached: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelStore {
    dir: PathBuf,
    fallback: Option<PathBuf>,
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(SpeechError::Canceled)
    } else {
        Ok(())
    }
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.is_symlink() {
                return Err(SpeechError::Path);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(SpeechError::Path);
                }
            }
            Ok(Some(meta))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn local(dir: &Path, spec: &ModelSpec, verify: Option<&AtomicBool>) -> Result<Option<PathBuf>> {
    if !metadata(dir)?.is_some_and(|m| m.is_dir()) {
        return Ok(None);
    }
    let path = dir.join(&spec.filename);
    if !metadata(&path)?.is_some_and(|m| m.is_file() && m.len() == spec.bytes) {
        return Ok(None);
    }
    let mut file = File::open(&path)?;
    let mut magic = [0; 4];
    file.read_exact(&mut magic)?;
    let valid = match spec.id {
        ModelId::Tinyasr => magic.starts_with(&[0x1f, 0x8b, 8]),
        _ => &magic == b"GGUF",
    };
    if !valid {
        return Ok(None);
    }
    if let Some(cancel) = verify {
        let mut hash = Sha256::new();
        hash.update(magic);
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            check(cancel)?;
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if format!("{:x}", hash.finalize()) != spec.sha256 {
            return Ok(None);
        }
    }
    Ok(Some(path))
}

impl ModelStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            fallback: None,
        }
    }

    /// Only the first directory is writable. Existing stable weights remain
    /// read-only and opt-outs persist in the Test profile after a restart.
    pub fn with_fallback(mut self, source: impl Into<PathBuf>) -> Result<Self> {
        let source = source.into();
        let identity = |path: &Path| -> Result<PathBuf> {
            if metadata(path)?.is_some() {
                Ok(fs::canonicalize(path)?)
            } else {
                Ok(std::path::absolute(path)?)
            }
        };
        let local = identity(&self.dir)?;
        let other = identity(&source)?;
        if local == other
            || (cfg!(windows)
                && local
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&other.to_string_lossy()))
        {
            return Err(SpeechError::Path);
        }
        self.fallback = Some(source);
        Ok(self)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn cuda_path(&self) -> PathBuf {
        self.dir.join("cuda-0.6.0-12.8.1")
    }

    /// Before runtime verification and model initialization, which can both
    /// cause a fallback to a different backend.
    pub fn preferred_backend(&self, id: ModelId, kind: Kind) -> Backend {
        let requested = match std::env::var("RESONA_GIGAAM_BACKEND").as_deref() {
            Ok("cpu") => Some(Backend::Cpu),
            Ok("auto") => Some(Backend::Auto),
            Ok("vulkan") => Some(Backend::Vulkan),
            _ => None,
        };
        id.backend(kind, cfg!(windows), self.cuda_path().is_dir(), requested)
    }

    pub fn fallback_dir(&self) -> Option<&Path> {
        self.fallback.as_deref()
    }

    fn marker(&self, id: ModelId) -> PathBuf {
        self.dir.join(format!(".detached-{}", id.as_str()))
    }

    fn writable(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        if !metadata(&self.dir)?.is_some_and(|m| m.is_dir()) {
            return Err(SpeechError::Path);
        }
        Ok(())
    }

    pub fn set_detached(&self, id: ModelId, detached: bool) -> Result<()> {
        if self.fallback.is_none() || id.spec().is_none() {
            return Err(SpeechError::Model);
        }
        self.writable()?;
        let path = self.marker(id);
        if metadata(&path)?.is_some_and(|m| m.is_file()) == detached {
            return Ok(());
        }
        if detached {
            let mut options = OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.write(true).create_new(true).open(path)?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn inspect(
        &self,
        id: ModelId,
        verify: Option<&AtomicBool>,
    ) -> Result<(ModelInfo, Option<PathBuf>)> {
        if let Some(cancel) = verify {
            check(cancel)?;
        }
        let mut info = ModelInfo {
            id,
            installed: false,
            bytes: 0,
            detached: false,
            borrowed: false,
        };
        let Some(spec) = id.spec() else {
            info.installed = id == ModelId::Openai;
            return Ok((info, None));
        };
        info.bytes = spec.bytes;
        if let Some(path) = local(&self.dir, spec, verify)? {
            info.installed = true;
            return Ok((info, Some(path)));
        }
        if let Some(source) = &self.fallback
            && let Some(path) = local(source, spec, verify)?
        {
            if metadata(&self.marker(id))?.is_some_and(|m| m.is_file()) {
                info.detached = true;
            } else {
                info.installed = true;
                info.borrowed = true;
                return Ok((info, Some(path)));
            }
        }
        Ok((info, None))
    }

    pub fn resolve(&self, id: ModelId) -> Result<Option<PathBuf>> {
        Ok(self.inspect(id, None)?.1)
    }

    /// Disconnect borrowed weights without touching the source. Never pass
    /// a fallback path to the OS, even when the inventory changed since the
    /// user confirmed a removal.
    pub fn remove(&self, id: ModelId, borrowed: bool) -> Result<()> {
        self.remove_with(id, borrowed, super::trash::recycle)
    }

    fn remove_with(
        &self,
        id: ModelId,
        borrowed: bool,
        recycle: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<()> {
        let spec = id.spec().ok_or(SpeechError::Model)?;
        let (info, path) = self.inspect(id, None)?;
        let path = path.ok_or(SpeechError::Missing(id.as_str()))?;
        if info.borrowed != borrowed || (!borrowed && path != self.dir.join(&spec.filename)) {
            return Err(SpeechError::Path);
        }
        let mark = self.fallback.is_some() && metadata(&self.marker(id))?.is_none();
        if mark {
            self.set_detached(id, true)?;
        }
        if !borrowed && let Err(e) = recycle(&path) {
            if mark {
                self.set_detached(id, false)?;
            }
            return Err(e.into());
        }
        Ok(())
    }

    pub fn verified(&self, id: ModelId, cancel: &AtomicBool) -> Result<Option<PathBuf>> {
        Ok(self.inspect(id, Some(cancel))?.1)
    }

    fn inventory(&self, verify: Option<&AtomicBool>) -> Result<Vec<ModelInfo>> {
        CATALOG
            .iter()
            .map(|spec| spec.id)
            .chain([ModelId::Openai])
            .map(|id| self.inspect(id, verify).map(|p| p.0))
            .collect()
    }

    /// Cheap inventory based on the file size and format signature.
    pub fn list(&self) -> Result<Vec<ModelInfo>> {
        self.inventory(None)
    }

    /// Stream every local file through SHA-256. Run on a background worker.
    pub fn verified_list(&self, cancel: &AtomicBool) -> Result<Vec<ModelInfo>> {
        self.inventory(Some(cancel))
    }

    pub fn models(&self, id: ModelId, silence: bool, separate: bool) -> Result<Models> {
        if matches!(id, ModelId::Silero | ModelId::Sortformer | ModelId::Openai) {
            return Err(SpeechError::Model);
        }
        Ok(Models {
            id,
            speech: self.resolve(id)?.ok_or(SpeechError::Missing(id.as_str()))?,
            silero: if silence {
                self.resolve(ModelId::Silero)?
            } else {
                None
            },
            sortformer: if separate {
                self.resolve(ModelId::Sortformer)?
            } else {
                None
            },
        })
    }

    /// The caller supplies the concatenated bodies in catalog order.
    /// No partial, oversized, canceled or unverified file can replace the model.
    pub fn install_from(
        &self,
        id: ModelId,
        mut source: impl Read,
        cancel: &AtomicBool,
        mut progress: impl FnMut(f64, f64),
    ) -> Result<()> {
        check(cancel)?;
        if id == ModelId::Openai || self.verified(id, cancel)?.is_some() {
            progress(1.0, 0.0);
            return Ok(());
        }
        let spec = id.spec().ok_or(SpeechError::Model)?;
        self.writable()?;
        let mut tmp = tempfile::Builder::new()
            .prefix(&format!("{}.", spec.filename))
            .suffix(".partial")
            .tempfile_in(&self.dir)?;
        let mut buffer = vec![0; 1024 * 1024];
        let mut bytes = 0u64;
        let mut hash = Sha256::new();
        let mut last = Instant::now();
        let mut checkpoint = 0;
        let mut speed = 0.0;
        loop {
            check(cancel)?;
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > spec.bytes {
                return Err(SpeechError::Checksum);
            }
            hash.update(&buffer[..n]);
            tmp.write_all(&buffer[..n])?;
            let elapsed = last.elapsed();
            if elapsed >= Duration::from_millis(300) && bytes < spec.bytes {
                let current = (bytes - checkpoint) as f64 / elapsed.as_secs_f64();
                speed = if speed == 0.0 {
                    current
                } else {
                    speed * 0.65 + current * 0.35
                };
                progress(bytes as f64 / spec.bytes as f64, speed);
                checkpoint = bytes;
                last = Instant::now();
            }
        }
        if bytes != spec.bytes || format!("{:x}", hash.finalize()) != spec.sha256 {
            return Err(SpeechError::Checksum);
        }
        tmp.as_file().sync_all()?;
        check(cancel)?;
        tmp.persist(self.dir.join(&spec.filename))
            .map_err(|err| err.error)?;
        progress(1.0, 0.0);
        Ok(())
    }
}

impl Runtime {
    /// Resolve CUDA only for Windows GigaAM v4 meetings. Any unverified or
    /// incomplete pack leaves the standard Vulkan/CPU bundle available.
    pub fn for_model(store: &ModelStore, id: ModelId, kind: Kind) -> Result<(Self, Backend)> {
        if !id.supports(kind) || id == ModelId::Openai {
            return Err(SpeechError::Model);
        }
        let mut policy = store.preferred_backend(id, kind);
        if policy == Backend::Cuda {
            if let Ok(runtime) = Self::verified(&store.cuda_path())
                && runtime.devices().is_ok_and(|devices| {
                    devices
                        .iter()
                        .any(|d| d.gpu && d.kind.eq_ignore_ascii_case("cuda"))
                })
            {
                return Ok((runtime, policy));
            }
            policy = Backend::Vulkan;
        }
        Ok((
            Self::verified_for(&Self::bundled_dir()?, kind, policy)?,
            policy,
        ))
    }
}

#[cfg(test)]
mod removal_tests {
    use super::*;
    #[test]
    fn fallback_stays_read_only_even_when_local_model_changes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("Test");
        let origin = root.path().join("Regular");
        fs::create_dir(&origin)?;
        let id = ModelId::Silero;
        let spec = id.spec().unwrap();
        let source = origin.join(&spec.filename);
        fs::write(&source, b"GGUF")?;
        File::options()
            .write(true)
            .open(&source)?
            .set_len(spec.bytes)?;
        let store = ModelStore::new(&dir).with_fallback(&origin)?;
        assert!(store.remove_with(id, false, |_| unreachable!()).is_err());
        store.remove_with(id, true, |_| unreachable!())?;
        assert!(store.resolve(id)?.is_none() && source.is_file());
        store.set_detached(id, false)?;
        let local = dir.join(&spec.filename);
        fs::copy(&source, &local)?;
        assert!(store.remove_with(id, true, |_| unreachable!()).is_err());
        assert!(
            store
                .remove_with(id, false, |_| Err(
                    std::io::ErrorKind::PermissionDenied.into()
                ))
                .is_err()
        );
        assert!(local.exists() && !store.marker(id).exists());
        store.remove_with(id, false, |path| {
            assert_eq!(path, local);
            fs::rename(path, root.path().join("test-trash"))
        })?;
        assert!(store.resolve(id)?.is_none() && source.is_file());
        store.set_detached(id, false)?;
        assert_eq!(store.resolve(id)?, Some(source));
        Ok(())
    }
}
