<p align="center">
  <img src="assets/app-icon/icon-1024.png" alt="Atelier's icon" width="112">
</p>

<h1 align="center">Atelier</h1>

<p align="center">
  Pages, databases and whiteboards in a native app that works entirely on
  your computer, encrypted, without an account.
</p>

<p align="center">
  <a href="https://github.com/atelier-workspace/atelier-desktop/releases">Download</a>
  ·
  <a href="https://github.com/atelier-workspace/atelier-desktop/issues">Report a problem</a>
  ·
  <a href="DEVELOPING.md">Build it yourself</a>
</p>

> **Early alpha.** Atelier is a prototype used every day by the people who
> build it. Things change from one version to the next, and some features
> are still missing. Keep a copy of anything you can't afford to lose.

## What it is

Atelier is a place for your notes and your knowledge: write pages, organise
them in databases, and lay them out on whiteboards. Its principles:

- **Native.** Written in Rust, drawn on the GPU: no browser inside, quick
  to open, light on memory.
- **Local-first.** Everything works offline, without an account or a
  server. Your workspace is a folder on your computer.
- **Encrypted.** The workspace is encrypted on your device, with a key
  kept in the system keychain and a recovery phrase only you hold.
- **For individuals.** Made for one person's notes and projects, not for a
  company's intranet.
- **Never lose anything.** Saved as you type, safe if the app or the
  computer crashes, backed up every day, and exportable to Markdown, CSV
  and HTML that open without Atelier.

## What you can do today

- **Pages** made of blocks: headings, lists, to-dos, toggles, quotes,
  callouts, code, equations, images and files, with mentions and backlinks between pages.
- **Databases** with properties, and table, board and gallery views, with
  sorts and filters; inside a page or on their own.
- **Whiteboards** that hold pages and databases as cards you move around.
- **Search** across titles and content, and a command palette (⌘K).
- **A keyboard for everything**: shortcuts that follow your keyboard
  layout, a block menu from the keyboard, Markdown shortcuts while typing.
- **Import** a workspace exported from Notion, **export** to Markdown or
  HTML, **back up** and restore.
- **Updates** inside the app, signed, with your workspace upgraded safely.

## Install

Download the latest version from the
[Releases](https://github.com/atelier-workspace/atelier-desktop/releases):

- **macOS** (Apple silicon): the `.dmg`. The app is not
  notarised yet: the first time, open it with a right-click › Open.
- **Linux** (x86-64): the `.AppImage`. Make it executable, then run it.
  The workspace key goes into the Secret Service (GNOME Keyring, or KWallet
  with its Secret Service enabled).

Windows is not supported yet.

## How it is made

Atelier is built in three repositories:

| Repository | What it holds |
|---|---|
| `atelier-desktop` (this one) | The desktop app: windows, drawing, keyboard and mouse, built with [GPUI](https://gpui.rs), the UI framework of the Zed editor. |
| `atelier-core` | Every rule and all the data: the block tree, databases, saving, encryption, search. It never depends on a UI library. Not public yet. |
| `atelier-docs` | The product spec, the architecture with diagrams, and every design decision (ADRs). |

Because `atelier-core` isn't public yet, this repository can't be built on
its own for now. [DEVELOPING.md](DEVELOPING.md) explains how the app is
built, run and tested.

**Made by a human, with Claude's help.** Atelier is developed with the help
of Claude, Anthropic's AI, on the technical side (the Rust code): to get the
most out of the technology and keep development moving. The concept and the
design stay human-made as far as possible. I'm Alexandre, I design the
project and its architecture, and I'm always glad to talk about the app: its
direction, its problems and what comes next. Open an
[issue](https://github.com/atelier-workspace/atelier-desktop/issues) to
start.

## Licence

[GNU Affero General Public License v3.0 or later](https://www.gnu.org/licenses/agpl-3.0.html).
