//! The look shared by the app's menus (Figma "Menu"): a light panel with
//! an optional grey title, then groups of buttons between thin separators.
//! Each button has an icon, a label and, on the right, its shortcut.
//!
//! Only the look lives here. Each menu (the page menu for now, then the
//! block and text menus) decides which buttons it shows and what they do.
//! A menu always stays inside the window: [`at_position`] slides it back
//! in when it would overflow, keeping a small margin from the edges.

use gpui::{
    AnyElement, BoxShadow, CursorStyle, Deferred, Div, ElementId, MouseButton, Pixels, Point,
    SharedString, Stateful, anchored, deferred, div, point, prelude::*, px, svg,
};

use crate::theme;

/// A keyboard shortcut, as a menu shows it next to a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    /// No shortcut.
    None,
    /// The command key (Ctrl outside macOS) with this key: `⌘C`.
    Command(&'static str),
    /// The key that deletes: `⌫` on macOS, `Delete` elsewhere.
    Delete,
    /// A click while holding the command key: `⌘` and a hand.
    CommandClick,
    /// Any other hint: the Markdown that types a block (`#`), or a tick.
    Hint(&'static str),
}

impl Shortcut {
    /// The text shown for the shortcut, before any hand icon.
    pub(super) fn label(self) -> String {
        let command = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        match self {
            Shortcut::None => String::new(),
            Shortcut::Command(key) => format!("{command}{key}"),
            Shortcut::Delete if cfg!(target_os = "macos") => "⌫".to_string(),
            Shortcut::Delete => "Delete".to_string(),
            Shortcut::CommandClick => command.to_string(),
            Shortcut::Hint(hint) => hint.to_string(),
        }
    }
}

/// The panel of a menu. Its children are a [`title`], [`group`]s and
/// [`separator`]s.
pub(super) fn panel(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .w(px(theme::MENU_WIDTH))
        .px(px(theme::MENU_PADDING_X))
        .py(px(theme::MENU_PADDING_Y))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::MENU_SECTION_GAP))
        .bg(theme::menu_background())
        .rounded(px(theme::MENU_RADIUS))
        .shadow(vec![BoxShadow {
            color: theme::menu_shadow(),
            offset: point(px(0.), px(theme::MENU_SHADOW_OFFSET)),
            blur_radius: px(theme::MENU_SHADOW_BLUR),
            spread_radius: px(0.),
            inset: false,
        }])
        .font_family(theme::UI_FONT_FAMILY)
        .font_weight(theme::UI_MEDIUM_WEIGHT)
        .text_size(px(theme::MENU_TEXT_SIZE))
        .line_height(px(theme::MENU_LINE_HEIGHT))
        .text_color(theme::text())
}

/// Opens `menu` at `position` (in the window), above everything else.
pub(super) fn at_position(position: Point<Pixels>, menu: impl IntoElement) -> Deferred {
    deferred(
        anchored()
            .position(position)
            .snap_to_window_with_margin(px(theme::MENU_WINDOW_MARGIN))
            .child(menu),
    )
    .with_priority(1)
}

/// The grey line at the top of a menu, saying what it acts on ("Page").
pub(super) fn title(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .px(px(theme::MENU_BUTTON_PADDING_X))
        .py(px(theme::MENU_TITLE_PADDING_Y))
        .text_color(theme::menu_text_secondary())
        .child(text.into())
}

/// The search field at the top of a menu: the caller draws its text in it
/// (`TextField::render`).
pub(super) fn search_box() -> Div {
    div()
        .w_full()
        .h(px(theme::MENU_SEARCH_HEIGHT))
        .flex_none()
        .px(px(theme::MENU_SEARCH_PADDING_X))
        .flex()
        .items_center()
        .rounded(px(theme::MENU_SEARCH_RADIUS))
        .bg(theme::menu_search_background())
        .overflow_hidden()
        .font_weight(gpui::FontWeight::NORMAL)
        .text_size(px(theme::MENU_SEARCH_TEXT_SIZE))
        .line_height(px(theme::MENU_SEARCH_LINE_HEIGHT))
}

/// Buttons that belong together, between two [`separator`]s.
pub(super) fn group() -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(theme::MENU_BUTTON_GAP))
}

/// The thin line between two groups.
pub(super) fn separator() -> Div {
    let width = theme::MENU_WIDTH - 2. * (theme::MENU_PADDING_X + theme::MENU_BUTTON_PADDING_X);
    div()
        .w(px(width))
        .h(px(1.))
        .flex_none()
        .bg(theme::menu_separator())
}

/// A button the user can click: the caller adds what it does with
/// `on_click`. A press on it never reaches what is under the menu.
pub(super) fn button(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    label: &'static str,
    shortcut: Shortcut,
) -> Stateful<Div> {
    button_content(icon_path, label, shortcut)
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::hover()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button shown faded, for an action that doesn't work yet.
pub(super) fn disabled_button(
    icon_path: &'static str,
    label: &'static str,
    shortcut: Shortcut,
) -> Div {
    button_content(icon_path, label, shortcut).opacity(theme::MENU_DISABLED_OPACITY)
}

/// What every button shows: its icon and label on the left, its shortcut
/// on the right.
fn button_content(icon_path: &'static str, label: &'static str, shortcut: Shortcut) -> Div {
    div()
        .w_full()
        .h(px(theme::MENU_BUTTON_HEIGHT))
        .flex_none()
        .px(px(theme::MENU_BUTTON_PADDING_X))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::MENU_SHORTCUT_GAP))
        .rounded(px(theme::MENU_BUTTON_RADIUS))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::MENU_ICON_GAP))
                .child(icon(icon_path, theme::MENU_ICON_SIZE))
                .child(label),
        )
        .child(shortcut_element(shortcut))
}

fn shortcut_element(shortcut: Shortcut) -> AnyElement {
    if shortcut == Shortcut::None {
        return div().into_any_element();
    }
    div()
        .flex()
        .items_center()
        .text_color(theme::menu_text_secondary())
        .child(shortcut.label())
        .when(shortcut == Shortcut::CommandClick, |shortcut| {
            shortcut.child(
                icon("icons/pointer.svg", theme::MENU_SHORTCUT_ICON_SIZE)
                    .text_color(theme::menu_text_secondary()),
            )
        })
        .into_any_element()
}

fn icon(icon_path: &'static str, size: f32) -> gpui::Svg {
    svg()
        .path(icon_path)
        .size(px(size))
        .flex_none()
        .text_color(theme::text())
}

/// Height of `line_count` lines of a menu group.
pub(super) fn lines_height(line_count: usize) -> f32 {
    match line_count {
        0 => 0.,
        _ => {
            line_count as f32 * theme::MENU_BUTTON_HEIGHT
                + (line_count - 1) as f32 * theme::MENU_BUTTON_GAP
        }
    }
}

/// Keeps a panel `height` tall, wanted at `top`, inside the window: moved
/// up when it would pass the bottom, never above the top margin. A panel
/// taller than the window is cut to its height (the second value) and
/// scrolls. Menus that open beside or under another one are placed with
/// this rather than left to `anchored`, which would move them together:
/// the first menu then slid under the mouse, which hovered another line
/// and closed the second one.
pub(super) fn fit_in_window_height(
    top: Pixels,
    height: Pixels,
    window_height: Pixels,
) -> (Pixels, Option<Pixels>) {
    let margin = px(theme::MENU_WINDOW_MARGIN);
    let available = window_height - margin * 2.;
    if height > available {
        return (margin, Some(available));
    }
    (top.min(window_height - margin - height).max(margin), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn shortcuts_use_the_command_symbol_on_macos() {
        assert_eq!(Shortcut::Command("C").label(), "⌘C");
        assert_eq!(Shortcut::Delete.label(), "⌫");
        assert_eq!(Shortcut::CommandClick.label(), "⌘");
        assert_eq!(Shortcut::None.label(), "");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn shortcuts_spell_ctrl_outside_macos() {
        assert_eq!(Shortcut::Command("C").label(), "Ctrl+C");
        assert_eq!(Shortcut::Delete.label(), "Delete");
    }
}
