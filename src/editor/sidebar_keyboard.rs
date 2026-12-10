//! The keyboard in the sidebar's tree.
//!
//! A click on a row opens the page and makes that row **active**, with a
//! thin outline. While a row is active:
//!
//! - Up and Down move through the visible rows; Right unfolds a page, then
//!   enters it; Left folds it, then goes to its parent; Enter goes to the
//!   page's text; Escape leaves the tree;
//! - Cmd+C copies the page, Cmd+V pastes the copy after the active row,
//!   Cmd+D duplicates the active page, each with its sub-pages, and Delete
//!   or Backspace moves it to the trash, as long as the mouse is over the
//!   sidebar and no block of the page is selected: selected blocks always
//!   come first.
//!
//! A row is never made active by the mouse merely being over it: Cmd+C must
//! keep copying the page's text when the pointer rests on the sidebar. Any
//! move of the page's cursor (typing, a click in the page) gives the
//! keyboard back to the page. Cmd+V also goes to the page when the clipboard
//! holds something else than a page copied here.

use atelier_core::{DocumentId, DocumentKind, Workspace, blocks_to_markdown_with_titles};
use gpui::{ClipboardItem, Context, Pixels, point, px};

use super::sidebar_motion::SidebarMode;
use super::{Editor, displayed_title};
use atelier_core::{Caret, EditKind, MANY_ROWS_TO_COPY, PagePlace};

use super::trash::Confirmation;

/// What marks a copied page in the clipboard, before its id. Other apps
/// only see its title, as plain text.
const COPIED_PAGE_MARKER: &str = "atelier-page:";

/// The clipboard metadata of a copied page.
fn copied_page_metadata(page: DocumentId) -> String {
    format!("{COPIED_PAGE_MARKER}{}", page.0)
}

impl Editor {
    /// Makes a row active: the keyboard now acts on the tree.
    pub(super) fn activate_sidebar_row(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        self.sidebar_keyboard_page = Some(page);
        cx.notify();
    }

    /// Shift+click: selects the pages listed from the active row (or the
    /// open page) to `page`. The active row stays, so that another
    /// Shift+click changes the other end.
    pub(super) fn select_sidebar_range(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        let listed = self.visible_sidebar_pages();
        let anchor = self
            .sidebar_keyboard_page
            .filter(|anchor| listed.contains(anchor))
            .unwrap_or_else(|| self.history.current_document());
        let position = |wanted| listed.iter().position(|&listed_page| listed_page == wanted);
        let Some(end) = position(page) else {
            return;
        };
        let start = position(anchor).unwrap_or(end);
        self.sidebar_selection = listed[start.min(end)..=start.max(end)].to_vec();
        self.sidebar_keyboard_page = Some(listed[start]);
        cx.notify();
    }

    /// The active row's page, for Cmd+C, Cmd+V and Cmd+D: only while the
    /// mouse is over the sidebar and no block of the page is selected.
    fn sidebar_shortcut_target(&self) -> Option<DocumentId> {
        let applies = self.pane.block_selection.is_none() && self.sidebar_motion.pointer_is_over();
        self.sidebar_keyboard_target().filter(|_| applies)
    }

    /// The active row's page, if the keyboard is on the tree: the sidebar
    /// is showing, and the page is still listed there.
    pub(super) fn sidebar_keyboard_target(&self) -> Option<DocumentId> {
        let page = self.sidebar_keyboard_page?;
        let is_showing = self.sidebar_motion.mode() != SidebarMode::Hidden;
        (is_showing && !self.has_focused_field() && self.visible_sidebar_pages().contains(&page))
            .then_some(page)
    }

    /// Escape: the keyboard goes back to the page. Returns `false` when it
    /// wasn't on the tree.
    pub(super) fn leave_sidebar_keyboard(&mut self, cx: &mut Context<Self>) -> bool {
        let was_on_tree = self.sidebar_keyboard_target().is_some();
        self.sidebar_keyboard_page = None;
        self.sidebar_selection.clear();
        if was_on_tree {
            cx.notify();
        }
        was_on_tree
    }

    /// Up or Down on the tree. Returns `false` when the keyboard isn't there.
    pub(super) fn move_in_sidebar(&mut self, moving_down: bool, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_keyboard_target() else {
            return false;
        };
        let pages = self.visible_sidebar_pages();
        if let Some(row_index) = pages.iter().position(|&listed| listed == page) {
            let new_index = if moving_down {
                (row_index + 1).min(pages.len() - 1)
            } else {
                row_index.saturating_sub(1)
            };
            self.go_to_sidebar_row(pages[new_index], cx);
        }
        true
    }

    /// Right on the tree: unfolds the page, or enters its first sub-page.
    /// Returns `false` when the keyboard isn't there.
    pub(super) fn unfold_in_sidebar(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_keyboard_target() else {
            return false;
        };
        let first_child = self
            .workspace
            .info(page)
            .filter(|info| info.kind != DocumentKind::Database)
            .and_then(|info| info.children.first().copied());
        if let Some(first_child) = first_child {
            if self.expanded_in_sidebar.contains(&page) {
                self.go_to_sidebar_row(first_child, cx);
            } else {
                self.toggle_in_sidebar(page, cx);
            }
        }
        true
    }

    /// Left on the tree: folds the page, or goes to its parent. Returns
    /// `false` when the keyboard isn't there.
    pub(super) fn fold_in_sidebar(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_keyboard_target() else {
            return false;
        };
        let has_children = self
            .workspace
            .info(page)
            .is_some_and(|info| !info.children.is_empty());
        if has_children && self.expanded_in_sidebar.contains(&page) {
            self.toggle_in_sidebar(page, cx);
        } else if let Some(parent) = self.workspace.info(page).and_then(|info| info.parent) {
            self.go_to_sidebar_row(parent, cx);
        }
        true
    }

    /// Enter on the tree: opens the active page and gives the keyboard to
    /// its text. Returns `false` when the keyboard isn't there.
    pub(super) fn enter_page_from_sidebar(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_keyboard_target() else {
            return false;
        };
        self.sidebar_keyboard_page = None;
        if page != self.history.current_document() {
            self.open_document(page, cx);
        }
        cx.notify();
        true
    }

    /// Cmd+C on the tree: copies the active page. Returns `false` when the
    /// keyboard isn't there.
    pub(super) fn copy_sidebar_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_shortcut_target() else {
            return false;
        };
        self.copy_page_to_clipboard(page, cx);
        true
    }

    /// Copies a page (Cmd+C on the tree, "Copy" in the page menu): Atelier
    /// pastes it back as a copy with its sub-pages, other apps get its text
    /// as Markdown (or its title, if it can't be read).
    pub(super) fn copy_page_to_clipboard(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        let blocks = self
            .workspace
            .open_page(page)
            .map(|opened_page| opened_page.blocks.clone());
        let text = match blocks {
            Some(blocks) => {
                blocks_to_markdown_with_titles(&blocks, &|mentioned| self.mention_title(mentioned))
            }
            None => self
                .workspace
                .info(page)
                .map_or("", |info| displayed_title(&info.title))
                .to_string(),
        };
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            text,
            copied_page_metadata(page),
        ));
        self.copied_sidebar_page = Some(page);
    }

    /// Delete or Backspace on the tree: the active page goes to the trash.
    /// Returns `false` when the keyboard isn't there.
    pub(super) fn trash_sidebar_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_shortcut_target() else {
            return false;
        };
        let selection = std::mem::take(&mut self.sidebar_selection);
        if selection.contains(&page) {
            self.move_pages_to_trash(&selection, cx);
        } else {
            self.move_page_to_trash(page, cx);
        }
        true
    }

    /// Cmd+V on the tree: a copy of the copied page goes after the active
    /// row, and becomes active. Returns `false` when the keyboard isn't
    /// there, or the clipboard holds something else: the page pastes it.
    pub(super) fn paste_sidebar_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(active_page) = self.sidebar_shortcut_target() else {
            return false;
        };
        let Some(copied_page) = self.copied_sidebar_page else {
            return false;
        };
        let clipboard_holds_it = cx.read_from_clipboard().is_some_and(|clipboard| {
            clipboard.metadata().map(String::as_str)
                == Some(copied_page_metadata(copied_page).as_str())
        });
        if !clipboard_holds_it {
            return false;
        }
        self.copy_page_after(copied_page, active_page, cx);
        true
    }

    /// Cmd+D on the tree: a copy of the active page goes right after it, and
    /// becomes active. Returns `false` when the keyboard isn't there.
    pub(super) fn duplicate_sidebar_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.sidebar_shortcut_target() else {
            return false;
        };
        self.copy_page_after(page, page, cx);
        true
    }

    /// Copies `source` right after `target`, and makes the copy active.
    /// When its databases hold more than [`MANY_ROWS_TO_COPY`] rows, asks
    /// first whether to copy them (ADR 0023).
    pub(super) fn copy_page_after(
        &mut self,
        source: DocumentId,
        target: DocumentId,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.rows_copied_with(source) > MANY_ROWS_TO_COPY {
            return self.ask_to_confirm(Confirmation::Duplicate { source, target }, cx);
        }
        self.copy_page_now(source, target, true, cx);
    }

    /// Copies `source` right after `target`, with the rows of its
    /// databases or without them, and makes the copy active.
    pub(super) fn copy_page_now(
        &mut self,
        source: DocumentId,
        target: DocumentId,
        with_rows: bool,
        cx: &mut Context<Self>,
    ) {
        let place = PagePlace::After(target);
        let copy = self.change_page_tree(
            |workspace| {
                if with_rows {
                    workspace.copy_page(source, place)
                } else {
                    workspace.copy_page_without_rows(source, place)
                }
            },
            cx,
        );
        if let Some(copy) = copy {
            self.go_to_sidebar_row(copy, cx);
        }
    }

    /// Runs a change of the tree as one undo step. It can change the blocks
    /// of the open page (a sub-page arriving or leaving): the cursor then
    /// follows its block.
    pub(super) fn change_page_tree<Output>(
        &mut self,
        change: impl FnOnce(&mut Workspace) -> Output,
        cx: &mut Context<Self>,
    ) -> Output {
        let caret_block = self.page().blocks[self.pane.caret.block].id;
        let block_ids = |editor: &Self| -> Vec<_> {
            editor.page().blocks.iter().map(|block| block.id).collect()
        };
        let blocks_before = block_ids(self);
        self.start_undo_step(EditKind::Other);
        let output = change(&mut self.workspace);
        let blocks_after = block_ids(self);
        if blocks_after != blocks_before {
            let keyboard_page = self.sidebar_keyboard_page;
            let caret = match blocks_after.iter().position(|&id| id == caret_block) {
                Some(block_index) => Caret::new(block_index, self.pane.caret.offset),
                None => Caret::new(self.pane.caret.block.min(blocks_after.len() - 1), 0),
            };
            self.set_caret(caret, cx);
            self.sidebar_keyboard_page = keyboard_page;
        }
        output
    }

    /// Makes a row active and scrolls it into view.
    fn go_to_sidebar_row(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        self.activate_sidebar_row(page, cx);
        let row = self
            .sidebar_row_bounds
            .borrow()
            .iter()
            .find(|row| row.page == page)
            .map(|row| (row.bounds.top(), row.bounds.bottom()));
        if let Some((row_top, row_bottom)) = row {
            self.reveal_sidebar_range(row_top, row_bottom);
        }
    }

    /// Scrolls the list just enough to show this height of the window.
    fn reveal_sidebar_range(&self, top: Pixels, bottom: Pixels) {
        let viewport = self.sidebar_scroll.bounds();
        let shift = if top < viewport.top() {
            viewport.top() - top
        } else if bottom > viewport.bottom() {
            viewport.bottom() - bottom
        } else {
            return;
        };
        let offset = self.sidebar_scroll.offset();
        let lowest_offset = -self.sidebar_scroll.max_offset().y;
        let new_y = (offset.y + shift).clamp(lowest_offset, px(0.));
        self.sidebar_scroll.set_offset(point(offset.x, new_y));
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// Top-level pages a, b (with b1) and c, opened on a, with text in it.
    fn tree(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 4]) {
        let mut workspace = Workspace::new();
        let a = workspace.create_page("a");
        let b = workspace.create_page("b");
        let c = workspace.create_page("c");
        let b1 = workspace.create_sub_page(b, 1, "b1").unwrap();
        workspace.edit_page(a, |page| page.replace_text(1, 0..0, "text"));
        let (editor, cx) = open_editor_on(cx, workspace, a, Caret::new(1, 0));
        (editor, cx, [a, b, c, b1])
    }

    fn click_row(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let center = editor.read_with(cx, |editor, _| {
            let rows = editor.sidebar_row_bounds.borrow();
            rows.iter()
                .find(|row| row.page == page)
                .unwrap()
                .bounds
                .center()
        });
        cx.simulate_mouse_move(center, None, Modifiers::none());
        cx.simulate_click(center, Modifiers::none());
        cx.run_until_parked();
    }

    fn roots(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| editor.workspace.root_documents().to_vec())
    }

    fn active(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<DocumentId> {
        editor.read_with(cx, |editor, _| editor.sidebar_keyboard_target())
    }

    fn title(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) -> String {
        editor.read_with(cx, |editor, _| {
            editor.workspace.info(page).unwrap().title.clone()
        })
    }

    fn shift_click_row(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let center = editor.read_with(cx, |editor, _| {
            let rows = editor.sidebar_row_bounds.borrow();
            rows.iter()
                .find(|row| row.page == page)
                .unwrap()
                .bounds
                .center()
        });
        cx.simulate_mouse_move(center, None, Modifiers::none());
        cx.simulate_click(center, Modifiers::shift());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn shift_click_selects_a_range_and_delete_bins_it(cx: &mut TestAppContext) {
        let (editor, cx, pages) = tree(cx);
        let listed = roots(&editor, cx);
        click_row(&editor, listed[0], cx);
        shift_click_row(&editor, listed[2], cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.sidebar_selection, listed[..3]);
            assert_eq!(editor.history.current_document(), listed[0], "not opened");
        });
        shift_click_row(&editor, listed[1], cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.sidebar_selection, listed[..2]);
        });
        cx.simulate_keystrokes("delete");
        assert_eq!(roots(&editor, cx), listed[2..]);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(roots(&editor, cx), listed, "one undo brings them all back");
        assert!(!pages.is_empty());
    }

    #[gpui::test]
    fn a_click_or_escape_drops_the_selection(cx: &mut TestAppContext) {
        let (editor, cx, _) = tree(cx);
        let listed = roots(&editor, cx);
        let selected = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.sidebar_selection.len())
        };
        click_row(&editor, listed[0], cx);
        shift_click_row(&editor, listed[1], cx);
        assert_eq!(selected(&editor, cx), 2);
        cx.simulate_keystrokes("escape");
        assert_eq!(selected(&editor, cx), 0);
        click_row(&editor, listed[0], cx);
        shift_click_row(&editor, listed[1], cx);
        click_row(&editor, listed[1], cx);
        assert_eq!(selected(&editor, cx), 0);
    }

    #[gpui::test]
    fn a_click_makes_a_row_active_and_a_hover_does_not(cx: &mut TestAppContext) {
        let (editor, cx, [_, b, ..]) = tree(cx);
        assert_eq!(active(&editor, cx), None);
        click_row(&editor, b, cx);
        assert_eq!(active(&editor, cx), Some(b));
    }

    #[gpui::test]
    fn cmd_d_duplicates_the_active_page_and_undo_removes_it(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, _]) = tree(cx);
        click_row(&editor, b, cx);
        cx.simulate_keystrokes("secondary-d");
        let pages = roots(&editor, cx);
        assert_eq!(pages.len(), 4);
        assert_eq!((pages[0], pages[1], pages[3]), (a, b, c));
        assert_eq!(title(&editor, pages[2], cx), "b (copy)");
        assert_eq!(active(&editor, cx), Some(pages[2]));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(roots(&editor, cx), [a, b, c]);
    }

    #[gpui::test]
    fn cmd_c_then_cmd_v_pastes_the_page_after_the_active_row(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, _]) = tree(cx);
        click_row(&editor, a, cx);
        cx.simulate_keystrokes("secondary-c down down secondary-v");
        let pages = roots(&editor, cx);
        assert_eq!(pages.len(), 4);
        assert_eq!((pages[0], pages[1], pages[2]), (a, b, c));
        assert_eq!(title(&editor, pages[3], cx), "a (copy)");
    }

    #[gpui::test]
    fn cmd_v_pastes_other_clipboard_content_in_the_page(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, _]) = tree(cx);
        click_row(&editor, a, cx);
        cx.simulate_keystrokes("secondary-c");
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("hello ".to_string())));
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(roots(&editor, cx), [a, b, c]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[0].text, "ahello ");
        });
    }

    #[gpui::test]
    fn delete_moves_the_active_page_to_the_trash(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, _]) = tree(cx);
        click_row(&editor, b, cx);
        cx.simulate_keystrokes("backspace");
        assert_eq!(roots(&editor, cx), [a, c]);
        editor.read_with(cx, |editor, _| assert_eq!(editor.workspace.trash(), [b]));
    }

    #[gpui::test]
    fn cmd_d_duplicates_selected_blocks_even_with_an_active_row(cx: &mut TestAppContext) {
        let (editor, cx, [a, ..]) = tree(cx);
        click_row(&editor, a, cx);
        editor.update(cx, |editor, cx| editor.select_blocks(1, 1, cx));
        cx.simulate_keystrokes("secondary-d");
        assert_eq!(roots(&editor, cx).len(), 3, "no page copied");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[2].text, "text", "the block is");
        });
    }

    #[gpui::test]
    fn cmd_d_leaves_the_sidebar_alone_when_the_mouse_is_elsewhere(cx: &mut TestAppContext) {
        let (editor, cx, [a, ..]) = tree(cx);
        click_row(&editor, a, cx);
        let in_the_page = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            layout.position_for_index(0).unwrap()
        });
        cx.simulate_mouse_move(in_the_page, None, Modifiers::none());
        cx.simulate_keystrokes("secondary-d");
        assert_eq!(roots(&editor, cx).len(), 3);
    }

    #[gpui::test]
    fn typing_gives_the_keyboard_back_to_the_page(cx: &mut TestAppContext) {
        let (editor, cx, [a, ..]) = tree(cx);
        click_row(&editor, a, cx);
        cx.simulate_input("x");
        assert_eq!(active(&editor, cx), None);
        cx.simulate_keystrokes("secondary-d");
        assert_eq!(roots(&editor, cx).len(), 3, "Cmd+D is the page's again");
    }

    #[gpui::test]
    fn without_an_active_row_cmd_c_copies_the_page_text(cx: &mut TestAppContext) {
        let (editor, cx, [..]) = tree(cx);
        cx.simulate_keystrokes("shift-right shift-right secondary-c");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some("te"));
        assert_eq!(active(&editor, cx), None);
    }

    #[gpui::test]
    fn arrows_move_fold_and_enter_the_tree(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, b1]) = tree(cx);
        click_row(&editor, a, cx);
        cx.simulate_keystrokes("down");
        assert_eq!(active(&editor, cx), Some(b));
        cx.simulate_keystrokes("right");
        editor.read_with(cx, |editor, _| {
            assert!(editor.expanded_in_sidebar.contains(&b))
        });
        cx.simulate_keystrokes("right");
        assert_eq!(active(&editor, cx), Some(b1));
        cx.simulate_keystrokes("down");
        assert_eq!(active(&editor, cx), Some(c));
        cx.simulate_keystrokes("up left");
        assert_eq!(active(&editor, cx), Some(b), "from b1 to its parent");
        cx.simulate_keystrokes("left");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.expanded_in_sidebar.contains(&b))
        });
    }

    #[gpui::test]
    fn enter_opens_the_active_page_and_escape_leaves_the_tree(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, ..]) = tree(cx);
        click_row(&editor, a, cx);
        cx.simulate_keystrokes("down enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), b);
        });
        assert_eq!(active(&editor, cx), None);
        click_row(&editor, a, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(active(&editor, cx), None);
    }

    #[gpui::test]
    fn a_hidden_sidebar_does_not_take_the_keyboard(cx: &mut TestAppContext) {
        let (editor, cx, [a, ..]) = tree(cx);
        click_row(&editor, a, cx);
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion.toggle_pinned();
            cx.notify();
        });
        assert_eq!(active(&editor, cx), None);
    }

    #[gpui::test]
    fn a_copy_arriving_in_the_open_page_keeps_the_cursor_on_its_block(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let parent = workspace.create_page("parent");
        let sub_page = workspace.create_sub_page(parent, 1, "sub").unwrap();
        workspace.edit_page(parent, |page| {
            page.blocks.push(atelier_core::Block::new(
                atelier_core::BlockKind::Paragraph,
                "after",
            ));
        });
        let (editor, cx) = open_editor_on(cx, workspace, parent, Caret::new(2, 3));
        editor.update(cx, |editor, cx| {
            editor.expanded_in_sidebar.insert(parent);
            cx.notify();
        });
        click_row(&editor, sub_page, cx);
        editor.update(cx, |editor, cx| {
            editor.open_document(parent, cx);
            editor.set_caret(Caret::new(2, 3), cx);
            editor.activate_sidebar_row(sub_page, cx);
        });
        cx.simulate_keystrokes("secondary-d");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(3, 3));
            assert_eq!(editor.page().blocks[3].text, "after");
        });
    }
}
