//! Motion prototype: what animations look like with GPUI.
//!
//! A window of small cards, each showing one kind of animation we want in
//! Atelier (hover, chevron, expand, glide, press, text switch, folder).
//! Every animation is driven by a **spring** rather than a fixed duration:
//! like iOS and Craft, a spring that is interrupted (hover out halfway, a
//! second click) continues from where it is, at its current speed, so the
//! motion never jumps.
//!
//! The header shows the time between frames while something moves: on a
//! 120 Hz screen a perfect animation stays at 8.3 ms, never above.
//!
//! ```text
//! cargo run --release --example motion              # try it with the mouse
//! cargo run --release --example motion -- --autoplay  # plays every animation in a loop
//! ```
//!
//! This is a prototype: colors are local to this file. If we keep these
//! animations, the springs move to the app and the colors to `theme.rs`.

use std::{
    borrow::Cow,
    collections::VecDeque,
    time::{Duration, Instant},
};

use gpui::{
    App, AssetSource, Bounds, Context, Hsla, MouseButton, PathBuilder, Render, SharedString,
    Transformation, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, quad,
    radians, rgb, size, svg,
};

// --- Colors (prototype only) ---------------------------------------------------

fn ink() -> Hsla {
    rgb(0x37352f).into()
}

fn ink_muted() -> Hsla {
    rgb(0x9b9a97).into()
}

fn window_background() -> Hsla {
    rgb(0xf7f7f5).into()
}

fn card_background() -> Hsla {
    rgb(0xffffff).into()
}

fn sidebar_background() -> Hsla {
    rgb(0xf1f1ef).into()
}

fn accent() -> Hsla {
    rgb(0x2f80ed).into()
}

fn folder_back() -> Hsla {
    rgb(0x4a7fd4).into()
}

fn folder_front() -> Hsla {
    rgb(0x74a5ee).into()
}

// --- Springs ---------------------------------------------------------------------

/// A value that moves toward a target like a mass on a spring.
///
/// `stiffness` pulls toward the target, `damping` slows the motion down.
/// With little damping it overshoots and settles (a bounce); with damping
/// near `2 * sqrt(stiffness)` it arrives as fast as possible without
/// overshooting. Changing the target mid-way keeps the current speed, so an
/// interrupted animation stays smooth.
#[derive(Clone, Copy, Debug)]
struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    /// Arrives quickly, no overshoot: hovers, panels, heights.
    fn smooth(value: f32) -> Self {
        Self::new(value, 320., 34.)
    }

    /// Overshoots a little, then settles: chevrons, presses, icons.
    fn bouncy(value: f32) -> Self {
        Self::new(value, 420., 22.)
    }

    fn new(value: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
            stiffness,
            damping,
        }
    }

    /// Moves toward `target` from where the spring is now.
    fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advances the motion by `seconds`, in small steps so the result
    /// doesn't depend on the frame rate.
    fn step(&mut self, seconds: f32) {
        const STEP: f32 = 0.001;
        let mut remaining = seconds;
        while remaining > 0. {
            let step = remaining.min(STEP);
            let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += force * step;
            self.value += self.velocity * step;
            remaining -= step;
        }
        if self.is_resting() {
            self.value = self.target;
            self.velocity = 0.;
        }
    }

    /// Whether the motion is over (close enough to be invisible).
    fn is_resting(&self) -> bool {
        (self.value - self.target).abs() < 0.0005 && self.velocity.abs() < 0.005
    }
}

// --- Frame measurements ------------------------------------------------------------

/// Time between the last frames drawn while something moved.
#[derive(Default)]
struct FrameStats {
    intervals: VecDeque<Duration>,
}

impl FrameStats {
    /// Frames kept: about two seconds at 120 Hz.
    const CAPACITY: usize = 240;

    fn record(&mut self, interval: Duration) {
        if self.intervals.len() == Self::CAPACITY {
            self.intervals.pop_front();
        }
        self.intervals.push_back(interval);
    }

    /// One line for the header. The screen's refresh interval is estimated
    /// from the median interval (16.7 ms at 60 Hz, 8.3 ms at 120 Hz); a frame
    /// is "late" when it took more than one and a half refreshes, which the
    /// eye sees as a stutter.
    fn summary(&self) -> String {
        if self.intervals.is_empty() {
            return "Move something to measure the frames.".to_string();
        }
        let mut milliseconds: Vec<f64> = self
            .intervals
            .iter()
            .map(|interval| interval.as_secs_f64() * 1000.)
            .collect();
        milliseconds.sort_by(f64::total_cmp);
        let refresh = milliseconds[milliseconds.len() / 2];
        let average = milliseconds.iter().sum::<f64>() / milliseconds.len() as f64;
        let worst = milliseconds.last().copied().unwrap_or(0.);
        let late = milliseconds
            .iter()
            .filter(|&&interval| interval > refresh * 1.5)
            .count();
        format!(
            "Screen at about {:.0} Hz. Last {} frames while moving: average {average:.1} ms, \
             worst {worst:.1} ms, {late} late",
            1000. / refresh,
            milliseconds.len()
        )
    }
}

// --- The prototype window ----------------------------------------------------------

const ROWS: [(&str, &str); 3] = [
    ("📘", "Reading list"),
    ("🌿", "Garden notes"),
    ("✈️", "Kyoto trip"),
];

const TITLES: [&str; 4] = ["Inbox", "Kyoto trip", "Reading list", "Garden notes"];

/// Height of the hidden content of the "Expand" card.
const EXPANDED_CONTENT_HEIGHT: f32 = 78.;

/// Width of the panel of the "Glide" card.
const GLIDE_PANEL_WIDTH: f32 = 110.;

struct MotionPrototype {
    hovered_rows: [Spring; 3],
    chevron: Spring,
    chevron_open: bool,
    expand: Spring,
    expand_open: bool,
    glide: Spring,
    glide_open: bool,
    /// Size offset of the pressed card: 0 at rest, negative while pressed.
    press: Spring,
    /// Progress of the switch from the previous title to the current one.
    title_switch: Spring,
    previous_title: usize,
    current_title: usize,
    folder: Spring,
    folder_open: bool,
    /// When the last frame was drawn, while something moves.
    last_frame: Option<Instant>,
    frame_stats: FrameStats,
}

impl MotionPrototype {
    fn new() -> Self {
        Self {
            hovered_rows: [Spring::smooth(0.); 3],
            chevron: Spring::bouncy(0.),
            chevron_open: false,
            expand: Spring::smooth(0.),
            expand_open: false,
            glide: Spring::smooth(0.),
            glide_open: false,
            press: Spring::bouncy(0.),
            title_switch: Spring::smooth(1.),
            previous_title: 0,
            current_title: 0,
            folder: Spring::bouncy(0.),
            folder_open: false,
            last_frame: None,
            frame_stats: FrameStats::default(),
        }
    }

    fn springs(&mut self) -> impl Iterator<Item = &mut Spring> {
        self.hovered_rows.iter_mut().chain([
            &mut self.chevron,
            &mut self.expand,
            &mut self.glide,
            &mut self.press,
            &mut self.title_switch,
            &mut self.folder,
        ])
    }

    /// Advances every spring by the time since the last frame, and asks for
    /// another frame while something still moves. When everything rests, no
    /// frame is drawn at all (no CPU used).
    fn advance_springs(&mut self, window: &mut Window) {
        let now = Instant::now();
        if let Some(last_frame) = self.last_frame {
            let interval = now - last_frame;
            self.frame_stats.record(interval);
            // After a long pause (window hidden), don't jump to the end.
            let seconds = interval.as_secs_f32().min(1. / 30.);
            for spring in self.springs() {
                spring.step(seconds);
            }
        }
        let still_moving = self.springs().any(|spring| !spring.is_resting());
        if still_moving {
            self.last_frame = Some(now);
            window.request_animation_frame();
        } else {
            self.last_frame = None;
        }
    }

    fn toggle_chevron(&mut self) {
        self.chevron_open = !self.chevron_open;
        self.chevron
            .set_target(if self.chevron_open { 1. } else { 0. });
    }

    fn toggle_expand(&mut self) {
        self.expand_open = !self.expand_open;
        self.expand
            .set_target(if self.expand_open { 1. } else { 0. });
    }

    fn toggle_glide(&mut self) {
        self.glide_open = !self.glide_open;
        self.glide.set_target(if self.glide_open { 1. } else { 0. });
    }

    /// Pressing shrinks the card a little, quickly and without bounce.
    fn press_down(&mut self) {
        self.press = Spring {
            target: -0.07,
            ..Spring::new(self.press.value, 700., 52.)
        };
    }

    /// Releasing lets it spring back, with a small overshoot.
    fn press_up(&mut self) {
        self.press = Spring {
            target: 0.,
            velocity: self.press.velocity,
            ..Spring::bouncy(self.press.value)
        };
    }

    fn next_title(&mut self) {
        self.previous_title = self.current_title;
        self.current_title = (self.current_title + 1) % TITLES.len();
        self.title_switch = Spring {
            target: 1.,
            ..Spring::smooth(0.)
        };
    }

    fn toggle_folder(&mut self) {
        self.folder_open = !self.folder_open;
        self.folder
            .set_target(if self.folder_open { 1. } else { 0. });
    }

    /// One step of `--autoplay`: every animation in turn, forever.
    fn autoplay_step(&mut self, step_number: usize) {
        match step_number % 16 {
            0 => self.hovered_rows[0].set_target(1.),
            1 => {
                self.hovered_rows[0].set_target(0.);
                self.hovered_rows[1].set_target(1.);
            }
            2 => {
                self.hovered_rows[1].set_target(0.);
                self.hovered_rows[2].set_target(1.);
            }
            3 => self.hovered_rows[2].set_target(0.),
            4 | 5 => self.toggle_chevron(),
            6 | 7 => self.toggle_expand(),
            8 | 9 => self.toggle_glide(),
            10 => self.press_down(),
            11 => self.press_up(),
            12 | 13 => self.next_title(),
            _ => self.toggle_folder(),
        }
    }
}

// --- Cards --------------------------------------------------------------------------

/// A card of the prototype: the demo, then its name and how to try it.
fn card(
    id: &'static str,
    name: &'static str,
    how_to: &'static str,
    demo: impl IntoElement,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(250.))
        .h(px(230.))
        .flex()
        .flex_col()
        .bg(card_background())
        .rounded(px(14.))
        .border_1()
        .border_color(ink().opacity(0.08))
        .shadow_sm()
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .child(demo),
        )
        .child(
            div()
                .px(px(16.))
                .pb(px(14.))
                .child(div().text_size(px(14.)).text_color(ink()).child(name))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(ink_muted())
                        .child(how_to),
                ),
        )
}

impl MotionPrototype {
    /// Page rows: on hover, the background fades in and the row shifts a
    /// little, with an arrow appearing on the right.
    fn hover_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(ROWS.iter().enumerate().map(|(row_index, (icon, name))| {
                let hover = self.hovered_rows[row_index].value;
                div()
                    .id(("row", row_index))
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(8. + 4. * hover))
                    .pr(px(10.))
                    .rounded(px(7.))
                    .bg(ink().opacity(0.06 * hover))
                    .text_size(px(14.))
                    .text_color(ink())
                    .child(*icon)
                    .child(div().flex_1().child(*name))
                    .child(
                        div()
                            .opacity(hover)
                            .pr(px(4. * (1. - hover)))
                            .text_color(ink_muted())
                            .child("→"),
                    )
                    .on_hover(cx.listener(move |prototype, hovered: &bool, _, cx| {
                        prototype.hovered_rows[row_index].set_target(if *hovered {
                            1.
                        } else {
                            0.
                        });
                        cx.notify();
                    }))
            }))
    }

    /// A chevron that turns a quarter, with a small bounce.
    fn chevron_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("chevron")
            .size(px(72.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(16.))
            .bg(ink().opacity(0.04))
            .cursor_pointer()
            .child(
                svg()
                    .path("chevron.svg")
                    .size(px(32.))
                    .text_color(ink())
                    .with_transformation(Transformation::rotate(radians(
                        self.chevron.value * std::f32::consts::FRAC_PI_2,
                    ))),
            )
            .on_click(cx.listener(|prototype, _, _, cx| {
                prototype.toggle_chevron();
                cx.notify();
            }))
    }

    /// A toggle block: its content grows, fades in and slides into place.
    fn expand_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.expand.value;
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("expand-header")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(ink().opacity(0.04)))
                    .text_size(px(14.))
                    .text_color(ink())
                    .child(
                        svg()
                            .path("chevron.svg")
                            .size(px(14.))
                            .text_color(ink_muted())
                            .with_transformation(Transformation::rotate(radians(
                                progress * std::f32::consts::FRAC_PI_2,
                            ))),
                    )
                    .child("Toggle block")
                    .on_click(cx.listener(|prototype, _, _, cx| {
                        prototype.toggle_expand();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .h(px(EXPANDED_CONTENT_HEIGHT * progress.max(0.)))
                    .overflow_hidden()
                    .child(
                        div()
                            .pl(px(26.))
                            .pt(px(4. + 10. * (1. - progress)))
                            .opacity(progress.clamp(0., 1.))
                            .text_size(px(13.))
                            .line_height(px(22.))
                            .text_color(ink())
                            .child("Nested blocks fold away.")
                            .child("Their height animates,")
                            .child("and they fade into place."),
                    ),
            )
    }

    /// A side panel gliding over a small window, which dims a little.
    fn glide_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.glide.value;
        div()
            .id("glide")
            .relative()
            .w(px(210.))
            .h(px(130.))
            .rounded(px(10.))
            .border_1()
            .border_color(ink().opacity(0.1))
            .overflow_hidden()
            .bg(card_background())
            .cursor_pointer()
            .child(
                div()
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children((0..4).map(|line| {
                        div()
                            .h(px(8.))
                            .w(px(150. - 24. * line as f32))
                            .rounded(px(4.))
                            .bg(ink().opacity(0.1))
                    })),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .bg(ink().opacity(0.12 * progress.clamp(0., 1.))),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(-GLIDE_PANEL_WIDTH * (1. - progress)))
                    .w(px(GLIDE_PANEL_WIDTH))
                    .h_full()
                    .bg(sidebar_background())
                    .shadow_lg()
                    .p(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(ink())
                    .child("📥 Inbox")
                    .child("📘 Reading")
                    .child("🌿 Garden"),
            )
            .on_click(cx.listener(|prototype, _, _, cx| {
                prototype.toggle_glide();
                cx.notify();
            }))
    }

    /// A card that shrinks while pressed and springs back when released.
    /// GPUI can't scale a div, so its size and text size are animated.
    fn press_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = 1. + self.press.value;
        div()
            .size(px(130.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("press")
                    .w(px(130. * scale))
                    .h(px(86. * scale))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16. * scale))
                    .bg(accent())
                    .shadow_md()
                    .text_size(px(16. * scale))
                    .text_color(card_background())
                    .cursor_pointer()
                    .child("Press me")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|prototype, _, _, cx| {
                            prototype.press_down();
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|prototype, _, _, cx| {
                            prototype.press_up();
                            cx.notify();
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|prototype, _, _, cx| {
                            prototype.press_up();
                            cx.notify();
                        }),
                    ),
            )
    }

    /// A title that changes: the old one slides up and fades out while the
    /// new one comes in from below.
    fn text_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.title_switch.value;
        let slide_distance = 26.;
        div()
            .id("titles")
            .relative()
            .w(px(200.))
            .h(px(40.))
            .overflow_hidden()
            .cursor_pointer()
            .text_size(px(22.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(ink())
            .child(
                div()
                    .absolute()
                    .top(px(4. - slide_distance * progress))
                    .w_full()
                    .flex()
                    .justify_center()
                    .opacity((1. - progress).clamp(0., 1.))
                    .child(TITLES[self.previous_title]),
            )
            .child(
                div()
                    .absolute()
                    .top(px(4. + slide_distance * (1. - progress)))
                    .w_full()
                    .flex()
                    .justify_center()
                    .opacity(progress.clamp(0., 1.))
                    .child(TITLES[self.current_title]),
            )
            .on_click(cx.listener(|prototype, _, _, cx| {
                prototype.next_title();
                cx.notify();
            }))
    }

    /// A folder drawn by hand: its front tilts toward the viewer and a sheet
    /// of paper rises out of it. Hovering opens it a little.
    fn folder_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.folder.value;
        div()
            .id("folder")
            .size(px(130.))
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_folder(bounds, progress, window),
                )
                .size_full(),
            )
            .on_hover(cx.listener(|prototype, hovered: &bool, _, cx| {
                if !prototype.folder_open {
                    prototype
                        .folder
                        .set_target(if *hovered { 0.25 } else { 0. });
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|prototype, _, _, cx| {
                prototype.toggle_folder();
                cx.notify();
            }))
    }
}

/// Draws the folder at `progress` (0: closed, 1: open).
fn paint_folder(bounds: Bounds<gpui::Pixels>, progress: f32, window: &mut Window) {
    let center = bounds.center();
    let width = 116.;
    let height = 86.;
    let left = f32::from(center.x) - width / 2.;
    let right = f32::from(center.x) + width / 2.;
    let top = f32::from(center.y) - height / 2. + 6.;
    let bottom = top + height;
    let at = |x: f32, y: f32| point(px(x), px(y));

    // Back of the folder, with its tab.
    let mut back = PathBuilder::fill();
    back.move_to(at(left, top + 12.));
    back.line_to(at(left, top));
    back.line_to(at(left + 40., top));
    back.line_to(at(left + 50., top + 10.));
    back.line_to(at(right, top + 10.));
    back.line_to(at(right, bottom));
    back.line_to(at(left, bottom));
    back.close();
    if let Ok(path) = back.build() {
        window.paint_path(path, folder_back());
    }

    // A sheet of paper that rises when the folder opens.
    let paper_top = top + 18. - 22. * progress;
    window.paint_quad(quad(
        Bounds::new(at(left + 10., paper_top), size(px(width - 20.), px(60.))),
        px(4.),
        card_background(),
        px(1.),
        ink().opacity(0.12),
        Default::default(),
    ));

    // The front tilts toward the viewer: its top edge comes down and gets
    // wider, as if it rotated around its bottom edge (fake perspective).
    let front_top = top + 22. + 34. * progress;
    let spread = 9. * progress;
    let mut front = PathBuilder::fill();
    front.move_to(at(left - spread, front_top));
    front.line_to(at(right + spread, front_top));
    front.line_to(at(right, bottom));
    front.line_to(at(left, bottom));
    front.close();
    if let Ok(path) = front.build() {
        window.paint_path(path, folder_front());
    }
}

impl Render for MotionPrototype {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance_springs(window);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(20.))
            .p(px(32.))
            .pt(px(44.))
            .bg(window_background())
            .child(
                div()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(ink())
                            .child("Motion prototype"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(ink_muted())
                            .child(SharedString::from(self.frame_stats.summary())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(20.))
                    .child(card(
                        "card-hover",
                        "Hover",
                        "Move the mouse over the pages",
                        self.hover_demo(cx),
                    ))
                    .child(card(
                        "card-chevron",
                        "Chevron",
                        "Click: turns with a small bounce",
                        self.chevron_demo(cx),
                    ))
                    .child(card(
                        "card-expand",
                        "Expand",
                        "Click the toggle",
                        self.expand_demo(cx),
                    ))
                    .child(card(
                        "card-glide",
                        "Glide",
                        "Click: a panel slides in",
                        self.glide_demo(cx),
                    ))
                    .child(card(
                        "card-press",
                        "Press",
                        "Press and hold, then release",
                        self.press_demo(cx),
                    ))
                    .child(card(
                        "card-text",
                        "Text switch",
                        "Click: the next title slides in",
                        self.text_demo(cx),
                    ))
                    .child(card(
                        "card-folder",
                        "Folder",
                        "Hover, then click",
                        self.folder_demo(cx),
                    )),
            )
    }
}

// --- Assets ---------------------------------------------------------------------------

/// The only image of the prototype: a chevron pointing right, with round
/// ends, drawn in the color of the text.
const CHEVRON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5l7 7-7 7"/></svg>"#;

/// Serves the chevron to GPUI's `svg()` element.
struct PrototypeAssets;

impl AssetSource for PrototypeAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok((path == "chevron.svg").then_some(Cow::Borrowed(CHEVRON_SVG.as_bytes())))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec!["chevron.svg".into()])
    }
}

fn main() {
    let autoplay = std::env::args().any(|arg| arg == "--autoplay");
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .with_assets(PrototypeAssets)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1164.), px(620.)), cx);
            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| MotionPrototype::new()),
                )
                .expect("could not open the window");
            cx.activate(true);

            if autoplay {
                let prototype = window
                    .update(cx, |_, _, cx| cx.entity())
                    .expect("the window just opened");
                cx.spawn(async move |cx| {
                    // Plays every animation in turn, until the app quits.
                    let mut step_number = 0;
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(750))
                            .await;
                        prototype.update(cx, |prototype, cx| {
                            prototype.autoplay_step(step_number);
                            cx.notify();
                        });
                        step_number += 1;
                    }
                })
                .detach();
            }
        });
}
