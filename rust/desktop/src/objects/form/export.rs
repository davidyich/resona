use super::*;
use resona_library::Error;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

pub(super) enum Export {
    Idle,
    Pending,
    Failed(&'static str),
}

fn save_file(destination: &Path, data: &[u8]) -> anyhow::Result<()> {
    let dir = destination
        .parent()
        .ok_or_else(|| anyhow::anyhow!("No destination"))?;
    let mut pending = tempfile::NamedTempFile::new_in(dir)?;
    pending.write_all(data)?;
    pending.as_file().sync_all()?;
    pending.persist(destination)?;
    Ok(())
}

impl Resona {
    pub(super) fn export_attachment(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Editor(edit)) = &self.objects.dialog else {
            return;
        };
        if cfg!(test) || matches!(edit.export, Export::Pending) {
            return;
        }
        let Some(file) = edit
            .original
            .as_ref()
            .and_then(|o| o.topic["file"]["name"].as_str())
        else {
            return;
        };
        let name = file.replace(|c: char| c < ' ' || r#"\/:*?"<>|"#.contains(c), "_");
        let mut dir = std::env::home_dir().unwrap_or_default();
        let downloads = dir.join("Downloads");
        if downloads.is_dir() {
            dir = downloads;
        }
        let selection = cx.prompt_for_new_path(&dir, Some(&name));
        self.export_to(async move { Ok(selection.await??) }, cx);
    }

    pub(super) fn export_to(
        &mut self,
        selection: impl Future<Output = anyhow::Result<Option<PathBuf>>> + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return;
        };
        let Some(target) = &edit.original else { return };
        if matches!(edit.export, Export::Pending) {
            return;
        }
        let form_id = edit.title.entity_id();
        let source = self
            .profile
            .library
            .attachment_source(&target.entry, string(&target.topic["file"]["id"]));
        edit.export = Export::Pending;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let transfer = async {
                let Some(path) = selection.await? else {
                    return anyhow::Ok(());
                };
                cx.background_spawn(async move {
                    let data = source?.read(false)?.ok_or(Error::NotFound)?;
                    save_file(&path, &data)
                })
                .await
            }
            .await;
            this.update(cx, |app, cx| {
                // A native picker may finish after a different object was opened.
                let Some(Dialog::Editor(edit)) = &mut app.objects.dialog else {
                    return;
                };
                if edit.title.entity_id() != form_id {
                    return;
                }
                edit.export = match transfer {
                    Ok(()) => Export::Idle,
                    Err(err) if matches!(err.downcast_ref::<Error>(), Some(Error::NotFound)) => {
                        Export::Failed(app.lang.t(
                            "Оригинал файла хранится на устройстве записи.",
                            "The original is stored on the device that recorded it.",
                        ))
                    }
                    Err(_) => Export::Failed(
                        app.lang
                            .t("Не удалось сохранить файл.", "Could not save this file."),
                    ),
                };
                cx.notify();
            })?;
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::save_file;
    #[test]
    fn export_preserves_bytes_and_does_not_leave_partial_files() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("копия.jpeg");
        save_file(&path, b"previous")?;
        save_file(&path, b"\xff\xd8\x00\x93\xff\xd9")?;
        assert_eq!(std::fs::read(path)?, b"\xff\xd8\x00\x93\xff\xd9");
        let folder = temp.path().join("folder");
        std::fs::create_dir(&folder)?;
        assert!(save_file(&folder, b"rejected").is_err());
        assert_eq!(std::fs::read_dir(temp.path())?.count(), 2);
        Ok(())
    }
}
