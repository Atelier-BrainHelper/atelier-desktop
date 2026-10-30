//! The demo pages shown at launch, and a generated page for benchmarks.
//!
//! This text is shown to the user, so it is in English (the app ships in
//! English first).

use atelier_core::{Block, BlockKind, DocumentId, Workspace};

/// Returns the demo workspace and the page to open first: the welcome page,
/// or, when the app is started with `--bench <n>`, a page of `n` generated
/// blocks to measure how smooth the editor stays on a big document (10,000
/// blocks if `n` is missing).
pub fn workspace_from_args() -> (Workspace, DocumentId) {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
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
            Block::new(Numbered, "Selection across blocks, undo / redo"),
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
