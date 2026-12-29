use super::Page;
use crate::{
    Resona,
    compact::render_test::{click, hidden_steps},
    style::{Language, Palette},
};
use anyhow::{Result, ensure};
use gpui::{Context, Div, prelude::*, px};
use resona_assistant::{ChatRequest, Provider};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Sample(Arc<AtomicUsize>);

impl Resona {
    pub(crate) fn fixture_cleanup(
        &mut self,
        provider: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.refresh_cleanup(cx);
        let form = self.dictation.cleanup.as_mut().unwrap();
        form.selected = provider;
        form.enabled = enabled;
        form.model.update(cx, |field, cx| {
            field.set_value("synthetic-cleanup".into(), cx)
        });
    }
}

impl Provider for Sample {
    fn send(&self, req: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let sample = json!({"texts":["good morning the meeting starts at 10"]});
        let input: Value =
            serde_json::from_str(req.body["messages"][1]["content"].as_str().unwrap())?;
        assert_eq!(input, sample);
        assert_eq!(req.body["model"], "sample-model");
        assert!(req.timeout > super::cleanup::DICTATION_DEADLINE);
        assert!(!req.body.to_string().contains("draft-placeholder"));
        Ok(json!({"choices":[{"finish_reason":"stop","message":{"content":sample.to_string()}}]}))
    }
}

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    app.cleanup_settings(cx).w(app.main_width())
}

#[test]
#[ignore = "hidden GPUI host and fake provider, no network"]
fn hidden_probe_never_commits_a_draft_key() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut revision = None;
    hidden_steps(render, move |root, win, cx| {
        if let Some(before) = revision {
            let app = root.read(cx);
            let form = app.dictation.cleanup.as_ref().unwrap();
            if form.check.is_some() {
                return Ok(false);
            }
            ensure!(calls.load(Ordering::SeqCst) == 1);
            ensure!(
                form.status
                    .as_ref()
                    .is_some_and(|s| s.starts_with("Sample processed"))
            );
            ensure!(app.profile.library.revision() == before);
            let prefs = app.profile.library.settings();
            ensure!(prefs["dictationCleanup"] == false);
            ensure!(prefs["cleanupModel"] != "sample-model");
            ensure!(prefs["keys"]["openai"] != "draft-placeholder");
            ensure!(app.provider_key("openai", cx) == "draft-placeholder");
            ensure!(app.cleanup_dirty(cx));
            let patch = app.cleanup_patch(cx).unwrap();
            ensure!(patch["dictationCleanup"] == true && patch["cleanupModel"] == "sample-model");
            ensure!(patch.get("keys").is_none());
            for (lang, dark) in Language::ALL
                .into_iter()
                .flat_map(|lang| [(lang, true), (lang, false)])
            {
                for width in [720., 480.] {
                    root.update(cx, |app, cx| {
                        app.lang = lang;
                        app.palette = if dark {
                            Palette::new(true).with_glass()
                        } else {
                            Palette::new(false)
                        };
                        app.profile.size.width = px(width);
                        app.refresh_provider(cx);
                        app.refresh_cleanup(cx);
                    });
                    win.refresh();
                    win.draw(cx).clear(cx);
                    let app = root.read(cx);
                    let form = app.dictation.cleanup.as_ref().unwrap();
                    ensure!(form.prompt.read(cx).value() == super::cleanup::standard(lang));
                    let picker = app.appearance.observed_bounds("cleanup-picker", 0).unwrap();
                    let model = app.appearance.observed_bounds("cleanup-model", 1).unwrap();
                    ensure!(
                        model.size.height == px(34.) && picker.size.height == px(34.),
                        "{picker:?} {model:?}"
                    );
                    if width < 560. {
                        ensure!(picker.bottom() <= model.top() && picker.left() == model.left());
                    } else {
                        ensure!(picker.right() <= model.left() && picker.top() == model.top());
                    }
                    ensure!(
                        app.provider_key("openai", cx) == "draft-placeholder"
                            && app.cleanup_patch(cx).unwrap() == patch
                    );
                    ensure!(app.profile.library.revision() == before);
                }
            }
            let picker = root
                .read(cx)
                .appearance
                .observed_bounds("cleanup-picker", 0)
                .unwrap()
                .center();
            click(picker.x.into(), picker.y.into(), win, cx);
            ensure!(root.read(cx).dictation.cleanup.as_ref().unwrap().open);
            ensure!(win.dispatch_keystroke(gpui::Keystroke::parse("end")?, cx));
            win.draw(cx).clear(cx);
            let form = root.read(cx).dictation.cleanup.as_ref().unwrap();
            ensure!(form.cursor.index == 3 && form.selected == "openai");
            ensure!(form.model.read(cx).value() == "sample-model");
            win.dispatch_keystroke(gpui::Keystroke::parse("tab")?, cx);
            win.draw(cx).clear(cx);
            let form = root.read(cx).dictation.cleanup.as_ref().unwrap();
            ensure!(!form.open && form.model.read(cx).value() == "sample-model");
            return Ok(true);
        }
        root.update(cx, |app, cx| {
            app.page = Page::Settings;
            app.lang = Language::En;
            app.profile.size.width = px(480.);
            revision = Some(app.profile.library.revision());
            app.refresh_provider(cx);
            app.refresh_cleanup(cx);
        });
        win.refresh();
        win.draw(cx).clear(cx);
        let toggle = root
            .read(cx)
            .appearance
            .observed_bounds("cleanup-switch", 1)
            .unwrap()
            .center();
        click(toggle.x.into(), toggle.y.into(), win, cx);
        ensure!(root.read(cx).cleanup_provider() == Some("openai"));
        ensure!(root.read(cx).cleanup_patch(cx).is_err());
        root.update(cx, |app, cx| {
            app.provider
                .as_mut()
                .unwrap()
                .fixture_key("openai", "draft-placeholder", cx);
            let form = app.dictation.cleanup.as_mut().unwrap();
            form.model
                .update(cx, |editor, cx| editor.set_value("sample-model".into(), cx));
            app.probe_cleanup(Sample(calls.clone()), cx);
        });
        Ok(false)
    })
}
