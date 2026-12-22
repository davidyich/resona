use super::{Entry, Resona, Tab, icon};
use gpui::{Context, Div, prelude::*, px};
use resona_assistant::{Analysis, AnalysisPolicy, HttpProvider, Provider};
use std::sync::Arc;

impl Resona {
    pub fn analysis_busy(&self) -> bool {
        !self.objects.analyses.is_empty()
    }
    pub(crate) fn analysis_ids(&self) -> impl Iterator<Item = &str> {
        self.objects.analyses.iter().map(|(id, _)| id.as_str())
    }
    pub(crate) fn analysis_token(&self, id: &str) -> Option<std::sync::Weak<()>> {
        self.objects
            .analyses
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, token)| Arc::downgrade(token))
    }
    #[cfg(all(test, windows))]
    pub(crate) fn fixture_analysis(&mut self, id: &str) {
        self.objects.analyses.retain(|(key, _)| key != id);
        self.objects.analyses.push((id.into(), Arc::new(())));
    }
    pub fn is_analyzing(&self, id: &str) -> bool {
        self.analysis_ids().any(|key| key == id)
    }
    pub fn cancel_analysis(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if let Some(i) = self.objects.analyses.iter().position(|(key, _)| key == id) {
            self.objects.analyses.remove(i);
            cx.notify();
            return true;
        }
        false
    }
    pub fn cancel_all_analyses(&mut self) {
        self.objects.analyses.clear()
    }
    pub fn auto_analyze(&mut self, id: &str, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        let prefs = lib.settings();
        let key = prefs["provider"].as_str().unwrap_or("openai");
        if prefs["autoIndex"] == true
            && prefs["keys"][key]
                .as_str()
                .is_some_and(|k| !k.trim().is_empty())
            && lib.get(id).is_some_and(|e| {
                e.status == "ready" && e.kind != "dictation" && !e.segments.is_empty()
            })
        {
            self.start_analysis(id, false, cx)
        }
    }

    fn start_analysis(&mut self, id: &str, manual: bool, cx: &mut Context<Self>) {
        self.run_analysis(id, manual, HttpProvider::default(), cx)
    }

    pub(super) fn run_analysis(
        &mut self,
        id: &str,
        manual: bool,
        mut provider: impl Provider + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.is_analyzing(id) || self.transcription_percent(id).is_some() {
            return;
        }
        if manual && (!self.commit_inline(cx) || !self.flush_note(cx)) {
            return;
        }
        let mut job = match Analysis::prepare(&self.profile.library, id) {
            Ok(job) => job,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let id = id.to_owned();
        let token = Arc::new(());
        self.objects.analyses.push((id.clone(), token.clone()));
        cx.spawn(async move |this, cx| {
            let active = |app: &Resona| {
                app.objects
                    .analyses
                    .iter()
                    .any(|(_, current)| Arc::ptr_eq(current, &token))
            };
            loop {
                let Some(policy) = this.update(cx, |app, _| {
                    active(app)
                        .then(|| AnalysisPolicy::from_settings(app.profile.library.settings()))
                })?
                else {
                    break;
                };
                let (next, next_provider, result) = cx
                    .background_spawn(async move {
                        let result = job.advance(&provider, &policy);
                        (job, provider, result)
                    })
                    .await;
                job = next;
                provider = next_provider;
                if matches!(result, Ok(false)) {
                    continue;
                }
                this.update(cx, |app, cx| {
                    if !active(app) {
                        return;
                    }
                    app.objects
                        .analyses
                        .retain(|(_, current)| !Arc::ptr_eq(current, &token));
                    match result.and_then(|_| job.commit(&mut app.profile.library)) {
                        Ok(())
                            if manual
                                && app.current.as_ref() == Some(&id)
                                && app.tab == Tab::Transcript =>
                        {
                            app.tab = Tab::Note
                        }
                        Ok(()) => {}
                        Err(error) => app.error = Some(error.to_string()),
                    }
                    cx.notify()
                })?;
                break;
            }
            Ok::<_, anyhow::Error>(())
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub fn analysis_button(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let id = entry.id.clone();
        let mut row = gpui::div().flex().gap(px(4.)).items_center();
        if entry.kind == "dictation" || entry.segments.is_empty() {
            return row;
        }
        let analyzing = self.is_analyzing(&id);
        let locked = analyzing
            || matches!(
                entry.status.as_str(),
                "recording" | "processing" | "importing"
            )
            || self.editing.is_some()
            || !self.profile.library.is_writable();
        let label = if analyzing {
            l.t("Анализируем…", "Analyzing…")
        } else {
            l.t("Анализ с ИИ", "Analyze with AI")
        };
        let narrow = self.profile.size.width < px(825.);
        let target = id.clone();
        row = row.child(
            p.secondary_action(p.control("analyze", label), !locked)
                .h(px(34.))
                .px(px(10.))
                .child(icon(include_bytes!("../../art/Sparkles.svg"), 14.).text_color(p.muted))
                .when(!narrow, |d| d.child(label))
                .when(!locked, |d| {
                    d.on_click(
                        cx.listener(move |app, _, _, cx| app.start_analysis(&target, true, cx)),
                    )
                }),
        );
        if analyzing {
            row = row.child(
                p.button("cancel-analysis", l.t("Отменить анализ", "Cancel analysis"))
                    .size(px(34.))
                    .child(icon(include_bytes!("../../art/X.svg"), 14.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.cancel_analysis(&id, cx);
                    })),
            );
        }
        row
    }
}
