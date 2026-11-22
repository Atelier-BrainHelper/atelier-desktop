//! The sidebar (the tree of pages) and the top bar (back, forward and the
//! breadcrumb).
//!
//! Both only read the workspace index (titles, icons, sub-pages), never page
//! contents, so they stay cheap with thousands of pages: only the rows that
//! are visible are built.

use atelier_core::{DocumentId, DocumentKind};
use gpui::{
    AnyElement, Context, Corners, CursorStyle, FontWeight, IntoElement, MouseButton, Pixels,
    SharedString, Window, anchored, deferred, div, prelude::*, px,
};

use super::{Editor, GoBack, GoForward, displayed_icon, displayed_title};
use crate::{theme, window_frame};

/// One visible row of the sidebar's tree.
struct SidebarRow {
    page_id: DocumentId,
    /// 0 for a top-level page, 1 for its sub-pages, and so on.
    depth: usize,
}

impl Editor {
    /// Visible rows of the sidebar, top to bottom: the top-level pages, and
    /// the sub-pages of unfolded pages right under their parent. The rows of
    /// a database are never listed (there may be thousands): its table
    /// shows them.
    fn sidebar_rows(&self) -> Vec<SidebarRow> {
        let mut rows = Vec::new();
        // Rows still to place, the next one last: popping from the end walks
        // the tree depth first, which is the order of the sidebar.
        let mut pending_rows: Vec<SidebarRow> = self
            .workspace
            .root_documents()
            .iter()
            .rev()
            .map(|&page_id| SidebarRow { page_id, depth: 0 })
            .collect();
        while let Some(row) = pending_rows.pop() {
            if self.expanded_in_sidebar.contains(&row.page_id)
                && let Some(info) = self.workspace.info(row.page_id)
                && info.kind != DocumentKind::Database
            {
                pending_rows.extend(info.children.iter().rev().map(|&child_id| SidebarRow {
                    page_id: child_id,
                    depth: row.depth + 1,
                }));
            }
            rows.push(row);
        }
        rows
    }

    /// Folds or unfolds the sub-pages of a page in the sidebar.
    fn toggle_in_sidebar(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        if !self.expanded_in_sidebar.remove(&page_id) {
            self.expanded_in_sidebar.insert(page_id);
        }
        cx.notify();
    }

    /// The sidebar: a "Pages" section with a "+" button and the tree of
    /// pages.
    ///
    /// `window_corners`: the rounding of the window's corners (see
    /// `window_frame`), since the sidebar's background fills the left ones.
    pub(super) fn render_sidebar(
        &self,
        window_corners: Corners<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .sidebar_rows()
            .into_iter()
            .enumerate()
            .map(|(row_index, row)| self.render_sidebar_row(row_index, row, cx))
            .collect();

        div()
            .w(px(theme::SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme::sidebar_background())
            .rounded_tl(window_corners.top_left)
            .rounded_bl(window_corners.bottom_left)
            .border_r_1()
            .border_color(theme::border())
            .text_size(px(14.))
            .line_height(px(20.))
            // Room for the macOS window buttons (red, yellow, green). On
            // Linux, it moves the window, like the rest of the top bar.
            .child(
                window_frame::drag_area("sidebar-drag-area", window, cx)
                    .h(px(theme::TOP_BAR_HEIGHT))
                    .flex_none(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("Pages")
                    .child(
                        div()
                            .id("new-page")
                            .px(px(6.))
                            .rounded(px(4.))
                            .text_size(px(16.))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(theme::hover()))
                            .child("+")
                            .on_click(cx.listener(|editor, _, window, cx| {
                                window.focus(&editor.focus_handle, cx);
                                editor.create_top_level_page(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("sidebar-tree")
                    .flex_1()
                    .overflow_y_scroll()
                    .px(px(6.))
                    .children(rows),
            )
            .child(
                div()
                    .id("new-database")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mx(px(6.))
                    .px(px(8.))
                    .h(px(28.))
                    .rounded(px(6.))
                    .text_color(theme::text_muted())
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .child("🗃️")
                    .child("New database")
                    .on_click(cx.listener(|editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.create_top_level_database(cx);
                    })),
            )
            .child(self.render_settings_entry(cx))
            .child(self.render_trash_entry(cx))
    }

    /// One page in the sidebar: a fold arrow (if it has sub-pages), its icon
    /// and its title. The open page is highlighted.
    fn render_sidebar_row(
        &self,
        row_index: usize,
        row: SidebarRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page_id = row.page_id;
        let info = self.workspace.info(page_id);
        let has_sub_pages = info
            .is_some_and(|info| info.kind != DocumentKind::Database && !info.children.is_empty());
        let is_expanded = self.expanded_in_sidebar.contains(&page_id);
        let is_open_page = page_id == self.history.current_page();
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();

        let fold_arrow = div()
            .id(("sidebar-fold", row_index))
            .size(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .text_size(px(10.))
            .text_color(theme::text_muted())
            .when(has_sub_pages, |fold_arrow| {
                fold_arrow
                    .child(if is_expanded { "▾" } else { "▸" })
                    .hover(|style| style.bg(theme::hover()))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        // Folding must not also open the page.
                        cx.stop_propagation();
                        editor.toggle_in_sidebar(page_id, cx);
                    }))
            });

        let has_open_menu = self.sidebar_menu == Some(page_id);
        // "…" shows when the mouse is over the row, and stays while its menu
        // is open.
        let more_button = div()
            .id(("sidebar-more", row_index))
            .size(px(22.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .text_size(px(16.))
            .font_weight(FontWeight::BOLD)
            .text_color(if has_open_menu {
                theme::text()
            } else {
                theme::text().opacity(0.)
            })
            .when(has_open_menu, |more_button| more_button.bg(theme::border()))
            .group_hover("sidebar-row", |style| style.text_color(theme::text()))
            .hover(|style| style.bg(theme::border()))
            .debug_selector(move || format!("sidebar-more-{row_index}"))
            .child("⋯")
            .on_click(cx.listener(move |editor, _, window, cx| {
                // Opening the menu must not also open the page.
                cx.stop_propagation();
                window.focus(&editor.focus_handle, cx);
                editor.sidebar_menu = if has_open_menu { None } else { Some(page_id) };
                cx.notify();
            }))
            .when(has_open_menu, |more_button| {
                more_button.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_page_menu(page_id, cx)),
                    )
                    .with_priority(1),
                )
            });

        div()
            .id(("sidebar-row", row_index))
            .group("sidebar-row")
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(4. + 16. * row.depth as f32))
            .pr(px(8.))
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .when(is_open_page, |row_element| {
                row_element
                    .bg(theme::sidebar_selected())
                    .font_weight(FontWeight::MEDIUM)
            })
            .child(fold_arrow)
            .child(div().w(px(22.)).flex_none().child(displayed_icon(info)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .child(more_button)
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_page(page_id, cx);
            }))
            .into_any_element()
    }

    /// The menu of a page in the sidebar, opened by its "…" button. Clicking
    /// anywhere else closes it.
    fn render_page_menu(&self, page_id: DocumentId, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("page-menu")
            .occlude()
            .mt(px(22.))
            .w(px(180.))
            .p(px(4.))
            .bg(theme::surface())
            .rounded(px(8.))
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .font_weight(FontWeight::NORMAL)
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.sidebar_menu = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("move-to-trash")
                    .debug_selector(|| "move-to-trash".to_string())
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .cursor(CursorStyle::PointingHand)
                    .text_color(theme::danger())
                    .hover(|style| style.bg(theme::hover()))
                    .child("Move to trash")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.move_page_to_trash(page_id, cx);
                    })),
            )
    }

    /// The top bar: back and forward buttons, then the breadcrumb of the open
    /// page (its ancestors, then itself), each part clickable. On Linux, its
    /// empty part moves the window and it ends with the window buttons (see
    /// `window_frame`).
    pub(super) fn render_top_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open_page = self.history.current_page();
        let mut breadcrumb_pages = self.workspace.ancestors(open_page);
        breadcrumb_pages.push(open_page);

        let mut breadcrumb: Vec<AnyElement> = Vec::new();
        for (crumb_index, page_id) in breadcrumb_pages.into_iter().enumerate() {
            if crumb_index > 0 {
                breadcrumb.push(
                    div()
                        .text_color(theme::text_muted())
                        .child("/")
                        .into_any_element(),
                );
            }
            let info = self.workspace.info(page_id);
            let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
            breadcrumb.push(
                div()
                    .id(("breadcrumb", crumb_index))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .child(displayed_icon(info))
                    .child(title)
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.open_page(page_id, cx);
                    }))
                    .into_any_element(),
            );
        }

        div()
            .h(px(theme::TOP_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(10.))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(self.render_history_button(
                "go-back",
                "←",
                self.history.can_go_back(),
                |editor, window, cx| editor.go_back(&GoBack, window, cx),
                cx,
            ))
            .child(self.render_history_button(
                "go-forward",
                "→",
                self.history.can_go_forward(),
                |editor, window, cx| editor.go_forward(&GoForward, window, cx),
                cx,
            ))
            .child(div().w(px(8.)))
            .children(breadcrumb)
            .child(
                window_frame::drag_area("top-bar-drag-area", window, cx)
                    .flex_1()
                    .h_full(),
            )
            .children(window_frame::window_buttons(window))
    }

    /// A back or forward arrow, greyed out when there is nowhere to go.
    fn render_history_button(
        &self,
        element_id: &'static str,
        arrow: &'static str,
        enabled: bool,
        on_press: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(element_id))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(16.))
            .map(|button| {
                if enabled {
                    button
                        .text_color(theme::text())
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::hover()))
                        .on_click(
                            cx.listener(move |editor, _, window, cx| on_press(editor, window, cx)),
                        )
                } else {
                    button.text_color(theme::text_disabled())
                }
            })
            .child(arrow)
    }
}
