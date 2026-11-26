//! The cover picker (ADR 0017): the panel "Add cover" and "Change cover"
//! open, to choose where a page's cover comes from.
//!
//! - **Pattern**: a card per pattern (dot grid, graph paper), each with a
//!   small preview drawn like the cover itself; the page's pattern carries
//!   a check mark.
//! - **Local**: an area to drop an image file on, or to click to choose
//!   one with the system's dialog. Dropping a file on the title area or on
//!   the cover still works without the picker.
//! - **Link**: shown for what comes next; reading an image from the web
//!   needs an HTTP library, not chosen yet.
//!
//! There is one picker for the whole app: every place calls
//! [`Editor::open_cover_picker`]. Choosing a pattern is one undo step and
//! closes the picker; Escape or a click outside closes it.

use atelier_core::{CoverPattern, DocumentId, EditKind, PageCover};
use gpui::{
    AnyElement, BoxShadow, Context, CursorStyle, ExternalPaths, MouseButton, Pixels, Point,
    anchored, deferred, div, point, prelude::*, px, svg,
};

use super::Editor;
use super::cell_editing::menu_panel;
use super::cover_pattern::{pattern_canvas, pattern_label};
use crate::theme;

/// The three tabs of the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CoverPickerTab {
    Pattern,
    Local,
    Link,
}

impl CoverPickerTab {
    const ALL: [CoverPickerTab; 3] = [Self::Pattern, Self::Local, Self::Link];

    fn label(self) -> &'static str {
        match self {
            Self::Pattern => "Pattern",
            Self::Local => "Local",
            Self::Link => "Link",
        }
    }

    /// The id tests find the tab by.
    fn element_id(self) -> &'static str {
        match self {
            Self::Pattern => "cover-tab-pattern",
            Self::Local => "cover-tab-local",
            Self::Link => "cover-tab-link",
        }
    }
}

/// The open cover picker.
pub(super) struct CoverPicker {
    /// The page whose cover is being chosen.
    page: DocumentId,
    pub(super) tab: CoverPickerTab,
    /// Where the panel opens, in the window.
    position: Point<Pixels>,
}

/// The id of a pattern's card, for tests.
fn card_id(pattern: CoverPattern) -> &'static str {
    match pattern {
        CoverPattern::DotGrid => "cover-pattern-dot-grid",
        CoverPattern::GraphPaper => "cover-pattern-graph-paper",
    }
}

impl Editor {
    /// Opens the picker for `page` at `position`: on "Local" when the page
    /// already has an image, on "Pattern" otherwise.
    pub(super) fn open_cover_picker(
        &mut self,
        page: DocumentId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.cover_reposition = None;
        let has_image = self
            .workspace
            .page(page)
            .and_then(|page| page.cover)
            .and_then(PageCover::image)
            .is_some();
        let tab = if has_image {
            CoverPickerTab::Local
        } else {
            CoverPickerTab::Pattern
        };
        self.cover_picker = Some(CoverPicker {
            page,
            tab,
            position,
        });
        cx.notify();
    }

    /// Escape, a click outside, or another field opening. Returns `false`
    /// when the picker wasn't open.
    pub(super) fn close_cover_picker(&mut self, cx: &mut Context<Self>) -> bool {
        if self.cover_picker.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    fn select_cover_tab(&mut self, tab: CoverPickerTab, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.cover_picker {
            picker.tab = tab;
            cx.notify();
        }
    }

    /// A pattern card: the picker's page gets that pattern as its cover, as
    /// one undo step, and the picker closes.
    pub(super) fn choose_cover_pattern(&mut self, pattern: CoverPattern, cx: &mut Context<Self>) {
        let Some(picker) = self.cover_picker.take() else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        self.workspace.edit_page(picker.page, |page| {
            page.cover = Some(PageCover::Pattern(pattern));
        });
        cx.notify();
    }

    /// "Drag files in" was clicked: the system's file dialog takes over.
    fn choose_cover_file(&mut self, cx: &mut Context<Self>) {
        if let Some(picker) = self.cover_picker.take() {
            self.choose_cover(picker.page, cx);
            cx.notify();
        }
    }

    /// A file dropped on "Drag files in".
    fn drop_file_on_cover_picker(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        if let Some(picker) = self.cover_picker.take() {
            self.drop_cover_files(picker.page, paths, cx);
            cx.notify();
        }
    }

    // --- Drawing ------------------------------------------------------------

    /// The picker, when open.
    pub(super) fn render_cover_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.cover_picker.as_ref()?;
        let tabs = div()
            .flex()
            .gap(px(20.))
            .border_b_1()
            .border_color(theme::border())
            .children(
                CoverPickerTab::ALL
                    .into_iter()
                    .map(|tab| self.render_cover_tab(tab, picker.tab == tab, cx)),
            );
        let content = match picker.tab {
            CoverPickerTab::Pattern => self.render_pattern_cards(picker.page, cx),
            CoverPickerTab::Local => self.render_cover_drop_area(cx),
            CoverPickerTab::Link => div()
                .h(px(theme::COVER_DROP_AREA_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child("Links come in a later version.")
                .into_any_element(),
        };
        Some(
            deferred(
                anchored()
                    .position(picker.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        menu_panel("cover-picker")
                            .debug_selector(|| "cover-picker".to_string())
                            .w(px(theme::COVER_PICKER_WIDTH))
                            .max_h(px(theme::COVER_PICKER_MAX_HEIGHT))
                            .overflow_hidden()
                            .p(px(theme::COVER_PICKER_PADDING))
                            .pt(px(theme::COVER_PICKER_PADDING - 6.))
                            .rounded(px(theme::COVER_PICKER_RADIUS))
                            .bg(theme::cover_picker_background())
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_cover_picker(cx);
                            }))
                            .child(tabs)
                            .child(content),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// One tab: its name, underlined when selected.
    fn render_cover_tab(
        &self,
        tab: CoverPickerTab,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.element_id();
        div()
            .id(id)
            .debug_selector(move || id.to_string())
            // The underline sits on the row's bottom border.
            .mb(px(-1.))
            .pb(px(6.))
            .border_b_2()
            .border_color(if is_selected {
                theme::text()
            } else {
                gpui::transparent_black()
            })
            .text_size(px(15.))
            .text_color(if is_selected {
                theme::text()
            } else {
                theme::text_muted()
            })
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.text_color(theme::text()))
            .child(tab.label())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, _, cx| editor.select_cover_tab(tab, cx)))
            .into_any_element()
    }

    /// The "Pattern" tab: a card per pattern.
    fn render_pattern_cards(&self, page: DocumentId, cx: &mut Context<Self>) -> AnyElement {
        let current = self
            .workspace
            .page(page)
            .and_then(|page| page.cover)
            .and_then(PageCover::pattern);
        div()
            .flex()
            .gap(px(theme::COVER_CARD_SPACING))
            .children(
                CoverPattern::ALL
                    .into_iter()
                    .map(|pattern| render_pattern_card(pattern, current == Some(pattern), cx)),
            )
            .into_any_element()
    }

    /// The "Local" tab: an area to drop an image on, or to click.
    fn render_cover_drop_area(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("cover-drop-area")
            .debug_selector(|| "cover-drop-area".to_string())
            .h(px(theme::COVER_DROP_AREA_HEIGHT))
            .rounded(px(theme::COVER_CARD_RADIUS))
            .border_1()
            .border_dashed()
            .border_color(theme::cover_drop_outline())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(theme::sidebar_drop_target()))
            .child(div().text_size(px(15.)).child("Drag files in"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child("or click to choose an image"),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, _, cx| editor.choose_cover_file(cx)))
            .on_drop(cx.listener(|editor, paths: &ExternalPaths, _, cx| {
                editor.drop_file_on_cover_picker(paths, cx);
            }))
            .into_any_element()
    }
}

/// A pattern's card (Figma "Pattern Selector"): its name, a check mark when
/// it is the page's cover, and a preview of a page under that pattern.
fn render_pattern_card(
    pattern: CoverPattern,
    is_selected: bool,
    cx: &mut Context<Editor>,
) -> AnyElement {
    let id = card_id(pattern);
    let check_mark = div()
        .size(px(16.))
        .rounded_full()
        .bg(theme::cover_card_selected())
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path("icons/check.svg")
                .size(px(10.))
                .text_color(theme::surface()),
        );
    let sketch_line = |width: f32| {
        div()
            .w(px(width))
            .h(px(5.))
            .rounded_full()
            .bg(theme::cover_preview_sketch())
    };
    let preview = div()
        .relative()
        .w_full()
        .flex_1()
        .rounded(px(3.))
        .border_1()
        .border_color(theme::border())
        .overflow_hidden()
        .child(pattern_canvas(pattern, theme::COVER_PREVIEW_PITCH))
        .child(
            div()
                .relative()
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(sketch_line(56.))
                .child(sketch_line(36.))
                .child(sketch_line(36.)),
        );
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .w(px(theme::COVER_CARD_WIDTH))
        .h(px(theme::COVER_CARD_HEIGHT))
        .p(px(theme::COVER_CARD_PADDING))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(theme::COVER_CARD_GAP))
        .rounded(px(theme::COVER_CARD_RADIUS))
        .bg(theme::cover_card_background())
        .shadow(vec![BoxShadow {
            color: theme::cover_card_shadow(),
            offset: point(px(0.), px(0.9)),
            blur_radius: px(1.8),
            spread_radius: px(0.),
            inset: false,
        }])
        .border_1()
        .border_color(if is_selected {
            theme::cover_card_selected()
        } else {
            gpui::transparent_black()
        })
        .cursor(CursorStyle::PointingHand)
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.))
                .font_weight(theme::UI_MEDIUM_WEIGHT)
                .text_color(theme::text())
                .child(pattern_label(pattern))
                .when(is_selected, |title| title.child(check_mark)),
        )
        .child(preview)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.choose_cover_pattern(pattern, cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    fn cover(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<PageCover> {
        editor.read_with(cx, |editor, _| editor.page().cover)
    }

    fn open_picker(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_page();
            editor.open_cover_picker(page, point(px(100.), px(100.)), cx);
        });
        cx.run_until_parked();
    }

    fn click(element: &'static str, cx: &mut VisualTestContext) {
        let center = cx.debug_bounds(element).unwrap().center();
        cx.simulate_click(center, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn add_cover_opens_the_picker_on_its_patterns(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.run_until_parked();
        click("add-page-cover", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.cover_picker.as_ref().map(|picker| picker.tab),
                Some(CoverPickerTab::Pattern)
            );
        });
        assert!(cx.debug_bounds("cover-pattern-dot-grid").is_some());
        assert!(cx.debug_bounds("cover-pattern-graph-paper").is_some());
    }

    #[gpui::test]
    fn a_pattern_card_becomes_the_cover_in_one_undo_step(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        click("cover-pattern-graph-paper", cx);
        assert_eq!(
            cover(&editor, cx),
            Some(PageCover::Pattern(CoverPattern::GraphPaper))
        );
        assert!(cx.debug_bounds("cover-picker").is_none(), "it closes");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(cover(&editor, cx), None);
    }

    #[gpui::test]
    fn the_page_s_pattern_is_the_selected_card(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        click("cover-pattern-dot-grid", cx);
        open_picker(&editor, cx);
        click("cover-pattern-graph-paper", cx);
        assert_eq!(
            cover(&editor, cx),
            Some(PageCover::Pattern(CoverPattern::GraphPaper)),
            "a pattern replaces another"
        );
    }

    #[gpui::test]
    fn the_local_tab_shows_the_drop_area(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        assert!(cx.debug_bounds("cover-drop-area").is_none());
        click("cover-tab-local", cx);
        assert!(cx.debug_bounds("cover-drop-area").is_some());
        assert!(cx.debug_bounds("cover-pattern-dot-grid").is_none());
    }

    #[gpui::test]
    fn a_page_with_an_image_opens_the_picker_on_local(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&[0, 0, 3, 232, 0, 0, 3, 232]);
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_page();
            editor.set_cover_image(page, png, cx);
        });
        open_picker(&editor, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.cover_picker.as_ref().map(|picker| picker.tab),
                Some(CoverPickerTab::Local)
            );
        });
    }

    #[gpui::test]
    fn escape_closes_the_picker_without_changing_the_cover(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        open_picker(&editor, cx);
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.cover_picker.is_none()));
        assert_eq!(cover(&editor, cx), None);
    }
}
