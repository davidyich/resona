use super::{Backend, Device, Stage, Stop};
use crate::speech::tests::fixture_kind;
use crate::{
    Language, Palette, Resona,
    compact::render_test::{click, hidden},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, Context, Div, Entity, IntoElement, Pixels, RenderOnce, WeakEntity, Window, div,
    prelude::*, px, size,
};
use serde_json::json;
use std::cell::Cell;

thread_local! {
    static WIDTH: Cell<Option<f32>> = const { Cell::new(None) };
}

#[derive(IntoElement)]
struct Workspace(WeakEntity<Resona>, f32);

impl RenderOnce for Workspace {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0
            .update(cx, |app, cx| {
                let frame = size(px(self.1), px(420.));
                app.profile.size = frame;
                app.workspace(frame, win, cx)
            })
            .unwrap()
    }
}

fn surface(app: &Resona, cx: &Context<Resona>) -> Div {
    if let Some(width) = WIDTH.get() {
        div()
            .w(px(width))
            .h(px(420.))
            .flex_none()
            .child(Workspace(cx.weak_entity(), width))
    } else {
        let (size, _) = app.compact_geometry();
        div().w(size.width).h(size.height).child(app.compact(cx))
    }
}

fn bounds(app: &Resona, name: &'static str, i: usize) -> Result<Bounds<Pixels>> {
    app.appearance
        .observed_bounds(name, i)
        .with_context(|| format!("missing {name}[{i}]"))
}

fn draw(win: &mut Window, cx: &mut App) {
    win.refresh();
    win.draw(cx).clear(cx);
}

fn footer(app: &Resona, width: f32) -> Result<()> {
    let area = bounds(app, "status-footer", 0)?;
    let first = bounds(app, "processing-status", 0)?;
    let more = bounds(
        app,
        "processing-status",
        if app.main_width() < px(700.) { 1 } else { 2 },
    )?;
    let stop = bounds(app, "first-job", 1)?;
    let mut previous = area;
    let mut n = 1;
    while let Some(next) = app.appearance.observed_bounds("status-footer", n) {
        ensure!(
            previous.right() <= next.left() && next.right() <= px(width + 1.),
            "footer overlap in {width}: {previous:?} {next:?}"
        );
        previous = next;
        n += 1;
    }
    ensure!(
        n == 3 && first.left() >= area.left() && more.right() <= area.right() + px(1.),
        "clipped in {width}: {area:?} {first:?} {more:?} count {n}"
    );
    ensure!(first.size.height == px(24.) && stop.size == size(px(24.), px(24.)));
    let open = bounds(app, "sync-tools", 0)?;
    let sync = bounds(app, "sync-tools", 1)?;
    let help = bounds(app, "status-footer", 2)?;
    #[cfg(windows)]
    ensure!(
        px(width) - help.right() == px(4.) && px(420.) - help.bottom() == px(4.),
        "help button in {width}: {help:?}"
    );
    ensure!(
        open.size.height == stop.size.height && sync.size == stop.size && help.size == sync.size
    );
    ensure!(open.right() <= sync.left() && sync.right() <= help.left());
    ensure!(open.center().y == sync.center().y && help.center().y == first.center().y);
    ensure!(
        stop.left() >= first.left() + px(10.) && stop.right() <= first.right() + px(1.),
        "unreachable stop in {width}: {first:?} {stop:?}"
    );
    ensure!(first.right() <= more.left());
    if app.main_width() >= px(700.) {
        let second = bounds(app, "processing-status", 1)?;
        let stop2 = bounds(app, "second-job", 1)?;
        ensure!(first.right() <= second.left() && second.right() <= more.left());
        ensure!(stop2.size == stop.size && stop2.right() <= second.right() + px(1.));
    }
    eprintln!(
        "{:?} main {:?} jobs {:?} first {:?} stop {:?}",
        app.lang.code(),
        app.main_width(),
        area.size.width,
        first.size.width,
        stop.size
    );
    Ok(())
}

#[test]
#[ignore = "hidden GPUI host, synthetic processing and analysis, no audio devices"]
fn hidden_footer_and_compact_progress() -> Result<()> {
    hidden(surface, exercise)
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        app.profile.library.update_settings(json!({
            "repo":"fixture/test","syncProvider":"cloudflare","keys":{"token":"fake"},
            "autoSync":false,"autoIndex":false,"listen":false,"encrypted":false,"onboarded":true
        }))?;
        app.fixture_progress(true, cx);
        app.fixture_analysis("first");
        app.fixture_analysis("second");
        let job = &app.asr.as_ref().unwrap().1;
        *job.stage.lock().unwrap() = Some(Stage::Preparing);
        ensure!(app.processing_items()[0].label == "Preparing audio 63%");
        let device = Device {
            name: "Virtual graphics".into(),
            kind: "vulkan".into(),
            dedicated: true,
            gpu: true,
            total: 0,
            free: 0,
        };
        *job.stage.lock().unwrap() = Some(Stage::active(Backend::Cuda, Backend::Vulkan, &device));
        let items = app.processing_items();
        ensure!(items.len() == 3 && items[0].label == "Transcribing 63% · Vulkan + CPU");
        ensure!(
            items[0].detail.contains("CUDA unavailable")
                && items[0].detail.contains("Virtual graphics")
        );
        Ok(())
    })?;
    for (lang, dark) in Language::ALL
        .into_iter()
        .flat_map(|lang| [(lang, false), (lang, true)])
    {
        root.update(cx, |app, cx| {
            app.lang = lang;
            let p = Palette::new(dark);
            app.palette = if dark { p.with_glass() } else { p };
            app.collapsed = false;
            cx.notify();
        });
        for width in [781., 915., 916., 780., 700., 699., 480.] {
            WIDTH.set(Some(width));
            draw(win, cx);
            footer(root.read(cx), width)?;
        }
    }
    let stop = bounds(root.read(cx), "first-job", 1)?.center();
    click(stop.x.into(), stop.y.into(), win, cx);
    ensure!(root.read(cx).asr.as_ref().unwrap().1.canceled());
    let data = bounds(root.read(cx), "sync-tools", 0)?.center();
    click(data.x.into(), data.y.into(), win, cx);
    ensure!(root.read(cx).settings_tab == crate::settings::Tab::Data);
    ensure!(root.read(cx).page == crate::Page::Settings && !root.read(cx).archive.busy());
    WIDTH.set(None);
    root.update(cx, |app, cx| {
        app.fixture_progress(true, cx);
        app.cancel_all_analyses();
        app.fixture_analysis("same-id");
        cx.notify();
    });
    let old = root.read(cx).compact_target().context("missing ASR")?;
    root.update(cx, |app, cx| {
        app.fixture_progress(true, cx);
        old.cancel(app, cx);
    });
    ensure!(!root.read(cx).asr.as_ref().unwrap().1.canceled());
    for below in [true, false] {
        for menu in [true, false] {
            root.update(cx, |app, cx| {
                app.windows.below = below;
                app.fixture_sources(menu, cx);
            });
            draw(win, cx);
            let app = root.read(cx);
            let (frame, regions) = app.compact_geometry();
            let pill = regions.last().unwrap();
            let stop = bounds(app, "compact-progress", 0)?;
            let label = bounds(app, "compact-progress", 1)?;
            ensure!(stop.size == size(px(24.), px(24.)) && stop.right() <= label.left());
            ensure!(frame.height == px(if menu { 398. } else { 106. }));
            ensure!(regions.len() == if menu { 3 } else { 2 });
            ensure!(
                pill.width == 73. && label.size.width == px(38.) && pill.height == 26.,
                "{pill:?}, {label:?}"
            );
            ensure!(
                stop.top() == px(pill.top as f32 + 1.)
                    && label.right() <= px((pill.left + pill.width) as f32)
            );
        }
    }
    let stop = bounds(root.read(cx), "compact-progress", 0)?.center();
    click(stop.x.into(), stop.y.into(), win, cx);
    ensure!(root.read(cx).asr.as_ref().unwrap().1.canceled());
    root.update(cx, |app, cx| app.fixture_progress(false, cx));
    let old = root.read(cx).compact_target().context("missing analysis")?;
    root.update(cx, |app, cx| {
        app.fixture_analysis("same-id");
        old.cancel(app, cx);
    });
    ensure!(root.read(cx).is_analyzing("same-id"));
    draw(win, cx);
    let cancel = bounds(root.read(cx), "compact-progress", 0)?.center();
    click(cancel.x.into(), cancel.y.into(), win, cx);
    ensure!(!root.read(cx).analysis_busy() && root.read(cx).compact_geometry().0.height == px(76.));
    root.update(cx, |app, cx| -> Result<()> {
        let held = std::sync::Arc::new(super::Job::default());
        held.progress(0.17);
        held.order.set(1).unwrap();
        app.media.speech.last_order = 1;
        app.media.speech.dictation = Some(("spoken".to_owned(), held.clone()));
        ensure!(
            matches!(app.compact_target(), Some(Stop::Transcription(key, _)) if key == "spoken")
        );
        app.dictation.start("spoken", true);
        app.dictation.processing("spoken");
        ensure!(app.compact_target().is_none());
        ensure!(app.processing_items()[0].label.ends_with("17%"));
        // A second dictation is held by the first worker, but it already
        // belongs to the queue and can be canceled before decoding.
        let waiting = fixture_kind(&mut app.profile.library, "dictation")?;
        app.enqueue_transcription(waiting.clone(), None, cx);
        let target = app.compact_target().context("missing queued dictation")?;
        ensure!(matches!(&target, Stop::Transcription(key, _) if key == &waiting));
        app.fixture_progress(true, cx);
        let meeting = app.asr.as_ref().unwrap();
        meeting.1.order.set(3).unwrap();
        ensure!(
            matches!(app.compact_target(), Some(Stop::Transcription(key, _)) if key == waiting)
        );
        target.cancel(app, cx);
        ensure!(app.profile.library.get(&waiting).unwrap().status == "pending");
        ensure!(app.transcription_percent(&waiting).is_none());
        ensure!(!held.canceled() && app.transcription_percent("spoken") == Some(17));
        ensure!(
            matches!(app.compact_target(), Some(Stop::Transcription(key, _)) if key != "spoken")
        );
        let first = app.processing_items().remove(0);
        first.stop.unwrap().cancel(app, cx);
        ensure!(held.canceled() && !app.asr.as_ref().unwrap().1.canceled());
        Ok(())
    })?;
    Ok(())
}
