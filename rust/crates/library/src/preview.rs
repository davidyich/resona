//! Test edits are stored in a separate workspace and only apply to the exact
//! source revision they were based on. Original media is always read-only.
#[cfg(feature = "test-channel")]
mod unlock;
use crate::{Error, Library, Result, Storage};
#[cfg(feature = "test-channel")]
use crate::{
    Keychain,
    crypto::{Key, hash},
    library_location, read_marker,
    storage::{atomic, directory, file, optional},
};
#[cfg(feature = "test-channel")]
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
#[cfg(feature = "test-channel")]
use sha2::Sha256;
use std::{collections::BTreeMap, path::Path};
#[cfg(feature = "test-channel")]
use std::{fs, path::PathBuf};
#[cfg(feature = "test-channel")]
pub(crate) use unlock::TestUnlock;

/// Display-only information from the original profile before Test restrictions
/// and local overrides. This is intentionally separate from persisted settings.
#[cfg(feature = "test-channel")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalArchive {
    pub repo: String,
    pub encrypted: bool,
    pub connected: bool,
    pub auto_sync: bool,
}

#[cfg(feature = "test-channel")]
impl OriginalArchive {
    fn from_source(settings: &Value) -> Self {
        let repo = settings["repo"].as_str().unwrap_or_default();
        Self {
            repo: repo.into(),
            encrypted: settings["encrypted"].as_bool().unwrap_or(true),
            connected: !repo.is_empty()
                && settings["keys"]["token"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()),
            auto_sync: settings["autoSync"] == true,
        }
    }
}

pub(crate) struct Preview {
    pub media: Storage,
    pub versions: BTreeMap<String, i64>,
    pub base: Value,
    #[cfg(feature = "test-channel")]
    pub archive: OriginalArchive,
}

fn restrict(prefs: &mut Value) -> Result<()> {
    for name in ["keys", "schedules"] {
        if prefs[name].is_null() {
            prefs[name] = json!({})
        }
        if !prefs[name].is_object() {
            return Err(Error::Inconsistent);
        }
    }
    for key in ["token", "passphrase"] {
        prefs["keys"][key] = "".into()
    }
    for key in ["autoSync", "audio", "cliEnabled", "markdownObjects"] {
        prefs[key] = false.into()
    }
    for key in ["onboarded", "modelsReviewed"] {
        prefs[key] = true.into()
    }
    prefs["repo"] = "".into();
    prefs["recipeRuns"] = json!({});
    if let Some(recipes) = prefs["recipes"].as_array_mut() {
        for recipe in recipes {
            if !recipe.is_object() {
                return Err(Error::Inconsistent);
            }
            recipe["repeat"] = "manual".into();
            recipe["since"] = 0.into();
        }
    }
    for period in ["daily", "weekly"] {
        let group = &mut prefs["schedules"][period];
        if !group.is_object() && !group.is_null() {
            return Err(Error::Inconsistent);
        }
        group["enabled"] = false.into();
        group["since"] = 0.into();
    }
    Ok(())
}

impl Preview {
    pub fn preferences(&self, local: Value) -> Result<Value> {
        let mut next = self.base.clone();
        let mut overrides = local.as_object().ok_or(Error::Inconsistent)?.clone();
        if let Some(Value::Object(keys)) = overrides.remove("keys") {
            let legacy = keys.contains_key("token");
            for (provider, value) in keys {
                if value.as_str().is_some_and(|s| !legacy || !s.is_empty()) {
                    next["keys"][&provider] = value
                }
            }
        }
        next.as_object_mut()
            .ok_or(Error::Inconsistent)?
            .extend(overrides);
        restrict(&mut next)?;
        Ok(next)
    }

    pub fn delta(&self, next: &mut Value) -> Result<Value> {
        restrict(next)?;
        let mut changes = next.clone();
        let map = changes.as_object_mut().ok_or(Error::Inconsistent)?;
        map.retain(|name, v| self.base.get(name) != Some(v));
        if let Some(Value::Object(keys)) = map.get_mut("keys") {
            keys.retain(|name, v| self.base["keys"].get(name) != Some(v));
        }
        Ok(changes)
    }
}

#[cfg(feature = "test-channel")]
fn original(profile: &Path) -> Result<(PathBuf, String)> {
    let path = library_location(profile, None)?;
    let id = read_marker(&path)?;
    if file(&path.join("settings.json"))?.is_none() && file(&path.join("settings.box"))?.is_none() {
        return Err(Error::Changed);
    }
    Ok((path, id))
}

#[cfg(feature = "test-channel")]
pub fn select_preview(test_profile: &Path, source_profile: &Path, enabled: bool) -> Result<()> {
    if !directory(test_profile, false)? {
        return Err(Error::Changed);
    }
    let selection = test_profile.join("preview-library");
    if enabled {
        if selected_preview(test_profile, source_profile)?.is_none() {
            let (_, id) = original(source_profile)?;
            atomic(&selection, id.as_bytes(), false)?;
        }
    } else if file(&selection)?.is_some() {
        fs::remove_file(selection)?;
    }
    Ok(())
}

#[cfg(feature = "test-channel")]
pub fn selected_preview(test_profile: &Path, source_profile: &Path) -> Result<Option<PathBuf>> {
    if !directory(test_profile, false)? {
        return Err(Error::Changed);
    }
    let Some(selection) = optional(&test_profile.join("preview-library"), 36)? else {
        return Ok(None);
    };
    let (path, id) = original(source_profile)?;
    if selection != id.as_bytes() {
        return Err(Error::Changed);
    }
    Ok(Some(path))
}

impl Library {
    #[cfg(feature = "test-channel")]
    pub fn preview(root: &Path, profile: &Path, password: Option<&str>) -> Result<Self> {
        Self::overlay(Storage::open(root, false, password)?, profile)
    }

    #[cfg(feature = "test-channel")]
    pub fn preview_with_keychain(root: &Path, profile: &Path, safe: &dyn Keychain) -> Result<Self> {
        Self::overlay(Storage::unlock(root, false, None, Some(safe))?, profile)
    }

    #[cfg(feature = "test-channel")]
    fn overlay(storage: Storage, profile: &Path) -> Result<Self> {
        let id = read_marker(&storage.root)?;
        if !directory(profile, false)?
            || profile
                .canonicalize()?
                .starts_with(storage.root.canonicalize()?)
            || file(&storage.path("settings"))?.is_none()
        {
            return Err(Error::Inconsistent);
        }
        let source = Self::load(storage)?;
        source.storage.assert_current()?;
        let key = if let Some(source) = &source.storage.key {
            let mut mac = Hmac::<Sha256>::new_from_slice(source.as_slice())
                .map_err(|_| Error::Authentication)?;
            mac.update(format!("resona/test/1/{id}").as_bytes());
            Some(Key::new(mac.finalize().into_bytes().into()))
        } else {
            None
        };
        let name = if let Some(key) = &key {
            format!("{id}-{}", &hash(key.as_slice())[..16])
        } else {
            id
        };
        let base = profile.join("previews");
        let target = base.join(name);
        let source_root = source.root().canonicalize()?;
        if source_root.starts_with(profile.canonicalize()?.join("previews")) {
            return Err(Error::Inconsistent);
        }
        directory(&base, true)?;
        directory(&target, true)?;
        let mut storage = Storage::open(&target, false, None)?;
        if storage.encrypted() || file(&target.join(".resona-library"))?.is_some() {
            return Err(Error::Inconsistent);
        }
        storage.key = key;
        storage.writable = true;
        let mut base = source.settings;
        let archive = OriginalArchive::from_source(&base);
        restrict(&mut base)?;
        let mut entries = source.entries;
        entries.retain(|_, entry| {
            !matches!(
                entry.status.as_str(),
                "recording" | "processing" | "importing"
            )
        });
        let versions = entries
            .iter()
            .map(|(id, e)| (id.clone(), e.updated_at))
            .collect();
        Self::load_into(
            storage,
            entries,
            Some(Box::new(Preview {
                media: source.storage,
                versions,
                base,
                archive,
            })),
        )
    }

    pub fn is_preview(&self) -> bool {
        self.preview.is_some()
    }

    #[cfg(feature = "test-channel")]
    pub fn original_archive(&self) -> Option<&OriginalArchive> {
        self.preview.as_ref().map(|p| &p.archive)
    }

    pub fn display_root(&self) -> &Path {
        self.preview
            .as_ref()
            .map_or_else(|| self.root(), |p| p.media.root.as_path())
    }

    pub(crate) fn ensure_primary(&self) -> Result<()> {
        if self.is_preview() {
            return Err(Error::ReadOnly);
        }
        Ok(())
    }

    pub(crate) fn original_version(&self, id: &str) -> Option<i64> {
        self.preview.as_ref()?.versions.get(id).copied()
    }

    pub(crate) fn media_storage(&self, id: &str) -> &Storage {
        if let Some(preview) = &self.preview
            && preview.versions.contains_key(id)
        {
            return &preview.media;
        }
        &self.storage
    }
}
