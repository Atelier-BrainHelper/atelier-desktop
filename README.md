# atelier-desktop

The desktop app of [Atelier](../docs/README.md), a free, native, local-first
alternative to Notion. macOS first, then Linux (Wayland) and Windows.

Built with [GPUI](https://gpui.rs), the UI framework of the Zed editor. All
the editing logic lives in `atelier-core`; this app handles input and drawing.

## Requirements

- Stable Rust (1.85+).
- `atelier-core` cloned **next to** this repository, in `../core`.
- On macOS, the Command Line Tools are enough (Metal shaders are compiled at
  launch with the `runtime_shaders` feature).

## Running

```bash
cargo run                                 # launch the app
cargo run --release -- --bench 10000      # big generated page, release build
scripts/check.sh                          # everything that must pass before a commit
```

## Branches

- `proto`: day-to-day work during prototyping.
- `main`: releases only, tagged `vX.Y.Z`.
