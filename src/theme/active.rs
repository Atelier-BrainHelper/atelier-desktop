//! The theme in use: the tint and appearance chosen on this device, the
//! system's light or dark mode, and the palette they give. Kept as GPUI
//! global state, so every window reads the same palette with
//! [`palette`], and rebuilt (then every window redrawn) when one of them
//! changes.

use std::sync::LazyLock;

use gpui::{App, Global, Window};

use super::appearance::{Appearance, Mode};
use super::palette::Palette;
use super::tint::Tint;

/// The theme of the whole app.
struct ActiveTheme {
    /// The tint chosen in the Settings panel.
    tint: Tint,
    /// The appearance chosen in the Settings panel.
    appearance: Appearance,
    /// Light or dark, as the system last said. Only used while
    /// `appearance` is [`Appearance::System`].
    system_mode: Mode,
    /// The palette of `tint` in the mode `appearance` gives.
    palette: Palette,
}

impl Global for ActiveTheme {}

impl ActiveTheme {
    fn new(tint: Tint, appearance: Appearance, system_mode: Mode) -> Self {
        Self {
            tint,
            appearance,
            system_mode,
            palette: Palette::new(tint, appearance.mode(system_mode)),
        }
    }
}

/// The palette before [`install`] runs (and in tests that don't install
/// one): the default tint, light.
static DEFAULT_PALETTE: LazyLock<Palette> = LazyLock::new(Palette::default);

/// The palette every part of the interface draws with.
pub fn palette(cx: &App) -> &Palette {
    cx.try_global::<ActiveTheme>()
        .map_or(&DEFAULT_PALETTE, |theme| &theme.palette)
}

/// The tint in use.
pub fn tint(cx: &App) -> Tint {
    cx.try_global::<ActiveTheme>()
        .map_or_else(Tint::default, |theme| theme.tint)
}

/// The appearance chosen in the Settings panel.
pub fn appearance(cx: &App) -> Appearance {
    cx.try_global::<ActiveTheme>()
        .map_or_else(Appearance::default, |theme| theme.appearance)
}

/// Sets the theme from this device's preferences, before any window
/// opens.
pub fn install(tint: Tint, appearance: Appearance, cx: &mut App) {
    cx.set_window_appearance(appearance.forced_window_appearance());
    let system_mode = Mode::of_system(cx.window_appearance());
    cx.set_global(ActiveTheme::new(tint, appearance, system_mode));
}

/// A tint swatch of the Settings panel: the whole app takes the tint at
/// once.
pub fn set_tint(tint: Tint, cx: &mut App) {
    let theme = ActiveTheme::new(tint, appearance(cx), system_mode(cx));
    cx.set_global(theme);
    cx.refresh_windows();
}

/// An "Appearance" choice of the Settings panel: the app turns light or
/// dark at once, and so do its windows' frames.
pub fn set_appearance(appearance: Appearance, cx: &mut App) {
    cx.set_window_appearance(appearance.forced_window_appearance());
    // Back to the system's choice: what it shows now, not what the app
    // forced before.
    let system_mode = match appearance {
        Appearance::System => Mode::of_system(cx.window_appearance()),
        Appearance::Light | Appearance::Dark => system_mode(cx),
    };
    cx.set_global(ActiveTheme::new(tint(cx), appearance, system_mode));
    cx.refresh_windows();
}

/// Follows the system's light or dark appearance while `window` is open:
/// with the "System" appearance, the app turns light or dark with it.
/// Every window does it, as any of them may be the only one open.
pub fn follow_system_appearance(window: &Window) {
    window
        .observe_window_appearance(|window, cx| {
            if appearance(cx) != Appearance::System {
                return;
            }
            let system_mode = Mode::of_system(window.appearance());
            if system_mode == self::system_mode(cx) {
                return;
            }
            cx.set_global(ActiveTheme::new(tint(cx), Appearance::System, system_mode));
            cx.refresh_windows();
        })
        .detach();
}

/// The system's mode, as last known.
fn system_mode(cx: &App) -> Mode {
    cx.try_global::<ActiveTheme>()
        .map_or_else(Mode::default, |theme| theme.system_mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn without_an_installed_theme_the_app_draws_the_default_palette(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert_eq!(*palette(cx), Palette::new(Tint::Blue, Mode::Light));
        });
    }

    #[gpui::test]
    fn choosing_a_tint_changes_the_palette(cx: &mut TestAppContext) {
        cx.update(|cx| {
            install(Tint::Blue, Appearance::System, cx);
            set_tint(Tint::Sage, cx);
            assert_eq!(tint(cx), Tint::Sage);
            assert_eq!(*palette(cx), Palette::new(Tint::Sage, Mode::Light));
        });
    }

    #[gpui::test]
    fn choosing_dark_turns_the_app_dark_and_system_turns_it_back(cx: &mut TestAppContext) {
        cx.update(|cx| {
            install(Tint::Ink, Appearance::System, cx);
            set_appearance(Appearance::Dark, cx);
            assert_eq!(palette(cx).mode, Mode::Dark);
            assert_eq!(palette(cx).tint, Tint::Ink);
            // The test platform's system is light.
            set_appearance(Appearance::System, cx);
            assert_eq!(palette(cx).mode, Mode::Light);
        });
    }
}
