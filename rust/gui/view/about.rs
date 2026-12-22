use super::*;
use ldfcl::update::{self, Channel, Update};

#[derive(Default)]
pub(in crate::gui) struct Updates {
    checking: bool,
    pub(super) available: Option<Update>,
    error: Option<String>,
}

impl Launcher {
    pub(in crate::gui) fn check_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.updates.checking {
            return;
        }
        let channel = self.settings.update_channel;
        self.updates = Updates {
            checking: true,
            ..Default::default()
        };
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.try_send(update::check(channel));
        });
        cx.spawn_in(window, async move |launcher, cx| {
            let result = rx.recv().await;
            let _ = launcher.update_in(cx, move |this, _, cx| {
                this.updates.checking = false;
                match result {
                    Ok(Ok(next)) => this.updates.available = next,
                    Ok(Err(e)) => this.updates.error = Some(format!("检查失败 · {e:#}")),
                    Err(_) => this.updates.error = Some("检查中断，请重试".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn update_summary(&self) -> String {
        if self.updates.checking {
            return "正在检查 GitHub…".into();
        }
        if let Some(next) = &self.updates.available {
            return format!("发现新版本 {}", next.tag);
        }
        if self.updates.error.is_some() {
            return "检查失败，可重试".into();
        }
        "当前渠道暂无更高版本".into()
    }
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Div {
        let disabled = self.busy.is_some() || self.updates.checking;
        let channel = self.settings.update_channel;
        let summary = self
            .updates
            .error
            .clone()
            .unwrap_or_else(|| self.update_summary());
        let title = if update::BETA {
            "测试版"
        } else {
            "正式版"
        };
        let info = card(cx)
            .child(
                downloads::row()
                    .child(img(self.salmon.clone()).size(px(42.)))
                    .child(downloads::heading("LDFCL"))
                    .child(
                        div()
                            .text_color(cx.theme().primary)
                            .font_weight(FontWeight::BOLD)
                            .child(format!("{}  ·  {title}", update::VERSION)),
                    ),
            )
            .child(
                downloads::row()
                    .child(
                        Button::new("author")
                            .label("作者  KaMuMom ↗")
                            .on_click(|_, _, cx| cx.open_url("https://github.com/KaMuMom")),
                    )
                    .child(downloads::note("开发模型  Codex · GPT-6"))
                    .child(
                        Button::new("license")
                            .label("GPLv3 ↗")
                            .on_click(|_, _, cx| {
                                cx.open_url("https://www.gnu.org/licenses/gpl-3.0.html")
                            }),
                    ),
            );
        let controls = card(cx)
            .child(
                downloads::row()
                    .child(label("更新渠道"))
                    .children(
                        [(Channel::Stable, "正式版"), (Channel::Beta, "测试版")]
                            .into_iter()
                            .enumerate()
                            .map(|(i, (value, name))| {
                                Button::new(("channel", i))
                                    .label(name)
                                    .when(channel == value, |b| b.primary())
                                    .disabled(disabled)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.settings.update_channel != value {
                                            this.settings.update_channel = value;
                                            this.save_settings();
                                            this.check_updates(window, cx)
                                        }
                                    }))
                            }),
                    )
                    .child(
                        Button::new("check-updates")
                            .label("检查更新")
                            .disabled(disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.check_updates(window, cx)),
                            ),
                    ),
            )
            .child(downloads::note(summary))
            .when_some(self.updates.available.clone(), |d, next| {
                if !cfg!(all(windows, target_arch = "x86_64")) {
                    return d.child(downloads::note(
                        "自动安装仅支持 Windows x64，请前往 GitHub 下载。",
                    ));
                }
                d.child(
                    Button::new("apply-update")
                        .primary()
                        .label(format!("更新至 {} 并重启", next.tag))
                        .disabled(disabled || self.running)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let update = next.clone();
                            this.task(
                                "正在下载安装包…",
                                window,
                                cx,
                                move |report| update.download(report),
                                |this, file, _, cx| match update::install(file) {
                                    Ok(()) => cx.quit(),
                                    Err(e) => this.status = format!("{e:#}"),
                                },
                            )
                        })),
                )
            })
            .child(downloads::note(
                "启动时自动检查 GitHub，仅在确认更新后下载安装。",
            ));
        let notes = card(cx)
            .child(
                downloads::row()
                    .child(label("本版介绍"))
                    .child(div().flex_1())
                    .child(
                        Button::new("changelog")
                            .label("GitHub 更新日志 ↗")
                            .on_click(|_, _, cx| cx.open_url(update::RELEASES)),
                    ),
            )
            .child(downloads::note(update::NOTES.trim()));
        downloads::page()
            .child(info)
            .child(controls)
            .when(self.busy.is_some() || !self.status.is_empty(), |d| {
                d.child(self.task_status(cx))
            })
            .child(notes)
    }
}
