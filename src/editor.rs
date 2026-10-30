//! The block editor (phase 0 prototype).
//!
//! - One [`Editor`] owns the [`Page`] being edited and receives every keyboard
//!   and text input event for the whole page. The cursor ([`Caret`]) lives in
//!   one block at a time; a selection never spans several blocks (yet).
//! - The editor contains **no editing rules**: when the user presses Enter, it
//!   calls [`Page::split`] from `atelier-core` and moves the cursor where the
//!   core says. This file is only about input and drawing.
//! - Each block is drawn as wrapped text ([`StyledText`]) with a transparent
//!   [`canvas`] on top. The canvas runs right after the text has been laid
//!   out, so it knows where every character is: it draws the cursor, and
//!   saves the layout so that mouse clicks, Up/Down arrows and the IME popup
//!   can turn pixels into text offsets.
//! - The core counts text positions in UTF-8 bytes; the operating system's
//!   text input (IME) counts in UTF-16 units. The "IME" section at the bottom
//!   converts between the two.

use std::{cell::RefCell, ops::Range, rc::Rc};

use atelier_core::{
    Block, BlockKind, Caret, Page, next_boundary, next_word_end, previous_boundary,
    previous_word_start,
};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, FocusHandle, Focusable, Font, Hsla, KeyBinding, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString,
    StrikethroughStyle, StyledText, TextLayout, TextRun, UTF16Selection, UnderlineStyle, Window,
    actions, anchored, canvas, deferred, div, fill, font, point, prelude::*, px, size,
};

use crate::theme;

actions!(
    editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        BlockStart,
        BlockEnd,
        SelectToBlockStart,
        SelectToBlockEnd,
        SelectAll,
        Enter,
        Escape,
        Copy,
        Cut,
        Paste,
        ToggleTodo,
        TurnIntoText,
        TurnIntoHeading1,
        TurnIntoHeading2,
        TurnIntoHeading3,
        TurnIntoTodo,
        TurnIntoBulleted,
        TurnIntoNumbered,
        TurnIntoToggle,
        ShowCharacterPalette,
    ]
);

/// Registers the editor's keyboard shortcuts.
///
/// Shortcuts use Cmd on macOS and Ctrl elsewhere; word-by-word movement uses
/// Option on macOS and Ctrl elsewhere. They only apply inside the `"Editor"`
/// key context (see [`Editor`]'s `render`).
///
/// Later, every command will live in a single command registry (name,
/// shortcut, icon) so that menus, the command palette and hover tooltips are
/// generated from one place, as planned in `architecture/desktop-interface.md`
/// (docs repository).
pub fn bind_keys(cx: &mut App) {
    let (command_key, word_key) = if cfg!(target_os = "macos") {
        ("cmd", "alt")
    } else {
        ("ctrl", "ctrl")
    };
    let editor_context = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, editor_context),
        KeyBinding::new("delete", Delete, editor_context),
        KeyBinding::new("left", Left, editor_context),
        KeyBinding::new("right", Right, editor_context),
        KeyBinding::new("up", Up, editor_context),
        KeyBinding::new("down", Down, editor_context),
        KeyBinding::new("shift-left", SelectLeft, editor_context),
        KeyBinding::new("shift-right", SelectRight, editor_context),
        KeyBinding::new(&format!("{word_key}-left"), WordLeft, editor_context),
        KeyBinding::new(&format!("{word_key}-right"), WordRight, editor_context),
        KeyBinding::new(
            &format!("{word_key}-shift-left"),
            SelectWordLeft,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{word_key}-shift-right"),
            SelectWordRight,
            editor_context,
        ),
        KeyBinding::new("home", BlockStart, editor_context),
        KeyBinding::new("end", BlockEnd, editor_context),
        KeyBinding::new(&format!("{command_key}-left"), BlockStart, editor_context),
        KeyBinding::new(&format!("{command_key}-right"), BlockEnd, editor_context),
        KeyBinding::new(
            &format!("{command_key}-shift-left"),
            SelectToBlockStart,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-shift-right"),
            SelectToBlockEnd,
            editor_context,
        ),
        KeyBinding::new(&format!("{command_key}-a"), SelectAll, editor_context),
        KeyBinding::new("enter", Enter, editor_context),
        KeyBinding::new("escape", Escape, editor_context),
        KeyBinding::new(&format!("{command_key}-c"), Copy, editor_context),
        KeyBinding::new(&format!("{command_key}-x"), Cut, editor_context),
        KeyBinding::new(&format!("{command_key}-v"), Paste, editor_context),
        KeyBinding::new(&format!("{command_key}-enter"), ToggleTodo, editor_context),
        // "Turn into…": same shortcuts as Notion.
        KeyBinding::new(
            &format!("{command_key}-alt-0"),
            TurnIntoText,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-1"),
            TurnIntoHeading1,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-2"),
            TurnIntoHeading2,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-3"),
            TurnIntoHeading3,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-4"),
            TurnIntoTodo,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-5"),
            TurnIntoBulleted,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-6"),
            TurnIntoNumbered,
            editor_context,
        ),
        KeyBinding::new(
            &format!("{command_key}-alt-7"),
            TurnIntoToggle,
            editor_context,
        ),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, editor_context),
    ]);
}

/// Text layout of each block from the last frame (`None` for a divider).
///
/// Shared between the editor and the paint step of each block: painting fills
/// it, and the mouse and arrow-key handlers read it to convert between pixel
/// positions and text offsets.
type BlockLayouts = Rc<RefCell<Vec<Option<TextLayout>>>>;

/// State of the `/` menu while it is open.
struct SlashMenu {
    /// Block where `/` was typed.
    block_index: usize,
    /// Byte offset of the `/` character. The text between it and the cursor
    /// is the search query (`/tod` → `"tod"`).
    slash_offset: usize,
    /// Position of the highlighted item in the filtered list.
    highlighted_item: usize,
}

/// The editor of one page: owns the page, the cursor and the selection.
pub struct Editor {
    /// The document being edited. Every change goes through its methods.
    page: Page,
    /// Tells whether the editor has keyboard focus.
    focus_handle: FocusHandle,
    /// Where the cursor is (block + byte offset).
    caret: Caret,
    /// Other end of the selection, in the cursor's block. When it equals
    /// `caret.offset`, nothing is selected.
    selection_anchor: usize,
    /// Text being composed by the IME (dead keys for accents, Japanese
    /// input…). It is shown underlined until the user confirms it.
    marked_range: Option<Range<usize>>,
    /// Horizontal position kept during a series of Up/Down presses, so the
    /// cursor doesn't drift left when crossing short lines.
    preferred_x: Option<Pixels>,
    /// True while the mouse button is held down for a drag selection.
    is_selecting: bool,
    /// The `/` menu, when open.
    slash_menu: Option<SlashMenu>,
    /// Layout of each block from the last frame.
    block_layouts: BlockLayouts,
    /// Scroll position of the page.
    scroll_handle: ScrollHandle,
}

impl Editor {
    /// Creates an editor for `page`, with the cursor at the end of the title.
    pub fn new(page: Page, cx: &mut Context<Self>) -> Self {
        let caret = Caret::new(0, page.blocks[0].text.len());
        Self {
            page,
            focus_handle: cx.focus_handle(),
            caret,
            selection_anchor: caret.offset,
            marked_range: None,
            preferred_x: None,
            is_selecting: false,
            slash_menu: None,
            block_layouts: Rc::default(),
            scroll_handle: ScrollHandle::new(),
        }
    }

    // --- State helpers ------------------------------------------------------

    /// Text of the block that holds the cursor.
    fn caret_block_text(&self) -> &str {
        &self.page.blocks[self.caret.block].text
    }

    /// Selected byte range in the cursor's block (empty if no selection).
    fn selected_range(&self) -> Range<usize> {
        let start = self.selection_anchor.min(self.caret.offset);
        let end = self.selection_anchor.max(self.caret.offset);
        start..end
    }

    /// Layout of a block from the last frame, if it was drawn.
    fn block_layout(&self, block_index: usize) -> Option<TextLayout> {
        self.block_layouts
            .borrow()
            .get(block_index)
            .cloned()
            .flatten()
    }

    /// Moves the cursor and clears the selection. This is the one place that
    /// resets transient state (IME composition, preferred column, `/` menu).
    fn set_caret(&mut self, caret: Caret, cx: &mut Context<Self>) {
        self.caret = caret;
        self.selection_anchor = caret.offset;
        self.marked_range = None;
        self.preferred_x = None;
        self.refresh_slash_menu();
        cx.notify();
    }

    /// Moves only the cursor end of the selection (Shift+arrow, mouse drag);
    /// the anchor stays where it was.
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.caret.offset = offset;
        self.preferred_x = None;
        self.refresh_slash_menu();
        cx.notify();
    }

    /// Nearest block above `block_index` that can hold the cursor (skips
    /// dividers).
    fn previous_text_block(&self, block_index: usize) -> Option<usize> {
        (0..block_index)
            .rev()
            .find(|&index| self.page.blocks[index].kind.has_text())
    }

    /// Nearest block below `block_index` that can hold the cursor (skips
    /// dividers).
    fn next_text_block(&self, block_index: usize) -> Option<usize> {
        (block_index + 1..self.page.blocks.len())
            .find(|&index| self.page.blocks[index].kind.has_text())
    }

    /// Deletes the selected text. Returns `true` if there was a selection.
    fn delete_selection(&mut self) -> bool {
        let selected_range = self.selected_range();
        if selected_range.is_empty() {
            return false;
        }
        if let Some(caret) = self.page.replace_text(self.caret.block, selected_range, "") {
            self.caret = caret;
        }
        self.selection_anchor = self.caret.offset;
        true
    }

    // --- Cursor movement ----------------------------------------------------
    //
    // Each method below runs when the matching shortcut is pressed.

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            self.set_caret(Caret::new(self.caret.block, selected_range.start), cx);
        } else if self.caret.offset > 0 {
            let offset = previous_boundary(self.caret_block_text(), self.caret.offset);
            self.set_caret(Caret::new(self.caret.block, offset), cx);
        } else if let Some(previous_index) = self.previous_text_block(self.caret.block) {
            let end = self.page.blocks[previous_index].text.len();
            self.set_caret(Caret::new(previous_index, end), cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            self.set_caret(Caret::new(self.caret.block, selected_range.end), cx);
        } else if self.caret.offset < self.caret_block_text().len() {
            let offset = next_boundary(self.caret_block_text(), self.caret.offset);
            self.set_caret(Caret::new(self.caret.block, offset), cx);
        } else if let Some(next_index) = self.next_text_block(self.caret.block) {
            self.set_caret(Caret::new(next_index, 0), cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let offset = previous_boundary(self.caret_block_text(), self.caret.offset);
        self.select_to(offset, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let offset = next_boundary(self.caret_block_text(), self.caret.offset);
        self.select_to(offset, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret.offset == 0 {
            return self.left(&Left, window, cx);
        }
        let offset = previous_word_start(self.caret_block_text(), self.caret.offset);
        self.set_caret(Caret::new(self.caret.block, offset), cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret.offset == self.caret_block_text().len() {
            return self.right(&Right, window, cx);
        }
        let offset = next_word_end(self.caret_block_text(), self.caret.offset);
        self.set_caret(Caret::new(self.caret.block, offset), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let offset = previous_word_start(self.caret_block_text(), self.caret.offset);
        self.select_to(offset, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let offset = next_word_end(self.caret_block_text(), self.caret.offset);
        self.select_to(offset, cx);
    }

    fn block_start(&mut self, _: &BlockStart, _: &mut Window, cx: &mut Context<Self>) {
        self.set_caret(Caret::new(self.caret.block, 0), cx);
    }

    fn block_end(&mut self, _: &BlockEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.caret_block_text().len();
        self.set_caret(Caret::new(self.caret.block, end), cx);
    }

    fn select_to_block_start(
        &mut self,
        _: &SelectToBlockStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, cx);
    }

    fn select_to_block_end(
        &mut self,
        _: &SelectToBlockEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.caret_block_text().len(), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selection_anchor = 0;
        self.select_to(self.caret_block_text().len(), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(slash_menu) = &mut self.slash_menu {
            slash_menu.highlighted_item = slash_menu.highlighted_item.saturating_sub(1);
            return cx.notify();
        }
        self.move_vertically(false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.slash_menu.is_some() {
            let item_count = self.slash_menu_items().len();
            if let Some(slash_menu) = &mut self.slash_menu {
                slash_menu.highlighted_item =
                    (slash_menu.highlighted_item + 1).min(item_count.saturating_sub(1));
            }
            return cx.notify();
        }
        self.move_vertically(true, cx);
    }

    /// Up/Down arrows. Moves to the next visual line inside the block when
    /// the text wraps over several lines, otherwise to the neighbouring block,
    /// keeping the same horizontal position (like every text editor).
    ///
    /// It works on pixels: take the cursor's position on screen, aim half a
    /// line above or one and a half lines below, and ask the layout which
    /// character is there.
    fn move_vertically(&mut self, moving_down: bool, cx: &mut Context<Self>) {
        let block_index = self.caret.block;
        let Some(layout) = self.block_layout(block_index) else {
            return;
        };
        let Some(caret_position) = layout.position_for_index(self.caret.offset) else {
            return;
        };
        let line_height = layout.line_height();
        let target_x = self.preferred_x.unwrap_or(caret_position.x);
        let block_bounds = layout.bounds();
        let target_y = if moving_down {
            caret_position.y + line_height * 1.5
        } else {
            caret_position.y - line_height * 0.5
        };

        let target_inside_block = target_y > block_bounds.top() && target_y < block_bounds.bottom();
        let new_caret = if target_inside_block {
            let offset = self.offset_at_position(block_index, point(target_x, target_y));
            Caret::new(block_index, offset)
        } else {
            let neighbour = if moving_down {
                self.next_text_block(block_index)
            } else {
                self.previous_text_block(block_index)
            };
            match neighbour {
                Some(neighbour_index) => {
                    let neighbour_line_y = self.block_layout(neighbour_index).map(|neighbour| {
                        let neighbour_bounds = neighbour.bounds();
                        if moving_down {
                            neighbour_bounds.top() + neighbour.line_height() * 0.5
                        } else {
                            neighbour_bounds.bottom() - neighbour.line_height() * 0.5
                        }
                    });
                    let offset = neighbour_line_y
                        .map(|line_y| {
                            self.offset_at_position(neighbour_index, point(target_x, line_y))
                        })
                        .unwrap_or(0);
                    Caret::new(neighbour_index, offset)
                }
                // Already on the first or last line of the page: go to the
                // start or the end of the block.
                None if moving_down => Caret::new(block_index, self.caret_block_text().len()),
                None => Caret::new(block_index, 0),
            }
        };
        self.set_caret(new_caret, cx);
        self.preferred_x = Some(target_x);
    }

    // --- Editing ------------------------------------------------------------
    //
    // Typing itself arrives through the IME handler at the bottom of the file
    // (`replace_text_in_range`). The handlers below cover special keys.

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selection() {
            // The selection was the thing to delete.
        } else if self.caret.offset == 0 {
            match self.page.backspace_at_start(self.caret.block) {
                Some(new_caret) => self.caret = new_caret,
                None => return,
            }
        } else {
            let start = previous_boundary(self.caret_block_text(), self.caret.offset);
            if let Some(new_caret) =
                self.page
                    .replace_text(self.caret.block, start..self.caret.offset, "")
            {
                self.caret = new_caret;
            }
        }
        self.set_caret(self.caret, cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selection() {
            // The selection was the thing to delete.
        } else if self.caret.offset == self.caret_block_text().len() {
            match self.page.delete_at_end(self.caret.block) {
                Some(new_caret) => self.caret = new_caret,
                None => return,
            }
        } else {
            let end = next_boundary(self.caret_block_text(), self.caret.offset);
            if let Some(new_caret) =
                self.page
                    .replace_text(self.caret.block, self.caret.offset..end, "")
            {
                self.caret = new_caret;
            }
        }
        self.set_caret(self.caret, cx);
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if self.slash_menu.is_some() {
            return self.confirm_slash_menu(None, cx);
        }
        self.delete_selection();
        let new_caret = self.page.split(self.caret);
        self.set_caret(new_caret, cx);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        // First Escape closes the `/` menu; otherwise it clears the selection.
        if self.slash_menu.take().is_none() {
            self.selection_anchor = self.caret.offset;
        }
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            let selected_text = self.caret_block_text()[selected_range].to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(selected_text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        if self.delete_selection() {
            self.set_caret(self.caret, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pasted_text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &pasted_text, window, cx);
        }
    }

    fn toggle_todo(&mut self, _: &ToggleTodo, _: &mut Window, cx: &mut Context<Self>) {
        self.page.toggle_todo(self.caret.block);
        cx.notify();
    }

    /// "Turn into…" shortcuts (Cmd+Option+0…7). The cursor stays in place,
    /// except for a divider, which sends it to the new paragraph below.
    fn turn_into(&mut self, new_kind: BlockKind, cx: &mut Context<Self>) {
        match self.page.turn_into(self.caret.block, new_kind) {
            Some(new_caret) if new_kind == BlockKind::Divider => self.set_caret(new_caret, cx),
            Some(_) => cx.notify(),
            // The title can't change type: nothing happened.
            None => {}
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    // --- The `/` menu ---------------------------------------------------------
    //
    // Typing `/` opens a menu of block types. Typing more letters filters it
    // (`/tit` → headings), arrows move the highlight, Enter applies it.

    /// Text typed after the `/`, used to filter the menu.
    fn slash_menu_query(&self) -> Option<&str> {
        let slash_menu = self.slash_menu.as_ref()?;
        self.caret_block_text()
            .get(slash_menu.slash_offset + 1..self.caret.offset)
    }

    /// Block types matching the current query, in menu order.
    fn slash_menu_items(&self) -> Vec<BlockKind> {
        let query = self.slash_menu_query().unwrap_or("").to_lowercase();
        BlockKind::MENU
            .into_iter()
            .filter(|kind| {
                query.is_empty()
                    || kind.label().to_lowercase().contains(&query)
                    || kind.keywords().contains(&query)
            })
            .collect()
    }

    /// Closes the `/` menu when it no longer makes sense: the cursor left it,
    /// the `/` was deleted, or nothing matches the query any more.
    fn refresh_slash_menu(&mut self) {
        let Some(slash_menu) = &self.slash_menu else {
            return;
        };
        let slash_offset = slash_menu.slash_offset;
        let still_valid = slash_menu.block_index == self.caret.block
            && self.caret.offset > slash_offset
            && self.caret_block_text().get(slash_offset..slash_offset + 1) == Some("/")
            && !self.slash_menu_items().is_empty();
        if still_valid {
            let item_count = self.slash_menu_items().len();
            if let Some(slash_menu) = &mut self.slash_menu {
                slash_menu.highlighted_item = slash_menu.highlighted_item.min(item_count - 1);
            }
        } else {
            self.slash_menu = None;
        }
    }

    /// Applies the chosen menu item (`clicked_item`, or the highlighted one).
    /// The `/query` text is removed; an empty block changes type, a block with
    /// text gets a new block of that type below it (as in Notion).
    fn confirm_slash_menu(&mut self, clicked_item: Option<usize>, cx: &mut Context<Self>) {
        let items = self.slash_menu_items();
        let Some(slash_menu) = self.slash_menu.take() else {
            return;
        };
        let Some(&chosen_kind) = items.get(clicked_item.unwrap_or(slash_menu.highlighted_item))
        else {
            return;
        };
        let block_index = slash_menu.block_index;
        self.page
            .replace_text(block_index, slash_menu.slash_offset..self.caret.offset, "");
        let caret_after_change = if self.page.blocks[block_index].text.is_empty() {
            match self.page.turn_into(block_index, chosen_kind) {
                Some(new_caret) if chosen_kind == BlockKind::Divider => Some(new_caret),
                Some(_) => Some(Caret::new(block_index, 0)),
                // An empty title can't change type: add the block below it.
                None => self.page.insert_block_after(block_index, chosen_kind),
            }
        } else {
            self.page.insert_block_after(block_index, chosen_kind)
        };
        // Whatever happened, the `/query` text is gone: put the cursor where
        // the core says, or back where the `/` was.
        let fallback = Caret::new(block_index, slash_menu.slash_offset);
        self.set_caret(caret_after_change.unwrap_or(fallback), cx);
    }

    // --- Mouse -----------------------------------------------------------------

    /// Text offset of the character closest to a point on screen, inside a
    /// given block. Points above or below the block are clamped to its first
    /// or last line, which is what a drag selection needs.
    fn offset_at_position(&self, block_index: usize, position: Point<Pixels>) -> usize {
        let Some(layout) = self.block_layout(block_index) else {
            return 0;
        };
        let block_bounds = layout.bounds();
        let clamped_y = if position.y < block_bounds.top() {
            block_bounds.top()
        } else if position.y >= block_bounds.bottom() {
            block_bounds.bottom() - px(1.)
        } else {
            position.y
        };
        let offset = layout
            .index_for_position(point(position.x, clamped_y))
            .unwrap_or_else(|closest_offset| closest_offset);
        // An empty block shows placeholder text: clamp to the real text.
        offset.min(self.page.blocks[block_index].text.len())
    }

    /// Mouse press on a block: 1 click places the cursor (Shift extends the
    /// selection), 2 clicks select a word, 3 clicks select the whole block.
    fn on_block_mouse_down(
        &mut self,
        block_index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        if !self.page.blocks[block_index].kind.has_text() {
            return;
        }
        let clicked_offset = self.offset_at_position(block_index, event.position);
        let text = &self.page.blocks[block_index].text;
        self.is_selecting = true;
        match event.click_count {
            2 => {
                let word_start = previous_word_start(text, next_boundary(text, clicked_offset));
                let word_end = next_word_end(text, word_start);
                self.set_caret(Caret::new(block_index, word_end), cx);
                self.selection_anchor = word_start;
            }
            click_count if click_count >= 3 => {
                let text_end = text.len();
                self.set_caret(Caret::new(block_index, text_end), cx);
                self.selection_anchor = 0;
            }
            _ if event.modifiers.shift && block_index == self.caret.block => {
                self.select_to(clicked_offset, cx)
            }
            _ => self.set_caret(Caret::new(block_index, clicked_offset), cx),
        }
    }

    /// Extends the selection while dragging with the button held down.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting && event.pressed_button == Some(MouseButton::Left) {
            let offset = self.offset_at_position(self.caret.block, event.position);
            if offset != self.caret.offset {
                self.select_to(offset, cx);
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    /// Click in the empty area below the last block. Like Notion, this puts
    /// the cursor in an empty paragraph at the end, creating it if needed.
    fn on_tail_mouse_down(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        let last_block = self
            .page
            .blocks
            .last()
            .expect("a page always has its title");
        let last_is_empty_paragraph =
            last_block.kind == BlockKind::Paragraph && last_block.text.is_empty();
        if !last_is_empty_paragraph {
            self.page.blocks.push(Block::new(BlockKind::Paragraph, ""));
        }
        self.set_caret(Caret::new(self.page.blocks.len() - 1, 0), cx);
    }

    // --- Drawing -------------------------------------------------------------

    /// Builds the elements of one block: an optional marker (bullet, number,
    /// checkbox, arrow, icon), the text, the transparent canvas that draws
    /// the cursor, and the `/` menu when it is open in this block.
    fn render_block(
        &self,
        block_index: usize,
        editor_focused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page.blocks[block_index];
        let kind = block.kind;

        if kind == BlockKind::Divider {
            return div()
                .py(px(11.))
                .child(div().h(px(1.)).w_full().bg(theme::border()))
                .into_any_element();
        }

        let metrics = theme::metrics(kind);
        let has_caret = editor_focused && block_index == self.caret.block;
        let is_ticked_todo = matches!(kind, BlockKind::Todo { checked: true });

        let (displayed_text, text_color): (SharedString, _) = if block.text.is_empty() {
            (placeholder(kind, has_caret).into(), theme::placeholder())
        } else if is_ticked_todo {
            (block.text.clone().into(), theme::text_muted())
        } else {
            (block.text.clone().into(), theme::text())
        };

        let mut block_font = font(window.text_style().font_family.clone());
        block_font.weight = metrics.weight;
        let shows_real_text = has_caret && !block.text.is_empty();
        let runs = text_runs(
            displayed_text.len(),
            block_font,
            text_color,
            shows_real_text.then(|| self.selected_range()),
            shows_real_text.then(|| self.marked_range.clone()).flatten(),
            is_ticked_todo,
        );
        let styled_text = StyledText::new(displayed_text).with_runs(runs);

        // The canvas is placed after the text, so it is processed once the
        // text has been laid out: the layout is ready to use when it paints.
        let text_layout = styled_text.layout().clone();
        let block_layouts = self.block_layouts.clone();
        let draws_caret = has_caret && self.selected_range().is_empty();
        let caret_offset = self.caret.offset;
        let focus_handle = self.focus_handle.clone();
        let editor = cx.entity();
        let caret_overlay = canvas(
            move |_, _, _| {
                if let Some(saved_layout) = block_layouts.borrow_mut().get_mut(block_index) {
                    *saved_layout = Some(text_layout.clone());
                }
                text_layout
            },
            move |bounds, text_layout, window, cx| {
                if has_caret {
                    window.handle_input(
                        &focus_handle,
                        ElementInputHandler::new(bounds, editor),
                        cx,
                    );
                }
                if draws_caret
                    && let Some(caret_position) = text_layout.position_for_index(caret_offset)
                {
                    let caret_height = text_layout.line_height() - px(4.);
                    let caret_origin = point(caret_position.x, caret_position.y + px(2.));
                    window.paint_quad(fill(
                        Bounds::new(caret_origin, size(px(2.), caret_height)),
                        theme::caret(),
                    ));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let text_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(styled_text)
            .child(caret_overlay);

        let row = div()
            .flex()
            .flex_row()
            .text_size(metrics.font_size)
            .line_height(metrics.line_height)
            .when_some(
                self.render_marker(block_index, kind, metrics.line_height, cx),
                |row, marker| row.child(marker),
            )
            .child(text_area)
            .when(kind == BlockKind::Quote, |row| {
                row.border_l_3().border_color(theme::text()).pl(px(14.))
            })
            .when(kind == BlockKind::Callout, |row| {
                row.bg(theme::callout_background())
                    .rounded(px(4.))
                    .px(px(12.))
                    .py(px(12.))
            });

        div()
            .id(("block", block_index))
            .pt(metrics.space_above + px(1.))
            .pb(px(1.))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event, window, cx| {
                    editor.on_block_mouse_down(block_index, event, window, cx)
                }),
            )
            .child(row)
            .when(has_caret && self.slash_menu.is_some(), |block_element| {
                block_element.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_slash_menu(cx)),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element()
    }

    /// Left gutter of a block: bullet, number, checkbox, toggle arrow or
    /// callout icon. `None` for block types without one.
    fn render_marker(
        &self,
        block_index: usize,
        kind: BlockKind,
        line_height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let gutter = || {
            div()
                .w(px(theme::MARKER_WIDTH))
                .h(line_height)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
        };
        match kind {
            BlockKind::Bulleted => Some(gutter().child("•").into_any_element()),
            BlockKind::Numbered => Some(
                gutter()
                    .child(format!("{}.", self.page.list_number(block_index)))
                    .into_any_element(),
            ),
            BlockKind::Todo { checked } => Some(
                gutter()
                    .child(self.render_checkbox(block_index, checked, cx))
                    .into_any_element(),
            ),
            // Folding comes with nested blocks; for now the arrow only shows
            // what kind of block this is.
            BlockKind::Toggle => Some(
                gutter()
                    .text_color(theme::text_muted())
                    .child("▸")
                    .into_any_element(),
            ),
            BlockKind::Callout => Some(gutter().child("💡").into_any_element()),
            BlockKind::Title
            | BlockKind::Paragraph
            | BlockKind::Heading1
            | BlockKind::Heading2
            | BlockKind::Heading3
            | BlockKind::Heading4
            | BlockKind::Quote
            | BlockKind::Divider => None,
        }
    }

    /// The clickable checkbox of a to-do.
    fn render_checkbox(
        &self,
        block_index: usize,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(("todo", block_index))
            .size(px(16.))
            .rounded(px(3.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .line_height(px(16.))
            .cursor(CursorStyle::PointingHand)
            .map(|checkbox| {
                if checked {
                    checkbox
                        .bg(theme::accent())
                        .text_color(theme::surface())
                        .child("✓")
                } else {
                    checkbox
                        .border_1()
                        .border_color(theme::text())
                        .hover(|style| style.bg(theme::hover()))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _, _, cx| {
                    // Ticking the box must not also move the cursor.
                    cx.stop_propagation();
                    editor.page.toggle_todo(block_index);
                    cx.notify();
                }),
            )
    }

    /// The floating `/` menu. The caller wraps it in `deferred(anchored(…))`
    /// so it is painted above the following blocks.
    fn render_slash_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let highlighted_item = self
            .slash_menu
            .as_ref()
            .map_or(0, |slash_menu| slash_menu.highlighted_item);
        div()
            .id("slash-menu")
            .occlude()
            .mt(px(4.))
            .w(px(280.))
            .py(px(6.))
            .bg(theme::surface())
            .rounded(px(8.))
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::text())
            .child(
                div()
                    .px(px(14.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("Basic blocks"),
            )
            .children(
                self.slash_menu_items()
                    .into_iter()
                    .enumerate()
                    .map(|(item_index, kind)| {
                        div()
                            .id(("slash-item", item_index))
                            .mx(px(4.))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .flex()
                            .justify_between()
                            .cursor(CursorStyle::PointingHand)
                            .when(item_index == highlighted_item, |item| {
                                item.bg(theme::hover())
                            })
                            .hover(|style| style.bg(theme::hover()))
                            .child(kind.label())
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(kind.markdown_shortcut().unwrap_or_default()),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |editor, _, _, cx| {
                                    cx.stop_propagation();
                                    editor.confirm_slash_menu(Some(item_index), cx);
                                }),
                            )
                    }),
            )
    }
}

/// Splits a block's text into styled runs: stretches of text sharing one
/// style. The text is cut wherever the style changes: the selection gets a
/// background color, IME composition is underlined, and a ticked to-do is
/// struck through.
fn text_runs(
    text_length: usize,
    font: Font,
    color: Hsla,
    selected_range: Option<Range<usize>>,
    marked_range: Option<Range<usize>>,
    struck_through: bool,
) -> Vec<TextRun> {
    let mut style_changes = vec![0, text_length];
    for range in selected_range.iter().chain(marked_range.iter()) {
        style_changes.extend([range.start.min(text_length), range.end.min(text_length)]);
    }
    style_changes.sort_unstable();
    style_changes.dedup();
    style_changes
        .windows(2)
        .map(|run_bounds| {
            let run_start = run_bounds[0];
            let starts_inside = |range: &Option<Range<usize>>| {
                range
                    .as_ref()
                    .is_some_and(|range| range.contains(&run_start))
            };
            TextRun {
                len: run_bounds[1] - run_start,
                font: font.clone(),
                color,
                background_color: starts_inside(&selected_range).then(theme::selection),
                underline: starts_inside(&marked_range).then(|| UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: struck_through.then(|| StrikethroughStyle {
                    color: Some(color),
                    thickness: px(1.),
                }),
            }
        })
        .collect()
}

/// Grey hint shown in an empty block. Only the title always shows one;
/// other blocks show it only when they hold the cursor, like Notion.
fn placeholder(kind: BlockKind, has_caret: bool) -> &'static str {
    match kind {
        BlockKind::Title => "Untitled",
        _ if !has_caret => "",
        BlockKind::Paragraph => "Write, or type \"/\" for commands…",
        BlockKind::Heading1 => "Heading 1",
        BlockKind::Heading2 => "Heading 2",
        BlockKind::Heading3 => "Heading 3",
        BlockKind::Heading4 => "Heading 4",
        BlockKind::Bulleted | BlockKind::Numbered => "List",
        BlockKind::Todo { .. } => "To-do",
        BlockKind::Toggle => "Toggle",
        BlockKind::Quote => "Quote",
        BlockKind::Callout => "Type something…",
        BlockKind::Divider => "",
    }
}

// --- IME (system text input) -----------------------------------------------
//
// The operating system doesn't send "the user typed é". It asks the focused
// editor questions ("what text is around the cursor?", "where on screen is
// this character?") and gives orders ("replace this range", "mark this text
// as being composed"). This is how accents, emoji and Japanese input work.
// All ranges in these exchanges are in UTF-16 units.

impl Editor {
    /// Converts a UTF-8 byte offset in the cursor's block to UTF-16 units.
    fn offset_to_utf16(&self, offset: usize) -> usize {
        let text = self.caret_block_text();
        text[..offset.min(text.len())].encode_utf16().count()
    }

    /// Converts a UTF-16 offset in the cursor's block to a UTF-8 byte offset.
    fn utf16_to_offset(&self, utf16_offset: usize) -> usize {
        let mut utf16_count = 0;
        for (byte_offset, character) in self.caret_block_text().char_indices() {
            if utf16_count >= utf16_offset {
                return byte_offset;
            }
            utf16_count += character.len_utf16();
        }
        self.caret_block_text().len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, utf16_range: &Range<usize>) -> Range<usize> {
        self.utf16_to_offset(utf16_range.start)..self.utf16_to_offset(utf16_range.end)
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.caret_block_text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range()),
            reversed: self.caret.offset < self.selection_anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|marked_range| self.range_to_utf16(marked_range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked_range = None;
    }

    /// Called for every normal keystroke and for paste: replaces a range (or
    /// the selection) with `new_text`. Also where Markdown shortcuts and the
    /// `/` menu are triggered.
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|utf16_range| self.range_from_utf16(&utf16_range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range());
        // The core refuses text in blocks that can't hold any: nothing to do.
        let Some(caret_after_typing) =
            self.page
                .replace_text(self.caret.block, range.clone(), new_text)
        else {
            return;
        };
        // Markdown shortcuts are checked after every insertion: the core only
        // reacts to an exact shortcut (`# `, `---`…) at the start of a paragraph.
        let new_caret = self
            .page
            .apply_markdown_shortcut(caret_after_typing)
            .unwrap_or(caret_after_typing);
        if new_text == "/" {
            self.slash_menu = Some(SlashMenu {
                block_index: new_caret.block,
                slash_offset: range.start,
                highlighted_item: 0,
            });
        }
        self.set_caret(new_caret, cx);
    }

    /// Called while the IME is composing: the text is inserted but stays
    /// "marked" (underlined) until confirmed or replaced.
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.page.blocks[self.caret.block].kind.has_text() {
            return;
        }
        let range = range_utf16
            .map(|utf16_range| self.range_from_utf16(&utf16_range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range());
        self.page
            .replace_text(self.caret.block, range.clone(), new_text);
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());

        // The selection suggested by the IME is relative to the composed text.
        let selected_in_composition = new_selected_range_utf16
            .map(|selected_utf16| {
                let composed_utf16: Vec<u16> = new_text.encode_utf16().collect();
                let utf16_to_bytes = |utf16_units: usize| {
                    let prefix = &composed_utf16[..utf16_units.min(composed_utf16.len())];
                    String::from_utf16_lossy(prefix).len()
                };
                range.start + utf16_to_bytes(selected_utf16.start)
                    ..range.start + utf16_to_bytes(selected_utf16.end)
            })
            .unwrap_or(range.start + new_text.len()..range.start + new_text.len());
        self.selection_anchor = selected_in_composition.start;
        self.caret.offset = selected_in_composition.end;
        cx.notify();
    }

    /// Screen rectangle of a text range, used to place the IME candidate
    /// window right under the text being composed.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.block_layout(self.caret.block)?;
        let range = self.range_from_utf16(&range_utf16);
        let start = layout.position_for_index(range.start)?;
        let end = layout.position_for_index(range.end).unwrap_or(start);
        Some(Bounds::from_corners(
            start,
            point(end.x.max(start.x), start.y + layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_at_position(self.caret.block, position);
        Some(self.offset_to_utf16(offset))
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Builds the whole window content on every frame.
impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let block_count = self.page.blocks.len();
        *self.block_layouts.borrow_mut() = vec![None; block_count];
        let editor_focused = self.focus_handle.is_focused(window);
        let blocks: Vec<_> = (0..block_count)
            .map(|block_index| self.render_block(block_index, editor_focused, window, cx))
            .collect();
        let page_title = match self.page.title() {
            "" => "Untitled".to_string(),
            title => title.to_string(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::background())
            .text_color(theme::text())
            .key_context("Editor")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::block_start))
            .on_action(cx.listener(Self::block_end))
            .on_action(cx.listener(Self::select_to_block_start))
            .on_action(cx.listener(Self::select_to_block_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::toggle_todo))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(|editor, _: &TurnIntoText, _, cx| {
                editor.turn_into(BlockKind::Paragraph, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoHeading1, _, cx| {
                editor.turn_into(BlockKind::Heading1, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoHeading2, _, cx| {
                editor.turn_into(BlockKind::Heading2, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoHeading3, _, cx| {
                editor.turn_into(BlockKind::Heading3, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoTodo, _, cx| {
                editor.turn_into(BlockKind::Todo { checked: false }, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoBulleted, _, cx| {
                editor.turn_into(BlockKind::Bulleted, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoNumbered, _, cx| {
                editor.turn_into(BlockKind::Numbered, cx)
            }))
            .on_action(cx.listener(|editor, _: &TurnIntoToggle, _, cx| {
                editor.turn_into(BlockKind::Toggle, cx)
            }))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(
                // Top bar. The left padding leaves room for the macOS window
                // buttons (red, yellow, green), drawn over our content.
                div()
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(84.))
                    .text_size(px(13.))
                    .text_color(theme::text_muted())
                    .child(page_title),
            )
            .child(
                div()
                    .id("page-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .child(
                        div().w_full().flex().justify_center().child(
                            div()
                                .w(px(theme::PAGE_WIDTH))
                                .max_w_full()
                                .px(px(24.))
                                .pt(px(64.))
                                .flex()
                                .flex_col()
                                .children(blocks)
                                .child(
                                    div()
                                        .id("page-tail")
                                        .h(px(240.))
                                        .cursor(CursorStyle::IBeam)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(Self::on_tail_mouse_down),
                                        ),
                                ),
                        ),
                    ),
            )
    }
}
