//! The block menu, as in Notion: a click on a block's ⋮⋮ handle, or a
//! right-click on the block, selects it (or keeps the selection it belongs
//! to) and opens a menu of what can be done to the selected blocks:
//! "Turn into" (a second page listing the block types), "Duplicate",
//! "Copy" and "Delete".
//!
//! The menu is driven by the mouse or the keyboard: Up and Down move the
//! highlight, Enter (or Right on "Turn into") picks, Left goes back from the
//! list of types, Escape closes. What each action does is the core's job
//! (`Page::turn_blocks_into`, `duplicate_blocks`, `delete_blocks`), called
//! through the block selection's own functions.
//!
//! What the menu holds ([`BlockMenuAction`], [`turn_into_kinds`]) is kept
//! apart from how it is drawn ([`Editor::render_block_menu`]), so the look
//! can change without touching the behavior.

use atelier_core::BlockKind;
use gpui::{
    AnyElement, Context, MouseButton, Pixels, Point, SharedString, Window, anchored, deferred, div,
    prelude::*, px,
};

use super::Editor;
use super::cell_editing::{menu_line, menu_panel};
use crate::theme;

/// The block menu while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BlockMenu {
    /// Where it opens (the handle, or the right-click), in the window.
    position: Point<Pixels>,
    /// Its main page, or the list of block types.
    pub(super) page: BlockMenuPage,
    /// The highlighted line of the page shown.
    pub(super) highlighted: usize,
}

/// The two pages of the block menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockMenuPage {
    /// The actions ([`BlockMenuAction`]).
    Main,
    /// The block types of "Turn into" ([`turn_into_kinds`]).
    TurnInto,
}

/// One line of the main page of the block menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockMenuAction {
    TurnInto,
    Duplicate,
    Copy,
    Delete,
}

impl BlockMenuAction {
    /// The lines of the main page, in order.
    pub(super) const ALL: [BlockMenuAction; 4] = [
        BlockMenuAction::TurnInto,
        BlockMenuAction::Duplicate,
        BlockMenuAction::Copy,
        BlockMenuAction::Delete,
    ];

    fn label(self) -> &'static str {
        match self {
            BlockMenuAction::TurnInto => "Turn into",
            BlockMenuAction::Duplicate => "Duplicate",
            BlockMenuAction::Copy => "Copy",
            BlockMenuAction::Delete => "Delete",
        }
    }

    /// The shortcut shown on the right of the line.
    fn shortcut_hint(self) -> &'static str {
        let mac = cfg!(target_os = "macos");
        match self {
            BlockMenuAction::TurnInto => "›",
            BlockMenuAction::Duplicate if mac => "⌘D",
            BlockMenuAction::Duplicate => "Ctrl+D",
            BlockMenuAction::Copy if mac => "⌘C",
            BlockMenuAction::Copy => "Ctrl+C",
            BlockMenuAction::Delete => "Del",
        }
    }

    fn id(self) -> &'static str {
        match self {
            BlockMenuAction::TurnInto => "block-menu-turn-into",
            BlockMenuAction::Duplicate => "block-menu-duplicate",
            BlockMenuAction::Copy => "block-menu-copy",
            BlockMenuAction::Delete => "block-menu-delete",
        }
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

impl Editor {
    // --- Opening and closing ------------------------------------------------

    /// Opens the block menu at `position` for the selected blocks. Does
    /// nothing when no block is selected.
    pub(super) fn open_block_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.selected_group().is_none() {
            return;
        }
        self.block_menu = Some(BlockMenu {
            position,
            page: BlockMenuPage::Main,
            highlighted: 0,
        });
        cx.notify();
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
        self.open_block_menu(position, cx);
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

    // --- Keyboard -------------------------------------------------------------

    /// Up or Down while the menu is open: moves the highlight. Returns
    /// `false` when the menu isn't open.
    pub(super) fn move_block_menu_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = &mut self.block_menu else {
            return false;
        };
        let line_count = match menu.page {
            BlockMenuPage::Main => BlockMenuAction::ALL.len(),
            BlockMenuPage::TurnInto => turn_into_kinds().len(),
        };
        menu.highlighted = if moving_down {
            (menu.highlighted + 1).min(line_count - 1)
        } else {
            menu.highlighted.saturating_sub(1)
        };
        cx.notify();
        true
    }

    /// Enter while the menu is open: picks the highlighted line. Returns
    /// `false` when the menu isn't open.
    pub(super) fn pick_highlighted_block_menu_line(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.block_menu else {
            return false;
        };
        match menu.page {
            BlockMenuPage::Main => {
                self.run_block_menu_action(BlockMenuAction::ALL[menu.highlighted], cx);
            }
            BlockMenuPage::TurnInto => {
                self.turn_selection_into(turn_into_kinds()[menu.highlighted], cx);
            }
        }
        true
    }

    /// Right on "Turn into" opens its list; Left on the list goes back.
    /// Returns `false` when the menu isn't open (the arrows then move the
    /// cursor as usual).
    pub(super) fn switch_block_menu_page(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.block_menu else {
            return false;
        };
        let on_turn_into =
            BlockMenuAction::ALL.get(menu.highlighted) == Some(&BlockMenuAction::TurnInto);
        match (menu.page, forward) {
            (BlockMenuPage::Main, true) if on_turn_into => {
                menu.page = BlockMenuPage::TurnInto;
                menu.highlighted = 0;
            }
            (BlockMenuPage::TurnInto, false) => {
                menu.page = BlockMenuPage::Main;
                menu.highlighted = 0;
            }
            _ => {}
        }
        cx.notify();
        true
    }

    // --- Actions --------------------------------------------------------------

    /// Runs an action of the main page on the selected blocks.
    fn run_block_menu_action(&mut self, action: BlockMenuAction, cx: &mut Context<Self>) {
        match action {
            BlockMenuAction::TurnInto => {
                if let Some(menu) = &mut self.block_menu {
                    menu.page = BlockMenuPage::TurnInto;
                    menu.highlighted = 0;
                }
                return cx.notify();
            }
            BlockMenuAction::Duplicate => self.duplicate_blocks(cx),
            BlockMenuAction::Copy => {
                self.copy_selected_blocks(cx);
            }
            BlockMenuAction::Delete => {
                self.delete_selected_blocks(cx);
            }
        }
        self.close_block_menu(cx);
    }

    /// Turns the selected blocks into `kind`, and closes the menu.
    fn turn_selection_into(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        self.turn_selected_blocks_into(kind, cx);
        self.close_block_menu(cx);
    }

    // --- Drawing ----------------------------------------------------------------

    /// The block menu, over the page, when open.
    pub(super) fn render_block_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.block_menu?;
        let lines: Vec<AnyElement> = match menu.page {
            BlockMenuPage::Main => BlockMenuAction::ALL
                .into_iter()
                .enumerate()
                .map(|(line_index, action)| {
                    let label = action.label();
                    block_menu_line(
                        action.id(),
                        label,
                        action.shortcut_hint(),
                        menu.highlighted == line_index,
                    )
                    .when(action == BlockMenuAction::Delete, |line| {
                        line.text_color(theme::danger())
                    })
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.run_block_menu_action(action, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            BlockMenuPage::TurnInto => turn_into_kinds()
                .into_iter()
                .enumerate()
                .map(|(line_index, kind)| {
                    block_menu_line(
                        ("block-menu-kind", line_index),
                        kind.label(),
                        kind.markdown_shortcut().unwrap_or_default(),
                        menu.highlighted == line_index,
                    )
                    .debug_selector(move || format!("block-menu-kind-{line_index}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.turn_selection_into(kind, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
        };
        let title = match menu.page {
            BlockMenuPage::Main => None,
            BlockMenuPage::TurnInto => Some(
                menu_line("block-menu-back")
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("‹ Turn into")
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.switch_block_menu_page(false, cx);
                    })),
            ),
        };
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        menu_panel("block-menu")
                            .w(px(240.))
                            .pt(px(4.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_block_menu(cx);
                            }))
                            // A click inside must not reach the page below.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(title)
                            .children(lines),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// One line of the block menu: its label, and a hint on the right (a
/// shortcut, or the Markdown that types this block).
fn block_menu_line(
    id: impl Into<gpui::ElementId> + Clone,
    label: &'static str,
    hint: &'static str,
    highlighted: bool,
) -> gpui::Stateful<gpui::Div> {
    let selector: SharedString = match id.clone().into() {
        gpui::ElementId::Name(name) => name,
        _ => SharedString::default(),
    };
    menu_line(id)
        .when(!selector.is_empty(), |line| {
            line.debug_selector(move || selector.to_string())
        })
        .when(highlighted, |line| line.bg(theme::hover()))
        .child(div().flex_1().child(label))
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme::text_muted())
                .child(hint),
        )
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{handle_of_block, open_editor, outline, point_in_block};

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

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn menu_page(
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> Option<BlockMenuPage> {
        editor.read_with(cx, |editor, _| editor.block_menu.map(|menu| menu.page))
    }

    #[test]
    fn turn_into_offers_every_type_that_holds_text() {
        let kinds = turn_into_kinds();
        assert!(kinds.contains(&BlockKind::Bulleted));
        assert!(!kinds.contains(&BlockKind::Divider));
        assert_eq!(kinds[0], BlockKind::Paragraph, "in the `/` menu's order");
    }

    #[gpui::test]
    fn clicking_the_handle_selects_the_block_and_opens_the_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 1, cx);
        assert_eq!(menu_page(&editor, cx), Some(BlockMenuPage::Main));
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
        assert_eq!(menu_page(&editor, cx), None);
    }

    #[gpui::test]
    fn a_right_click_on_a_block_selects_it_and_opens_the_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let in_b = point_in_block(&editor, 3, 0., cx);
        cx.simulate_mouse_down(in_b, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(in_b, MouseButton::Right, Modifiers::none());
        assert_eq!(menu_page(&editor, cx), Some(BlockMenuPage::Main));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4))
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
    fn delete_in_the_menu_deletes_the_selected_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 1, cx);
        click("block-menu-delete", cx);
        assert_eq!(texts(&editor, cx), ["T", "b", "c"]);
        assert_eq!(menu_page(&editor, cx), None);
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
        assert_eq!(menu_page(&editor, cx), Some(BlockMenuPage::TurnInto));
        click("block-menu-kind-1", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[3].kind, turn_into_kinds()[1]);
            assert_eq!(editor.selected_group(), Some(3..4), "still selected");
        });
        assert_eq!(menu_page(&editor, cx), None);
    }

    #[gpui::test]
    fn the_menu_works_with_the_keyboard(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        // "Turn into" is highlighted first: Right opens the list, Left goes
        // back, Enter opens it again.
        cx.simulate_keystrokes("right");
        assert_eq!(menu_page(&editor, cx), Some(BlockMenuPage::TurnInto));
        cx.simulate_keystrokes("left");
        assert_eq!(menu_page(&editor, cx), Some(BlockMenuPage::Main));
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

    #[gpui::test]
    fn escape_closes_the_menu_and_keeps_the_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        click_handle(&editor, 3, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(menu_page(&editor, cx), None);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4))
        });
    }
}
