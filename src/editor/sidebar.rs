//! The sidebar (the tree of pages) and the top bar (back, forward and the
//! breadcrumb).
//!
//! Both only read the workspace index (titles, icons, sub-pages), never page
//! contents, so they stay cheap with thousands of pages: only the rows that
//! are visible are built.

use std::time::Instant;

use atelier_core::{DocumentId, DocumentKind};
use gpui::{
    AnyElement, BoxShadow, Context, CursorStyle, Div, FontWeight, Hsla, IntoElement, MouseButton,
    SharedString, Stateful, Svg, Window, anchored, canvas, deferred, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, svg,
};

use super::material::{PaperCorners, ScrollFade};
use super::sidebar_drag::{RowDropMark, SidebarRowBounds};
use super::sidebar_folds::FoldAmount;
use super::sidebar_motion::SidebarMode;
use super::{Editor, GoBack, GoForward, displayed_icon, displayed_title, material};
use crate::{theme, window_frame};

/// One visible row of the sidebar's tree.
struct SidebarRow {
    page_id: DocumentId,
    /// 0 for a top-level page, 1 for its sub-pages, and so on.
    depth: usize,
    /// How far this row is shown, while a page above it unfolds or folds.
    fold: FoldAmount,
}

/// How far the list's fades die out into the gaps above and below it.
const SIDEBAR_FADE_OUTER_REACH: f32 = 10.;

/// How many shortcuts the row of favorites holds.
const FAVORITE_COUNT: usize = 3;

/// An icon of `assets/icons/`, tinted with `color`.
pub(super) fn sidebar_icon(icon_path: &'static str, icon_size: f32, color: Hsla) -> Svg {
    svg()
        .path(icon_path)
        .size(px(icon_size))
        .flex_none()
        .text_color(color)
}

/// A clickable icon of the sidebar, ready for its `on_click`.
fn sidebar_icon_button(
    element_id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
) -> Stateful<Div> {
    div()
        .id(element_id)
        .size(px(icon_size))
        .rounded(px(4.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::hover()))
        .child(sidebar_icon(icon_path, icon_size, theme::sidebar_icon()))
}

/// The search field. Search isn't built yet, and Cmd+K still edits links:
/// this is its place in the design.
fn render_search_field() -> impl IntoElement {
    div()
        .h(px(theme::SIDEBAR_SEARCH_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .px(px(8.))
        .rounded(px(8.))
        .bg(theme::sidebar_control())
        .text_color(theme::sidebar_search_text())
        .child("Search")
        .child(div().text_size(px(12.)).line_height(px(14.)).child("⌘ K"))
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
            .map(|&page_id| SidebarRow {
                page_id,
                depth: 0,
                fold: FoldAmount::OPEN,
            })
            .collect();
        while let Some(row) = pending_rows.pop() {
            let shows_children = self.expanded_in_sidebar.contains(&row.page_id)
                || self.sidebar_folds.is_moving(row.page_id);
            if shows_children
                && let Some(info) = self.workspace.info(row.page_id)
                && info.kind != DocumentKind::Database
            {
                let own_fold = self.sidebar_folds.amount(row.page_id);
                let child_fold = FoldAmount {
                    push: row.fold.push * own_fold.push,
                    reveal: row.fold.reveal * own_fold.reveal,
                };
                pending_rows.extend(info.children.iter().rev().map(|&child_id| SidebarRow {
                    page_id: child_id,
                    depth: row.depth + 1,
                    fold: child_fold,
                }));
            }
            rows.push(row);
        }
        rows
    }

    /// The pages of the visible rows, top to bottom: what the keyboard
    /// walks through.
    pub(super) fn visible_sidebar_pages(&self) -> Vec<DocumentId> {
        if !self.private_section_open {
            return Vec::new();
        }
        self.sidebar_rows()
            .into_iter()
            .map(|row| row.page_id)
            .collect()
    }

    /// Folds or unfolds the sub-pages of a page in the sidebar.
    pub(super) fn toggle_in_sidebar(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        let is_opening = !self.expanded_in_sidebar.remove(&page_id);
        if is_opening {
            self.expanded_in_sidebar.insert(page_id);
        }
        self.sidebar_folds.start(page_id, is_opening);
        cx.notify();
    }

    /// The sidebar, as designed in Figma ("Paper Mac"): the window controls,
    /// search, favorites, the "Private" pages, and the workspace footer.
    /// Pinned, it sits on the app's background; floating, it is a frosted
    /// panel over the page (see `sidebar_motion`).
    pub(super) fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows: Vec<AnyElement> = if self.private_section_open {
            self.sidebar_rows()
                .into_iter()
                .enumerate()
                .map(|(row_index, row)| self.render_sidebar_row(row_index, row, cx))
                .collect()
        } else {
            Vec::new()
        };
        let layout = self.sidebar_motion.layout();
        let is_floating = layout.floating_amount > 0.01;
        let sidebar_scroll = self.sidebar_scroll.clone();
        // From the back: the page's softened text, the tint, the light, the
        // grain, then a thin bright edge.
        let frost = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .rounded(px(theme::FLOATING_SIDEBAR_RADIUS))
            .opacity(layout.floating_amount)
            .bg(theme::background())
            .when_some(
                self.cover_under_paper().filter(|_| is_floating),
                |frost, cover| {
                    frost.child(material::blurred_cover(
                        cover,
                        PaperCorners::Rounded(theme::FLOATING_SIDEBAR_RADIUS),
                    ))
                },
            )
            .when(is_floating, |frost| {
                frost.child(material::blurred_page_content(
                    self.block_layouts.clone(),
                    self.page_link_smudges.clone(),
                    PaperCorners::Rounded(theme::FLOATING_SIDEBAR_RADIUS),
                ))
            })
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(theme::FLOATING_SIDEBAR_RADIUS))
                    .bg(theme::paper_tint(self.paper_color)),
            )
            .when(is_floating, |frost| {
                frost.child(material::emoji_glow(
                    self.block_layouts.clone(),
                    self.page_link_smudges.clone(),
                    PaperCorners::Rounded(theme::FLOATING_SIDEBAR_RADIUS),
                ))
            })
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(theme::FLOATING_SIDEBAR_RADIUS))
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(theme::paper_sheen(), 0.),
                        linear_color_stop(
                            theme::paper_sheen().opacity(0.),
                            theme::PAPER_SHEEN_REACH,
                        ),
                    )),
            )
            .child(material::paper_grain(
                PaperCorners::Rounded(theme::FLOATING_SIDEBAR_RADIUS),
                theme::PAPER_GRAIN,
            ))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(theme::FLOATING_SIDEBAR_RADIUS))
                    .border_1()
                    .border_color(theme::paper_edge())
                    .shadow(vec![BoxShadow {
                        color: theme::paper_highlight(),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(0.),
                        spread_radius: px(0.),
                        inset: true,
                    }]),
            );

        div()
            .absolute()
            .left(px(layout.panel_left))
            .top(px(layout.panel_inset))
            .bottom(px(layout.panel_inset))
            .w(px(layout.panel_width))
            .p(px(theme::SIDEBAR_PADDING))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(theme::FLOATING_SIDEBAR_RADIUS))
            .when(is_floating, |sidebar| {
                let strength = layout.floating_amount;
                let faded = |color: gpui::Hsla| gpui::Hsla {
                    a: color.a * strength,
                    ..color
                };
                sidebar.occlude().shadow(vec![
                    BoxShadow {
                        color: faded(theme::floating_sidebar_shadow()),
                        offset: point(px(0.), px(10.)),
                        blur_radius: px(28.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                    BoxShadow {
                        color: faded(theme::floating_sidebar_contact_shadow()),
                        offset: point(px(0.), px(2.)),
                        blur_radius: px(5.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                    BoxShadow {
                        color: faded(theme::floating_sidebar_outline()),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.5),
                        spread_radius: px(0.5),
                        inset: false,
                    },
                ])
            })
            .text_size(px(16.))
            .line_height(px(18.))
            .text_color(theme::text())
            .child(frost)
            .child(self.render_sidebar_controls(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("sidebar-tree")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll)
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                                    .child(render_search_field())
                                    .child(self.render_favorites(cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                                    .child(self.render_private_heading(cx))
                                    .child(div().flex().flex_col().children(rows)),
                            ),
                    )
                    .child(material::scroll_fades(
                        ScrollFade {
                            color: theme::sidebar_scroll_fade(
                                layout.floating_amount,
                                self.paper_color,
                            ),
                            side_reach: theme::SIDEBAR_PADDING - 1.,
                            outer_reach: SIDEBAR_FADE_OUTER_REACH,
                        },
                        move || {
                            let offset = sidebar_scroll.offset().y;
                            let max_offset = sidebar_scroll.max_offset().y;
                            ((-offset).max(px(0.)), (max_offset + offset).max(px(0.)))
                        },
                    )),
            )
            .child(self.render_sidebar_footer(cx))
    }

    /// The top row: room for the macOS window buttons (it moves the window),
    /// then hide/pin, back and forward.
    fn render_sidebar_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .relative()
            .h(px(theme::SIDEBAR_CONTROLS_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .child(
                window_frame::drag_area("sidebar-drag-area", window, cx)
                    .flex_1()
                    .h_full(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .px(px(16.))
                    .child(
                        sidebar_icon_button("sidebar-toggle", "icons/panel-left-close.svg", 17.)
                            .on_click(cx.listener(|editor, _, window, cx| {
                                window.focus(&editor.focus_handle, cx);
                                editor.sidebar_motion.toggle_pinned();
                                cx.notify();
                            })),
                    )
                    .child(self.render_sidebar_history_button(
                        "sidebar-back",
                        "icons/chevron-left.svg",
                        self.history.can_go_back(),
                        |editor, window, cx| editor.go_back(&GoBack, window, cx),
                        cx,
                    ))
                    .child(self.render_sidebar_history_button(
                        "sidebar-forward",
                        "icons/chevron-right.svg",
                        self.history.can_go_forward(),
                        |editor, window, cx| editor.go_forward(&GoForward, window, cx),
                        cx,
                    )),
            )
    }

    /// A back or forward icon, greyed out when there is nowhere to go.
    fn render_sidebar_history_button(
        &self,
        element_id: &'static str,
        icon_path: &'static str,
        enabled: bool,
        on_press: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let icon_color = if enabled {
            theme::sidebar_icon()
        } else {
            theme::sidebar_icon_disabled()
        };
        div()
            .id(SharedString::from(element_id))
            .size(px(17.))
            .rounded(px(4.))
            .when(enabled, |button| {
                button
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .on_click(
                        cx.listener(move |editor, _, window, cx| on_press(editor, window, cx)),
                    )
            })
            .child(sidebar_icon(icon_path, 17., icon_color))
    }

    /// Three shortcuts. Favorites don't exist in the core yet: until they
    /// do, these are the first three top-level pages.
    fn render_favorites(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let favorite_pages: Vec<DocumentId> = self
            .workspace
            .root_documents()
            .iter()
            .take(FAVORITE_COUNT)
            .copied()
            .collect();
        div()
            .flex()
            .gap(px(8.))
            .children((0..FAVORITE_COUNT).map(|favorite_index| {
                let card = div()
                    .id(("sidebar-favorite", favorite_index))
                    .flex_1()
                    .h(px(theme::SIDEBAR_FAVORITE_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(theme::sidebar_control());
                match favorite_pages.get(favorite_index).copied() {
                    Some(page_id) => card
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::sidebar_selected()))
                        .child(displayed_icon(self.workspace.info(page_id)))
                        .on_click(cx.listener(move |editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.open_page(page_id, cx);
                        })),
                    None => card,
                }
            }))
    }

    /// The "Private" heading: a click folds or unfolds its pages.
    fn render_private_heading(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chevron = if self.private_section_open {
            "icons/chevron-down.svg"
        } else {
            "icons/chevron-right.svg"
        };
        div()
            .id("private-section")
            .h(px(theme::SIDEBAR_ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .text_size(px(13.))
            .line_height(px(15.))
            .text_color(theme::sidebar_heading())
            .child("Private")
            .child(sidebar_icon(chevron, 17., theme::sidebar_heading()))
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.private_section_open = !editor.private_section_open;
                cx.notify();
            }))
    }

    /// The footer: notifications (not built yet), a new page, the settings,
    /// a new database and the trash, then the workspace.
    fn render_sidebar_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(sidebar_icon("icons/bell.svg", 18., theme::sidebar_icon()))
                    .child(
                        sidebar_icon_button("new-page", "icons/square-pen.svg", 18.).on_click(
                            cx.listener(|editor, _, window, cx| {
                                window.focus(&editor.focus_handle, cx);
                                editor.create_top_level_page(cx);
                            }),
                        ),
                    )
                    .child(self.render_settings_entry(cx))
                    .child(div().flex_1())
                    .child(
                        sidebar_icon_button("new-database", "icons/database.svg", 18.).on_click(
                            cx.listener(|editor, _, window, cx| {
                                window.focus(&editor.focus_handle, cx);
                                editor.create_top_level_database(cx);
                            }),
                        ),
                    )
                    .child(self.render_trash_entry(cx)),
            )
            .child(
                div()
                    .h(px(theme::SIDEBAR_SWITCHER_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .border_t_1()
                    .border_color(theme::sidebar_control())
                    .text_size(px(15.))
                    .line_height(px(17.))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_full()
                            .bg(theme::workspace_avatar()),
                    )
                    .child("Workspace 1"),
            )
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

        // On a page with sub-pages, the arrow takes the icon's place while
        // the mouse is over the row.
        let fold_arrow = div()
            .id(("sidebar-fold", row_index))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .opacity(0.)
            .group_hover("sidebar-row", |style| style.opacity(1.))
            .hover(|style| style.bg(theme::border()))
            .child(sidebar_icon(
                if is_expanded {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                14.,
                theme::sidebar_icon(),
            ))
            .on_click(cx.listener(move |editor, _, _, cx| {
                // Folding must not also open the page.
                cx.stop_propagation();
                if !editor.press_became_sidebar_drag() {
                    editor.toggle_in_sidebar(page_id, cx);
                }
            }));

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
                if editor.press_became_sidebar_drag() {
                    return;
                }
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

        let fold = row.fold;
        let drop_mark = self.sidebar_drop_mark(page_id);
        let hover_amount = self.sidebar_hover_trail.amount(page_id, Instant::now());
        let row_element = div()
            .id(("sidebar-row", row_index))
            .group("sidebar-row")
            .h(px(theme::SIDEBAR_ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(8. + 16. * row.depth as f32))
            .pr(px(4.))
            .rounded(px(theme::HOVER_ROW_RADIUS))
            .cursor(CursorStyle::PointingHand)
            .when(hover_amount > 0., |row_element| {
                row_element.bg(theme::hover().opacity(hover_amount))
            })
            .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                editor
                    .sidebar_hover_trail
                    .hover(page_id, *is_hovered, Instant::now());
                cx.notify();
            }))
            .when(is_open_page, |row_element| {
                row_element.bg(theme::sidebar_selected())
            })
            .when(drop_mark == Some(RowDropMark::Inside), |row_element| {
                row_element.bg(theme::sidebar_drop_target())
            })
            .when(self.is_dragged_in_sidebar(page_id), |row_element| {
                row_element.opacity(0.4)
            })
            .child(
                div()
                    .relative()
                    .size(px(18.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .when(has_sub_pages, |emoji| {
                                emoji.group_hover("sidebar-row", |style| style.opacity(0.))
                            })
                            .child(displayed_icon(info)),
                    )
                    .when(has_sub_pages, |icon_box| icon_box.child(fold_arrow)),
            )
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event, _, cx| {
                    editor.start_sidebar_drag(page_id, event, cx);
                }),
            )
            .on_click(cx.listener(move |editor, _, window, cx| {
                // The end of a drag isn't a click.
                if editor.press_became_sidebar_drag() {
                    return;
                }
                window.focus(&editor.focus_handle, cx);
                editor.open_page(page_id, cx);
                editor.activate_sidebar_row(page_id, cx);
            }));

        let is_keyboard_row = self.sidebar_keyboard_target() == Some(page_id);
        let row_bounds = self.sidebar_row_bounds.clone();
        let line_left = 8. + 16. * row.depth as f32;
        // The slot opens first, pushing the rows below; the row then fades in.
        div()
            .h(px(
                (theme::SIDEBAR_ROW_HEIGHT + theme::SIDEBAR_ROW_GAP) * fold.push
            ))
            .flex_none()
            .overflow_hidden()
            .opacity(fold.reveal)
            .relative()
            .child(row_element)
            .child(
                canvas(
                    move |bounds, _, _| {
                        // A row still folded has no room to drop on.
                        if bounds.size.height > px(1.) {
                            row_bounds.borrow_mut().push(SidebarRowBounds {
                                page: page_id,
                                bounds,
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when(is_keyboard_row, |slot| {
                slot.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(theme::SIDEBAR_ROW_HEIGHT))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme::sidebar_keyboard_outline()),
                )
            })
            .when_some(
                drop_mark.filter(|mark| *mark != RowDropMark::Inside),
                |slot, mark| {
                    let line = div()
                        .absolute()
                        .left(px(line_left))
                        .right_0()
                        .h(px(theme::SIDEBAR_DROP_LINE))
                        .rounded(px(1.))
                        .bg(theme::accent());
                    slot.child(if mark == RowDropMark::LineAbove {
                        line.top_0()
                    } else {
                        line.bottom_0()
                    })
                },
            )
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
                    .id("change-page-icon")
                    .debug_selector(|| "change-page-icon".to_string())
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .child("Change icon")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        cx.stop_propagation();
                        editor.sidebar_menu = None;
                        editor.open_icon_picker(page_id, window.mouse_position(), cx);
                    })),
            )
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
            .when(
                self.sidebar_motion.mode() != SidebarMode::Pinned,
                |top_bar| {
                    top_bar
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
                },
            )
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atelier_core::{Block, BlockKind, Caret, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::open_editor_on;

    #[gpui::test]
    fn a_folding_page_keeps_its_sub_pages_until_the_end(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Parent");
        workspace.edit_page(page, |edited| {
            edited.blocks = vec![
                Block::new(BlockKind::Title, "Parent"),
                Block::new(BlockKind::Paragraph, ""),
            ];
        });
        workspace.create_sub_page(page, 1, "Child").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.toggle_in_sidebar(page, cx);
            assert_eq!(editor.sidebar_rows().len(), 2, "unfolding shows the child");
            assert_eq!(editor.sidebar_rows()[1].fold.push, 0., "room not open yet");

            let later = Instant::now() + Duration::from_secs(1);
            editor.sidebar_folds.advance(later);
            for step in 1..40 {
                editor
                    .sidebar_folds
                    .advance(later + Duration::from_millis(16 * step));
            }
            assert_eq!(editor.sidebar_rows()[1].fold.reveal, 1., "fully shown");

            editor.toggle_in_sidebar(page, cx);
            assert_eq!(editor.sidebar_rows().len(), 2, "still drawn while folding");
            let end = later + Duration::from_secs(2);
            editor.sidebar_folds.advance(end);
            for step in 1..40 {
                editor
                    .sidebar_folds
                    .advance(end + Duration::from_millis(16 * step));
            }
            assert_eq!(editor.sidebar_rows().len(), 1, "gone once folded");
        });
    }
}
