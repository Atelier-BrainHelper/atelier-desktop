//! The icon picker: a panel to give a page, a database property or a
//! database view an emoji or a symbol, with a search. There is one picker
//! for the whole app: every place that changes a page's icon calls
//! [`Editor::open_icon_picker`] with the page and where to open (the page's
//! icon, "Add icon" above a title, the "…" menu of the sidebar, the
//! right-click menu of a sub-page in a page, a row's icon in a table or on
//! a card); the property and view menus
//! call [`Editor::open_icon_picker_for`] from their icon square.
//!
//! The emoji are listed by category, each under a titled bar. The search
//! (see `icon_search`) replaces them with the best matches, in English or
//! French, typing mistakes included. It takes the keyboard like the other
//! fields: typing filters, Up and Down move by a row, Enter picks the
//! highlighted icon, Escape closes. Changing an icon is one undo step.

use std::ops::Range;
use std::rc::Rc;

use atelier_core::{
    DocumentId, DocumentInfo, DocumentKind, EditKind, PageIcon, PropertyId, ViewId, ViewsOwner,
};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, Pixels, Point, ScrollStrategy, SharedString,
    UniformListScrollHandle, anchored, deferred, div, prelude::*, px, uniform_list,
};

use super::Editor;
use super::text_field::TextField;
use crate::icon_search::comparable_words;
use crate::{page_icons, theme};

/// How many icons a row of the picker holds.
const ICONS_PER_ROW: usize = 9;

/// An icon as drawn: an emoji, or a symbol of the app's set. Symbols take
/// the size of the text around them.
#[derive(Clone, IntoElement)]
pub(super) enum DisplayedIcon {
    /// An emoji, drawn as text.
    Emoji(SharedString),
    /// The asset path of a symbol.
    Symbol(&'static str),
}

impl DisplayedIcon {
    /// The emoji, empty for a symbol: what the frosted sidebar reads to
    /// tint the patch of this icon.
    pub(super) fn emoji_text(&self) -> &str {
        match self {
            Self::Emoji(emoji) => emoji,
            Self::Symbol(_) => "",
        }
    }
}

impl RenderOnce for DisplayedIcon {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        match self {
            Self::Emoji(emoji) => div().child(emoji).into_any_element(),
            Self::Symbol(path) => {
                let icon_size = window.text_style().font_size.to_pixels(window.rem_size());
                gpui::svg()
                    .path(path)
                    .size(icon_size)
                    .flex_none()
                    .text_color(theme::palette(cx).icon)
                    .into_any_element()
            }
        }
    }
}

/// What the picker gives an icon to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IconTarget {
    /// A page (or a database's page).
    Page(DocumentId),
    /// A property of this database.
    Property(DocumentId, PropertyId),
    /// A view of this database.
    View(ViewsOwner, ViewId),
}

/// How a chosen icon is drawn: an emoji, or a symbol of the app's set.
/// `None` when the symbol isn't in this version of the app.
pub(super) fn chosen_icon(icon: &PageIcon) -> Option<DisplayedIcon> {
    match icon {
        PageIcon::Emoji(emoji) => Some(DisplayedIcon::Emoji(emoji.clone().into())),
        PageIcon::Symbol(name) => page_icons::symbol_path(name).map(DisplayedIcon::Symbol),
    }
}

/// The icon of a page that has none: Lucide's "file".
pub(super) const DEFAULT_PAGE_ICON: &str = "icons/file.svg";

/// The icon of a whiteboard that has none: Lucide's "presentation".
pub(super) const DEFAULT_WHITEBOARD_ICON: &str = "icons/presentation.svg";

/// The icon shown for a page: its own, or a page (or database) sign when it
/// has none or when its symbol isn't in this version of the app.
pub(super) fn displayed_icon(info: Option<&DocumentInfo>) -> DisplayedIcon {
    let default_icon = match info.map(|info| info.kind) {
        Some(DocumentKind::Database) => DisplayedIcon::Emoji("🗃️".into()),
        Some(DocumentKind::Whiteboard) => DisplayedIcon::Symbol(DEFAULT_WHITEBOARD_ICON),
        _ => DisplayedIcon::Symbol(DEFAULT_PAGE_ICON),
    };
    match info.and_then(|info| info.icon.as_ref()) {
        Some(icon) => chosen_icon(icon).unwrap_or(default_icon),
        None => default_icon,
    }
}

/// The two pages of the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IconPickerTab {
    Emoji,
    Symbols,
}

/// One line of the picker's list. All lines have the same height, so only
/// the visible ones are built.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PickerRow {
    /// A category's title, on its bar.
    Heading(&'static str),
    /// These positions of the results.
    Icons(Range<usize>),
}

/// The lines showing `icon_count` results: under their category for the
/// full list of emoji, in plain rows otherwise (search results are ordered
/// by relevance, not by category).
fn picker_rows(tab: IconPickerTab, query: &str, icon_count: usize) -> Vec<PickerRow> {
    let sections = if tab == IconPickerTab::Emoji && comparable_words(query).is_empty() {
        page_icons::emoji_sections()
    } else {
        Vec::new()
    };
    if sections.is_empty() {
        return icon_rows(0..icon_count).collect();
    }
    let mut rows = Vec::new();
    for (section_index, &(label, section_start)) in sections.iter().enumerate() {
        let section_end = sections
            .get(section_index + 1)
            .map_or(icon_count, |next_section| next_section.1);
        rows.push(PickerRow::Heading(label));
        rows.extend(icon_rows(section_start..section_end));
    }
    rows
}

/// The positions `icons`, cut into full rows.
fn icon_rows(icons: Range<usize>) -> impl Iterator<Item = PickerRow> {
    icons.clone().step_by(ICONS_PER_ROW).map(move |row_start| {
        PickerRow::Icons(row_start..(row_start + ICONS_PER_ROW).min(icons.end))
    })
}

/// The icon one row above or below `highlighted`, in the same column when
/// that row is long enough, with its line. Category bars are stepped over;
/// past the first or last row, the highlight stays.
fn icon_one_row_away(
    rows: &[PickerRow],
    highlighted: usize,
    moving_down: bool,
) -> Option<(usize, usize)> {
    let is_current =
        |row: &PickerRow| matches!(row, PickerRow::Icons(icons) if icons.contains(&highlighted));
    let current_line = rows.iter().position(is_current)?;
    let PickerRow::Icons(current_icons) = &rows[current_line] else {
        return None;
    };
    let column = highlighted - current_icons.start;
    let target = if moving_down {
        rows.iter()
            .enumerate()
            .skip(current_line + 1)
            .find(|(_, row)| matches!(row, PickerRow::Icons(_)))
    } else {
        rows[..current_line]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, row)| matches!(row, PickerRow::Icons(_)))
    };
    match target? {
        (line, PickerRow::Icons(icons)) => Some(((icons.start + column).min(icons.end - 1), line)),
        _ => None,
    }
}

/// The icon picker, while open.
pub(super) struct IconPicker {
    /// What the icon is chosen for.
    pub(super) target: IconTarget,
    tab: IconPickerTab,
    /// What is typed to filter the icons.
    pub(super) search_field: TextField,
    /// The icons of the tab matching the search.
    results: Rc<Vec<PageIcon>>,
    /// The lines of the list showing `results`.
    rows: Rc<Vec<PickerRow>>,
    /// The tab and search `results` were computed for.
    results_key: (IconPickerTab, String),
    /// Position of the highlighted icon in `results`.
    highlighted: usize,
    scroll_handle: UniformListScrollHandle,
    /// Where the panel opens, in the window.
    position: Point<Pixels>,
}

impl IconPicker {
    /// Recomputes the results when the tab or the search changed. Listing
    /// every emoji is too slow to do at each frame.
    fn refresh_results(&mut self) {
        let query = self.search_field.text();
        if self.results_key.0 == self.tab && self.results_key.1 == query {
            return;
        }
        let results = icons_matching(self.tab, query);
        self.rows = Rc::new(picker_rows(self.tab, query, results.len()));
        self.results = Rc::new(results);
        self.results_key = (self.tab, query.to_string());
        self.highlighted = 0;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
    }
}

/// The icons of `tab` matching `query`.
fn icons_matching(tab: IconPickerTab, query: &str) -> Vec<PageIcon> {
    match tab {
        IconPickerTab::Emoji => page_icons::matching_emoji(query)
            .into_iter()
            .map(PageIcon::emoji)
            .collect(),
        IconPickerTab::Symbols => page_icons::matching_symbols(query)
            .into_iter()
            .map(PageIcon::symbol)
            .collect(),
    }
}

impl Editor {
    /// Opens the picker for `page` at `position`, on the tab of its current
    /// icon.
    pub(super) fn open_icon_picker(
        &mut self,
        page: DocumentId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.open_icon_picker_for(IconTarget::Page(page), position, cx);
    }

    /// The icon `target` has now, `None` if it shows its default one.
    fn current_icon(&self, target: IconTarget) -> Option<&PageIcon> {
        match target {
            IconTarget::Page(page) => self.workspace.info(page)?.icon.as_ref(),
            IconTarget::Property(database, property) => self
                .workspace
                .database(database)?
                .source()
                .property(property)?
                .icon
                .as_ref(),
            IconTarget::View(owner, view) => self.owner_view(owner, view)?.icon.as_ref(),
        }
    }

    /// Opens the picker for `target` at `position`, on the tab of its
    /// current icon. Other fields and menus close.
    pub(super) fn open_icon_picker_for(
        &mut self,
        target: IconTarget,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let has_symbol = self
            .current_icon(target)
            .is_some_and(|icon| icon.as_symbol().is_some());
        let tab = if has_symbol {
            IconPickerTab::Symbols
        } else {
            IconPickerTab::Emoji
        };
        let results = icons_matching(tab, "");
        self.icon_picker = Some(IconPicker {
            target,
            tab,
            search_field: TextField::new(""),
            rows: Rc::new(picker_rows(tab, "", results.len())),
            results: Rc::new(results),
            results_key: (tab, String::new()),
            highlighted: 0,
            scroll_handle: UniformListScrollHandle::new(),
            position,
        });
        cx.notify();
    }

    /// Escape, a click outside, or another field opening. Returns `false`
    /// when the picker wasn't open.
    pub(super) fn close_icon_picker(&mut self, cx: &mut Context<Self>) -> bool {
        if self.icon_picker.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Gives the picker's target `icon` (`None` removes it), as one undo
    /// step, and closes the picker.
    fn choose_icon(&mut self, icon: Option<PageIcon>, cx: &mut Context<Self>) {
        let Some(picker) = self.icon_picker.take() else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        let result = match picker.target {
            IconTarget::Page(page) => {
                self.workspace.set_document_icon(page, icon);
                Ok(())
            }
            IconTarget::Property(database, property) => {
                self.workspace.edit_database(database, |database, _| {
                    database.source_mut().set_property_icon(property, icon)
                })
            }
            IconTarget::View(owner, view) => self
                .workspace
                .edit_views(owner, |views| views.set_view_icon(view, icon)),
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// Enter in the search field: picks the highlighted icon. With no
    /// result, the picker stays open.
    pub(super) fn pick_highlighted_icon(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.icon_picker else {
            return;
        };
        picker.refresh_results();
        if let Some(icon) = picker.results.get(picker.highlighted).cloned() {
            self.choose_icon(Some(icon), cx);
        }
    }

    /// Up or Down in the search field: moves the highlight by a row.
    /// Returns `false` when the picker isn't open.
    pub(super) fn move_icon_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = &mut self.icon_picker else {
            return false;
        };
        picker.refresh_results();
        if let Some((icon, line)) = icon_one_row_away(&picker.rows, picker.highlighted, moving_down)
        {
            picker.highlighted = icon;
            picker
                .scroll_handle
                .scroll_to_item(line, ScrollStrategy::Nearest);
            cx.notify();
        }
        true
    }

    fn select_icon_tab(&mut self, tab: IconPickerTab, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.icon_picker {
            picker.tab = tab;
            picker.refresh_results();
            cx.notify();
        }
    }

    // --- Drawing ------------------------------------------------------------

    /// The rows of icons in `row_range`: only what is visible is built,
    /// since there are close to two thousand emoji.
    fn render_icon_rows(
        &mut self,
        row_range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(picker) = &self.icon_picker else {
            return Vec::new();
        };
        let results = picker.results.clone();
        let rows = picker.rows.clone();
        let highlighted = picker.highlighted;
        rows[row_range.start.min(rows.len())..row_range.end.min(rows.len())]
            .iter()
            .map(|row| {
                let icons = match row {
                    PickerRow::Heading(label) => return render_category_bar(label, cx),
                    PickerRow::Icons(icons) => icons.clone(),
                };
                div()
                    .h(px(theme::ICON_PICKER_CELL))
                    .flex()
                    .children(icons.map(|icon_index| {
                        let icon = results[icon_index].clone();
                        let drawn = match &icon {
                            PageIcon::Emoji(emoji) => DisplayedIcon::Emoji(emoji.clone().into()),
                            PageIcon::Symbol(name) => DisplayedIcon::Symbol(
                                page_icons::symbol_path(name).unwrap_or_default(),
                            ),
                        };
                        div()
                            .id(("icon-choice", icon_index))
                            .size(px(theme::ICON_PICKER_CELL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .text_size(px(theme::ICON_PICKER_GLYPH))
                            .cursor(CursorStyle::PointingHand)
                            .when(icon_index == highlighted, |cell| {
                                cell.bg(theme::palette(cx).hover)
                            })
                            .hover(|style| style.bg(theme::palette(cx).hover))
                            .child(drawn)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                editor.choose_icon(Some(icon.clone()), cx);
                            }))
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// One of the picker's two tabs.
    fn render_icon_tab(
        &self,
        tab: IconPickerTab,
        label: &'static str,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(label)
            .px(px(8.))
            .py(px(3.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .text_color(if is_selected {
                theme::palette(cx).text
            } else {
                theme::palette(cx).text_muted
            })
            .when(is_selected, |tab_element| {
                tab_element.bg(theme::palette(cx).hover)
            })
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, _, cx| editor.select_icon_tab(tab, cx)))
    }

    /// The picker, when open.
    pub(super) fn render_icon_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.icon_picker.as_ref()?;
        let has_icon = self.current_icon(picker.target).is_some();
        let row_count = picker.rows.len();
        let search = picker.search_field.render(
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .mx(px(6.))
                .rounded(px(4.))
                .bg(theme::palette(cx).hover)
                .overflow_hidden(),
            "Search icons",
            cx,
        );
        let icons = if row_count == 0 {
            div()
                .h(px(theme::ICON_PICKER_LIST_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::palette(cx).text_muted)
                .child("No results")
                .into_any_element()
        } else {
            uniform_list(
                "icon-choices",
                row_count,
                cx.processor(|editor, row_range, _, cx| editor.render_icon_rows(row_range, cx)),
            )
            .track_scroll(&picker.scroll_handle)
            .h(px(theme::ICON_PICKER_LIST_HEIGHT))
            .into_any_element()
        };
        Some(
            deferred(
                anchored()
                    .position(picker.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        self.menu_panel("icon-picker", cx)
                            .debug_selector(|| "icon-picker".to_string())
                            .w(px(theme::ICON_PICKER_CELL * ICONS_PER_ROW as f32 + 14.))
                            .max_h(px(theme::ICON_PICKER_LIST_HEIGHT + 100.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_icon_picker(cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .p(px(6.))
                                    .child(self.render_icon_tab(
                                        IconPickerTab::Emoji,
                                        "Emoji",
                                        picker.tab == IconPickerTab::Emoji,
                                        cx,
                                    ))
                                    .child(self.render_icon_tab(
                                        IconPickerTab::Symbols,
                                        "Icons",
                                        picker.tab == IconPickerTab::Symbols,
                                        cx,
                                    ))
                                    .child(div().flex_1())
                                    .when(has_icon, |header| {
                                        header.child(
                                            div()
                                                .id("remove-icon")
                                                .px(px(8.))
                                                .py(px(3.))
                                                .rounded(px(4.))
                                                .text_color(theme::palette(cx).text_muted)
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(|style| style.bg(theme::palette(cx).hover))
                                                .child("Remove")
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_click(cx.listener(|editor, _, _, cx| {
                                                    editor.choose_icon(None, cx);
                                                })),
                                        )
                                    }),
                            )
                            .child(search)
                            .child(div().px(px(6.)).pt(px(6.)).child(icons)),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Before drawing: the results follow what was just typed.
    pub(super) fn refresh_icon_picker(&mut self) {
        if let Some(picker) = &mut self.icon_picker {
            picker.refresh_results();
        }
    }

    /// The page's icon above its title, a click on it opening the picker;
    /// `None` without one ("Add icon" is in `page_cover`'s header actions).
    pub(super) fn render_page_header_icon(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page_id = self.pane.shown_page;
        let info = self.workspace.info(page_id);
        info.and_then(|info| info.icon.as_ref())?;
        Some(
            div()
                .id("page-icon")
                .w(px(theme::PAGE_ICON_BOX))
                .h(px(theme::PAGE_ICON_LINE_HEIGHT))
                .mb(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_size(px(theme::PAGE_ICON_SIZE))
                .line_height(px(theme::PAGE_ICON_LINE_HEIGHT))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(displayed_icon(info))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |editor, _, window, cx| {
                    editor.open_icon_picker(page_id, window.mouse_position(), cx);
                }))
                .into_any_element(),
        )
    }
}

impl Editor {
    /// A database row's icon in a table's title cell or on a card: a click
    /// changes it without opening the page. The press stays on the icon,
    /// so it neither opens the page nor starts dragging the row. In a
    /// read-only workspace it is only drawn.
    pub(super) fn render_row_icon(
        &self,
        row: DocumentId,
        id: impl Into<gpui::ElementId>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let icon = div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(ROW_ICON_RADIUS))
            .child(displayed_icon(self.workspace.info(row)));
        if self.is_read_only() {
            return icon;
        }
        icon.cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                cx.stop_propagation();
                window.focus(&editor.focus_handle, cx);
                editor.open_icon_picker(row, window.mouse_position(), cx);
            }))
    }
}

/// Rounding of the hover under a row's icon in a table or on a card.
const ROW_ICON_RADIUS: f32 = 4.;

/// A category's title, on a thin bar across the list.
fn render_category_bar(label: &'static str, cx: &gpui::App) -> AnyElement {
    div()
        .h(px(theme::ICON_PICKER_CELL))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(4.))
        .text_size(px(12.))
        .text_color(theme::palette(cx).text_muted)
        .child(div().flex_none().child(label))
        .child(div().flex_1().h(px(1.)).bg(theme::palette(cx).stroke))
        .into_any_element()
}

/// The hover group of the page's title area: hovering it shows "Add icon"
/// and "Add cover".
pub(super) const PAGE_HEADER_GROUP: &str = "page-header";

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::{Entity, TestAppContext, VisualTestContext, point};

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    fn open_picker(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.open_icon_picker(page, point(px(40.), px(40.)), cx);
        });
    }

    fn page_icon(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<PageIcon> {
        editor.read_with(cx, |editor, _| editor.page().icon.clone())
    }

    #[gpui::test]
    fn searching_then_enter_gives_the_page_that_emoji(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.simulate_input("rocket");
        cx.simulate_keystrokes("enter");
        assert_eq!(page_icon(&editor, cx), Some(PageIcon::emoji("🚀")));
        editor.read_with(cx, |editor, _| {
            assert!(editor.icon_picker.is_none());
            let info = editor.workspace.info(editor.history.current_document());
            assert_eq!(displayed_icon(info).emoji_text(), "🚀");
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(page_icon(&editor, cx), None, "one undo step");
    }

    #[gpui::test]
    fn the_picker_is_drawn_in_the_material_of_every_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.run_until_parked();
        let picker = cx.debug_bounds("icon-picker").expect("the picker is drawn");
        let material = cx
            .debug_bounds("menu-material")
            .expect("the picker has the material of a menu");
        assert_eq!(material, picker);
    }

    #[gpui::test]
    fn the_icons_tab_gives_the_page_a_symbol(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.select_icon_tab(IconPickerTab::Symbols, cx);
        });
        cx.simulate_input("airpl");
        cx.simulate_keystrokes("enter");
        assert_eq!(page_icon(&editor, cx), Some(PageIcon::symbol("airplane")));
    }

    #[test]
    fn the_full_emoji_list_has_a_bar_per_category_and_a_search_has_none() {
        let emoji_count = page_icons::matching_emoji("").len();
        let is_bar = |row: &PickerRow| matches!(row, PickerRow::Heading(_));
        let rows = picker_rows(IconPickerTab::Emoji, "", emoji_count);
        assert_eq!(rows[0], PickerRow::Heading("Smileys & emotion"));
        assert_eq!(rows.iter().filter(|row| is_bar(row)).count(), 9);
        let listed: usize = rows
            .iter()
            .map(|row| match row {
                PickerRow::Icons(icons) => icons.len(),
                PickerRow::Heading(_) => 0,
            })
            .sum();
        assert_eq!(listed, emoji_count, "every emoji is listed once");
        assert!(
            !picker_rows(IconPickerTab::Emoji, "bird", 20)
                .iter()
                .any(is_bar)
        );
        assert!(
            !picker_rows(IconPickerTab::Symbols, "", 20)
                .iter()
                .any(is_bar)
        );
    }

    #[test]
    fn arrows_step_over_category_bars_and_keep_the_column() {
        let rows = [
            PickerRow::Heading("First"),
            PickerRow::Icons(0..9),
            PickerRow::Icons(9..11),
            PickerRow::Heading("Second"),
            PickerRow::Icons(11..20),
        ];
        assert_eq!(
            icon_one_row_away(&rows, 3, true),
            Some((10, 2)),
            "short row"
        );
        assert_eq!(
            icon_one_row_away(&rows, 10, true),
            Some((12, 4)),
            "over the bar"
        );
        assert_eq!(icon_one_row_away(&rows, 12, false), Some((10, 2)));
        assert_eq!(icon_one_row_away(&rows, 3, false), None, "first row");
        assert_eq!(icon_one_row_away(&rows, 15, true), None, "last row");
    }

    #[gpui::test]
    fn down_moves_the_highlight_by_a_row(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.simulate_keystrokes("down down up");
        let expected = editor.read_with(cx, |editor, _| {
            let picker = editor.icon_picker.as_ref().unwrap();
            assert_eq!(picker.highlighted, ICONS_PER_ROW);
            picker.results[ICONS_PER_ROW].clone()
        });
        cx.simulate_keystrokes("enter");
        assert_eq!(page_icon(&editor, cx), Some(expected));
    }

    #[gpui::test]
    fn no_result_keeps_the_picker_open_and_escape_changes_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.simulate_input("zzzzzz");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| assert!(editor.icon_picker.is_some()));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.icon_picker.is_none()));
        assert_eq!(page_icon(&editor, cx), None);
    }

    #[gpui::test]
    fn remove_takes_the_icon_away(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.simulate_keystrokes("enter");
        assert!(page_icon(&editor, cx).is_some());
        open_picker(&editor, cx);
        editor.update(cx, |editor, cx| editor.choose_icon(None, cx));
        assert_eq!(page_icon(&editor, cx), None);
    }

    #[gpui::test]
    fn a_symbol_this_version_lacks_falls_back_to_the_default_icon(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, _| {
            editor.edit_page(|page| page.icon = Some(PageIcon::symbol("from-the-future")));
        });
        editor.read_with(cx, |editor, _| {
            let info = editor.workspace.info(editor.history.current_document());
            assert!(matches!(
                displayed_icon(info),
                DisplayedIcon::Symbol(DEFAULT_PAGE_ICON)
            ));
        });
    }
}
