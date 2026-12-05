//! Inline equations (ADR 0013 step 4): Cmd+Shift+E (Ctrl+Shift+E outside
//! macOS) turns selected text into an equation, or, with only a cursor,
//! opens a small field to type a new one; a click on an equation opens the
//! field on its LaTeX source. Typing `$$x^2$$` makes one too (the core's
//! `apply_equation_shortcut`, called while typing).
//!
//! Until equations are rendered, the page draws their source (see
//! `inline_objects`). The field takes the keyboard like the link field:
//! typing, Enter (apply; an empty source removes the equation), Escape
//! (cancel). Leaving it another way (a click elsewhere, Left at its start,
//! Right at its end) keeps what was typed, and the arrows that reach an
//! equation in the text open its field again, so writing an equation is
//! never lost and can be picked up where it was left.

use atelier_core::{Caret, EditKind, previous_boundary};
use gpui::{AnyElement, Context, Pixels, Point, anchored, deferred, div, prelude::*, px};

use super::Editor;
use super::text_field::TextField;
use crate::theme;

/// An equation field just saved: where the equation is, how much its block's
/// text grew (or shrank), and where the cursor goes after it.
pub(super) struct SavedEquation {
    block_index: usize,
    offset: usize,
    length_change: isize,
    caret_after: Caret,
}

/// The equation being typed or changed.
pub(super) struct EquationEditor {
    /// The block holding the equation.
    block_index: usize,
    /// The offset of the equation's character, or where a new one goes.
    offset: usize,
    /// Whether the field changes an equation already there; otherwise
    /// Enter puts a new one at `offset`.
    changes_existing: bool,
    /// The LaTeX source being typed.
    pub(super) field: TextField,
    /// Where the field opens, under the equation, in the window.
    position: Point<Pixels>,
}

impl Editor {
    /// Cmd+Shift+E: selected text becomes an equation of that source; with
    /// only a cursor, the field opens for a new equation. Does nothing in a
    /// block whose text can't have styles (the title, code), or on selected
    /// blocks.
    pub(super) fn toggle_equation(&mut self, cx: &mut Context<Self>) {
        if self.has_focused_field() || self.pane.block_selection.is_some() {
            return;
        }
        let block_index = self.pane.caret.block;
        if !self.page().blocks[block_index].kind.holds_styles() {
            return;
        }
        let selected_range = self.selected_range();
        if selected_range.is_empty() {
            return self.open_equation_field(block_index, self.pane.caret.offset, false, "", cx);
        }
        self.start_undo_step(EditKind::Other);
        if let Some(caret) =
            self.edit_page(|page| page.turn_into_equation(block_index, selected_range))
        {
            self.set_caret(caret, cx);
        }
    }

    /// A click on an equation: opens the field on its source.
    pub(super) fn open_equation_editor_on(
        &mut self,
        block_index: usize,
        offset: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, source)) = self.page().equation_at(block_index, offset) {
            self.open_equation_field(block_index, offset, true, &source, cx);
        }
    }

    fn open_equation_field(
        &mut self,
        block_index: usize,
        offset: usize,
        changes_existing: bool,
        source: &str,
        cx: &mut Context<Self>,
    ) {
        // Leaving the field saves the equation: a read-only workspace
        // keeps it as it is.
        if self.is_read_only() {
            return;
        }
        // Clicking elsewhere first leaves any other field.
        self.close_fields(cx);
        let position = self.field_position_below(block_index, offset);
        self.equation_editor = Some(EquationEditor {
            block_index,
            offset,
            changes_existing,
            field: TextField::all_selected(source),
            position,
        });
        cx.notify();
    }

    /// Enter in the equation field: puts the new equation, or changes the
    /// clicked one (an empty source removes it). The cursor goes right
    /// after the equation.
    pub(super) fn apply_equation(&mut self, cx: &mut Context<Self>) {
        if let Some(saved) = self.save_equation_field() {
            self.set_caret(saved.caret_after, cx);
        }
    }

    /// Saves what the equation field holds and closes it, without moving
    /// the cursor: what happens when it is left. `None` when it wasn't
    /// open.
    pub(super) fn save_equation_field(&mut self) -> Option<SavedEquation> {
        let equation_editor = self.equation_editor.take()?;
        let (block_index, offset) = (equation_editor.block_index, equation_editor.offset);
        let source = equation_editor.field.text().to_string();
        let length_before = self.page().blocks[block_index].text.len();
        self.start_undo_step(EditKind::Other);
        let caret = Caret::new(block_index, offset);
        let caret_after = if equation_editor.changes_existing {
            self.edit_page(|page| page.set_equation(block_index, offset, &source))
        } else {
            self.edit_page(|page| page.insert_equation(caret, &source))
        };
        let length_after = self.page().blocks[block_index].text.len();
        Some(SavedEquation {
            block_index,
            offset,
            length_change: length_after as isize - length_before as isize,
            caret_after: caret_after.unwrap_or(caret),
        })
    }

    /// The cursor is about to go to `caret`: saves an open equation field
    /// first, and returns `caret` moved by the text the equation added or
    /// removed before it in the same block.
    pub(super) fn save_equation_before_moving(&mut self, caret: Caret) -> Caret {
        let Some(saved) = self.save_equation_field() else {
            return caret;
        };
        if caret.block != saved.block_index || caret.offset <= saved.offset {
            return caret;
        }
        let moved_offset = (caret.offset as isize + saved.length_change).max(0) as usize;
        let text_length = self.page().blocks[caret.block].text.len();
        Caret::new(caret.block, moved_offset.min(text_length))
    }

    /// Left at the start of the field, or Right at its end: saves the
    /// equation and puts the cursor before it, or after it. Returns
    /// `false` when the key stays in the field.
    pub(super) fn leave_equation_field_by_arrow(
        &mut self,
        moving_right: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(equation_editor) = &self.equation_editor else {
            return false;
        };
        let at_edge = if moving_right {
            equation_editor.field.caret_is_at_end()
        } else {
            equation_editor.field.caret_is_at_start()
        };
        if !at_edge {
            return false;
        }
        let Some(saved) = self.save_equation_field() else {
            return false;
        };
        let caret = if moving_right {
            saved.caret_after
        } else {
            Caret::new(saved.block_index, saved.offset)
        };
        self.set_caret(caret, cx);
        true
    }

    /// Left or Right in the text, onto an equation: opens its field
    /// instead of stepping over it, the cursor on the side it came from.
    /// Returns `false` when there is no equation there.
    pub(super) fn enter_equation_by_arrow(
        &mut self,
        moving_right: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.selected_range().is_empty() {
            return false;
        }
        let block_index = self.pane.caret.block;
        let text = self.caret_block_text();
        let equation_offset = if moving_right {
            self.pane.caret.offset
        } else if self.pane.caret.offset > 0 {
            previous_boundary(text, self.pane.caret.offset)
        } else {
            return false;
        };
        let Some((_, source)) = self.page().equation_at(block_index, equation_offset) else {
            return false;
        };
        let field = if moving_right {
            TextField::with_caret_at_start(source)
        } else {
            TextField::new(source)
        };
        self.close_fields(cx);
        let position = self.field_position_below(block_index, equation_offset);
        self.equation_editor = Some(EquationEditor {
            block_index,
            offset: equation_offset,
            changes_existing: true,
            field,
            position,
        });
        cx.notify();
        true
    }

    /// Escape, or the cursor going elsewhere: the equation field closes
    /// without changing anything. Returns `false` when it wasn't open.
    pub(super) fn close_equation_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.equation_editor.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// The equation field, when open.
    pub(super) fn render_equation_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let equation_editor = self.equation_editor.as_ref()?;
        let field = equation_editor.field.render(
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .mx(px(4.))
                .rounded(px(4.))
                .bg(theme::palette(cx).hover)
                .font_family(theme::CODE_FONT_FAMILY)
                .overflow_hidden(),
            "Type a LaTeX equation, like x^2",
            cx,
        );
        Some(
            deferred(
                anchored()
                    .position(equation_editor.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        self.menu_panel("equation-editor", cx)
                            .w(px(360.))
                            .pt(px(4.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_equation_editor(cx);
                            }))
                            .child(field)
                            .child(
                                div()
                                    .px(px(10.))
                                    .pt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child("Enter to apply · empty to remove · Esc to cancel"),
                            ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, INLINE_OBJECT_CHARACTER, TextMark, TextStyle};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "so x^2", 0),
    ];

    fn equation(at: usize, latex: &str) -> TextMark {
        TextMark::new(
            at..at + INLINE_OBJECT_CHARACTER.len_utf8(),
            TextStyle::Equation {
                latex: latex.to_string(),
            },
        )
    }

    fn block_text_and_marks(
        editor: &Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> (String, Vec<TextMark>) {
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            (block.text.clone(), block.marks.clone())
        })
    }

    #[gpui::test]
    fn cmd_shift_e_turns_selected_text_into_an_equation(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("shift-right shift-right shift-right secondary-shift-e");
        assert_eq!(
            block_text_and_marks(&editor, cx),
            (
                format!("so {INLINE_OBJECT_CHARACTER}"),
                vec![equation(3, "x^2")]
            )
        );
        editor.read_with(cx, |editor, _| {
            // Drawn as a formula: the text only holds its room.
            let displayed = editor.displayed_text(1);
            assert!(displayed.text.starts_with("so "));
            assert!(
                displayed.text[3..]
                    .chars()
                    .all(|c| c == '\u{00A0}' || c == '\u{202F}'),
                "{:?}",
                displayed.text
            );
            let drawn: Vec<String> = displayed
                .drawn_equations()
                .into_iter()
                .map(|(_, latex)| latex)
                .collect();
            assert_eq!(drawn, ["x^2"]);
            assert_eq!(editor.pane.caret, Caret::new(1, 6));
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(block_text_and_marks(&editor, cx).0, "so x^2", "undo");
    }

    #[gpui::test]
    fn latex_that_cant_be_drawn_shows_its_source(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        editor.update(cx, |editor, _| {
            editor.edit_page(|page| {
                page.blocks[1].text = format!("so {INLINE_OBJECT_CHARACTER}");
                page.blocks[1].marks = vec![equation(3, r"\frac{a}{")];
            });
        });
        editor.read_with(cx, |editor, _| {
            let displayed = editor.displayed_text(1);
            assert_eq!(displayed.text, r"so \frac{a}{");
            assert!(displayed.drawn_equations().is_empty());
        });
    }

    #[gpui::test]
    fn cmd_shift_e_with_a_cursor_opens_the_field_for_a_new_equation(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-shift-e");
        editor.read_with(cx, |editor, _| assert!(editor.equation_editor.is_some()));
        cx.simulate_input("a+b");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            block_text_and_marks(&editor, cx),
            (
                format!("so {INLINE_OBJECT_CHARACTER}x^2"),
                vec![equation(3, "a+b")]
            )
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.equation_editor.is_none());
            assert_eq!(editor.pane.caret, Caret::new(1, 6));
        });
    }

    #[gpui::test]
    fn leaving_the_field_keeps_the_equation_typed_so_far(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-shift-e");
        cx.simulate_input("a+b");
        // The cursor goes after "x^2", past where the equation goes.
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(1, 6), cx));
        assert_eq!(
            block_text_and_marks(&editor, cx),
            (
                format!("so {INLINE_OBJECT_CHARACTER}x^2"),
                vec![equation(3, "a+b")]
            )
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.equation_editor.is_none());
            let object_length = INLINE_OBJECT_CHARACTER.len_utf8();
            assert_eq!(
                editor.pane.caret,
                Caret::new(1, 6 + object_length),
                "still after x^2"
            );
        });
    }

    #[gpui::test]
    fn arrows_reach_an_equation_and_resume_editing_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("shift-right shift-right shift-right secondary-shift-e");
        let after_equation = 3 + INLINE_OBJECT_CHARACTER.len_utf8();
        // Back over it from the right: its field opens, cursor at its end.
        cx.simulate_keystrokes("left");
        editor.read_with(cx, |editor, _| {
            let field = &editor.equation_editor.as_ref().expect("reopened").field;
            assert_eq!(field.text(), "x^2");
            assert!(field.caret_is_at_end());
        });
        cx.simulate_input("+1");
        // Right at the end of the field leaves it, after the equation.
        cx.simulate_keystrokes("right");
        assert_eq!(
            block_text_and_marks(&editor, cx).1,
            vec![equation(3, "x^2+1")]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.equation_editor.is_none());
            assert_eq!(editor.pane.caret, Caret::new(1, after_equation));
        });
        // From the left, it opens with the cursor at its start; Left leaves.
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(1, 3), cx));
        cx.simulate_keystrokes("right");
        editor.read_with(cx, |editor, _| {
            let field = &editor.equation_editor.as_ref().expect("reopened").field;
            assert!(field.caret_is_at_start());
        });
        cx.simulate_keystrokes("left");
        editor.read_with(cx, |editor, _| {
            assert!(editor.equation_editor.is_none());
            assert_eq!(editor.pane.caret, Caret::new(1, 3));
        });
    }

    #[gpui::test]
    fn escape_or_an_empty_field_puts_no_equation(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-shift-e");
        cx.simulate_input("a");
        cx.simulate_keystrokes("escape secondary-shift-e enter");
        assert_eq!(
            block_text_and_marks(&editor, cx),
            ("so x^2".to_string(), Vec::new())
        );
    }

    #[gpui::test]
    fn a_click_on_an_equation_opens_its_source_to_change_or_remove_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("shift-right shift-right shift-right secondary-shift-e");
        cx.run_until_parked();
        let on_the_equation = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            // Inside the drawn "x^2", whatever the font.
            let position = layout.position_for_index(4).unwrap();
            point(position.x, position.y + layout.line_height() / 2.)
        });
        cx.simulate_click(on_the_equation, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            let equation_editor = editor.equation_editor.as_ref().unwrap();
            assert_eq!(equation_editor.field.text(), "x^2");
        });
        cx.simulate_input("y^3");
        cx.simulate_keystrokes("enter");
        assert_eq!(block_text_and_marks(&editor, cx).1, [equation(3, "y^3")]);

        cx.simulate_click(on_the_equation, Modifiers::none());
        cx.simulate_keystrokes("backspace enter");
        assert_eq!(
            block_text_and_marks(&editor, cx),
            ("so ".to_string(), Vec::new())
        );
    }

    #[gpui::test]
    fn typing_dollar_markers_makes_an_equation(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 6));
        cx.simulate_input(" $$a_1$$");
        assert_eq!(
            block_text_and_marks(&editor, cx),
            (
                format!("so x^2 {INLINE_OBJECT_CHARACTER}"),
                vec![equation(7, "a_1")]
            )
        );
    }

    #[gpui::test]
    fn no_equation_in_the_title(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 1));
        cx.simulate_keystrokes("secondary-shift-e");
        editor.read_with(cx, |editor, _| assert!(editor.equation_editor.is_none()));
    }
}
