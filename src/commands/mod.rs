//! The command registry: every action of the app with a keyboard shortcut,
//! in one table ([`COMMANDS`]).
//!
//! The table decides which keys run which action, and the label the app
//! shows for them, so both always agree. Shortcuts are written once, for a
//! US keyboard, and adapted to the user's operating system and keyboard
//! layout ([`keyboard::KeyboardLayout`]): `secondary-/` is Cmd+/ on a US
//! Mac, Cmd+: on a French AZERTY one, Ctrl+/ on Linux. When the layout
//! changes, [`bind_keys`] runs again (see `main.rs`).
//!
//! Menus ask for an action's label with [`shortcut_label`]. Later steps of
//! the registry add each command's name and icon, for hover tooltips, the
//! Cmd+K palette and the list of shortcuts in Settings (ADR 0033, docs
//! repository).

mod keyboard;
mod linux_layouts;

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Action, App, Global, KeyBinding, KeyBindingContextPredicate, OperatingSystem, SharedString,
};

pub(crate) use keyboard::KeyboardLayout;

use crate::Quit;
use crate::editor;

/// One action of the app and its default shortcuts.
pub(crate) struct Command {
    /// Makes the action the shortcut runs.
    pub(crate) action: fn() -> Box<dyn Action>,
    /// Its shortcuts, written for a US keyboard. The first one of the
    /// user's system is the one the app shows.
    pub(crate) keys: &'static [DefaultKey],
    /// Where the shortcut works.
    pub(crate) scope: Scope,
}

/// Where a shortcut works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Everywhere in the app.
    App,
    /// In an editor window (the `"Editor"` key context).
    Editor,
}

/// A default shortcut, and the systems it exists on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DefaultKey {
    /// The keys on a US keyboard, as GPUI writes them: `secondary-alt-1`,
    /// where `secondary` is Cmd on macOS and Ctrl on Linux.
    pub(crate) keys: &'static str,
    /// The systems that have it.
    pub(crate) systems: Systems,
}

/// The operating systems a shortcut exists on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Systems {
    All,
    MacOs,
    Linux,
}

impl Systems {
    fn include(self, os: OperatingSystem) -> bool {
        match self {
            Systems::All => true,
            Systems::MacOs => os == OperatingSystem::Mac,
            Systems::Linux => os != OperatingSystem::Mac,
        }
    }
}

/// A shortcut of every system.
const fn all(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::All,
    }
}

/// A shortcut of macOS only.
const fn mac(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::MacOs,
    }
}

/// A shortcut of Linux only.
const fn linux(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::Linux,
    }
}

/// A command of the editor windows.
const fn editor(action: fn() -> Box<dyn Action>, keys: &'static [DefaultKey]) -> Command {
    Command {
        action,
        keys,
        scope: Scope::Editor,
    }
}

impl Command {
    /// Its shortcuts on `os`, the one to show first.
    pub(crate) fn keys_on(&self, os: OperatingSystem) -> impl Iterator<Item = &'static str> {
        self.keys
            .iter()
            .filter(move |key| key.systems.include(os))
            .map(|key| key.keys)
    }

    /// The name GPUI knows the action by (`editor::Copy`): it stays the
    /// same from one version to the next.
    pub(crate) fn action_name(&self) -> &'static str {
        (self.action)().name()
    }
}

/// Every command with a shortcut.
///
/// Word-by-word movement and deletion use Option on macOS and Ctrl on
/// Linux. Since Ctrl+arrows move by word on Linux, the start and end of a
/// block are reached with Home and End there (Cmd+arrows on macOS).
pub(crate) static COMMANDS: &[Command] = &[
    // Typing and moving the cursor.
    editor(|| Box::new(editor::Backspace), &[all("backspace")]),
    editor(|| Box::new(editor::Delete), &[all("delete")]),
    editor(
        || Box::new(editor::DeleteWordBackward),
        &[mac("alt-backspace"), linux("ctrl-backspace")],
    ),
    editor(
        || Box::new(editor::DeleteWordForward),
        &[mac("alt-delete"), linux("ctrl-delete")],
    ),
    // As in every macOS text field.
    editor(
        || Box::new(editor::DeleteToBlockStart),
        &[mac("cmd-backspace")],
    ),
    editor(|| Box::new(editor::Left), &[all("left")]),
    editor(|| Box::new(editor::Right), &[all("right")]),
    editor(|| Box::new(editor::Up), &[all("up")]),
    editor(|| Box::new(editor::Down), &[all("down")]),
    editor(|| Box::new(editor::SelectLeft), &[all("shift-left")]),
    editor(|| Box::new(editor::SelectRight), &[all("shift-right")]),
    editor(
        || Box::new(editor::WordLeft),
        &[mac("alt-left"), linux("ctrl-left")],
    ),
    editor(
        || Box::new(editor::WordRight),
        &[mac("alt-right"), linux("ctrl-right")],
    ),
    editor(
        || Box::new(editor::SelectWordLeft),
        &[mac("alt-shift-left"), linux("ctrl-shift-left")],
    ),
    editor(
        || Box::new(editor::SelectWordRight),
        &[mac("alt-shift-right"), linux("ctrl-shift-right")],
    ),
    editor(
        || Box::new(editor::BlockStart),
        &[mac("cmd-left"), all("home")],
    ),
    editor(
        || Box::new(editor::BlockEnd),
        &[mac("cmd-right"), all("end")],
    ),
    editor(
        || Box::new(editor::SelectToBlockStart),
        &[mac("cmd-shift-left"), all("shift-home")],
    ),
    editor(
        || Box::new(editor::SelectToBlockEnd),
        &[mac("cmd-shift-right"), all("shift-end")],
    ),
    editor(|| Box::new(editor::SelectAll), &[all("secondary-a")]),
    editor(|| Box::new(editor::Enter), &[all("enter")]),
    editor(|| Box::new(editor::InsertLineBreak), &[all("shift-enter")]),
    editor(|| Box::new(editor::Escape), &[all("escape")]),
    editor(
        || Box::new(editor::ShowCharacterPalette),
        &[mac("ctrl-cmd-space")],
    ),
    // The clipboard and history.
    editor(|| Box::new(editor::Copy), &[all("secondary-c")]),
    editor(|| Box::new(editor::Cut), &[all("secondary-x")]),
    editor(|| Box::new(editor::Paste), &[all("secondary-v")]),
    editor(|| Box::new(editor::Undo), &[all("secondary-z")]),
    // Ctrl+Y is the usual Redo on Linux too.
    editor(
        || Box::new(editor::Redo),
        &[all("secondary-shift-z"), linux("ctrl-y")],
    ),
    // Blocks: nesting, selecting whole blocks (ADR 0010), moving them with
    // their children.
    editor(|| Box::new(editor::ToggleTodo), &[all("secondary-enter")]),
    editor(|| Box::new(editor::Indent), &[all("tab")]),
    editor(|| Box::new(editor::Outdent), &[all("shift-tab")]),
    editor(|| Box::new(editor::SelectBlockUp), &[all("shift-up")]),
    editor(|| Box::new(editor::SelectBlockDown), &[all("shift-down")]),
    editor(|| Box::new(editor::DuplicateBlocks), &[all("secondary-d")]),
    // The block menu while typing (ADR 0030): Cmd+: on a French AZERTY
    // keyboard.
    editor(|| Box::new(editor::OpenBlockMenu), &[all("secondary-/")]),
    editor(
        || Box::new(editor::MoveBlocksUp),
        &[all("secondary-shift-up")],
    ),
    editor(
        || Box::new(editor::MoveBlocksDown),
        &[all("secondary-shift-down")],
    ),
    // "Turn into…": Cmd+Option and a digit.
    editor(|| Box::new(editor::TurnIntoText), &[all("secondary-alt-0")]),
    editor(
        || Box::new(editor::TurnIntoHeading1),
        &[all("secondary-alt-1")],
    ),
    editor(
        || Box::new(editor::TurnIntoHeading2),
        &[all("secondary-alt-2")],
    ),
    editor(
        || Box::new(editor::TurnIntoHeading3),
        &[all("secondary-alt-3")],
    ),
    editor(|| Box::new(editor::TurnIntoTodo), &[all("secondary-alt-4")]),
    editor(
        || Box::new(editor::TurnIntoBulleted),
        &[all("secondary-alt-5")],
    ),
    editor(
        || Box::new(editor::TurnIntoNumbered),
        &[all("secondary-alt-6")],
    ),
    editor(
        || Box::new(editor::TurnIntoToggle),
        &[all("secondary-alt-7")],
    ),
    // Text styles.
    editor(|| Box::new(editor::ToggleBold), &[all("secondary-b")]),
    editor(|| Box::new(editor::ToggleItalic), &[all("secondary-i")]),
    editor(|| Box::new(editor::ToggleUnderline), &[all("secondary-u")]),
    editor(
        || Box::new(editor::ToggleStrikethrough),
        &[all("secondary-shift-s")],
    ),
    editor(|| Box::new(editor::ToggleInlineCode), &[all("secondary-e")]),
    // The link field with text selected, the search otherwise.
    editor(|| Box::new(editor::EditLink), &[all("secondary-k")]),
    editor(
        || Box::new(editor::ToggleEquation),
        &[all("secondary-shift-e")],
    ),
    // Back and forward between pages, as in web browsers.
    editor(|| Box::new(editor::GoBack), &[all("secondary-[")]),
    editor(|| Box::new(editor::GoForward), &[all("secondary-]")]),
    // The window.
    editor(|| Box::new(editor::ToggleSettings), &[all("secondary-,")]),
    editor(
        || Box::new(editor::ToggleSidebar),
        &[all("secondary-s"), all("secondary-\\")],
    ),
    Command {
        action: || Box::new(Quit),
        keys: &[all("secondary-q")],
        scope: Scope::App,
    },
];

/// The labels of the shortcuts bound by the last [`bind_keys`], by action
/// name: what menus show beside their lines.
#[derive(Default)]
struct ShortcutLabels(HashMap<&'static str, SharedString>);

impl Global for ShortcutLabels {}

/// Registers every shortcut of [`COMMANDS`], adapted to the user's keyboard
/// layout. Runs again when the layout changes.
pub(crate) fn bind_keys(cx: &mut App) {
    let layout = KeyboardLayout::current(cx);
    log::info!("keyboard layout: {}", layout.name());
    bind_keys_for(&layout, cx);
}

/// Registers every shortcut of [`COMMANDS`], adapted to `layout`.
///
/// Panics when a shortcut of the table isn't valid: the tests check them
/// all.
pub(crate) fn bind_keys_for(layout: &KeyboardLayout, cx: &mut App) {
    let editor_context: Rc<KeyBindingContextPredicate> =
        KeyBindingContextPredicate::parse("Editor")
            .expect("the context name is valid")
            .into();
    let mut bindings = Vec::new();
    let mut labels = HashMap::new();
    for command in COMMANDS {
        let context = match command.scope {
            Scope::App => None,
            Scope::Editor => Some(editor_context.clone()),
        };
        for keys in command.keys_on(layout.os()) {
            let shortcut = layout
                .adapt(keys)
                .expect("the shortcuts of the registry are valid");
            labels
                .entry(command.action_name())
                .or_insert_with(|| SharedString::from(shortcut.label.clone()));
            // `false`: the keys are already adapted to the layout.
            let binding = KeyBinding::load(
                &shortcut.keystroke.unparse(layout.os()),
                (command.action)(),
                context.clone(),
                false,
                None,
                cx,
            )
            .expect("an adapted shortcut is valid");
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(ShortcutLabels(labels));
}

/// The shortcut of `action` as the user types it (`⌘:`), if it has one.
pub(crate) fn shortcut_label(action: &dyn Action, cx: &App) -> Option<SharedString> {
    cx.try_global::<ShortcutLabels>()?
        .0
        .get(action.name())
        .cloned()
}

/// A French AZERTY keyboard on `os`, for the tests: Apple's layout on
/// macOS, Linux's otherwise.
#[cfg(test)]
pub(crate) fn french_azerty(os: OperatingSystem) -> KeyboardLayout {
    if os == OperatingSystem::Mac {
        keyboard::mac_azerty()
    } else {
        KeyboardLayout::new(os, "French", linux_layouts::equivalents("French"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use gpui::{OperatingSystem, TestAppContext};

    use super::keyboard::{self, KeyboardLayout};
    use super::*;

    /// Every layout the tests check the shortcuts on.
    fn layouts() -> Vec<KeyboardLayout> {
        let mut layouts = vec![
            KeyboardLayout::new(OperatingSystem::Mac, "U.S.", HashMap::new()),
            keyboard::mac_azerty(),
        ];
        for name in [
            "English (US)",
            "French",
            "French (no dead keys)",
            "Belgian",
            "German",
        ] {
            layouts.push(KeyboardLayout::new(
                OperatingSystem::Linux,
                name,
                super::linux_layouts::equivalents(name),
            ));
        }
        layouts
    }

    #[test]
    fn every_shortcut_is_valid_and_adapts_on_every_layout() {
        for layout in layouts() {
            for command in COMMANDS {
                for keys in command.keys_on(layout.os()) {
                    let shortcut = layout.adapt(keys).unwrap();
                    // What is bound reads back as the same keys.
                    let written = shortcut.keystroke.unparse(layout.os());
                    let read_back = gpui::Keystroke::parse_with_os(&written, layout.os())
                        .unwrap_or_else(|_| panic!("{written} on {}", layout.name()));
                    assert_eq!(read_back, shortcut.keystroke, "{keys} on {}", layout.name());
                    assert!(!shortcut.label.is_empty());
                }
            }
        }
    }

    #[test]
    fn no_two_commands_share_a_shortcut_on_any_layout() {
        for layout in layouts() {
            // Every shortcut works in the editor, the app-wide ones too.
            let mut owners: HashMap<String, &'static str> = HashMap::new();
            for command in COMMANDS {
                for keys in command.keys_on(layout.os()) {
                    let bound = layout.adapt(keys).unwrap().keystroke.unparse(layout.os());
                    if let Some(owner) = owners.insert(bound.clone(), command.action_name()) {
                        panic!(
                            "{bound} runs both {owner} and {} on {}",
                            command.action_name(),
                            layout.name()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_action_has_one_command() {
        let mut names: Vec<&str> = COMMANDS.iter().map(Command::action_name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn every_command_has_a_shortcut() {
        // A few exist on macOS only: Cmd+Backspace and the character
        // palette.
        for command in COMMANDS {
            let on_mac = command.keys_on(OperatingSystem::Mac).count();
            let on_linux = command.keys_on(OperatingSystem::Linux).count();
            assert!(on_mac + on_linux > 0, "{}", command.action_name());
        }
    }

    #[gpui::test]
    fn every_action_of_the_app_is_in_the_registry(cx: &mut TestAppContext) {
        let registered: Vec<&str> = COMMANDS.iter().map(Command::action_name).collect();
        cx.update(|cx| {
            let app_actions: Vec<&str> = cx
                .all_action_names()
                .iter()
                .copied()
                .filter(|name| name.starts_with("editor::") || name.starts_with("atelier::"))
                .collect();
            for name in &app_actions {
                assert!(registered.contains(name), "{name} has no command");
            }
            assert_eq!(app_actions.len(), registered.len());
        });
    }

    #[gpui::test]
    fn menus_read_the_label_of_the_bound_shortcut(cx: &mut TestAppContext) {
        cx.update(|cx| {
            bind_keys_for(&keyboard::mac_azerty(), cx);
            assert_eq!(
                shortcut_label(&editor::OpenBlockMenu, cx).as_deref(),
                Some("⌘:")
            );
            assert_eq!(
                shortcut_label(&editor::ToggleSidebar, cx).as_deref(),
                Some("⌘S")
            );
            assert_eq!(shortcut_label(&editor::Left, cx).as_deref(), Some("←"));
        });
    }
}
