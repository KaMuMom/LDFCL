use gpui::{ObjectFit, StyledImage, img, linear_color_stop, linear_gradient, rgba};
use gpui_component::{Icon, IconName};
use std::path::PathBuf;
mod about;
mod shell;
pub(super) use about::Updates;
use gpui_component::ActiveTheme;
pub(super) use shell::{Motion, Navigation, apply_theme};

use gpui::{
    App, Context, Div, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::select::{Select, SelectItem};
use gpui_component::switch::Switch;
use gpui_component::{Disableable, Sizable};
use ldfcl::java::JavaRuntime;

use super::{Account, Launcher, Page};
mod downloads;
mod instance;
pub(super) use downloads::Downloads;
use gpui_component::input::Input;
pub(super) use instance::InstanceUi;

#[derive(Clone)]
pub(super) struct JavaOption {
    path: PathBuf,
    major: u32,
}

impl From<&JavaRuntime> for JavaOption {
    fn from(runtime: &JavaRuntime) -> Self {
        Self {
            path: runtime.executable.clone(),
            major: runtime.major,
        }
    }
}

impl SelectItem for JavaOption {
    type Value = PathBuf;

    fn title(&self) -> SharedString {
        let label = if self.major == 0 {
            "Java 版本未知".into()
        } else {
            format!("Java {}", self.major)
        };
        format!("{label} · {}", self.path.display()).into()
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().min_w(px(0.)).flex_1().truncate().child(self.title())
    }

    fn value(&self) -> &Self::Value {
        &self.path
    }
}

impl Launcher {
    fn java_description(&self) -> String {
        match self.selected_java() {
            Some(java) if self.settings.automatic_java => format!("Java {} · 自动选择", java.major),
            Some(java) if java.major > 0 => format!("Java {} · 手动选择", java.major),
            Some(_) => "Java · 手动选择".into(),
            None if self.game_version.is_none() => String::new(),
            None if !self.settings.automatic_java => "请在设置中选择 Java。".into(),
            None if self.required_java == 0 => {
                "无法确定此游戏版本需要的 Java，可在设置中手动选择。".into()
            }
            None if self.scan.is_some() => format!("正在查找所需的 Java {}…", self.required_java),
            None => format!("请在设置中添加兼容的 Java {}。", self.required_java),
        }
    }

    fn scan_description(&self) -> String {
        let count = self.runtimes.len();
        if self.scan.is_some() {
            format!("正在扫描本机 Java，已找到 {count} 套。")
        } else if self.scan_failed {
            format!("Java 扫描未完成。已找到 {count} 套。")
        } else {
            format!("已找到 {count} 套 Java。")
        }
    }

    fn home_view(&self, cx: &mut Context<Self>) -> Div {
        let empty = self.versions.is_empty();
        let java = self.java_description();
        let ready = self.game_version.is_some() && self.selected_java().is_some();
        let action = if self.busy.is_some() {
            "处理中…"
        } else if self.running {
            "运行中…"
        } else if empty {
            "选择目录"
        } else if !ready && self.scan.is_none() {
            if self.required_java > 0 {
                "安装 Java"
            } else {
                "设置 Java"
            }
        } else {
            "启动游戏"
        };
        let anchor = self.navigation.anchor.clone();
        let controls = div()
            .on_children_prepainted(move |children, _, _| {
                if let [_, button, _] = children.as_slice() {
                    anchor.set(*button)
                }
            })
            .flex()
            .items_center()
            .gap_3()
            .child(
                div().flex_1().min_w(px(0.)).child(
                    Select::new(&self.version_picker)
                        .large()
                        .placeholder("未找到本地版本")
                        .disabled(self.busy.is_some() || self.running || empty),
                ),
            )
            .when(!empty, |row| {
                row.child(
                    Button::new("instance")
                        .icon(IconName::Settings2)
                        .large()
                        .disabled(self.busy.is_some() || self.running)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.enter_instance(window, cx);
                            cx.notify()
                        })),
                )
            })
            .child(
                Button::new("launch")
                    .large()
                    .primary()
                    .h(px(44.))
                    .w(px(148.))
                    .icon(if empty {
                        IconName::FolderOpen
                    } else if !ready {
                        IconName::Settings2
                    } else {
                        IconName::ArrowRight
                    })
                    .label(action)
                    .disabled(
                        self.busy.is_some()
                            || self.running
                            || (!empty && !ready && self.scan.is_some()),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.versions.is_empty() {
                            this.browse(true, window, cx);
                        } else if this.selected_java().is_none() {
                            if this.required_java > 0 {
                                let major = this.required_java;
                                let root = this.game_directory.clone();
                                this.task(
                                    "获取官方 Java 清单…",
                                    window,
                                    cx,
                                    move |report| {
                                        ldfcl::launcher::install::java(&root, major, report)
                                    },
                                    move |this, path, window, cx| {
                                        this.status = format!("Java {major} 已安装");
                                        this.add_java(path, window, cx)
                                    },
                                )
                            } else {
                                this.page = Page::Settings;
                                this.panel = Some(1);
                            }
                            cx.notify();
                        } else {
                            this.launch_game(window, cx);
                        }
                    })),
            );
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(
                img(self.landscape.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x07101900), 0.28),
                linear_color_stop(rgba(0x071015ed), 1.0),
            )))
            .child(
                div()
                    .relative()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(46.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(rgb(0xffffff))
                                    .child("Minecraft"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(MINT))
                                    .child("JAVA EDITION"),
                            ),
                    )
                    .child(
                        card(cx)
                            .bg(if cx.theme().is_dark() {
                                rgba(0x101a20f5)
                            } else {
                                rgba(0xfffffff5)
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(label("游戏版本"))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(java),
                                    ),
                            )
                            .child(controls)
                            .when(!self.status.is_empty(), |panel| {
                                panel.child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(self.status.clone()),
                                )
                            }),
                    ),
            )
    }

    fn settings_view(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let content = match index {
            0 => card(cx).child(label("游戏目录")).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex_1()
                            .rounded(px(8.))
                            .bg(cx.theme().muted)
                            .px_3()
                            .py_2()
                            .truncate()
                            .child(self.game_directory.display().to_string()),
                    )
                    .child(
                        Button::new("browse-games")
                            .icon(IconName::FolderOpen)
                            .label("浏览")
                            .disabled(self.busy.is_some() || self.running)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.browse(true, window, cx)),
                            ),
                    ),
            ),
            2 => card(cx)
                .child(label("版本隔离"))
                .child(div().h(px(42.)).child(
                    Select::new(&self.layout_picker).disabled(self.busy.is_some() || self.running),
                ))
                .child(downloads::note("单版本设置可覆盖这里的全局选择。")),
            1 => card(cx)
                .child(label("Java 运行环境"))
                .child(
                    Switch::new("automatic-java")
                        .label("按游戏版本自动选择 Java")
                        .checked(self.settings.automatic_java)
                        .disabled(self.busy.is_some() || self.running)
                        .on_click(cx.listener(|this, enabled, _, cx| {
                            this.set_automatic_java(*enabled, cx)
                        })),
                )
                .when(!self.settings.automatic_java, |this| {
                    this.child(
                        div().h(px(42.)).child(
                            Select::new(&self.java_picker)
                                .placeholder(if self.runtimes.is_empty() {
                                    "暂无可选的 Java"
                                } else {
                                    "选择 Java"
                                })
                                .disabled(
                                    self.busy.is_some() || self.running || self.runtimes.is_empty(),
                                ),
                        ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Button::new("add-java")
                                .icon(IconName::Plus)
                                .label("添加 Java")
                                .disabled(self.busy.is_some() || self.running)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.browse(false, window, cx)
                                })),
                        )
                        .child(
                            div()
                                .min_w(px(0.))
                                .flex_1()
                                .text_sm()
                                .child(self.scan_description()),
                        )
                        .child(
                            Button::new("rescan-java")
                                .label("重新扫描")
                                .disabled(
                                    self.busy.is_some() || self.running || self.scan.is_some(),
                                )
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.rescan_java(window, cx)),
                                ),
                        ),
                ),
            3 => self.theme_panel(cx),
            _ => return self.about(cx),
        };
        content.child(self.task_status(cx))
    }
}
const MINT: u32 = 0x73edb3;
impl Launcher {
    fn sidebar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let dark = cx.theme().is_dark();
        let hover = cx.theme().muted;
        let fg = cx.theme().foreground;
        let navigation = [
            ("home", "首页", IconName::LayoutDashboard, Page::Home),
            ("downloads", "下载", IconName::Plus, Page::Downloads),
            ("settings", "设置", IconName::Settings, Page::Settings),
        ];
        div()
            .flex_none()
            .h_full()
            .w(px(if compact { 68. } else { 170. }))
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_5()
            .bg(rgb(if dark { 0x10181e } else { 0xffffff }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .mb_5()
                    .child(img(self.salmon.clone()).size(px(36.)))
                    .when(!compact, |row| {
                        row.child(
                            div()
                                .text_size(px(21.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .child("LDFCL"),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .h(px(44.))
                            .rounded(px(10.))
                            .top(px(self.navigation.position * 52.))
                            .bg(rgb(if dark { 0x1c3935 } else { 0xdaf4e9 })),
                    )
                    .children(navigation.into_iter().map(|(id, title, icon, settings)| {
                        let active = self.page == settings
                            || (settings == Page::Home && self.page == Page::Instance);
                        div()
                            .id(id)
                            .flex()
                            .h(px(44.))
                            .items_center()
                            .gap_3()
                            .px_3()
                            .rounded(px(10.))
                            .cursor_pointer()
                            .when(active, |item| item.text_color(cx.theme().primary))
                            .when(!active, |item| {
                                item.text_color(cx.theme().muted_foreground)
                                    .hover(move |style| style.bg(hover).text_color(fg))
                            })
                            .child(Icon::new(icon).with_size(px(19.)))
                            .when(!compact, |row| row.child(title))
                            .when(
                                settings == Page::Settings && self.updates.available.is_some(),
                                |row| {
                                    row.child(
                                        div()
                                            .absolute()
                                            .right(px(4.))
                                            .top(px(5.))
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(cx.theme().primary),
                                    )
                                },
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.account_open = false;
                                if this.busy.is_none()
                                    && (this.page != settings || this.panel.is_some())
                                {
                                    if this.page == Page::Instance {
                                        this.switch_instance(None, cx);
                                    }
                                    this.page = settings;
                                    this.panel = None;
                                    this.motion = Default::default();
                                }
                                cx.notify();
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .id("accounts")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.account_open = !this.account_open;
                        cx.notify()
                    }))
                    .pt_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pl_1()
                    .child(
                        div()
                            .size(px(36.))
                            .rounded(px(10.))
                            .bg(cx.theme().muted)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(IconName::User),
                    )
                    .when(!compact, |row| {
                        row.child(
                            div()
                                .flex()
                                .flex_col()
                                .max_w(px(96.))
                                .child(div().truncate().child(self.account().name.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(if self.login.pending() {
                                            "登录中…"
                                        } else if self.account().microsoft {
                                            "微软账号"
                                        } else {
                                            "离线账号"
                                        }),
                                ),
                        )
                    }),
            )
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(770.);
        let width = f32::from(window.viewport_size().width) - if compact { 68. } else { 170. };
        let page = self.animated_page(width, window, cx);
        div()
            .size_full()
            .flex()
            .bg(rgb(if cx.theme().is_dark() {
                0x0c1319
            } else {
                0xeef4f3
            }))
            .text_color(cx.theme().foreground)
            .relative()
            .child(self.sidebar(compact, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_hidden()
                    .child(page),
            )
            .when(self.account_open, |root| root.child(self.accounts(cx)))
    }
}
impl Launcher {
    fn accounts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.running || self.busy.is_some() || self.login.pending();
        div()
            .absolute()
            .left(px(12.))
            .bottom(px(83.))
            .w(px(375.))
            .max_h(px(380.))
            .id("account-popup")
            .overflow_y_scroll()
            .occlude()
            .child(
                card(cx)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(label("切换账号"))
                            .child(Button::new("close").label("关闭").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.account_open = false;
                                    cx.notify()
                                },
                            ))),
                    )
                    .when(self.login.pending(), |row| {
                        row.child(self.login_controls(cx))
                    })
                    .when(!self.login.message.is_empty(), |row| {
                        row.child(downloads::note(self.login.message.clone()))
                    })
                    .when(!self.login.pending(), |panel| {
                        panel
                            .child(
                                div()
                                    .id("profiles")
                                    .max_h(px(115.))
                                    .overflow_y_scroll()
                                    .children(self.settings.accounts.iter().enumerate().map(
                                        |(i, a)| {
                                            let active = i == self.settings.selected;
                                            div()
                                                .id(("profile", i))
                                                .flex()
                                                .gap_2()
                                                .py_1()
                                                .child(
                                                    Button::new(("choose", i))
                                                        .flex_1()
                                                        .disabled(locked)
                                                        .label(format!(
                                                            "{}  {}  ·  {}",
                                                            if active { "●" } else { "○" },
                                                            a.name,
                                                            if a.microsoft {
                                                                "正版"
                                                            } else {
                                                                "离线"
                                                            }
                                                        ))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.settings.selected = i;
                                                                this.account_open = false;
                                                                this.save_settings();
                                                                cx.notify()
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    Button::new(("remove", i))
                                                        .label("移除")
                                                        .disabled(locked)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                let a = this.settings.accounts[i]
                                                                    .clone();
                                                                this.task(
                                                                    "正在移除账号…",
                                                                    window,
                                                                    cx,
                                                                    move |_| a.forget(),
                                                                    move |this, _, _, _| {
                                                                        let s = &mut this.settings;
                                                                        s.accounts.remove(i);
                                                                        if s.accounts.is_empty() {
                                                                            s.accounts.push(
                                                                                Account::default(),
                                                                            )
                                                                        }
                                                                        if i <= s.selected {
                                                                            s.selected = s
                                                                                .selected
                                                                                .saturating_sub(1)
                                                                        }
                                                                        this.save_settings()
                                                                    },
                                                                )
                                                            },
                                                        )),
                                                )
                                        },
                                    )),
                            )
                            .child(Input::new(&self.nickname).disabled(locked))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        Button::new("online")
                                            .primary()
                                            .label("添加正版账号")
                                            .disabled(locked)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.start_login(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("offline")
                                            .label("添加离线账号")
                                            .disabled(locked)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                match Account::offline(
                                                    this.nickname.read(cx).value().trim(),
                                                ) {
                                                    Ok(a) => this.select_account(a),
                                                    Err(e) => this.status = e.to_string(),
                                                }
                                                cx.notify()
                                            })),
                                    ),
                            )
                    })
                    .when(self.busy.is_some(), |row| row.child(self.cancel_button(cx)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.status.clone()),
                    ),
            )
    }
}

fn card(cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(px(16.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
}

fn label(text: &'static str) -> Div {
    div().font_weight(FontWeight::BOLD).child(text)
}

impl Launcher {
    fn login_controls(&self, cx: &mut Context<Self>) -> Div {
        downloads::row()
            .when_some(self.login.device.clone(), |row, (code, url)| {
                row.child(
                    Button::new("copy-code")
                        .label(format!("复制 {code}"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.clone()))
                        }),
                )
                .child(
                    Button::new("login-link")
                        .label("打开浏览器")
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            .child(
                Button::new("stop-login")
                    .label("取消登录")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.login = Default::default();
                        cx.notify();
                    })),
            )
    }
}
