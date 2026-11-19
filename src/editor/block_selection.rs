//! Selecting whole blocks (ADR 0010, step 2), as in Notion.
//!
//! Besides the text selection inside one block, the editor can select whole
//! blocks: they are highlighted, the cursor is hidden, and the keys act on
//! all of them. The selection is two block indexes (where it started, where
//! it is now); the core turns them into a group of whole branches
//! (`Page::group_between`) and does every change (`Page::delete_blocks`…).
//!
//! How it starts:
//!
//! - Escape, when there is nothing else to close or clear, selects the
//!   cursor's block;
//! - Shift+Up or Shift+Down selects the cursor's block, then extends;
//! - dragging the mouse from one block into another;
//! - Shift+click on another block;
//! - Cmd+A when the block's text is already all selected selects every
//!   block.
//!
//! What it does: Up/Down move it, Shift+Up/Down extend it, Backspace and
//! Delete delete the blocks, Tab and Shift+Tab nest them, Cmd+D duplicates
//! them, Cmd+Option+0…7 turn them into another type, Cmd+C and Cmd+X copy
//! their text. Enter goes back to editing at the end of the selection;
//! Escape, a click or typing a cursor movement leave it. Typing does
//! nothing while blocks are selected.

use std::ops::Range;

use atelier_core::{BlockKind, Caret, EditKind};
use gpui::{ClipboardItem, Context, Pixels};

use super::Editor;

/// The two ends of a block selection: block indexes in the open page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BlockSelection {
    /// The block where the selection started; it stays selected.
    pub(super) anchor: usize,
    /// The block that Shift+Up/Down or the mouse moves.
    pub(super) focus: usize,
}

impl Editor {
    /// The selected blocks, with their children, `None` when no block is
    /// selected (or the selection no longer fits the page).
    pub(super) fn selected_group(&self) -> Option<Range<usize>> {
        let selection = self.block_selection?;
        let block_count = self.page().blocks.len();
        if selection.anchor >= block_count || selection.focus >= block_count {
            return None;
        }
        let group = self.page().group_between(selection.anchor, selection.focus);
        (!group.is_empty()).then_some(group)
    }

    /// Selects the blocks from `anchor` to `focus`. Leaves the text selection,
    /// the IME composition and the `/` menu.
    pub(super) fn select_blocks(&mut self, anchor: usize, focus: usize, cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.block_selection = Some(BlockSelection { anchor, focus });
        self.selection_anchor = self.caret.offset;
        self.marked_range = None;
        self.slash_menu = None;
        cx.notify();
    }

    /// Escape with nothing else to close: selects the cursor's block (the
    /// title can't be selected).
    pub(super) fn select_caret_block(&mut self, cx: &mut Context<Self>) {
        let caret_block = self.caret.block;
        if caret_block > 0 {
            self.select_blocks(caret_block, caret_block, cx);
        }
    }

    /// Shift+Up or Shift+Down: extends the selection by one visible block
    /// (or shrinks it, when moving back towards where it started). Without
    /// a block selection, the first press selects the cursor's block and the
    /// one above or below it at once (a single block is what Escape is for).
    pub(super) fn extend_block_selection(&mut self, moving_down: bool, cx: &mut Context<Self>) {
        let Some(selection) = self.block_selection else {
            self.select_caret_block(cx);
            if self.block_selection.is_some() {
                self.extend_block_selection(moving_down, cx);
            }
            return;
        };
        let page = self.page();
        let new_focus = if moving_down && selection.focus >= selection.anchor {
            // Growing downwards: past the children already selected.
            let group_end = page.group_between(selection.anchor, selection.focus).end;
            (group_end..page.blocks.len()).find(|&index| !page.is_hidden(index))
        } else if moving_down {
            page.next_visible(selection.focus)
        } else {
            // The title is never selected.
            page.previous_visible(selection.focus)
                .filter(|&index| index > 0)
        };
        if let Some(focus) = new_focus {
            self.select_blocks(selection.anchor, focus, cx);
        }
    }

    /// Up or Down while blocks are selected: selects the single visible
    /// block above or below. Returns `false` when no block is selected.
    pub(super) fn move_block_selection(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        let page = self.page();
        let neighbour = if moving_down {
            (group.end..page.blocks.len()).find(|&index| !page.is_hidden(index))
        } else {
            page.previous_visible(group.start)
                .filter(|&index| index > 0)
        };
        let new_block = neighbour.unwrap_or(if moving_down {
            group.end - 1
        } else {
            group.start
        });
        self.select_blocks(new_block, new_block, cx);
        true
    }

    /// Enter while blocks are selected: back to editing, at the end of the
    /// last selected text block. Returns `false` when no block is selected.
    pub(super) fn edit_after_block_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        let page = self.page();
        let last_text_block = group
            .rev()
            .find(|&index| page.blocks[index].kind.has_text() && !page.is_hidden(index));
        match last_text_block {
            Some(index) => {
                let end = page.blocks[index].text.len();
                self.set_caret(Caret::new(index, end), cx);
            }
            None => self.set_caret(self.caret, cx),
        }
        true
    }

    /// Backspace or Delete while blocks are selected: deletes them (page
    /// blocks stay, see the core). Returns `false` when no block is
    /// selected.
    pub(super) fn delete_selected_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        let new_caret = self.edit_page(|page| page.delete_blocks(group));
        // Only page blocks were selected: they stay, and so does the
        // selection.
        if let Some(new_caret) = new_caret {
            self.set_caret(new_caret, cx);
        }
        true
    }

    /// Tab or Shift+Tab while blocks are selected: nests or un-nests them.
    /// The selection stays on the same blocks (their positions don't
    /// change). Returns `false` when no block is selected.
    pub(super) fn indent_selected_blocks(&mut self, outdent: bool, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| {
            if outdent {
                page.outdent_blocks(group)
            } else {
                page.indent_blocks(group)
            }
        });
        cx.notify();
        true
    }

    /// "Turn into…" shortcuts while blocks are selected. Returns `false` when
    /// no block is selected.
    pub(super) fn turn_selected_blocks_into(
        &mut self,
        new_kind: BlockKind,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.turn_blocks_into(group, new_kind));
        cx.notify();
        true
    }

    /// Cmd+D: duplicates the selected blocks, or the cursor's block, right
    /// below them, and selects the copies (as Notion does).
    pub(super) fn duplicate_blocks(&mut self, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return;
        }
        let group = match self.selected_group() {
            Some(group) => group,
            None => self
                .page()
                .group_between(self.caret.block, self.caret.block),
        };
        self.start_undo_step(EditKind::Other);
        if let Some(copies) = self.edit_page(|page| page.duplicate_blocks(group)) {
            self.select_blocks(copies.start, copies.end - 1, cx);
        }
    }

    /// Cmd+A: the first press selects the block's text (see `select_all`),
    /// the next one every block of the page. Returns `true` if it selected
    /// every block.
    pub(super) fn select_all_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let text_all_selected = self.selected_range() == (0..self.caret_block_text().len());
        let last_block = self.page().blocks.len() - 1;
        if (self.block_selection.is_none() && !text_all_selected) || last_block == 0 {
            return false;
        }
        self.select_blocks(1, last_block, cx);
        true
    }

    /// The text of the selected blocks, one line per block, for Cmd+C and
    /// Cmd+X. Blocks keep their indentation as tabs, so a paste elsewhere
    /// keeps the outline. `None` when no block is selected.
    pub(super) fn selected_blocks_text(&self) -> Option<String> {
        let group = self.selected_group()?;
        let page = self.page();
        let group_depth = page.blocks[group.clone()]
            .iter()
            .map(|block| block.depth)
            .min()
            .unwrap_or(0);
        let lines: Vec<String> = page.blocks[group]
            .iter()
            .filter(|block| block.kind.has_text())
            .map(|block| format!("{}{}", "\t".repeat(block.depth - group_depth), block.text))
            .collect();
        Some(lines.join("\n"))
    }

    /// Cmd+C while blocks are selected. Returns `false` when no block is
    /// selected.
    pub(super) fn copy_selected_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_blocks_text() else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    /// While dragging the mouse with the button held: once the mouse leaves
    /// the block where the drag started, the drag selects blocks instead of
    /// text; back in that block, it selects text again. Returns `true` when
    /// blocks are selected.
    pub(super) fn drag_across_blocks(&mut self, mouse_y: Pixels, cx: &mut Context<Self>) -> bool {
        let start_block = self.caret.block;
        let Some(hovered_block) = self.block_at_y(mouse_y) else {
            return self.block_selection.is_some();
        };
        if hovered_block == start_block {
            if self.block_selection.take().is_some() {
                cx.notify();
            }
            return false;
        }
        let new_selection = BlockSelection {
            anchor: start_block,
            focus: hovered_block,
        };
        if self.block_selection != Some(new_selection) {
            self.select_blocks(start_block, hovered_block, cx);
        }
        true
    }

    /// The block drawn at a height on screen: the last laid-out block whose
    /// text starts above `y`. Only blocks with text are laid out, so the
    /// mouse over a divider points at the block above it.
    fn block_at_y(&self, y: Pixels) -> Option<usize> {
        let layouts = self.block_layouts.borrow();
        let mut found = None;
        for (index, layout) in layouts.iter().enumerate() {
            let Some(layout) = layout else { continue };
            if layout.bounds().top() <= y || found.is_none() {
                found = Some(index);
            } else {
                break;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{Modifiers, MouseButton, TestAppContext};

    use super::BlockSelection;
    use crate::editor::test_support::{open_editor, outline, point_in_block};

    const TITLE: BlockKind = BlockKind::Title;
    const TEXT: BlockKind = BlockKind::Paragraph;

    /// T / a / a1 (in a) / b / c
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (TITLE, "T", 0),
        (TEXT, "a", 0),
        (TEXT, "a1", 1),
        (TEXT, "b", 0),
        (TEXT, "c", 0),
    ];

    fn texts(outline: Vec<(String, usize)>) -> Vec<String> {
        outline.into_iter().map(|(text, _)| text).collect()
    }

    #[gpui::test]
    fn escape_selects_the_cursor_block_and_a_second_escape_leaves_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4));
        });
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert_eq!(editor.block_selection, None));
    }

    #[gpui::test]
    fn escape_in_the_title_selects_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 1));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert_eq!(editor.block_selection, None));
    }

    #[gpui::test]
    fn shift_down_selects_the_block_and_the_next_one_past_its_children(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-down");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(1..4),
                "\"a\" with its child, and \"b\""
            );
        });
        cx.simulate_keystrokes("shift-up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(1..3),
                "back towards where it started"
            );
        });
    }

    #[gpui::test]
    fn shift_up_never_selects_the_title(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-up shift-up shift-up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3))
        });
    }

    #[gpui::test]
    fn up_and_down_move_the_selection_one_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape down");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(4..5))
        });
        cx.simulate_keystrokes("up up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(2..3),
                "the visible block above"
            );
        });
    }

    #[gpui::test]
    fn backspace_deletes_the_selected_blocks_and_one_undo_brings_them_back(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        cx.simulate_keystrokes("escape backspace");
        assert_eq!(texts(outline(&editor, cx)), ["T", "b", "c"]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.block_selection, None);
            assert_eq!(editor.caret, Caret::new(0, 1), "end of the block above");
        });
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(outline(&editor, cx), before);
    }

    #[gpui::test]
    fn tab_nests_every_selected_block_and_keeps_them_selected(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down tab");
        let depths: Vec<usize> = outline(&editor, cx)
            .into_iter()
            .map(|(_, depth)| depth)
            .collect();
        assert_eq!(depths, [0, 0, 1, 1, 1]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5))
        });
        cx.simulate_keystrokes("shift-tab");
        let depths: Vec<usize> = outline(&editor, cx)
            .into_iter()
            .map(|(_, depth)| depth)
            .collect();
        assert_eq!(depths, [0, 0, 1, 0, 0]);
    }

    #[gpui::test]
    fn cmd_d_duplicates_and_selects_the_copies(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("escape cmd-d");
        assert_eq!(
            texts(outline(&editor, cx)),
            ["T", "a", "a1", "a", "a1", "b", "c"]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5))
        });
    }

    #[gpui::test]
    fn cmd_d_without_a_selection_duplicates_the_cursor_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("cmd-d");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "b", "b", "c"]);
    }

    #[gpui::test]
    fn turn_into_changes_every_selected_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down cmd-alt-5");
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<BlockKind> = editor
                .page()
                .blocks
                .iter()
                .map(|block| block.kind)
                .collect();
            assert_eq!(kinds[3..], [BlockKind::Bulleted, BlockKind::Bulleted]);
            assert_eq!(kinds[1], TEXT);
        });
    }

    #[gpui::test]
    fn typing_does_nothing_while_blocks_are_selected(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("escape");
        cx.simulate_input("x");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "b", "c"]);
    }

    #[gpui::test]
    fn enter_goes_back_to_editing_at_the_end_of_the_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("escape enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.block_selection, None);
            assert_eq!(
                editor.caret,
                Caret::new(2, 2),
                "end of \"a1\", inside \"a\""
            );
        });
        assert_eq!(outline(&editor, cx).len(), 5, "Enter added no block");
    }

    #[gpui::test]
    fn a_second_cmd_a_selects_every_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("cmd-a");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.block_selection, None);
            assert_eq!(editor.selected_range(), 0..1, "first the block's text");
        });
        cx.simulate_keystrokes("cmd-a");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..5))
        });
    }

    #[gpui::test]
    fn cmd_c_copies_the_selected_blocks_one_line_each_with_their_indentation(
        cx: &mut TestAppContext,
    ) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-down cmd-c");
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("the blocks' text is in the clipboard");
        assert_eq!(copied, "a\n\ta1\nb");
    }

    #[gpui::test]
    fn dragging_into_another_block_selects_blocks_and_back_selects_text(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        let start = point_in_block(&editor, 1, 0., cx);
        let in_b = point_in_block(&editor, 3, 2., cx);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(in_b, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..4))
        });
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| assert_eq!(editor.block_selection, None));
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn shift_click_selects_the_blocks_up_to_the_clicked_one(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        let in_c = point_in_block(&editor, 4, 0., cx);
        cx.simulate_click(in_c, Modifiers::shift());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.block_selection,
                Some(BlockSelection {
                    anchor: 3,
                    focus: 4
                })
            );
        });
    }

    #[gpui::test]
    fn a_click_leaves_the_block_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape");
        let in_a = point_in_block(&editor, 1, 0., cx);
        cx.simulate_click(in_a, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.block_selection, None);
            assert_eq!(editor.caret.block, 1);
        });
    }
}
