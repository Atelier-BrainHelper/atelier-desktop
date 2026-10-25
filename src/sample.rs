//! The demo page shown at launch, and a generated page for benchmarks.
//!
//! This text is shown to the user, so it is in English (the app ships in
//! English first).

use atelier_core::{Block, BlockKind, Page};

/// Returns the welcome page, or, when the app is started with
/// `--bench <n>`, a page of `n` generated blocks to measure how smooth the
/// editor stays on a big document (10,000 blocks if `n` is missing).
pub fn page_from_args() -> Page {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--bench" {
            let n = args.next().and_then(|n| n.parse().ok()).unwrap_or(10_000);
            return bench(n);
        }
    }
    welcome()
}

/// A short tour of what the prototype can do, written as editable blocks.
fn welcome() -> Page {
    use BlockKind::*;
    let blocks = [
        (Title, "Welcome to Atelier"),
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
            "Type \"#\", \"-\", \"1.\", \"[]\" or \">\" then a space at the start of a line",
        ),
        (Todo { checked: false }, "Type \"---\" for a divider"),
        (Heading2, "Shortcuts"),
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
            "⌘⌥0 to ⌘⌥7: Text, Heading 1-3, To-do, Bullets, Numbers, Toggle",
        ),
        (Bulleted, "⌘Enter ticks or unticks a to-do"),
        (
            Bulleted,
            "⌥← / ⌥→ by word, ⌘← / ⌘→ start and end of block, double and triple click",
        ),
        (Heading4, "New block types"),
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
        (Heading3, "Not there yet"),
        (Numbered, "Selection across blocks, undo / redo"),
        (Numbered, "Drag and drop blocks, nesting (Tab)"),
        (Numbered, "Inline formatting (bold, italic, links)"),
        (
            Numbered,
            "Virtualization for very large pages (try --bench 10000)",
        ),
    ];
    Page {
        blocks: blocks
            .into_iter()
            .map(|(kind, text)| Block::new(kind, text))
            .collect(),
    }
}

/// `n` blocks of mixed types, each with a sentence long enough to wrap.
fn bench(n: usize) -> Page {
    let mut page = Page::new(format!("Benchmark: {n} blocks"));
    // Drop the empty paragraph that `Page::new` adds after the title.
    page.blocks.pop();
    let kinds = [
        BlockKind::Heading2,
        BlockKind::Paragraph,
        BlockKind::Bulleted,
        BlockKind::Bulleted,
        BlockKind::Todo { checked: false },
        BlockKind::Paragraph,
    ];
    for i in 0..n {
        let kind = kinds[i % kinds.len()];
        page.blocks.push(Block::new(
            kind,
            format!("Block {i} — Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."),
        ));
    }
    page
}
