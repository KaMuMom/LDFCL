use super::*;
use gpui::ColorExt;
use gpui_component::{Theme, ThemeMode};
use ldfcl::settings::Appearance;
use std::time::Instant;

const CATEGORIES: [&str; 4] = ["正式版", "预览版", "远古版", "愚人节版"];
const OPTIONS: [&str; 4] = ["游戏目录", "Java 环境", "版本隔离", "外观主题"];
const INSTANCE: [&str; 4] = ["版本隔离", "最大内存", "Mod 管理", "游戏完整性"];
const THEMES: [(Appearance, &str, IconName); 3] = [
    (Appearance::System, "跟随系统", IconName::Cpu),
    (Appearance::Light, "浅色", IconName::Sun),
    (Appearance::Dark, "深色", IconName::Moon),
];

pub(in crate::gui) fn apply_theme(value: Appearance, window: &mut Window, cx: &mut App) {
    let mode = match value {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
        Appearance::System => window.appearance().into(),
    };
    Theme::change(mode, Some(window), cx);
    Theme::update(cx, |t| {
        let c = |day, night| gpui::rgb_to_hsla(rgb(if mode.is_dark() { night } else { day }));
        t.primary = c(0x086950, 0x73edb3);
        t.primary_foreground = c(0xffffff, 0x092a22);
        t.primary_hover = c(0x075840, 0x98f8cc);
        t.primary_active = c(0x054832, 0x4acf94);
        t.button_primary = t.primary;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.button_primary_foreground = t.primary_foreground;
        t.ring = t.primary;
        t.background = c(0xffffff, 0x172229);
        t.foreground = c(0x142b31, 0xf2f7f7);
        t.border = c(0xd7e2e3, 0x304048);
        t.input = t.border;
        t.muted = c(0xeff5f4, 0x10191e);
        t.muted_foreground = c(0x51686e, 0xa7b9bf);
    });
    window.refresh();
}

#[derive(Clone, Copy, Default)]
struct Surface {
    x: f32,
    y: f32,
    w: f32,
    h: f32,

    dock: f32,
    open: f32,
}
impl Surface {
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w,
            h,

            ..Default::default()
        }
    }
    fn mix(self, to: Self, p: f32) -> Self {
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        Self {
            x: lerp(self.x, to.x),
            y: lerp(self.y, to.y),
            w: lerp(self.w, to.w),
            h: lerp(self.h, to.h),

            dock: lerp(self.dock, to.dock),
            open: lerp(self.open, to.open),
        }
    }
    fn element(self) -> Div {
        div()
            .absolute()
            .left(px(self.x))
            .top(px(self.y))
            .w(px(self.w))
            .h(px(self.h))
    }
}
fn smooth(t: f32) -> f32 {
    let v = t.clamp(0., 1.);
    v * v * (3. - 2. * v)
}
impl Launcher {
    fn change_mode(&mut self, mode: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.appearance = mode;
        apply_theme(mode, window, cx);
        self.save_settings();
        cx.notify();
    }
    fn modes(&self, cx: &mut Context<Self>) -> Div {
        downloads::row().children(
            THEMES
                .into_iter()
                .enumerate()
                .map(|(i, (mode, title, icon))| {
                    Button::new(("mode", i))
                        .icon(icon)
                        .label(title)
                        .tooltip(title)
                        .when(self.settings.appearance == mode, |b| b.primary())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.change_mode(mode, window, cx)
                        }))
                }),
        )
    }
    pub(super) fn theme_panel(&self, cx: &mut Context<Self>) -> Div {
        card(cx)
            .child(label("外观主题"))
            .child(self.modes(cx))
            .child(downloads::note(
                "选择跟随系统后，启动器会随桌面外观自动切换。",
            ))
    }
    fn subtiles(&self, page: Page) -> ([&'static str; 4], [String; 4], [IconName; 4]) {
        match page {
            Page::Instance => (
                INSTANCE,
                self.instance_summaries(),
                [
                    IconName::FolderOpen,
                    IconName::MemoryStick,
                    IconName::Inbox,
                    IconName::CircleCheck,
                ],
            ),
            Page::Settings => (
                OPTIONS,
                [
                    "选择 .minecraft".into(),
                    self.java_description(),
                    "共享或独立".into(),
                    THEMES
                        .iter()
                        .find(|(a, ..)| *a == self.settings.appearance)
                        .unwrap()
                        .1
                        .into(),
                ],
                [
                    IconName::FolderOpen,
                    IconName::Cpu,
                    IconName::PanelLeft,
                    IconName::Palette,
                ],
            ),
            _ => (
                CATEGORIES,
                std::array::from_fn(|i| self.category_summary(i)),
                [
                    IconName::CircleCheck,
                    IconName::Star,
                    IconName::BookOpen,
                    IconName::Bot,
                ],
            ),
        }
    }
}
struct Tile {
    index: usize,
    box_: Surface,
    title: &'static str,
    icon: IconName,
    caption: String,
}
impl Launcher {
    fn tile(&self, tile: Tile, cx: &mut Context<Self>) -> impl IntoElement {
        let Tile {
            index,
            box_: area,
            title,
            icon,
            caption,
        } = tile;

        let disabled = self.busy.is_some() || (self.running && self.page != Page::Settings);
        let dark = cx.theme().is_dark();
        let accent = rgb(if dark {
            [0x76e3b0, 0x8ebeff, 0xffaf8e, 0xc4a4ff, 0x7cd9ed]
        } else {
            [0x067454, 0x245b9d, 0xa54523, 0x7243af, 0x046882]
        }[index]);
        let small = area.dock > 0.55;
        let compact = small && area.w < 120.;
        let p = area.dock;
        let alpha = 1. - smooth(area.open * 2.);
        let base = if area.dock > 0.5 {
            cx.theme().muted
        } else {
            cx.theme().background
        };
        let border = cx.theme().border;
        area.element()
            .id(("tile", index))
            .rounded(px(16. - 4. * p))
            .bg(base)
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .when(!disabled, |b| {
                b.cursor_pointer().hover(move |h| h.border_color(accent))
            })
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .px(px(if compact { 6. } else { 17. - 7. * p }))
                    .gap(px(if compact { 4. } else { 13. - 5. * p }))
                    .opacity(if disabled { alpha * 0.55 } else { alpha })
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(if compact { 15. } else { 40. - 17. * p }))
                            .rounded(px(11.))
                            .text_color(accent)
                            .when(!small, |d| d.bg(gpui::rgb_to_hsla(accent).opacity(0.13)))
                            .child(Icon::new(icon).with_size(px(if compact {
                                15.
                            } else {
                                23. - 5. * p
                            }))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(if compact { 12. } else { 17. - 3. * p }))
                                    .child(title),
                            )
                            .when(!small, |d| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .truncate()
                                        .opacity(1. - smooth(2. * p))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(caption),
                                )
                            }),
                    )
                    .when(!small && area.w > 295., |d| {
                        d.child(Icon::new(IconName::ChevronRight).with_size(px(17.)))
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if disabled {
                    return;
                }
                this.open_module(Some(index), window, cx)
            }))
    }
}

type Scene = [Surface; 5];

fn layout(settings: bool, w: f32, h: f32, active: Option<usize>) -> Scene {
    let rail = if w < 650. { 102. } else { 138. };
    let gap = 12.;
    let top = 68.;
    let height = h - top - 16.;
    let tw = (w - 32. - gap) / 2.;
    let rows = if settings { 3. } else { 2. };
    let th = ((height + gap) / rows - gap).min(190.);
    std::array::from_fn(|i| match active {
        None => Surface::rect(
            16. + (i % 2) as f32 * (tw + gap),
            top + (i / 2) as f32 * (th + gap),
            if i == 4 { w - 32. } else { tw },
            th,
        ),
        Some(a) if a == i => Surface {
            open: 1.,
            ..Surface::rect(16. + rail + gap, top, w - 32. - rail - gap, height)
        },
        Some(a) => Surface {
            dock: 1.,
            ..Surface::rect(16., top + (i - usize::from(i > a)) as f32 * 66., rail, 56.)
        },
    })
}

#[derive(Default)]
pub(in crate::gui) struct Motion {
    route: Option<(Page, Option<usize>)>,
    origin: Scene,
    last: Scene,
    started: Option<Instant>,
}
impl Motion {
    fn frame(&mut self, page: Page, item: Option<usize>, w: f32, window: &mut Window) -> Scene {
        let now = Instant::now();
        let target = layout(
            page == Page::Settings,
            w,
            window.viewport_size().height.into(),
            item,
        );
        if self.route != Some((page, item)) {
            // Retarget an interrupted transition from the last frame on screen.
            self.origin = self.last;
            self.started = self.route.filter(|(old, _)| *old == page).map(|_| now);
            self.route = Some((page, item));
        }
        let t = self
            .started
            .map_or(1., |start| now.duration_since(start).as_secs_f32() / 0.32);
        self.last = if t < 1. {
            window.request_animation_frame();
            std::array::from_fn(|i| self.origin[i].mix(target[i], smooth(t)))
        } else {
            self.started = None;
            target
        };
        self.last
    }
}

impl Launcher {
    fn open_module(&mut self, item: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if !self.running {
            self.status.clear()
        }
        match (self.page, item) {
            (Page::Instance, _) => self.switch_instance(item, cx),
            (Page::Downloads, Some(i)) => self.choose_category(i, window, cx),
            _ => {}
        }
        self.panel = item;
        cx.notify();
    }

    fn modules(&mut self, page: Page, w: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut scene = self.motion.frame(page, self.panel, w, window);
        let reveal = if page == Page::Instance {
            self.navigation.reveal
        } else {
            1.
        };
        if reveal < 1. {
            let bounds = self.navigation.anchor.get();
            let x = f32::from(bounds.origin.x) - f32::from(window.viewport_size().width) + w;
            let origin = Surface::rect(
                x,
                bounds.origin.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            );
            for tile in &mut scene {
                *tile = origin.mix(*tile, reveal);
            }
        }
        let (labels, captions, icons) = self.subtiles(page);
        let mut tiles: Vec<_> = labels
            .into_iter()
            .zip(captions)
            .zip(icons)
            .map(|((a, b), c)| (a, b, c))
            .collect();
        if page == Page::Settings {
            tiles.push((
                "关于",
                format!(
                    "LDFCL {}   ·   {}",
                    ldfcl::update::VERSION,
                    self.update_summary()
                ),
                IconName::BookOpen,
            ));
        }
        let (key, title) = match page {
            Page::Instance => ("instance", "版本设置"),
            Page::Downloads => ("download", "原版游戏"),
            _ => ("settings", "设置"),
        };
        let marker = if page == Page::Instance {
            self.game_version.clone().unwrap_or_default()
        } else {
            self.panel.map_or(String::new(), |i| tiles[i].0.to_owned())
        };
        let header = div()
            .opacity(reveal)
            .absolute()
            .top(px(14.))
            .left(px(16.))
            .right(px(16.))
            .h(px(40.))
            .flex()
            .items_center()
            .gap_3()
            .when(self.panel.is_some() || page == Page::Instance, |bar| {
                bar.child(
                    Button::new("back-module")
                        .icon(IconName::ArrowLeft)
                        .label("返回")
                        .disabled(self.busy.is_some())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.page == Page::Downloads && this.close_game() {
                                this.status.clear();
                                cx.notify();
                            } else if this.panel.is_some() {
                                this.open_module(None, window, cx);
                            } else {
                                this.status.clear();
                                this.page = Page::Home;
                                this.motion = Default::default();
                                cx.notify();
                            }
                        })),
                )
            })
            .child(downloads::heading(title))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(marker),
            );
        let mut body = div().relative().size_full().overflow_hidden().child(header);
        for (i, area) in scene.into_iter().take(tiles.len()).enumerate() {
            if self.panel != Some(i) || area.open < 0.50 {
                body = body.child(self.tile(
                    Tile {
                        index: i,
                        box_: area,
                        title: tiles[i].0,
                        caption: tiles[i].1.clone(),
                        icon: tiles[i].2.clone(),
                    },
                    cx,
                ));
            }
        }
        if let Some(i) = self.panel {
            let area = scene[i];
            let mut detail = area.element().overflow_hidden().rounded(px(16.)).bg(cx
                .theme()
                .background
                .opacity(smooth(area.open * 2.) * (1. - smooth(area.open))));
            if area.open > 0.25 {
                let content = match page {
                    Page::Instance => self.instance_view(labels[i], cx),
                    Page::Downloads => self.download_view(area.w < 590., cx),
                    _ => self.settings_view(i, cx),
                };
                detail = detail.child(
                    div()
                        .id((key, i))
                        .size_full()
                        .overflow_y_scroll()
                        .opacity(smooth((area.open - 0.25) / 0.75))
                        .child(content),
                );
            }
            body = body.child(detail);
        }
        body
    }
}

#[derive(Default)]
pub(in crate::gui) struct Navigation {
    pub(super) anchor: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    pub(super) position: f32,
    reveal: f32,
    last: Option<Page>,
    start: Option<Instant>,
    from: f32,
    from_reveal: f32,
}

impl Launcher {
    pub(super) fn animated_page(
        &mut self,
        w: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let nav = &mut self.navigation;
        let now = Instant::now();
        let target = match self.page {
            Page::Downloads => 1.,
            Page::Settings => 2.,
            _ => 0.,
        };
        if nav.last != Some(self.page) {
            nav.from = nav.position;
            nav.from_reveal = if target == 0. { nav.reveal } else { 0. };
            nav.start = nav.last.map(|_| now);
            nav.last = Some(self.page);
        }
        let t = nav
            .start
            .map_or(1., |start| now.duration_since(start).as_secs_f32() / 0.30);
        if t < 1. {
            window.request_animation_frame()
        } else {
            nav.start = None
        }
        let progress = smooth(t);
        nav.position = nav.from + (target - nav.from) * progress;
        let end = if self.page == Page::Instance { 1. } else { 0. };
        nav.reveal = nav.from_reveal + (end - nav.from_reveal) * progress;
        let reveal = nav.reveal;
        let offset = (target - nav.position).clamp(-1., 1.);
        let mut frame = div()
            .size_full()
            .relative()
            .top(px(offset * 48.))
            .opacity(1. - offset.abs() * 0.6);
        if self.page == Page::Home || (self.page == Page::Instance && reveal < 1.) {
            frame = frame.child(self.home_view(cx));
        }
        if reveal > 0. || self.page == Page::Instance {
            let layer = div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgb(if cx.theme().is_dark() {
                    0x0c1319
                } else {
                    0xeef4f3
                })
                .opacity(reveal))
                .child(self.modules(Page::Instance, w, window, cx));
            frame = frame.child(layer.opacity(smooth(reveal * 2.)));
        } else if self.page != Page::Home {
            frame = frame.child(self.modules(self.page, w, window, cx));
        }
        frame
    }
}
