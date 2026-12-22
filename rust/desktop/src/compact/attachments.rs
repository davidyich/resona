use super::{draft::prefix, recording::RECORDING_CONTROL};
use crate::{Resona, style::icon};
use gpui::{prelude::*, *};
use resona_library::{AttachmentWriter, Library};
use serde_json::{Value, json};
use std::{
    fs::File,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_COUNT: usize = 20;
const MAX_THUMB: usize = 64 * 1024;
const PREVIEW_SIZE: f32 = 38.;
const PREVIEW_OVERLAP: f32 = 9.;
const ATTACHMENT_ROW: f32 = PREVIEW_SIZE + 6.;
const IMAGE_SIZE: f32 = 34.;
const IMAGE_RADIUS: f32 = 5.;

fn preview_angle(key: &str) -> i16 {
    // The file ID is random and survives changes in stack order.
    let seed = BuildHasherDefault::<DefaultHasher>::default().hash_one(key);
    let degrees = 160 + (seed % 391) as i16;
    if seed & 1 == 0 { degrees } else { -degrees }
}

fn unused_angle(key: &str, occupied: impl Fn(i16) -> bool) -> i16 {
    let first = preview_angle(key);
    // At most 20 files. This stride visits all 391 angles on the same
    // side, so even identical seeds have a free slot.
    for step in 0..=MAX_COUNT as i16 {
        let angle = first.signum() * (160 + (first.abs() - 160 + step * 137) % 391);
        if !occupied(angle) {
            return angle;
        }
    }
    first
}

struct TiltedPreview;

impl Asset for TiltedPreview {
    type Source = (Arc<Image>, i16);
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        (image, angle): Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let source = image::load_from_memory(&image.bytes)?;
            let pixels = tilt_preview(&source, angle);
            Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
        }
    }
}

fn tilt_preview(source: &image::DynamicImage, angle: i16) -> image::RgbaImage {
    // GPUI's Img is axis-aligned. Rasterize the rounded image at 4x once
    // per asset so the card and the input bounds can keep their layout.
    const SCALE: f32 = 4.;
    let side = (IMAGE_SIZE * SCALE) as u32;
    let outer = (PREVIEW_SIZE * SCALE) as u32;
    let source = source
        .resize_to_fill(side, side, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let (sin, cos) = (f32::from(angle) / 100.).to_radians().sin_cos();
    let radius = IMAGE_RADIUS * SCALE;
    let core = side as f32 / 2. - radius;
    image::RgbaImage::from_fn(outer, outer, |x, y| {
        let x = x as f32 + 0.5 - outer as f32 / 2.;
        let y = y as f32 + 0.5 - outer as f32 / 2.;
        let u = cos * x + sin * y;
        let v = cos * y - sin * x;
        let edge = (u.abs() - core).max(0.).hypot((v.abs() - core).max(0.));
        let coverage = (radius + 0.5 - edge).clamp(0., 1.);
        let mut pixel = image::imageops::sample_bilinear(
            &source,
            (u / side as f32 + 0.5).clamp(0., 1.),
            (v / side as f32 + 0.5).clamp(0., 1.),
        )
        .unwrap_or(image::Rgba([0; 4]));
        pixel[3] = (f32::from(pixel[3]) * coverage).round() as u8;
        pixel.0.swap(0, 2);
        pixel
    })
}

fn reveal_files(row: Div, expanded: bool) -> AnyElement {
    if resona_platform::preferences::current().reduce_motion {
        return row.into_any_element();
    }
    let id = if expanded {
        "files-grid-reveal"
    } else {
        "files-strip-reveal"
    };
    row.with_animation(
        id,
        Animation::new(Duration::from_millis(170)),
        move |row, t| {
            let progress = crate::motion::easing(t, 0.22, 0.8, 0.26);
            row.top(px(if expanded { 8. } else { -3. } * (1. - progress)))
                .opacity(0.7 + 0.3 * progress)
        },
    )
    .into_any_element()
}

fn attachment_hint(
    name: &str,
    palette: crate::Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let name = SharedString::from(name.to_owned());
    let hint = crate::appearance::hint(name.clone(), palette);
    move |win, cx| {
        #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
        super::interaction::measure_attachment_hint(name.clone());
        hint(win, cx)
    }
}

fn mime(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn thumbnail(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut small = reader.decode().ok()?;
    if small.width().max(small.height()) > 160 {
        small = small.thumbnail(160, 160);
    }
    let mut out = Vec::new();
    if small.to_rgba8().pixels().any(|p| p[3] != 255) {
        small
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .ok()?;
        if out.len() > MAX_THUMB {
            out.clear();
            small
                .thumbnail(112, 112)
                .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
                .ok()?;
        }
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
            .encode_image(&small.to_rgb8())
            .ok()?;
    }
    (out.len() <= MAX_THUMB).then_some(out)
}

enum Input {
    Path(PathBuf),
    Image(Image),
}

impl Input {
    fn read(self) -> Option<Attachment> {
        match self {
            Self::Path(path) => Attachment::read(&path),
            Self::Image(image) => {
                Attachment::from_bytes(&format!("image.{}", image.format.extension()), image.bytes)
            }
        }
    }
}

struct Attachment {
    bytes: Vec<u8>,
    preview: Option<Vec<u8>>,
    name: String,
    mime: &'static str,
}

impl Attachment {
    fn read(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let info = file.metadata().ok()?;
        if !info.is_file() || info.len() > MAX_FILE {
            return None;
        }
        let mut bytes = Vec::with_capacity(info.len() as usize);
        file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 != info.len() {
            return None;
        }
        Self::from_bytes(path.file_name()?.to_str()?, bytes)
    }

    fn from_bytes(raw: &str, bytes: Vec<u8>) -> Option<Self> {
        if bytes.len() as u64 > MAX_FILE {
            return None;
        }
        let name = raw.replace(|c: char| c < ' ' || r#"\/:*?"<>|"#.contains(c), "_");
        let name = prefix(name.trim(), 255).to_owned();
        if matches!(name.as_str(), "" | "." | "..") {
            return None;
        }
        let mime = mime(Path::new(&name));
        let preview = if mime.starts_with("image/") {
            thumbnail(&bytes)
        } else {
            None
        };
        Some(Self {
            bytes,
            preview,
            name,
            mime,
        })
    }

    fn store(&self, writer: &AttachmentWriter, at: f64) -> resona_library::Result<Value> {
        let id = Uuid::new_v4().to_string();
        writer.write(&id, &self.bytes, self.preview.as_deref())?;
        Ok(
            json!({"id":id,"type":"file","at":at,"title":prefix(&self.name,240),"origin":"manual",
            "file":{"id":id,"name":self.name,"mime":self.mime,"size":self.bytes.len()}}),
        )
    }
}

fn publish(lib: &mut Library, id: &str, added: &[Value]) -> resona_library::Result<()> {
    let entry = lib.get(id).ok_or(resona_library::Error::NotFound)?;
    if entry.status != "recording"
        || entry.kind == "dictation"
        || entry
            .objects
            .iter()
            .filter(|o| o["file"].is_object())
            .count()
            + added.len()
            > MAX_COUNT
    {
        return Err(resona_library::Error::InvalidEntry);
    }
    let mut objects = entry.objects.clone();
    objects.extend(added.iter().cloned());
    lib.update(id, json!({"objects":objects}))
}

fn rollback(lib: &Library, id: &str, added: &[Value]) {
    for item in added {
        if let Some(key) = item["id"].as_str() {
            let _ = lib.remove_attachment(id, key);
        }
    }
}

impl Resona {
    fn pick_recording_files(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let Some(id) = self.compact.session.as_ref().map(|s| s.id.clone()) else {
            return;
        };
        let files = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = files.await {
                this.update(cx, |app, cx| {
                    if app.compact.session.as_ref().is_some_and(|s| s.id == id) {
                        app.attach_recording_files(&files, cx);
                    }
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub(crate) fn attach_recording_files(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        self.attach_inputs(
            files
                .iter()
                .take(MAX_COUNT + 1)
                .cloned()
                .map(Input::Path)
                .collect(),
            cx,
        );
    }

    pub(super) fn paste_recording(
        &mut self,
        item: ClipboardItem,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self
            .compact
            .session
            .as_ref()
            .filter(|s| !s.confirm && !s.discard && s.done.is_none())
        else {
            return;
        };
        if item
            .entries
            .iter()
            .any(|e| matches!(e, ClipboardEntry::Image(_)))
        {
            let images = item
                .entries
                .into_iter()
                .filter_map(|e| match e {
                    ClipboardEntry::Image(image) => Some(Input::Image(image)),
                    _ => None,
                })
                .collect();
            self.attach_inputs(images, cx);
        } else if let Some(editor) = [&s.title, &s.notes]
            .into_iter()
            .find(|field| field.focus_handle(cx).is_focused(win))
        {
            editor.update(cx, |field, cx| field.paste(item, win, cx));
        } else if let Some(text) = item.text() {
            self.append_recording_notes(&text, cx);
        }
    }

    fn attach_inputs(&mut self, files: Vec<Input>, cx: &mut Context<Self>) {
        let Some(s) = self
            .compact
            .session
            .as_mut()
            .filter(|s| !s.attaching && !s.confirm && !s.discard && s.done.is_none())
        else {
            return;
        };
        let Some(entry) = self.profile.library.get(&s.id) else {
            return;
        };
        if files.is_empty() || entry.status != "recording" || entry.kind == "dictation" {
            return;
        }
        if entry
            .objects
            .iter()
            .filter(|o| o["file"].is_object())
            .count()
            + files.len()
            > MAX_COUNT
        {
            s.error = Some(
                self.lang
                    .t("До 20 файлов на запись.", "Up to 20 files per recording.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let id = s.id.clone();
        let at = s.sample.as_ref().map_or(0., |capture| capture.elapsed);
        let writer = match self.profile.library.attachment_writer(&id) {
            Ok(writer) => writer,
            Err(e) => {
                s.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        // Notes, title and audio tracks can change while files are staged.
        // Changes to the object list invalidate this batch.
        let prior_objects = entry.objects.clone();
        s.error = None;
        s.attaching = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // Only keep one full file in memory. Publish metadata in one edit.
            let (added, previews, failed) = cx
                .background_spawn(async move {
                    let mut added = Vec::new();
                    let mut previews = Vec::new();
                    let mut failed = false;
                    for input in files {
                        let Some(mut item) = input.read() else {
                            failed = true;
                            break;
                        };
                        let Ok(object) = item.store(&writer, at) else {
                            failed = true;
                            break;
                        };
                        if let Some(data) = item.preview.take() {
                            let format = if data.starts_with(b"\x89PNG") {
                                ImageFormat::Png
                            } else {
                                ImageFormat::Jpeg
                            };
                            previews.push((
                                object["id"].as_str().unwrap().to_owned(),
                                Arc::new(Image::from_bytes(format, data)),
                            ));
                        }
                        added.push(object);
                    }
                    (added, previews, failed)
                })
                .await;
            this.update(cx, |app, cx| {
                let Some(s) = app.compact.session.as_mut().filter(|s| s.id == id) else {
                    rollback(&app.profile.library, &id, &added);
                    return;
                };
                if failed
                    || app
                        .profile
                        .library
                        .get(&id)
                        .is_none_or(|entry| entry.objects != prior_objects)
                    || publish(&mut app.profile.library, &id, &added).is_err()
                {
                    rollback(&app.profile.library, &id, &added);
                    s.error = Some(
                        app.lang
                            .t(
                                "Не удалось прикрепить файлы. До 32 МБ на файл.",
                                "Could not attach files. Up to 32 MB per file.",
                            )
                            .into(),
                    );
                } else {
                    for (key, image) in previews {
                        let angle = unused_angle(&key, |candidate| {
                            s.previews.values().any(|(_, used)| *used == candidate)
                        });
                        s.previews.insert(key, (image, angle));
                    }
                }
                s.attaching = false;
                if let Some(result) = s.done.take() {
                    app.resume_after_attachments(&id, result, cx);
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn remove_recording_file(
        &mut self,
        key: &str,
        visible: usize,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self
            .compact
            .session
            .as_mut()
            .filter(|s| !s.attaching && !s.confirm)
        else {
            return;
        };
        let Some(entry) = self.profile.library.get(&s.id) else {
            return;
        };
        if entry.status != "recording"
            || entry.kind == "dictation"
            || !entry.objects.iter().any(|o| o["file"]["id"] == key)
        {
            return;
        }
        let objects: Vec<_> = entry
            .objects
            .iter()
            .filter(|o| o["file"]["id"] != key)
            .cloned()
            .collect();
        if let Err(e) = self
            .profile
            .library
            .update(&s.id, json!({"objects":objects}))
        {
            s.error = Some(e.to_string());
        } else {
            s.previews.remove(key);
            if self.profile.library.get(&s.id).is_none_or(|e| {
                e.objects.iter().filter(|o| o["file"].is_object()).count() <= visible
            }) {
                s.all_files = false;
                s.attach_focus.focus(win, cx);
            } else if s.all_files {
                s.files_focus.focus(win, cx);
            } else {
                s.more_focus.focus(win, cx);
            }
            if let Err(e) = self.profile.library.remove_attachment(&s.id, key) {
                s.error = Some(e.to_string());
            }
        }
        cx.notify();
    }

    fn file_card(
        &self,
        key: &str,
        name: &str,
        index: usize,
        grid: bool,
        visible: usize,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let enabled = self.compact.session.as_ref().is_some_and(|s| !s.attaching);
        let preview = self
            .compact
            .session
            .as_ref()
            .and_then(|s| s.previews.get(key))
            .cloned();
        let ext = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("file")
            .chars()
            .take(5)
            .collect::<String>()
            .to_uppercase();
        let remove = format!("{} · {name}", l.t("Убрать вложение", "Remove attachment"));
        let key = key.to_owned();
        let card = div()
            .flex()
            .flex_none()
            .relative()
            .size(px(PREVIEW_SIZE))
            .rounded(px(7.))
            .bg(if p.glass {
                p.popup_surface(14.)
            } else {
                p.secondary.into()
            })
            .shadow(vec![p.hairline()])
            .items_center()
            .justify_center()
            .text_size(px(9.))
            .font_weight(FontWeight::SEMIBOLD);
        let card = if let Some((image, angle)) = preview {
            let image = if grid {
                img(image)
                    .size(px(IMAGE_SIZE))
                    .rounded(px(IMAGE_RADIUS))
                    .object_fit(ObjectFit::Cover)
            } else {
                let source = (image, angle);
                img(ImageSource::Custom(Arc::new(move |win, cx| {
                    win.use_asset::<TiltedPreview>(&source, cx)
                })))
                .size(px(PREVIEW_SIZE))
            };
            card.child(image)
        } else {
            card.child(ext)
        };
        let group = format!("recording-preview-{key}");
        let shell = div().relative().flex_none().size(px(PREVIEW_SIZE));
        #[cfg(all(test, windows))]
        let shell = if grid && index == 0 {
            shell.on_children_prepainted(super::interaction::measure_file)
        } else {
            shell
        };
        #[cfg(all(test, windows))]
        let shell = if grid {
            shell
        } else {
            let key = key.clone();
            shell.on_children_prepainted(move |bounds, _, _| {
                super::interaction::measure_strip_badge(&key, &bounds)
            })
        };
        let preview = shell
            .id(SharedString::from(group.clone()))
            .block_mouse_except_scroll()
            .group(group.clone())
            .tooltip(attachment_hint(name, p))
            .child(card)
            .when(enabled, |preview| {
                preview.child(
                    p.control("recording-file-remove", remove)
                        .absolute()
                        .top(px(2.))
                        // Anchor to the upper-right of the exposed part of
                        // each stack slot, including the last one.
                        .right(px(if grid { 2. } else { PREVIEW_OVERLAP }))
                        .size(px(16.))
                        .rounded_full()
                        .bg(p.muted)
                        .opacity(0.)
                        .group_hover(group, |style| style.opacity(1.))
                        .block_mouse_except_scroll()
                        .hover(|style| style.opacity(1.).bg(p.ink))
                        .focus_visible(|style| style.opacity(1.).bg(p.ink))
                        .tooltip(attachment_hint(name, p))
                        .child(icon(include_bytes!("../../art/X.svg"), 10.).text_color(p.bg))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.remove_recording_file(&key, visible, win, cx)
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(px(if grid { 62. } else { PREVIEW_SIZE }))
            .when(!grid && index > 0, |el| el.ml(px(-PREVIEW_OVERLAP)))
            .gap(px(4.))
            .child(preview)
            .when(grid, |el| {
                el.child(
                    div()
                        .w_full()
                        .truncate()
                        .text_center()
                        .text_size(px(11.))
                        .child(name.to_owned()),
                )
            })
    }

    pub(super) fn attachments(&self, floating: bool, cx: &Context<Self>) -> Div {
        let s = self.compact.session.as_ref().unwrap();
        let p = self.palette;
        let l = self.lang;
        let files: Vec<_> = self
            .profile
            .library
            .get(&s.id)
            .into_iter()
            .flat_map(|e| &e.objects)
            .filter_map(|o| Some((o["file"]["id"].as_str()?, o["file"]["name"].as_str()?)))
            .collect();
        let visible = if floating { 7 } else { 3 };
        let cards = |count| {
            let shown = files.len().min(count);
            files
                .iter()
                .take(shown)
                .enumerate()
                .map(move |(i, (key, name))| self.file_card(key, name, i, s.all_files, visible, cx))
        };
        if s.all_files {
            let files = div().absolute().inset_0().child(crate::scrollbar::vertical(
                "recording-files-scroll",
                div().size_full(),
                div()
                    .id("recording-files")
                    .track_focus(&s.files_focus)
                    .role(Role::Dialog)
                    .aria_label(l.t("Все вложения", "All attachments"))
                    .size_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .p(px(8.))
                    .children(cards(MAX_COUNT)),
                p.ink,
            ));
            return div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .rounded(px(12.))
                .shadow(vec![p.floating_edge()])
                .child(reveal_files(files, true));
        }
        let attach = if s.attaching {
            l.t("Добавление…", "Attaching…")
        } else {
            l.t("Прикрепить", "Attach")
        };
        let preview_count = if floating && files.len() > visible {
            6
        } else {
            visible
        };
        let hidden = files.len().saturating_sub(preview_count);
        let row = div()
            .flex()
            .flex_none()
            .h(px(ATTACHMENT_ROW))
            .items_center()
            .pl(px(8.))
            .pr(px(4.))
            .children(cards(preview_count))
            .when(hidden > 0, |row| {
                row.child(
                    p.button(
                        "recording-files-expand",
                        l.t("Все вложения", "All attachments"),
                    )
                    .track_focus(&s.more_focus)
                    .when(floating, |el| el.occlude())
                    .size(px(24.))
                    .ml(px(4.))
                    .flex_none()
                    .rounded_full()
                    .bg(p.active)
                    .child(format!("+{hidden}"))
                    .on_click(cx.listener(|app, _, win, cx| {
                        if let Some(s) = &mut app.compact.session {
                            s.all_files = true;
                            s.files_focus.focus(win, cx);
                            cx.notify();
                        }
                    })),
                )
            })
            .child(
                p.button("recording-attach", attach)
                    .track_focus(&s.attach_focus)
                    .when(floating, |el| el.occlude())
                    .tooltip(crate::appearance::hint(attach, p))
                    .ml_auto()
                    .size(RECORDING_CONTROL)
                    .flex_none()
                    .rounded(px(8.))
                    .child(icon(include_bytes!("../../art/Paperclip.svg"), 17.).text_color(p.muted))
                    .when(s.attaching || files.len() == MAX_COUNT, |el| {
                        el.opacity(0.5).cursor_default().tab_stop(false)
                    })
                    .when(!s.attaching && files.len() < MAX_COUNT, |el| {
                        el.on_click(cx.listener(|app, _, _, cx| app.pick_recording_files(cx)))
                    }),
            );
        #[cfg(all(test, windows))]
        let row = row.on_children_prepainted(super::interaction::measure_attachments);
        div()
            .relative()
            .flex_none()
            .h(px(ATTACHMENT_ROW))
            .when(floating, |el| el.child(super::drag_surface()))
            .child(reveal_files(row.absolute().inset_0(), false))
    }
}

#[cfg(test)]
mod tests {
    use super::{Attachment, preview_angle, publish, rollback, thumbnail, tilt_preview};
    use resona_library::{Entry, Library};
    use std::{fs, io::Cursor};

    #[test]
    fn recording_image_tilt_varies_by_file_and_keeps_the_image_center() {
        let keys = ["first", "second", "third", "fourth", "fifth", "sixth"];
        let angles = keys.map(preview_angle);
        assert!(
            angles
                .iter()
                .all(|angle| (160..=550).contains(&angle.abs()))
        );
        assert!(angles.iter().any(|angle| *angle > 0) && angles.iter().any(|angle| *angle < 0));
        let mut reordered = keys;
        reordered.reverse();
        let mut recalculated = reordered.map(preview_angle);
        recalculated.reverse();
        assert_eq!(angles, recalculated);
        let mut used = Vec::new();
        for _ in 0..super::MAX_COUNT {
            let next = super::unused_angle("same seed", |angle| used.contains(&angle));
            assert!(!used.contains(&next));
            used.push(next);
        }

        let source = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            136,
            136,
            image::Rgba([220, 30, 80, 255]),
        ));
        let flat = tilt_preview(&source, 0);
        let tilted = tilt_preview(&source, 550);
        let mid = flat.width() / 2;
        assert_eq!(flat.get_pixel(mid, mid), tilted.get_pixel(mid, mid));
        assert_eq!(tilted.get_pixel(mid, mid).0, [80, 30, 220, 255]);
        assert!(tilted.get_pixel(mid + 41, 9)[3] < flat.get_pixel(mid + 41, 9)[3]);
        assert!(tilted.get_pixel(mid - 41, 5)[3] > flat.get_pixel(mid - 41, 5)[3]);
    }

    #[test]
    fn unpublished_attachments_rollback_and_published_bytes_survive_reload() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("vault");
        let path = dir.path().join("brief.md");
        fs::write(&path, b"# Synthetic")?;
        let file = Attachment::read(&path).unwrap();
        let mut lib = Library::open_writable(&root)?;
        let e = Entry::new("meeting", "Meeting");
        let id = e.id.clone();
        lib.put(e)?;
        let transient = file.store(&lib.attachment_writer(&id)?, 0.)?;
        let key = transient["id"].as_str().unwrap().to_string();
        rollback(&lib, &id, &[transient]);
        assert!(
            !root
                .join(&id)
                .join(format!("attachment-{key}.bin"))
                .exists()
        );
        let stored = file.store(&lib.attachment_writer(&id)?, 350.)?;
        let key = stored["id"].as_str().unwrap().to_string();
        publish(&mut lib, &id, &[stored])?;
        assert!(lib.remove_attachment(&id, &key).is_err());
        lib.update(&id, serde_json::json!({"status":"pending"}))?;
        drop(lib);
        let lib = Library::open(&root)?;
        let saved = lib.get(&id).unwrap();
        assert_eq!(saved.objects[0]["file"]["mime"], "text/markdown");
        assert_eq!(saved.objects[0]["at"], 350.);
        assert_eq!(lib.attachment(&id, &key, false)?.unwrap(), b"# Synthetic");
        Ok(())
    }

    #[test]
    fn transparent_preview_survives_and_opaque_preview_uses_jpeg() -> anyhow::Result<()> {
        for alpha in [0, 255] {
            let image = image::RgbaImage::from_pixel(350, 125, image::Rgba([100, 50, 12, alpha]));
            let mut bytes = Vec::new();
            image.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
            let preview = thumbnail(&bytes).unwrap();
            assert!(preview.len() <= 65536);
            assert_eq!(preview.starts_with(b"\x89PNG"), alpha == 0);
            let scaled = image::load_from_memory(&preview)?;
            assert_eq!(scaled.width(), 160);
        }
        Ok(())
    }

    #[test]
    fn batches_stop_at_twenty_files_and_reject_oversized_inputs() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("big.file");
        fs::File::create(&path)?.set_len(super::MAX_FILE + 1)?;
        assert!(Attachment::read(&path).is_none());
        assert!(Attachment::from_bytes("bad", vec![0; super::MAX_FILE as usize + 1]).is_none());
        assert!(Attachment::from_bytes(" .. ", vec![]).is_none());
        let item = Attachment::from_bytes("  plan:1?.md  ", b"## Demo".to_vec()).unwrap();
        assert_eq!(item.name, "plan_1_.md");
        let mut lib = Library::open_writable(dir.path().join("library"))?;
        let e = Entry::new("meeting", "Meeting");
        let id = e.id.clone();
        lib.put(e)?;
        let writer = lib.attachment_writer(&id)?;
        let added = (0..20)
            .map(|_| item.store(&writer, 0.))
            .collect::<resona_library::Result<Vec<_>>>()?;
        publish(&mut lib, &id, &added)?;
        let one_more = [item.store(&writer, 0.)?];
        assert!(publish(&mut lib, &id, &one_more).is_err());
        rollback(&lib, &id, &one_more);
        let files = &lib.get(&id).unwrap().objects;
        assert_eq!(files.len(), 20);
        for (i, file) in files.iter().enumerate() {
            assert!(files[..i].iter().all(|other| other["id"] != file["id"]));
            let source = lib.attachment_source(&id, file["id"].as_str().unwrap())?;
            assert_eq!(source.name(), "plan_1_.md");
            assert_eq!(source.read(false)?.unwrap(), b"## Demo");
        }
        lib.update(&id, serde_json::json!({"status":"pending"}))?;
        assert!(item.store(&writer, 1.).is_err(), "stale writer");
        let e = Entry::new("dictation", "Dictation");
        let dictation = e.id.clone();
        lib.put(e)?;
        assert!(lib.attachment_writer(&dictation).is_err());
        assert!(publish(&mut lib, &dictation, &one_more).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "stages 640 MiB of synthetic data in a temporary library"]
    fn twenty_full_size_attachments_stream_without_aggregating_bytes() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("exact.bin");
        fs::File::create(&path)?.set_len(super::MAX_FILE)?;
        let mut lib = Library::open_writable(dir.path().join("library"))?;
        let e = Entry::new("meeting", "Meeting");
        let id = e.id.clone();
        lib.put(e)?;
        let writer = lib.attachment_writer(&id)?;
        let mut metadata = Vec::new();
        for i in 0..20 {
            let item = Attachment::read(&path).unwrap();
            metadata.push(item.store(&writer, i as f64)?);
        }
        publish(&mut lib, &id, &metadata)?;
        for file in &metadata {
            let source = lib.attachment_source(&id, file["id"].as_str().unwrap())?;
            let saved = source.read(false)?.unwrap();
            assert_eq!(saved.len() as u64, super::MAX_FILE);
            assert!(saved.iter().all(|&b| b == 0));
        }
        assert!(publish(&mut lib, &id, &metadata[..1]).is_err());
        assert_eq!(lib.get(&id).unwrap().objects.len(), 20);
        Ok(())
    }

    #[test]
    fn interrupted_encrypted_capture_keeps_draft_audio_and_thumbnail() -> anyhow::Result<()> {
        use crate::media::recovery::MockKeys;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut lib = Library::open_writable(root)?;
        lib.enable_encryption(&MockKeys, None)?;
        let password = lib.library_password()?;
        let e = Entry::new("meeting", "Synthetic title");
        let id = e.id.clone();
        lib.put(e)?;
        lib.write_audio(&id, "mic-000001.flac", b"fLaC")?;
        lib.update(
            &id,
            serde_json::json!({"recordingNotes":"synthetic notes","tracks":[
                {"name":"mic-000001.flac","start":0,"samples":300,"channel":"mic"}
            ]}),
        )?;
        let image = image::RgbImage::from_pixel(350, 125, image::Rgb([21, 46, 195]));
        let mut bytes = Vec::new();
        image.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        let item = Attachment::from_bytes("image.png", bytes).unwrap();
        let photo = item.store(&lib.attachment_writer(&id)?, 233.)?;
        let photo_id = photo["id"].as_str().unwrap().to_string();
        publish(&mut lib, &id, &[photo])?;
        drop(lib);
        let files = fs::read_dir(root.join(&id))?.collect::<std::io::Result<Vec<_>>>()?;
        assert!(files.len() >= 3);
        for file in files {
            let data = fs::read(file.path())?;
            assert_ne!(data, item.bytes);
            assert_ne!(data, *item.preview.as_ref().unwrap());
        }
        let restored = Library::open_writable_with_password(root, &password)?;
        let record = restored.get(&id).unwrap();
        assert_eq!(record.status, "pending");
        assert_eq!(record.title, "Synthetic title");
        assert_eq!(record.recording_notes.as_deref(), Some("synthetic notes"));
        assert_eq!(record.objects[0]["at"], 233.);
        assert_eq!(restored.read_audio(&id, "mic-000001.flac")?, b"fLaC");
        let source = restored.attachment_source(&id, &photo_id)?;
        assert_eq!(source.read(false)?.unwrap(), item.bytes);
        assert_eq!(source.read(true)?, item.preview);
        Ok(())
    }
}
