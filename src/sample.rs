//! The demo pages shown at launch, and generated workspaces to measure
//! performance (`--bench`, `--stress`).
//!
//! This text is shown to the user, so it is in English (the app ships in
//! English first).

use std::time::Instant;

use atelier_core::{Block, BlockKind, DocumentId, Workspace};

use crate::perf;

/// Returns the demo workspace and the page to open first:
///
/// - the welcome page by default;
/// - with `--bench <n>`, a page of `n` generated blocks, to measure how
///   smooth the editor stays on a big document (10,000 blocks if `n` is
///   missing);
/// - with `--stress`, a big generated workspace (see [`stress`]).
pub fn workspace_from_args() -> (Workspace, DocumentId) {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--stress" {
            return stress();
        }
        if arg == "--bench" {
            let block_count = args
                .next()
                .and_then(|count| count.parse().ok())
                .unwrap_or(10_000);
            return bench(block_count);
        }
    }
    welcome()
}

/// Replaces the content of a page (everything under its title) with
/// `blocks`, and sets its icon.
fn fill_page(
    workspace: &mut Workspace,
    page_id: DocumentId,
    icon: &str,
    blocks: &[(BlockKind, &str)],
) {
    workspace.edit_page(page_id, |page| {
        page.icon = Some(icon.to_string());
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

/// A short tour of what the prototype can do, written as editable pages: a
/// welcome page with two sub-pages (one of them with its own sub-page), and
/// an inbox.
fn welcome() -> (Workspace, DocumentId) {
    use BlockKind::*;
    let mut workspace = Workspace::new();

    let welcome_page = workspace.create_page("Welcome to Atelier");
    fill_page(
        &mut workspace,
        welcome_page,
        "👋",
        &[
            (
                Paragraph,
                "Phase 0 prototype: a native block editor, written in Rust with GPUI. Everything you see can be edited with the keyboard.",
            ),
            (Heading2, "Try it"),
            (
                Todo { checked: true },
                "Type text, with accents, emoji 👍🏽 and Japanese input (IME)",
            ),
            (Todo { checked: false }, "Type \"/\" to open the block menu"),
            (
                Todo { checked: false },
                "Type \"/page\" to create a sub-page, then rename it",
            ),
            (
                Todo { checked: false },
                "Open the pages below, then go back with ← or ⌘[",
            ),
            (Heading2, "Pages"),
        ],
    );
    add_sub_page(
        &mut workspace,
        welcome_page,
        "⌨️",
        "Keyboard shortcuts",
        &[
            (
                Bulleted,
                "Enter splits the block; on an empty list item, it turns back into text",
            ),
            (
                Bulleted,
                "Backspace at the start of a block: removes its type, then merges it with the block above",
            ),
            (
                Bulleted,
                "Backspace under a page block jumps over it: pages are never deleted by accident",
            ),
            (
                Bulleted,
                "⌘⌥0 to ⌘⌥7: Text, Heading 1-3, To-do, Bullets, Numbers, Toggle",
            ),
            (Bulleted, "⌘Enter ticks or unticks a to-do"),
            (Bulleted, "⌘[ and ⌘] go back and forward between pages"),
            (
                Bulleted,
                "⌘Z / ⌘⇧Z undo and redo, even a deleted page (\"…\" in the sidebar)",
            ),
            (
                Bulleted,
                "⌥← / ⌥→ by word, ⌘← / ⌘→ start and end of block, double and triple click",
            ),
            (
                Bulleted,
                "⌥⌫ deletes the previous word, ⌘⌫ everything before the cursor in the block",
            ),
        ],
    );
    let block_types = add_sub_page(
        &mut workspace,
        welcome_page,
        "🧱",
        "Block types",
        &[
            (
                Paragraph,
                "Type \"#\", \"-\", \"1.\", \"[]\", \">\", \"|\" or a quote then a space at the start of a line, or \"---\" for a divider.",
            ),
            (Heading4, "A few of them"),
            (Toggle, "A toggle list (folding comes with nested blocks)"),
            (
                Callout,
                "A callout, to make a note stand out. Type \"/callout\" to add one.",
            ),
            (Divider, ""),
            (
                Quote,
                "Performance is part of design: a sluggish interaction is a UI bug.",
            ),
            (Paragraph, "Pages can hold pages too:"),
        ],
    );
    add_sub_page(
        &mut workspace,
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
            Block::new(
                Numbered,
                "Selection across blocks, a trash for deleted pages",
            ),
            Block::new(Numbered, "Drag and drop blocks, nesting (Tab)"),
            Block::new(Numbered, "Inline formatting (bold, italic, links)"),
            Block::new(Numbered, "Saving: pages live in memory until you quit"),
        ]);
    });

    let inbox = workspace.create_page("Inbox");
    fill_page(
        &mut workspace,
        inbox,
        "📥",
        &[(Paragraph, "Quick notes go here.")],
    );

    debug_assert_eq!(workspace.validate(), Ok(()));
    (workspace, welcome_page)
}

/// A workspace with one page of `block_count` blocks of mixed types, each
/// with a sentence long enough to wrap.
fn bench(block_count: usize) -> (Workspace, DocumentId) {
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
struct StressRandom(u64);

impl StressRandom {
    /// A number in `0..upper_bound`.
    fn below(&mut self, upper_bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % upper_bound as u64) as usize
    }

    /// A sentence of a few random words.
    fn sentence(&mut self) -> String {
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
            17 => Toggle,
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
fn stress() -> (Workspace, DocumentId) {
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
        page.icon = Some("🐘".to_string());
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
            page.icon = Some(
                if huge_block_count.is_some() {
                    "🐘"
                } else {
                    "📄"
                }
                .to_string(),
            );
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
