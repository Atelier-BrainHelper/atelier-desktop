//! The block editor (phase 0 prototype).
//!
//! ## How it works
//!
//! - One [`Editor`] owns the [`Page`] being edited and receives every keyboard
//!   and IME event for the whole page. The cursor ([`Caret`]) lives in one
//!   block at a time; a selection never spans several blocks (yet).
//! - The editor itself contains **no editing rules**: when the user presses
//!   Enter, it calls [`Page::split`] from `atelier-core` and moves the cursor
//!   where the model says. This file is only about input and drawing.
//! - Each block is drawn with a GPUI [`StyledText`] (which wraps long lines),
//!   plus a transparent [`canvas`] on top of it. The canvas runs right after
//!   the text has been laid out, so it knows where every character is: it
//!   draws the cursor, and saves the layout so that mouse clicks, Up/Down
//!   arrows and the IME popup can turn pixels into text offsets.
//!
//! ## GPUI in a nutshell
//!
//! GPUI (the UI framework of the Zed editor) works like this:
//!
//! - State lives in **entities** (here, `Editor`). You change state, then call
//!   `cx.notify()` to say "redraw me".
//! - On redraw, GPUI calls [`Render::render`], which builds a fresh tree of
//!   elements (`div()`, text, canvas…) describing the screen. GPUI then lays
//!   it out and paints it on the GPU, every frame, very fast.
//! - Keyboard shortcuts are bound to **actions** (`Backspace`, `Enter`…), and
//!   `on_action` connects each action to a method of the editor.
//!
//! ## Text offsets: UTF-8 and UTF-16
//!
//! The model uses UTF-8 byte offsets (Rust's native string format). The
//! operating system's text input (IME) speaks UTF-16 offsets. The helpers in
//! the "IME" section at the bottom convert between the two.

use std::{cell::RefCell, ops::Range, rc::Rc};

use atelier_core::{self as model, BlockKind, Caret, Page};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, StrikethroughStyle,
    StyledText, TextLayout, TextRun, UTF16Selection, UnderlineStyle, Window, actions, anchored,
    canvas, deferred, div, fill, font, point, prelude::*, px, size,
};

use crate::theme;

// `actions!` is a *macro* (note the `!`): code that writes code. For each name
// below it generates a small type (e.g. `struct Backspace;`) that GPUI can
// bind to a keyboard shortcut. The first argument, `editor`, is a namespace
// used in settings files (`editor::Backspace`).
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
        TurnIntoQuote,
        ShowCharacterPalette,
    ]
);

/// Registers the editor's keyboard shortcuts with GPUI.
///
/// Shortcuts use Cmd on macOS and Ctrl elsewhere; word-by-word movement uses
/// Option on macOS and Ctrl elsewhere. They only apply where the focused
/// element declares the `"Editor"` key context (see [`Editor`]'s `render`).
///
/// Later, every command will live in a single command registry (name,
/// shortcut, icon) so that menus, the command palette and hover tooltips are
/// generated from one place, as planned in `ARCHITECTURE.md`.
pub fn bind_keys(cx: &mut App) {
    let (m, word) = if cfg!(target_os = "macos") {
        ("cmd", "alt")
    } else {
        ("ctrl", "ctrl")
    };
    let ctx = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new(&format!("{word}-left"), WordLeft, ctx),
        KeyBinding::new(&format!("{word}-right"), WordRight, ctx),
        KeyBinding::new(&format!("{word}-shift-left"), SelectWordLeft, ctx),
        KeyBinding::new(&format!("{word}-shift-right"), SelectWordRight, ctx),
        KeyBinding::new("home", BlockStart, ctx),
        KeyBinding::new("end", BlockEnd, ctx),
        KeyBinding::new(&format!("{m}-left"), BlockStart, ctx),
        KeyBinding::new(&format!("{m}-right"), BlockEnd, ctx),
        KeyBinding::new(&format!("{m}-shift-left"), SelectToBlockStart, ctx),
        KeyBinding::new(&format!("{m}-shift-right"), SelectToBlockEnd, ctx),
        KeyBinding::new(&format!("{m}-a"), SelectAll, ctx),
        KeyBinding::new("enter", Enter, ctx),
        KeyBinding::new("escape", Escape, ctx),
        KeyBinding::new(&format!("{m}-c"), Copy, ctx),
        KeyBinding::new(&format!("{m}-x"), Cut, ctx),
        KeyBinding::new(&format!("{m}-v"), Paste, ctx),
        KeyBinding::new(&format!("{m}-enter"), ToggleTodo, ctx),
        // "Turn into…": same shortcuts as Notion.
        KeyBinding::new(&format!("{m}-alt-0"), TurnIntoText, ctx),
        KeyBinding::new(&format!("{m}-alt-1"), TurnIntoHeading1, ctx),
        KeyBinding::new(&format!("{m}-alt-2"), TurnIntoHeading2, ctx),
        KeyBinding::new(&format!("{m}-alt-3"), TurnIntoHeading3, ctx),
        KeyBinding::new(&format!("{m}-alt-4"), TurnIntoTodo, ctx),
        KeyBinding::new(&format!("{m}-alt-5"), TurnIntoBulleted, ctx),
        KeyBinding::new(&format!("{m}-alt-6"), TurnIntoNumbered, ctx),
        KeyBinding::new(&format!("{m}-alt-7"), TurnIntoQuote, ctx),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, ctx),
    ]);
}

/// Text layout of each block from the last frame (`None` for a divider).
///
/// Filled during painting, read by mouse and arrow-key handlers to convert
/// between pixel positions and text offsets.
///
/// `Rc<RefCell<…>>` is shared, mutable ownership: `Rc` lets several owners
/// (the editor and each block's paint closure) hold the same vector, and
/// `RefCell` lets them modify it even though Rust normally forbids mutating
/// shared data. It is checked at runtime instead of compile time.
type Layouts = Rc<RefCell<Vec<Option<TextLayout>>>>;

/// State of the `/` menu while it is open.
struct SlashMenu {
    /// Block where `/` was typed.
    block: usize,
    /// Byte offset of the `/` character. The text between it and the cursor
    /// is the search query (`/tod` → `"tod"`).
    start: usize,
    /// Index of the highlighted item in the filtered list.
    selected: usize,
}

/// The editor of one page: owns the page, the cursor and the selection.
pub struct Editor {
    /// The document being edited. Every change goes through its methods.
    page: Page,
    /// GPUI's handle to know whether the editor has keyboard focus.
    focus_handle: FocusHandle,
    /// Where the cursor is (block + byte offset).
    caret: Caret,
    /// Other end of the selection, in the cursor's block. When
    /// `anchor == caret.offset`, nothing is selected.
    anchor: usize,
    /// Text being composed by the IME (dead keys for accents, Japanese
    /// input…). It is shown underlined until the user confirms it.
    marked: Option<Range<usize>>,
    /// Horizontal position kept during a series of Up/Down presses, so the
    /// cursor doesn't drift left when crossing short lines.
    preferred_x: Option<Pixels>,
    /// True while the mouse button is held down for a drag selection.
    is_selecting: bool,
    /// The `/` menu, when open.
    slash: Option<SlashMenu>,
    /// Layout of each block from the last frame. See [`Layouts`].
    layouts: Layouts,
    /// Scroll position of the page.
    scroll: ScrollHandle,
}

impl Editor {
    /// Creates an editor for `page`, with the cursor at the end of the title.
    pub fn new(page: Page, cx: &mut Context<Self>) -> Self {
        let caret = Caret::new(0, page.blocks[0].text.len());
        Self {
            page,
            focus_handle: cx.focus_handle(),
            caret,
            anchor: caret.offset,
            marked: None,
            preferred_x: None,
            is_selecting: false,
            slash: None,
            layouts: Rc::default(),
            scroll: ScrollHandle::new(),
        }
    }

    // --- State helpers ------------------------------------------------------

    /// Text of the block that holds the cursor.
    fn text(&self) -> &str {
        &self.page.blocks[self.caret.block].text
    }

    /// Selected byte range in the cursor's block (empty if no selection).
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret.offset)..self.anchor.max(self.caret.offset)
    }

    /// Layout of a block from the last frame, if it was drawn.
    fn layout(&self, block: usize) -> Option<TextLayout> {
        self.layouts.borrow().get(block).cloned().flatten()
    }

    /// Moves the cursor and clears the selection. This is the one place that
    /// resets transient state (IME composition, preferred column, `/` menu).
    fn set_caret(&mut self, caret: Caret, cx: &mut Context<Self>) {
        self.caret = caret;
        self.anchor = caret.offset;
        self.marked = None;
        self.preferred_x = None;
        self.refresh_slash();
        cx.notify();
    }

    /// Moves only the cursor end of the selection (Shift+arrow, mouse drag);
    /// the anchor stays where it was.
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.caret.offset = offset;
        self.preferred_x = None;
        self.refresh_slash();
        cx.notify();
    }

    /// Nearest block above `block` that can hold the cursor (skips dividers).
    fn prev_text_block(&self, block: usize) -> Option<usize> {
        (0..block)
            .rev()
            .find(|&i| self.page.blocks[i].kind.has_text())
    }

    /// Nearest block below `block` that can hold the cursor (skips dividers).
    fn next_text_block(&self, block: usize) -> Option<usize> {
        (block + 1..self.page.blocks.len()).find(|&i| self.page.blocks[i].kind.has_text())
    }

    /// Deletes the selected text. Returns `true` if there was a selection.
    fn delete_selection(&mut self) -> bool {
        let sel = self.selection();
        if sel.is_empty() {
            return false;
        }
        if let Some(caret) = self.page.replace_text(self.caret.block, sel, "") {
            self.caret = caret;
        }
        self.anchor = self.caret.offset;
        true
    }

    // --- Cursor movement ----------------------------------------------------
    //
    // Each method below is an action handler: GPUI calls it when the matching
    // shortcut is pressed. The `_: &Left` parameter is the action itself (we
    // don't need its content, hence `_`).

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let sel = self.selection();
        if !sel.is_empty() {
            self.set_caret(Caret::new(self.caret.block, sel.start), cx);
        } else if self.caret.offset > 0 {
            let o = model::previous_boundary(self.text(), self.caret.offset);
            self.set_caret(Caret::new(self.caret.block, o), cx);
        } else if let Some(prev) = self.prev_text_block(self.caret.block) {
            self.set_caret(Caret::new(prev, self.page.blocks[prev].text.len()), cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let sel = self.selection();
        if !sel.is_empty() {
            self.set_caret(Caret::new(self.caret.block, sel.end), cx);
        } else if self.caret.offset < self.text().len() {
            let o = model::next_boundary(self.text(), self.caret.offset);
            self.set_caret(Caret::new(self.caret.block, o), cx);
        } else if let Some(next) = self.next_text_block(self.caret.block) {
            self.set_caret(Caret::new(next, 0), cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(model::previous_boundary(self.text(), self.caret.offset), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(model::next_boundary(self.text(), self.caret.offset), cx);
    }

    fn word_left(&mut self, _: &WordLeft, w: &mut Window, cx: &mut Context<Self>) {
        if self.caret.offset == 0 {
            return self.left(&Left, w, cx);
        }
        let o = model::previous_word_start(self.text(), self.caret.offset);
        self.set_caret(Caret::new(self.caret.block, o), cx);
    }

    fn word_right(&mut self, _: &WordRight, w: &mut Window, cx: &mut Context<Self>) {
        if self.caret.offset == self.text().len() {
            return self.right(&Right, w, cx);
        }
        let o = model::next_word_end(self.text(), self.caret.offset);
        self.set_caret(Caret::new(self.caret.block, o), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(
            model::previous_word_start(self.text(), self.caret.offset),
            cx,
        );
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(model::next_word_end(self.text(), self.caret.offset), cx);
    }

    fn block_start(&mut self, _: &BlockStart, _: &mut Window, cx: &mut Context<Self>) {
        self.set_caret(Caret::new(self.caret.block, 0), cx);
    }

    fn block_end(&mut self, _: &BlockEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.set_caret(Caret::new(self.caret.block, self.text().len()), cx);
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
        self.select_to(self.text().len(), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.select_to(self.text().len(), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.slash {
            menu.selected = menu.selected.saturating_sub(1);
            return cx.notify();
        }
        self.move_vertically(false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.slash.is_some() {
            let count = self.slash_items().len();
            if let Some(menu) = &mut self.slash {
                menu.selected = (menu.selected + 1).min(count.saturating_sub(1));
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
    fn move_vertically(&mut self, down: bool, cx: &mut Context<Self>) {
        let block = self.caret.block;
        let Some(layout) = self.layout(block) else {
            return;
        };
        let Some(pos) = layout.position_for_index(self.caret.offset) else {
            return;
        };
        let line_height = layout.line_height();
        let x = self.preferred_x.unwrap_or(pos.x);
        let bounds = layout.bounds();
        let target_y = if down {
            pos.y + line_height * 1.5
        } else {
            pos.y - line_height * 0.5
        };

        let caret = if target_y > bounds.top() && target_y < bounds.bottom() {
            Caret::new(block, self.index_in(block, point(x, target_y)))
        } else {
            let neighbour = if down {
                self.next_text_block(block)
            } else {
                self.prev_text_block(block)
            };
            match (neighbour, down) {
                (Some(n), _) => {
                    let y = self.layout(n).map(|l| {
                        let b = l.bounds();
                        if down {
                            b.top() + l.line_height() * 0.5
                        } else {
                            b.bottom() - l.line_height() * 0.5
                        }
                    });
                    let offset = y.map(|y| self.index_in(n, point(x, y))).unwrap_or(0);
                    Caret::new(n, offset)
                }
                // Already on the first or last line: go to the start or end.
                (None, false) => Caret::new(block, 0),
                (None, true) => Caret::new(block, self.text().len()),
            }
        };
        self.set_caret(caret, cx);
        self.preferred_x = Some(x);
    }

    // --- Editing ------------------------------------------------------------
    //
    // Typing itself arrives through the IME handler at the bottom of the file
    // (`replace_text_in_range`). The handlers below cover special keys.

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selection() {
        } else if self.caret.offset == 0 {
            match self.page.backspace_at_start(self.caret.block) {
                Some(c) => self.caret = c,
                None => return,
            }
        } else {
            let start = model::previous_boundary(self.text(), self.caret.offset);
            if let Some(caret) =
                self.page
                    .replace_text(self.caret.block, start..self.caret.offset, "")
            {
                self.caret = caret;
            }
        }
        self.set_caret(self.caret, cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selection() {
        } else if self.caret.offset == self.text().len() {
            match self.page.delete_at_end(self.caret.block) {
                Some(c) => self.caret = c,
                None => return,
            }
        } else {
            let end = model::next_boundary(self.text(), self.caret.offset);
            if let Some(caret) =
                self.page
                    .replace_text(self.caret.block, self.caret.offset..end, "")
            {
                self.caret = caret;
            }
        }
        self.set_caret(self.caret, cx);
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if self.slash.is_some() {
            return self.confirm_slash(None, cx);
        }
        self.delete_selection();
        let caret = self.page.split(self.caret);
        self.set_caret(caret, cx);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.slash.take().is_none() {
            self.anchor = self.caret.offset;
        }
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let sel = self.selection();
        if !sel.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text()[sel].to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, w: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, w, cx);
        if self.delete_selection() {
            self.set_caret(self.caret, cx);
        }
    }

    fn paste(&mut self, _: &Paste, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, w, cx);
        }
    }

    fn toggle_todo(&mut self, _: &ToggleTodo, _: &mut Window, cx: &mut Context<Self>) {
        self.page.toggle_todo(self.caret.block);
        cx.notify();
    }

    /// "Turn into…" shortcuts (Cmd+Option+0…7). The cursor stays in place,
    /// except for a divider, which sends it to the new paragraph below.
    fn turn_into(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        match self.page.turn_into(self.caret.block, kind) {
            Some(caret) if kind == BlockKind::Divider => self.set_caret(caret, cx),
            Some(_) => cx.notify(),
            // The title can't change type: nothing happened.
            None => {}
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        w: &mut Window,
        _: &mut Context<Self>,
    ) {
        w.show_character_palette();
    }

    // --- The `/` menu ---------------------------------------------------------
    //
    // Typing `/` opens a menu of block types. Typing more letters filters it
    // (`/tit` → headings), arrows move the highlight, Enter applies it.

    /// Text typed after the `/`, used to filter the menu.
    fn slash_query(&self) -> Option<&str> {
        let menu = self.slash.as_ref()?;
        self.text().get(menu.start + 1..self.caret.offset)
    }

    /// Block types matching the current query, in menu order.
    fn slash_items(&self) -> Vec<BlockKind> {
        let query = self.slash_query().unwrap_or("").to_lowercase();
        BlockKind::MENU
            .into_iter()
            .filter(|k| {
                query.is_empty()
                    || k.label().to_lowercase().contains(&query)
                    || k.keywords().contains(&query)
            })
            .collect()
    }

    /// Closes the `/` menu when it no longer makes sense: the cursor left it,
    /// the `/` was deleted, or nothing matches the query any more.
    fn refresh_slash(&mut self) {
        let Some(menu) = &self.slash else { return };
        let still_valid = menu.block == self.caret.block
            && self.caret.offset > menu.start
            && self.text().get(menu.start..menu.start + 1) == Some("/")
            && !self.slash_items().is_empty();
        if still_valid {
            let count = self.slash_items().len();
            if let Some(menu) = &mut self.slash {
                menu.selected = menu.selected.min(count - 1);
            }
        } else {
            self.slash = None;
        }
    }

    /// Applies the chosen menu item (`index`, or the highlighted one). The
    /// `/query` text is removed; an empty block changes type, a block with
    /// text gets a new block of that type below it (as in Notion).
    fn confirm_slash(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let items = self.slash_items();
        let Some(menu) = self.slash.take() else {
            return;
        };
        let Some(&kind) = items.get(index.unwrap_or(menu.selected)) else {
            return;
        };
        let block = menu.block;
        self.page
            .replace_text(block, menu.start..self.caret.offset, "");
        let changed = if self.page.blocks[block].text.is_empty() {
            match self.page.turn_into(block, kind) {
                Some(c) if kind == BlockKind::Divider => Some(c),
                Some(_) => Some(Caret::new(block, 0)),
                // An empty title can't change type: add the block below it.
                None => self.page.insert_block_after(block, kind),
            }
        } else {
            self.page.insert_block_after(block, kind)
        };
        // Whatever happened, the `/query` text is gone: put the cursor where
        // the model says, or back where the `/` was.
        self.set_caret(changed.unwrap_or(Caret::new(block, menu.start)), cx);
    }

    // --- Mouse -----------------------------------------------------------------

    /// Text offset of the character closest to a point on screen, inside a
    /// given block. Points above or below the block are clamped to its first
    /// or last line, which is what a drag selection needs.
    fn index_in(&self, block: usize, position: Point<Pixels>) -> usize {
        let Some(layout) = self.layout(block) else {
            return 0;
        };
        let b = layout.bounds();
        let y = if position.y < b.top() {
            b.top()
        } else if position.y >= b.bottom() {
            b.bottom() - px(1.)
        } else {
            position.y
        };
        let index = layout
            .index_for_position(point(position.x, y))
            .unwrap_or_else(|i| i);
        // An empty block shows placeholder text: clamp to the real text.
        index.min(self.page.blocks[block].text.len())
    }

    /// Mouse press on a block: 1 click places the cursor (Shift extends the
    /// selection), 2 clicks select a word, 3 clicks select the whole block.
    fn on_block_mouse_down(
        &mut self,
        block: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        if !self.page.blocks[block].kind.has_text() {
            return;
        }
        let index = self.index_in(block, event.position);
        let text = &self.page.blocks[block].text;
        self.is_selecting = true;
        match event.click_count {
            2 => {
                let start = model::previous_word_start(text, model::next_boundary(text, index));
                let end = model::next_word_end(text, start);
                self.set_caret(Caret::new(block, end), cx);
                self.anchor = start;
            }
            n if n >= 3 => {
                let end = text.len();
                self.set_caret(Caret::new(block, end), cx);
                self.anchor = 0;
            }
            _ if event.modifiers.shift && block == self.caret.block => self.select_to(index, cx),
            _ => self.set_caret(Caret::new(block, index), cx),
        }
    }

    /// Extends the selection while dragging with the button held down.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting && event.pressed_button == Some(MouseButton::Left) {
            let index = self.index_in(self.caret.block, event.position);
            if index != self.caret.offset {
                self.select_to(index, cx);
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
        let last = self.page.blocks.last().unwrap();
        if !(last.kind == BlockKind::Paragraph && last.text.is_empty()) {
            self.page
                .blocks
                .push(model::Block::new(BlockKind::Paragraph, ""));
        }
        self.set_caret(Caret::new(self.page.blocks.len() - 1, 0), cx);
    }

    // --- Drawing -------------------------------------------------------------

    /// Builds the elements for block `i`: an optional marker (bullet, number,
    /// checkbox), the text, the transparent canvas that draws the cursor, and
    /// the `/` menu when it is open in this block.
    fn render_block(
        &self,
        i: usize,
        focused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page.blocks[i];
        let kind = block.kind;

        if kind == BlockKind::Divider {
            return div()
                .py(px(11.))
                .child(div().h(px(1.)).w_full().bg(theme::border()))
                .into_any_element();
        }

        let m = theme::metrics(kind);
        let has_caret = focused && i == self.caret.block;
        let checked = matches!(kind, BlockKind::Todo { checked: true });

        let (display, color): (SharedString, _) = if block.text.is_empty() {
            (placeholder(kind, has_caret).into(), theme::placeholder())
        } else if checked {
            (block.text.clone().into(), theme::text_muted())
        } else {
            (block.text.clone().into(), theme::text())
        };

        let mut base_font = font(window.text_style().font_family.clone());
        base_font.weight = m.weight;
        let is_text = !block.text.is_empty();
        let runs = text_runs(
            display.len(),
            base_font,
            color,
            (has_caret && is_text).then(|| self.selection()),
            if has_caret && is_text {
                self.marked.clone()
            } else {
                None
            },
            checked,
        );
        let styled = StyledText::new(display).with_runs(runs);

        // The canvas is a sibling placed *after* the text, so it is processed
        // after the text has been laid out: the layout is ready to use.
        // `move` closures take ownership of the variables they use, because
        // they run later, during painting, after this function has returned.
        let layout = styled.layout().clone();
        let layouts = self.layouts.clone();
        let draw_caret = has_caret && self.selection().is_empty();
        let caret_offset = self.caret.offset;
        let focus = self.focus_handle.clone();
        let entity = cx.entity();
        let overlay = canvas(
            move |_, _, _| {
                if let Some(slot) = layouts.borrow_mut().get_mut(i) {
                    *slot = Some(layout.clone());
                }
                layout
            },
            move |bounds, layout, window, cx| {
                if has_caret {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                }
                if draw_caret && let Some(p) = layout.position_for_index(caret_offset) {
                    let height = layout.line_height() - px(4.);
                    window.paint_quad(fill(
                        Bounds::new(point(p.x, p.y + px(2.)), size(px(2.), height)),
                        theme::caret(),
                    ));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let text = div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(styled)
            .child(overlay);

        let row = div()
            .flex()
            .flex_row()
            .text_size(m.font_size)
            .line_height(m.line_height)
            .when_some(self.marker(i, kind, m.line_height, cx), |row, marker| {
                row.child(marker)
            })
            .child(text)
            .when(kind == BlockKind::Quote, |row| {
                row.border_l_3().border_color(theme::text()).pl(px(14.))
            });

        div()
            .id(("block", i))
            .pt(m.space_above + px(1.))
            .pb(px(1.))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e, w, cx| this.on_block_mouse_down(i, e, w, cx)),
            )
            .child(row)
            .when(has_caret && self.slash.is_some(), |d| {
                d.child(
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

    /// Left gutter of a block: bullet, number or checkbox. `None` for other
    /// block types.
    fn marker(
        &self,
        i: usize,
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
                    .child(format!("{}.", self.page.list_number(i)))
                    .into_any_element(),
            ),
            BlockKind::Todo { checked } => Some(
                gutter()
                    .child(
                        div()
                            .id(("todo", i))
                            .size(px(16.))
                            .rounded(px(3.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .cursor(CursorStyle::PointingHand)
                            .map(|d| {
                                if checked {
                                    d.bg(theme::accent())
                                        .text_color(theme::surface())
                                        .child("✓")
                                } else {
                                    d.border_1()
                                        .border_color(theme::text())
                                        .hover(|s| s.bg(theme::hover()))
                                }
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    // Don't let the click also move the cursor.
                                    cx.stop_propagation();
                                    this.page.toggle_todo(i);
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    /// The floating `/` menu. It is wrapped in `deferred(anchored(…))` by the
    /// caller so it is painted above the following blocks.
    fn render_slash_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.slash.as_ref().map_or(0, |m| m.selected);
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
            .children(self.slash_items().into_iter().enumerate().map(|(j, kind)| {
                div()
                    .id(("slash-item", j))
                    .mx(px(4.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .flex()
                    .justify_between()
                    .cursor(CursorStyle::PointingHand)
                    .when(j == selected, |d| d.bg(theme::hover()))
                    .hover(|s| s.bg(theme::hover()))
                    .child(kind.label())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::text_muted())
                            .child(markdown_hint(kind)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.confirm_slash(Some(j), cx);
                        }),
                    )
            }))
    }
}

/// Splits a block's text into styled "runs" for GPUI.
///
/// A run is a stretch of text with one style. We cut the text wherever the
/// style changes: the selection gets a background color, IME composition is
/// underlined, and a ticked to-do is struck through.
fn text_runs(
    len: usize,
    font: gpui::Font,
    color: gpui::Hsla,
    selection: Option<Range<usize>>,
    marked: Option<Range<usize>>,
    strike: bool,
) -> Vec<TextRun> {
    let mut cuts = vec![0, len];
    for r in selection.iter().chain(marked.iter()) {
        cuts.extend([r.start.min(len), r.end.min(len)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let start = w[0];
            let inside = |r: &Option<Range<usize>>| r.as_ref().is_some_and(|r| r.contains(&start));
            TextRun {
                len: w[1] - start,
                font: font.clone(),
                color,
                background_color: inside(&selection).then(theme::selection),
                underline: inside(&marked).then(|| UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: strike.then(|| StrikethroughStyle {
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
        BlockKind::Bulleted | BlockKind::Numbered => "List",
        BlockKind::Todo { .. } => "To-do",
        BlockKind::Quote => "Quote",
        BlockKind::Divider => "",
    }
}

/// Markdown shortcut shown on the right of each `/` menu item.
fn markdown_hint(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Heading1 => "#",
        BlockKind::Heading2 => "##",
        BlockKind::Heading3 => "###",
        BlockKind::Bulleted => "-",
        BlockKind::Numbered => "1.",
        BlockKind::Todo { .. } => "[]",
        BlockKind::Quote => ">",
        BlockKind::Divider => "---",
        _ => "",
    }
}

// --- IME (system text input) -----------------------------------------------
//
// Operating systems don't send "the user typed é". They talk to a text input
// client through a protocol: "what text is around the cursor?", "replace this
// range with that text", "mark this text as being composed", "where on screen
// is this character?" (to place the candidate window for Japanese input).
// GPUI exposes that protocol as the `EntityInputHandler` trait, implemented
// below. All ranges in this protocol are in UTF-16 code units.

impl Editor {
    /// Converts a UTF-8 byte offset in the current block to UTF-16 units.
    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text()[..offset.min(self.text().len())]
            .encode_utf16()
            .count()
    }

    /// Converts a UTF-16 offset in the current block to a UTF-8 byte offset.
    fn utf16_to_offset(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (i, ch) in self.text().char_indices() {
            if utf16 >= offset {
                return i;
            }
            utf16 += ch.len_utf16();
        }
        self.text().len()
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16_to_offset(r.start)..self.utf16_to_offset(r.end)
    }
}

/// A *trait* is a set of methods a type promises to provide, like an
/// interface in other languages. GPUI calls these methods when the OS sends
/// text input to the focused editor.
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
        Some(self.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection()),
            reversed: self.caret.offset < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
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
            .map(|r| self.range_from_utf16(&r))
            .or(self.marked.clone())
            .unwrap_or(self.selection());
        // `let … else` : if the model refuses (the block can't hold text),
        // there is nothing to do.
        let Some(mut caret) = self
            .page
            .replace_text(self.caret.block, range.clone(), new_text)
        else {
            return;
        };

        if new_text == " "
            && let Some(c) = self.page.apply_markdown_shortcut(caret)
        {
            caret = c;
        }
        if new_text == "/" {
            self.slash = Some(SlashMenu {
                block: caret.block,
                start: range.start,
                selected: 0,
            });
        }
        self.set_caret(caret, cx);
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
            .map(|r| self.range_from_utf16(&r))
            .or(self.marked.clone())
            .unwrap_or(self.selection());
        self.page
            .replace_text(self.caret.block, range.clone(), new_text);
        self.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());

        // The selection suggested by the IME is relative to the composed text.
        let selected = new_selected_range_utf16
            .map(|r| {
                let composed: Vec<u16> = new_text.encode_utf16().collect();
                let to_bytes =
                    |u: usize| String::from_utf16_lossy(&composed[..u.min(composed.len())]).len();
                range.start + to_bytes(r.start)..range.start + to_bytes(r.end)
            })
            .unwrap_or(range.start + new_text.len()..range.start + new_text.len());
        self.anchor = selected.start;
        self.caret.offset = selected.end;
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
        let layout = self.layout(self.caret.block)?;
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
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self.index_in(self.caret.block, point);
        Some(self.offset_to_utf16(index))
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
        let count = self.page.blocks.len();
        *self.layouts.borrow_mut() = vec![None; count];
        let focused = self.focus_handle.is_focused(window);
        let blocks: Vec<_> = (0..count)
            .map(|i| self.render_block(i, focused, window, cx))
            .collect();
        let title = match self.page.title() {
            "" => "Untitled".to_string(),
            t => t.to_string(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::bg())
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
            .on_action(
                cx.listener(|this, _: &TurnIntoText, _, cx| {
                    this.turn_into(BlockKind::Paragraph, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &TurnIntoHeading1, _, cx| {
                this.turn_into(BlockKind::Heading1, cx)
            }))
            .on_action(cx.listener(|this, _: &TurnIntoHeading2, _, cx| {
                this.turn_into(BlockKind::Heading2, cx)
            }))
            .on_action(cx.listener(|this, _: &TurnIntoHeading3, _, cx| {
                this.turn_into(BlockKind::Heading3, cx)
            }))
            .on_action(cx.listener(|this, _: &TurnIntoTodo, _, cx| {
                this.turn_into(BlockKind::Todo { checked: false }, cx)
            }))
            .on_action(cx.listener(|this, _: &TurnIntoBulleted, _, cx| {
                this.turn_into(BlockKind::Bulleted, cx)
            }))
            .on_action(cx.listener(|this, _: &TurnIntoNumbered, _, cx| {
                this.turn_into(BlockKind::Numbered, cx)
            }))
            .on_action(
                cx.listener(|this, _: &TurnIntoQuote, _, cx| this.turn_into(BlockKind::Quote, cx)),
            )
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
                    .child(title),
            )
            .child(
                div()
                    .id("page-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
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
