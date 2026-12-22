use super::*;
#[cfg(all(test, windows))]
pub(super) mod render_test;
use std::{collections::VecDeque, path::PathBuf, sync::Arc};

const LIMIT: usize = 96;

#[derive(Default)]
pub(super) struct Thumbnails {
    root: PathBuf,
    revision: u64,
    files: VecDeque<Preview>,
}

struct Preview {
    entry: String,
    file: String,
    token: Arc<()>,
    image: Option<Arc<RenderImage>>,
}

impl Thumbnails {
    fn get(&self, entry: &str, file: &str) -> Option<&Preview> {
        self.files
            .iter()
            .find(|p| p.entry == entry && p.file == file)
    }
    pub(super) fn refresh(&mut self, lib: &resona_library::Library) {
        if self.root != lib.root() || self.revision != lib.revision() {
            self.root = lib.root().to_path_buf();
            self.revision = lib.revision();
            self.files.clear();
        }
    }
    #[cfg(all(test, windows))]
    pub(super) fn loaded(&self) -> usize {
        self.files.iter().filter(|p| p.image.is_some()).count()
    }
}

impl Resona {
    fn request_thumbnail(&mut self, entry: String, file: String, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        let cache = &mut self.objects.thumbnails;
        if cache.root != lib.root()
            || cache.revision != lib.revision()
            || cache.get(&entry, &file).is_some()
        {
            return;
        }
        let Ok(source) = lib.attachment_source(&entry, &file) else {
            return;
        };
        if cache.files.len() >= LIMIT {
            cache.files.pop_front();
        }
        let token = Arc::new(());
        cache.files.push_back(Preview {
            entry,
            file,
            token: token.clone(),
            image: None,
        });
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_spawn(async move { form::thumbnail(source) })
                .await;
            this.update(cx, |app, cx| {
                let cache = &mut app.objects.thumbnails;
                if let Some(p) = cache
                    .files
                    .iter_mut()
                    .find(|p| Arc::ptr_eq(&p.token, &token))
                {
                    p.image = image;
                    cx.notify()
                }
            })?;
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub(super) fn timeline_symbol(
        &self,
        entry: &Entry,
        topic: &Value,
        cx: &Context<Self>,
    ) -> AnyElement {
        let file = &topic["file"];
        let image = string(&file["mime"]).starts_with("image/");
        if !file.is_object()
            || (!image
                && list(&self.profile.library.settings()["topicStyles"])
                    .iter()
                    .any(|s| s["key"] == "file"))
        {
            return self.object_symbol(topic, 17.).into_any_element();
        }
        let p = self.palette;
        let file_id = string(&file["id"]);
        let cached = self.objects.thumbnails.get(&entry.id, file_id);
        let mut cell = div()
            .relative()
            .flex_none()
            .size(px(32.))
            .rounded(px(7.))
            .bg(p.active)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center();
        if let Some(frame) = cached.and_then(|c| c.image.as_ref()) {
            return cell
                .child(img(frame.clone()).size_full().object_fit(ObjectFit::Cover))
                .into_any_element();
        }
        cell = cell.child(icon(include_bytes!("../../art/FileText.svg"), 18.).text_color(p.muted));
        if image && cached.is_none() {
            // Queue decryption after layout, only for thumbnails near the viewport.
            let entry = entry.id.clone();
            let file = file_id.to_owned();
            let this = cx.weak_entity();
            cell = cell.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, win, cx| {
                        let viewport = Bounds::new(Point::default(), win.viewport_size());
                        if viewport.dilate(px(120.)).intersects(&bounds) {
                            cx.defer(move |cx| {
                                let _ = this
                                    .update(cx, |app, cx| app.request_thumbnail(entry, file, cx));
                            });
                        }
                    },
                )
                .absolute()
                .size_full()
                .inset_0(),
            );
        }
        cell.into_any_element()
    }
}
