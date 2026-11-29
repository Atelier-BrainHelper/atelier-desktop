//! The block menu (Figma "Block Edit Menu"): a click on a block's ⋮⋮
//! handle, or a right-click on the block, selects it (or keeps the
//! selection it belongs to) and opens a menu of what can be done to the
//! selected blocks.
//!
//! - At the top, "Search actions": typing lists every action that matches,
//!   the block types of "Turn into" and the fonts included.
//! - "Turn into" and "Font" open a sub-menu beside the menu, on the side
//!   where it fits, when the mouse rests on them (or with Right). "Font"
//!   offers Sans serif, Serif and Mono (Lilex, the code's font: the text
//!   keeps its styles, unlike a code block).
//! - "Copy", "Paste", "Duplicate", "Collapse to page" and "Delete" act at
//!   once. On a single
//!   sub-page, "Change icon" comes first and opens the app's icon picker.
//!
//! Opened from the handle, the menu sits left of the block; with no room
//! there, under the block. The keyboard works too: Up and Down move the
//! highlight, Right opens a sub-menu and Left closes it, Enter picks,
//! Escape closes. What each action does is the core's job, called through
//! the block selection's own functions.

use atelier_core::{BlockFont, BlockKind, DocumentId, EditKind};
use gpui::{
    AnyElement, Bounds, Context, MouseDownEvent, Pixels, Point, SharedString, Window, anchored,
    deferred, div, point, prelude::*, px, size,
};

use super::Editor;
use super::menu::{self, Shortcut};
use super::text_field::TextField;
use crate::theme;

/// The block menu while it is open.
pub(super) struct BlockMenu {
    /// What it was opened from, which decides where it goes.
    anchor: BlockMenuAnchor,
    /// "Search actions": it takes the keyboard while the menu is open.
    pub(super) search_field: TextField,
    /// The highlighted line of the main list (or of the search results).
    highlighted: usize,
    /// The sub-menu shown beside the menu, if any.
    submenu: Option<BlockSubmenu>,
    /// The highlighted line of the sub-menu, once the keyboard went into it.
    submenu_highlighted: Option<usize>,
}

/// What the block menu was opened from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BlockMenuAnchor {
    /// A click on a block's ⋮⋮ handle, at this point of the window.
    Handle(Point<Pixels>),
    /// A right-click, at this point of the window.
    Pointer(Point<Pixels>),
}

/// The sub-menus of the block menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockSubmenu {
    /// The block types ([`turn_into_kinds`]).
    TurnInto,
    /// The fonts.
    Font,
}

impl BlockSubmenu {
    /// The lines of the sub-menu.
    fn entries(self) -> Vec<BlockMenuEntry> {
        match self {
            BlockSubmenu::TurnInto => turn_into_kinds()
                .into_iter()
                .map(BlockMenuEntry::Kind)
                .collect(),
            BlockSubmenu::Font => BlockFont::ALL
                .into_iter()
                .map(BlockMenuEntry::FontChoice)
                .collect(),
        }
    }
}

/// One line of the block menu, of a sub-menu, or of the search results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockMenuEntry {
    /// Only on a single sub-page: opens the icon picker for it.
    ChangeIcon,
    TurnInto,
    /// Not available yet: colors come later.
    Color,
    Font,
    Copy,
    Paste,
    Duplicate,
    /// Puts the selected blocks in a new sub-page, which takes their place
    /// (ADR 0028).
    CollapseToPage,
    Delete,
    /// A block type of "Turn into".
    Kind(BlockKind),
    /// A font of "Font".
    FontChoice(BlockFont),
}

impl BlockMenuEntry {
    /// The first group of the main list, after "Change icon".
    const FIRST_GROUP: [BlockMenuEntry; 3] = [
        BlockMenuEntry::TurnInto,
        BlockMenuEntry::Color,
        BlockMenuEntry::Font,
    ];
    /// The second group of the main list.
    const SECOND_GROUP: [BlockMenuEntry; 5] = [
        BlockMenuEntry::Copy,
        BlockMenuEntry::Paste,
        BlockMenuEntry::Duplicate,
        BlockMenuEntry::CollapseToPage,
        BlockMenuEntry::Delete,
    ];

    fn label(self) -> &'static str {
        match self {
            BlockMenuEntry::ChangeIcon => "Change icon",
            BlockMenuEntry::TurnInto => "Turn into",
            BlockMenuEntry::Color => "Colour",
            BlockMenuEntry::Font => "Font",
            BlockMenuEntry::Copy => "Copy",
            BlockMenuEntry::Paste => "Paste",
            BlockMenuEntry::Duplicate => "Duplicate",
            BlockMenuEntry::CollapseToPage => "Collapse to page",
            BlockMenuEntry::Delete => "Delete",
            BlockMenuEntry::Kind(kind) => kind.label(),
            BlockMenuEntry::FontChoice(font) => font.label(),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            BlockMenuEntry::ChangeIcon => "icons/file-text.svg",
            BlockMenuEntry::TurnInto => "icons/repeat-2.svg",
            BlockMenuEntry::Color => "icons/palette.svg",
            BlockMenuEntry::Font | BlockMenuEntry::FontChoice(_) => "icons/type.svg",
            BlockMenuEntry::Copy => "icons/copy.svg",
            BlockMenuEntry::Paste => "icons/clipboard-paste.svg",
            BlockMenuEntry::Duplicate => "icons/copy-plus.svg",
            BlockMenuEntry::CollapseToPage => "icons/folder-input.svg",
            BlockMenuEntry::Delete => "icons/trash-2.svg",
            BlockMenuEntry::Kind(kind) => kind_icon(kind),
        }
    }

    fn shortcut(self) -> Shortcut {
        match self {
            BlockMenuEntry::TurnInto | BlockMenuEntry::Font => Shortcut::Hint("›"),
            BlockMenuEntry::Copy => Shortcut::Command("C"),
            BlockMenuEntry::Paste => Shortcut::Command("V"),
            BlockMenuEntry::Duplicate => Shortcut::Command("D"),
            BlockMenuEntry::Delete => Shortcut::Delete,
            BlockMenuEntry::Kind(kind) => kind
                .markdown_shortcut()
                .map_or(Shortcut::None, Shortcut::Hint),
            _ => Shortcut::None,
        }
    }

    /// Whether it can be picked: "Colour" comes later.
    fn is_enabled(self) -> bool {
        self != BlockMenuEntry::Color
    }

    /// The sub-menu it opens, for "Turn into" and "Font".
    fn submenu(self) -> Option<BlockSubmenu> {
        match self {
            BlockMenuEntry::TurnInto => Some(BlockSubmenu::TurnInto),
            BlockMenuEntry::Font => Some(BlockSubmenu::Font),
            _ => None,
        }
    }

    /// What the search looks into: a block type also answers to "turn
    /// into", a font to "font".
    fn search_text(self) -> String {
        match self {
            BlockMenuEntry::Kind(_) => format!("turn into {}", self.label()),
            BlockMenuEntry::FontChoice(_) => format!("font {}", self.label()),
            _ => self.label().to_string(),
        }
        .to_lowercase()
    }

    /// The name tests and the UI inspector find the line by.
    fn selector(self) -> String {
        match self {
            BlockMenuEntry::ChangeIcon => "block-menu-change-icon".to_string(),
            BlockMenuEntry::TurnInto => "block-menu-turn-into".to_string(),
            BlockMenuEntry::Color => "block-menu-color".to_string(),
            BlockMenuEntry::Font => "block-menu-font".to_string(),
            BlockMenuEntry::Copy => "block-menu-copy".to_string(),
            BlockMenuEntry::Paste => "block-menu-paste".to_string(),
            BlockMenuEntry::Duplicate => "block-menu-duplicate".to_string(),
            BlockMenuEntry::CollapseToPage => "block-menu-collapse-to-page".to_string(),
            BlockMenuEntry::Delete => "block-menu-delete".to_string(),
            BlockMenuEntry::Kind(kind) => {
                let index = turn_into_kinds().iter().position(|&each| each == kind);
                format!("block-menu-kind-{}", index.unwrap_or_default())
            }
            BlockMenuEntry::FontChoice(font) => {
                let index = BlockFont::ALL.iter().position(|&each| each == font);
                format!("block-menu-font-{}", index.unwrap_or_default())
            }
        }
    }
}

/// The icon of a block type.
pub(super) fn kind_icon(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Title | BlockKind::Paragraph => "icons/type.svg",
        BlockKind::Heading1 => "icons/heading-1.svg",
        BlockKind::Heading2 => "icons/heading-2.svg",
        BlockKind::Heading3 => "icons/heading-3.svg",
        BlockKind::Heading4 => "icons/heading-4.svg",
        BlockKind::ToggleHeading1 { .. } => "icons/toggle-heading-1.svg",
        BlockKind::ToggleHeading2 { .. } => "icons/toggle-heading-2.svg",
        BlockKind::ToggleHeading3 { .. } => "icons/toggle-heading-3.svg",
        BlockKind::ToggleHeading4 { .. } => "icons/toggle-heading-4.svg",
        BlockKind::Bulleted => "icons/list.svg",
        BlockKind::Numbered => "icons/list-ordered.svg",
        BlockKind::Todo { .. } => "icons/list-todo.svg",
        BlockKind::Toggle { .. } => "icons/list-collapse.svg",
        BlockKind::Quote => "icons/quote.svg",
        BlockKind::Callout => "icons/message-square-text.svg",
        BlockKind::Code => "icons/code.svg",
        BlockKind::Divider => "icons/minus.svg",
        BlockKind::Page { .. } => "icons/file-text.svg",
        BlockKind::DatabaseView { .. } => "icons/table.svg",
        BlockKind::Image { .. } => "icons/file.svg",
        BlockKind::File { .. } => "icons/paperclip.svg",
        BlockKind::Equation => "icons/radical.svg",
    }
}

/// The block types "Turn into" offers: every type that holds text (a
/// divider can't take the text of several blocks), in the `/` menu's order.
pub(super) fn turn_into_kinds() -> Vec<BlockKind> {
    BlockKind::MENU
        .into_iter()
        .filter(|kind| kind.has_text())
        .collect()
}

/// The next line that can be picked after `from` (or before it), staying
/// put when there is none.
fn next_enabled(entries: &[BlockMenuEntry], from: usize, moving_down: bool) -> usize {
    let mut candidate = from;
    loop {
        candidate = match moving_down {
            true if candidate + 1 < entries.len() => candidate + 1,
            false if candidate > 0 => candidate - 1,
            _ => return from,
        };
        if entries[candidate].is_enabled() {
            return candidate;
        }
    }
}

/// The first line that can be picked.
fn first_enabled(entries: &[BlockMenuEntry]) -> usize {
    entries
        .iter()
        .position(|entry| entry.is_enabled())
        .unwrap_or_default()
}

/// Where the block menu's top-left corner goes, in the window. Opened from
/// a handle, it sits left of the block, its top level with the handle's;
/// when the window has no room there, it goes under the block
/// (`block_bottom`), starting at the handle. A right-click opens it at the
/// mouse. It never goes past the window's left and right edges (`anchored`
/// keeps it inside vertically).
fn block_menu_origin(
    anchor: BlockMenuAnchor,
    block_bottom: Option<Pixels>,
    window_width: Pixels,
) -> Point<Pixels> {
    let width = px(theme::MENU_WIDTH);
    let margin = px(theme::MENU_WINDOW_MARGIN);
    let origin = match anchor {
        BlockMenuAnchor::Pointer(position) => position,
        BlockMenuAnchor::Handle(handle) => {
            let handle_left = handle.x - px(theme::DRAG_HANDLE_WIDTH / 2.);
            let handle_top = handle.y - px(theme::DRAG_HANDLE_HEIGHT / 2.);
            let left_of_block = handle_left - px(theme::SUBMENU_GAP) - width;
            if left_of_block >= margin {
                point(left_of_block, handle_top)
            } else {
                let below = block_bottom.unwrap_or(handle.y + px(theme::DRAG_HANDLE_HEIGHT / 2.));
                point(handle_left, below + px(theme::SUBMENU_GAP))
            }
        }
    };
    let rightmost = (window_width - width - margin).max(margin);
    point(origin.x.clamp(margin, rightmost), origin.y)
}

/// Whether a sub-menu fits right of a menu whose left edge is at
/// `menu_left`; otherwise it opens on the left.
fn submenu_fits_on_the_right(menu_left: Pixels, window_width: Pixels) -> bool {
    let needed = 2. * theme::MENU_WIDTH + theme::SUBMENU_GAP + theme::MENU_WINDOW_MARGIN;
    menu_left + px(needed) <= window_width
}

/// Height of the block menu: its main list (two groups of lines), or, while
/// searching, `results` lines (or "No results").
fn block_menu_height(first_group: usize, second_group: usize, results: Option<usize>) -> f32 {
    let search =
        2. * theme::BLOCK_MENU_PADDING + theme::MENU_SEARCH_HEIGHT + theme::MENU_SEARCH_GAP;
    let list = match results {
        None => {
            theme::MENU_TITLE_HEIGHT
                + menu::lines_height(first_group)
                + 1.
                + menu::lines_height(second_group)
                + 3. * theme::MENU_SECTION_GAP
        }
        Some(0) => theme::MENU_TITLE_HEIGHT,
        Some(result_count) => menu::lines_height(result_count),
    };
    search + list
}

/// Height of a sub-menu of `line_count` lines.
fn submenu_height(line_count: usize) -> f32 {
    2. * theme::BLOCK_MENU_PADDING + menu::lines_height(line_count)
}

/// How far below the block menu's top its line `line_index` (of the first
/// group, where the sub-menus open) starts.
fn first_group_line_top(line_index: usize) -> f32 {
    theme::BLOCK_MENU_PADDING
        + theme::MENU_SEARCH_HEIGHT
        + theme::MENU_SEARCH_GAP
        + theme::MENU_TITLE_HEIGHT
        + theme::MENU_SECTION_GAP
        + line_index as f32 * (theme::MENU_BUTTON_HEIGHT + theme::MENU_BUTTON_GAP)
}

impl Editor {
    // --- Opening and closing ------------------------------------------------

    /// A click on a block's handle, at `position`: opens the block menu for
    /// the selected blocks. Does nothing when no block is selected.
    pub(super) fn open_block_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_block_menu_from(BlockMenuAnchor::Handle(position), cx);
    }

    /// Right-click on a block: selects it, unless it is already part of
    /// the selection, and opens the block menu there.
    pub(super) fn open_block_menu_on(
        &mut self,
        block_index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let already_selected = self
            .selected_group()
            .is_some_and(|group| group.contains(&block_index));
        if !already_selected {
            self.select_blocks(block_index, block_index, cx);
        }
        self.open_block_menu_from(BlockMenuAnchor::Pointer(position), cx);
    }

    fn open_block_menu_from(&mut self, anchor: BlockMenuAnchor, cx: &mut Context<Self>) {
        if self.selected_group().is_none() {
            return;
        }
        self.close_fields(cx);
        self.block_menu = Some(BlockMenu {
            anchor,
            search_field: TextField::new(""),
            highlighted: 0,
            submenu: None,
            submenu_highlighted: None,
        });
        cx.notify();
    }

    /// The sub-page the menu acts on, when the selection is exactly one
    /// page block.
    fn selected_sub_page(&self) -> Option<DocumentId> {
        let group = self.selected_group()?;
        (group.len() == 1)
            .then(|| self.page().blocks[group.start].kind.linked_page())
            .flatten()
    }

    /// The main list: "Change icon" on a single sub-page, then both groups.
    /// A single sub-page has no "Font": its block shows only a title, in
    /// the app's font.
    fn main_block_menu_entries(&self) -> Vec<BlockMenuEntry> {
        let is_one_sub_page = self.selected_sub_page().is_some();
        is_one_sub_page
            .then_some(BlockMenuEntry::ChangeIcon)
            .into_iter()
            .chain(BlockMenuEntry::FIRST_GROUP)
            .filter(|&entry| !(is_one_sub_page && entry == BlockMenuEntry::Font))
            .chain(BlockMenuEntry::SECOND_GROUP)
            .collect()
    }

    /// What was typed in "Search actions", in lower case.
    fn block_menu_query(&self) -> String {
        self.block_menu
            .as_ref()
            .map(|menu| menu.search_field.text().trim().to_lowercase())
            .unwrap_or_default()
    }

    /// The lines the menu shows: the main list, or what matches the search
    /// (every action that can be picked, block types and fonts included).
    fn visible_block_menu_entries(&self) -> Vec<BlockMenuEntry> {
        let query = self.block_menu_query();
        if query.is_empty() {
            return self.main_block_menu_entries();
        }
        let is_one_sub_page = self.selected_sub_page().is_some();
        let fonts = if is_one_sub_page {
            Vec::new()
        } else {
            BlockSubmenu::Font.entries()
        };
        is_one_sub_page
            .then_some(BlockMenuEntry::ChangeIcon)
            .into_iter()
            .chain(BlockMenuEntry::SECOND_GROUP)
            .chain(BlockSubmenu::TurnInto.entries())
            .chain(fonts)
            .filter(|entry| entry.is_enabled() && entry.search_text().contains(&query))
            .collect()
    }

    /// Closes the block menu (the blocks stay selected). Returns `false` when
    /// it wasn't open.
    pub(super) fn close_block_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.block_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// The search changed: the highlight goes back to the first line.
    pub(super) fn restart_block_menu_highlight(&mut self) {
        if let Some(menu) = &mut self.block_menu {
            menu.highlighted = 0;
            menu.submenu = None;
            menu.submenu_highlighted = None;
        }
    }

    // --- Keyboard -------------------------------------------------------------

    /// Up or Down while the menu is open: moves the highlight, in the
    /// sub-menu when the keyboard went into it. Returns `false` when the
    /// menu isn't open.
    pub(super) fn move_block_menu_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = &self.block_menu else {
            return false;
        };
        let (submenu, submenu_highlighted, highlighted) =
            (menu.submenu, menu.submenu_highlighted, menu.highlighted);
        let visible_entries = self.visible_block_menu_entries();
        let Some(menu) = &mut self.block_menu else {
            return false;
        };
        match (submenu, submenu_highlighted) {
            (Some(submenu), Some(line)) => {
                let next = next_enabled(&submenu.entries(), line, moving_down);
                menu.submenu_highlighted = Some(next);
            }
            _ => {
                menu.highlighted = next_enabled(&visible_entries, highlighted, moving_down);
                menu.submenu = None;
            }
        }
        cx.notify();
        true
    }

    /// Enter while the menu is open: picks the highlighted line. Returns
    /// `false` when the menu isn't open.
    pub(super) fn pick_highlighted_block_menu_line(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &self.block_menu else {
            return false;
        };
        let entry = match (menu.submenu, menu.submenu_highlighted) {
            (Some(submenu), Some(line)) => submenu.entries().get(line).copied(),
            _ => self
                .visible_block_menu_entries()
                .get(menu.highlighted)
                .copied(),
        };
        if let Some(entry) = entry {
            self.run_block_menu_entry(entry, cx);
        }
        true
    }

    /// Right on "Turn into" or "Font" opens its sub-menu; Left closes it.
    /// Returns `false` when the menu isn't open or the arrow has nothing to
    /// do there: it then moves the cursor of "Search actions".
    pub(super) fn switch_block_menu_page(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        if self.block_menu.is_none() || !self.block_menu_query().is_empty() {
            return false;
        }
        let entries = self.visible_block_menu_entries();
        let Some(menu) = &mut self.block_menu else {
            return false;
        };
        if forward {
            let Some(submenu) = entries
                .get(menu.highlighted)
                .and_then(|entry| entry.submenu())
            else {
                return false;
            };
            menu.submenu = Some(submenu);
            menu.submenu_highlighted = Some(first_enabled(&submenu.entries()));
        } else {
            if menu.submenu_highlighted.is_none() {
                return false;
            }
            menu.submenu = None;
            menu.submenu_highlighted = None;
        }
        cx.notify();
        true
    }

    /// Escape while the menu is open: closes the sub-menu the keyboard is
    /// in, or else the menu. Returns `false` when the menu isn't open.
    pub(super) fn escape_open_block_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.block_menu.is_none() {
            return false;
        }
        self.escape_block_menu(cx);
        true
    }

    /// Escape: closes the sub-menu the keyboard is in, or else the menu.
    pub(super) fn escape_block_menu(&mut self, cx: &mut Context<Self>) {
        if self.switch_block_menu_page(false, cx) {
            return;
        }
        self.close_block_menu(cx);
    }

    // --- Mouse ----------------------------------------------------------------

    /// The mouse rests on a line of the main list: it becomes the
    /// highlighted one, and opens its sub-menu (closing any other).
    fn hover_block_menu_entry(
        &mut self,
        line_index: usize,
        entry: BlockMenuEntry,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.block_menu else {
            return;
        };
        let submenu = entry.submenu();
        if menu.highlighted == line_index && menu.submenu == submenu {
            return;
        }
        menu.highlighted = line_index;
        menu.submenu = submenu;
        menu.submenu_highlighted = None;
        cx.notify();
    }

    // --- Actions --------------------------------------------------------------

    /// Runs a line of the menu on the selected blocks.
    fn run_block_menu_entry(&mut self, entry: BlockMenuEntry, cx: &mut Context<Self>) {
        if let Some(submenu) = entry.submenu() {
            if let Some(menu) = &mut self.block_menu {
                menu.submenu = Some(submenu);
                menu.submenu_highlighted = Some(first_enabled(&submenu.entries()));
            }
            return cx.notify();
        }
        match entry {
            BlockMenuEntry::ChangeIcon => {
                let sub_page = self.selected_sub_page();
                let position = self.block_menu.as_ref().map(|menu| match menu.anchor {
                    BlockMenuAnchor::Handle(position) | BlockMenuAnchor::Pointer(position) => {
                        position
                    }
                });
                self.close_block_menu(cx);
                if let (Some(sub_page), Some(position)) = (sub_page, position) {
                    self.open_icon_picker(sub_page, position, cx);
                }
            }
            BlockMenuEntry::Copy => {
                self.close_block_menu(cx);
                self.copy_selected_blocks(cx);
            }
            BlockMenuEntry::Paste => {
                self.close_block_menu(cx);
                self.paste_clipboard(cx);
            }
            BlockMenuEntry::Duplicate => {
                self.close_block_menu(cx);
                self.duplicate_blocks(cx);
            }
            BlockMenuEntry::CollapseToPage => {
                self.close_block_menu(cx);
                self.collapse_selected_blocks_to_page(cx);
            }
            BlockMenuEntry::Delete => {
                self.close_block_menu(cx);
                self.delete_selected_blocks(cx);
            }
            BlockMenuEntry::Kind(kind) => self.turn_selection_into(kind, cx),
            BlockMenuEntry::FontChoice(font) => self.set_selection_font(font, cx),
            BlockMenuEntry::TurnInto | BlockMenuEntry::Font | BlockMenuEntry::Color => {}
        }
    }

    /// Closes the menu, and draws the selected blocks in `font`.
    fn set_selection_font(&mut self, font: BlockFont, cx: &mut Context<Self>) {
        self.close_block_menu(cx);
        if let Some(group) = self.selected_group() {
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| page.set_font(group, font));
        }
    }

    /// The font of all the selected blocks, if they share one (its line in
    /// the "Font" sub-menu is ticked).
    fn selection_font(&self) -> Option<BlockFont> {
        let group = self.selected_group()?;
        let mut fonts = self.page().blocks[group]
            .iter()
            .filter(|block| block.kind.has_text())
            .map(|block| block.font);
        let first = fonts.next()?;
        fonts.all(|font| font == first).then_some(first)
    }

    /// Closes the menu, and turns the selected blocks into `kind`. Every
    /// action closes the menu first: most of them do nothing while a field
    /// (here, "Search actions") has the keyboard.
    fn turn_selection_into(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        self.close_block_menu(cx);
        self.turn_selected_blocks_into(kind, cx);
    }

    // --- Drawing ----------------------------------------------------------------

    /// The block menu and its sub-menu, over the page, when open.
    pub(super) fn render_block_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.block_menu.as_ref()?;
        let window_width = window.viewport_size().width;
        let block_bottom = self
            .selected_group()
            .and_then(|group| self.block_list.bounds_for_item(group.end - 1))
            .map(|bounds| bounds.bottom());
        let origin = block_menu_origin(menu.anchor, block_bottom, window_width);
        let query = self.block_menu_query();
        let entries = self.visible_block_menu_entries();
        let current_font = self.selection_font();
        let line = |line_index: usize, entry: BlockMenuEntry, cx: &mut Context<Self>| {
            let hover_key = ("block-menu", line_index);
            let highlighted = menu.highlighted == line_index;
            self.block_menu_line(entry, highlighted, hover_key, current_font, cx)
                .map(|button| {
                    button
                        .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                            editor.hover_menu_button(hover_key, *is_hovered, cx);
                            if *is_hovered {
                                editor.hover_block_menu_entry(line_index, entry, cx);
                            }
                        }))
                        .into_any_element()
                })
                .unwrap_or_else(|faded| faded)
        };

        let mut lines = entries.iter().copied().enumerate();
        let content = if query.is_empty() {
            let first_group_length = entries.len() - BlockMenuEntry::SECOND_GROUP.len();
            let first_group: Vec<AnyElement> = lines
                .by_ref()
                .take(first_group_length)
                .map(|(line_index, entry)| line(line_index, entry, cx))
                .collect();
            let second_group: Vec<AnyElement> = lines
                .map(|(line_index, entry)| line(line_index, entry, cx))
                .collect();
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme::MENU_SECTION_GAP))
                .child(
                    menu::title(self.block_menu_title()).px(px(theme::BLOCK_MENU_TITLE_PADDING_X)),
                )
                .child(menu::group().children(first_group))
                .child(menu::separator())
                .child(menu::group().children(second_group))
        } else if entries.is_empty() {
            div()
                .w_full()
                .child(menu::title("No results").px(px(theme::BLOCK_MENU_TITLE_PADDING_X)))
        } else {
            let results: Vec<AnyElement> = lines
                .map(|(line_index, entry)| line(line_index, entry, cx))
                .collect();
            div().w_full().child(menu::group().children(results))
        };

        let window_height = window.viewport_size().height;
        let menu_height = if query.is_empty() {
            let second_group = BlockMenuEntry::SECOND_GROUP.len();
            block_menu_height(entries.len() - second_group, second_group, None)
        } else {
            block_menu_height(0, 0, Some(entries.len()))
        };
        let (menu_top, menu_cut_height) =
            menu::fit_in_window_height(origin.y, px(menu_height), window_height);

        let submenu_place = menu.submenu.map(|submenu| {
            let line_index = entries
                .iter()
                .position(|entry| entry.submenu() == Some(submenu))
                .unwrap_or_default();
            let wanted_top =
                menu_top + px(first_group_line_top(line_index) - theme::BLOCK_MENU_PADDING);
            let height = px(submenu_height(submenu.entries().len()));
            let (top, cut_height) = menu::fit_in_window_height(wanted_top, height, window_height);
            let side = px(theme::MENU_WIDTH + theme::SUBMENU_GAP);
            let left = if submenu_fits_on_the_right(origin.x, window_width) {
                origin.x + side
            } else {
                origin.x - side
            };
            let bounds = Bounds::new(
                point(left, top),
                size(px(theme::MENU_WIDTH), cut_height.unwrap_or(height)),
            );
            (submenu, bounds, cut_height)
        });
        let submenu_bounds = submenu_place.map(|(_, bounds, _)| bounds);

        let main_panel = menu::panel("block-menu")
            .debug_selector(|| "block-menu".to_string())
            .child(self.popover_layers())
            .p(px(theme::BLOCK_MENU_PADDING))
            .gap(px(theme::MENU_SEARCH_GAP))
            .when_some(menu_cut_height, |panel, height| {
                panel.max_h(height).overflow_y_scroll()
            })
            // A press outside the menu closes it, unless it is in the
            // sub-menu.
            .on_mouse_down_out(cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                if submenu_bounds.is_some_and(|bounds| bounds.contains(&event.position)) {
                    return;
                }
                editor.close_block_menu(cx);
            }))
            .child(
                menu.search_field
                    .render(menu::search_box(), "Search actions"),
            )
            .child(content);

        let submenu_panel = submenu_place.map(|(submenu, bounds, cut_height)| {
            let lines: Vec<AnyElement> = submenu
                .entries()
                .into_iter()
                .enumerate()
                .map(|(submenu_line, entry)| {
                    let highlighted = menu.submenu_highlighted == Some(submenu_line);
                    let hover_key = ("block-submenu", submenu_line);
                    self.block_menu_line(entry, highlighted, hover_key, current_font, cx)
                        .map(|button| {
                            button
                                .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                                    editor.hover_menu_button(hover_key, *is_hovered, cx);
                                }))
                                .into_any_element()
                        })
                        .unwrap_or_else(|faded| faded)
                })
                .collect();
            let panel = menu::panel("block-submenu")
                .debug_selector(|| "block-submenu".to_string())
                .child(self.popover_layers())
                .p(px(theme::BLOCK_MENU_PADDING))
                .when_some(cut_height, |panel, height| {
                    panel.max_h(height).overflow_y_scroll()
                })
                .child(menu::group().children(lines));
            let fade_id = ("block-submenu-fade", submenu as usize);
            deferred(
                anchored()
                    .position(bounds.origin)
                    .child(menu::fade_in(fade_id, panel)),
            )
            .with_priority(1)
        });

        Some(
            div()
                .child(
                    deferred(
                        anchored()
                            .position(point(origin.x, menu_top))
                            .child(menu::fade_in("block-menu-fade", main_panel)),
                    )
                    .with_priority(1),
                )
                .children(submenu_panel)
                .into_any_element(),
        )
    }

    /// The grey title of the menu: the type of the selected blocks, when
    /// they share one.
    fn block_menu_title(&self) -> SharedString {
        let Some(group) = self.selected_group() else {
            return SharedString::default();
        };
        let blocks = &self.page().blocks[group];
        let first_kind = blocks[0].kind.label();
        if blocks.iter().all(|block| block.kind.label() == first_kind) {
            first_kind.into()
        } else {
            "Blocks".into()
        }
    }

    /// One line of the menu: a button that runs `entry` when clicked
    /// (`Ok`), or a faded line when it can't be picked yet (`Err`). A font
    /// is drawn in itself, and ticked when the selected blocks use it. The
    /// caller adds its `on_hover`, which feeds the hover trail at
    /// `hover_key`.
    fn block_menu_line(
        &self,
        entry: BlockMenuEntry,
        highlighted: bool,
        hover_key: menu::MenuButtonKey,
        current_font: Option<BlockFont>,
        cx: &mut Context<Self>,
    ) -> Result<gpui::Stateful<gpui::Div>, AnyElement> {
        let hover_amount = self.menu_hover_amount(hover_key);
        let shortcut = match entry {
            BlockMenuEntry::FontChoice(font) if current_font == Some(font) => Shortcut::Hint("✓"),
            _ => entry.shortcut(),
        };
        let font_family = match entry {
            BlockMenuEntry::FontChoice(font) => {
                Some(theme::block_font_family(BlockKind::Paragraph, font))
            }
            _ => None,
        };
        if !entry.is_enabled() {
            return Err(menu::disabled_button(entry.icon(), entry.label(), shortcut)
                .when_some(font_family, |line, family| line.font_family(family))
                .into_any_element());
        }
        let selector = entry.selector();
        let id = SharedString::from(selector.clone());
        let line = if entry == BlockMenuEntry::Delete {
            let is_lit = highlighted || hover_amount >= 1.;
            menu::destructive_button(id, entry.icon(), entry.label(), shortcut, is_lit)
        } else {
            menu::button(id, entry.icon(), entry.label(), shortcut)
        };
        Ok(line
            .debug_selector(move || selector.clone())
            .when_some(font_family, |line, family| line.font_family(family))
            .when(hover_amount > 0., |line| {
                line.bg(theme::hover().opacity(hover_amount))
            })
            .when(highlighted, |line| line.bg(theme::hover()))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.run_block_menu_entry(entry, cx);
            })))
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    #[test]
    fn the_menu_opens_left_of_the_block_when_there_is_room() {
        let handle = point(px(500.), px(200.));
        let origin = block_menu_origin(BlockMenuAnchor::Handle(handle), None, px(1200.));
        assert!(
            origin.x + px(theme::MENU_WIDTH) < handle.x,
            "left of the handle"
        );
        assert!(origin.y < handle.y, "level with the block");
    }

    #[test]
    fn without_room_on_the_left_the_menu_opens_under_the_block() {
        let handle = point(px(120.), px(200.));
        let origin = block_menu_origin(BlockMenuAnchor::Handle(handle), Some(px(260.)), px(1200.));
        assert!(origin.y > px(260.), "under the block");
        assert!(origin.x >= px(theme::MENU_WINDOW_MARGIN));
    }

    #[test]
    fn a_menu_never_passes_the_window_edges() {
        let near_the_right = point(px(1190.), px(300.));
        let origin = block_menu_origin(BlockMenuAnchor::Pointer(near_the_right), None, px(1200.));
        assert_eq!(
            origin.x + px(theme::MENU_WIDTH + theme::MENU_WINDOW_MARGIN),
            px(1200.)
        );
    }

    #[test]
    fn a_tall_submenu_moves_up_to_stay_in_the_window() {
        let height = px(submenu_height(turn_into_kinds().len()));
        let (top, cut) = menu::fit_in_window_height(px(300.), height, px(600.));
        assert_eq!(cut, None);
        assert_eq!(top + height, px(600. - theme::MENU_WINDOW_MARGIN));
    }

    #[test]
    fn a_submenu_taller_than_the_window_scrolls() {
        let (top, cut) = menu::fit_in_window_height(px(100.), px(900.), px(500.));
        assert_eq!(top, px(theme::MENU_WINDOW_MARGIN));
        assert_eq!(cut, Some(px(500. - 2. * theme::MENU_WINDOW_MARGIN)));
    }

    #[test]
    fn a_submenu_with_room_stays_level_with_its_line() {
        let (top, cut) = menu::fit_in_window_height(px(100.), px(200.), px(800.));
        assert_eq!((top, cut), (px(100.), None));
    }

    #[test]
    fn a_submenu_opens_on_the_side_where_it_fits() {
        assert!(submenu_fits_on_the_right(px(100.), px(1200.)));
        assert!(!submenu_fits_on_the_right(px(900.), px(1200.)));
    }

    #[test]
    fn the_search_skips_faded_lines_and_finds_block_types() {
        let heading = BlockMenuEntry::Kind(BlockKind::Heading1);
        assert!(heading.search_text().contains("turn into"));
        assert!(!BlockMenuEntry::Color.is_enabled());
        let entries = [
            BlockMenuEntry::TurnInto,
            BlockMenuEntry::Color,
            BlockMenuEntry::Font,
        ];
        assert_eq!(next_enabled(&entries, 0, true), 2, "\"Colour\" is skipped");
        assert_eq!(next_enabled(&entries, 2, true), 2, "stays on the last line");
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockFont, BlockKind, Caret};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{
        click, handle_of_block, open_editor, outline, point_in_block,
    };

    const TEXT: BlockKind = BlockKind::Paragraph;

    /// T / a / a1 (in a) / b / c
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (TEXT, "a", 0),
        (TEXT, "a1", 1),
        (TEXT, "b", 0),
        (TEXT, "c", 0),
    ];

    fn texts(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
        outline(editor, cx)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// Presses and releases the ⋮⋮ handle of a block without moving.
    fn click_handle(editor: &gpui::Entity<Editor>, block_index: usize, cx: &mut VisualTestContext) {
        let handle = handle_of_block(editor, block_index, cx);
        cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(handle, MouseButton::Left, Modifiers::none());
    }

    /// `None` when the menu is closed; otherwise its open sub-menu, if any.
    fn menu_state(
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> Option<Option<BlockSubmenu>> {
        editor.read_with(cx, |editor, _| {
            editor.block_menu.as_ref().map(|menu| menu.submenu)
        })
    }

    #[test]
    fn turn_into_offers_every_type_that_holds_text() {
        let kinds = turn_into_kinds();
        assert!(kinds.contains(&BlockKind::Bulleted));
        assert!(!kinds.contains(&BlockKind::Divider));
        assert_eq!(kinds[0], BlockKind::Paragraph, "in the `/` menu's order");
    }

    #[gpui::test]
    fn the_right_click_menu_of_a_sub_page_changes_its_icon(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let parent = workspace.create_page("Parent");
        let child = workspace.create_sub_page(parent, 1, "Child").unwrap();
        let (editor, cx) = crate::editor::test_support::open_editor_on(
            cx,
            workspace,
            parent,
            atelier_core::Caret::new(1, 0),
        );
        let child_block = editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .position(|block| block.kind.linked_page() == Some(child))
                .unwrap()
        });
        editor.update_in(cx, |editor, window, cx| {
            editor.open_block_menu_on(child_block, gpui::point(px(40.), px(40.)), window, cx);
        });
        editor.read_with(cx, |editor, _| {
            let entries = editor.main_block_menu_entries();
            assert_eq!(entries[0], BlockMenuEntry::ChangeIcon);
            assert!(
                !entries.contains(&BlockMenuEntry::Font),
                "a sub-page's block has no font to choose"
            );
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(editor.block_menu.is_none());
            assert!(editor.icon_picker.is_some(), "the app's one picker");
        });
        cx.simulate_input("rocket");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(child).unwrap().icon,
                Some(atelier_core::PageIcon::emoji("🚀"))
            );
            assert_eq!(editor.page().icon, None, "the open page keeps its own");
        });
    }

    #[gpui::test]
    fn change_icon_is_only_offered_on_a_sub_page(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update_in(cx, |editor, window, cx| {
            editor.open_block_menu_on(1, gpui::point(px(40.), px(40.)), window, cx);
        });
        editor.read_with(cx, |editor, _| {
            let every_block: Vec<_> = BlockMenuEntry::FIRST_GROUP
                .into_iter()
                .chain(BlockMenuEntry::SECOND_GROUP)
                .collect();
            assert_eq!(editor.main_block_menu_entries(), every_block);
        });
    }

    #[gpui::test]
    fn clicking_the_handle_selects_the_block_and_opens_the_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 1, cx);
        assert_eq!(menu_state(&editor, cx), Some(None));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3), "\"a\" with its child");
        });
    }

    #[gpui::test]
    fn dragging_the_handle_opens_no_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let handle = handle_of_block(&editor, 1, cx);
        let further_down = gpui::point(handle.x, handle.y + gpui::px(60.));
        cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(further_down, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(further_down, MouseButton::Left, Modifiers::none());
        assert_eq!(menu_state(&editor, cx), None);
    }

    #[gpui::test]
    fn a_right_click_on_a_block_selects_it_and_opens_the_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let in_b = point_in_block(&editor, 3, 0., cx);
        cx.simulate_mouse_down(in_b, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(in_b, MouseButton::Right, Modifiers::none());
        assert_eq!(menu_state(&editor, cx), Some(None));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4))
        });
    }

    /// A page "Parent" holding "text", then a link to its sub-page "Child".
    fn page_with_a_sub_page(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<Editor>,
        &mut VisualTestContext,
        atelier_core::DocumentId,
    ) {
        let mut workspace = atelier_core::Workspace::new();
        let parent = workspace.create_page("Parent");
        workspace.edit_page(parent, |page| page.replace_text(1, 0..0, "text"));
        let child = workspace.create_sub_page(parent, 1, "Child").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, parent, Caret::new(1, 0));
        (editor, cx, child)
    }

    fn child_is_in_the_trash(
        editor: &gpui::Entity<Editor>,
        child: atelier_core::DocumentId,
        cx: &mut VisualTestContext,
    ) -> bool {
        editor.read_with(cx, |editor, _| editor.workspace.is_in_trash(child))
    }

    #[gpui::test]
    fn delete_in_the_menu_of_a_sub_page_moves_it_to_the_trash(cx: &mut TestAppContext) {
        let (editor, cx, child) = page_with_a_sub_page(cx);
        click_handle(&editor, 2, cx);
        assert_eq!(menu_state(&editor, cx), Some(None));
        click("block-menu-delete", cx);
        assert!(child_is_in_the_trash(&editor, child, cx));
        assert_eq!(texts(&editor, cx), ["Parent", "text"]);
        cx.simulate_keystrokes("secondary-z");
        assert!(!child_is_in_the_trash(&editor, child, cx), "one undo step");
        assert_eq!(texts(&editor, cx).len(), 3);
    }

    #[gpui::test]
    fn backspace_on_a_selected_sub_page_moves_it_to_the_trash(cx: &mut TestAppContext) {
        let (editor, cx, child) = page_with_a_sub_page(cx);
        click_handle(&editor, 2, cx);
        cx.simulate_keystrokes("escape backspace");
        assert!(child_is_in_the_trash(&editor, child, cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.caret,
                Caret::new(1, "text".len()),
                "at the end of the text above"
            );
        });
    }

    #[gpui::test]
    fn a_right_click_on_a_sub_page_opens_its_menu(cx: &mut TestAppContext) {
        let (editor, cx, _) = page_with_a_sub_page(cx);
        cx.run_until_parked();
        let link = cx
            .debug_bounds("page-link-title-2")
            .expect("the link is drawn")
            .center();
        cx.simulate_mouse_down(link, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(link, MouseButton::Right, Modifiers::none());
        assert_eq!(menu_state(&editor, cx), Some(None));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(2..3));
        });
    }

    #[gpui::test]
    fn a_right_click_inside_the_selection_keeps_all_of_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down");
        let in_c = point_in_block(&editor, 4, 0., cx);
        cx.simulate_mouse_down(in_c, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(in_c, MouseButton::Right, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5))
        });
    }

    #[gpui::test]
    fn collapse_to_page_opens_a_new_page_holding_the_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        let page_id = editor.read_with(cx, |editor, _| editor.shown_page);
        cx.simulate_keystrokes("shift-down");
        let in_c = point_in_block(&editor, 4, 0., cx);
        cx.simulate_mouse_down(in_c, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(in_c, MouseButton::Right, Modifiers::none());
        click("block-menu-collapse-to-page", cx);

        let new_page = editor.read_with(cx, |editor, _| {
            assert_ne!(editor.shown_page, page_id, "the new page opens");
            assert_eq!(editor.caret, Caret::new(0, 0), "ready for its title");
            assert_eq!(
                editor.workspace.info(editor.shown_page).unwrap().parent,
                Some(page_id)
            );
            editor.shown_page
        });
        assert_eq!(texts(&editor, cx), ["", "b", "c"]);
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(page_id).unwrap();
            assert_eq!(page.blocks.len(), 4);
            assert_eq!(page.blocks[3].kind.linked_page(), Some(new_page));
        });
    }

    #[gpui::test]
    fn one_undo_puts_back_the_collapsed_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let page_id = editor.read_with(cx, |editor, _| editor.shown_page);
        click_handle(&editor, 1, cx);
        click("block-menu-collapse-to-page", cx);
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.shown_page, page_id, "back on the page");
        });
        assert_eq!(texts(&editor, cx), ["T", "a", "a1", "b", "c"]);
    }

    #[gpui::test]
    fn delete_in_the_menu_deletes_the_selected_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 1, cx);
        click("block-menu-delete", cx);
        assert_eq!(texts(&editor, cx), ["T", "b", "c"]);
        assert_eq!(menu_state(&editor, cx), None);
    }

    #[gpui::test]
    fn duplicate_in_the_menu_copies_the_blocks_below(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        click("block-menu-duplicate", cx);
        assert_eq!(texts(&editor, cx), ["T", "a", "a1", "b", "b", "c"]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(4..5), "the copy is selected");
        });
    }

    #[gpui::test]
    fn turn_into_by_clicking_changes_the_type(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        click("block-menu-turn-into", cx);
        assert_eq!(menu_state(&editor, cx), Some(Some(BlockSubmenu::TurnInto)));
        click("block-menu-kind-1", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[3].kind, turn_into_kinds()[1]);
            assert_eq!(editor.selected_group(), Some(3..4), "still selected");
        });
        assert_eq!(menu_state(&editor, cx), None);
    }

    #[gpui::test]
    fn the_menu_works_with_the_keyboard(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        // "Turn into" is highlighted first: Right opens the list, Left goes
        // back, Enter opens it again.
        cx.simulate_keystrokes("right");
        assert_eq!(menu_state(&editor, cx), Some(Some(BlockSubmenu::TurnInto)));
        cx.simulate_keystrokes("left");
        assert_eq!(menu_state(&editor, cx), Some(None));
        cx.simulate_keystrokes("enter down down enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[3].kind, turn_into_kinds()[2]);
        });
        assert_eq!(
            texts(&editor, cx),
            ["T", "a", "a1", "b", "c"],
            "nothing else changed"
        );
    }

    fn fonts(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Vec<BlockFont> {
        editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .map(|block| block.font)
                .collect()
        })
    }

    #[gpui::test]
    fn font_in_the_menu_draws_the_selected_blocks_in_serif(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 1, cx);
        click("block-menu-font", cx);
        assert_eq!(menu_state(&editor, cx), Some(Some(BlockSubmenu::Font)));
        click("block-menu-font-1", cx);
        assert_eq!(
            fonts(&editor, cx),
            [
                BlockFont::Sans,
                BlockFont::Serif,
                BlockFont::Serif,
                BlockFont::Sans,
                BlockFont::Sans
            ],
            "\"a\" and its child"
        );
        assert_eq!(menu_state(&editor, cx), None);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(fonts(&editor, cx), [BlockFont::Sans; 5], "one undo step");
    }

    #[gpui::test]
    fn the_font_page_works_with_the_keyboard_and_ticks_the_current_font(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        // "Font" is the third line: "Colour", faded, is skipped.
        cx.simulate_keystrokes("down right");
        assert_eq!(menu_state(&editor, cx), Some(Some(BlockSubmenu::Font)));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selection_font(), Some(BlockFont::Sans));
        });
        cx.simulate_keystrokes("down enter");
        assert_eq!(fonts(&editor, cx)[3], BlockFont::Serif);
    }

    #[gpui::test]
    fn mono_can_be_chosen_like_the_other_fonts(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        // The third font of the page "Font", the last one.
        cx.simulate_keystrokes("down right down down enter");
        assert_eq!(fonts(&editor, cx)[3], BlockFont::Mono);
    }

    #[test]
    fn code_keeps_its_fixed_width_font_whatever_the_block_font() {
        use crate::theme::{
            CODE_FONT_FAMILY, SERIF_FONT_FAMILY, UI_FONT_FAMILY, block_font_family,
        };
        assert_eq!(
            block_font_family(BlockKind::Paragraph, BlockFont::Serif),
            SERIF_FONT_FAMILY
        );
        assert_eq!(
            block_font_family(BlockKind::Heading1, BlockFont::Sans),
            UI_FONT_FAMILY
        );
        assert_eq!(
            block_font_family(BlockKind::Paragraph, BlockFont::Mono),
            CODE_FONT_FAMILY,
            "Mono is drawn in Lilex"
        );
        assert_eq!(
            block_font_family(BlockKind::Code, BlockFont::Serif),
            CODE_FONT_FAMILY
        );
    }

    #[gpui::test]
    fn the_search_finds_block_types_and_enter_picks_one(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.simulate_input("heading 2");
        // The plain heading comes first, so Enter picks it.
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.visible_block_menu_entries(),
                [
                    BlockMenuEntry::Kind(BlockKind::Heading2),
                    BlockMenuEntry::Kind(BlockKind::ToggleHeading2 { open: true }),
                ]
            );
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[3].kind, BlockKind::Heading2);
        });
        assert_eq!(menu_state(&editor, cx), None);
        assert_eq!(
            texts(&editor, cx),
            ["T", "a", "a1", "b", "c"],
            "nothing typed"
        );
    }

    #[gpui::test]
    fn resting_on_turn_into_opens_its_submenu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.run_until_parked();
        let turn_into = cx.debug_bounds("block-menu-turn-into").unwrap().center();
        cx.simulate_mouse_move(turn_into, None, Modifiers::none());
        assert_eq!(menu_state(&editor, cx), Some(Some(BlockSubmenu::TurnInto)));
        let copy = cx.debug_bounds("block-menu-copy").unwrap().center();
        cx.simulate_mouse_move(copy, None, Modifiers::none());
        assert_eq!(
            menu_state(&editor, cx),
            Some(None),
            "another line closes it"
        );
    }

    #[gpui::test]
    fn paste_in_the_menu_puts_the_clipboard_after_the_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        click("block-menu-copy", cx);
        click_handle(&editor, 4, cx);
        click("block-menu-paste", cx);
        assert_eq!(texts(&editor, cx), ["T", "a", "a1", "b", "c", "b"]);
    }

    #[gpui::test]
    fn the_computed_heights_match_the_drawn_menus(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        click("block-menu-turn-into", cx);
        let drawn_menu = cx.debug_bounds("block-menu").unwrap();
        let first_group = BlockMenuEntry::FIRST_GROUP.len();
        let second_group = BlockMenuEntry::SECOND_GROUP.len();
        assert_eq!(
            drawn_menu.size.height,
            px(block_menu_height(first_group, second_group, None))
        );
        let drawn_submenu = cx.debug_bounds("block-submenu").unwrap();
        assert_eq!(
            drawn_submenu.size.height,
            px(submenu_height(turn_into_kinds().len()))
        );
        let turn_into = cx.debug_bounds("block-menu-turn-into").unwrap();
        let first_kind = cx.debug_bounds("block-menu-kind-0").unwrap();
        assert_eq!(
            first_kind.top(),
            turn_into.top(),
            "level with its line when there is room"
        );
    }

    #[gpui::test]
    fn shortcuts_act_on_the_selected_blocks_while_the_search_is_empty(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.simulate_keystrokes("secondary-c");
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        assert_eq!(clipboard.text().unwrap().trim(), "b", "the block is copied");
        assert_eq!(menu_state(&editor, cx), None, "the menu closes");
        click_handle(&editor, 3, cx);
        cx.simulate_keystrokes("backspace");
        assert_eq!(texts(&editor, cx), ["T", "a", "a1", "c"]);
        assert_eq!(menu_state(&editor, cx), None);
    }

    #[gpui::test]
    fn once_something_is_typed_the_keys_edit_the_search(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.simulate_input("dup");
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.block_menu.as_ref().unwrap().search_field.text(),
                "du"
            );
        });
        assert_eq!(
            texts(&editor, cx),
            ["T", "a", "a1", "b", "c"],
            "no block deleted"
        );
    }

    #[gpui::test]
    fn escape_closes_the_menu_and_keeps_the_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(menu_state(&editor, cx), None);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4))
        });
    }
}
