use super::{
    Issue, Job, Result,
    cache::{self, Cache, Entry},
    feed::Feed,
    release::{self, Release},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::Ordering,
};

#[derive(Debug)]
pub(super) enum Offer {
    Current(Release),
    Available(Release, i64),
    Ready(Entry),
}

impl Cache {
    pub fn restore(&self, job: &Job) -> Result<Option<Entry>> {
        let mut entries = self.prune()?;
        entries.sort_by(|a, b| b.release.version.cmp(&a.release.version));
        for entry in entries.into_iter().filter(Entry::offline) {
            match verify(&entry, job) {
                Ok(()) => return Ok(Some(entry)),
                Err(Issue::Checksum) => {
                    let _ = entry.remove();
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
    pub fn latest(&self, feed: &mut dyn Feed, job: &Job) -> Result<Release> {
        let mut buf = Vec::new();
        let data = feed
            .stream(None, job, &mut |bytes| {
                if buf.len() + bytes.len() > 8 * 1024 * 1024 {
                    return Err(Issue::Package);
                }
                buf.extend_from_slice(bytes);
                job.check()
            })
            .and_then(|_| serde_json::from_slice(&buf).map_err(|_| Issue::Network));
        job.check()?;
        release::latest(&data?, self.platform)
    }

    pub fn check(&self, feed: &mut dyn Feed, job: &Job) -> Result<Offer> {
        let mut latest = match self.latest(feed, job) {
            Err(Issue::Network) => {
                return self.restore(job)?.map(Offer::Ready).ok_or(Issue::Network);
            }
            other => other?,
        };
        let checked_at = cache::now();
        let mut ready = None;
        for mut entry in self.prune()? {
            job.check()?;
            if ready.is_none()
                && latest.version == entry.release.version
                && latest.asset == entry.release.asset
            {
                match verify(&entry, job) {
                    Ok(()) => {
                        entry.release = latest.clone();
                        entry.checked_at = checked_at;
                        entry.write(self.key(true).as_deref())?;
                        ready = Some(entry);
                        continue;
                    }
                    Err(Issue::Checksum) => (),
                    Err(e) => return Err(e),
                }
            }
            let _ = entry.remove();
        }
        if latest.version <= self.installed {
            if latest.version != self.installed {
                latest.notes.clear();
            }
            return Ok(Offer::Current(latest));
        }
        if let Some(entry) = ready {
            Ok(Offer::Ready(entry))
        } else {
            Ok(Offer::Available(latest, checked_at))
        }
    }
    pub fn download(
        &self,
        release: Release,
        checked_at: i64,
        feed: &mut dyn Feed,
        job: &Job,
    ) -> Result<Entry> {
        job.check()?;
        let mut entry = self.begin(release, checked_at)?;
        let result = (|| {
            let part = entry.directory.join("download.part");
            let mut out = fs::File::create_new(&part)?;
            let asset = entry.asset();
            let mut digest = Sha256::new();
            let mut total = 0;
            feed.stream(Some(asset.id), job, &mut |block| {
                job.check()?;
                total += block.len() as u64;
                if total > asset.size {
                    return Err(Issue::Checksum);
                }
                digest.update(block);
                out.write_all(block)?;
                job.percent
                    .store((100 * total / asset.size).min(99) as u8, Ordering::Relaxed);
                Ok(())
            })?;
            job.check()?;
            if total != asset.size || !matches_digest(digest, &asset.digest) {
                return Err(Issue::Checksum);
            }
            out.sync_all()?;
            drop(out);
            quarantine(&part)?;
            job.check()?;
            fs::rename(&part, entry.file())?;
            entry.complete = true;
            entry.write(self.key(true).as_deref())?;
            job.check()?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = entry.remove();
            return Err(error);
        }
        Ok(entry)
    }
}

fn matches_digest(hash: Sha256, digest: &str) -> bool {
    digest
        .strip_prefix("sha256:")
        .is_some_and(|s| s == hex::encode(hash.finalize()))
}

pub(super) fn quarantine(part: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let mut zone = part.as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    }
    #[cfg(target_os = "macos")]
    {
        let tag = format!("0081;{:x};Resona;", cache::now() / 1000);
        let status = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", &tag])
            .arg(part)
            .status()?;
        if !status.success() {
            return Err(Issue::Disk);
        }
    }
    Ok(())
}

pub(super) fn verify(entry: &Entry, job: &Job) -> Result<()> {
    job.check()?;
    let path = entry.file();
    let asset = entry.asset();
    let valid = entry.directory.parent().is_some_and(|dir| {
        cache::regular(dir)
            .ok()
            .flatten()
            .is_some_and(|m| m.is_dir())
    }) && cache::regular(&entry.directory)
        .ok()
        .flatten()
        .is_some_and(|m| m.is_dir())
        && cache::regular(&path)
            .ok()
            .flatten()
            .is_some_and(|m| m.is_file() && m.len() == asset.size);
    if !valid {
        return Err(Issue::Checksum);
    }
    let mut reader = fs::File::open(path).map_err(|_| Issue::Checksum)?;
    let mut block = vec![0; 128 * 1024];
    let mut digest = Sha256::new();
    let mut total = 0u64;
    loop {
        job.check()?;
        let n = reader.read(&mut block).map_err(|_| Issue::Checksum)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > asset.size {
            return Err(Issue::Checksum);
        }
        digest.update(&block[..n]);
    }
    if total != asset.size || !matches_digest(digest, &asset.digest) {
        return Err(Issue::Checksum);
    }
    job.check()
}
