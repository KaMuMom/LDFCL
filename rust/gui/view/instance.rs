use super::downloads::{note, row};
use super::*;
use gpui::{AppContext, Entity, PathPromptOptions, Subscription};
use gpui_component::{
    IndexPath,
    input::{InputEvent, InputState},
    select::{SelectEvent, SelectState},
    slider::{Slider, SliderEvent, SliderScale, SliderState},
};
use ldfcl::{
    launcher::{GameLayout, install, mods},
    settings::Instance,
};
const MODES: [(&str, Option<GameLayout>); 4] = [
    ("跟随全局", None),
    ("自动识别", Some(GameLayout::Automatic)),
    ("共享游戏目录", Some(GameLayout::Shared)),
    ("各实例独立", Some(GameLayout::Isolated)),
];
#[derive(Clone, Copy, Default, PartialEq)]
enum Section {
    #[default]
    Overview,
    Isolation,
    Memory,
    Mods,
    Repair,
}
#[derive(Default)]
enum Browser {
    #[default]
    Local,
    Search(Vec<mods::Project>),
    Releases(String, Vec<mods::Release>),
}
pub(in crate::gui) struct InstanceUi {
    section: Section,
    memory: Entity<SliderState>,
    input: Entity<InputState>,
    isolation: Entity<SelectState<Vec<&'static str>>>,
    query: Entity<InputState>,
    target: Option<mods::Target>,
    names: Vec<String>,
    delete: Option<String>,
    browser: Browser,
    _subscriptions: [Subscription; 3],
}
fn parse_mb(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|mb| (Instance::MIN_MB..=Instance::MAX_MB).contains(mb))
}
impl InstanceUi {
    pub(in crate::gui) fn new(window: &mut Window, cx: &mut Context<Launcher>) -> Self {
        let memory = cx.new(|_| {
            SliderState::new()
                .max(Instance::MAX_MB as f32)
                .min(Instance::MIN_MB as f32)
                .step(1.)
                .scale(SliderScale::Logarithmic)
                .default_value(2048.)
        });
        let input = cx.new(|cx| InputState::new(window, cx));
        let isolation = cx.new(|cx| {
            SelectState::new(
                MODES.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                None,
                window,
                cx,
            )
        });
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("在 Modrinth 搜索适用于此版本的 Mod")
        });
        let subscriptions = [
            cx.subscribe_in(&memory, window, |this, _, event, window, cx| {
                if this.current_instance().automatic_memory {
                    return;
                }
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                let text = (v.start().round() as u32).to_string();
                if this.editor.input.read(cx).value().as_ref() != text {
                    this.editor
                        .input
                        .update(cx, |i, cx| i.set_value(text, window, cx))
                }
                if matches!(event, SliderEvent::Release(_)) {
                    this.save_memory(cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                if this.current_instance().automatic_memory {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    if let Some(mb) = parse_mb(&this.editor.input.read(cx).value()) {
                        this.editor
                            .memory
                            .update(cx, |m, cx| m.set_value(mb as f32, window, cx));
                    }
                    cx.notify()
                } else if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                    && this.editor.section == Section::Memory
                {
                    this.save_memory(cx);
                }
            }),
            cx.subscribe_in(&isolation, window, |this, _, event, _, cx| {
                let SelectEvent::Confirm(value) = event;
                if let Some((_, layout)) = MODES.iter().find(|(label, _)| Some(*label) == *value) {
                    let key = this.instance_key();
                    this.settings.instances.entry(key).or_default().layout = *layout;
                    this.status.clear();
                    this.save_settings();
                    this.refresh_mods();
                    cx.notify()
                }
            }),
        ];
        Self {
            section: Section::Overview,
            memory,
            input,
            isolation,
            query,
            target: None,
            names: vec![],
            delete: None,
            browser: Browser::Local,
            _subscriptions: subscriptions,
        }
    }
}
impl Launcher {
    fn current_instance(&self) -> Instance {
        self.settings
            .instances
            .get(&self.instance_key())
            .cloned()
            .unwrap_or_default()
    }
    pub(super) fn enter_instance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Instance;
        self.panel = None;
        self.status.clear();
        self.editor.section = Section::Overview;
        let settings = self.current_instance();
        self.sync_memory(&settings, window, cx);
        let i = MODES.iter().position(|(_, l)| *l == settings.layout);
        self.editor.isolation.update(cx, |s, cx| {
            s.set_selected_index(i.map(IndexPath::new), window, cx)
        });
        self.refresh_mods();
    }
    fn sync_memory(&mut self, settings: &Instance, window: &mut Window, cx: &mut Context<Self>) {
        let mb = settings.heap_mb();
        self.editor
            .memory
            .update(cx, |m, cx| m.set_value(mb as f32, window, cx));
        self.editor
            .input
            .update(cx, |i, cx| i.set_value(mb.to_string(), window, cx));
    }
    fn set_auto_memory(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.instance_key();
        let current = self.settings.instances.entry(key).or_default();
        if enabled && let Some(mb) = parse_mb(&self.editor.input.read(cx).value()) {
            current.memory_mb = Some(mb);
            current.memory_gb = None;
        }
        current.automatic_memory = enabled;
        self.status.clear();
        self.save_settings();
        self.sync_memory(&self.current_instance(), window, cx);
        cx.notify();
    }
    fn save_memory(&mut self, cx: &mut Context<Self>) {
        if self.current_instance().automatic_memory {
            return;
        }
        let Some(mb) = parse_mb(&self.editor.input.read(cx).value()) else {
            self.status = "请输入 512 到 131072 之间的整数。".into();
            cx.notify();
            return;
        };
        let key = self.instance_key();
        let current = self.settings.instances.entry(key).or_default();
        self.status.clear();
        if current.memory_mb != Some(mb) {
            current.memory_mb = Some(mb);
            current.memory_gb = None;
            self.save_settings();
        }
        cx.notify()
    }
    fn refresh_mods(&mut self) {
        self.editor.browser = Browser::Local;
        self.editor.delete = None;
        self.editor.names.clear();
        self.editor.target = None;
        let Some(id) = self.game_version.as_ref() else {
            return;
        };
        let layout = self
            .current_instance()
            .layout
            .unwrap_or(self.settings.layout);
        match mods::target(&self.game_directory, id, layout)
            .and_then(|target| Ok((mods::list(&target.dir)?, target)))
        {
            Ok((names, target)) => {
                self.editor.target = Some(target);
                self.editor.names = names
            }
            Err(e) => self.status = format!("读取 Mod 失败：{e}"),
        }
    }
    pub(super) fn instance_summaries(&self) -> [String; 4] {
        let current = self.current_instance();
        let mode = MODES
            .iter()
            .find(|(_, layout)| *layout == current.layout)
            .unwrap()
            .0;
        let active = self
            .editor
            .names
            .iter()
            .filter(|n| !n.ends_with(".disabled"))
            .count();
        [
            mode.into(),
            if current.automatic_memory {
                "自动分配".into()
            } else {
                format!("{} MB", current.heap_mb())
            },
            format!("已启用 {active} / {}", self.editor.names.len()),
            "检查并修复".into(),
        ]
    }
    pub(super) fn switch_instance(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.editor.section == Section::Memory {
            self.save_memory(cx)
        }
        self.editor.section = match index {
            Some(0) => Section::Isolation,
            Some(1) => Section::Memory,
            Some(2) => Section::Mods,
            Some(3) => Section::Repair,
            _ => Section::Overview,
        };
        if matches!(self.editor.section, Section::Overview | Section::Mods) {
            self.refresh_mods()
        }
    }
    pub(super) fn instance_view(&self, title: &'static str, cx: &mut Context<Self>) -> Div {
        let section = self.editor.section;
        let version = self.game_version.clone().unwrap_or_default();
        let locked = self.busy.is_some() || self.running;
        let detail = card(cx).child(label(title));
        let detail = match section {
            Section::Isolation => detail
                .child(Select::new(&self.editor.isolation).disabled(locked))
                .child(note("切换目录不会移动已有存档或 Mod。"))
                .when_some(self.editor.target.as_ref(), |c, t| {
                    c.child(note(format!("当前 Mod 目录  ·  {}", t.dir.display())))
                }),
            Section::Memory => {
                let auto = self.current_instance().automatic_memory;
                let valid = parse_mb(&self.editor.input.read(cx).value()).is_some();
                detail
                    .child(
                        Switch::new("auto-memory")
                            .label("自动分配内存")
                            .checked(auto)
                            .disabled(locked)
                            .on_click(cx.listener(|this, value, window, cx| {
                                this.set_auto_memory(*value, window, cx)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .opacity(if auto { 0.4 } else { 1. })
                                    .child(
                                        Slider::new(&self.editor.memory).disabled(auto || locked),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(105.))
                                    .child(Input::new(&self.editor.input).disabled(auto || locked)),
                            )
                            .child(label("MB")),
                    )
                    .child(note(if auto {
                        "显示的是当前估算值。启动时按可用内存的一半分配，最高 8192 MB。"
                    } else if valid {
                        "拖动滑条或输入精确数值，按回车或返回时保存。"
                    } else {
                        "有效范围为 512 – 131072 MB，无效值不会保存。"
                    }))
            }
            Section::Mods => self.mod_view(detail, cx),
            Section::Repair => detail
                .child(note(
                    "校验客户端、依赖库和游戏资源，自动补全缺失或损坏的文件。",
                ))
                .child(
                    row().child(
                        Button::new("repair")
                            .primary()
                            .label("检查并修复")
                            .disabled(locked)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let root = this.game_directory.clone();
                                let id = version.clone();
                                this.task(
                                    "正在检查…",
                                    window,
                                    cx,
                                    move |p| install::repair(&root, &id, p),
                                    |this, n, _, _| {
                                        this.status = format!("已完成检查，修复 {n} 个文件。")
                                    },
                                )
                            })),
                    ),
                ),
            _ => unreachable!(),
        };
        detail.child(self.task_status(cx))
    }
    fn import_mod(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.editor.target.clone() else {
            return;
        };
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Mod JAR".into()),
        });
        cx.spawn_in(window, async move |launcher, cx| {
            let Ok(Ok(Some(paths))) = result.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = launcher.update_in(cx, move |this, window, cx| {
                this.task(
                    "导入 Mod…",
                    window,
                    cx,
                    move |_| mods::import(&target.dir, &path),
                    |this, _, _, _| {
                        this.status = "导入完成".into();
                        this.refresh_mods()
                    },
                )
            });
        })
        .detach()
    }
    fn mod_view(&self, detail: Div, cx: &mut Context<Self>) -> Div {
        let Some(t) = &self.editor.target else {
            return detail;
        };
        let locked = self.busy.is_some() || self.running;
        let local = matches!(self.editor.browser, Browser::Local);
        let info = format!(
            "{}  ·  {}  ·  {}",
            t.game,
            t.loader.unwrap_or("未检测到加载器"),
            if t.isolated {
                "独立目录"
            } else {
                "共享目录，修改会影响其他共享实例"
            }
        );
        let panel = detail.child(note(info)).child(
            row()
                .child(
                    Button::new("local")
                        .label("已安装")
                        .when(local, |b| b.primary())
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_mods();
                            this.status.clear();
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("online-mods")
                        .label("下载 Mod")
                        .when(!local, |b| b.primary())
                        .disabled(locked || t.loader.is_none())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor.browser = Browser::Search(vec![]);
                            this.status.clear();
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("import")
                        .label("导入 JAR")
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, window, cx| this.import_mod(window, cx))),
                ),
        );
        match &self.editor.browser {
            Browser::Local => panel
                .when(self.editor.names.is_empty(), |p| {
                    p.child(note("此目录没有已安装的 Mod。"))
                })
                .children(self.editor.names.iter().enumerate().map(|(i, name)| {
                    let disabled = name.ends_with(".disabled");
                    let deleting = self.editor.delete.as_ref() == Some(name);
                    let file = name.clone();
                    let other = file.clone();
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_sm()
                                .when(disabled, |e| e.text_color(cx.theme().muted_foreground))
                                .child(name.trim_end_matches(".disabled").to_owned()),
                        )
                        .child(
                            Button::new(("toggle", i))
                                .disabled(locked)
                                .label(if deleting {
                                    "取消"
                                } else if disabled {
                                    "启用"
                                } else {
                                    "停用"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if deleting {
                                        this.editor.delete = None
                                    } else {
                                        this.change_mod(&file, false)
                                    }
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new(("remove-mod", i))
                                .disabled(locked)
                                .label(if deleting { "确认删除" } else { "删除" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if deleting {
                                        this.change_mod(&other, true)
                                    } else {
                                        this.editor.delete = Some(other.clone())
                                    }
                                    cx.notify()
                                })),
                        )
                })),
            Browser::Search(projects) => panel
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.editor.query)))
                        .child(
                            Button::new("find-mod")
                                .label("搜索")
                                .disabled(locked)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let q = this.editor.query.read(cx).value().to_string();
                                    let t = this.editor.target.clone().unwrap();
                                    this.task(
                                        "正在搜索…",
                                        window,
                                        cx,
                                        move |_| mods::search(&t, &q),
                                        |this, hits, _, _| {
                                            if hits.is_empty() {
                                                this.status =
                                                    "没有匹配当前游戏和加载器的 Mod。".into()
                                            }
                                            this.editor.browser = Browser::Search(hits)
                                        },
                                    )
                                })),
                        ),
                )
                .children(projects.iter().enumerate().map(|(i, p)| {
                    let project = p.clone();
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(note(p.title.clone()))
                        .child(
                            Button::new(("versions", i))
                                .label("选择版本")
                                .disabled(locked)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let project = project.clone();
                                    let title = project.title.clone();
                                    let t = this.editor.target.clone().unwrap();
                                    this.task(
                                        "获取可用版本…",
                                        window,
                                        cx,
                                        move |_| mods::versions(&t, &project),
                                        move |this, items, _, _| {
                                            if items.is_empty() {
                                                this.status = "没有兼容的发行文件".into()
                                            }
                                            this.editor.browser = Browser::Releases(title, items)
                                        },
                                    )
                                })),
                        )
                })),
            Browser::Releases(title, releases) => panel
                .child(note(format!("{title}  ·  安装到当前实例")))
                .children(releases.iter().enumerate().map(|(i, r)| {
                    let r = r.clone();
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(note(r.name.clone()).flex_1())
                        .child(note(r.prerequisites()).flex_1())
                        .child(
                            Button::new(("install-mod", i))
                                .label("安装")
                                .disabled(locked)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let release = r.clone();
                                    let tips = release.prerequisites();
                                    this.task(
                                        "正在下载并校验 Mod…",
                                        window,
                                        cx,
                                        move |_| release.install(),
                                        move |this, _, _, _| {
                                            this.refresh_mods();
                                            this.status = format!("安装完成。{tips}")
                                        },
                                    )
                                })),
                        )
                })),
        }
    }
    fn change_mod(&mut self, name: &str, delete: bool) {
        if let Some(t) = &self.editor.target {
            let result = mods::modify(&t.dir, name, delete);
            self.refresh_mods();
            self.status = result.err().map(|e| e.to_string()).unwrap_or_default();
        }
    }
}
