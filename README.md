# atelier-desktop

The desktop app of [Atelier](../docs/README.md), a free, native, local-first
alternative to Notion. macOS first, then Linux (Wayland) and Windows.

Built with [GPUI](https://gpui.rs), the UI framework of the Zed editor, taken
from Zed's repository at a pinned commit (see ADR 0006 in the docs
repository). The interface uses the free Inter font, shipped in
`assets/fonts/`. All the editing logic lives in `atelier-core`; this app
handles input and drawing.

## Requirements

- Recent stable Rust (GPUI from Zed's repository follows the latest
  releases). The first build downloads Zed's repository and takes a while.
- `atelier-core` cloned **next to** this repository, in `../core`.
- On macOS, the Command Line Tools are enough (Metal shaders are compiled at
  launch with the `runtime_shaders` feature).

## Running

```bash
cargo run                                 # launch the app (opens or creates your workspace)
cargo run -- --workspace /tmp/try         # a throwaway workspace in another folder
cargo run -- --workspace /tmp/try --insecure-dev-keys   # key in a plain file: scripts and tests only
cargo run --release -- --bench 10000      # big generated page, release build
cargo run --release -- --stress           # 2,000 nested pages and huge pages, with timings
cargo run --release -- --workspace /tmp/try --typing-test   # types by itself, prints key and save timings
cargo run --release --example motion      # animation prototype (springs)
cargo run --release --example whiteboard  # whiteboard prototype
cargo run --release --example fonts       # compares the bundled fonts
scripts/check.sh                          # everything that must pass before a commit
```

## Branches

- `proto`: day-to-day work during prototyping.
- `main`: releases only, tagged `vX.Y.Z`.
