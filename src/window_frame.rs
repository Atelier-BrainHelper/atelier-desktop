//! The window's frame on Linux: shadow, border, rounded corners, edges that
//! resize the window, and the minimize, maximize and close buttons.
//!
//! macOS and Windows always draw these around our content. On Linux it
//! depends on the desktop: KDE can draw them (server-side decorations), but
//! GNOME never does for Wayland apps, which then show up as a bare
//! rectangle that can't be moved, resized or closed. So on Linux we always
//! ask to draw them ourselves (client-side decorations), for the same look
//! on every desktop, as Zed does. When the window system draws them anyway
//! (X11 without a compositor, for example), `Window::window_decorations`
//! says `Server` and this module adds nothing.
//!
//! Every window's root view calls [`frame`] around its content, and
//! [`corner_radii`] to round its own backgrounds. The editor puts
//! [`drag_area`] and [`window_buttons`] in its top bar; the small windows
//! use [`title_strip`], which holds both.
//!
//! The buttons go to the left or the right end of the title bar, as chosen
//! in the Settings panel ([`WindowButtonsSide`], left by default), or
//! where the desktop puts them.

use gpui::{
    AnyElement, App, Bounds, Corners, CursorStyle, Decorations, Div, Global, HitboxBehavior,
    MouseButton, PathBuilder, Pixels, Point, ResizeEdge, Size, Stateful, Tiling, Window,
    WindowButton, WindowButtonLayout, WindowDecorations, canvas, div, point, prelude::*, px,
    transparent_black,
};

use crate::theme;

/// The decorations to ask for when opening a window (`WindowOptions`): drawn
/// by the app on Linux, by the system elsewhere.
pub fn requested_decorations() -> Option<WindowDecorations> {
    if cfg!(target_os = "linux") {
        Some(WindowDecorations::Client)
    } else {
        None
    }
}

/// The rounding of each corner of the window. Zero when the system draws
/// the frame, and on the sides stuck to a screen edge (a maximized window,
/// or one tiled to half of the screen), which stay square.
///
/// Our content can't be clipped to rounded corners, so each background
/// drawn in a corner of the window (the page, the sidebar, a veil over the
/// whole window) must be rounded with these radii itself.
pub fn corner_radii(window: &Window) -> Corners<Pixels> {
    match window.window_decorations() {
        Decorations::Server => Corners::default(),
        Decorations::Client { tiling } => {
            let radius = |rounded: bool| {
                if rounded {
                    px(theme::WINDOW_CORNER_RADIUS)
                } else {
                    px(0.)
                }
            };
            Corners {
                top_left: radius(!tiling.top && !tiling.left),
                top_right: radius(!tiling.top && !tiling.right),
                bottom_left: radius(!tiling.bottom && !tiling.left),
                bottom_right: radius(!tiling.bottom && !tiling.right),
            }
        }
    }
}

/// Rounds the corners of `element` like the window's (see [`corner_radii`]).
pub fn round_like_window<E: Styled>(element: E, corners: Corners<Pixels>) -> E {
    element
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
}

/// Wraps the whole content of a window in its frame, when the app draws it:
/// a transparent margin holding the shadow (the window system counts it as
/// outside the window), a thin border, and resizing from the edges.
pub fn frame(content: impl IntoElement, window: &mut Window, cx: &gpui::App) -> AnyElement {
    let tiling = match window.window_decorations() {
        Decorations::Server => {
            window.set_client_inset(px(0.));
            window.set_client_corner_radii(Corners::default());
            return content.into_any_element();
        }
        Decorations::Client { tiling } => tiling,
    };
    let corners = corner_radii(window);
    let shadow_size = px(theme::WINDOW_SHADOW_SIZE);
    // Tell the window system where the real window starts, so it snaps,
    // tiles and places the window by its visible edges, not its shadow.
    window.set_client_inset(shadow_size);
    window.set_client_corner_radii(corners);
    let is_resizable = window.is_resizable();

    let window_box = div()
        .size_full()
        .cursor(CursorStyle::Arrow)
        .border_color(theme::palette(cx).stroke)
        .when(!tiling.top, |window_box| window_box.border_t_1())
        .when(!tiling.bottom, |window_box| window_box.border_b_1())
        .when(!tiling.left, |window_box| window_box.border_l_1())
        .when(!tiling.right, |window_box| window_box.border_r_1())
        .when(!tiling.is_tiled(), |window_box| {
            window_box.shadow(vec![
                gpui::BoxShadow::new(px(0.), px(2.), theme::palette(cx).shadow)
                    .blur_radius(shadow_size / 1.5),
            ])
        })
        // The resize cursor only shows over the margin, not the content.
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .child(content);

    round_like_window(div(), corners)
        .id("window-frame")
        .size_full()
        .bg(transparent_black())
        .when(!tiling.top, |margin| margin.pt(shadow_size))
        .when(!tiling.bottom, |margin| margin.pb(shadow_size))
        .when(!tiling.left, |margin| margin.pl(shadow_size))
        .when(!tiling.right, |margin| margin.pr(shadow_size))
        .when(is_resizable, |margin| {
            margin
                // Redraw as the mouse moves over the margin, so the cursor
                // follows the edge or corner under it.
                .on_mouse_move(|_, window, _| window.refresh())
                .on_mouse_down(MouseButton::Left, move |event, window, _| {
                    let window_size = window.window_bounds().get_bounds().size;
                    if let Some(edge) = resize_edge(event.position, window_size, tiling) {
                        window.start_window_resize(edge);
                    }
                })
        })
        .child(round_like_window(window_box, corners))
        .when(is_resizable, |margin| {
            margin.child(resize_cursor_layer(tiling))
        })
        .into_any_element()
}

/// An invisible layer over the whole window that shows the resize cursor
/// matching the edge or corner under the mouse.
fn resize_cursor_layer(tiling: Tiling) -> impl IntoElement {
    canvas(
        |_, window, _| {
            let whole_window = Bounds::new(
                point(px(0.), px(0.)),
                window.window_bounds().get_bounds().size,
            );
            window.insert_hitbox(whole_window, HitboxBehavior::Normal)
        },
        move |_, hitbox, window, _| {
            let window_size = window.window_bounds().get_bounds().size;
            let Some(edge) = resize_edge(window.mouse_position(), window_size, tiling) else {
                return;
            };
            let cursor = match edge {
                ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
            };
            window.set_cursor_style(cursor, &hitbox);
        },
    )
    .absolute()
    .size_full()
}

/// The edge or corner of the window that the mouse at `position` would
/// resize, if it is over the shadow margin. Corners are a bit larger than
/// the margin so they are easy to grab. Sides stuck to a screen edge
/// (see [`Tiling`]) can't be resized.
fn resize_edge(
    position: Point<Pixels>,
    window_size: Size<Pixels>,
    tiling: Tiling,
) -> Option<ResizeEdge> {
    let margin = px(theme::WINDOW_SHADOW_SIZE);
    let corner = margin * 1.5;
    let near_top = !tiling.top && position.y < corner;
    let near_bottom = !tiling.bottom && position.y > window_size.height - corner;
    let near_left = !tiling.left && position.x < corner;
    let near_right = !tiling.right && position.x > window_size.width - corner;

    let edge = match (near_top, near_bottom, near_left, near_right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        _ if !tiling.top && position.y < margin => ResizeEdge::Top,
        _ if !tiling.bottom && position.y > window_size.height - margin => ResizeEdge::Bottom,
        _ if !tiling.left && position.x < margin => ResizeEdge::Left,
        _ if !tiling.right && position.x > window_size.width - margin => ResizeEdge::Right,
        _ => return None,
    };
    Some(edge)
}

/// An empty area that moves the window when dragged, maximizes or restores
/// it on double-click, and opens the system's window menu on right-click,
/// like a title bar. Does nothing when the system draws the frame (it has
/// its own title bar).
///
/// The move only starts once the mouse moves with the button down, so a
/// plain click or a double-click still reaches the window. A press here
/// stops at the area: what lies behind it (a board, the page) never hears
/// it. Buttons and links placed on top of an area must stop their own
/// presses, or pressing them would also move the window.
pub fn drag_area(id: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let area = div().id(id);
    // macOS leaves the dragging to the app too (`app_owns_titlebar_drag`),
    // so that a press on a tab doesn't move the window.
    if !cfg!(target_os = "macos")
        && !matches!(window.window_decorations(), Decorations::Client { .. })
    {
        return area;
    }
    // Whether the left button went down on this area and the mouse hasn't
    // moved yet. Kept from one frame to the next by GPUI.
    let pressed = window.use_keyed_state(id, cx, |_, _| false);
    let can_maximize = window.window_controls().maximize && window.is_resizable();
    area.on_mouse_down(MouseButton::Left, {
        let pressed = pressed.clone();
        move |_, _, cx| {
            pressed.write(cx, true);
            cx.stop_propagation();
        }
    })
    .on_mouse_up(MouseButton::Left, {
        let pressed = pressed.clone();
        move |_, _, cx| pressed.write(cx, false)
    })
    .on_mouse_move(move |_, window, cx| {
        if *pressed.read(cx) {
            pressed.write(cx, false);
            window.start_window_move();
        }
    })
    .on_click(move |event, window, _| {
        if event.click_count() != 2 {
            return;
        }
        if cfg!(target_os = "macos") {
            // What the system's settings say a double click does.
            window.titlebar_double_click();
        } else if can_maximize {
            window.zoom_window();
        }
    })
    .on_mouse_down(MouseButton::Right, |event, window, _| {
        window.show_window_menu(event.position);
    })
}

/// Which end of the title bar holds the minimize, maximize and close
/// buttons, on Linux. A preference of the device (see the `preferences`
/// module), chosen in the Settings panel, and kept for the whole app as a
/// GPUI global so that every window draws its buttons the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowButtonsSide {
    /// Where the desktop puts them, in its order (GNOME's `button-layout`
    /// setting, which other desktops share through the XDG portal).
    System,
    /// On the left: close, maximize, minimize.
    #[default]
    Left,
    /// On the right: maximize, minimize, close.
    Right,
}

impl Global for WindowButtonsSide {}

impl WindowButtonsSide {
    /// Every choice, in the order of the Settings panel.
    pub const ALL: [Self; 3] = [Self::System, Self::Left, Self::Right];

    /// The name shown in the Settings panel.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// The word saved in the preferences file. Never change one: a saved
    /// choice would be forgotten.
    pub fn storage_key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// The choice saved as `key`, `None` for a word it doesn't know.
    pub fn from_storage_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|side| side.storage_key() == key)
    }

    /// The app's current choice (the default until one is set).
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }
}

/// One end of a title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleBarEnd {
    Left,
    Right,
}

/// The buttons at `end` of the title bar, in their order from left to
/// right, for the choice `side`. `system_layout` is the desktop's layout,
/// `None` when it gives none: the buttons then go on the right. A desktop
/// layout without a single button is ignored too, or the window couldn't
/// be closed.
fn buttons_at(
    end: TitleBarEnd,
    side: WindowButtonsSide,
    system_layout: Option<WindowButtonLayout>,
) -> Vec<WindowButton> {
    match side {
        WindowButtonsSide::System => {
            let Some(layout) = system_layout
                .filter(|layout| layout.left.iter().chain(&layout.right).any(Option::is_some))
            else {
                return buttons_at(end, WindowButtonsSide::Right, None);
            };
            let buttons = match end {
                TitleBarEnd::Left => layout.left,
                TitleBarEnd::Right => layout.right,
            };
            buttons.into_iter().flatten().collect()
        }
        WindowButtonsSide::Left if end == TitleBarEnd::Left => vec![
            WindowButton::Close,
            WindowButton::Maximize,
            WindowButton::Minimize,
        ],
        WindowButtonsSide::Right if end == TitleBarEnd::Right => vec![
            WindowButton::Maximize,
            WindowButton::Minimize,
            WindowButton::Close,
        ],
        WindowButtonsSide::Left | WindowButtonsSide::Right => Vec::new(),
    }
}

/// Redraws the window when the desktop's button layout changes, so that the
/// "System" choice follows it at once. Called once per window, as it opens.
pub fn follow_system_button_layout(window: &Window) {
    window
        .observe_button_layout_changed(|window, _| window.refresh())
        .detach();
}

/// The window buttons that go at `end` of a title bar (minimize, maximize
/// or restore, close; see [`WindowButtonsSide`]). `None` when there are
/// none there, or when the system draws the frame.
pub fn window_buttons(end: TitleBarEnd, window: &Window, cx: &App) -> Option<AnyElement> {
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return None;
    }
    let controls = window.window_controls();
    let can_maximize = controls.maximize && window.is_resizable();
    let is_maximized = window.is_maximized();

    let buttons: Vec<AnyElement> =
        buttons_at(end, WindowButtonsSide::current(cx), cx.button_layout())
            .into_iter()
            .filter(|button| match button {
                WindowButton::Minimize => controls.minimize,
                WindowButton::Maximize => can_maximize,
                WindowButton::Close => true,
            })
            .map(|button| render_window_button(button, is_maximized, cx))
            .collect();
    if buttons.is_empty() {
        return None;
    }

    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            // A little room between the buttons and the rest of the bar.
            .map(|row| match end {
                TitleBarEnd::Left => row.pr(px(8.)),
                TitleBarEnd::Right => row.pl(px(8.)),
            })
            .children(buttons)
            .into_any_element(),
    )
}

/// One window button with its symbol and its action. The symbols are drawn
/// with boxes and lines rather than text, so they sit in the middle of the
/// button whatever the font.
fn render_window_button(button: WindowButton, is_maximized: bool, cx: &gpui::App) -> AnyElement {
    let symbol_size = theme::WINDOW_BUTTON_SYMBOL_SIZE;
    let stroke = px(theme::WINDOW_BUTTON_SYMBOL_STROKE);
    match button {
        WindowButton::Minimize => window_button(
            "window-minimize",
            div()
                .w(px(symbol_size))
                .h(stroke)
                .mt(px(6.))
                .bg(theme::palette(cx).text),
            cx,
        )
        .on_click(|_, window, _| window.minimize_window())
        .into_any_element(),
        WindowButton::Maximize => window_button(
            "window-maximize",
            div()
                .size(px(if is_maximized {
                    symbol_size - 2.
                } else {
                    symbol_size
                }))
                .border(stroke)
                .border_color(theme::palette(cx).text)
                .rounded(stroke),
            cx,
        )
        .on_click(|_, window, _| window.zoom_window())
        .into_any_element(),
        WindowButton::Close => window_button("window-close", close_cross(), cx)
            .on_click(|_, window, _| window.remove_window())
            .into_any_element(),
    }
}

/// The close button's cross: its two diagonals, drawn as lines over a
/// square box that the button centres like its other symbols.
fn close_cross() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |symbol_box, _, window, cx| {
            for (start, end) in close_cross_strokes(symbol_box) {
                let mut line = PathBuilder::stroke(px(theme::WINDOW_BUTTON_SYMBOL_STROKE));
                line.move_to(start);
                line.line_to(end);
                // Building a two-point line can't fail; if it ever did, the
                // button would only lose its symbol, not its action.
                if let Ok(path) = line.build() {
                    window.paint_path(path, theme::palette(cx).text);
                }
            }
        },
    )
    .size(px(theme::WINDOW_BUTTON_SYMBOL_SIZE))
}

/// The two lines of the close cross inside `symbol_box`, each as its start
/// and end: from corner to opposite corner, so they cross at its centre.
fn close_cross_strokes(symbol_box: Bounds<Pixels>) -> [(Point<Pixels>, Point<Pixels>); 2] {
    [
        (symbol_box.origin, symbol_box.bottom_right()),
        (symbol_box.top_right(), symbol_box.bottom_left()),
    ]
}

/// One round window button, like GNOME's.
fn window_button(id: &'static str, symbol: impl IntoElement, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(theme::WINDOW_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::palette(cx).selected_row)
        .hover(|style| style.bg(theme::palette(cx).window_button_hover()))
        .cursor(CursorStyle::Arrow)
        // The press must not reach a drag area behind the button.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(symbol)
}

/// A title bar for the small windows (recovery phrase, messages): an
/// invisible strip across the top of the window that moves it, with the
/// window buttons at one of its ends. Their content leaves room for it at
/// the top. `None` when the system draws the frame.
pub fn title_strip(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return None;
    }
    let left_buttons = window_buttons(TitleBarEnd::Left, window, cx);
    let right_buttons = window_buttons(TitleBarEnd::Right, window, cx);
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(theme::TOP_BAR_HEIGHT))
            .flex()
            .items_center()
            .px(px(10.))
            .children(left_buttons)
            .child(drag_area("title-strip", window, cx).flex_1().h_full())
            .children(right_buttons)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size<Pixels> = Size {
        width: px(800.),
        height: px(600.),
    };

    fn edge_at(x: f32, y: f32, tiling: Tiling) -> Option<ResizeEdge> {
        resize_edge(point(px(x), px(y)), WINDOW, tiling)
    }

    #[test]
    fn the_shadow_margin_resizes_from_the_nearest_edge_or_corner() {
        let free = Tiling::default();
        assert_eq!(edge_at(400., 2., free), Some(ResizeEdge::Top));
        assert_eq!(edge_at(400., 598., free), Some(ResizeEdge::Bottom));
        assert_eq!(edge_at(2., 300., free), Some(ResizeEdge::Left));
        assert_eq!(edge_at(798., 300., free), Some(ResizeEdge::Right));
        assert_eq!(edge_at(2., 2., free), Some(ResizeEdge::TopLeft));
        assert_eq!(edge_at(798., 598., free), Some(ResizeEdge::BottomRight));
    }

    use WindowButton::{Close, Maximize, Minimize};

    /// A desktop layout: the buttons on its left, then on its right.
    fn desktop_layout(left: &[WindowButton], right: &[WindowButton]) -> WindowButtonLayout {
        let side = |buttons: &[WindowButton]| {
            let mut slots = [None; gpui::MAX_BUTTONS_PER_SIDE];
            for (slot, button) in slots.iter_mut().zip(buttons) {
                *slot = Some(*button);
            }
            slots
        };
        WindowButtonLayout {
            left: side(left),
            right: side(right),
        }
    }

    fn buttons(
        end: TitleBarEnd,
        side: WindowButtonsSide,
        desktop: WindowButtonLayout,
    ) -> Vec<WindowButton> {
        buttons_at(end, side, Some(desktop))
    }

    #[test]
    fn left_puts_close_then_maximize_then_minimize_whatever_the_desktop_says() {
        let desktop = desktop_layout(&[], &[Minimize, Maximize, Close]);
        assert_eq!(
            buttons(TitleBarEnd::Left, WindowButtonsSide::Left, desktop),
            [Close, Maximize, Minimize]
        );
        assert!(buttons(TitleBarEnd::Right, WindowButtonsSide::Left, desktop).is_empty());
    }

    #[test]
    fn right_puts_maximize_then_minimize_then_close_whatever_the_desktop_says() {
        let desktop = desktop_layout(&[Close, Minimize, Maximize], &[]);
        assert_eq!(
            buttons(TitleBarEnd::Right, WindowButtonsSide::Right, desktop),
            [Maximize, Minimize, Close]
        );
        assert!(buttons(TitleBarEnd::Left, WindowButtonsSide::Right, desktop).is_empty());
    }

    #[test]
    fn system_follows_the_desktop_sides_and_order() {
        let desktop = desktop_layout(&[Close, Maximize, Minimize], &[]);
        assert_eq!(
            buttons(TitleBarEnd::Left, WindowButtonsSide::System, desktop),
            [Close, Maximize, Minimize]
        );
        assert!(buttons(TitleBarEnd::Right, WindowButtonsSide::System, desktop).is_empty());

        let split = desktop_layout(&[Close], &[Minimize]);
        assert_eq!(
            buttons(TitleBarEnd::Left, WindowButtonsSide::System, split),
            [Close]
        );
        assert_eq!(
            buttons(TitleBarEnd::Right, WindowButtonsSide::System, split),
            [Minimize]
        );
    }

    #[test]
    fn system_without_a_desktop_layout_puts_the_buttons_on_the_right() {
        for missing_layout in [None, Some(desktop_layout(&[], &[]))] {
            assert_eq!(
                buttons_at(
                    TitleBarEnd::Right,
                    WindowButtonsSide::System,
                    missing_layout
                ),
                [Maximize, Minimize, Close]
            );
            assert!(
                buttons_at(TitleBarEnd::Left, WindowButtonsSide::System, missing_layout).is_empty()
            );
        }
    }

    #[test]
    fn every_window_buttons_side_survives_its_storage_key() {
        for side in WindowButtonsSide::ALL {
            assert_eq!(
                WindowButtonsSide::from_storage_key(side.storage_key()),
                Some(side)
            );
        }
        assert_eq!(WindowButtonsSide::from_storage_key("middle"), None);
    }

    #[test]
    fn the_close_cross_is_centred_in_its_box() {
        let symbol_box = Bounds::new(point(px(100.), px(50.)), Size::new(px(9.), px(9.)));
        let centre = symbol_box.center();
        for (start, end) in close_cross_strokes(symbol_box) {
            assert_eq!((start + end) / 2., centre);
        }
        // The two strokes are the two diagonals, corner to corner.
        let [first, second] = close_cross_strokes(symbol_box);
        assert_eq!(first, (symbol_box.origin, symbol_box.bottom_right()));
        assert_eq!(second, (symbol_box.top_right(), symbol_box.bottom_left()));
    }

    #[test]
    fn the_content_of_the_window_resizes_nothing() {
        assert_eq!(edge_at(400., 300., Tiling::default()), None);
    }

    #[test]
    fn sides_stuck_to_the_screen_edge_cannot_be_resized() {
        let maximized = Tiling::tiled();
        assert_eq!(edge_at(400., 2., maximized), None);
        assert_eq!(edge_at(2., 2., maximized), None);

        let left_half = Tiling {
            top: true,
            bottom: true,
            left: true,
            right: false,
        };
        assert_eq!(edge_at(2., 300., left_half), None);
        assert_eq!(edge_at(798., 300., left_half), Some(ResizeEdge::Right));
    }
}
