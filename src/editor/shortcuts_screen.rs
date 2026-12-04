//! The list of keyboard shortcuts (ADR 0033): a window over the editor
//! with every command of the registry that has a shortcut on this system,
//! by group, as the user types them on their keyboard.
//!
//! It opens from the Settings panel ("Keyboard shortcuts") or from the
//! Cmd+K palette's commands, and closes with Escape, "Done" or a click
//! outside. It only shows the shortcuts for now: changing them comes
//! later, from the same list.

use gpui::{AnyElement, Context, CursorStyle, FontWeight, SharedString, div, prelude::*, px};

use super::Editor;
use crate::commands::{self, COMMANDS, CommandGroup};
use crate::theme;

/// One line of the list: a command's name and its shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShortcutLine {
    pub(super) name: &'static str,
    /// Its shortcuts as typed, the main one first (Cmd+S and Cmd+\ both
    /// show or hide the sidebar).
    pub(super) keys: Vec<SharedString>,
}

/// The sections of the list, in order, without the commands that have no
/// shortcut on this system, nor the empty groups.
pub(super) fn shortcut_sections(cx: &gpui::App) -> Vec<(CommandGroup, Vec<ShortcutLine>)> {
    CommandGroup::ALL
        .into_iter()
        .map(|group| {
            let lines: Vec<ShortcutLine> = COMMANDS
                .iter()
                .filter(|command| command.group == group)
                .filter_map(|command| {
                    let keys = commands::shortcut_labels((command.action)().as_ref(), cx);
                    (!keys.is_empty()).then_some(ShortcutLine {
                        name: command.name,
                        keys,
                    })
                })
                .collect();
            (group, lines)
        })
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
}

impl Editor {
    /// Opens the list of shortcuts, closing the Settings panel.
    pub(super) fn open_shortcuts_list(&mut self, cx: &mut Context<Self>) {
        self.close_settings(cx);
        self.shortcuts_list_open = true;
        cx.notify();
    }

    /// Whether a screen covers the page: the list of shortcuts or the
    /// export window (later the Settings page too). The page then takes no
    /// typing and no shortcut; Escape closes the screen.
    pub(super) fn screen_covers_the_page(&self) -> bool {
        self.shortcuts_list_open || self.export_dialog.is_some()
    }

    /// Escape on a screen covering the page: closes it.
    pub(super) fn close_covering_screen(&mut self, cx: &mut Context<Self>) {
        if !self.close_shortcuts_list(cx) {
            self.close_export_dialog(cx);
        }
    }

    /// Closes the list. Returns `false` when it wasn't open.
    pub(super) fn close_shortcuts_list(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.shortcuts_list_open {
            return false;
        }
        self.shortcuts_list_open = false;
        cx.notify();
        true
    }

    // --- Drawing ------------------------------------------------------------

    /// The list, over everything, when open.
    pub(super) fn render_shortcuts_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shortcuts_list_open {
            return None;
        }
        let layout_name = commands::layout_name(cx);
        let sections = shortcut_sections(cx);
        let section = |(group, lines): (CommandGroup, Vec<ShortcutLine>)| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pt(px(theme::SHORTCUTS_SECTION_GAP))
                        .pb(px(4.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::palette(cx).text_muted)
                        .child(group.name()),
                )
                .children(lines.into_iter().map(|line| {
                    div()
                        .h(px(theme::SHORTCUTS_LINE_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .border_b_1()
                        .border_color(theme::palette(cx).stroke)
                        .child(line.name)
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child(line.keys.join("  or  ")),
                        )
                }))
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("shortcuts-list")
                        .debug_selector(|| "shortcuts-list".to_string())
                        .occlude()
                        .w(px(theme::SHORTCUTS_LIST_WIDTH))
                        .max_h(px(theme::SHORTCUTS_LIST_MAX_HEIGHT))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .text_color(theme::palette(cx).text)
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_shortcuts_list(cx);
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child("Keyboard shortcuts"),
                        )
                        .when(!layout_name.is_empty(), |list| {
                            list.child(
                                div()
                                    .debug_selector(|| "shortcuts-layout".to_string())
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child(format!("For your keyboard: {layout_name}")),
                            )
                        })
                        .child(
                            div()
                                .id("shortcuts-list-sections")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(sections.into_iter().map(section)),
                        )
                        .child(
                            div().pt(px(12.)).flex().justify_end().child(
                                div()
                                    .id("shortcuts-list-done")
                                    .debug_selector(|| "shortcuts-list-done".to_string())
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded(px(6.))
                                    .cursor(CursorStyle::PointingHand)
                                    .bg(theme::palette(cx).hover)
                                    .child("Done")
                                    .on_click(cx.listener(|editor, _, _, cx| {
                                        editor.close_shortcuts_list(cx);
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    #[gpui::test]
    fn the_palette_opens_the_list_and_escape_closes_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("keyboard");
        cx.simulate_keystrokes("enter");
        assert!(is_drawn("shortcuts-list", cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("shortcuts-list", cx));
        editor.read_with(cx, |editor, _| assert!(!editor.shortcuts_list_open));
    }

    #[gpui::test]
    fn settings_opens_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        click("settings-shortcuts", cx);
        assert!(is_drawn("shortcuts-list", cx));
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn the_page_takes_no_typing_and_no_shortcut_under_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 4));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        cx.run_until_parked();
        cx.simulate_input("abc");
        cx.simulate_keystrokes("backspace enter secondary-alt-1 secondary-v tab");
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks.len(), 2);
            assert_eq!(blocks[1].text, "text");
            assert_eq!(blocks[1].kind, BlockKind::Paragraph);
            assert_eq!(blocks[1].depth, 0);
            assert!(editor.shortcuts_list_open, "still open");
        });
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("shortcuts-list", cx));
        cx.simulate_input("!");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "text!", "typing works again");
        });
    }

    #[gpui::test]
    fn done_closes_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        click("shortcuts-list-done", cx);
        assert!(!is_drawn("shortcuts-list", cx));
    }

    #[gpui::test]
    fn the_list_shows_the_shortcuts_typed_on_the_keyboard(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let layout = commands::french_azerty(cx.platform_info().os);
            commands::bind_keys_for(&layout, cx);
            let sections = shortcut_sections(cx);
            let blocks = &sections
                .iter()
                .find(|(group, _)| *group == CommandGroup::Blocks)
                .unwrap()
                .1;
            let menu = blocks
                .iter()
                .find(|line| line.name == "Open the block menu")
                .unwrap();
            let expected = if cx.platform_info().os == gpui::OperatingSystem::Mac {
                "⌘:"
            } else {
                "Ctrl+:"
            };
            assert_eq!(menu.keys, [expected]);
            let app = &sections.last().unwrap().1;
            let sidebar = app
                .iter()
                .find(|line| line.name == "Show or hide the sidebar")
                .unwrap();
            assert_eq!(sidebar.keys.len(), 2, "both of its shortcuts");
            assert!(
                app.iter().all(|line| line.name != "Keyboard shortcuts"),
                "a command without a shortcut isn't listed"
            );
        });
    }
}
