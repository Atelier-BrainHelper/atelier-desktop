//! Mentions of pages in the text (`@Page`, ADR 0013 step 3).
//!
//! The core stores a mention as one character (`MENTION_CHARACTER`) with a
//! mark naming the page. The editor draws it as `@` and the page's current
//! title, so a renamed page shows its new name everywhere. The drawn text
//! is then longer than the stored one: [`DisplayedText`] converts offsets
//! between the two, for the cursor, clicks, the selection and the IME.
//!
//! - Typing `@` (at the start of the text or after a space) opens a menu of
//!   pages, filtered by what is typed after it; Enter or a click puts the
//!   mention in place of `@query`.
//! - A click on a mention opens its page. A page in the trash is drawn
//!   "@Deleted page"; one deleted for good has no mentions left (the core
//!   removes them).
//! - Under the last block, "Backlinks" lists the pages that mention the
//!   open page.

use std::ops::Range;

use atelier_core::{Block, Caret, DocumentId, EditKind, TextMark};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, Pixels, Point, div, prelude::*, px};

use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// Most pages listed in the `@` menu: enough to choose from, short enough
/// to read at a glance. Typing more narrows the list.
const MENTION_MENU_LENGTH: usize = 8;

/// The text of a block as drawn: every mention replaced by its label.
pub(super) struct DisplayedText {
    /// What is drawn.
    pub(super) text: String,
    /// The mentions, in text order.
    mentions: Vec<DisplayedMention>,
}

/// Where one mention is, in the stored text and in the drawn text.
struct DisplayedMention {
    stored: Range<usize>,
    displayed: Range<usize>,
    page: DocumentId,
}

impl DisplayedText {
    /// The drawn text of `block`, each mention replaced by `label_of` its
    /// page.
    pub(super) fn new(block: &Block, label_of: impl Fn(DocumentId) -> String) -> Self {
        let mut text = String::with_capacity(block.text.len());
        let mut mentions = Vec::new();
        let mut copied_up_to = 0;
        // Marks are sorted by start, and mentions never overlap.
        for mark in &block.marks {
            let Some(page) = mark.style.mentioned_page() else {
                continue;
            };
            text.push_str(&block.text[copied_up_to..mark.range.start]);
            let label_start = text.len();
            text.push_str(&label_of(page));
            mentions.push(DisplayedMention {
                stored: mark.range.clone(),
                displayed: label_start..text.len(),
                page,
            });
            copied_up_to = mark.range.end;
        }
        text.push_str(&block.text[copied_up_to..]);
        DisplayedText { text, mentions }
    }

    /// The drawn offset of a stored offset.
    pub(super) fn displayed_offset(&self, stored_offset: usize) -> usize {
        let mut displayed_offset = stored_offset;
        for mention in &self.mentions {
            if stored_offset <= mention.stored.start {
                break;
            }
            if stored_offset < mention.stored.end {
                return mention.displayed.start;
            }
            displayed_offset = mention.displayed.end + (stored_offset - mention.stored.end);
        }
        displayed_offset
    }

    /// The stored offset of a drawn offset. Inside a mention's label, the
    /// nearer end of the mention: the cursor never goes into a mention.
    pub(super) fn stored_offset(&self, displayed_offset: usize) -> usize {
        let mut stored_offset = displayed_offset;
        for mention in &self.mentions {
            if displayed_offset <= mention.displayed.start {
                break;
            }
            if displayed_offset < mention.displayed.end {
                let nearer_start = displayed_offset - mention.displayed.start
                    <= mention.displayed.end - displayed_offset;
                return if nearer_start {
                    mention.stored.start
                } else {
                    mention.stored.end
                };
            }
            stored_offset = mention.stored.end + (displayed_offset - mention.displayed.end);
        }
        stored_offset
    }

    /// The drawn range of a stored range.
    pub(super) fn displayed_range(&self, stored_range: &Range<usize>) -> Range<usize> {
        self.displayed_offset(stored_range.start)..self.displayed_offset(stored_range.end)
    }

    /// The block's styles, moved onto the drawn text.
    pub(super) fn displayed_marks(&self, marks: &[TextMark]) -> Vec<TextMark> {
        marks
            .iter()
            .map(|mark| TextMark::new(self.displayed_range(&mark.range), mark.style.clone()))
            .collect()
    }

    /// The drawn ranges of the mentions, with their pages.
    fn mention_ranges(&self) -> impl Iterator<Item = (Range<usize>, DocumentId)> + '_ {
        self.mentions
            .iter()
            .map(|mention| (mention.displayed.clone(), mention.page))
    }
}

/// State of the `@` menu while it is open.
pub(super) struct MentionMenu {
    /// Block where `@` was typed.
    block_index: usize,
    /// Byte offset of the `@`. The text between it and the cursor is the
    /// search query (`@kyo` → `"kyo"`).
    at_offset: usize,
    /// Position of the highlighted page in the list.
    pub(super) highlighted_item: usize,
}

impl Editor {
    /// The name a mention of `page` shows after its `@`: the page's title,
    /// or "Deleted page" while the page is in the trash (restoring it
    /// brings its name back; deleting it for good removes its mentions).
    pub(super) fn mention_title(&self, page: DocumentId) -> String {
        match self.workspace.info(page) {
            Some(info) if !self.workspace.is_in_trash(page) => {
                displayed_title(&info.title).to_string()
            }
            _ => "Deleted page".to_string(),
        }
    }

    /// How a mention of `page` is drawn: `@` and its title.
    fn mention_label(&self, page: DocumentId) -> String {
        format!("@{}", self.mention_title(page))
    }

    /// The drawn text of a block of the open page.
    pub(super) fn displayed_text(&self, block_index: usize) -> DisplayedText {
        DisplayedText::new(&self.page().blocks[block_index], |page| {
            self.mention_label(page)
        })
    }

    /// Where a stored offset of a block is on screen, from the last frame's
    /// layout: the top of the cursor there.
    pub(super) fn position_of_offset(
        &self,
        block_index: usize,
        offset: usize,
    ) -> Option<Point<Pixels>> {
        let displayed_offset = self.displayed_text(block_index).displayed_offset(offset);
        self.block_layout(block_index)?
            .position_for_index(displayed_offset)
    }

    /// The selected text with each mention written as its label, for the
    /// clipboard.
    pub(super) fn selected_text_with_labels(&self) -> String {
        let displayed_text = self.displayed_text(self.caret.block);
        let selected_range = displayed_text.displayed_range(&self.selected_range());
        displayed_text.text[selected_range].to_string()
    }

    /// The page mentioned under a point of a block, if any: what a click
    /// opens.
    pub(super) fn mention_at_point(
        &self,
        block_index: usize,
        position: Point<Pixels>,
    ) -> Option<DocumentId> {
        let layout = self.block_layout(block_index)?;
        let line_height = layout.line_height();
        self.displayed_text(block_index)
            .mention_ranges()
            .find(|(displayed, _)| {
                let (Some(start), Some(end)) = (
                    layout.position_for_index(displayed.start),
                    layout.position_for_index(displayed.end),
                ) else {
                    return false;
                };
                // A label on one line: between its two ends. One wrapped
                // over two lines: on the first line after its start, or on
                // the second before its end.
                let on_line = |line_top: Pixels| {
                    position.y >= line_top && position.y < line_top + line_height
                };
                if start.y == end.y {
                    on_line(start.y) && position.x >= start.x && position.x < end.x
                } else {
                    (on_line(start.y) && position.x >= start.x)
                        || (on_line(end.y) && position.x < end.x)
                }
            })
            .map(|(_, page)| page)
    }

    // --- The `@` menu ---------------------------------------------------------

    /// Opens the `@` menu after `@` was typed at `at_offset`, when it starts
    /// a word (an address like `me@example.org` keeps its `@`) in a block
    /// whose text can have mentions.
    pub(super) fn open_mention_menu(&mut self, block_index: usize, at_offset: usize) {
        let block = &self.page().blocks[block_index];
        let starts_a_word = block.text[..at_offset]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if starts_a_word && block.kind.holds_styles() {
            self.mention_menu = Some(MentionMenu {
                block_index,
                at_offset,
                highlighted_item: 0,
            });
        }
    }

    /// Text typed after the `@`, used to filter the pages.
    fn mention_menu_query(&self) -> Option<&str> {
        let mention_menu = self.mention_menu.as_ref()?;
        self.caret_block_text()
            .get(mention_menu.at_offset + 1..self.caret.offset)
    }

    /// The pages matching the query, best first.
    pub(super) fn mention_menu_items(&self) -> Vec<DocumentId> {
        let query = self.mention_menu_query().unwrap_or("");
        let mut pages = self.workspace.documents_matching(query);
        pages.truncate(MENTION_MENU_LENGTH);
        pages
    }

    /// Closes the `@` menu when it no longer makes sense: the cursor left
    /// it, the `@` was deleted, the query starts with a space (an `@` on its
    /// own), or no page matches.
    pub(super) fn refresh_mention_menu(&mut self) {
        let Some(mention_menu) = &self.mention_menu else {
            return;
        };
        let at_offset = mention_menu.at_offset;
        let still_valid = mention_menu.block_index == self.caret.block
            && self.caret.offset > at_offset
            && self.caret_block_text().get(at_offset..at_offset + 1) == Some("@")
            && !self
                .mention_menu_query()
                .is_some_and(|query| query.starts_with(char::is_whitespace));
        let item_count = if still_valid {
            self.mention_menu_items().len()
        } else {
            0
        };
        match &mut self.mention_menu {
            Some(mention_menu) if item_count > 0 => {
                mention_menu.highlighted_item = mention_menu.highlighted_item.min(item_count - 1);
            }
            _ => self.mention_menu = None,
        }
    }

    /// Moves the highlight of the `@` menu. Returns whether the menu is
    /// open (and so took the arrow key).
    pub(super) fn move_mention_menu_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mention_menu.is_none() {
            return false;
        }
        let item_count = self.mention_menu_items().len();
        if let Some(mention_menu) = &mut self.mention_menu {
            mention_menu.highlighted_item = if moving_down {
                (mention_menu.highlighted_item + 1).min(item_count.saturating_sub(1))
            } else {
                mention_menu.highlighted_item.saturating_sub(1)
            };
        }
        cx.notify();
        true
    }

    /// Puts a mention of the chosen page (`clicked_item`, or the highlighted
    /// one) in place of the `@query` text. Returns whether the menu was
    /// open.
    pub(super) fn confirm_mention_menu(
        &mut self,
        clicked_item: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let items = self.mention_menu_items();
        let Some(mention_menu) = self.mention_menu.take() else {
            return false;
        };
        let Some(&chosen_page) = items.get(clicked_item.unwrap_or(mention_menu.highlighted_item))
        else {
            return true;
        };
        // One step for the whole choice: undo brings back the `@query` text.
        self.start_undo_step(EditKind::Other);
        let block_index = mention_menu.block_index;
        let query_range = mention_menu.at_offset..self.caret.offset;
        let at_caret = Caret::new(block_index, mention_menu.at_offset);
        let caret_after_mention = self.edit_page(|page| {
            page.replace_text(block_index, query_range, "");
            page.insert_mention(at_caret, chosen_page)
        });
        self.set_caret(caret_after_mention.unwrap_or(at_caret), cx);
        true
    }

    /// The floating `@` menu, under the block. The caller wraps it in
    /// `deferred(anchored(…))` so it is painted above the following blocks.
    pub(super) fn render_mention_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let highlighted_item = self
            .mention_menu
            .as_ref()
            .map_or(0, |mention_menu| mention_menu.highlighted_item);
        div()
            .id("mention-menu")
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
                    .child("Mention a page"),
            )
            .children(self.mention_menu_items().into_iter().enumerate().map(
                |(item_index, page)| {
                    let info = self.workspace.info(page);
                    let title =
                        displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
                    div()
                        .id(("mention-item", item_index))
                        .mx(px(4.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .flex()
                        .gap(px(8.))
                        .cursor(CursorStyle::PointingHand)
                        .when(item_index == highlighted_item, |item| {
                            item.bg(theme::hover())
                        })
                        .hover(|style| style.bg(theme::hover()))
                        .child(displayed_icon(info))
                        .child(div().truncate().child(title))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |editor, _, _, cx| {
                                cx.stop_propagation();
                                editor.confirm_mention_menu(Some(item_index), cx);
                            }),
                        )
                },
            ))
    }

    // --- Backlinks --------------------------------------------------------------

    /// "Backlinks" under the last block: the pages mentioning the open page,
    /// each opening it on a click. `None` when no page mentions it.
    pub(super) fn render_backlinks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let backlinks = self.workspace.backlinks(self.history.current_page());
        if backlinks.is_empty() {
            return None;
        }
        let heading = match backlinks.len() {
            1 => "1 backlink".to_string(),
            count => format!("{count} backlinks"),
        };
        Some(
            div()
                .id("backlinks")
                .mt(px(32.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::border())
                .text_size(px(14.))
                .line_height(px(24.))
                .child(
                    div()
                        .pb(px(4.))
                        .text_color(theme::text_muted())
                        .font_weight(FontWeight::MEDIUM)
                        .child(heading),
                )
                .children(backlinks.into_iter().enumerate().map(|(row_index, page)| {
                    let info = self.workspace.info(page);
                    let title =
                        displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
                    div()
                        .id(("backlink", row_index))
                        .flex()
                        .gap(px(8.))
                        .px(px(4.))
                        .rounded(px(4.))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::hover()))
                        .child(displayed_icon(info))
                        .child(div().truncate().child(title))
                        .on_click(cx.listener(move |editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.open_page(page, cx);
                        }))
                }))
                .into_any_element(),
        )
    }

    /// How many pages mention the open page: the backlinks item of the
    /// list changes with it.
    pub(super) fn backlink_count(&self) -> usize {
        self.workspace.backlinks(self.history.current_page()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, MENTION_CHARACTER, TextStyle};

    /// A block "a" + mention + "bc" + mention, the mentions drawn as
    /// "@Kyoto" and "@Osaka".
    fn block_with_two_mentions() -> (Block, DocumentId, DocumentId) {
        let (kyoto, osaka) = (DocumentId::new(), DocumentId::new());
        let mention_length = MENTION_CHARACTER.len_utf8();
        let text = format!("a{MENTION_CHARACTER}bc{MENTION_CHARACTER}");
        let first = 1..1 + mention_length;
        let second = first.end + 2..first.end + 2 + mention_length;
        let block = Block::new(BlockKind::Paragraph, text).with_marks(vec![
            TextMark::new(first, TextStyle::Mention { page: kyoto }),
            TextMark::new(second, TextStyle::Mention { page: osaka }),
        ]);
        (block, kyoto, osaka)
    }

    fn displayed(block: &Block, kyoto: DocumentId) -> DisplayedText {
        DisplayedText::new(block, |page| {
            if page == kyoto { "@Kyoto" } else { "@Osaka" }.to_string()
        })
    }

    #[test]
    fn mentions_are_drawn_as_their_labels() {
        let (block, kyoto, _) = block_with_two_mentions();
        assert_eq!(displayed(&block, kyoto).text, "a@Kyotobc@Osaka");
    }

    #[test]
    fn offsets_after_a_mention_move_by_its_label() {
        let (block, kyoto, _) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        // Stored: "a" (0) mention (1..4) "bc" (4..6) mention (6..9).
        assert_eq!(displayed_text.displayed_offset(0), 0);
        assert_eq!(displayed_text.displayed_offset(1), 1);
        assert_eq!(displayed_text.displayed_offset(4), 7);
        assert_eq!(displayed_text.displayed_offset(6), 9);
        assert_eq!(displayed_text.displayed_offset(9), 15);
        for stored_offset in [0, 1, 4, 5, 6, 9] {
            let displayed_offset = displayed_text.displayed_offset(stored_offset);
            assert_eq!(
                displayed_text.stored_offset(displayed_offset),
                stored_offset
            );
        }
    }

    #[test]
    fn a_point_inside_a_label_goes_to_the_nearer_end_of_the_mention() {
        let (block, kyoto, _) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        // "@Kyoto" is drawn at 1..7.
        assert_eq!(displayed_text.stored_offset(2), 1);
        assert_eq!(displayed_text.stored_offset(4), 1);
        assert_eq!(displayed_text.stored_offset(5), 4);
        assert_eq!(displayed_text.stored_offset(13), 9);
    }

    #[test]
    fn styles_move_onto_the_drawn_text() {
        let (block, kyoto, osaka) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        assert_eq!(
            displayed_text.displayed_marks(&block.marks),
            [
                TextMark::new(1..7, TextStyle::Mention { page: kyoto }),
                TextMark::new(9..15, TextStyle::Mention { page: osaka }),
            ]
        );
    }

    #[test]
    fn a_text_without_mentions_is_drawn_as_it_is() {
        let block = Block::new(BlockKind::Paragraph, "plain");
        let displayed_text = DisplayedText::new(&block, |_| unreachable!());
        assert_eq!(displayed_text.text, "plain");
        assert_eq!(displayed_text.stored_offset(3), 3);
    }
}

#[cfg(test)]
mod ui_tests {
    use atelier_core::{MENTION_CHARACTER, TextStyle, Workspace};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A workspace with the pages "Kyoto", "Osaka" and "Journal", opened on
    /// "Journal" with the cursor in its empty paragraph.
    fn journal(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext, DocumentId) {
        let mut workspace = Workspace::new();
        let kyoto = workspace.create_page("Kyoto");
        workspace.create_page("Osaka");
        let journal = workspace.create_page("Journal");
        let (editor, cx) = open_editor_on(cx, workspace, journal, Caret::new(1, 0));
        (editor, cx, kyoto)
    }

    /// Types `@` then `query`, as the keyboard does: one insertion each.
    fn type_mention_query(query: &str, cx: &mut VisualTestContext) {
        cx.simulate_input("@");
        cx.simulate_input(query);
    }

    fn mention_kyoto(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_some()));
        cx.simulate_keystrokes("enter");
    }

    #[gpui::test]
    fn typing_at_then_enter_mentions_the_chosen_page(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.mention_menu_items(), [kyoto]);
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.text, MENTION_CHARACTER.to_string());
            assert_eq!(
                block.marks,
                [TextMark::new(0..3, TextStyle::Mention { page: kyoto })]
            );
            assert_eq!(editor.caret, Caret::new(1, 3));
            assert_eq!(editor.displayed_text(1).text, "@Kyoto");
            assert!(editor.mention_menu.is_none());
        });
    }

    #[gpui::test]
    fn an_at_inside_a_word_opens_no_menu(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("me");
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
    }

    #[gpui::test]
    fn escape_closes_the_menu_and_keeps_the_typed_text(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("kyo", cx);
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert!(editor.mention_menu.is_none());
            assert_eq!(editor.page().blocks[1].text, "@kyo");
        });
    }

    #[gpui::test]
    fn the_menu_closes_when_no_page_matches(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("zzz", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
    }

    #[gpui::test]
    fn the_cursor_steps_over_a_mention_at_once(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        mention_kyoto(&editor, cx);
        cx.simulate_input("!");
        cx.simulate_keystrokes("left left");
        editor.read_with(cx, |editor, _| assert_eq!(editor.caret, Caret::new(1, 0)));
    }

    #[gpui::test]
    fn a_renamed_page_shows_its_new_name_in_its_mentions(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor
                .workspace
                .edit_page(kyoto, |page| page.replace_text(0, 5..5, "-fu"));
            assert_eq!(editor.displayed_text(1).text, "@Kyoto-fu");
        });
    }

    #[gpui::test]
    fn a_page_in_the_trash_is_mentioned_as_deleted_until_restored(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor.workspace.move_to_trash(kyoto).unwrap();
            assert_eq!(editor.displayed_text(1).text, "@Deleted page");
            editor.workspace.restore(kyoto).unwrap();
            assert_eq!(editor.displayed_text(1).text, "@Kyoto");
        });
    }

    #[gpui::test]
    fn a_page_deleted_for_good_leaves_no_mention(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor.workspace.move_to_trash(kyoto).unwrap();
            editor.workspace.empty_trash();
            assert_eq!(editor.displayed_text(1).text, "");
        });
    }

    #[gpui::test]
    fn a_click_on_a_mention_opens_its_page(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        cx.run_until_parked();
        let on_the_mention = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            // Inside "@Kyoto", whatever the font.
            let position = layout.position_for_index(2).unwrap();
            point(position.x + px(1.), position.y + layout.line_height() / 2.)
        });
        cx.simulate_click(on_the_mention, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_page(), kyoto);
        });
    }

    #[gpui::test]
    fn a_mentioned_page_lists_its_backlinks(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        let journal = editor.read_with(cx, |editor, _| editor.history.current_page());
        editor.update(cx, |editor, cx| editor.open_page(kyoto, cx));
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.backlinks(kyoto), [journal]);
            assert!(
                editor
                    .listed_items
                    .contains(&super::super::ListItem::Backlinks(1))
            );
        });
    }

    #[gpui::test]
    fn copied_text_writes_a_mention_as_its_label(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("see ");
        mention_kyoto(&editor, cx);
        cx.simulate_keystrokes("shift-left shift-left secondary-c");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some(" @Kyoto"));
    }
}
