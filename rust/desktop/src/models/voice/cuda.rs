use super::{
    Change, Resona,
    controls::{model_size, row},
    icon,
};
use crate::models::Download;
use gpui::{prelude::*, *};
use resona_audio::speech::{
    ModelStore,
    cuda::{self, Status},
};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Pack {
    status: Status,
    loading: Option<Arc<Download>>,
    removing: bool,
}
impl Pack {
    pub fn running(&self) -> bool {
        self.loading.is_some() || self.removing
    }

    pub(super) fn percent(&self) -> Option<u8> {
        self.loading.as_ref().map(|job| job.percent())
    }
}
impl Drop for Pack {
    fn drop(&mut self) {
        if let Some(task) = &self.loading {
            task.stop();
        }
    }
}

impl Resona {
    pub(in crate::models) fn refresh_cuda(&mut self, store: &ModelStore) {
        self.models.panel.cuda.status = cuda::status(store);
    }

    pub(super) fn change_cuda(&mut self, remove: bool, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        if let Some(job) = self.models.panel.cuda.loading.as_ref() {
            if !remove {
                job.stop();
            }
            return;
        }
        if self.voice_blocked() {
            return;
        }
        let store = self.profile.model_store();
        let state = cuda::status(&store);
        if state == Status::Unavailable || remove != (state != Status::Missing) {
            self.refresh_cuda(&store);
            cx.notify();
            return;
        }
        let job = Arc::new(Download::default());
        let pool = self.media.speech.dictation_pool();
        let work = job.clone();
        let pack = &mut self.models.panel.cuda;
        pack.removing = remove;
        if !remove {
            pack.loading = Some(job.clone());
        }
        let task = cx.background_spawn(async move {
            if remove {
                pool.release();
                cuda::remove(&store)
            } else {
                cuda::install(
                    &store,
                    &work.cancel,
                    |url| work.fetch(url),
                    |fraction, bps| {
                        work.publish(fraction, bps);
                    },
                )
            }
        });
        cx.spawn(async move|this,cx|{
            let outcome=task.await;
            this.update(cx,|app,cx|{
                let pack=&mut app.models.panel.cuda;
                pack.loading=None;
                pack.removing=false;
                if !job.cancel.load(Ordering::Acquire)&&outcome.is_err(){
                    app.error=Some(if remove{
                        app.lang.t("Не удалось переместить CUDA в корзину.","Could not move CUDA to the trash.")
                    }else{
                        app.lang.t("Не удалось установить CUDA. Проверьте соединение и освободите 2 ГБ на диске.","Could not install CUDA. Check your connection and free up 2 GB of disk space.")
                    }.into());
                }
                app.refresh_models();
                cx.notify();
            })
        }).detach_and_log_err(cx);
        if !remove {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    if !this.update(cx, |app, cx| {
                        cx.notify();
                        app.models.panel.cuda.loading.is_some()
                    })? {
                        break;
                    }
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        }
        cx.notify();
    }

    pub(super) fn cuda_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let p = self.palette;
        let l = self.lang;
        let pack = &self.models.panel.cuda;
        let hint=match pack.status{
            Status::Unavailable=>return None,
            Status::Missing=>l.t("Ускорение GigaAM v4 для встреч на видеокартах NVIDIA. Понадобится 2 ГБ свободного места.","GigaAM v4 meeting acceleration for NVIDIA GPUs. Requires 2 GB of free space."),
            Status::Damaged=>l.t("Удалите неполную загрузку и скачайте заново.","Remove the incomplete download and retry."),
            Status::Installed=>l.t("Для встреч с GigaAM v4. Если CUDA недоступна, Resona попробует Vulkan.","For GigaAM v4 meetings. Resona tries Vulkan if CUDA is unavailable."),
        };
        let mut line = row().child(self.model_hint("NVIDIA CUDA", hint));
        let disabled = self.voice_blocked();
        if let Some(job) = &pack.loading {
            line = line.child(self.transfer_control("NVIDIA CUDA", job, None, cx));
        } else if pack.status == Status::Missing {
            line = line.child(
                p.control("install-cuda", l.t("Скачать CUDA", "Download CUDA"))
                    .h(px(34.))
                    .px(px(10.))
                    .map(|field| self.setting_field(field))
                    .child(icon(include_bytes!("../../../art/Download.svg"), 15.))
                    .child(format!(
                        "{} · {}",
                        l.t("Скачать", "Download"),
                        model_size(cuda::bytes(), l)
                    ))
                    .when(disabled, |el| {
                        el.cursor_default().opacity(0.45).tab_stop(false)
                    })
                    .when(!disabled, |el| {
                        el.hover(|s| s.bg(p.field_hover()))
                            .on_click(cx.listener(|app, _, _, cx| app.change_cuda(false, cx)))
                    }),
            );
        } else {
            line = line.child(
                div()
                    .flex()
                    .gap(px(5.))
                    .items_center()
                    .when(pack.status == Status::Installed, |el| {
                        el.child(
                            icon(include_bytes!("../../../art/Check.svg"), 14.)
                                .text_color(p.accent),
                        )
                        .child(l.t("Установлено", "Installed"))
                    })
                    .child(
                        p.control("remove-cuda", l.t("Удалить CUDA", "Remove CUDA"))
                            .size(px(34.))
                            .map(|field| self.setting_field(field))
                            .child(
                                icon(include_bytes!("../../../art/Trash2.svg"), 16.)
                                    .text_color(p.muted),
                            )
                            .when(disabled, |el| {
                                el.cursor_default().opacity(0.45).tab_stop(false)
                            })
                            .when(!disabled, |el| {
                                el.hover(|s| s.bg(p.field_hover())).on_click(cx.listener(
                                    |app, _, _, cx| {
                                        app.models.panel.confirm = Some(Change::Cuda);
                                        cx.notify();
                                    },
                                ))
                            }),
                    ),
            );
        }
        Some(div().flex().flex_col().child(line).when(
            matches!(self.models.panel.confirm, Some(Change::Cuda)),
            |el| el.child(self.model_confirm(Change::Cuda, cx)),
        ))
    }
}
