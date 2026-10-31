//! Whiteboard prototype: an infinite canvas to draw on with the mouse or a
//! trackpad, to see how GPUI copes with free drawing.
//!
//! - Draw: press and drag.
//! - Move around: scroll (two fingers on a trackpad).
//! - Zoom: pinch, or Cmd + scroll, around the pointer.
//!
//! Each stroke is turned into triangles for the GPU **once**, when it is
//! finished, in canvas coordinates. Every frame only moves and scales those
//! triangles to the current view, and skips the strokes outside the screen,
//! so panning and zooming stay cheap whatever the number of strokes.
//!
//! The header shows the time spent drawing the strokes in the last frame:
//! to stay smooth at 165 Hz, a whole frame must take less than 6 ms.
//!
//! ```text
//! cargo run --release --example whiteboard
//! cargo run --release --example whiteboard -- --strokes 20000
//! cargo run --release --example whiteboard -- --strokes 20000 --pan-test
//! ```
//!
//! `--strokes <n>` fills the board with `n` random scribbles; `--zoom <z>`
//! starts at that zoom (0.04 shows every scribble); `--pan-test` moves and
//! zooms by itself for 600 frames and prints frame timings.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, Path, PathBuilder,
    PinchEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, Window,
    WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, rgb, size,
};

/// Closest and farthest zoom.
const ZOOM_RANGE: (f32, f32) = (0.02, 20.);

/// Width of a pen stroke, in canvas units (pixels at 100% zoom).
const PEN_WIDTH: f32 = 3.;

/// Size of the area filled by `--strokes`, in canvas units.
const STRESS_AREA: f32 = 20_000.;

/// Pen colors offered at the top.
fn pen_colors() -> [Hsla; 4] {
    [
        rgb(0x37352f).into(),
        rgb(0x2f80ed).into(),
        rgb(0xeb5757).into(),
        rgb(0x27ae60).into(),
    ]
}

/// A finished stroke: its color, its bounds (to skip it when it is off
/// screen), and its triangles, computed once.
#[derive(Clone)]
struct Stroke {
    color: Hsla,
    min: Point<f32>,
    max: Point<f32>,
    triangles: Path<Pixels>,
}

impl Stroke {
    fn new(points: &[Point<f32>], color: Hsla) -> Option<Self> {
        let first = *points.first()?;
        let (mut min, mut max) = (first, first);
        for point in points {
            min = gpui::point(min.x.min(point.x), min.y.min(point.y));
            max = gpui::point(max.x.max(point.x), max.y.max(point.y));
        }
        let half_width = PEN_WIDTH / 2.;
        Some(Self {
            color,
            min: gpui::point(min.x - half_width, min.y - half_width),
            max: gpui::point(max.x + half_width, max.y + half_width),
            triangles: smooth_stroke(points)?,
        })
    }
}

/// Builds the triangles of a stroke through `points`, smoothed: the line
/// goes through the middle of each segment and curves around each point,
/// so a shaky hand still draws a round line.
fn smooth_stroke(points: &[Point<f32>]) -> Option<Path<Pixels>> {
    let to_pixels = |point: Point<f32>| gpui::point(px(point.x), px(point.y));
    let mut builder = PathBuilder::stroke(px(PEN_WIDTH));
    let first = *points.first()?;
    builder.move_to(to_pixels(first));
    if points.len() == 1 {
        // A dot: a tiny segment, so it shows up.
        builder.line_to(to_pixels(gpui::point(first.x + 0.5, first.y)));
    }
    for pair in points.windows(2) {
        let middle = gpui::point((pair[0].x + pair[1].x) / 2., (pair[0].y + pair[1].y) / 2.);
        builder.curve_to(to_pixels(middle), to_pixels(pair[0]));
    }
    if let Some(&last) = points.last() {
        builder.line_to(to_pixels(last));
    }
    builder.build().ok()
}

/// What part of the canvas is on screen: `offset` is the canvas point shown
/// at the top-left corner, `zoom` the scale (1 = 100%).
#[derive(Clone, Copy)]
struct Camera {
    offset: Point<f32>,
    zoom: f32,
}

impl Camera {
    /// The canvas point under a window position, `origin` being the
    /// top-left corner of the board in the window.
    fn to_canvas(self, position: Point<Pixels>, origin: Point<Pixels>) -> Point<f32> {
        gpui::point(
            self.offset.x + f32::from(position.x - origin.x) / self.zoom,
            self.offset.y + f32::from(position.y - origin.y) / self.zoom,
        )
    }

    /// Zooms by `factor`, keeping the canvas point under `position` still.
    fn zoom_around(&mut self, factor: f32, position: Point<Pixels>, origin: Point<Pixels>) {
        let anchor = self.to_canvas(position, origin);
        self.zoom = (self.zoom * factor).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        self.offset = gpui::point(
            anchor.x - f32::from(position.x - origin.x) / self.zoom,
            anchor.y - f32::from(position.y - origin.y) / self.zoom,
        );
    }
}

/// Measurements shown in the header, written while painting.
#[derive(Default)]
struct PaintStats {
    visible_strokes: Cell<usize>,
    paint_time: Cell<Duration>,
}

/// `--pan-test`: frames left to play, and the time between frames, for a
/// zoomed-in half and a zoomed-out half (every stroke on screen).
struct PanTest {
    frame_number: usize,
    last_frame: Option<Instant>,
    zoomed_in: Vec<Duration>,
    zoomed_out: Vec<Duration>,
    paint_times: Vec<Duration>,
}

const PAN_TEST_FRAMES: usize = 600;

struct Whiteboard {
    /// Shared with the paint step of the frame being drawn (no copy).
    strokes: Rc<Vec<Stroke>>,
    /// The stroke being drawn, in canvas coordinates.
    current_stroke: Option<Vec<Point<f32>>>,
    pen_color: Hsla,
    camera: Camera,
    /// Top-left corner of the board in the window, from the last frame.
    board_origin: Rc<Cell<Point<Pixels>>>,
    paint_stats: Rc<PaintStats>,
    pan_test: Option<PanTest>,
}

impl Whiteboard {
    fn new(stress_strokes: usize, pan_test: bool) -> Self {
        let started = Instant::now();
        let strokes = random_strokes(stress_strokes);
        if stress_strokes > 0 {
            let vertices: usize = strokes
                .iter()
                .map(|stroke| stroke.triangles.vertices.len())
                .sum();
            eprintln!(
                "[timing] {} strokes built in {:.0} ms ({} triangle corners, {:.0} per stroke)",
                strokes.len(),
                started.elapsed().as_secs_f64() * 1000.,
                vertices,
                vertices as f64 / strokes.len().max(1) as f64
            );
        }
        Self {
            strokes: Rc::new(strokes),
            current_stroke: None,
            pen_color: pen_colors()[0],
            camera: Camera {
                offset: gpui::point(0., 0.),
                zoom: 1.,
            },
            board_origin: Rc::default(),
            paint_stats: Rc::default(),
            pan_test: pan_test.then(|| PanTest {
                frame_number: 0,
                last_frame: None,
                zoomed_in: Vec::new(),
                zoomed_out: Vec::new(),
                paint_times: Vec::new(),
            }),
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let point = self
            .camera
            .to_canvas(event.position, self.board_origin.get());
        self.current_stroke = Some(vec![point]);
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let camera = self.camera;
        let origin = self.board_origin.get();
        let Some(points) = &mut self.current_stroke else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let point = camera.to_canvas(event.position, origin);
        // Skip points closer than half a screen pixel: they add nothing.
        let far_enough = points.last().is_none_or(|last| {
            let (dx, dy) = (point.x - last.x, point.y - last.y);
            (dx * dx + dy * dy).sqrt() * camera.zoom > 0.5
        });
        if far_enough {
            points.push(point);
            cx.notify();
        }
    }

    fn finish_stroke(&mut self, cx: &mut Context<Self>) {
        if let Some(points) = self.current_stroke.take()
            && let Some(stroke) = Stroke::new(&points, self.pen_color)
        {
            Rc::make_mut(&mut self.strokes).push(stroke);
        }
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => gpui::point(f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(lines) => gpui::point(lines.x * 40., lines.y * 40.),
        };
        if event.modifiers.platform {
            let factor = (delta.y * 0.01).exp();
            self.camera
                .zoom_around(factor, event.position, self.board_origin.get());
        } else {
            self.camera.offset = gpui::point(
                self.camera.offset.x - delta.x / self.camera.zoom,
                self.camera.offset.y - delta.y / self.camera.zoom,
            );
        }
        cx.notify();
    }

    fn on_pinch(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.camera
            .zoom_around(1. + event.delta, event.position, self.board_origin.get());
        cx.notify();
    }

    /// One frame of `--pan-test`: the first half pans at 100% zoom, the
    /// second half zooms out until every stroke is on screen.
    fn run_pan_test(&mut self, window: &mut Window) {
        let Some(test) = &mut self.pan_test else {
            return;
        };
        let now = Instant::now();
        if let Some(last_frame) = test.last_frame {
            let interval = now - last_frame;
            if test.frame_number <= PAN_TEST_FRAMES / 2 {
                test.zoomed_in.push(interval);
            } else {
                test.zoomed_out.push(interval);
            }
            test.paint_times.push(self.paint_stats.paint_time.get());
        }
        test.last_frame = Some(now);
        test.frame_number += 1;
        if test.frame_number < PAN_TEST_FRAMES / 2 {
            self.camera.zoom = 1.;
            self.camera.offset = gpui::point(
                STRESS_AREA / 2. + test.frame_number as f32 * 12.,
                STRESS_AREA / 2. + test.frame_number as f32 * 6.,
            );
        } else if test.frame_number < PAN_TEST_FRAMES {
            self.camera.zoom = 0.04;
            self.camera.offset = gpui::point(-100. + (test.frame_number % 60) as f32 * 4., -100.);
        } else {
            eprintln!(
                "[timing] pan test, zoomed in: {}",
                frame_summary(&test.zoomed_in)
            );
            eprintln!(
                "[timing] pan test, every stroke on screen: {}",
                frame_summary(&test.zoomed_out)
            );
            let worst_paint = test.paint_times.iter().max().copied().unwrap_or_default();
            let average_paint =
                test.paint_times.iter().sum::<Duration>() / test.paint_times.len().max(1) as u32;
            eprintln!(
                "[timing] stroke drawing per frame: average {:.2} ms, worst {:.2} ms",
                average_paint.as_secs_f64() * 1000.,
                worst_paint.as_secs_f64() * 1000.
            );
            self.pan_test = None;
            return;
        }
        window.request_animation_frame();
    }
}

impl Render for Whiteboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.run_pan_test(window);

        // Everything the paint step needs, copied out of `self`: painting
        // happens after `render` returns.
        let camera = self.camera;
        let board_origin = self.board_origin.clone();
        let paint_stats = self.paint_stats.clone();
        let strokes = self.strokes.clone();
        let current = self
            .current_stroke
            .as_ref()
            .and_then(|points| smooth_stroke(points))
            .map(|path| (path, self.pen_color));

        let board = canvas(
            move |bounds, _, _| bounds,
            move |bounds, _, window, _| {
                let started = Instant::now();
                board_origin.set(bounds.origin);
                let view_min = camera.to_canvas(bounds.origin, bounds.origin);
                let view_max = camera.to_canvas(bounds.bottom_right(), bounds.origin);
                let mut visible = 0;
                for stroke in strokes.iter() {
                    let on_screen = stroke.max.x >= view_min.x
                        && stroke.min.x <= view_max.x
                        && stroke.max.y >= view_min.y
                        && stroke.min.y <= view_max.y;
                    if on_screen {
                        let path = place_on_screen(stroke.triangles.clone(), camera, bounds);
                        window.paint_path(path, stroke.color);
                        visible += 1;
                    }
                }
                if let Some((path, color)) = current {
                    window.paint_path(place_on_screen(path, camera, bounds), color);
                }
                paint_stats.visible_strokes.set(visible);
                paint_stats.paint_time.set(started.elapsed());
            },
        )
        .size_full();

        let header = format!(
            "{} strokes · {} on screen · zoom {:.0}% · drawing the strokes took {:.2} ms",
            self.strokes.len(),
            self.paint_stats.visible_strokes.get(),
            self.camera.zoom * 100.,
            self.paint_stats.paint_time.get().as_secs_f64() * 1000.,
        );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xfbfbfa))
            .text_color(rgb(0x37352f))
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .pt(px(34.))
                    .pb(px(10.))
                    .border_b_1()
                    .border_color(rgb(0xe9e9e7))
                    .children(pen_colors().into_iter().enumerate().map(|(index, color)| {
                        let selected = color == self.pen_color;
                        div()
                            .id(("pen", index))
                            .size(px(20.))
                            .rounded_full()
                            .bg(color)
                            .border_2()
                            .border_color(if selected {
                                rgb(0x9b9a97)
                            } else {
                                rgb(0xfbfbfa)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |board, _, _, cx| {
                                board.pen_color = color;
                                cx.notify();
                            }))
                    }))
                    .child(
                        div()
                            .id("clear")
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0xefefed)))
                            .child("Clear")
                            .on_click(cx.listener(|board, _, _, cx| {
                                board.strokes = Rc::default();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_color(rgb(0x9b9a97))
                            .child(SharedString::from(header)),
                    ),
            )
            .child(
                div()
                    .id("board")
                    .flex_1()
                    .overflow_hidden()
                    .cursor_crosshair()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|board, _, _, cx| board.finish_stroke(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|board, _, _, cx| board.finish_stroke(cx)),
                    )
                    .on_scroll(cx.listener(Self::on_scroll))
                    .on_pinch(cx.listener(Self::on_pinch))
                    .child(board),
            )
    }
}

/// Moves and scales the triangles of a stroke from canvas coordinates to
/// the screen, without computing them again.
fn place_on_screen(mut path: Path<Pixels>, camera: Camera, board: Bounds<Pixels>) -> Path<Pixels> {
    let to_screen = |position: Point<Pixels>| {
        point(
            board.origin.x + px((f32::from(position.x) - camera.offset.x) * camera.zoom),
            board.origin.y + px((f32::from(position.y) - camera.offset.y) * camera.zoom),
        )
    };
    for vertex in &mut path.vertices {
        vertex.xy_position = to_screen(vertex.xy_position);
    }
    path.bounds = Bounds::new(
        to_screen(path.bounds.origin),
        size(
            path.bounds.size.width * camera.zoom,
            path.bounds.size.height * camera.zoom,
        ),
    );
    path
}

/// `count` random scribbles spread over a large area, the same at every
/// launch (fixed seed), to measure how the board copes with many strokes.
fn random_strokes(count: usize) -> Vec<Stroke> {
    let mut seed: u64 = 0x5eed_b0a2d;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 10_000) as f32 / 10_000.
    };
    let colors = pen_colors();
    (0..count)
        .filter_map(|_| {
            let mut position = gpui::point(random() * STRESS_AREA, random() * STRESS_AREA);
            let mut direction = random() * std::f32::consts::TAU;
            let point_count = 20 + (random() * 40.) as usize;
            let points: Vec<Point<f32>> = (0..point_count)
                .map(|_| {
                    direction += (random() - 0.5) * 0.8;
                    position = gpui::point(
                        position.x + direction.cos() * 6.,
                        position.y + direction.sin() * 6.,
                    );
                    position
                })
                .collect();
            Stroke::new(&points, colors[(random() * 4.) as usize % 4])
        })
        .collect()
}

/// A one-line summary of frame intervals (same rules as the app's `perf`
/// module): average, worst, and frames later than 1.5 screen refreshes.
fn frame_summary(intervals: &[Duration]) -> String {
    if intervals.is_empty() {
        return "no frames".to_string();
    }
    let mut milliseconds: Vec<f64> = intervals
        .iter()
        .map(|interval| interval.as_secs_f64() * 1000.)
        .collect();
    milliseconds.sort_by(f64::total_cmp);
    let refresh = milliseconds[milliseconds.len() / 2];
    let average = milliseconds.iter().sum::<f64>() / milliseconds.len() as f64;
    let worst = milliseconds.last().copied().unwrap_or_default();
    let late = milliseconds
        .iter()
        .filter(|&&ms| ms > refresh * 1.5)
        .count();
    format!(
        "{} frames at about {:.0} Hz: average {average:.1} ms, worst {worst:.1} ms, {late} late",
        milliseconds.len(),
        1000. / refresh
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut stress_strokes = 0;
    let mut pan_test = false;
    let mut start_zoom = 1.;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--zoom" => start_zoom = args.next().and_then(|n| n.parse().ok()).unwrap_or(1.),
            "--strokes" => {
                stress_strokes = args.next().and_then(|n| n.parse().ok()).unwrap_or(10_000);
            }
            "--pan-test" => pan_test = true,
            _ => {}
        }
    }
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| {
                    cx.new(|_| {
                        let mut board = Whiteboard::new(stress_strokes, pan_test);
                        board.camera.zoom = start_zoom;
                        board
                    })
                },
            )
            .expect("could not open the window");
            cx.activate(true);
        });
}
