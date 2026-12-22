use super::*;

impl Library {
    /// Stage only this library's managed files on the same volume. Removing
    /// the profile pointer is the commit point. Never delete a staging folder
    /// recursively: it can contain the only copy when a rename is interrupted.
    pub fn erase(&mut self, profile: &Path) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        let root = self.root().to_path_buf();
        let pointer = profile.join(POINTER);
        let location = optional(&pointer, 65536)?.ok_or(Error::Changed)?;
        if library_location(profile, None)?.canonicalize()? != root.canonicalize()?
            || self.storage.marker.is_none()
        {
            return Err(Error::Changed);
        }
        let items = self
            .managed_files()?
            .into_iter()
            .chain(std::iter::once(MARKER.to_owned()))
            .map(|name| ManagedFile::new(&root, name))
            .collect::<Result<Vec<_>>>()?;
        #[cfg(windows)]
        if items.iter().any(|item| item.meta.permissions().readonly()) {
            return Err(Error::Changed);
        }
        let stage = tempfile::Builder::new()
            .prefix(".resona-erase-")
            .tempdir_in(&root)?
            .keep();
        let mut moved = 0;
        let mut transfer = || -> Result<()> {
            for (i, item) in items.iter().enumerate() {
                let from = verify_path(&root, &item.name, false)?;
                let to = verify_path(&stage, &i.to_string(), false)?;
                item.verify(&from)?;
                if info(&to)?.is_some() {
                    return Err(Error::Changed);
                }
                fs::rename(from, &to)?;
                moved += 1;
                item.verify(&to)?;
            }
            if optional(&pointer, 65536)?.as_ref() != Some(&location) {
                return Err(Error::Changed);
            }
            fs::remove_file(&pointer)?;
            Ok(())
        };
        if let Err(error) = transfer() {
            let mut restored = true;
            for (i, item) in items[..moved].iter().enumerate().rev() {
                let restore = || -> Result<()> {
                    let from = verify_path(&stage, &i.to_string(), false)?;
                    let to = verify_path(&root, &item.name, false)?;
                    if info(&to)?.is_some() || file(&from)?.is_none() {
                        return Err(Error::Changed);
                    }
                    fs::rename(from, to)?;
                    Ok(())
                };
                restored &= restore().is_ok();
            }
            if !restored {
                self.storage.writable = false;
                return Err(Error::Inconsistent);
            }
            let _ = fs::remove_dir(&stage);
            return Err(error);
        }

        self.storage.writable = false;
        self.revision += 1;
        let mut dirs = BTreeSet::new();
        for (i, item) in items.iter().enumerate() {
            let path = verify_path(&stage, &i.to_string(), false)?;
            item.verify(&path)?;
            fs::remove_file(path)?;
            for dir in root
                .join(&item.name)
                .ancestors()
                .skip(1)
                .take_while(|d| *d != root)
            {
                dirs.insert(dir.to_path_buf());
            }
        }
        fs::remove_dir(stage)?;
        for dir in dirs.into_iter().rev() {
            if directory(&dir, false).unwrap_or(false) {
                let _ = fs::remove_dir(dir);
            }
        }
        Ok(())
    }
}
