//! Styling text with the keyboard (ADR 0013): Cmd+B (bold), Cmd+I
//! (italic), Cmd+U (underline), Cmd+Shift+S (strikethrough) and Cmd+E
//! (inline code), Ctrl instead of Cmd outside macOS.
//!
//! - With text selected, the shortcut puts the style on the selection, or
//!   takes it off if all of it has the style already.
//! - With blocks selected, the same, on all their text.
//! - With only a cursor, the style goes on or off for what is typed next,
//!   until the cursor moves elsewhere (a "pending" style).
//!
//! The rules (what "already has the style" means, how styles follow the
//! text) are the core's: `Page::toggle_style`, `toggle_style_on_blocks`,
//! `styles_at`.

use std::ops::Range;

use atelier_core::{EditKind, TextStyle};
use gpui::Context;

use super::Editor;

impl Editor {
    /// One of the style shortcuts.
    pub(super) fn toggle_text_style(&mut self, style: TextStyle, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return;
        }
        if let Some(group) = self.selected_group() {
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| page.toggle_style_on_blocks(group, &style));
            return cx.notify();
        }
        let caret_block = self.pane.caret.block;
        if !self.page().blocks[caret_block].kind.holds_styles() {
            return;
        }
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| page.toggle_style(caret_block, selected_range, &style));
            return cx.notify();
        }
        // Only a cursor: the style changes for what is typed next.
        let has_it_now = self.active_styles().contains(&style);
        let would_have_it_anyway = self
            .page()
            .styles_at(caret_block, self.pane.caret.offset)
            .contains(&style);
        self.pane
            .pending_styles
            .retain(|(pending, _)| *pending != style);
        if !has_it_now != would_have_it_anyway {
            self.pane.pending_styles.push((style, !has_it_now));
        }
        cx.notify();
    }

    /// The styles text typed at the cursor would take now: those of the
    /// text around it, changed by the pending ones.
    pub(super) fn active_styles(&self) -> Vec<TextStyle> {
        let mut styles = self
            .page()
            .styles_at(self.pane.caret.block, self.pane.caret.offset);
        for (style, on) in &self.pane.pending_styles {
            styles.retain(|active| active != style);
            if *on {
                styles.push(style.clone());
            }
        }
        styles.sort();
        styles
    }

    /// After text was typed at `typed_range` of a block: the pending styles
    /// go on it (or off it).
    pub(super) fn apply_pending_styles(&mut self, block_index: usize, typed_range: Range<usize>) {
        if self.pane.pending_styles.is_empty() || typed_range.is_empty() {
            return;
        }
        let pending = self.pane.pending_styles.clone();
        self.edit_page(|page| {
            for (style, on) in &pending {
                page.set_style(block_index, typed_range.clone(), style, *on);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret, TextMark, TextStyle};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::editor::Editor;
    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "Title", 0),
        (BlockKind::Paragraph, "one two", 0),
        (BlockKind::Paragraph, "three", 0),
    ];

    fn marks(
        editor: &Entity<Editor>,
        block_index: usize,
        cx: &mut VisualTestContext,
    ) -> Vec<TextMark> {
        editor.read_with(cx, |editor, _| {
            editor.page().blocks[block_index].marks.clone()
        })
    }

    fn mark(range: std::ops::Range<usize>, style: TextStyle) -> TextMark {
        TextMark::new(range, style)
    }

    #[gpui::test]
    fn a_shortcut_styles_the_selected_text_then_unstyles_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-right shift-right shift-right secondary-b");
        assert_eq!(marks(&editor, 1, cx), [mark(0..3, TextStyle::Bold)]);
        cx.simulate_keystrokes("secondary-b");
        assert!(marks(&editor, 1, cx).is_empty());
    }

    #[gpui::test]
    fn each_shortcut_puts_its_own_style(cx: &mut TestAppContext) {
        let shortcuts = [
            ("secondary-b", TextStyle::Bold),
            ("secondary-i", TextStyle::Italic),
            ("secondary-u", TextStyle::Underline),
            ("secondary-shift-s", TextStyle::Strikethrough),
            ("secondary-e", TextStyle::Code),
        ];
        for (keys, style) in shortcuts {
            let (editor, cx) = open_editor(cx, PAGE, Caret::new(2, 0));
            cx.simulate_keystrokes(&format!("shift-right {keys}"));
            assert_eq!(marks(&editor, 2, cx), [mark(0..1, style.clone())], "{keys}");
        }
    }

    #[gpui::test]
    fn with_only_a_cursor_the_style_goes_on_what_is_typed_next(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-b");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.active_styles(), [TextStyle::Bold]);
        });
        cx.simulate_input("XY");
        assert_eq!(marks(&editor, 1, cx), [mark(3..5, TextStyle::Bold)]);
        // The cursor moves: nothing is pending any more.
        cx.simulate_keystrokes("right right");
        editor.read_with(cx, |editor, _| assert!(editor.active_styles().is_empty()));
    }

    #[gpui::test]
    fn inline_code_turned_on_lasts_while_typing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(2, 5));
        cx.simulate_keystrokes("secondary-e");
        cx.simulate_input("a");
        cx.simulate_input("b");
        assert_eq!(marks(&editor, 2, cx), [mark(5..7, TextStyle::Code)]);
        // Turned off again: what follows is plain.
        cx.simulate_keystrokes("secondary-e");
        cx.simulate_input("c");
        assert_eq!(marks(&editor, 2, cx), [mark(5..7, TextStyle::Code)]);
    }

    #[gpui::test]
    fn a_shortcut_on_selected_blocks_styles_all_their_text(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-down secondary-i");
        assert_eq!(marks(&editor, 1, cx), [mark(0..7, TextStyle::Italic)]);
        assert_eq!(marks(&editor, 2, cx), [mark(0..5, TextStyle::Italic)]);
    }

    #[gpui::test]
    fn the_title_takes_no_style(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        cx.simulate_keystrokes("shift-right secondary-b");
        assert!(marks(&editor, 0, cx).is_empty());
    }

    #[gpui::test]
    fn undo_takes_a_style_off_again(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-right secondary-u");
        assert_eq!(marks(&editor, 1, cx).len(), 1);
        cx.simulate_keystrokes("secondary-z");
        assert!(marks(&editor, 1, cx).is_empty());
    }
}
