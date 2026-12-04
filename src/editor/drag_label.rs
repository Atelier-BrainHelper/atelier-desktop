//! The label that follows the pointer while something is dragged: a page
//! in the sidebar or a document on its way to it, rows of a table, a
//! board's card. They all look the same, so the user reads them as one
//! gesture.

use gpui::{AnyElement, Pixels, Point, anchored, deferred, div, point, prelude::*, px};

use crate::theme;

/// Where the label sits, from the pointer: below and to the right, so the
/// pointer doesn't hide its start.
const OFFSET_FROM_POINTER: f32 = 12.;

/// A label showing `text` (cut with "…" when too long), after `icon` when
/// there is one, near `pointer`. It is drawn above everything else and
/// stays inside the window.
pub(super) fn drag_label(
    icon: Option<AnyElement>,
    text: String,
    pointer: Point<Pixels>,
    cx: &gpui::App,
) -> AnyElement {
    let offset = px(OFFSET_FROM_POINTER);
    deferred(
        anchored()
            .position(pointer + point(offset, offset))
            .snap_to_window_with_margin(px(8.))
            .child(
                div()
                    .debug_selector(|| "drag-label".to_string())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .max_w(px(theme::SIDEBAR_DRAG_LABEL_WIDTH))
                    .h(px(theme::SIDEBAR_ROW_HEIGHT))
                    .px(px(10.))
                    .rounded(px(6.))
                    .bg(theme::palette(cx).surface)
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                    .opacity(0.92)
                    .text_size(px(14.))
                    .text_color(theme::palette(cx).text)
                    .children(icon)
                    .child(div().truncate().child(text)),
            ),
    )
    .with_priority(2)
    .into_any_element()
}
