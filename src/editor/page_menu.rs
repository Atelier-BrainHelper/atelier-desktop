//! The page menu (Figma "Page Menu"): what can be done to a page, opened by
//! a right-click on its row in the sidebar or by the row's "…" button.
//!
//! - "Copy" puts the whole page in the clipboard: as a page (a paste in the
//!   sidebar's tree gives back a copy of it, with its sub-pages) and as
//!   Markdown, for other apps.
//! - "Duplicate" puts a copy right after the page.
//! - "Move to Bin" moves it to the trash (ADR 0011).
//! - "Add to favourites", "Rename", "Move to", "Open in new tab" and "Open
//!   in new window" are shown faded: they come in later steps.
//!
//! The look is the shared one of `menu`.

use atelier_core::{DocumentId, DocumentKind};
use gpui::{AnyElement, Context, Pixels, Point, prelude::*};

use super::Editor;
use super::menu::{self, Shortcut};

/// The page menu while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageMenu {
    /// The page it acts on.
    pub(super) page: DocumentId,
    /// Where it opens, in the window: the right-click, or the "…" button.
    position: Point<Pixels>,
}

impl Editor {
    /// Opens the page menu of `page` at `position`, closing any other one.
    pub(super) fn open_page_menu(
        &mut self,
        page: DocumentId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.page_menu = Some(PageMenu { page, position });
        cx.notify();
    }

    /// Closes the page menu. Returns `false` when it wasn't open.
    pub(super) fn close_page_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Delete or Backspace while the page menu is open: its page goes to
    /// the trash, wherever the cursor is (in the page's text, say). Returns
    /// `false` when the menu isn't open.
    pub(super) fn trash_page_of_open_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.page_menu else {
            return false;
        };
        self.move_page_to_trash(menu.page, cx);
        true
    }

    /// Whether the page menu of `page` is open.
    pub(super) fn has_page_menu_open_on(&self, page: DocumentId) -> bool {
        self.page_menu.is_some_and(|menu| menu.page == page)
    }

    // --- Drawing ------------------------------------------------------------

    /// The page menu, when open, above everything else.
    pub(super) fn render_page_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let PageMenu { page, position } = self.page_menu?;
        let kind = self.workspace.info(page)?.kind;
        let title = match kind {
            DocumentKind::Page => "Page",
            DocumentKind::Database => "Database",
        };

        let copy = menu::button(
            "page-menu-copy",
            "icons/copy.svg",
            "Copy",
            Shortcut::Command("C"),
        )
        .debug_selector(|| "page-menu-copy".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.copy_page_to_clipboard(page, cx);
            editor.close_page_menu(cx);
        }));
        let duplicate = menu::button(
            "page-menu-duplicate",
            "icons/copy-plus.svg",
            "Duplicate",
            Shortcut::Command("D"),
        )
        .debug_selector(|| "page-menu-duplicate".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_page_menu(cx);
            editor.copy_page_after(page, page, cx);
        }));
        let move_to_bin = menu::button(
            "move-to-trash",
            "icons/trash-2.svg",
            "Move to Bin",
            Shortcut::Delete,
        )
        .debug_selector(|| "move-to-trash".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.move_page_to_trash(page, cx);
        }));

        let copy = self.with_menu_hover(copy, ("page-menu", 0), cx);
        let duplicate = self.with_menu_hover(duplicate, ("page-menu", 1), cx);
        let move_to_bin = self.with_menu_hover(move_to_bin, ("page-menu", 2), cx);

        let panel = menu::panel("page-menu")
            .debug_selector(|| "page-menu".to_string())
            .child(self.popover_layers())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_page_menu(cx);
            }))
            .child(menu::title(title))
            .child(menu::group().child(menu::disabled_button(
                "icons/star.svg",
                "Add to favourites",
                Shortcut::None,
            )))
            .child(menu::separator())
            .child(
                menu::group()
                    .child(copy)
                    .child(duplicate)
                    .child(menu::disabled_button(
                        "icons/pencil-line.svg",
                        "Rename",
                        Shortcut::None,
                    ))
                    .child(menu::disabled_button(
                        "icons/folder-input.svg",
                        "Move to",
                        Shortcut::None,
                    ))
                    .child(move_to_bin),
            )
            .child(menu::separator())
            .child(
                menu::group()
                    .child(menu::disabled_button(
                        "icons/square-arrow-out-up-right.svg",
                        "Open in new tab",
                        Shortcut::CommandClick,
                    ))
                    .child(menu::disabled_button(
                        "icons/app-window.svg",
                        "Open in new window",
                        Shortcut::None,
                    )),
            );
        Some(menu::at_position(position, menu::fade_in("page-menu-fade", panel)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn is_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(selector).is_some()
    }

    /// Two top-level pages: "Today", then "Ideas" holding one paragraph.
    fn two_pages() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let ideas = workspace.create_page("Ideas");
        workspace.edit_page(ideas, |page| {
            page.blocks.push(atelier_core::Block::new(
                BlockKind::Paragraph,
                "Plant trees",
            ));
        });
        (workspace, today, ideas)
    }

    #[gpui::test]
    fn a_right_click_on_a_sidebar_row_opens_the_page_menu(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        cx.run_until_parked();
        let row = cx.debug_bounds("sidebar-row-1").expect("the row is drawn");
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.has_page_menu_open_on(ideas));
            assert_eq!(editor.history.current_page(), today, "the page stays open");
        });
        assert!(is_drawn("page-menu", cx));
    }

    #[gpui::test]
    fn delete_trashes_the_menus_page_even_with_the_cursor_in_the_text(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 5));
        cx.run_until_parked();
        let row = cx.debug_bounds("sidebar-row-1").expect("the row is drawn");
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.trash(), [ideas]);
            assert_eq!(
                editor.page().blocks[0].text,
                "Today",
                "the title is untouched"
            );
            assert!(editor.page_menu.is_none(), "the menu closes");
        });
    }

    #[gpui::test]
    fn copy_puts_the_page_and_its_text_in_the_clipboard(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (_, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-copy", cx);
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        let text = clipboard.text().unwrap();
        assert!(
            text.contains("Ideas") && text.contains("Plant trees"),
            "{text}"
        );
        assert!(clipboard.metadata().is_some(), "Atelier knows it is a page");
        assert!(!is_drawn("page-menu", cx), "the menu closes");
    }

    #[gpui::test]
    fn duplicate_puts_a_copy_after_the_page(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-duplicate", cx);
        editor.read_with(cx, |editor, _| {
            let roots = editor.workspace.root_documents();
            assert_eq!(roots.len(), 3);
            assert_eq!(roots[1], ideas);
            let copy = editor.workspace.info(roots[2]).unwrap();
            assert_eq!(copy.title, "Ideas (copy)");
        });
    }

    #[gpui::test]
    fn a_button_lights_up_under_the_mouse_then_fades(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        let copy = cx.debug_bounds("page-menu-copy").unwrap().center();
        cx.simulate_mouse_move(copy, None, Modifiers::none());
        let lit = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.menu_hover_amount(("page-menu", 0)))
        };
        assert_eq!(lit(&editor, cx), 1.);
        let duplicate = cx.debug_bounds("page-menu-duplicate").unwrap().center();
        cx.simulate_mouse_move(duplicate, None, Modifiers::none());
        let fading = lit(&editor, cx);
        assert!(
            fading > 0. && fading < 1.,
            "fading, not gone at once: {fading}"
        );
    }

    #[gpui::test]
    fn faded_buttons_do_nothing(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        let menu = cx.debug_bounds("page-menu").unwrap();
        // "Open in new window", the last line of the menu.
        let last_line = gpui::point(menu.center().x, menu.bottom() - gpui::px(20.));
        cx.simulate_click(last_line, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.has_page_menu_open_on(ideas), "still open");
            assert_eq!(editor.workspace.root_documents().len(), 2);
        });
    }
}
