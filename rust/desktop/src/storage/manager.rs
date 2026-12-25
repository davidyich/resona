//! Previous folders are recovery targets. Hide only their shortcuts on this device.
use super::*;
use crate::settings::ACTION_HEIGHT;
use std::{collections::BTreeSet, fs, io};

const HIDDEN: &str = "hidden-libraries.json";

fn folder_id(path: &Path) -> String {
    hex::encode(Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

fn hidden_folders(profile: &Path) -> io::Result<BTreeSet<String>> {
    let path = profile.join(HIDDEN);
    let Some(meta) = crate::updates::regular(&path)? else {
        return Ok(BTreeSet::new());
    };
    if !meta.is_file() || meta.len() > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn save_hidden(profile: &Path, hidden: &BTreeSet<String>) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(profile)?;
    serde_json::to_writer(&mut file, hidden)?;
    file.as_file().sync_all()?;
    file.persist(profile.join(HIDDEN))?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Move,
    Switch(usize),
    Toggle(usize),
    Filter,
    Import,
    Done,
}

struct Row {
    id: String,
    switch: FocusHandle,
    toggle: FocusHandle,
}

pub(super) struct Manager {
    rows: Vec<Row>,
    hidden: BTreeSet<String>,
    expanded: bool,
    filter: FocusHandle,
    change: FocusHandle,
    import: FocusHandle,
    done: FocusHandle,
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
}

impl Manager {
    fn new(profile: &Path, history: &[PathBuf], cx: &App) -> Self {
        let rows: Vec<_> = history
            .iter()
            .map(|path| Row {
                id: folder_id(path),
                switch: cx.focus_handle(),
                toggle: cx.focus_handle(),
            })
            .collect();
        // An unreadable preference must never block access to a library.
        let mut hidden = hidden_folders(profile).unwrap_or_default();
        hidden.retain(|id| rows.iter().any(|row| row.id == *id));
        let done = cx.focus_handle();
        Self {
            rows,
            hidden,
            expanded: false,
            change: cx.focus_handle(),
            filter: cx.focus_handle(),
            import: cx.focus_handle(),
            focus: done.clone(),
            scroll: ScrollHandle::new(),
            done,
        }
    }

    fn toggle(&mut self, index: usize, profile: &Path) -> io::Result<()> {
        let mut next = self.hidden.clone();
        let id = &self.rows[index].id;
        if !next.remove(id) {
            next.insert(id.clone());
        }
        save_hidden(profile, &next)?;
        self.hidden = next;
        self.expanded &= !self.hidden.is_empty();
        Ok(())
    }

    fn handle(&self, action: Action) -> &FocusHandle {
        match action {
            Action::Move => &self.change,
            Action::Switch(i) => &self.rows[i].switch,
            Action::Toggle(i) => &self.rows[i].toggle,
            Action::Filter => &self.filter,
            Action::Import => &self.import,
            Action::Done => &self.done,
        }
    }

    fn visible(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.rows.iter().enumerate().filter_map(|(i, row)| {
            let hidden = self.hidden.contains(&row.id);
            (self.expanded || !hidden).then_some((i, hidden))
        })
    }

    fn stops(&self, available: bool) -> Vec<(Action, Option<usize>)> {
        let mut stops = vec![];
        if available {
            stops.push((Action::Move, Some(0)));
        }
        for (row, (i, hidden)) in self.visible().enumerate() {
            if !hidden && available {
                stops.push((Action::Switch(i), Some(row + 1)));
            }
            stops.push((Action::Toggle(i), Some(row + 1)));
        }
        if !self.hidden.is_empty() {
            stops.push((Action::Filter, None));
        }
        if available {
            stops.push((Action::Import, None));
        }
        stops.push((Action::Done, None));
        stops
    }
}

impl Resona {
    pub(super) fn open_library_manager(&mut self, cx: &mut Context<Self>) {
        if self.storage.open() || self.profile.using_original() {
            return;
        }
        self.storage.manager = Some(Manager::new(
            self.profile.path(),
            self.profile.library_history(),
            cx,
        ));
        self.storage.refocus = true;
        cx.notify();
    }

    fn manage_library(&mut self, action: Action, cx: &mut Context<Self>) {
        let available = self.storage_available();
        let Some(manager) = &mut self.storage.manager else {
            return;
        };
        if self.storage.dialog.is_some() {
            return;
        }
        manager.focus = manager.handle(action).clone();
        self.storage.error = None;
        match action {
            Action::Done => {
                self.storage.dismiss();
            }
            Action::Toggle(i) => {
                if manager.toggle(i, self.profile.path()).is_err() {
                    self.storage.error = Some(
                        self.lang
                            .t(
                                "Не удалось сохранить список библиотек.",
                                "Could not save the library list.",
                            )
                            .into(),
                    );
                } else if !manager.expanded {
                    manager.focus = if manager.hidden.is_empty() {
                        manager.done.clone()
                    } else {
                        manager.filter.clone()
                    };
                }
            }
            Action::Filter => {
                manager.expanded = !manager.expanded;
            }
            Action::Move if available => self.choose_storage_folder(cx),
            Action::Import if available => self.begin_library_import(cx),
            Action::Switch(i) if available && !manager.hidden.contains(&manager.rows[i].id) => {
                self.present_storage(
                    Operation::Previous(self.profile.library_history()[i].clone()),
                    cx,
                );
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn library_manager_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(manager) = &self.storage.manager else {
            return false;
        };
        let stops = manager.stops(self.storage_available());
        let index = stops
            .iter()
            .position(|(a, _)| manager.handle(*a).is_focused(win));
        match event.keystroke.key.as_str() {
            "tab" => {
                let step = if event.keystroke.modifiers.shift {
                    stops.len() - 1
                } else {
                    1
                };
                let (action, row) = stops[(index.unwrap_or(stops.len() - 1) + step) % stops.len()];
                manager.handle(action).focus(win, cx);
                if let Some(row) = row {
                    manager.scroll.scroll_to_item(row);
                }
            }
            "enter" | "space" => {
                if let Some(index) = index {
                    self.manage_library(stops[index].0, cx);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn library_manager(
        &self,
        manager: &Manager,
        size: Size<Pixels>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let available = self.storage_available();
        let button = |action: Action, label: String| {
            let (id, index) = match action {
                Action::Move => ("move-library", 0),
                Action::Toggle(i) => ("toggle-library", i),
                Action::Switch(i) => ("switch-previous-library", i),
                Action::Filter => ("show-hidden-libraries", 0),
                Action::Import => ("import-library", 0),
                Action::Done => ("close-libraries", 0),
            };
            let enabled =
                available || matches!(action, Action::Done | Action::Filter | Action::Toggle(_));
            let base = p
                .control((id, index), label.clone())
                .track_focus(manager.handle(action))
                .flex_none()
                .h(px(ACTION_HEIGHT))
                .px(px(10.))
                .child(label);
            let button = if action == Action::Done {
                p.primary(base, true)
            } else {
                p.secondary_action(base, enabled)
            };
            button.when(enabled, |b| {
                b.on_click(cx.listener(move |app, _, _, cx| app.manage_library(action, cx)))
            })
        };
        let row = |path: &Path, label: &'static str, controls: Div| {
            let title = self
                .profile
                .copy_date(path)
                .map_or_else(|| label.to_owned(), |date| format!("{label} · {date}"));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(18.))
                .bg(p.ink.opacity(0.05))
                .when(size.width < px(590.), |d| d.flex_col().items_start())
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .when(size.width < px(590.), |d| d.flex_none().w_full())
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(p.muted)
                                .child(view::folder_label(path)),
                        ),
                )
                .child(controls)
        };
        let controls = || div().flex().flex_none().gap(px(5.));
        let mut rows = div()
            .id("library-list")
            .track_scroll(&manager.scroll)
            .min_h_0()
            .pr(px(14.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(row(
                self.profile.library.display_root(),
                l.t("Текущая", "Current"),
                controls().child(button(
                    Action::Move,
                    l.t("Изменить папку…", "Change folder…").into(),
                )),
            ));
        for (i, hidden) in manager.visible() {
            let path = &self.profile.library_history()[i];
            let title = if hidden {
                l.t("Скрыта", "Hidden")
            } else if self.profile.copy_date(path).is_some() {
                l.t("Копия", "Copy")
            } else {
                l.t("Другая библиотека", "Other library")
            };
            let toggle = if hidden {
                l.t("Вернуть", "Restore")
            } else {
                l.t("Скрыть", "Hide")
            };
            rows = rows.child(row(
                path,
                title,
                controls()
                    .when(!hidden, |d| {
                        d.child(button(
                            Action::Switch(i),
                            l.t("Переключить…", "Switch…").into(),
                        ))
                    })
                    .child(button(Action::Toggle(i), toggle.into())),
            ));
        }
        self.storage_dialog(l.t("Библиотеки", "Libraries"), size, 600., cx)
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .mr(px(-14.))
                    .child(rows)
                    .child(self.storage.scrollbar.for_content(&manager.scroll, p.ink)),
            )
            .when(!manager.rows.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .flex_none()
                        .gap(px(8.))
                        .child(div().text_size(px(13.)).text_color(p.muted).child(l.t(
                            "Скрытые библиотеки остаются на диске.",
                            "Hidden libraries stay on disk.",
                        )))
                        .when(!manager.hidden.is_empty(), |d| {
                            let label = if manager.expanded {
                                l.t("Свернуть", "Show fewer").to_owned()
                            } else {
                                format!(
                                    "{} ({})",
                                    l.t("Показать скрытые", "Show hidden"),
                                    manager.hidden.len()
                                )
                            };
                            d.child(button(Action::Filter, label).ml_auto())
                        }),
                )
            })
            .when_some(self.storage.error.clone(), |d, error| {
                d.child(
                    div()
                        .id("manager-error")
                        .role(Role::Alert)
                        .text_color(rgb(if p.ink.l > 0.5 { 0xff767e } else { 0xce3844 }))
                        .child(error),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(button(
                        Action::Import,
                        l.t("Импортировать…", "Import…").into(),
                    ))
                    .child(button(Action::Done, l.t("Готово", "Done").into()).ml_auto()),
            )
    }
}

#[cfg(all(test, feature = "gpu-probe"))]
mod tests {
    use super::{Action, HIDDEN, Manager, fs};
    use gpui::TestAppContext;
    #[gpui::test]
    fn hidden_shortcuts_survive_reordering_without_touching_libraries(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = [
            base.join("Imported library A"),
            base.join("Imported library B"),
        ];
        for path in &paths {
            fs::create_dir(path).unwrap();
            fs::write(path.join("settings.box"), b"fixture").unwrap();
        }
        fs::write(base.join("library-location.json"), b"unchanged").unwrap();
        cx.update(|cx| {
            let mut list = Manager::new(base, &paths, cx);
            list.toggle(1, base).unwrap();
            let mut list = Manager::new(base, &[paths[1].clone(), paths[0].clone()], cx);
            assert_eq!(list.visible().collect::<Vec<_>>(), [(1, false)]);
            list.expanded = true;
            assert_eq!(list.visible().collect::<Vec<_>>(), [(0, true), (1, false)]);
            assert!(!list.stops(true).contains(&(Action::Switch(0), Some(1))));
            list.toggle(0, base).unwrap();
            assert!(Manager::new(base, &paths, cx).hidden.is_empty());
            fs::remove_file(base.join(HIDDEN)).unwrap();
            fs::create_dir(base.join(HIDDEN)).unwrap();
            assert!(list.toggle(0, base).is_err());
            assert!(list.hidden.is_empty());
        });
        assert_eq!(
            fs::read(base.join("library-location.json")).unwrap(),
            b"unchanged"
        );
        for path in &paths {
            assert_eq!(fs::read(path.join("settings.box")).unwrap(), b"fixture");
        }
    }
}

#[cfg(all(test, feature = "gpu-probe", not(feature = "test-channel")))]
mod journey {
    use super::{ImportSource, Language, Library, Operation, Resona, fs};
    use gpui::{
        AnyWindowHandle, App, KeyUpEvent, Keystroke, PlatformInput, TestAppContext,
        VisualTestContext, Window, px, size,
    };
    #[gpui::test]
    fn stable_manager_keyboard_journey(cx: &mut TestAppContext) {
        use crate::{Page, Phase, Profile, settings::Tab};
        use resona_library::Entry;
        use serde_json::json;

        fn press(key: &str, win: &mut Window, cx: &mut App) {
            let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
            win.dispatch_keystroke(keystroke.clone(), cx);
            win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            win.draw(cx).clear(cx);
        }

        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("profile");
        let args = [format!("--user-data-dir={}", base.display())];
        let profile = Profile::load_with_args(args.clone()).unwrap();
        let source = dir.path().join("source");
        let mut original = Library::open_writable(&source).unwrap();
        original
            .put(Entry::new("note", "Synthetic meeting"))
            .unwrap();
        original
            .update_settings(json!({"uiLanguage":"en"}))
            .unwrap();
        drop(original);
        profile
            .library
            .import_library_copy(&base, &ImportSource::from_folder(&source).unwrap(), None)
            .unwrap();
        drop(profile);
        let mut profile = Profile::load_with_args(args).unwrap();
        profile.library.update_settings(json!({"onboarded":true, "modelsReviewed":true, "listen":false, "autoSync":false, "cliEnabled":false})).unwrap();
        let pointer = base.join("library-location.json");
        let before = fs::read(&pointer).unwrap();
        cx.update(crate::editor::init);
        let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app.page = Page::Settings;
            app.settings_tab = Tab::Data;
            app
        });
        let entity = cx.read(|cx| handle.entity(cx)).unwrap();
        let window: AnyWindowHandle = handle.into();
        VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
        cx.update(|cx| {
            window
                .update(cx, |_, win, cx| {
                    for lang in [Language::En, Language::Ru] {
                        for dark in [false, true] {
                            entity.update(cx, |app, cx| {
                                app.open_settings(Tab::Appearance, cx);
                                app.lang = lang;
                                app.palette = crate::style::Palette::new(dark);
                                app.focus.focus(win, cx);
                                cx.notify();
                            });
                            win.draw(cx).clear(cx);
                            let settings_bounds = entity
                                .read(cx)
                                .appearance
                                .observed_bounds("settings-content", 0);
                            assert!(
                                !win.debug_a11y_tree_json()
                                    .unwrap()
                                    .contains(lang.t("Управлять…", "Manage…"))
                            );
                            entity.update(cx, |app, cx| app.open_settings(Tab::Data, cx));
                            win.draw(cx).clear(cx);
                            let data_bounds = entity
                                .read(cx)
                                .appearance
                                .observed_bounds("settings-content", 0);
                            assert_eq!(
                                settings_bounds.unwrap().origin,
                                data_bounds.unwrap().origin
                            );
                            let tree = win.debug_a11y_tree_json().unwrap();
                            assert!(
                                !tree.contains(lang.t("Предыдущая библиотека", "Previous library"))
                            );
                            assert!(!tree.contains(lang.t("Импортировать…", "Import…")));
                            let label = lang.t("Управлять…", "Manage…");
                            let mut reached = false;
                            for _ in 0..64 {
                                let tree: serde_json::Value =
                                    serde_json::from_str(&win.debug_a11y_tree_json().unwrap())
                                        .unwrap();
                                let id = tree["gpui_focus"].as_str().unwrap_or("");
                                if tree["nodes"][id]["aria"]["label"] == label {
                                    reached = true;
                                    break;
                                }
                                press("tab", win, cx);
                            }
                            assert!(reached, "cannot reach {label}");
                            let trigger = win.focused(cx).unwrap();
                            press("enter", win, cx);
                            assert!(entity.read(cx).storage.manager.is_some());
                            assert!(
                                win.debug_a11y_tree_json()
                                    .unwrap()
                                    .contains(lang.t("Импортировать…", "Import…"))
                            );
                            for key in ["tab", "tab", "enter"] {
                                press(key, win, cx);
                            }
                            assert!(matches!(
                                entity.read(cx).storage.dialog,
                                Some(Operation::Previous(_))
                            ));
                            press("escape", win, cx);
                            assert!(
                                entity.read(cx).storage.manager.as_ref().unwrap().rows[0]
                                    .switch
                                    .is_focused(win)
                            );
                            for key in ["tab", "enter"] {
                                press(key, win, cx);
                            }
                            assert_eq!(
                                entity
                                    .read(cx)
                                    .storage
                                    .manager
                                    .as_ref()
                                    .unwrap()
                                    .visible()
                                    .count(),
                                0
                            );
                            press("escape", win, cx);
                            assert!(trigger.is_focused(win));
                            for key in ["enter", "tab", "tab", "enter", "shift-tab", "enter"] {
                                press(key, win, cx);
                            }
                            let list = entity.read(cx).storage.manager.as_ref().unwrap();
                            assert!(list.hidden.is_empty());
                            assert_eq!(list.visible().count(), 1);
                            for key in ["escape", "enter", "shift-tab", "enter"] {
                                press(key, win, cx);
                            }
                            assert!(matches!(
                                entity.read(cx).storage.dialog,
                                Some(Operation::ChooseImport)
                            ));
                            press("escape", win, cx);
                            assert!(
                                entity
                                    .read(cx)
                                    .storage
                                    .manager
                                    .as_ref()
                                    .unwrap()
                                    .import
                                    .is_focused(win)
                            );
                            press("escape", win, cx);
                            assert!(trigger.is_focused(win));
                            assert_eq!(fs::read(&pointer).unwrap(), before);
                            println!("{} dark={dark} 560x410 manager keyboard OK", lang.code());
                        }
                    }
                })
                .unwrap();
        });

        // Simulate a delayed transfer by holding the test executor until both
        // submissions and Escape have been dispatched. Restore the unavailable
        // destination, then retry with the exact same selected library.
        let docs = dir.path().join("offline");
        let selected = ImportSource::from_folder(&source)
            .unwrap()
            .into_documents(docs.clone());
        cx.update(|cx| {
            entity.update(cx, |app, cx| {
                app.open_library_manager(cx);
                app.present_storage(Operation::Import(selected), cx);
                app.change_storage(cx);
                app.change_storage(cx);
                assert!(app.storage.busy());
                assert!(app.storage.dismiss());
                assert!(app.storage.dialog.is_some());
            });
        });
        cx.run_until_parked();
        assert_eq!(fs::read(&pointer).unwrap(), before);
        fs::create_dir(&docs).unwrap();
        cx.update(|cx| {
            entity.update(cx, |app, cx| {
                assert!(app.storage.error.is_some() && !app.storage.busy());
                assert!(matches!(app.storage.dialog, Some(Operation::Import(_))));
                app.change_storage(cx);
                app.change_storage(cx);
                assert!(app.storage.busy());
            });
        });
        cx.run_until_parked();
        assert_eq!(
            resona_library::library_location(&base, None).unwrap(),
            docs.join("Resona")
        );
        assert_eq!(fs::read_dir(docs).unwrap().count(), 1);
    }
}
