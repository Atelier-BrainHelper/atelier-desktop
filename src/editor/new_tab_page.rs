//! The "New tab" page (ADR 0056): three cards that create a document, a
//! search bar, and the workspace's documents to open one.

use atelier_core::DocumentId;
use gpui::{
    Action, AnyElement, Context, CursorStyle, FontWeight, SharedString, Window, div, prelude::*, px,
};

use super::icon_picker::displayed_icon;
use super::page_palette::PalettePurpose;
use super::table::ui_icon;
use super::{Editor, NewDatabase, NewPage, NewWhiteboard, OpenInFullPage, displayed_title};
use crate::commands::shortcut_label;
use crate::theme;
use crate::window_frame;

/// How many documents the list shows; the search finds the others.
const LISTED_DOCUMENTS: usize = 50;

impl Editor {
    /// The page of a new tab, filling the page's sheet.
    pub(super) fn render_new_tab_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cards = [
            ("New page", "What's on your mind?", "icons/file-text.svg"),
            ("New database", "Organise your pages", "icons/database.svg"),
            (
                "New whiteboard",
                "Think on a canvas",
                "icons/presentation.svg",
            ),
        ];
        let actions: [Box<dyn Action>; 3] = [
            Box::new(NewPage),
            Box::new(NewDatabase),
            Box::new(NewWhiteboard),
        ];
        let cards: Vec<AnyElement> = cards
            .into_iter()
            .zip(actions)
            .enumerate()
            .map(|(index, ((title, subtitle, icon), action))| {
                self.render_new_tab_card(index, title, subtitle, icon, action, cx)
            })
            .collect();
        let search_shortcut = shortcut_label(&OpenInFullPage, cx);
        let search = div()
            .id("new-tab-search")
            .debug_selector(|| "new-tab-search".to_string())
            .h(px(theme::MENU_SEARCH_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(theme::TAB_PADDING_X))
            .rounded(px(theme::TAB_RADIUS))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .text_color(theme::palette(cx).text_muted)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child("Search")
            .children(search_shortcut)
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_page_palette(PalettePurpose::Search, None, cx);
            }));
        let rows: Vec<AnyElement> = self
            .listed_documents()
            .into_iter()
            .enumerate()
            .map(|(index, document)| self.render_new_tab_row(index, document, cx))
            .collect();
        div()
            .id("new-tab-page")
            .debug_selector(|| "new-tab-page".to_string())
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .font_family(theme::UI_FONT_FAMILY)
            .text_size(px(theme::MENU_TEXT_SIZE))
            .child(
                div()
                    .w(px(theme::NEW_TAB_WIDTH))
                    .py(px(64.))
                    .flex()
                    .flex_col()
                    .gap(px(theme::NEW_TAB_GAP))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Create"),
                    )
                    .child(div().flex().gap(px(theme::NEW_TAB_GAP)).children(cards))
                    .child(div().h(px(theme::NEW_TAB_GAP)))
                    .child(search)
                    .child(div().flex().flex_col().children(rows)),
            )
            // No top bar here: the sheet's top moves the window.
            .child(
                window_frame::drag_area("new-tab-drag-area", window, cx)
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(theme::TOP_BAR_HEIGHT)),
            )
            .into_any_element()
    }

    /// One creation card: what it makes, a sketch of it, its shortcut.
    fn render_new_tab_card(
        &self,
        index: usize,
        title: &'static str,
        subtitle: &'static str,
        icon: &'static str,
        action: Box<dyn Action>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shortcut: Option<SharedString> = shortcut_label(action.as_ref(), cx);
        let sketch_line = |width: f32| {
            div()
                .w(px(width))
                .h(px(4.))
                .rounded(px(2.))
                .bg(theme::palette(cx).stroke)
        };
        div()
            .id(("new-tab-card", index))
            .debug_selector(move || format!("new-tab-card-{index}"))
            .w(px(theme::NEW_TAB_CARD_WIDTH))
            .h(px(theme::NEW_TAB_CARD_HEIGHT))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .bg(theme::palette(cx).surface)
            .shadow(vec![theme::palette(cx).overlay_shadow(0.5)])
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
                    .child(ui_icon(icon, theme::TAB_ICON_SIZE)),
            )
            .child(
                div()
                    .text_color(theme::palette(cx).text_muted)
                    .child(subtitle),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(10.))
                    .child(sketch_line(150.))
                    .child(sketch_line(120.)),
            )
            .child(div().flex().children(shortcut.map(|shortcut| {
                div()
                    .px(px(8.))
                    .rounded(px(6.))
                    .bg(theme::palette(cx).hover)
                    .text_color(theme::palette(cx).text_muted)
                    .child(shortcut)
            })))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                window.dispatch_action(action.boxed_clone(), cx);
            }))
            .into_any_element()
    }

    /// The workspace's documents as the sidebar's tree orders them, without
    /// those in the Bin.
    fn listed_documents(&self) -> Vec<DocumentId> {
        let mut listed = Vec::new();
        let mut to_visit: Vec<DocumentId> = self
            .workspace
            .root_documents()
            .iter()
            .rev()
            .copied()
            .collect();
        while let Some(document) = to_visit.pop() {
            let Some(info) = self.workspace.info(document) else {
                continue;
            };
            if info.trashed_at.is_some() {
                continue;
            }
            listed.push(document);
            if listed.len() == LISTED_DOCUMENTS {
                break;
            }
            to_visit.extend(info.children.iter().rev().copied());
        }
        listed
    }

    fn render_new_tab_row(
        &self,
        index: usize,
        document: DocumentId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = self.workspace.info(document);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        div()
            .id(("new-tab-row", index))
            .debug_selector(move || format!("new-tab-row-{index}"))
            .h(px(theme::TAB_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(theme::TAB_PADDING_X))
            .rounded(px(theme::TAB_RADIUS))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(displayed_icon(info))
            .child(title)
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                let in_new_tab = window.modifiers().secondary(cx);
                editor.follow_link(document, in_new_tab, cx);
            }))
            .into_any_element()
    }
}
