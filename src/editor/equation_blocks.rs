//! Equation blocks (`BlockKind::Equation`, ADR 0019): an equation on its
//! own lines.
//!
//! - Without the cursor, the block shows its formula, drawn in display
//!   style (larger operators, limits above and below), centered. A click on
//!   it puts the cursor at the end of its source.
//! - With the cursor, the block shows its LaTeX source, edited like code
//!   (Enter adds a line, Enter on an empty last line leaves the block), and
//!   the formula right below it, drawn as typed.
//! - A source that can't be drawn shows as typed, with a line saying so.
//!
//! The formula is drawn by `equation_render`, in the text's color.

use std::rc::Rc;

use atelier_core::Caret;
use gpui::{AnyElement, Context, CursorStyle, MouseButton, div, prelude::*, px, svg};

use super::Editor;
use super::equation_render::RenderedEquation;
use crate::theme;

/// The size of one em of a formula in an equation block, in pixels: a bit
/// larger than the text, as display equations are.
pub(super) const EQUATION_BLOCK_EM: f32 = 20.;

/// A formula at [`EQUATION_BLOCK_EM`], centered in the block's width.
fn centered_formula(equation: &RenderedEquation) -> gpui::Div {
    div().w_full().flex().justify_center().child(
        svg()
            .data(&equation.svg)
            .w(px(equation.width_em * EQUATION_BLOCK_EM))
            .h(px(equation.height_em * EQUATION_BLOCK_EM))
            .flex_none()
            .text_color(theme::text()),
    )
}

impl Editor {
    /// An equation block without the cursor: its formula, centered. A
    /// click puts the cursor at the end of its source.
    pub(super) fn render_equation_formula(
        &self,
        block_index: usize,
        equation: &Rc<RenderedEquation>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // No text is laid out for this block in this frame.
        if let Some(layout) = self.block_layouts.borrow_mut().get_mut(block_index) {
            *layout = None;
        }
        div()
            .id(("block", block_index))
            .debug_selector(move || format!("equation-formula-{block_index}"))
            .pt(px(10.))
            .pb(px(10.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .child(centered_formula(equation))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.close_fields(cx);
                    let end = editor.page().blocks[block_index].text.len();
                    editor.set_caret(Caret::new(block_index, end), cx);
                }),
            )
            .into_any_element()
    }

    /// Under an equation block's source while it is edited: its formula, or
    /// a line saying it can't be read. `None` for an empty source.
    pub(super) fn render_equation_preview(&self, block_index: usize) -> Option<AnyElement> {
        let source = &self.page().blocks[block_index].text;
        if source.trim().is_empty() {
            return None;
        }
        let preview = match self.equation_renderer.render_display(source) {
            Some(equation) => centered_formula(&equation)
                .debug_selector(move || format!("equation-preview-{block_index}"))
                .pt(px(12.))
                .into_any_element(),
            None => div()
                .debug_selector(move || format!("equation-error-{block_index}"))
                .pt(px(8.))
                .text_size(px(13.))
                .text_color(theme::text_muted())
                .child("Can't read this LaTeX yet: keep typing, or check it.")
                .into_any_element(),
        };
        Some(preview)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    fn is_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(selector).is_some()
    }

    /// A page with a paragraph, then an equation block with `source`.
    fn page_with_equation(source: &str) -> (Workspace, atelier_core::DocumentId) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Maths");
        workspace.edit_page(page, |page| {
            page.blocks[1].text = "Euler".to_string();
            page.blocks.push(Block::new(BlockKind::Equation, source));
        });
        (workspace, page)
    }

    #[gpui::test]
    fn without_the_cursor_an_equation_block_shows_its_formula(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_equation(r"\sum_{i=1}^{n} i");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        assert!(is_drawn("equation-formula-2", cx));
        // A click on it: the source, with its formula below.
        let formula = cx.debug_bounds("equation-formula-2").unwrap();
        cx.simulate_click(formula.center(), Modifiers::none());
        assert!(!is_drawn("equation-formula-2", cx));
        assert!(is_drawn("equation-preview-2", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.caret, Caret::new(2, r"\sum_{i=1}^{n} i".len()));
        });
    }

    #[gpui::test]
    fn a_source_that_cant_be_read_says_so_while_edited(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_equation(r"\frac{a}{");
        let (_, cx) = open_editor_on(cx, workspace, page, Caret::new(2, 0));
        assert!(is_drawn("equation-error-2", cx));
        assert!(!is_drawn("equation-formula-2", cx));
    }

    #[gpui::test]
    fn slash_equation_turns_an_empty_paragraph_into_an_equation(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Maths");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.simulate_input("/");
        cx.simulate_input("equation");
        cx.simulate_keystrokes("enter");
        cx.simulate_input(r"x^2");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Equation);
            assert_eq!(editor.page().blocks[1].text, "x^2");
        });
        assert!(is_drawn("equation-preview-1", cx));
    }
}
