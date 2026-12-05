//! The edges of inline code (Cmd+E): at its start or its end, the cursor
//! is either **inside** the code (typing adds code) or **outside** (typing
//! adds plain text).
//!
//! - Left and Right first cross the edge without moving: at the end of
//!   `code`, Right goes from inside to outside, Left from outside to inside.
//!   The next press moves the cursor as usual.
//! - Arriving at an edge from inside the code (Right to its end, Left to
//!   its start) keeps the cursor inside, so coming back to code resumes it.
//!   Arriving from outside, or by a click, puts it outside.
//! - The cursor shows the side: inside, it takes the code's look (see
//!   `caret_motion`).
//!
//! "Inside" at an edge is a pending style (see `text_styles`): typed text
//! takes inline code, which the core never continues on its own
//! (`TextStyle::continues_when_typing`).

use atelier_core::TextStyle;
use gpui::Context;

use super::Editor;

/// Which edge of inline code the cursor is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CodeEdge {
    /// Right before the code's first character.
    Start,
    /// Right after its last character.
    End,
}

impl Editor {
    /// The edge of inline code the cursor is at, if any.
    fn code_edge_at_caret(&self) -> Option<CodeEdge> {
        let offset = self.pane.caret.offset;
        let marks = &self.page().blocks[self.pane.caret.block].marks;
        let code_marks = marks.iter().filter(|mark| mark.style == TextStyle::Code);
        let mut edge = None;
        for mark in code_marks {
            if mark.range.end == offset {
                edge = Some(CodeEdge::End);
            } else if mark.range.start == offset {
                edge = Some(CodeEdge::Start);
            }
        }
        edge
    }

    /// Whether typing now adds inline code: inside a piece of code, or at
    /// its edge on the inside.
    pub(super) fn caret_is_in_code(&self) -> bool {
        self.selected_range().is_empty() && self.active_styles().contains(&TextStyle::Code)
    }

    /// Puts the cursor inside or outside the code at its edge, without
    /// moving it.
    fn set_code_side(&mut self, inside: bool) {
        self.pane
            .pending_styles
            .retain(|(style, _)| *style != TextStyle::Code);
        // Outside is what the core does at an edge: only inside needs a
        // pending style.
        if inside {
            self.pane.pending_styles.push((TextStyle::Code, true));
        }
    }

    /// Left or Right at an edge of inline code: crosses it (inside ↔
    /// outside) without moving. Returns `false` when there is no edge to
    /// cross: the cursor then moves as usual.
    pub(super) fn cross_code_edge(&mut self, moving_right: bool, cx: &mut Context<Self>) -> bool {
        if !self.selected_range().is_empty() || self.pane.block_selection.is_some() {
            return false;
        }
        let Some(edge) = self.code_edge_at_caret() else {
            return false;
        };
        // Right goes out at the end and in at the start; Left the other way.
        let wants_inside = (edge == CodeEdge::Start) == moving_right;
        if self.caret_is_in_code() == wants_inside {
            return false;
        }
        self.set_code_side(wants_inside);
        cx.notify();
        true
    }

    /// After Left or Right moved the cursor by one character: arriving at
    /// an edge from inside the code keeps it inside.
    pub(super) fn arrive_at_code_edge(&mut self, moving_right: bool) {
        let Some(edge) = self.code_edge_at_caret() else {
            return;
        };
        let came_from_inside = match edge {
            CodeEdge::End => moving_right,
            CodeEdge::Start => !moving_right,
        };
        if came_from_inside {
            self.set_code_side(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret, TextMark, TextStyle};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::editor::Editor;
    use crate::editor::test_support::open_editor;

    /// "say code here", with "code" (bytes 4..8) as inline code.
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "say code here", 0),
    ];

    fn with_code(
        cx: &mut TestAppContext,
        caret: Caret,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, caret);
        editor.update(cx, |editor, cx| {
            editor.edit_page(|page| page.set_style(1, 4..8, &TextStyle::Code, true));
            editor.set_caret(caret, cx);
        });
        (editor, cx)
    }

    fn code_marks(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<TextMark> {
        editor.read_with(cx, |editor, _| editor.page().blocks[1].marks.clone())
    }

    #[gpui::test]
    fn coming_back_from_inside_the_code_resumes_it(cx: &mut TestAppContext) {
        let (editor, cx) = with_code(cx, Caret::new(1, 7));
        cx.simulate_keystrokes("right");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 8));
            assert!(editor.caret_is_in_code(), "arrived from inside");
        });
        cx.simulate_input("s");
        assert_eq!(
            code_marks(&editor, cx),
            [TextMark::new(4..9, TextStyle::Code)]
        );
    }

    #[gpui::test]
    fn right_at_the_end_steps_out_without_moving(cx: &mut TestAppContext) {
        let (editor, cx) = with_code(cx, Caret::new(1, 7));
        cx.simulate_keystrokes("right right");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 8), "did not move");
            assert!(!editor.caret_is_in_code());
        });
        cx.simulate_input("!");
        assert_eq!(
            code_marks(&editor, cx),
            [TextMark::new(4..8, TextStyle::Code)],
            "plain text after the code"
        );
    }

    #[gpui::test]
    fn left_from_outside_steps_into_the_code(cx: &mut TestAppContext) {
        let (editor, cx) = with_code(cx, Caret::new(1, 9));
        cx.simulate_keystrokes("left");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 8));
            assert!(!editor.caret_is_in_code(), "arrived from outside");
        });
        cx.simulate_keystrokes("left");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 8), "did not move");
            assert!(editor.caret_is_in_code());
        });
    }

    #[gpui::test]
    fn the_start_of_the_code_has_two_sides_too(cx: &mut TestAppContext) {
        let (editor, cx) = with_code(cx, Caret::new(1, 3));
        cx.simulate_keystrokes("right");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 4));
            assert!(!editor.caret_is_in_code(), "before the code");
        });
        cx.simulate_keystrokes("right");
        cx.simulate_input("x");
        assert_eq!(
            code_marks(&editor, cx),
            [TextMark::new(4..9, TextStyle::Code)],
            "typed inside, at its start"
        );
    }
}
