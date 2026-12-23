use crate::{
    Filter, Page, Phase, Resona,
    style::{Language, Palette, icon},
};
use gpui::{prelude::*, *};
use resona_audio::{
    self as audio, Channel,
    playback::{Player, RATES, State},
};
use resona_library::Entry;
#[cfg(all(test, windows))]
#[path = "actions/player_test.rs"]
mod render_test;
mod seek;
#[cfg(all(test, windows))]
mod tests;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Availability(RefCell<AudioCache>);

#[derive(Default)]
struct AudioCache {
    root: PathBuf,
    revision: u64,
    available: HashMap<String, bool>,
}

impl Availability {
    fn contains(&self, library: &resona_library::Library, id: &str) -> bool {
        let mut cache = self.0.borrow_mut();
        if cache.root != library.root() || cache.revision != library.revision() {
            cache.root = library.root().to_path_buf();
            cache.revision = library.revision();
            cache.available.clear();
        }
        if let Some(value) = cache.available.get(id) {
            return *value;
        }
        let available = library.available(id);
        cache.available.insert(id.to_owned(), available);
        available
    }
}

pub fn time(ms: f64) -> String {
    let seconds = (ms / 1000.) as u64;
    let hours = seconds / 3600;
    let clock = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{clock}")
    } else {
        clock
    }
}

pub fn channel_name(e: &Entry, mic: bool, l: Language) -> &'static str {
    if mic && e.kind == "meeting" {
        l.t("Мой микрофон", "My microphone")
    } else if mic {
        l.t("Микрофон", "Microphone")
    } else if e.extra.get("source").is_some_and(|s| s == "Импорт") {
        l.t("Аудиофайл", "Audio file")
    } else {
        l.t("Системный звук", "System audio")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Track,
    Speed,
}

const DETAIL_CONTROL_HEIGHT: f32 = 34.;
const DICTATION_CONTROL_HEIGHT: f32 = 32.;
const CHANNELS: [Option<Channel>; 3] = [None, Some(Channel::Mic), Some(Channel::System)];

pub struct Transport {
    id: String,
    row: Option<(Page, Filter)>,
    owner: WeakEntity<Resona>,
    dictation: bool,
    player: Player,
    single: Option<&'static str>,
    lang: Language,
    palette: Palette,
    slider: Rc<Cell<Bounds<Pixels>>>,
    scrub: Rc<Cell<Option<f64>>>,
    menu: Option<(Menu, usize)>,
    track_focus: [FocusHandle; CHANNELS.len() + 1],
    rate_focus: [FocusHandle; RATES.len() + 1],
    narrow: bool,
    updating: bool,
}

impl Resona {
    fn audible(&self, e: &Entry) -> bool {
        !e.tracks.is_empty()
            && e.duration.is_finite()
            && e.duration > 0.
            && self.media.playback.contains(&self.profile.library, &e.id)
    }

    pub(crate) fn missing_audio(&self, e: &Entry) -> Option<Stateful<Div>> {
        (!e.tracks.is_empty() && !self.audible(e)).then(|| {
            div()
                .id("audio-unavailable")
                .role(Role::Status)
                .text_color(self.palette.muted)
                .text_size(px(13.))
                .child(self.lang.t(
                    "Аудио недоступно на этом устройстве.",
                    "Audio is unavailable on this device.",
                ))
        })
    }

    fn release_transport(&mut self, cx: &App) {
        if let Some(view) = self.transport.take() {
            // The currently painted frame can still own the old entity.
            view.read(cx).player.pause();
        }
    }

    pub(crate) fn row_audio(&self, e: &Entry) -> bool {
        !matches!(e.status.as_str(), "recording" | "importing") && self.audible(e)
    }

    pub(crate) fn row_player(&self, e: &Entry, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.row_audio(e) {
            return None;
        }
        let playing = self.transport.as_ref().is_some_and(|view| {
            let view = view.read(cx);
            view.row.is_some() && view.id == e.id && view.player.state().playing
        });
        let (action, glyph) = play_action(self.lang, playing);
        let id = e.id.clone();
        let label = format!("{action} · {}", e.title);
        let p = self.palette;
        let glyph = icon(glyph, 13.).when(!playing && e.kind != "dictation", |i| {
            i.relative().left(px(1.))
        });
        let duration = StyledText::new(time(e.duration));
        #[cfg(all(test, windows))]
        let glyph = crate::actions::dictation_rows::track_player(glyph, duration.layout().clone());
        Some(
            p.button(SharedString::from(format!("play-{id}")), label.clone())
                .aria_toggled(playing.into())
                .tooltip(crate::appearance::hint(label, p))
                .flex_none()
                .h(px(DICTATION_CONTROL_HEIGHT))
                .min_w(px(DICTATION_CONTROL_HEIGHT))
                .px(px(12.))
                .gap(px(5.))
                .whitespace_nowrap()
                .font_weight(FontWeight::MEDIUM)
                .rounded(px(16.))
                .bg(p.panel)
                .text_color(p.ink)
                .child(glyph)
                .child(duration)
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    if app.current.is_some()
                        || !app
                            .profile
                            .library
                            .get(&id)
                            .is_some_and(|e| app.row_audio(e))
                    {
                        return;
                    }
                    app.open_transport(&id, Some((app.page, app.filter)), cx);
                    if let Some(view) = &app.transport {
                        view.update(cx, |v, cx| v.toggle(cx));
                    }
                    cx.notify();
                })),
        )
    }

    pub fn refresh_transport(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Library {
            self.release_transport(cx);
            return;
        }
        if let Some(id) = self.current.clone() {
            self.open_transport(&id, None, cx);
        } else if let Some(view) = &self.transport {
            let transport = view.read(cx);
            if transport.row != Some((self.page, self.filter))
                || !self
                    .profile
                    .library
                    .get(&transport.id)
                    .is_some_and(|e| self.row_audio(e))
            {
                self.release_transport(cx);
            }
        }
    }

    fn open_transport(&mut self, id: &str, row: Option<(Page, Filter)>, cx: &mut Context<Self>) {
        let Some(e) = self.profile.library.get(id).filter(|e| self.audible(e)) else {
            self.release_transport(cx);
            return;
        };
        let mic = e.tracks.iter().any(|t| t.channel == "mic");
        let system = e.tracks.iter().any(|t| t.channel == "system");
        let single = (!(mic && system)).then(|| channel_name(e, mic, self.lang));
        if let Some(view) = &self.transport
            && view.read(cx).id == id
            && view.read(cx).row == row
            && view.read(cx).player.state().duration == e.duration
        {
            if view.read(cx).palette.glass != self.palette.glass
                || view.read(cx).palette.ink != self.palette.ink
                || view.read(cx).palette.accent != self.palette.accent
                || view.read(cx).palette.panel != self.palette.panel
                || view.read(cx).palette.secondary != self.palette.secondary
                || view.read(cx).palette.active != self.palette.active
                || view.read(cx).lang != self.lang
                || view.read(cx).single != single
            {
                view.update(cx, |v, cx| {
                    v.palette = self.palette;
                    v.lang = self.lang;
                    v.single = single;
                    cx.notify();
                });
            }
            return;
        }
        let dictation = e.kind == "dictation";
        let build = || -> anyhow::Result<Player> {
            let source = self.profile.library.audio_source(&e.id)?;
            let tracks = crate::media::audio_tracks(source.tracks())?;
            let player = Player::new(tracks, e.duration, 0., move |file| {
                source
                    .read_audio(file)
                    .map_err(|e| audio::Error::Storage(e.to_string()))
            })?;
            #[cfg(test)]
            let player = player.into_test_output();
            Ok(player)
        };
        let player = build();
        self.release_transport(cx);
        let owner = cx.weak_entity();
        self.transport = match player {
            Ok(player) => Some(cx.new(|cx| Transport {
                id: id.to_owned(),
                row,
                owner,
                dictation,
                player,
                single,
                lang: self.lang,
                palette: self.palette,
                slider: Rc::default(),
                scrub: Rc::default(),
                menu: None,
                track_focus: std::array::from_fn(|i| cx.focus_handle().tab_stop(i == 0)),
                rate_focus: std::array::from_fn(|i| cx.focus_handle().tab_stop(i == 0)),
                narrow: true,
                updating: false,
            })),
            Err(err) => {
                self.error = Some(crate::media::localized(self.lang, err.to_string()));
                None
            }
        };
    }

    pub fn seek_player(&self, at: f64, cx: &mut Context<Self>) {
        if let Some(view) = &self.transport {
            view.update(cx, |v, cx| v.seek_to(at, cx));
        }
    }
}

fn play_action(l: Language, playing: bool) -> (&'static str, &'static [u8]) {
    if playing {
        (l.t("Пауза", "Pause"), include_bytes!("../art/Pause.svg"))
    } else {
        (
            l.t("Воспроизвести", "Play"),
            include_bytes!("../art/Play.svg"),
        )
    }
}

impl Transport {
    fn picker_focus(&self, menu: Menu) -> &[FocusHandle] {
        match menu {
            Menu::Track => &self.track_focus,
            Menu::Speed => &self.rate_focus,
        }
    }

    fn show_picker(
        &mut self,
        menu: Menu,
        option: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = option.map(|i| (menu, i));
        self.picker_focus(menu)[option.map_or(0, |i| i + 1)].focus(win, cx);
        cx.notify();
    }

    fn picker_key(
        &mut self,
        menu: Menu,
        selected: usize,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if mods.alt
            || mods.control
            || mods.platform
            || mods.function
            || (mods.shift && key.key != "tab")
        {
            return;
        }
        let count = self.picker_focus(menu).len() - 1;
        let active = self.menu.filter(|(m, _)| *m == menu).map(|(_, i)| i);
        let next = match key.key.as_str() {
            "escape" | "tab" if active.is_some() => {
                self.show_picker(menu, None, win, cx);
                if key.key == "tab" {
                    if key.modifiers.shift {
                        win.focus_prev(cx);
                    } else {
                        win.focus_next(cx);
                    }
                }
                cx.stop_propagation();
                return;
            }
            "down" | "right" => active.map_or(selected, |i| (i + 1).min(count - 1)),
            "up" | "left" => active.map_or(selected, |i| i.saturating_sub(1)),
            "home" => 0,
            "end" => count - 1,
            _ => return, // Enter and Space activate the focused button on key release.
        };
        self.show_picker(menu, Some(next), win, cx);
        cx.stop_propagation();
    }

    fn picker(&self, menu: Menu, state: &State, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let (id, label, options, selected) = match menu {
            Menu::Track => (
                "tracks",
                l.t("Дорожка", "Track"),
                vec![
                    l.t("Все дорожки", "All tracks").to_owned(),
                    l.t("Микрофон", "Microphone").into(),
                    l.t("Звук системы", "System audio").into(),
                ],
                CHANNELS.iter().position(|v| *v == state.channel),
            ),
            Menu::Speed => (
                "rate",
                l.t("Скорость воспроизведения", "Playback speed"),
                RATES
                    .iter()
                    .map(|rate| format!("{rate}×").replace('.', l.t(",", ".")))
                    .collect(),
                RATES.iter().position(|v| *v == state.rate),
            ),
        };
        let selected = selected.unwrap_or(0);
        let cursor = self.menu.filter(|(m, _)| *m == menu).map(|(_, i)| i);
        let focus = self.picker_focus(menu);
        let value = options[selected].clone();
        let button = p
            .button(id, label)
            .track_focus(&focus[0])
            .role(Role::ComboBox)
            .aria_value(value.clone())
            .aria_expanded(cursor.is_some())
            .h(px(DETAIL_CONTROL_HEIGHT))
            .px(px(8.))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .bg(p.secondary)
            .text_color(p.ink)
            .child(value)
            .child(icon(include_bytes!("../art/ChevronDown.svg"), 12.).text_color(p.muted))
            .on_key_down(cx.listener(move |app, event: &KeyDownEvent, win, cx| {
                app.picker_key(menu, selected, event, win, cx);
            }))
            .on_click(cx.listener(move |app, _, win, cx| {
                app.show_picker(menu, cursor.is_none().then_some(selected), win, cx);
            }));
        div()
            .relative()
            .child(button)
            .when_some(cursor, |el, cursor| {
                let anchor = Rc::new(Cell::new(Bounds::default()));
                let trigger = anchor.clone();
                el.child(
                    canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .child(deferred(
                    div()
                        .absolute()
                        .when(menu == Menu::Track, |d| d.left_0())
                        .when(menu == Menu::Speed, |d| d.right_0())
                        .id("player-choices")
                        .map(|d| crate::motion::popup(d, "player-choices-motion", 0.5, 0., 0.05))
                        .role(Role::ListBox)
                        .aria_label(label)
                        .top(px(DETAIL_CONTROL_HEIGHT + 4.))
                        .flex()
                        .flex_col()
                        .p(px(4.))
                        .bg(p.popup_surface(28.))
                        .shadow(p.floating_shadow())
                        .w(px(if menu == Menu::Track { 158. } else { 92. }))
                        .occlude()
                        .rounded(px(12.))
                        .on_mouse_down_out(cx.listener(move |app, e: &MouseDownEvent, win, cx| {
                            if !trigger.get().contains(&e.position)
                                && app.menu.is_some_and(|(active, _)| active == menu)
                            {
                                app.show_picker(menu, None, win, cx);
                            }
                        }))
                        .children(options.into_iter().enumerate().map(|(i, name)| {
                            p.button((id, i), name.clone())
                                .track_focus(&focus[i + 1])
                                .tab_stop(false)
                                .role(Role::ListBoxOption)
                                .aria_selected(selected == i)
                                .when(cursor == i, |d| d.bg(p.active))
                                .h(px(32.))
                                .px(px(6.))
                                .justify_between()
                                .child(name)
                                .when(selected == i, |el| {
                                    el.child(
                                        icon(include_bytes!("../art/Check.svg"), 14.)
                                            .text_color(p.ink),
                                    )
                                })
                                .on_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                                    app.picker_key(menu, selected, e, win, cx);
                                }))
                                .on_click(cx.listener(move |app, _, win, cx| {
                                    match menu {
                                        Menu::Track => app.player.select(CHANNELS[i]),
                                        Menu::Speed => app.player.set_rate(RATES[i]),
                                    }
                                    app.show_picker(menu, None, win, cx);
                                }))
                        })),
                ))
            })
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.player.toggle();
        let state = self.player.state();
        if (state.playing || state.error.is_some()) && !self.updating {
            self.updating = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let Ok(true) = this.update(cx, |app, cx| {
                        let state = app.player.state();
                        app.updating = state.playing;
                        if app.row.is_some() {
                            if !app.updating {
                                let entity = cx.entity_id();
                                let _ = app.owner.update(cx, |owner, cx| {
                                    if owner
                                        .transport
                                        .as_ref()
                                        .is_some_and(|t| t.entity_id() == entity)
                                    {
                                        if state.error.is_some() {
                                            owner.error = Some(
                                                owner
                                                    .lang
                                                    .t(
                                                        "Не удалось воспроизвести запись",
                                                        "Could not play this recording",
                                                    )
                                                    .into(),
                                            );
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        } else {
                            cx.notify();
                        }
                        app.updating
                    }) else {
                        break;
                    };
                }
            })
            .detach();
        }
        cx.notify();
    }
}

impl Render for Transport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let l = self.lang;
        let mut s = self.player.state();
        s.position = self.scrub.get().unwrap_or(s.position);
        let (action, glyph) = play_action(l, s.playing);
        let dictation = self.dictation;
        let (play_fill, play_hover) = if dictation {
            (p.panel, p.active)
        } else if p.glass {
            (p.ink.opacity(0.86), p.ink.opacity(0.96))
        } else {
            (p.ink, p.ink.blend(p.panel.opacity(0.15)))
        };
        let wide = !dictation && !self.narrow;
        let row = div()
            .flex()
            .items_center()
            .when(wide, |d| d.flex_1().min_w_0())
            .when(!wide, |d| d.w_full())
            .gap(px(if dictation { 10. } else { 9. }))
            .text_size(px(12.))
            .when(dictation, |el| el.flex_wrap())
            .child(
                p.control("play", action)
                    .size(px(if dictation {
                        DICTATION_CONTROL_HEIGHT
                    } else {
                        DETAIL_CONTROL_HEIGHT
                    }))
                    .flex_none()
                    .aria_toggled(s.playing.into())
                    .tooltip(crate::appearance::hint(action, p))
                    .bg(play_fill)
                    .rounded(px(if dictation { 16. } else { 10. }))
                    .hover(|style| style.bg(play_hover))
                    .focus_visible(|style| {
                        style.bg(play_hover).shadow(vec![
                            BoxShadow::new(px(0.), px(0.), p.accent)
                                .spread_radius(crate::style::EDGE_WIDTH)
                                .inset(),
                        ])
                    })
                    .child(
                        icon(glyph, if dictation { 13. } else { 17. })
                            .text_color(if dictation { p.ink } else { p.bg })
                            .when(!s.playing, |i| i.relative().left(px(1.))),
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.toggle(cx))),
            )
            .child(self.slider(&s, cx));
        let show_time = !dictation || s.playing || s.position > 0.;
        let clock = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .font_features(crate::style::tabular_numbers())
            .when(dictation, |d| d.text_color(p.muted))
            .when(show_time, |d| {
                d.child(time(s.position))
                    .child(div().text_color(p.muted).child("/"))
            })
            .child(div().text_color(p.muted).child(time(s.duration)));
        let controls = div()
            .flex()
            .items_center()
            .when(wide, |d| d.flex_none().gap(px(6.)))
            .when(!wide, |d| {
                d.w_full()
                    .flex_wrap()
                    .justify_between()
                    .mt(px(6.))
                    .gap(px(4.))
            })
            .text_size(px(12.))
            .text_color(p.muted)
            .when_some(self.single, |el, label| el.child(label))
            .when(!dictation && self.single.is_none(), |el| {
                el.child(self.picker(Menu::Track, &s, cx))
            })
            .when(!dictation, |el| el.child(self.picker(Menu::Speed, &s, cx)));
        let view = cx.weak_entity();
        let compact = self.narrow;
        div()
            .w_full()
            .relative()
            .when(!dictation, |panel| {
                panel
                    .mb(px(18.))
                    .rounded(px(20.))
                    .pt(px(11.))
                    .pb(px(9.))
                    .px(px(12.))
                    .bg(p.panel)
                    .child(
                        canvas(
                            move |bounds, win, _| {
                                let narrow = bounds.size.width <= px(460.);
                                if compact != narrow {
                                    win.on_next_frame(move |_, cx| {
                                        let _ = view.update(cx, |v, cx| {
                                            v.narrow = narrow;
                                            cx.notify();
                                        });
                                    });
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
            })
            .child(
                div()
                    .flex()
                    .when(wide, |d| d.items_center().gap(px(18.)))
                    .when(!wide, |d| d.flex_col())
                    .child(row.child(clock))
                    .when(!dictation, |d| d.child(controls)),
            )
            .when(s.error.is_some(), |el| {
                el.child(
                    div()
                        .id("playback-error")
                        .role(Role::Status)
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(if dictation {
                            l.t("Не удалось воспроизвести", "Playback failed")
                        } else {
                            l.t(
                                "Не удалось воспроизвести звук. Проверьте доступность дорожки.",
                                "Could not play audio. Check that the track is available.",
                            )
                        }),
                )
            })
    }
}
