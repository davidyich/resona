use serde_json::{Value, json};
use std::{collections::BTreeMap, fs};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    Error, Library, Result,
    crypto::hash,
    media::managed_transcript,
    storage::{atomic, directory, file},
    topic::normalized,
};

fn slug(s: &str) -> String {
    let cleaned: String = s
        .nfkc()
        .map(|c| {
            if c.is_alphanumeric() || is_combining_mark(c) || matches!(c, '_' | '-') {
                c
            } else {
                ' '
            }
        })
        .collect();
    let short = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(38)
        .collect::<String>()
        .trim()
        .to_owned();
    if short.is_empty() {
        "Object".into()
    } else {
        short
    }
}

fn folder(topic: &Value) -> String {
    let kind = topic["type"].as_str().unwrap();
    if kind != "custom" {
        return kind.into();
    }
    let key = normalized(topic["customType"].as_str().unwrap());
    format!("custom-{}-{}", slug(&key), &hash(&key)[..16])
}

pub(crate) fn managed_dir(name: &str) -> bool {
    matches!(
        name,
        "person" | "project" | "term" | "fact" | "task" | "file" | "link"
    ) || name
        .strip_prefix("custom-")
        .and_then(|n| n.rsplit_once('-'))
        .is_some_and(|(s, h)| !s.is_empty() && crate::sync::hex(h, 16))
}

pub(crate) fn managed_file(name: &str) -> bool {
    name.strip_suffix(".md")
        .and_then(|n| n.rsplit_once("--resona-"))
        .is_some_and(|(s, h)| !s.is_empty() && crate::sync::hex(h, 16))
}

fn render(topic: &Value, by_id: &BTreeMap<&str, String>) -> String {
    let links: Vec<_> = topic["related"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| by_id.get(id.as_str()?))
        .map(|target| format!("[[{target}]]"))
        .collect();
    let kind = if topic["type"] == "custom" {
        &topic["customType"]
    } else {
        &topic["type"]
    };
    let aliases = topic["aliases"].as_array().cloned().unwrap_or_default();
    let mut content = format!(
        "---\ntype: {kind}\naliases: {}\nrelated: {}\n",
        json!(aliases),
        json!(links)
    );
    if let Some(url) = topic.get("url") {
        content.push_str(&format!("url: {url}\n"));
    }
    if let Some(f) = topic.get("file") {
        content.push_str(&format!(
            "filename: {}\nmime: {}\nbytes: {}\nfileId: {}\n",
            f["name"], f["mime"], f["size"], f["id"]
        ));
    }
    let title = topic["title"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let desc = topic["description"].as_str().unwrap_or_default();
    content.push_str(&format!("---\n\n# {title}\n\n{desc}\n"));
    content
}

impl Library {
    pub(crate) fn refresh_mirrors(&mut self) {
        if self.encrypted() || self.is_preview() {
            return;
        }
        let ids = self.entries.keys().cloned().collect::<Vec<_>>();
        for id in ids {
            self.refresh_transcript(&id)
        }
        if self.settings["markdownObjects"] == true {
            self.refresh_markdown()
        }
    }

    pub(crate) fn refresh_transcript(&mut self, id: &str) {
        self.transcript_errors.remove(id);
        if self.encrypted() || self.is_preview() {
            return;
        }
        let Some(entry) = self.get(id) else { return };
        if matches!(entry.status.as_str(), "recording" | "importing")
            || entry.extra.get("objectRecord") == Some(&Value::Bool(true))
        {
            return;
        }
        let save = || -> Result<()> {
            self.storage.assert_writable()?;
            let dir = self.root().join(id);
            directory(&dir, true)?;
            let path = dir.join("transcript.txt");
            let text = entry.readable_transcript();
            let exists = file(&path)?.is_some();
            if exists {
                if !managed_transcript(&path, id)? {
                    return Err(Error::Inconsistent);
                }
                if fs::read(&path)? == text.as_bytes() {
                    return Ok(());
                }
            }
            atomic(&path, text.as_bytes(), exists)
        };
        if save().is_err() {
            self.transcript_errors.insert(id.into());
        }
    }

    pub(crate) fn refresh_markdown(&mut self) {
        if self.encrypted() || self.is_preview() {
            return;
        }
        self.markdown_error = self.write_markdown().is_err();
    }

    fn write_markdown(&self) -> Result<()> {
        self.storage.assert_writable()?;
        let root = self.root().join("Objects");
        let mut files = BTreeMap::new();
        let mut ids = BTreeMap::new();
        if self.settings["markdownObjects"] == true {
            for e in self
                .entries()
                .into_iter()
                .filter(|e| e.status != "recording")
            {
                for topic in &e.objects {
                    let id = topic["id"].as_str().unwrap();
                    let key = hash(json!([e.id, id]).to_string());
                    let name = format!(
                        "{}/{}--resona-{}",
                        folder(topic),
                        slug(topic["title"].as_str().unwrap()),
                        &key[..16]
                    );
                    files.insert(name.clone(), topic);
                    if !e.extra.contains_key("syncConflictOf") || !ids.contains_key(id) {
                        ids.insert(id, name);
                    }
                }
            }
        }
        if !directory(&root, !files.is_empty())? {
            return Ok(());
        }
        for (name, topic) in &files {
            directory(&root.join(folder(topic)), true)?;
            let path = root.join(format!("{name}.md"));
            let text = render(topic, &ids);
            let exists = file(&path)?.is_some();
            if !exists || fs::read(&path)? != text.as_bytes() {
                atomic(&path, text.as_bytes(), exists)?;
            }
        }
        for item in fs::read_dir(root)? {
            let item = item?;
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if !item.file_type()?.is_dir()
                || !managed_dir(&name)
                || !directory(&item.path(), false)?
            {
                continue;
            }
            for entry in fs::read_dir(item.path())? {
                let entry = entry?;
                let Ok(filename) = entry.file_name().into_string() else {
                    continue;
                };
                if entry.file_type()?.is_file()
                    && managed_file(&filename)
                    && !files
                        .contains_key(&format!("{name}/{}", filename.strip_suffix(".md").unwrap()))
                    && file(&entry.path())?.is_some()
                {
                    fs::remove_file(entry.path())?;
                }
            }
        }
        Ok(())
    }
}
