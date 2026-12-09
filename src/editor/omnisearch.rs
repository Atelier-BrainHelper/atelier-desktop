//! The omnisearch: the Cmd+K palette when it searches the workspace (ADR
//! 0027). It finds documents by title and by content through
//! `Workspace::search`, and shows where the content matched.
//!
//! Filters: a keyword typed alone ("db", "page", "wb", "title", "bin"),
//! then Tab, becomes a chip in the field (`SearchFilter::from_keyword`, in
//! the core). Tab on anything else searches inside the highlighted result:
//! "db", Tab, Tab searches the rows of the first database. Backspace in the
//! empty field removes the chip.
//!
//! "cmd" (or "command", or ">"), then Tab, lists the app's commands
//! instead of documents (the command registry, ADR 0033): choosing one
//! runs it, as its shortcut would.
//!
//! The results are computed when the query or the filter changes, not on
//! every frame: a search reads the database.

use atelier_core::{
    Caret, DocumentId, DocumentKind, Excerpt, OptionColor, SearchFilter, SearchResult, first_match,
    search_words,
};
use gpui::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, SharedString, StyledText, div,
    prelude::*, px,
};

use super::page_palette::PalettePurpose;
use super::text_field::TextField;
use super::{Editor, displayed_title};
use crate::theme;

/// Most results listed at once: typing narrows the list.
pub(super) const RESULT_COUNT: usize = 12;

/// What the omnisearch keeps while the palette is open.
#[derive(Debug, Default)]
pub(super) struct Omnisearch {
    /// The filter chosen with Tab, `Everything` when there is none.
    pub(super) filter: SearchFilter,
    /// The results of the current query and filter, best first.
    pub(super) results: Vec<SearchResult>,
    /// Whether the palette lists commands instead of documents (the
    /// "Commands" chip).
    pub(super) lists_commands: bool,
}

/// Whether `typed` is the keyword that, with Tab, lists the commands.
fn is_commands_keyword(typed: &str) -> bool {
    matches!(
        typed.trim().to_lowercase().as_str(),
        ">" | "cmd" | "command" | "commands"
    )
}

/// The name of the commands' chip.
const COMMANDS_FILTER_NAME: &str = "Commands";

impl Omnisearch {
    /// The excerpt of `document` in the results, when its content matched.
    pub(super) fn excerpt_of(&self, document: DocumentId) -> Option<&Excerpt> {
        self.results
            .iter()
            .find(|result| result.document == document)?
            .excerpt
            .as_ref()
    }
}

/// The colour of a filter's chip: the colour of the kind of document it
/// looks for, so that a glance at the field says what is searched. `None`
/// for the filters that aren't about one kind (they keep the accent).
/// `inside_kind` is the kind of the document an `Inside` filter searches.
fn filter_tone(filter: SearchFilter, inside_kind: Option<DocumentKind>) -> Option<OptionColor> {
    let kind = match filter {
        SearchFilter::PagesFirst => DocumentKind::Page,
        SearchFilter::Databases => DocumentKind::Database,
        SearchFilter::Whiteboards => DocumentKind::Whiteboard,
        SearchFilter::Inside(_) => inside_kind?,
        SearchFilter::Everything | SearchFilter::Titles | SearchFilter::Bin => return None,
    };
    Some(match kind {
        DocumentKind::Page => OptionColor::Blue,
        DocumentKind::Database => OptionColor::Green,
        DocumentKind::Whiteboard => OptionColor::Purple,
    })
}

/// The name a filter's chip shows. `inside_title` is the title of the
/// document an `Inside` filter searches.
fn filter_label(filter: SearchFilter, inside_title: &str) -> String {
    match filter {
        SearchFilter::Everything => String::new(),
        SearchFilter::PagesFirst => "Pages first".to_string(),
        SearchFilter::Databases => "Databases".to_string(),
        SearchFilter::Whiteboards => "Whiteboards".to_string(),
        SearchFilter::Titles => "Titles".to_string(),
        SearchFilter::Bin => "Bin".to_string(),
        SearchFilter::Inside(_) => displayed_title(inside_title).to_string(),
    }
}

/// What the empty field says under a filter, or while the palette lists
/// commands.
pub(super) fn placeholder(omnisearch: &Omnisearch) -> &'static str {
    if omnisearch.lists_commands {
        return "Search commands";
    }
    match omnisearch.filter {
        SearchFilter::Everything => "Search in workspace",
        SearchFilter::PagesFirst => "Search, pages first",
        SearchFilter::Databases => "Search database names",
        SearchFilter::Whiteboards => "Search whiteboards",
        SearchFilter::Titles => "Search titles",
        SearchFilter::Bin => "Search the Bin",
        SearchFilter::Inside(_) => "Search inside",
    }
}

impl Editor {
    /// The omnisearch, when the palette is open on the search.
    pub(super) fn omnisearch(&self) -> Option<&Omnisearch> {
        let palette = self.page_palette.as_ref()?;
        (palette.purpose == PalettePurpose::Search).then_some(&palette.omnisearch)
    }

    /// Searches again for what is typed, under the current filter. A store
    /// that can't be read leaves the list empty, and the log says why.
    pub(super) fn refresh_omnisearch(&mut self) {
        let Some(palette) = &self.page_palette else {
            return;
        };
        if palette.purpose != PalettePurpose::Search {
            return;
        }
        if palette.omnisearch.lists_commands {
            return;
        }
        let query = palette.search_field.text().to_string();
        let filter = palette.omnisearch.filter;
        let results = self
            .workspace
            .search(&query, filter, RESULT_COUNT)
            .unwrap_or_else(|error| {
                log::error!("searching the workspace: {error}");
                Vec::new()
            });
        if let Some(palette) = &mut self.page_palette {
            palette.omnisearch.results = results;
        }
    }

    /// Tab in the omnisearch: turns a keyword into its filter, or searches
    /// inside the highlighted result. Returns `false` when the omnisearch
    /// isn't open; Tab never reaches the page while it is.
    pub(super) fn omnisearch_tab(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(omnisearch) = self.omnisearch() else {
            return false;
        };
        let Some(palette) = &self.page_palette else {
            return false;
        };
        if omnisearch.lists_commands {
            return true;
        }
        if is_commands_keyword(palette.search_field.text()) {
            self.set_omnisearch_filter(SearchFilter::Everything, true, cx);
            return true;
        }
        let new_filter = SearchFilter::from_keyword(palette.search_field.text()).or_else(|| {
            omnisearch
                .results
                .get(palette.highlighted_choice)
                .map(|result| SearchFilter::Inside(result.document))
        });
        if let Some(new_filter) = new_filter {
            self.set_omnisearch_filter(new_filter, false, cx);
        }
        true
    }

    /// Backspace in the omnisearch's empty field: removes the filter.
    /// Returns `false` when there is none to remove (Backspace then edits
    /// the field as usual).
    pub(super) fn remove_omnisearch_filter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(omnisearch) = self.omnisearch() else {
            return false;
        };
        let field_is_empty = self
            .page_palette
            .as_ref()
            .is_some_and(|palette| palette.search_field.text().is_empty());
        let has_filter = omnisearch.filter != SearchFilter::Everything || omnisearch.lists_commands;
        if !has_filter || !field_is_empty {
            return false;
        }
        self.set_omnisearch_filter(SearchFilter::Everything, false, cx);
        true
    }

    /// Applies `filter` (or lists the commands), empties the field and
    /// searches again.
    fn set_omnisearch_filter(
        &mut self,
        filter: SearchFilter,
        lists_commands: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(palette) = &mut self.page_palette {
            palette.omnisearch.filter = filter;
            palette.omnisearch.lists_commands = lists_commands;
            palette.omnisearch.results.clear();
            palette.search_field = TextField::new("");
            palette.highlighted_choice = 0;
        }
        self.refresh_omnisearch();
        cx.notify();
    }

    /// After a result found by its content was opened: puts the cursor at
    /// the start of the first matched word and makes its block flash. A
    /// file block takes no cursor: it only flashes. Nothing happens when
    /// the document didn't open, or when no block matched (a row's value).
    pub(super) fn go_to_search_match(
        &mut self,
        document: DocumentId,
        query: &str,
        cx: &mut Context<Self>,
    ) {
        if self.history.current_document() != document || self.shows_whiteboard() {
            return;
        }
        let Some(page) = self.workspace.page(document) else {
            return;
        };
        let Some(found) = first_match(page, &search_words(query)) else {
            return;
        };
        let block = &page.blocks[found.block_index];
        let (block_id, takes_cursor) = (block.id, block.kind.has_text());
        if takes_cursor {
            self.set_caret(Caret::new(found.block_index, found.word.start), cx);
        }
        self.flash_block(block_id, cx);
    }

    // --- Drawing ------------------------------------------------------------

    /// The chip of the current filter, at the start of the field, `None`
    /// without a filter.
    pub(super) fn render_omnisearch_chip(&self, cx: &gpui::App) -> Option<Div> {
        let omnisearch = self.omnisearch()?;
        let filter = omnisearch.filter;
        let inside = match filter {
            SearchFilter::Inside(document) => self.workspace.info(document),
            _ => None,
        };
        let inside_title = inside.map_or("", |info| info.title.as_str());
        let tone = if omnisearch.lists_commands {
            None
        } else {
            filter_tone(filter, inside.map(|info| info.kind))
        };
        let palette = theme::palette(cx);
        let (background, text_color) = match tone {
            Some(color) => palette.option_colors(color),
            None => (palette.accent_wash(), palette.accent),
        };
        let label = if omnisearch.lists_commands {
            COMMANDS_FILTER_NAME.to_string()
        } else {
            filter_label(filter, inside_title)
        };
        if label.is_empty() {
            return None;
        }
        Some(
            div()
                .debug_selector(|| "omnisearch-filter".to_string())
                .flex_none()
                .max_w(px(theme::OMNISEARCH_CHIP_MAX_WIDTH))
                .truncate()
                .mr(px(theme::OMNISEARCH_CHIP_GAP))
                .px(px(theme::OMNISEARCH_CHIP_PADDING_X))
                .py(px(theme::OMNISEARCH_CHIP_PADDING_Y))
                .rounded(px(theme::OMNISEARCH_CHIP_RADIUS))
                .bg(background)
                .text_color(text_color)
                .text_size(px(theme::OMNISEARCH_CHIP_TEXT_SIZE))
                .line_height(px(theme::OMNISEARCH_CHIP_LINE_HEIGHT))
                .child(label),
        )
    }

    /// The hint above the results when what is typed is a keyword: Tab
    /// turns it into a filter.
    pub(super) fn render_omnisearch_hint(&self, cx: &gpui::App) -> Option<AnyElement> {
        if self.omnisearch()?.lists_commands {
            return None;
        }
        let typed = self.page_palette.as_ref()?.search_field.text();
        let filter_name = if is_commands_keyword(typed) {
            COMMANDS_FILTER_NAME.to_string()
        } else {
            filter_label(SearchFilter::from_keyword(typed)?, "")
        };
        Some(
            div()
                .debug_selector(|| "omnisearch-hint".to_string())
                .w_full()
                .px(px(theme::MENU_BUTTON_PADDING_X))
                .pb(px(theme::MENU_SEARCH_GAP))
                .text_size(px(theme::MENU_TEXT_SIZE))
                .text_color(theme::palette(cx).text_muted)
                .child(format!(
                    "Press Tab to search {}",
                    filter_name.to_lowercase()
                ))
                .into_any_element(),
        )
    }
}

/// The excerpt under a result: its text in grey, the matched words in the
/// text color and bold.
pub(super) fn render_excerpt(excerpt: &Excerpt, cx: &gpui::App) -> AnyElement {
    let highlight = HighlightStyle {
        color: Some(theme::palette(cx).text),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    let highlights = excerpt
        .highlights
        .iter()
        .map(|range| (range.clone(), highlight));
    div()
        .w_full()
        .truncate()
        .text_size(px(theme::MENU_TEXT_SIZE))
        .text_color(theme::palette(cx).text_muted)
        .child(
            StyledText::new(SharedString::from(excerpt.text.clone())).with_highlights(highlights),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, Caret, Workspace};
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::page_palette::PaletteChoice;
    use crate::editor::test_support::{is_drawn, open_editor_on};

    #[test]
    fn a_chip_shows_the_title_alone_inside_a_document() {
        let inside = SearchFilter::Inside(DocumentId::new());
        assert_eq!(filter_label(inside, "Emma"), "Emma");
        assert_eq!(filter_label(inside, ""), "Untitled");
    }

    #[test]
    fn a_chip_takes_the_colour_of_the_kind_it_searches() {
        let inside = SearchFilter::Inside(DocumentId::new());
        assert_eq!(
            filter_tone(SearchFilter::PagesFirst, None),
            Some(OptionColor::Blue)
        );
        assert_eq!(
            filter_tone(SearchFilter::Databases, None),
            Some(OptionColor::Green)
        );
        assert_eq!(
            filter_tone(SearchFilter::Whiteboards, None),
            Some(OptionColor::Purple)
        );
        assert_eq!(
            filter_tone(inside, Some(DocumentKind::Page)),
            Some(OptionColor::Blue)
        );
        assert_eq!(
            filter_tone(inside, Some(DocumentKind::Database)),
            Some(OptionColor::Green)
        );
        assert_eq!(
            filter_tone(inside, Some(DocumentKind::Whiteboard)),
            Some(OptionColor::Purple)
        );
        assert_eq!(filter_tone(inside, None), None, "a document that is gone");
        assert_eq!(filter_tone(SearchFilter::Titles, None), None);
        assert_eq!(filter_tone(SearchFilter::Bin, None), None);
    }

    /// A page "Today" (opened), a page "Trip notes" saying where to sleep,
    /// a database "Books" with the rows "Dune" and "Kyoto guide", a
    /// database "Films" with "Dune", and a whiteboard "Kyoto map".
    struct Sample {
        workspace: Workspace,
        today: DocumentId,
        trip: DocumentId,
        books: DocumentId,
        dune_book: DocumentId,
        guide: DocumentId,
        films: DocumentId,
        dune_film: DocumentId,
        map: DocumentId,
    }

    fn sample() -> Sample {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let trip = workspace.create_page("Trip notes");
        workspace.edit_page(trip, |page| {
            page.blocks[1] = Block::new(BlockKind::Paragraph, "Sleep in a ryokan in Kyoto");
        });
        let books = workspace.create_database("Books");
        let dune_book = workspace.add_database_row(books, "Dune").unwrap();
        let guide = workspace.add_database_row(books, "Kyoto guide").unwrap();
        let films = workspace.create_database("Films");
        let dune_film = workspace.add_database_row(films, "Dune").unwrap();
        let map = workspace.create_whiteboard("Kyoto map");
        workspace.save_changes().unwrap();
        Sample {
            workspace,
            today,
            trip,
            books,
            dune_book,
            guide,
            films,
            dune_film,
            map,
        }
    }

    fn found(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor
                .page_palette_choices()
                .into_iter()
                .filter_map(|choice| match choice {
                    PaletteChoice::Page(document) => Some(document),
                    _ => None,
                })
                .collect()
        })
    }

    fn filter(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> SearchFilter {
        editor.read_with(cx, |editor, _| editor.omnisearch().unwrap().filter)
    }

    fn typed(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> String {
        editor.read_with(cx, |editor, _| {
            editor
                .page_palette
                .as_ref()
                .unwrap()
                .search_field
                .text()
                .to_string()
        })
    }

    fn lists_commands(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> bool {
        editor.read_with(cx, |editor, _| {
            editor
                .omnisearch()
                .is_some_and(|search| search.lists_commands)
        })
    }

    #[gpui::test]
    fn cmd_then_tab_lists_the_commands_and_enter_runs_one(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        assert!(is_drawn("omnisearch-hint", cx), "Tab is suggested");
        cx.simulate_keystrokes("tab");
        assert!(lists_commands(&editor, cx));
        assert!(is_drawn("omnisearch-filter", cx), "the chip shows");
        cx.simulate_input("turn head 2");
        let choices = editor.read_with(cx, |editor, _| editor.page_palette_choices());
        assert_eq!(choices.len(), 1);
        assert!(matches!(choices[0], PaletteChoice::Command(_)));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.page_palette.is_none());
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Heading2);
        });
    }

    #[gpui::test]
    fn backspace_in_the_empty_field_lists_documents_again(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input(">");
        cx.simulate_keystrokes("tab");
        assert!(lists_commands(&editor, cx));
        cx.simulate_keystrokes("backspace");
        assert!(!lists_commands(&editor, cx));
        cx.simulate_input("trip");
        assert_eq!(found(&editor, cx), [sample.trip]);
    }

    #[gpui::test]
    fn moving_the_cursor_is_not_a_command_of_the_palette(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("move left");
        let choices = editor.read_with(cx, |editor, _| editor.page_palette_choices());
        assert!(choices.is_empty());
        assert!(is_drawn("page-palette", cx));
    }

    #[gpui::test]
    fn the_content_of_pages_is_found_with_an_excerpt(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("ryokan");
        assert_eq!(found(&editor, cx), [sample.trip]);
        editor.read_with(cx, |editor, _| {
            let excerpt = editor
                .omnisearch()
                .unwrap()
                .excerpt_of(sample.trip)
                .unwrap();
            assert_eq!(excerpt.text, "Sleep in a ryokan in Kyoto");
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("omnisearch-excerpt-0").is_some(),
            "it is drawn"
        );
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), sample.trip);
        });
    }

    #[gpui::test]
    fn enter_on_a_content_result_goes_to_the_word_and_flashes_its_block(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("ryok");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), sample.trip);
            // "Sleep in a " is 11 bytes long.
            assert_eq!(
                editor.pane.caret,
                Caret::new(1, 11),
                "at the start of the word"
            );
            let block = editor.workspace.page(sample.trip).unwrap().blocks[1].id;
            assert_eq!(editor.flashed_block(), Some(block));
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("block-flash-1").is_some(),
            "the flash is drawn"
        );
    }

    #[gpui::test]
    fn enter_on_a_title_result_opens_the_page_at_its_top(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("trip");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), sample.trip);
            assert_eq!(editor.pane.caret.block, 0, "in the title");
            assert_eq!(editor.flashed_block(), None);
        });
    }

    #[gpui::test]
    fn searching_inside_a_page_finds_the_page_itself_first(cx: &mut TestAppContext) {
        let mut sample = sample();
        let japan = sample
            .workspace
            .create_sub_page(sample.trip, 1, "Japan ryokans")
            .unwrap();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("trip");
        cx.simulate_keystrokes("tab");
        assert_eq!(filter(&editor, cx), SearchFilter::Inside(sample.trip));
        cx.simulate_input("ryokan");
        assert_eq!(found(&editor, cx), [sample.trip, japan]);
    }

    #[gpui::test]
    fn by_default_everything_is_searched_titles_first(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("kyoto");
        assert_eq!(found(&editor, cx), [sample.guide, sample.map, sample.trip]);
    }

    #[gpui::test]
    fn db_then_tab_searches_database_names_only(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("DB");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("omnisearch-hint").is_some(),
            "Tab is suggested"
        );
        cx.simulate_keystrokes("tab");
        assert_eq!(filter(&editor, cx), SearchFilter::Databases);
        assert_eq!(typed(&editor, cx), "", "the keyword became the chip");
        assert_eq!(found(&editor, cx), [sample.books, sample.films]);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("omnisearch-filter").is_some(),
            "the chip is drawn"
        );
        cx.simulate_input("fil");
        assert_eq!(found(&editor, cx), [sample.films]);
    }

    #[gpui::test]
    fn db_tab_tab_searches_the_rows_of_the_first_database(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("db");
        cx.simulate_keystrokes("tab tab");
        assert_eq!(filter(&editor, cx), SearchFilter::Inside(sample.books));
        assert_eq!(found(&editor, cx), [sample.dune_book, sample.guide]);
        cx.simulate_input("dune");
        assert_eq!(found(&editor, cx), [sample.dune_book], "not the film");
    }

    #[gpui::test]
    fn tab_on_a_highlighted_result_searches_inside_it(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("db");
        cx.simulate_keystrokes("tab down tab");
        assert_eq!(filter(&editor, cx), SearchFilter::Inside(sample.films));
        assert_eq!(found(&editor, cx), [sample.dune_film]);
    }

    #[gpui::test]
    fn wb_page_title_and_bin_keywords_become_filters(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("wb");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("kyoto");
        assert_eq!(found(&editor, cx), [sample.map]);

        cx.simulate_keystrokes("secondary-k secondary-k");
        cx.simulate_input("Page");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("kyoto");
        assert_eq!(filter(&editor, cx), SearchFilter::PagesFirst);
        assert_eq!(found(&editor, cx), [sample.guide, sample.trip, sample.map]);

        cx.simulate_keystrokes("secondary-k secondary-k");
        cx.simulate_input("title");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("ryokan");
        assert!(found(&editor, cx).is_empty(), "the content is not searched");

        cx.simulate_keystrokes("secondary-k secondary-k");
        cx.simulate_input("bin");
        cx.simulate_keystrokes("tab");
        assert_eq!(filter(&editor, cx), SearchFilter::Bin);
        assert!(found(&editor, cx).is_empty(), "the Bin is empty");
    }

    #[gpui::test]
    fn backspace_in_the_empty_field_removes_the_filter(cx: &mut TestAppContext) {
        let sample = sample();
        let (editor, cx) = open_editor_on(cx, sample.workspace, sample.today, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("db");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("b");
        cx.simulate_keystrokes("backspace");
        assert_eq!(
            filter(&editor, cx),
            SearchFilter::Databases,
            "the text went first"
        );
        cx.simulate_keystrokes("backspace");
        assert_eq!(filter(&editor, cx), SearchFilter::Everything);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.page(sample.today).unwrap().blocks[1].text,
                "",
                "nothing reached the page"
            );
        });
    }

    #[gpui::test]
    fn tab_never_reaches_the_page_while_searching(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Lists");
        workspace.edit_page(page, |content| {
            content.blocks[1] = Block::new(BlockKind::Bulleted, "first");
            content
                .blocks
                .push(Block::new(BlockKind::Bulleted, "second"));
        });
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(2, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("zzz");
        cx.simulate_keystrokes("tab");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.page(page).unwrap().blocks[2].depth, 0);
            assert!(editor.page_palette.is_some());
        });
    }
}
