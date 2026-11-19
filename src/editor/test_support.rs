//! Opening the editor in GPUI's test window, for the UI tests of the
//! editor's modules (`#[gpui::test]`).
//!
//! The window has no screen: GPUI lays the page out and runs the editor's
//! real code, and a test sends it keys (`cx.simulate_keystrokes("escape")`)
//! or mouse events, then checks the page and the editor's state. The
//! shortcuts are those of the app ([`super::bind_keys`]).

use atelier_core::{Block, BlockKind, Caret, Workspace};
use gpui::{Entity, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use super::Editor;

/// Opens an editor on a page made of `(type, text, depth)` blocks (the first
/// one is the title), focused, with the app's shortcuts and the cursor at
/// `caret`.
pub(super) fn open_editor<'test>(
    cx: &'test mut TestAppContext,
    blocks: &[(BlockKind, &str, usize)],
    caret: Caret,
) -> (Entity<Editor>, &'test mut VisualTestContext) {
    cx.update(super::bind_keys);
    let mut workspace = Workspace::new();
    let page_id = workspace.create_page(blocks[0].1);
    workspace.edit_page(page_id, |page| {
        page.blocks = blocks
            .iter()
            .map(|&(kind, text, depth)| Block::new(kind, text).at_depth(depth))
            .collect();
    });
    let (editor, cx) = cx.add_window_view(|_, cx| Editor::new(workspace, page_id, cx));
    cx.update(|window, cx| {
        let focus_handle = editor.read(cx).focus_handle.clone();
        window.focus(&focus_handle, cx);
    });
    editor.update(cx, |editor, cx| editor.set_caret(caret, cx));
    cx.run_until_parked();
    (editor, cx)
}

/// The open page as `(text, depth)` pairs, title included.
pub(super) fn outline(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<(String, usize)> {
    editor.read_with(cx, |editor, _| {
        editor
            .page()
            .blocks
            .iter()
            .map(|block| (block.text.clone(), block.depth))
            .collect()
    })
}

/// Where a block's text is drawn on screen, from the last frame: a point
/// inside its first line, `offset_x` pixels from its left edge.
pub(super) fn point_in_block(
    editor: &Entity<Editor>,
    block_index: usize,
    offset_x: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    // Draw first, so that every block has its layout.
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let layout = editor
            .block_layout(block_index)
            .expect("the block is drawn in the test window");
        let bounds = layout.bounds();
        point(
            bounds.left() + px(offset_x),
            bounds.top() + layout.line_height() / 2.,
        )
    })
}

/// The middle of a block's ⋮⋮ drag handle, in the margin left of its text
/// (for blocks without a marker: paragraphs, headings).
pub(super) fn handle_of_block(
    editor: &Entity<Editor>,
    block_index: usize,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    let text_start = point_in_block(editor, block_index, 0., cx);
    point(
        text_start.x - px(crate::theme::DRAG_HANDLE_WIDTH / 2. + 4.),
        text_start.y,
    )
}

/// A point at `height` (0 is the top, 1 the bottom) of a block's row in the
/// page, `offset_x` pixels right of `from` (the depth of a drop follows the
/// mouse's horizontal distance from where the drag started).
pub(super) fn point_in_row(
    editor: &Entity<Editor>,
    block_index: usize,
    height: f32,
    from: Point<Pixels>,
    offset_x: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let row = editor
            .block_list
            .bounds_for_item(block_index)
            .expect("the row is drawn in the test window");
        point(from.x + px(offset_x), row.top() + row.size.height * height)
    })
}

/// A point in the page's left margin, beside a block's row, at `height` (0
/// is the top of the row, 1 its bottom).
pub(super) fn margin_point(
    editor: &Entity<Editor>,
    block_index: usize,
    height: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let row = editor
            .block_list
            .bounds_for_item(block_index)
            .expect("the row is drawn in the test window");
        point(row.left() + px(20.), row.top() + row.size.height * height)
    })
}
