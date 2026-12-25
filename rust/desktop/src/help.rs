use crate::{
    Resona,
    profile::{PRODUCT, VERSION},
    scrollbar::Scrollbar,
    setup::Goal,
    style::{Language, icon},
};
use gpui::{prelude::*, *};
#[cfg(test)]
mod tests;
mod view;
#[cfg(all(test, windows))]
pub(crate) use tests::exercise;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help {
    #[default]
    Closed,
    Topics(Option<usize>),
    Setup,
    Updates,
    WhatsNew,
    About,
}

pub struct Support {
    pub(crate) version: FocusHandle,
    root: FocusHandle,
    close: FocusHandle,
    buttons: [FocusHandle; 10],
    origin: Option<FocusHandle>,
    scroll: ScrollHandle,
    scrollbar: Scrollbar,
    pub(crate) notes: FocusHandle,
    #[cfg(test)]
    opened: Option<String>,
}

#[cfg(all(test, feature = "gpu-probe"))]
impl Support {
    pub(crate) fn notes_indicator(&self) -> bool {
        self.scrollbar.painted_geometry().is_some()
    }

    pub(crate) fn notes_scroll(&self) -> &ScrollHandle {
        &self.scroll
    }
}

impl Support {
    pub fn new(cx: &App) -> Self {
        Self {
            version: cx.focus_handle(),
            root: cx.focus_handle(),
            close: cx.focus_handle(),
            buttons: std::array::from_fn(|_| cx.focus_handle()),
            origin: None,
            scroll: ScrollHandle::new(),
            scrollbar: Scrollbar::default(),
            notes: cx.focus_handle(),
            #[cfg(test)]
            opened: None,
        }
    }
}

fn topics(l: Language) -> [(&'static str, &'static str); 6] {
    #[cfg(feature="test-channel")]
    let updates=l.t("Resona Test проверяет тестовые выпуски в приватном репозитории resona-work. Используйте GitHub CLI или отдельный токен для чтения этого репозитория.","Resona Test checks the private resona-work repository for beta releases. Use GitHub CLI or a separate token with read access to that repository.");
    #[cfg(not(feature="test-channel"))]
    let updates=l.t("Resona проверяет публичные выпуски на GitHub по вашему запросу. Вход не нужен. Записи и ключи остаются на устройстве.","Resona checks public GitHub releases on request. No sign-in is required. Recordings and keys stay on your device.");
    [
        (l.t("Запись и микрофон","Recording and microphone"), l.t("Внизу меню выберите «Встреча» и нажмите на значок звуковой волны. Выберите приложения и микрофон или отключите его для встречи. Для записи только голоса выберите «Заметка».","Choose Meeting at the bottom of the sidebar and use the waveform button to select apps and a microphone, or turn the microphone off for meetings. Choose Note for your voice alone.")),
        (l.t("Как проверить звук","How to test audio"), l.t("Включите музыку, откройте «Настройки → Система», нажмите «Проверить звук» и говорите. «Тишина» означает, что во время проверки от источника не поступил сигнал.","Start playing music. In Settings → System, click Check audio and speak. Silent means that no signal was detected during the test.")),
        (l.t("Диктовка и названия","Dictation and spelling"), l.t("В «Настройки → Система» задайте сочетания для удержания и диктовки без рук. Нажмите на диктовку, чтобы скопировать текст. Варианты произношения добавляются в «Словаре».","Set hold and hands-free shortcuts in Settings → System. Click a dictation to copy its text. Add pronunciations in Dictionary.")),
        (l.t("Предложения после анализа","Suggestions after analysis"), l.t("Откройте во встрече «Объекты» или «Задачи». Отметьте предложения и нажмите «Добавить» или «Отклонить». Остальные можно разобрать позже.","Open Objects or Tasks in the meeting. Select suggestions and choose Add or Reject. The rest stay available for later.")),
        (l.t("Данные и синхронизация","Data and sync"), l.t("В «Настройки → Данные» можно зашифровать библиотеку и подключить приватный репозиторий GitHub или свой сервер Cloudflare. Библиотека и новый зашифрованный архив используют один пароль. Сохраните его в менеджере паролей. Автосинхронизация нового подключения работает каждые две минуты. Интервал можно изменить или выключить обмен.","In Settings → Data, encrypt the library or connect a private GitHub repository or your own Cloudflare server. The protected library and a new encrypted archive share one password. Save it in your password manager. New connections sync every two minutes. You can change the interval or turn auto-sync off.")),
        (l.t("Обновления","Updates"),updates)
    ]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Document {
    Guide,
    Install,
}

fn manual(l: Language, document: Document) -> String {
    #[cfg(feature = "test-channel")]
    let repo = "resona-work";
    #[cfg(not(feature = "test-channel"))]
    let repo = "resona";
    let name = match document {
        Document::Guide => "GUIDE",
        Document::Install => "INSTALL",
    };
    format!(
        "https://github.com/davidyich/{repo}/blob/main/{name}{}",
        l.t(".ru.md", ".md")
    )
}

fn platform() -> &'static str {
    if cfg!(windows) { "Windows" } else { "macOS" }
}
fn version() -> String {
    format!("{PRODUCT} {VERSION} · {}", platform())
}

impl Help {
    fn title(self, l: Language) -> String {
        match self {
            Self::About => l.t("О программе", "About").to_owned(),
            Self::Setup => l.t("Настроить по шагам", "Step-by-step setup").to_owned(),
            Self::Updates if cfg!(feature = "test-channel") => l
                .t("Обновления Resona Test", "Resona Test updates")
                .to_owned(),
            Self::Updates => l.t("Обновления", "Updates").to_owned(),
            Self::WhatsNew => format!(
                "{} {VERSION}",
                l.t("Что нового в Resona", "What’s new in Resona")
            ),
            _ => l.t("Помощь по Resona", "Resona help").to_owned(),
        }
    }

    fn controls(self) -> usize {
        match self {
            Help::Topics(_) => 10,
            Help::Setup | Help::About => 2,
            _ => 0,
        }
    }
}

impl Resona {
    pub(crate) fn open_support_link(&mut self, url: String, _cx: &mut Context<Self>) {
        #[cfg(not(test))]
        _cx.open_url(&url);
        #[cfg(test)]
        {
            self.support.opened = Some(url);
        }
    }

    pub(crate) fn open_updates(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.erase.busy() || self.phase != crate::Phase::Library {
            return;
        }
        if self.help == Help::Closed {
            self.support.version.focus(win, cx);
        }
        self.show_support(Help::Updates, win, cx);
        self.check_updates(win, cx);
    }

    pub(crate) fn show_support(&mut self, page: Help, win: &mut Window, cx: &mut Context<Self>) {
        if self.help == Help::Closed {
            self.support.origin = win.focused(cx);
        }
        if self.help == Help::Updates && page != Help::Updates {
            self.forget_updates(cx);
        }
        self.help = page;
        self.search_open = false;
        self.support.scroll = ScrollHandle::new();
        self.support.scrollbar = Scrollbar::default();
        self.support.close.focus(win, cx);
        cx.notify();
    }

    pub fn close_help(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.help == Help::Closed {
            return false;
        }
        if self.help == Help::Updates {
            self.forget_updates(cx);
        }
        self.help = Help::Closed;
        self.support
            .origin
            .take()
            .as_ref()
            .unwrap_or(&self.focus)
            .focus(win, cx);
        cx.notify();
        true
    }

    fn support_action(&mut self, slot: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.erase.busy()
            || self.phase != crate::Phase::Library
            || win.root::<Self>().flatten().is_none()
        {
            return;
        }
        match (self.help, slot) {
            (Help::Topics(open), 0..=5) => {
                let topic = slot;
                self.help = Help::Topics((open != Some(topic)).then_some(topic));
                self.support.buttons[slot].focus(win, cx);
                self.support.scroll.scroll_to_item(slot);
                cx.notify();
            }
            (Help::Topics(_), 6 | 7) => {
                let url = manual(
                    self.lang,
                    if slot == 6 {
                        Document::Guide
                    } else {
                        Document::Install
                    },
                );
                self.open_support_link(url, cx);
            }
            (Help::Topics(_), 8) => self.show_support(Help::About, win, cx),
            (Help::About, 0) => self.show_support(Help::WhatsNew, win, cx),
            (Help::Topics(_), 9) | (Help::About, 1) => self.open_updates(win, cx),
            (Help::Setup, 0 | 1) if self.commit_inline(cx) && self.flush_note(cx) => {
                self.close_help(win, cx);
                self.start_guide(
                    if slot == 0 {
                        Goal::Dictation
                    } else {
                        Goal::Meeting
                    },
                    cx,
                );
                self.focus.focus(win, cx);
            }
            _ => {}
        }
    }

    fn support_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let count = self.help.controls();
        let slot = self.support.buttons[..count]
            .iter()
            .position(|button| button.is_focused(win));
        match key.key.as_str() {
            "escape" => {
                self.close_help(win, cx);
            }
            "tab" if count > 0 => {
                let index = slot.map_or(0, |slot| slot + 1);
                let next = (index + if key.modifiers.shift { count } else { 1 }) % (count + 1);
                if next == 0 {
                    self.support.close.focus(win, cx);
                    self.support.scroll.set_offset(point(px(0.), px(0.)));
                } else {
                    let slot = next - 1;
                    self.support.buttons[slot].focus(win, cx);
                    if matches!(self.help, Help::Topics(_)) {
                        self.support.scroll.scroll_to_item(match slot {
                            7 | 8 => 7,
                            9 | 10 => 8,
                            _ => slot,
                        });
                    }
                }
                cx.notify();
            }
            "tab" => {
                if key.modifiers.shift {
                    win.focus_prev(cx);
                } else {
                    win.focus_next(cx);
                }
                if !self.support.root.contains_focused(win, cx) {
                    self.support.close.focus(win, cx);
                }
            }
            "enter" | "space" if self.support.close.is_focused(win) => {
                self.close_help(win, cx);
            }
            "enter" | "space" if slot.is_some() => self.support_action(slot.unwrap(), win, cx),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end"
                if (count > 0
                    || self.support.close.is_focused(win)
                    || self.support.notes.is_focused(win))
                    && !key.modifiers.modified()
                    && self.support.scroll.max_offset().y > px(0.) =>
            {
                let scroller = &self.support.scroll;
                let top = scroller.offset().y;
                let page = scroller.bounds().size.height;
                let end = -scroller.max_offset().y;
                let next = match key.key.as_str() {
                    "home" => px(0.),
                    "end" => end,
                    "pageup" => top + page,
                    "pagedown" => top - page,
                    "up" => top + px(38.),
                    _ => top - px(38.),
                };
                scroller.set_offset(point(px(0.), next.clamp(end, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    pub fn help_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let title = self.lang.t("Помощь и обновления", "Help and updates");
        p.button("help", title)
            .size(px(24.))
            .flex_none()
            .rounded(px(7.))
            .tooltip(crate::appearance::hint(title, p))
            .child(icon(include_bytes!("../art/CircleHelp.svg"), 14.).text_color(p.muted))
            .on_click(cx.listener(|app, _, win, cx| app.show_support(Help::Topics(None), win, cx)))
    }
}
