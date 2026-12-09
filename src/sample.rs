//! The welcome pages written into a new workspace, and generated
//! workspaces to measure performance (`--bench`, `--stress`). Which one the
//! app opens is decided in the `startup` module.
//!
//! This text is shown to the user, so it is in English (the app ships in
//! English first).

use std::time::Instant;

use atelier_core::{
    Block, BlockKind, Currency, DocumentId, NumberFormat, NumberStyle, OptionColor, PageIcon,
    PropertyId, PropertyType, PropertyValue, SelectOption, Workspace,
};

use crate::perf;

/// Replaces the content of a page (everything under its title) with
/// `blocks`, and sets its icon.
fn fill_page(
    workspace: &mut Workspace,
    page_id: DocumentId,
    icon: &str,
    blocks: &[(BlockKind, &str)],
) {
    workspace.edit_page(page_id, |page| {
        page.icon = Some(PageIcon::emoji(icon));
        page.blocks.truncate(1);
        page.blocks
            .extend(blocks.iter().map(|&(kind, text)| Block::new(kind, text)));
    });
}

/// Adds a sub-page at the end of `parent_id`, filled with `blocks`.
fn add_sub_page(
    workspace: &mut Workspace,
    parent_id: DocumentId,
    icon: &str,
    title: &str,
    blocks: &[(BlockKind, &str)],
) -> DocumentId {
    let last_block = workspace
        .open_page(parent_id)
        .expect("the parent was just created")
        .blocks
        .len()
        - 1;
    let sub_page_id = workspace
        .create_sub_page(parent_id, last_block, title)
        .expect("the parent was just created");
    fill_page(workspace, sub_page_id, icon, blocks);
    sub_page_id
}

/// Writes the welcome pages into `workspace` (a new, empty one): a short
/// tour of what Atelier can do, as editable pages. Returns the welcome
/// page.
pub fn fill_welcome(workspace: &mut Workspace) -> DocumentId {
    use BlockKind::*;

    let welcome_page = workspace.create_page("Welcome to Atelier");
    fill_page(
        workspace,
        welcome_page,
        "👋",
        &[
            (
                Paragraph,
                "Atelier is a native workspace for notes, databases and whiteboards. Your pages are saved on this computer, encrypted, as you type, and everything works from the keyboard.",
            ),
            (Heading2, "Try it"),
            (Todo { checked: false }, "Type \"/\" to open the block menu"),
            (
                Todo { checked: false },
                "Type \"@\" to mention a page, or to add a date: try \"@tomorrow\" or \"@remind me at 5pm\"",
            ),
            (
                Todo { checked: false },
                "Press ⌘K to search every page, database and whiteboard by title and by content",
            ),
            (
                Todo { checked: false },
                "Open the pages below, then go back with ⌘[ or a two-finger swipe",
            ),
            (
                Todo { checked: false },
                "Open the Settings with ⌘, and search them: Appearance, colours, backups…",
            ),
            (Heading2, "What you can do"),
            (
                Bulleted,
                "Write with blocks: headings, lists, to-dos, toggles, callouts, code, images, files and equations",
            ),
            (
                Bulleted,
                "Nest pages in pages, and move, duplicate or delete anything, with undo for all of it",
            ),
            (
                Bulleted,
                "Keep databases as a table, a gallery or a board, with sorts, filters, many kinds of properties, and views you can show inside any page",
            ),
            (
                Bulleted,
                "Copy rows and paste them into another database, or lock a database so its properties and views stay as they are",
            ),
            (
                Bulleted,
                "Lay out ideas freely on whiteboards, with cards you can move around",
            ),
            (
                Bulleted,
                "Put dates in your text: click one to change it, give it an end date, or add a reminder that rings",
            ),
            (
                Bulleted,
                "Bring your notes from Notion: Settings › Import takes an HTML export (.zip), with pages, databases, rows, sorts and column widths",
            ),
            (
                Bulleted,
                "Back up automatically, and export every page as Markdown or HTML to read it without Atelier",
            ),
            (Heading2, "Pages"),
        ],
    );
    add_sub_page(
        workspace,
        welcome_page,
        "✨",
        "What's new",
        &[
            (
                Bulleted,
                "A date panel: a calendar, an optional time, an end date and a reminder, opened by a click on any date",
            ),
            (
                Bulleted,
                "Reminders: \"@remind me tomorrow at 9am\", or add one from the date panel. They show as notifications on macOS; Linux doesn't ring yet",
            ),
            (
                Bulleted,
                "A better Notion import: sorts, the order of the columns and their widths come with each database",
            ),
            (
                Bulleted,
                "Settings and the list of keyboard shortcuts have a search field, and the shortcuts are sorted in clearer sections",
            ),
            (
                Bulleted,
                "The search shows what you are searching in a coloured chip: blue for pages, green for databases, purple for whiteboards",
            ),
            (
                Bulleted,
                "Copy rows into another database, and lock a database against changes to its properties and views",
            ),
            (
                Bulleted,
                "Two-finger swipes on the trackpad go back and forward between pages (macOS)",
            ),
        ],
    );
    add_sub_page(
        workspace,
        welcome_page,
        "⌨️",
        "Keyboard shortcuts",
        &[
            (
                Paragraph,
                "Every shortcut is listed, as you type it on your keyboard, in Settings › Keyboard shortcuts. Type a word in its search field to find one.",
            ),
            (Heading3, "The ones to start with"),
            (
                Bulleted,
                "⌘K searches, and runs commands (type \"cmd\", then Tab)",
            ),
            (Bulleted, "⌘/ opens the block menu on the selected blocks"),
            (
                Bulleted,
                "⌘⌥1 to ⌘⌥7 turn a block into a heading, a list, a to-do or a toggle",
            ),
            (
                Bulleted,
                "⌘B, ⌘I, ⌘U, ⌘E style the selected text; ⌘K links it",
            ),
            (
                Bulleted,
                "Tab nests a block under the one above, ⇧Tab moves it back",
            ),
            (Bulleted, "⌘⇧↑ and ⌘⇧↓ move the selected blocks"),
            (Bulleted, "⌘[ and ⌘] go back and forward between pages"),
            (Bulleted, "⌘, opens the Settings, and ⌘S hides the sidebar"),
            (
                Paragraph,
                "Markdown shortcuts work as you type: \"# \", \"- \", \"1. \", \"[] \", \"> \" or \"---\" at the start of a line, and **bold**, *italic*, ~~strikethrough~~ or `code` around text.",
            ),
        ],
    );
    let block_types = add_sub_page(
        workspace,
        welcome_page,
        "🧱",
        "Block types",
        &[
            (
                Paragraph,
                "Type \"#\", \"-\", \"1.\", \"[]\", \">\", \"|\" or a quote then a space at the start of a line, or \"---\" for a divider.",
            ),
            (Heading4, "A few of them"),
            (
                Toggle { open: false },
                "A toggle list: click its arrow (or ⌘Enter) to open it",
            ),
            (Paragraph, "Hidden inside the toggle until you open it."),
            (
                Bulleted,
                "Tab nests a list item under the one above, ⇧Tab moves it back",
            ),
            (Bulleted, "Lists nest too, and their bullets change shape"),
            (
                Callout,
                "A callout, to make a note stand out. Type \"/callout\" to add one.",
            ),
            (
                ToggleHeading4 { open: false },
                "A toggle heading: a heading that folds what's under it",
            ),
            (Paragraph, "Hidden under the heading until you open it."),
            (Divider, ""),
            (
                Quote,
                "Performance is part of design: a sluggish interaction is a UI bug.",
            ),
            (Paragraph, "Pages can hold pages too:"),
        ],
    );
    // Nest the toggle's content inside it, and one bullet under another.
    workspace.edit_page(block_types, |page| {
        if let Some(toggle) = page
            .blocks
            .iter()
            .position(|block| matches!(block.kind, Toggle { .. }))
        {
            page.blocks[toggle + 1].depth = 1;
            page.blocks[toggle + 2].depth = 1;
            page.blocks[toggle + 3].depth = 2;
        }
        if let Some(toggle_heading) = page
            .blocks
            .iter()
            .position(|block| matches!(block.kind, ToggleHeading4 { .. }))
        {
            page.blocks[toggle_heading + 1].depth = 1;
        }
    });
    add_sub_page(
        workspace,
        block_types,
        "📎",
        "A page inside a page",
        &[(
            Paragraph,
            "The breadcrumb at the top shows where you are. Click a part of it to go up.",
        )],
    );
    workspace.edit_page(welcome_page, |page| {
        page.blocks.extend([
            Block::new(Heading3, "Not there yet"),
            Block::new(Numbered, "Favourites in the sidebar"),
            Block::new(Numbered, "Syncing between your devices"),
            Block::new(Numbered, "Unlocking with Touch ID (needs a signed app)"),
            Block::new(Numbered, "Reminders that ring on Linux"),
        ]);
    });

    fill_reading_list(workspace);

    let inbox = workspace.create_page("Inbox");
    fill_page(
        workspace,
        inbox,
        "📥",
        &[(Paragraph, "Quick notes go here.")],
    );

    debug_assert_eq!(workspace.validate(), Ok(()));
    welcome_page
}

/// The ids of the options of a select, multi-select or status property, in
/// their order.
pub(crate) fn option_ids(
    workspace: &Workspace,
    database_id: DocumentId,
    property: PropertyId,
) -> Vec<atelier_core::SelectOptionId> {
    workspace
        .database(database_id)
        .and_then(|database| database.source().property(property))
        .map(|property| property.kind.option_ids())
        .unwrap_or_default()
}

/// Adds a "Reading list" database at the top level: a few books with every
/// kind of value, to show what a database table looks like. Returns it.
pub fn fill_reading_list(workspace: &mut Workspace) -> DocumentId {
    use PropertyValue::*;

    let books = workspace.create_database("Reading list");
    workspace.edit_page(books, |page| page.icon = Some(PageIcon::emoji("📚")));
    let add = |workspace: &mut Workspace, name: &str, kind: PropertyType| {
        workspace
            .add_property(books, name, kind)
            .expect("the reading list is a database")
    };
    let author = add(workspace, "Author", PropertyType::Text);
    let status = add(
        workspace,
        "Status",
        PropertyType::status_with_default_options(),
    );
    let genres = add(
        workspace,
        "Genres",
        PropertyType::MultiSelect {
            options: vec![
                SelectOption::new("Novel", OptionColor::Purple),
                SelectOption::new("Science fiction", OptionColor::Blue),
                SelectOption::new("Classic", OptionColor::Brown),
                SelectOption::new("Essay", OptionColor::Green),
            ],
        },
    );
    let rating = add(
        workspace,
        "Rating",
        PropertyType::Number {
            format: NumberFormat::default(),
        },
    );
    let price = add(
        workspace,
        "Price",
        PropertyType::Number {
            format: NumberFormat {
                style: NumberStyle::Currency(Currency::Euro),
                decimal_places: Some(2),
            },
        },
    );
    let owned = add(workspace, "Owned", PropertyType::Checkbox);
    let link = add(workspace, "Link", PropertyType::Url);

    let statuses = option_ids(workspace, books, status);
    let (not_started, in_progress, done) = (statuses[0], statuses[1], statuses[2]);
    let genre_ids = option_ids(workspace, books, genres);
    let (novel, science_fiction, classic, essay) =
        (genre_ids[0], genre_ids[1], genre_ids[2], genre_ids[3]);

    let rows = [
        (
            "Dune",
            "Frank Herbert",
            done,
            vec![novel, science_fiction],
            Some(5.0),
            9.9,
            true,
        ),
        (
            "Emma",
            "Jane Austen",
            in_progress,
            vec![novel, classic],
            Some(4.0),
            7.5,
            true,
        ),
        (
            "The Left Hand of Darkness",
            "Ursula K. Le Guin",
            not_started,
            vec![novel, science_fiction],
            None,
            11.0,
            false,
        ),
        (
            "Sapiens",
            "Yuval Noah Harari",
            not_started,
            vec![essay],
            None,
            12.5,
            false,
        ),
    ];
    for (title, author_name, book_status, book_genres, book_rating, book_price, is_owned) in rows {
        let row = workspace
            .add_database_row(books, title)
            .expect("the reading list is a database");
        let mut set = |property, value| {
            workspace
                .set_property_value(row, property, value)
                .expect("the sample values fit their properties");
        };
        set(author, Text(author_name.to_string()));
        set(status, Status(book_status));
        set(genres, MultiSelect(book_genres));
        if let Some(book_rating) = book_rating {
            set(rating, Number(book_rating));
        }
        set(price, Number(book_price));
        set(owned, Checkbox(is_owned));
        if title == "Dune" {
            set(link, Url("en.wikipedia.org/wiki/Dune_(novel)".to_string()));
        }
    }
    books
}

/// A workspace with one page of `block_count` blocks of mixed types, each
/// with a sentence long enough to wrap.
pub fn bench(block_count: usize) -> (Workspace, DocumentId) {
    let mut workspace = Workspace::new();
    let bench_page = workspace.create_page(format!("Benchmark: {block_count} blocks"));
    let kinds = [
        BlockKind::Heading2,
        BlockKind::Paragraph,
        BlockKind::Bulleted,
        BlockKind::Bulleted,
        BlockKind::Todo { checked: false },
        BlockKind::Paragraph,
    ];
    workspace.edit_page(bench_page, |page| {
        // Drop the empty paragraph that a new page has under its title.
        page.blocks.truncate(1);
        for block_number in 0..block_count {
            page.blocks.push(Block::new(
                kinds[block_number % kinds.len()],
                format!("Block {block_number} — Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."),
            ));
        }
    });
    (workspace, bench_page)
}

// --- Stress test ---------------------------------------------------------------

/// How many pages the stress workspace holds, besides its huge pages.
const STRESS_PAGE_COUNT: usize = 2_000;

/// How deep sub-pages go in the stress workspace (a top-level page is at
/// depth 0).
const STRESS_MAX_DEPTH: usize = 6;

/// Huge pages of the stress workspace: their number of blocks, and after how
/// many ordinary pages they are created (so they land at various depths).
const STRESS_HUGE_PAGES: [(usize, usize); 2] = [(10_000, 300), (20_000, 1_200)];

/// Number of blocks of the huge top-level page, the easiest to find.
const STRESS_HUGE_TOP_LEVEL_BLOCKS: usize = 50_000;

/// Words used to write the generated text.
const STRESS_WORDS: [&str; 24] = [
    "atelier", "notes", "idea", "draft", "page", "block", "garden", "river", "orbit", "pixel",
    "travel", "kyoto", "recipe", "budget", "sketch", "meeting", "review", "plan", "mountain",
    "coffee", "design", "music", "reading", "weekend",
];

/// A tiny random number generator with a fixed seed: the stress workspace is
/// the same at every launch, so measurements can be compared. (Xorshift: a
/// few lines, no dependency; not for anything that needs real randomness.)
pub(crate) struct StressRandom(pub(crate) u64);

impl StressRandom {
    /// A number in `0..upper_bound`.
    pub(crate) fn below(&mut self, upper_bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % upper_bound as u64) as usize
    }

    /// A sentence of a few random words.
    pub(crate) fn sentence(&mut self) -> String {
        let word_count = 4 + self.below(24);
        let words: Vec<&str> = (0..word_count)
            .map(|_| STRESS_WORDS[self.below(STRESS_WORDS.len())])
            .collect();
        words.join(" ")
    }

    /// A block of a random type, with a sentence when the type holds text.
    /// Most blocks are paragraphs and list items, as in real notes.
    fn block(&mut self) -> Block {
        use BlockKind::*;
        let kind = match self.below(20) {
            0..=7 => Paragraph,
            8..=10 => Bulleted,
            11 => Numbered,
            12 => Todo {
                checked: self.below(2) == 0,
            },
            13 => Heading2,
            14 => Heading3,
            15 => Quote,
            16 => Callout,
            17 => Toggle { open: true },
            18 => Divider,
            _ => Heading4,
        };
        let text = if kind.has_text() {
            self.sentence()
        } else {
            String::new()
        };
        Block::new(kind, text)
    }
}

/// A big workspace, to see how the app behaves with a lot of content:
///
/// - 2,000 pages in a tree up to 6 levels deep, each with 5 to 150 blocks;
/// - huge pages of 10,000 and 20,000 blocks hidden in the tree, and one of
///   50,000 blocks at the top level;
/// - a "Stress test" page, opened first, that explains what is there.
///
/// It is generated with a fixed seed, so it is the same at every launch. The
/// time to build it is printed (see the `perf` module).
pub fn stress() -> (Workspace, DocumentId) {
    let build_started = Instant::now();
    let mut random = StressRandom(0x5eed_a7e1_1e12_0001);
    let mut workspace = Workspace::new();

    let start_page = workspace.create_page("Stress test");
    fill_page(
        &mut workspace,
        start_page,
        "🧪",
        &[
            (
                BlockKind::Paragraph,
                "A generated workspace to measure performance. Timings are printed in the terminal.",
            ),
            (
                BlockKind::Bulleted,
                "2,000 pages in the sidebar, up to 6 levels deep, 5 to 150 blocks each",
            ),
            (
                BlockKind::Bulleted,
                "\"Huge page: 50,000 blocks\" at the top level of the sidebar",
            ),
            (
                BlockKind::Bulleted,
                "Two more huge pages (10,000 and 20,000 blocks) hidden in the tree",
            ),
        ],
    );
    let huge_page = workspace.create_page("Huge page: 50,000 blocks");
    workspace.edit_page(huge_page, |page| {
        page.icon = Some(PageIcon::emoji("🐘"));
        page.blocks.truncate(1);
        page.blocks
            .extend((0..STRESS_HUGE_TOP_LEVEL_BLOCKS).map(|_| random.block()));
    });

    // Pages that can receive sub-pages, with their depth. Huge pages never
    // do: adding a sub-page edits the parent, and copying a huge parent
    // 2,000 times would measure the generator, not the app.
    let mut possible_parents: Vec<(DocumentId, usize)> = Vec::new();
    let mut total_blocks = STRESS_HUGE_TOP_LEVEL_BLOCKS + 5;
    for page_number in 0..STRESS_PAGE_COUNT {
        let huge_block_count = STRESS_HUGE_PAGES
            .iter()
            .find(|&&(_, created_after)| created_after == page_number)
            .map(|&(block_count, _)| block_count);
        // About one page in fifty starts a new branch at the top level.
        let parent = if possible_parents.is_empty() || random.below(50) == 0 {
            None
        } else {
            Some(possible_parents[random.below(possible_parents.len())])
        };
        let title = match huge_block_count {
            Some(block_count) => format!("Huge page: {block_count} blocks"),
            None => format!("Page {page_number}: {}", random.sentence()),
        };
        let (page_id, depth) = match parent {
            None => (workspace.create_page(title), 0),
            Some((parent_id, parent_depth)) => {
                let last_block = workspace
                    .open_page(parent_id)
                    .expect("parents are pages of the workspace")
                    .blocks
                    .len()
                    - 1;
                let page_id = workspace
                    .create_sub_page(parent_id, last_block, title)
                    .expect("parents are pages of the workspace");
                (page_id, parent_depth + 1)
            }
        };
        let block_count = huge_block_count.unwrap_or_else(|| 5 + random.below(146));
        total_blocks += block_count;
        workspace.edit_page(page_id, |page| {
            page.icon = Some(PageIcon::emoji(if huge_block_count.is_some() {
                "🐘"
            } else {
                "📄"
            }));
            page.blocks.truncate(1);
            page.blocks.extend((0..block_count).map(|_| random.block()));
        });
        if huge_block_count.is_none() && depth < STRESS_MAX_DEPTH {
            possible_parents.push((page_id, depth));
        }
    }

    debug_assert_eq!(workspace.validate(), Ok(()));
    perf::report(
        &format!(
            "stress workspace built ({} pages, {total_blocks} blocks)",
            workspace.document_count()
        ),
        build_started.elapsed(),
    );
    (workspace, start_page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles_under(workspace: &mut Workspace, page: DocumentId) -> Vec<String> {
        let sub_pages: Vec<DocumentId> = workspace
            .open_page(page)
            .unwrap()
            .blocks
            .iter()
            .filter_map(|block| match block.kind {
                BlockKind::Page { page } => Some(page),
                _ => None,
            })
            .collect();
        sub_pages
            .into_iter()
            .filter_map(|page| workspace.info(page).map(|info| info.title.clone()))
            .collect()
    }

    #[test]
    fn the_welcome_page_leads_to_whats_new_the_shortcuts_and_the_block_types() {
        let mut workspace = Workspace::new();
        let welcome = fill_welcome(&mut workspace);
        let titles = titles_under(&mut workspace, welcome);
        for expected in ["What's new", "Keyboard shortcuts", "Block types"] {
            assert!(titles.iter().any(|title| title == expected), "{expected}");
        }
        assert_eq!(workspace.validate(), Ok(()));
    }

    #[test]
    fn the_welcome_page_no_longer_calls_the_app_a_prototype() {
        let mut workspace = Workspace::new();
        let welcome = fill_welcome(&mut workspace);
        let text: String = workspace
            .open_page(welcome)
            .unwrap()
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("prototype"));
        assert!(text.contains("reminder"), "the reminders are introduced");
    }
}
