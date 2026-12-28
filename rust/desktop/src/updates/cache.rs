//! Same marked cache, protected manifest and retention policy as
//! desktop/update-cache.ts. A manifest is never proof of its file's contents.
use super::{
    Issue, Result,
    release::{self, Asset, Platform, Release, TEST},
};
use hmac::{Hmac, Mac};
use semver::Version;
use serde_json::Value;
use sha2::Sha256;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const MARKER: &str = "resona-update-cache-v1";
const DAY: i64 = 86400000;
pub(super) fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

pub(crate) fn regular(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(io::Error::other("Reparse point"));
                }
            }
            if meta.is_symlink() {
                return Err(io::Error::other("Unexpected link"));
            }
            Ok(Some(meta))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn remove(path: &Path) -> io::Result<()> {
    if regular(path)?.is_some_and(|m| m.is_file()) {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) struct Cache {
    root: PathBuf,
    pub platform: Platform,
    pub installed: Version,
}
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub release: Release,
    pub directory: PathBuf,
    pub checked_at: i64,
    pub platform: Platform,
    pub complete: bool,
    pub authenticated: bool,
}
impl Entry {
    pub fn file(&self) -> PathBuf {
        self.directory.join(self.asset().name.as_str())
    }
    pub fn asset(&self) -> &Asset {
        self.release
            .asset
            .as_ref()
            .expect("cache entries always have a package")
    }
    pub fn offline(&self) -> bool {
        self.complete && self.authenticated && now() - self.checked_at <= 7 * DAY
    }

    pub fn remove(&self) -> Result<()> {
        if regular(self.directory.parent().ok_or(Issue::Disk)?)?.is_some_and(|m| m.is_dir())
            && regular(&self.directory)?.is_some_and(|m| m.is_dir())
        {
            for name in [
                "download.part",
                self.asset().name.as_str(),
                "package.json.part",
                "package.json",
            ] {
                remove(&self.directory.join(name))?;
            }
            // Never recurse: another program may have added files.
            let _ = fs::remove_dir(&self.directory);
        }
        Ok(())
    }

    // JSON.stringify order is part of the authentication protocol. Only notes
    // are free text, other strings here are canonical, validated ASCII.
    fn payload(&self) -> String {
        let a = self.asset();
        let r = &self.release;
        format!(
            r#"{{"owner":"{MARKER}","version":"{}","preview":{},"notes":{},"asset":{{"id":{},"name":"{}","size":{},"digest":"{}"}},"platform":"{}","checkedAt":{},"complete":{}}}"#,
            r.version,
            r.preview,
            Value::String(r.notes.clone()),
            a.id,
            a.name,
            a.size,
            a.digest,
            self.platform.code(),
            self.checked_at,
            self.complete
        )
    }
    fn mac(&self, key: &str) -> Hmac<Sha256> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
        mac.update(self.payload().as_bytes());
        mac
    }
    pub fn write(&mut self, key: Option<&str>) -> Result<()> {
        if !regular(&self.directory)?.is_some_and(|m| m.is_dir()) {
            return Err(Issue::Disk);
        }
        let mut body = self.payload();
        if let Some(key) = key {
            let hash = hex::encode(self.mac(key).finalize().into_bytes());
            body.pop();
            body.push_str(&format!(r#","authentication":"{hash}"}}"#));
        }
        let mut temp = tempfile::NamedTempFile::new_in(&self.directory)?;
        temp.write_all(body.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(self.directory.join("package.json"))
            .map_err(|_| Issue::Disk)?;
        self.authenticated = key.is_some();
        Ok(())
    }
    fn parse(directory: PathBuf, key: Option<&str>) -> Option<Self> {
        if !regular(&directory).ok()??.is_dir() {
            return None;
        }
        let path = directory.join("package.json");
        let meta = regular(&path).ok()??;
        if !meta.is_file() || meta.len() > 1024 * 1024 {
            return None;
        }
        let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        let version = release::version(value["version"].as_str()?)?;
        let preview = value["preview"].as_bool()?;
        let notes = value["notes"].as_str()?;
        let complete = value["complete"].as_bool()?;
        let checked_at = value["checkedAt"].as_i64()?;
        if value["owner"] != MARKER
            || TEST != preview
            || notes.encode_utf16().count() > 125000
            || !(1..=now() + 60_000).contains(&checked_at)
        {
            return None;
        }
        let platform = Platform::parse(value["platform"].as_str()?)?;
        let asset = Asset::parse(&value["asset"], platform.name(&version))?;
        let release = Release {
            version,
            preview,
            notes: notes.to_owned(),
            asset: Some(asset),
        };
        let mut entry = Self {
            directory,
            release,
            platform,
            checked_at,
            complete,
            authenticated: false,
        };
        if let Some(key) = key
            && let Some(auth) = value["authentication"]
                .as_str()
                .filter(|s| release::is_hash(s))
            && let Ok(raw) = hex::decode(auth)
        {
            entry.authenticated = entry.mac(key).verify_slice(&raw).is_ok();
        }
        Some(entry)
    }
}

impl Cache {
    pub fn new(profile: &Path, platform: Platform) -> Self {
        Self {
            root: profile.join(if TEST { "test-updates" } else { "updates" }),
            platform,
            installed: Version::parse(crate::profile::VERSION).expect("package version"),
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub fn key(&self, create: bool) -> Option<String> {
        use resona_library::Keychain;
        let path = self.root.join("authentication-key");
        if !regular(&self.root).ok()??.is_dir() {
            return None;
        }
        let keys = crate::profile::keychain(self.root.parent()?).ok()?;
        let encrypted = match regular(&path).ok()? {
            Some(meta) if meta.is_file() && meta.len() <= 16 * 1024 => fs::read(path).ok()?,
            None if create => {
                let secret = format!(
                    "{}{}",
                    uuid::Uuid::new_v4().simple(),
                    uuid::Uuid::new_v4().simple()
                );
                let encrypted = keys.encrypt_string(&secret).ok()?;
                let mut file = fs::File::create_new(path).ok()?;
                file.write_all(&encrypted).ok()?;
                file.sync_all().ok()?;
                encrypted
            }
            _ => return None,
        };
        keys.decrypt_string(&encrypted)
            .ok()
            .filter(|s| release::is_hash(s))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn key(&self, _create: bool) -> Option<String> {
        None
    }

    fn ensure_root(&self) -> Result<()> {
        match regular(&self.root)? {
            None => {
                let builder = &mut fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(&self.root)?;
            }
            Some(m) if m.is_dir() => (),
            _ => return Err(Issue::Disk),
        }
        Ok(())
    }

    /// Keep only the UTC date of the last successful startup check, outside sync.
    #[cfg(not(feature = "test-channel"))]
    pub fn needs_daily_check(&self, day: jiff::civil::Date) -> Result<bool> {
        self.ensure_root()?;
        let path = self.root.join("daily-check");
        if let Some(meta) = regular(&path)? {
            if !meta.is_file() || meta.len() > 64 {
                return Err(Issue::Disk);
            }
            return Ok(fs::read_to_string(path)? != day.to_string());
        }
        Ok(true)
    }

    #[cfg(not(feature = "test-channel"))]
    pub fn record_daily_check(&self, day: jiff::civil::Date) -> Result<()> {
        // Do not recreate a cache erased while the request was in flight.
        if !regular(&self.root)?.is_some_and(|meta| meta.is_dir()) {
            return Err(Issue::Disk);
        }
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        write!(file, "{day}")?;
        file.persist(self.root.join("daily-check"))
            .map_err(|_| Issue::Disk)?;
        Ok(())
    }

    pub fn begin(&self, release: Release, checked_at: i64) -> Result<Entry> {
        if release.asset.is_none() {
            return Err(Issue::Package);
        }
        self.ensure_root()?;
        let directory = tempfile::Builder::new()
            .prefix("package-")
            .rand_bytes(6)
            .tempdir_in(&self.root)?
            .keep();
        let mut entry = Entry {
            directory,
            platform: self.platform,
            release,
            checked_at,
            complete: false,
            authenticated: false,
        };
        if let Err(e) = entry.write(self.key(true).as_deref()) {
            let _ = fs::remove_dir(&entry.directory);
            return Err(e);
        }
        Ok(entry)
    }

    fn entries(&self, key: Option<&str>) -> Result<Vec<Entry>> {
        let Some(meta) = regular(&self.root)? else {
            return Ok(vec![]);
        };
        if !meta.is_dir() {
            return Err(Issue::Disk);
        }
        let mut all = Vec::new();
        for row in fs::read_dir(&self.root)? {
            let row = row?;
            let name = row.file_name();
            if name
                .to_str()
                .and_then(|s| s.strip_prefix("package-"))
                .is_some_and(|id| id.len() == 6 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
                && let Some(entry) = Entry::parse(row.path(), key)
            {
                all.push(entry);
            }
        }
        all.sort_by_key(|e| std::cmp::Reverse(e.checked_at));
        Ok(all)
    }
    pub fn prune(&self) -> Result<Vec<Entry>> {
        let mut keep = Vec::new();
        for entry in self.entries(self.key(false).as_deref())? {
            if !entry.complete
                || entry.release.version <= self.installed
                || now() - entry.checked_at > 30 * DAY
            {
                let _ = entry.remove();
            } else if entry.platform == self.platform {
                keep.push(entry);
            }
        }
        Ok(keep)
    }
    pub fn clear(&self) -> Result<()> {
        for entry in self.entries(None)? {
            entry.remove()?;
        }
        remove(&self.root.join("authentication-key"))?;
        remove(&self.root.join("daily-check"))?;
        let _ = fs::remove_dir(&self.root);
        Ok(())
    }
}
