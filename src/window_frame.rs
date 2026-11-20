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

use gpui::{
    AnyElement, App, Bounds, Corners, CursorStyle, Decorations, Div, HitboxBehavior, MouseButton,
    Pixels, Point, ResizeEdge, Size, Stateful, Tiling, Window, WindowDecorations, canvas, div,
    point, prelude::*, px, transparent_black,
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
pub fn frame(content: impl IntoElement, window: &mut Window) -> AnyElement {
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
        .border_color(theme::window_border())
        .when(!tiling.top, |window_box| window_box.border_t_1())
        .when(!tiling.bottom, |window_box| window_box.border_b_1())
        .when(!tiling.left, |window_box| window_box.border_l_1())
        .when(!tiling.right, |window_box| window_box.border_r_1())
        .when(!tiling.is_tiled(), |window_box| {
            window_box.shadow(vec![
                gpui::BoxShadow::new(px(0.), px(2.), theme::window_shadow())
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
/// plain click or a double-click still reaches the window.
pub fn drag_area(id: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let area = div().id(id);
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return area;
    }
    // Whether the left button went down on this area and the mouse hasn't
    // moved yet. Kept from one frame to the next by GPUI.
    let pressed = window.use_keyed_state(id, cx, |_, _| false);
    let can_maximize = window.window_controls().maximize && window.is_resizable();
    area.on_mouse_down(MouseButton::Left, {
        let pressed = pressed.clone();
        move |_, _, cx| pressed.write(cx, true)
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
        if can_maximize && event.click_count() == 2 {
            window.zoom_window();
        }
    })
    .on_mouse_down(MouseButton::Right, |event, window, _| {
        window.show_window_menu(event.position);
    })
}

/// The minimize, maximize (or restore) and close buttons, for the right end
/// of a title bar. `None` when the system draws the frame.
pub fn window_buttons(window: &Window) -> Option<AnyElement> {
    if !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return None;
    }
    let controls = window.window_controls();
    let is_maximized = window.is_maximized();

    // The symbols are drawn with boxes rather than text, so they look the
    // same whatever the font.
    let minimize_symbol = div().w(px(9.)).h(px(1.5)).mt(px(6.)).bg(theme::text());
    let maximize_symbol = div()
        .size(px(if is_maximized { 7. } else { 9. }))
        .border(px(1.5))
        .border_color(theme::text())
        .rounded(px(1.5));
    let close_symbol = div()
        .text_size(px(17.))
        .line_height(px(16.))
        .text_color(theme::text())
        .child("×");

    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .pl(px(8.))
            .when(controls.minimize, |buttons| {
                buttons.child(
                    window_button("window-minimize", minimize_symbol)
                        .on_click(|_, window, _| window.minimize_window()),
                )
            })
            .when(controls.maximize && window.is_resizable(), |buttons| {
                buttons.child(
                    window_button("window-maximize", maximize_symbol)
                        .on_click(|_, window, _| window.zoom_window()),
                )
            })
            .child(
                window_button("window-close", close_symbol)
                    .on_click(|_, window, _| window.remove_window()),
            )
            .into_any_element(),
    )
}

/// One round window button, like GNOME's.
fn window_button(id: &'static str, symbol: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(theme::WINDOW_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::window_button())
        .hover(|style| style.bg(theme::window_button_hover()))
        .cursor(CursorStyle::Arrow)
        // The press must not reach a drag area behind the button.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(symbol)
}

/// A title bar for the small windows (recovery phrase, messages): an
/// invisible strip across the top of the window that moves it, with the
/// window buttons at its right end. Their content leaves room for it at the
/// top. `None` when the system draws the frame.
pub fn title_strip(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let buttons = window_buttons(window)?;
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(theme::TOP_BAR_HEIGHT))
            .flex()
            .items_center()
            .pr(px(10.))
            .child(drag_area("title-strip", window, cx).flex_1().h_full())
            .child(buttons)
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
