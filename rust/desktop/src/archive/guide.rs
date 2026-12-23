use super::connected;
use crate::{
    Language, Page, Phase, Resona, scrollbar::Scrollbar, settings::ACTION_HEIGHT, style::icon,
};
use gpui::{prelude::*, *};

#[cfg(all(test, any(windows, all(target_os = "macos", feature = "gpu-probe"))))]
pub(super) mod tests;

pub(super) struct Guide {
    pub(super) trigger: FocusHandle,
    root: FocusHandle,
    close: FocusHandle,
    instructions: FocusHandle,
    scroll: ScrollHandle,
    scrollbar: Scrollbar,
    route: Option<Route>,
}

impl Guide {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            trigger: cx.focus_handle().tab_index(0).tab_stop(true),
            root: cx.focus_handle(),
            close: cx.focus_handle().tab_index(0).tab_stop(true),
            instructions: cx.focus_handle().tab_index(0).tab_stop(true),
            scroll: ScrollHandle::new(),
            scrollbar: Scrollbar::default(),
            route: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Route {
    cloud: bool,
    existing: bool,
}

impl Route {
    fn caption(self, l: Language) -> String {
        let provider = if self.cloud { "Cloudflare" } else { "GitHub" };
        let mode = if self.existing {
            l.t("Существующий архив", "Existing archive")
        } else {
            l.t("Новый архив", "New archive")
        };
        format!("{provider} · {mode}")
    }

    fn steps(self, l: Language) -> [(&'static str, &'static str); 4] {
        let destination = match (self.cloud, self.existing) {
            (false, true) => (
                l.t("Найдите репозиторий", "Find the repository"),
                l.t(
                    "Возьмите ссылку или имя в формате owner/repo из настроек на первом устройстве и вставьте в поле «Репозиторий».",
                    "Get the repository URL or its owner/repo name from Sync settings on your first device and paste it into Repository.",
                ),
            ),
            (false, false) => (
                l.t("Создайте репозиторий", "Create a repository"),
                l.t(
                    "На GitHub нажмите New repository и выберите Private. Оставьте репозиторий пустым, без README, .gitignore и лицензии. Вставьте ссылку или имя owner/repo в поле «Репозиторий».",
                    "On GitHub, choose New repository and select Private. Leave it empty without a README, .gitignore or license. Paste the URL or owner/repo name into Repository.",
                ),
            ),
            (true, true) => (
                l.t("Найдите адрес и ID библиотеки", "Find the endpoint and library ID"),
                l.t(
                    "Возьмите HTTPS-адрес Worker и ID библиотеки из настроек синхронизации на первом устройстве.",
                    "Get the HTTPS Worker endpoint and library ID from Sync settings on your first device.",
                ),
            ),
            (true, false) => (
                l.t("Подготовьте Worker и R2", "Set up Worker and R2"),
                l.t(
                    "Разверните Worker Resona с приватным бакетом R2 по инструкции ниже. Сохраните HTTPS-адрес Worker без пути в конце и выберите ID, для которого ещё нет архива.",
                    "Follow the deployment guide below to set up the Resona Worker with a private R2 bucket. Keep the HTTPS Worker endpoint without a path and choose an ID that has no archive yet.",
                ),
            ),
        };
        let token = if !self.cloud {
            (
                l.t("Настройте токен GitHub", "Set up a GitHub token"),
                l.t(
                    "Создайте fine-grained personal access token. В Repository access выберите Only select repositories и укажите только этот репозиторий. Для Contents выберите Read and write. Вставьте токен в Resona.",
                    "Create a fine-grained personal access token. Under Repository access, choose Only select repositories and select this repository. Grant Contents: Read and write. Paste the token into Resona.",
                ),
            )
        } else if self.existing {
            (
                l.t("Возьмите токен библиотеки", "Get the library token"),
                l.t(
                    "Возьмите из менеджера паролей токен для этого ID. Введите адрес Worker, ID и токен в Resona. Для доступа используется токен библиотеки из секрета LIBRARY_TOKENS.",
                    "Get the token for this ID from your password manager. Enter the Worker endpoint, ID and token in Resona. Use the library token from the LIBRARY_TOKENS secret.",
                ),
            )
        } else {
            (
                l.t("Добавьте токен библиотеки", "Add a library token"),
                l.t(
                    "Создайте случайный токен и добавьте его для нового ID в секрет Worker LIBRARY_TOKENS. Сохраните остальные записи секрета. Введите адрес Worker, ID и токен в Resona.",
                    "Generate a random token and add it for the new ID in the Worker’s LIBRARY_TOKENS secret. Keep the other entries in the secret. Enter the Worker endpoint, ID and token in Resona.",
                ),
            )
        };
        let encryption = if self.existing {
            (
                l.t("Повторите настройки архива", "Match the archive settings"),
                l.t(
                    "Выберите тот же режим шифрования, что на первом устройстве. Для зашифрованного архива введите его пароль Resona.",
                    "Match the encryption setting on your first device. For an encrypted archive, enter its Resona password.",
                ),
            )
        } else {
            (
                l.t("Настройте шифрование", "Choose encryption settings"),
                l.t(
                    "Для зашифрованного архива Resona использует пароль защищённой библиотеки. Если у библиотеки нет пароля, нажмите «Создать пароль», затем «Скопировать пароль». Сохраните его в менеджере паролей.",
                    "For an encrypted archive, Resona uses your protected library’s password. If your library doesn’t have one yet, choose Create password, then Copy password. Save it in your password manager.",
                ),
            )
        };
        let finish = if self.existing {
            l.t(
                "Нажмите «Проверить», затем «Подключить архив». Resona объединит записи архива с локальными.",
                "Choose Test connection, then Connect archive. Resona will merge the archive with your local library.",
            )
        } else {
            l.t(
                "Нажмите «Проверить», затем «Создать архив». Первая синхронизация отправит записи из этой библиотеки.",
                "Choose Test connection, then Create archive. The first sync will upload recordings from this library.",
            )
        };
        [
            destination,
            token,
            encryption,
            (l.t("Подключите синхронизацию", "Start syncing"), finish),
        ]
    }

    fn has_deployment_guide(self) -> bool {
        self.cloud && !self.existing
    }
}

impl Resona {
    pub(super) fn show_archive_guide(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.archive.busy()
            || connected(self.profile.library.settings())
            || self.archive.guide.route.is_some()
        {
            return;
        }
        self.archive.picker = None;
        let guide = &mut self.archive.guide;
        guide.route = Some(Route {
            cloud: self.archive.draft.cloud,
            existing: self.archive.draft.existing,
        });
        guide.scroll = ScrollHandle::new();
        guide.close.focus(win, cx);
        cx.notify();
    }

    fn close_archive_guide(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.archive.guide.route.take().is_some() {
            self.archive.guide.trigger.focus(win, cx);
            cx.notify();
        }
    }

    fn archive_deployment_instructions(&mut self, cx: &mut Context<Self>) {
        let repo = if cfg!(feature = "test-channel") {
            "resona-work"
        } else {
            "resona"
        };
        let file = self.lang.t("README.ru.md", "README.md");
        self.open_support_link(
            format!("https://github.com/davidyich/{repo}/blob/main/sync/cloudflare-worker/{file}"),
            cx,
        );
    }

    fn archive_guide_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let guide = &self.archive.guide;
        let Some(route) = guide.route else { return };
        match event.keystroke.key.as_str() {
            "escape" => self.close_archive_guide(win, cx),
            "tab" => {
                if route.has_deployment_guide() && guide.close.is_focused(win) {
                    guide.instructions.focus(win, cx);
                } else {
                    guide.close.focus(win, cx);
                }
            }
            "home" | "end" | "pageup" | "pagedown" | "up" | "down" => {
                let scroll = &guide.scroll;
                let top = scroll.offset().y;
                let end = -scroll.max_offset().y;
                let page = scroll.bounds().size.height * 0.9;
                let next = match event.keystroke.key.as_str() {
                    "home" => px(0.),
                    "end" => end,
                    "pageup" => top + page,
                    "pagedown" => top - page,
                    "up" => top + px(40.),
                    _ => top - px(40.),
                };
                scroll.set_offset(point(px(0.), next.clamp(end, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    pub(crate) fn archive_guide_open(&self) -> bool {
        self.archive.guide.route.is_some()
            && self.phase == Phase::Library
            && self.page == Page::Settings
            && self.settings_tab == crate::settings::Tab::Data
    }

    pub(crate) fn archive_guide_overlay(
        &self,
        size: Size<Pixels>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.archive_guide_open() || size.width <= px(32.) || size.height <= px(32.) {
            return None;
        }
        let guide = &self.archive.guide;
        let route = guide.route?;
        let p = self.palette;
        let l = self.lang;
        let title = l.t("Как подключить", "How to connect");
        let close = l.t("Закрыть", "Close");
        let instructions = l.t("Развёртывание Worker", "Worker deployment guide");
        let steps = div()
            .id("archive-guide-steps")
            .role(Role::List)
            .w_full()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .children(
                route
                    .steps(l)
                    .into_iter()
                    .enumerate()
                    .map(|(i, (heading, body))| {
                        div()
                            .id(("archive-guide-step", i))
                            .role(Role::ListItem)
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(16.))
                                    .text_color(p.muted)
                                    .child(format!("{}.", i + 1)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
                                    .child(div().child(body)),
                            )
                    }),
            );
        let scroll = div()
            .relative()
            .mr(px(-12.))
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("archive-guide-scroll")
                    .min_h_0()
                    .pr(px(12.))
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&guide.scroll)
                    .child(steps),
            )
            .child(guide.scrollbar.for_content(&guide.scroll, p.ink));
        let dialog =
            div()
                .id("archive-guide-dialog")
                .role(Role::Dialog)
                .aria_label(title)
                .track_focus(&guide.root)
                .tab_group()
                .tab_stop(false)
                .capture_key_down(cx.listener(Self::archive_guide_key))
                .on_key_down(|_, _, cx| cx.stop_propagation())
                .occlude()
                .w(px(500.).min(size.width - px(32.)))
                .max_h(size.height - px(32.))
                .rounded(px(24.))
                .bg(p.card)
                .shadow(p.floating_shadow())
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .text_size(px(13.))
                .line_height(px(20.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_start()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .id("archive-guide-heading")
                                        .role(Role::Heading)
                                        .text_size(px(16.))
                                        .line_height(px(24.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title),
                                )
                                .child(div().text_color(p.muted).child(route.caption(l))),
                        )
                        .child(
                            p.button("archive-guide-close", close)
                                .track_focus(&guide.close)
                                .size(px(ACTION_HEIGHT))
                                .rounded(px(8.))
                                .flex_none()
                                .child(icon(include_bytes!("../../art/X.svg"), 16.))
                                .on_click(
                                    cx.listener(|app, _, win, cx| app.close_archive_guide(win, cx)),
                                ),
                        ),
                )
                .child(scroll)
                .when(route.has_deployment_guide(), |dialog| {
                    dialog.child(
                        div().flex().flex_none().child(
                            p.button("archive-guide-worker-docs", instructions)
                                .role(Role::Link)
                                .track_focus(&guide.instructions)
                                .px(px(8.))
                                .min_h(px(ACTION_HEIGHT))
                                .max_w_full()
                                .rounded(px(8.))
                                .child(div().min_w_0().child(instructions))
                                .child(icon(include_bytes!("../../art/ArrowUpRight.svg"), 15.))
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.archive_deployment_instructions(cx)
                                })),
                        ),
                    )
                });
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.scrim())
                .map(crate::motion::shade)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, win, cx| {
                        app.close_archive_guide(win, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(p.enter("archive-guide-enter", dialog, 200)),
        )
    }
}
