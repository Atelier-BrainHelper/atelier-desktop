# atelier-desktop

The desktop app of [Atelier](../atelier-docs/README.md), a free, native, local-first
alternative to Notion. macOS first, then Linux (Wayland and X11) and Windows.

Built with [GPUI](https://gpui.rs), the UI framework of the Zed editor, taken
from Zed's repository at a pinned commit (see ADR 0006 in the docs
repository). The interface uses the free Inter font, shipped in
`assets/fonts/`. All the editing logic lives in `atelier-core`; this app
handles input and drawing.

## Getting the code

The three repositories are cloned side by side: the app builds the core from
`../atelier-core`.

```bash
mkdir Atelier && cd Atelier
git clone git@github.com:Atelier-BrainHelper/atelier-core.git
git clone git@github.com:Atelier-BrainHelper/atelier-desktop.git
git clone git@github.com:Atelier-BrainHelper/atelier-docs.git
cd atelier-desktop
git -C ../atelier-core switch proto && git -C ../atelier-docs switch proto && git switch proto
```

Work happens on `proto`; `main` only holds releases.

## Requirements

- **Rust**, recent stable, installed with [rustup](https://rustup.rs) (GPUI
  from Zed's repository follows the latest releases). The first build
  downloads Zed's repository and takes a while.
- **macOS**: the Command Line Tools are enough (`xcode-select --install`);
  Metal shaders are compiled at launch.
- **Linux**: a C compiler and the development files of the window system,
  fonts, Vulkan and OpenSSL (SQLCipher, which encrypts the workspace, uses
  OpenSSL on Linux). On Debian or Ubuntu:

  ```bash
  sudo apt install build-essential cmake clang pkg-config libssl-dev \
      libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
      libglib2.0-dev libvulkan1 mesa-vulkan-drivers
  ```

  On Fedora: `gcc gcc-c++ cmake clang openssl-devel fontconfig-devel
  wayland-devel libxkbcommon-x11-devel libxcb-devel glib2-devel
  vulkan-loader`. On Arch: `base-devel cmake clang openssl fontconfig wayland
  libxkbcommon-x11 libxcb glib2 vulkan-icd-loader`. If a build still misses a
  library, Zed's own script installs everything Zed needs (a superset):
  `script/linux` in Zed's repository, also in Cargo's copy of it
  (`~/.cargo/git/checkouts/zed-*/*/script/linux`).

  The workspace key goes into the **Secret Service** (GNOME Keyring, or
  KWallet with its Secret Service enabled). Without one running, use
  `--insecure-dev-keys` (see below).

## Running

Arguments go after `--` with `cargo run`. Release builds (`--release`) are
much faster: use them to judge speed.

```bash
cargo run                                   # your workspace (opened, or created on first launch)
cargo run --release                         # the same, optimized
scripts/run.sh                              # the same, signed on macOS (see below)
```

### Options

| Option | What it does |
|---|---|
| *(none)* | Opens your workspace from the app's data folder (see [Your workspace](#your-workspace)), or creates one on first launch, with the welcome pages and a recovery phrase to note down. |
| `--workspace <folder>` | Opens (or creates) the workspace in another folder, for example a throwaway one: `--workspace /tmp/try`. |
| `--insecure-dev-keys` | Keeps the workspace key in a plain file of the workspace folder (`insecure-dev-keys/`) instead of the system keychain. **Not secure**: for tests, scripts, and Linux without a Secret Service. Use it with `--workspace` on a throwaway folder. |
| `--bench [block count]` | A page of generated blocks (10,000 by default) in memory, nothing saved: `--bench 50000`. For speed checks, in a release build. |
| `--stress` | A big generated workspace in memory, nothing saved: 2,000 pages up to 6 levels deep, pages of 10,000, 20,000 and 50,000 blocks, and a "Stress test" page that explains it. Prints timings. |
| `--timings` | Prints timings in the terminal: time to the first frame, to open a page, to show a key… |
| `--typing-test` | Types by itself, like a fast typist, then prints how long keys took to handle and to show, and how long saves took. Use it on a throwaway workspace: `--workspace /tmp/try --typing-test`. |
| `--scroll-test` | Scrolls the open page by itself, then prints how regular the frames were. Pairs with `--bench`. |

Options combine, for example:

```bash
cargo run -- --workspace /tmp/try --insecure-dev-keys
cargo run --release -- --bench 10000 --scroll-test
cargo run --release -- --workspace /tmp/try --insecure-dev-keys --typing-test --timings
```

### Prototypes (examples)

```bash
cargo run --release --example motion      # animations (springs)
cargo run --release --example whiteboard  # infinite canvas: draw, pan, pinch
cargo run --release --example fonts       # compares the bundled fonts
```

### Signed builds on macOS: `scripts/run.sh`

`cargo build` gives the app a new signature at every rebuild, and the macOS
Keychain then asks for the Mac's password again. `scripts/run.sh` builds,
signs with a local certificate, and runs: one "Always Allow" is enough.
Once per Mac, create a code-signing certificate in Keychain Access
(Certificate Assistant › Create a Certificate, type "Code Signing") and put
its name in `~/.zshrc`:

```bash
export ATELIER_SIGNING_IDENTITY="<the certificate's name>"
```

Then use it like `cargo run`, with the same options (`--release` first):

```bash
scripts/run.sh --release --workspace /tmp/try
```

On Linux and Windows it runs the app without signing.

## Your workspace

Without `--workspace`, the app uses the first workspace of its data folder:

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/Atelier/workspaces/<id>/` |
| Linux | `$XDG_DATA_HOME/atelier/workspaces/<id>/`, usually `~/.local/share/atelier/workspaces/<id>/` |
| Windows | `%APPDATA%\Atelier\workspaces\<id>\` |

A workspace folder holds `workspace.db` (the pages, encrypted with
SQLCipher), `keys` (the workspace key, locked by the recovery phrase) and
`workspace.lock` (only one app opens it at a time). The key itself stays in
the system keychain (macOS Keychain, Secret Service, Windows Credential
Manager), under the service "Atelier", entry `workspace-<id>`. Copying the
folder to another computer works: the app asks for the recovery phrase
there.

**Starting over** (a workspace from an older prototype can't be opened, see
ADR 0009): move the folder away rather than deleting it, and the next launch
creates a new workspace.

```bash
mv ~/Library/Application\ Support/Atelier/workspaces/<id> ~/Desktop/atelier-old-workspace
```

## Checks

```bash
scripts/check.sh    # formatting, lints (warnings are errors), every test: before every commit
cargo test          # the tests only, UI tests included
```

## Branches

- `proto`: day-to-day work during prototyping.
- `main`: releases only, tagged `vX.Y.Z`.
