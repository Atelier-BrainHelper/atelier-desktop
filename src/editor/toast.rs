//! The toast: a short message at the bottom of the window saying what was
//! just done (a property duplicated or sorted, an undo), sometimes with a
//! button to go on from there. It leaves by itself after
//! [`TOAST_DURATION`]; a new one replaces it.
//!
//! Errors and refusals go to the notice bar instead (see `notice`), which
//! stays until it is closed.

use std::time::Duration;

use atelier_core::{PropertyId, ViewsOwner};
use gpui::{
    AnyElement, Context, CursorStyle, SharedString, Task, anchored, deferred, div, prelude::*, px,
};

use super::Editor;
use crate::theme;

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(5);

/// The toast on screen.
pub(super) struct Toast {
    pub(super) message: SharedString,
    /// The property its "Edit property" button opens, if it has the button.
    property: Option<(ViewsOwner, PropertyId)>,
    /// Removes the toast when its time is up. Dropped with the toast, so a
    /// replaced one never removes the next.
    _expiry: Task<()>,
}

impl Editor {
    /// Shows `message`, with an "Edit property" button when `property` is
    /// given.
    pub(super) fn show_toast(
        &mut self,
        message: impl Into<SharedString>,
        property: Option<(ViewsOwner, PropertyId)>,
        cx: &mut Context<Self>,
    ) {
        let expiry = cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(TOAST_DURATION).await;
            editor
                .update(cx, |editor, cx| {
                    editor.toast = None;
                    cx.notify();
                })
                .ok();
        });
        self.toast = Some(Toast {
            message: message.into(),
            property,
            _expiry: expiry,
        });
        cx.notify();
    }

    /// "Edit property": opens the property's menu under the view settings
    /// button, which every layout has.
    fn open_toast_property(&mut self, cx: &mut Context<Self>) {
        let Some((owner, property)) = self.toast.take().and_then(|toast| toast.property) else {
            return;
        };
        self.open_property_menu(owner, property, cx);
        if let Some(menu) = &mut self.property_menu {
            menu.opened_from_view_menu = true;
            menu.moved_under_view_settings = true;
        }
        cx.notify();
    }

    /// The toast, at the bottom of the window, over the menus.
    pub(super) fn render_toast(
        &self,
        window_size: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let button = toast.property.map(|_| {
            div()
                .id("toast-action")
                .debug_selector(|| "toast-action".to_string())
                .px(px(theme::MENU_BUTTON_PADDING_X))
                .rounded(px(theme::MENU_BUTTON_RADIUS))
                .cursor(CursorStyle::PointingHand)
                .text_color(theme::palette(cx).accent)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child("Edit property")
                .on_click(cx.listener(|editor, _, _, cx| editor.open_toast_property(cx)))
        });
        let card = div()
            .id("toast")
            .debug_selector(|| "toast".to_string())
            .occlude()
            .flex()
            .items_center()
            .gap(px(theme::TOAST_GAP))
            .px(px(theme::TOAST_PADDING_X))
            .py(px(theme::TOAST_PADDING_Y))
            .rounded(px(theme::MENU_RADIUS))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .font_family(theme::UI_FONT_FAMILY)
            .text_size(px(theme::MENU_TEXT_SIZE))
            .text_color(theme::palette(cx).text)
            .child(toast.message.clone())
            .children(button);
        let row = div()
            .w(window_size.width)
            .flex()
            .justify_center()
            .child(card);
        Some(
            deferred(
                anchored()
                    .position(gpui::point(
                        px(0.),
                        window_size.height - px(theme::TOAST_FROM_BOTTOM),
                    ))
                    .child(row),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
