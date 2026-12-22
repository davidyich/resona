use super::{
    Location, ManagedFile, copy_digest, digest, directory, file, read_marker, save_location,
    saved_location, verify_path,
};
use crate::{
    Error, Library, Result,
    storage::Storage,
    sync::{portable_settings, sanitize_settings},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

/// A library root, or an Electron profile pointing at one. Resolving a source
/// never uses the Documents default or takes a writer lease in Electron.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    selected: PathBuf,
    root: PathBuf,
    marker: Option<String>,
    protected: bool,
}

impl ImportSource {
    pub fn from_folder(selected: &Path) -> Result<Self> {
        if !selected.is_absolute() || !directory(selected, false)? {
            return Err(Error::Inconsistent);
        }
        let root = if super::info(&selected.join(super::POINTER))?.is_some() {
            super::library_location(selected, None)?
        } else if file(&selected.join(super::MARKER))?.is_none()
            && directory(&selected.join("vault"), false)?
        {
            selected.join("vault")
        } else {
            selected.to_owned()
        };
        if !directory(&root, false)? {
            return Err(Error::Inconsistent);
        }
        let root = root.canonicalize()?;
        let marker = file(&root.join(super::MARKER))?
            .map(|_| read_marker(&root))
            .transpose()?;
        let master = super::optional(&root.join("master.key"), 32768)?;
        if master
            .as_deref()
            .is_some_and(|data| data.starts_with(super::super::LEGACY))
        {
            return Err(Error::LegacyImport);
        }
        let protected = master.is_some()
            || file(&root.join("settings.box"))?.is_some()
            || file(&root.join(".resona-recovery"))?.is_some();
        if !protected && marker.is_none() && file(&root.join("settings.json"))?.is_none() {
            return Err(Error::Inconsistent);
        }
        Ok(Self {
            selected: selected.to_owned(),
            root,
            marker,
            protected,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn protected(&self) -> bool {
        self.protected
    }
}

impl Library {
    fn active_location(&self, profile: &Path) -> Result<Location> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        let current = saved_location(profile)?.ok_or(Error::Changed)?;
        current.verify()?;
        if current.path.canonicalize()? != self.root().canonicalize()? {
            return Err(Error::Changed);
        }
        Ok(current)
    }

    pub fn previous_library(profile: &Path) -> Result<Option<PathBuf>> {
        Ok(saved_location(profile)?.and_then(|location| location.previous.map(|loc| loc.path)))
    }

    pub fn library_history(profile: &Path) -> Result<Vec<PathBuf>> {
        let current = saved_location(profile)?;
        Ok(current.as_ref().map_or_else(Vec::new, |current| {
            std::iter::successors(current.previous.as_deref(), |loc| loc.previous.as_deref())
                .map(|loc| loc.path.clone())
                .collect()
        }))
    }

    /// The most recent copy and the independent Test folder remain selectable
    /// even if the user has imported multiple libraries in a row.
    #[cfg(feature = "test-channel")]
    pub fn test_workspace(profile: &Path) -> Result<(bool, Option<PathBuf>)> {
        let Some(current) = saved_location(profile)? else {
            return Ok((false, None));
        };
        let copied = current.is_copy(profile);
        let other =
            std::iter::successors(current.previous.as_deref(), |loc| loc.previous.as_deref())
                .find(|loc| loc.is_copy(profile) != copied);
        Ok((copied, other.map(|loc| loc.path.clone())))
    }

    /// The profile owner is leaving Original. If unpinning Original fails,
    /// put back the exact local selection, including its order of older copies.
    #[cfg(feature = "test-channel")]
    pub fn leave_original(profile: &Path, source_profile: &Path, copy: bool) -> Result<()> {
        let (was_copy, other) = Self::test_workspace(profile)?;
        if was_copy == copy {
            return crate::select_preview(profile, source_profile, false);
        }
        let previous =
            super::optional(&profile.join(super::POINTER), 65536)?.ok_or(Error::Changed)?;
        Self::restore_previous_library(profile, &other.ok_or(Error::Changed)?)?;
        if let Err(error) = crate::select_preview(profile, source_profile, false) {
            super::atomic(&profile.join(super::POINTER), &previous, true)?;
            return Err(error);
        }
        Ok(())
    }

    /// Activate the previous folder on the next launch. Keep the current
    /// folder and its marker so that switching can be reversed again.
    pub fn activate_previous_library(&self, profile: &Path, selected: &Path) -> Result<()> {
        Self::switch_to_previous(profile, self.active_location(profile)?, selected)
    }

    /// Recover from a failed launch. The caller must own the profile lock.
    pub fn restore_previous_library(profile: &Path, selected: &Path) -> Result<()> {
        let current = saved_location(profile)?.ok_or(Error::Changed)?;
        Self::switch_to_previous(profile, current, selected)
    }

    fn switch_to_previous(profile: &Path, mut current: Location, selected: &Path) -> Result<()> {
        let mut cursor = &mut current.previous;
        let mut previous = loop {
            let at_target = cursor.as_ref().is_some_and(|loc| loc.path == selected);
            if at_target {
                let mut next = cursor.take().ok_or(Error::Changed)?;
                *cursor = next.previous.take();
                break next;
            }
            cursor = &mut cursor.as_mut().ok_or(Error::Changed)?.previous;
        };
        previous.verify()?;
        let _lease = super::super::lease::WriteLease::claim(&previous.path)?;
        match Self::open(&previous.path) {
            // Protected data can be authenticated by the normal launch flow.
            Err(Error::Locked) => {}
            result => {
                result?;
            }
        }
        // A readable library and a valid lease do not guarantee that the
        // next writer can create files in the library.
        drop(tempfile::tempfile_in(&previous.path)?);
        previous.verify()?;
        previous.previous = Some(Box::new(current));
        save_location(profile, &previous)
    }

    /// Verify a private copy before committing the profile pointer. A writer
    /// for the old library remains valid until the caller closes the app.
    pub fn import_library_copy(
        &self,
        profile: &Path,
        source: &ImportSource,
        password: Option<&str>,
    ) -> Result<()> {
        self.import_library_copy_using(profile, source, password, self.settings(), copy_digest)
    }

    /// First launch can supply a draft without initializing the empty vault.
    pub fn import_at_setup(
        &self,
        profile: &Path,
        source: &ImportSource,
        password: Option<&str>,
        defaults: &Value,
    ) -> Result<()> {
        self.import_library_copy_using(profile, source, password, defaults, copy_digest)
    }

    fn import_library_copy_using(
        &self,
        profile: &Path,
        source: &ImportSource,
        password: Option<&str>,
        defaults: &Value,
        mut transfer: impl FnMut(&mut fs::File, &mut fs::File) -> Result<[u8; 32]>,
    ) -> Result<()> {
        let current = self.active_location(profile)?;
        let profile_root = profile.canonicalize()?;
        let current_root = current.path.canonicalize()?;
        if [profile_root.as_path(), current_root.as_path()]
            .iter()
            .any(|path| path.starts_with(source.root()) || source.root().starts_with(path))
        {
            return Err(Error::Inconsistent);
        }
        if ImportSource::from_folder(&source.selected)? != *source {
            return Err(Error::Changed);
        }
        let password = if source.protected() {
            Some(
                password
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(Error::Locked)?,
            )
        } else {
            None
        };
        let mut original = Library::load(Storage::open(source.root(), false, password)?)?;
        let names = original.managed_files()?;
        if original.entries.is_empty() && original.deleted.is_empty() && names.is_empty() {
            return Err(Error::Inconsistent);
        }
        if original
            .storage
            .master
            .as_deref()
            .is_some_and(|key| key.starts_with(super::super::LEGACY))
        {
            return Err(Error::Changed);
        }
        let files = names
            .iter()
            .filter(|name| !name.starts_with("digest-"))
            .map(|name| ManagedFile::new(source.root(), name.clone()))
            .collect::<Result<Vec<_>>>()?;
        let staged = tempfile::Builder::new()
            .prefix("Imported library ")
            .tempdir_in(profile)?;
        // Never stage raw Electron settings, even if the process is interrupted.
        // Use the source library’s normal storage format for the filtered copy.
        let mut destination = Storage::open(staged.path(), true, None)?;
        destination.key = original.storage.key.clone();
        let mut settings = Self::import_preferences(defaults, &mut original)?;
        if let Some(fields) = settings.get_mut("importedArchive") {
            // The import password has already opened the source. Store only
            // whether the copy can also unlock this particular archive.
            fields["reuseLocal"] = (fields["encrypted"] == true
                && password.is_some_and(|pass| {
                    original.settings()["keys"]["passphrase"].as_str() == Some(pass)
                }))
            .into();
        }
        destination.write_json("settings", &settings)?;
        // Keep only per-recording ancestors, keyed by the original archive
        // identity. Without them a one-sided edit looks like two concurrent edits.
        let mut history = Vec::new();
        for file in files.iter().filter(|item| item.name.starts_with("sync-")) {
            let name = file
                .name
                .strip_suffix(".json")
                .or_else(|| file.name.strip_suffix(".box"))
                .ok_or(Error::Inconsistent)?;
            let mut state = original.storage.read_json(name)?;
            if let Some(revisions) = state.get_mut("revisions").and_then(Value::as_object_mut) {
                revisions.retain(|id, rev| {
                    crate::entry::uuid(id) && rev.as_str().is_some_and(|s| crate::sync::hex(s, 64))
                });
                if !revisions.is_empty() {
                    destination
                        .write_json(name, &json!({"revisions": std::mem::take(revisions)}))?;
                }
            }
            history.push(name);
        }
        drop(destination);
        for item in &files {
            if item.name.starts_with("sync-")
                || matches!(item.name.as_str(), "settings.box" | "settings.json")
            {
                continue;
            }
            let original = verify_path(source.root(), &item.name, false)?;
            item.verify(&original)?;
            let target = verify_path(staged.path(), &item.name, true)?;
            let mut output = fs::File::options()
                .write(true)
                .create_new(true)
                .open(target)?;
            let expected = transfer(&mut fs::File::open(original)?, &mut output)?;
            output.sync_all()?;
            drop(output);
            if digest(staged.path(), &item.name)? != expected {
                return Err(Error::Changed);
            }
        }
        if original.managed_files()? != names
            || ImportSource::from_folder(&source.selected)? != *source
        {
            return Err(Error::Changed);
        }
        for item in &files {
            item.verify(&verify_path(source.root(), &item.name, false)?)?;
        }

        original.storage.assert_current()?;
        original.storage.check_revision("settings")?;
        for name in history {
            original.storage.check_revision(name)?;
        }
        super::atomic(
            &staged.path().join(super::MARKER),
            uuid::Uuid::new_v4().to_string().as_bytes(),
            false,
        )?;
        // Run the writer startup path while a failure can still discard the copy.
        let opened = Library::open_exclusive(staged.path(), || match password {
            Some(password) => Library::open_writable_with_password(staged.path(), password),
            None => Library::open_writable(staged.path()),
        })?;
        let mut destination = Location::identify(opened.root())?;
        destination.imported = Some(true);
        destination.previous = Some(Box::new(self.active_location(profile)?));
        save_location(profile, &destination)?;
        let _ = staged.keep();
        Ok(())
    }

    fn import_preferences(defaults: &Value, source: &mut Library) -> Result<Value> {
        // Loading fills some absent settings with defaults. Use the same on-disk
        // revision so that only preferences actually saved in Electron win.
        let settings = if let Some(revision) = source.storage.revisions.get("settings").copied() {
            let settings = source.storage.read_json("settings")?;
            if source.storage.revisions.get("settings") != Some(&revision) {
                return Err(Error::Changed);
            }
            settings
        } else {
            json!({})
        };
        import_settings(defaults, &settings, source.encrypted())
    }
}

fn import_settings(local: &Value, source: &Value, protected: bool) -> Result<Value> {
    // Retain the current device's controls and onboarding state.
    let mut preferences = scalar_fields(local, &["handsFreeHotkey", "hotkey", "micId"], &[]);
    for key in ["listen", "modelsReviewed", "onboarded"] {
        if local[key].is_boolean() {
            preferences[key] = local[key].clone();
        }
    }
    if local["meetingKeys"].is_object() {
        preferences["meetingKeys"] =
            scalar_fields(&local["meetingKeys"], &["start", "pause", "stop"], &[]);
    }
    if matches!(
        local["notificationSeconds"].as_str(),
        Some("5" | "10" | "20")
    ) {
        preferences["notificationSeconds"] = local["notificationSeconds"].clone();
    }
    for input in [local, source] {
        let portable = portable_settings(input);
        // Earlier Electron libraries may predate individual sections.
        if let Some(order) = input["sectionOrder"].as_array() {
            let mut ids = Vec::new();
            for id in order
                .iter()
                .filter_map(Value::as_str)
                .chain(crate::preferences::SECTIONS.iter().copied())
            {
                if crate::preferences::SECTIONS.contains(&id) && !ids.contains(&id) {
                    ids.push(id);
                }
            }
            preferences["sectionOrder"] = json!(ids);
        }
        for (key, value) in portable.as_object().unwrap() {
            match key.split_once('.') {
                Some((
                    group @ ("models" | "assistantModels" | "effort" | "assistantEffort"),
                    provider,
                )) => {
                    preferences[group][provider] = value.clone();
                }
                Some((period @ ("daily" | "weekly"), field))
                    if !value.is_null() || input["schedules"][period].get(field).is_some() =>
                {
                    preferences["schedules"][period][field] = value.clone();
                }
                None if matches!(
                    key.as_str(),
                    "accent"
                        | "analysisPrompt"
                        | "assistantProvider"
                        | "autoTranscribe"
                        | "calendarView"
                        | "cleanupModel"
                        | "cleanupPrompt"
                        | "cleanupProvider"
                        | "cloudModel"
                        | "dictationInsertion"
                        | "glass"
                        | "language"
                        | "meetingsEnabled"
                        | "objectMode"
                        | "pinned"
                        | "provider"
                        | "quietMinutes"
                        | "quitToTray"
                        | "separate"
                        | "showCalendar"
                        | "showDictations"
                        | "showObjects"
                        | "showTasks"
                        | "showVocabulary"
                        | "silence"
                        | "summaryPrompt"
                        | "taskStatuses"
                        | "theme"
                        | "topicStyles"
                        | "uiLanguage"
                        | "vocabulary"
                        | "voiceNotesEnabled"
                ) =>
                {
                    preferences[key] = value.clone();
                }
                _ => {}
            }
        }
        for (model, chosen) in [
            ("meeting", "meetingChosen"),
            ("dictation", "dictationChosen"),
        ] {
            // Both clients also support the legacy GigaAM v3 model, which
            // the sync allowlist omits.
            if portable.get(model).is_some() || input[model] == "gigaam" {
                preferences[model] = input[model].clone();
                if let Some(value) = portable.get(chosen) {
                    preferences[chosen] = value.clone();
                } else if input[chosen].is_null() {
                    preferences[chosen] = true.into();
                }
            }
        }
        let assistant = portable["assistantProvider"].as_str().unwrap_or("openai");
        if input["assistantModel"]
            .as_str()
            .is_some_and(|s| s.encode_utf16().count() <= 200)
        {
            preferences["assistantModels"][assistant] = input["assistantModel"].clone();
        }
        let excluded = json!({"excludedCustomTypes": input["excludedAnalysisTypes"]});
        if sanitize_settings(&excluded)
            .get("excludedCustomTypes")
            .is_some()
        {
            preferences["excludedAnalysisTypes"] = input["excludedAnalysisTypes"].clone();
        }
    }
    let assistant = preferences["assistantProvider"]
        .as_str()
        .unwrap_or("openai");
    if let Some(model) = preferences["assistantModels"].get(assistant).cloned() {
        preferences["assistantModel"] = model;
    }
    // Keep the cloud model choice for later manual use. This copy carries no
    // credentials and cannot opt the device into automatic cloud processing.
    if preferences["meeting"] == "openai" {
        preferences["autoTranscribe"] = false.into();
    }
    for period in ["daily", "weekly"] {
        if preferences["schedules"].get(period).is_some() {
            preferences["schedules"][period]["enabled"] = false.into();
            preferences["schedules"][period]["since"] = 0.into();
        }
    }
    if let Some(draft) = archive_draft(source) {
        preferences["importedArchive"] = draft;
    }
    preferences["repo"] = "".into();
    preferences["syncEndpoint"] = "".into();
    preferences["autoSync"] = false.into();
    preferences["audio"] = false.into();
    preferences["markdownObjects"] = (!protected && source["markdownObjects"] == true).into();
    if let Some(spaces) = source["taskSpaces"].as_array() {
        preferences["taskSpaces"] = spaces
            .iter()
            .filter_map(|space| {
                let name = space["name"].as_str()?.trim();
                let tags = imported_tags(&space["tags"])?;
                (!name.is_empty()
                    && name.encode_utf16().count() <= 48
                    && !name.chars().any(char::is_control)
                    && !tags.is_empty())
                .then(|| json!({"name":name, "tags":tags}))
            })
            .collect();
    }
    if let Some(events) = source["events"].as_array() {
        preferences["events"] = events.iter().filter_map(import_event).collect();
    }
    if !source["recipes"].is_null() {
        let recipes = source["recipes"].as_array().ok_or(Error::Inconsistent)?;
        let mut manual = Vec::with_capacity(recipes.len());
        for value in recipes {
            if !value.is_object() {
                return Err(Error::Inconsistent);
            }
            let mut recipe = scalar_fields(
                value,
                &["id", "title", "prompt", "range", "from", "to", "time"],
                &["days", "weekday"],
            );
            if value["types"]
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_string))
            {
                recipe["types"] = value["types"].clone();
            }
            recipe["repeat"] = "manual".into();
            recipe["since"] = 0.into();
            manual.push(recipe);
        }
        preferences["recipes"] = manual.into();
    }
    Ok(preferences)
}

// Keep the draft outside the active connection and the sync allowlist.
// The destination is displayed for review before a token can be supplied.
fn archive_draft(input: &Value) -> Option<Value> {
    let name = input["repo"].as_str()?.trim();
    let (provider, repo, endpoint) = match input.get("syncProvider").and_then(Value::as_str) {
        Some("cloudflare") => {
            let endpoint = input["syncEndpoint"].as_str()?.trim();
            if !crate::sync::Cloudflare::valid_endpoint(endpoint, name) {
                return None;
            }
            let origin = url::Url::parse(endpoint)
                .ok()?
                .origin()
                .ascii_serialization();
            ("cloudflare", name.to_owned(), origin)
        }
        None | Some("github") => ("github", crate::sync::repository(name).ok()?, String::new()),
        _ => return None,
    };
    let minutes = match input["syncMinutes"].as_u64() {
        Some(n @ (2 | 5 | 10 | 1440)) => n,
        _ => 2,
    };
    Some(json!({
        "syncProvider": provider, "repo": repo, "syncEndpoint": endpoint,
        "encrypted": input["encrypted"] != false, "audio": input["audio"] == true,
        "syncMinutes": if input["autoSync"] == true { minutes } else { 0 }
    }))
}

fn scalar_fields(input: &Value, strings: &[&str], integers: &[&str]) -> Value {
    let mut fields = json!({});
    for &key in strings {
        if input[key].is_string() {
            fields[key] = input[key].clone();
        }
    }
    for &key in integers {
        if input[key].is_i64() {
            fields[key] = input[key].clone();
        }
    }
    fields
}

fn imported_tags(value: &Value) -> Option<Vec<&str>> {
    let list = value.as_array()?;
    if list.len() > 24 {
        return None;
    }
    list.iter()
        .map(|value| {
            let tag = value.as_str()?.trim();
            (!tag.is_empty()
                && !tag.contains(',')
                && tag.encode_utf16().count() <= 48
                && !tag.chars().any(char::is_control))
            .then_some(tag)
        })
        .collect()
}

fn import_event(value: &Value) -> Option<Value> {
    let details = |event: &Value| {
        let start = event["start"].as_i64()?;
        let end = event["end"].as_i64()?;
        let title = event["title"].as_str()?;
        if start >= end || title.trim().is_empty() {
            return None;
        }
        let mut fields = json!({"title": title, "start": start, "end": end});
        if let Some(tags) = imported_tags(&event["tags"]) {
            fields["tags"] = json!(tags);
        }
        Some(fields)
    };
    let id = value["id"].as_str().filter(|id| !id.trim().is_empty())?;
    let mut event = details(value)?;
    event["id"] = id.into();
    if let Some(rule) = value.get("recurrence").filter(|rule| rule.is_object()) {
        let mut clean = scalar_fields(rule, &["frequency"], &["interval", "ordinal"]);
        for key in ["weekdays", "monthDays"] {
            if rule[key]
                .as_array()
                .is_some_and(|days| days.iter().all(Value::is_i64))
            {
                clean[key] = rule[key].clone();
            }
        }
        clean["end"] = scalar_fields(&rule["end"], &["type", "date"], &["count"]);
        event["recurrence"] = clean;
        if let Some(exceptions) = value["exceptions"].as_object() {
            event["exceptions"] = Value::Object(
                exceptions
                    .iter()
                    .filter_map(|(date, edit)| {
                        if date.len() != 10
                            || !date.bytes().enumerate().all(|(i, b)| {
                                if matches!(i, 4 | 7) {
                                    b == b'-'
                                } else {
                                    b.is_ascii_digit()
                                }
                            })
                        {
                            return None;
                        }
                        let clean = if edit.is_null() {
                            Value::Null
                        } else {
                            details(edit)?
                        };
                        Some((date.clone(), clean))
                    })
                    .collect(),
            );
        }
    }
    Some(event)
}
