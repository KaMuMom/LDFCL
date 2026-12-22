use super::*;
use ldfcl::launcher::{
    GameLayout,
    install::{self, Game, Loader},
};

#[derive(Default)]
pub(in crate::gui) struct Downloads {
    games: Vec<Game>,
    category: usize,
    offset: usize,
    selected: Option<Game>,
    loaders: Vec<Loader>,
    choice: Option<usize>,
    fine: Vec<install::OptiFine>,
    patch: Option<usize>,
    bridge: Option<&'static install::OptiFabric>,
    build_offset: usize,
}
impl Downloads {
    fn compatible(&self, l: &Loader) -> bool {
        self.patch.is_none_or(|i| self.fine[i].supports(l))
    }
    fn select_loader(&mut self, choice: Option<usize>) {
        self.choice = choice;
        self.build_offset = 0;
        let loader = choice.map(|i| &self.loaders[i]);
        self.bridge = loader.filter(|_| self.patch.is_some()).and_then(|l| {
            install::bridges(l)
                .find(|b| self.bridge.is_some_and(|old| std::ptr::eq(*b, old)))
                .or_else(|| install::bridges(l).next())
        });
    }
    fn match_patch(&self, patch: usize) -> Option<usize> {
        let current = self.choice?;
        let fine = &self.fine[patch];
        let loader = &self.loaders[current];
        if fine.supports(loader) {
            return Some(current);
        }
        self.loaders
            .iter()
            .position(|l| l.name == loader.name && fine.supports(l))
    }
    pub(in crate::gui) fn reset_offset(&mut self) {
        self.offset = 0
    }
}
pub(super) fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
pub(super) fn heading(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(25.))
        .font_weight(FontWeight::BOLD)
        .child(title.into())
}
pub(super) fn note(text: impl Into<SharedString>) -> Div {
    div().text_sm().opacity(0.78).child(text.into())
}
pub(super) fn page() -> Div {
    div().flex().flex_col().gap_3()
}
impl Launcher {
    pub(super) fn cancel_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("cancel-job")
            .label("取消任务")
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(stop) = &this.busy {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    this.status = "正在取消…".into();
                    cx.notify()
                }
            }))
    }
    pub(super) fn task_status(&self, cx: &mut Context<Self>) -> Div {
        row()
            .child(note(self.status.clone()).flex_1())
            .when(self.busy.is_some(), |r| r.child(self.cancel_button(cx)))
    }
    pub(super) fn choose_category(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.downloads.selected = None;
        self.downloads.category = index;
        self.downloads.offset = 0;
        if self.downloads.games.is_empty() {
            self.browse_games(window, cx)
        }
    }
    pub(super) fn category_summary(&self, i: usize) -> String {
        self.downloads
            .games
            .iter()
            .find(|g| g.category() == i)
            .map(|g| g.id.clone())
            .unwrap_or_else(|| {
                ["稳定发行版本", "快照与预发布", "Alpha 与 Beta", "特别版本"][i].into()
            })
    }
    pub(super) fn close_game(&mut self) -> bool {
        self.downloads.selected.take().is_some()
    }
    fn browse_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.task(
            "获取官方版本列表…",
            window,
            cx,
            |_| install::games(),
            |this, games, _, _| {
                this.downloads = Downloads {
                    games,
                    category: this.downloads.category,
                    ..Default::default()
                }
            },
        )
    }
    pub(super) fn download_view(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let d = &self.downloads;
        let locked = self.busy.is_some() || self.running;
        let header = page()
            .when(!d.games.is_empty() && d.selected.is_none(), |p| {
                p.child(
                    row().child(
                        Button::new("refresh-games")
                            .label("刷新版本列表")
                            .disabled(locked)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.browse_games(window, cx)),
                            ),
                    ),
                )
            })
            .child(note(format!(
                "安装位置  ·  {}",
                self.game_directory.display()
            )))
            .when(!self.status.is_empty() || self.busy.is_some(), |p| {
                p.child(self.task_status(cx))
            });
        if d.games.is_empty() {
            return header.child(
                card(cx)
                    .child(heading("Minecraft  Java 版"))
                    .child(note("选择游戏版本后，可添加与它兼容的模组加载器。"))
                    .child(
                        row().child(
                            Button::new("browse-versions")
                                .label("浏览原版游戏")
                                .icon(IconName::ArrowRight)
                                .disabled(locked)
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.browse_games(window, cx)
                                    }),
                                ),
                        ),
                    ),
            );
        }
        if let Some(game) = &d.selected {
            let chosen = d.choice.map(|i| &d.loaders[i]);
            let mut families = vec![];
            for l in &d.loaders {
                if !families.iter().any(|(_, name)| *name == l.name) {
                    let choice = d
                        .loaders
                        .iter()
                        .position(|other| other.name == l.name && d.compatible(other));
                    families.push((choice, l.name))
                }
            }
            let conflicts = families.iter().any(|(choice, _)| choice.is_none());
            let mut selection = chosen
                .map(|l| format!("{}  {}", l.name, l.version))
                .unwrap_or_else(|| "仅原版".into());
            if let Some(i) = d.patch {
                if chosen.is_none() {
                    selection.clear()
                } else {
                    selection.push_str(" + ")
                }
                selection.push_str(&format!("OptiFine {}", d.fine[i].patch));
                if let Some(b) = d.bridge {
                    selection.push_str(&format!(" + OptiFabric {}", b.version))
                }
            }
            let allowed = install::Graphics {
                fine: d.patch.map(|i| &d.fine[i]),
                bridge: d.bridge,
            }
            .check(&game.id, chosen)
            .is_ok();
            let game = game.clone();
            return header
                .child(
                    row()
                        .child(
                            Button::new("versions")
                                .label("返回版本列表")
                                .disabled(locked)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.downloads.selected = None;
                                    this.status.clear();
                                    cx.notify()
                                })),
                        )
                        .child(heading(game.id.clone())),
                )
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .when(narrow, |r| r.flex_col())
                        .child(
                            card(cx)
                                .when(!narrow, |c| c.flex_1().min_w(px(0.)))
                                .child(label("模组加载器"))
                                .child(
                                    row()
                                        .child(
                                            Button::new("none")
                                                .label(if d.patch.is_some() {
                                                    "无加载器"
                                                } else {
                                                    "仅原版"
                                                })
                                                .disabled(locked)
                                                .when(chosen.is_none(), |b| b.primary())
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.downloads.select_loader(None);
                                                    cx.notify()
                                                })),
                                        )
                                        .children(families.into_iter().map(|(i, name)| {
                                            Button::new(name)
                                                .label(name)
                                                .disabled(locked || i.is_none())
                                                .when(chosen.is_some_and(|l| l.name == name), |b| {
                                                    b.primary()
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.downloads.select_loader(i);
                                                    cx.notify()
                                                }))
                                        })),
                                )
                                .when(conflicts, |c| c.child(note("灰色项与当前高清修复不兼容。")))
                                .when(d.loaders.is_empty(), |c| {
                                    c.child(note("暂无已验证的兼容加载器。"))
                                })
                                .when_some(chosen, |c, loader| {
                                    let mut builds = d
                                        .loaders
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, l)| l.name == loader.name)
                                        .collect::<Vec<_>>();
                                    builds.sort_by_key(|(_, l)| !d.compatible(l));
                                    c.child(self.pager(builds.len(), true, cx))
                                        .child(row().children(
                                            builds.into_iter().skip(d.build_offset).take(6).map(
                                                |(i, l)| {
                                                    Button::new(("build", i))
                                                        .label(
                                                            l.version
                                                                .strip_prefix(&format!(
                                                                    "{}-",
                                                                    game.id
                                                                ))
                                                                .unwrap_or(&l.version)
                                                                .to_owned(),
                                                        )
                                                        .disabled(locked || !d.compatible(l))
                                                        .when(d.choice == Some(i), |b| b.primary())
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                let page =
                                                                    this.downloads.build_offset;
                                                                this.downloads
                                                                    .select_loader(Some(i));
                                                                this.downloads.build_offset = page;
                                                                cx.notify()
                                                            },
                                                        ))
                                                },
                                            ),
                                        ))
                                        .when(matches!(loader.name, "Forge" | "NeoForge"), |p| {
                                            p.child(note(
                                        "将运行官方安装程序，缺少匹配的 Java 时会自动下载。",
                                    ))
                                        })
                                }),
                        )
                        .child(
                            self.graphics_view(cx)
                                .when(!narrow, |c| c.flex_1().min_w(px(0.))),
                        ),
                )
                .child(
                    row().justify_between().child(note(selection)).child(
                        Button::new("install")
                            .primary()
                            .label("安装游戏")
                            .disabled(locked || !allowed)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let root = this.game_directory.clone();
                                let g = game.clone();
                                let loader = this
                                    .downloads
                                    .choice
                                    .map(|i| this.downloads.loaders[i].clone());
                                let runtimes = this.runtimes.clone();
                                let fine =
                                    this.downloads.patch.map(|i| this.downloads.fine[i].clone());
                                let bridge = this.downloads.bridge;
                                let isolated = fine.is_some() && loader.is_some();
                                this.task(
                                    "获取版本清单…",
                                    window,
                                    cx,
                                    move |report| {
                                        install::install_graphics(
                                            &root,
                                            &g,
                                            loader.as_ref(),
                                            install::Graphics {
                                                fine: fine.as_ref(),
                                                bridge,
                                            },
                                            &runtimes,
                                            report,
                                        )
                                    },
                                    move |this, id, window, cx| {
                                        this.game_version = Some(id.clone());
                                        this.refresh_versions(window, cx);
                                        this.page = Page::Home;
                                        this.panel = None;
                                        this.status = format!("{id} 安装完成。");
                                        if isolated {
                                            let key = this.instance_key();
                                            this.settings
                                                .instances
                                                .entry(key)
                                                .or_default()
                                                .layout = Some(GameLayout::Isolated);
                                            this.save_settings()
                                        }
                                        this.rescan_java(window, cx)
                                    },
                                )
                            })),
                    ),
                );
        }
        let query = self.search.read(cx).value().trim().to_ascii_lowercase();
        let games = d
            .games
            .iter()
            .filter(|g| {
                g.category() == d.category
                    && (query.is_empty() || g.id.to_ascii_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        header
            .child(Input::new(&self.search).disabled(locked))
            .child(self.pager(games.len(), false, cx))
            .when(games.is_empty(), |p| {
                p.child(note("当前分类没有匹配的版本。"))
            })
            .child(
                card(cx).children(games.into_iter().skip(d.offset).take(12).enumerate().map(
                    |(i, game)| {
                        let g = game.clone();
                        div()
                            .id(("game", i))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label_id(game.id.clone()))
                            .child(note(game.date.chars().take(10).collect::<String>()))
                            .child(
                                Button::new(("configure", i))
                                    .label("选择")
                                    .disabled(locked)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let g = g.clone();
                                        let selected = g.clone();
                                        this.task(
                                            "查询兼容加载器…",
                                            window,
                                            cx,
                                            move |_| install::options(&g),
                                            move |this, (loaders, fine, warning), _, _| {
                                                this.downloads.selected = Some(selected);
                                                this.downloads.loaders = loaders;
                                                this.downloads.fine = fine;
                                                this.downloads.patch = None;
                                                this.downloads.select_loader(None);
                                                this.status = warning
                                            },
                                        )
                                    })),
                            )
                    },
                )),
            )
    }
    fn graphics_view(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.downloads;
        let locked = self.busy.is_some() || self.running;
        let loader = d.choice.map(|i| &d.loaders[i]);
        let fabric = loader.is_some_and(|l| l.name == "Fabric");
        card(cx).child(label("高清修复  ·  OptiFine"))
        .child(row().child(Button::new("no-optifine").label("不安装").disabled(locked).when(d.patch.is_none(),|b|b.primary())
            .on_click(cx.listener(|this,_,_,cx|{
                let d=&mut this.downloads;d.patch=None;d.select_loader(d.choice);cx.notify()
            })))
            .children(d.fine.iter().enumerate().map(|(index,fine)|{
                let target=d.choice;
                let blocked=loader.is_some_and(|l|!fine.supports(l));
                let text=format!("HD U {}",fine.patch);
                Button::new(("optifine",index)).label(text).disabled(locked||blocked)
                    .when(d.patch==Some(index),|b|b.primary())
                    .on_click(cx.listener(move|this,_,_,cx|{
                        let d=&mut this.downloads;d.patch=Some(index);d.select_loader(target);cx.notify()
                    }))
            })))
        .when(!fabric,|c|c.children(d.fine.iter().filter(|f|!f.target.is_empty()).map(|f|note(format!("HD U {}   ·   {}",f.patch,f.target)))))
        .when(fabric,|card|{
            let compatible=install::bridges(loader.unwrap()).collect::<Vec<_>>();
            card.child(label("OptiFabric  ·  Fabric 兼容组件"))
            .when(compatible.is_empty(),|c|c.child(note("没有匹配此游戏和 Fabric Loader 的 OptiFabric，无法添加高清修复。")))
            .when(!compatible.is_empty(),|c|c.child(row().children(compatible.into_iter().enumerate().map(|(i,b)|
                Button::new(("optifabric",i)).label(b.version.clone()).disabled(locked||d.patch.is_none())
                .when(d.bridge.is_some_and(|old|std::ptr::eq(old,b)),|button|button.primary())
                .on_click(cx.listener(move|this,_,_,cx|{this.downloads.bridge=Some(b);cx.notify()}))
            ))).child(note(if d.patch.is_none(){"选择高清修复后将自动选中兼容组件。"}else{"已匹配游戏和 Fabric Loader 版本。OptiFabric 未声明具体高清修复补丁范围。"})))
        })
        .when(!fabric,|c|c.child(note(if d.fine.is_empty(){"当前游戏没有可用的高清修复。"}else if loader.is_none(){"可单独安装，也可搭配兼容的加载器。"}
            else if !(0..d.fine.len()).any(|i|d.match_patch(i).is_some()){"未找到官方标注的兼容构建，已禁用高清修复。"}
            else if d.patch.is_some(){"已匹配官方标注的加载器构建。组合将安装到隔离实例。"}
            else{"选中匹配构建或取消加载器即可添加。"})))
    }
    fn pager(&self, count: usize, builds: bool, cx: &mut Context<Self>) -> Div {
        let (start, step) = if builds {
            (self.downloads.build_offset, 6)
        } else {
            (self.downloads.offset, 12)
        };
        row()
            .child(
                note(format!(
                    "共 {count} 个版本   ·   第 {} / {} 页",
                    start / step + 1,
                    count.div_ceil(step).max(1)
                ))
                .flex_1(),
            )
            .children([("上一页", false), ("下一页", true)].map(|(title, next)| {
                Button::new(title)
                    .label(title)
                    .disabled(
                        self.busy.is_some()
                            || if next {
                                start + step >= count
                            } else {
                                start == 0
                            },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let offset = if builds {
                            &mut this.downloads.build_offset
                        } else {
                            &mut this.downloads.offset
                        };
                        *offset = if next {
                            start + step
                        } else {
                            start.saturating_sub(step)
                        };
                        cx.notify()
                    }))
            }))
    }
}
fn label_id(text: String) -> Div {
    div().font_weight(FontWeight::BOLD).child(text)
}
