//! The theme in use: the tint and appearance chosen on this device, the
//! system's light or dark mode and accent colour, and the palette they
//! give. Kept as GPUI
//! global state, so every window reads the same palette with
//! [`palette`], and rebuilt (then every window redrawn) when one of them
//! changes.

use std::sync::LazyLock;

use gpui::{App, Global, Rgba, Window};

use super::appearance::{Appearance, Mode};
use super::palette::Palette;
use super::tint::Tint;
use super::tint_choice::TintChoice;

/// The theme of the whole app.
#[derive(Clone, Copy)]
struct ActiveTheme {
    /// The tint chosen in the Settings panel.
    tint_choice: TintChoice,
    /// The appearance chosen in the Settings panel.
    appearance: Appearance,
    /// Light or dark, as the system last said. Only used while
    /// `appearance` is [`Appearance::System`].
    system_mode: Mode,
    /// The system's accent colour, as last read; `None` where the system
    /// has none. Only used while `tint_choice` is [`TintChoice::System`].
    system_accent: Option<Rgba>,
    /// The palette of the tint and mode the choices give.
    palette: Palette,
}

impl Global for ActiveTheme {}

impl ActiveTheme {
    fn new(
        tint_choice: TintChoice,
        appearance: Appearance,
        system_mode: Mode,
        system_accent: Option<Rgba>,
    ) -> Self {
        Self {
            tint_choice,
            appearance,
            system_mode,
            system_accent,
            palette: Palette::new(
                tint_choice.tint(system_accent),
                appearance.mode(system_mode),
            ),
        }
    }

    /// The same choices, with the palette they give now.
    fn refreshed(self) -> Self {
        Self::new(
            self.tint_choice,
            self.appearance,
            self.system_mode,
            self.system_accent,
        )
    }

    /// The theme in use, or the default one before [`install`].
    fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_else(|| {
            Self::new(
                TintChoice::default(),
                Appearance::default(),
                Mode::default(),
                None,
            )
        })
    }

    /// Makes `self` the theme in use and redraws every window, unless
    /// the palette stays the same.
    fn apply(self, cx: &mut App) {
        let palette_changes = palette(cx) != &self.palette;
        cx.set_global(self);
        if palette_changes {
            cx.refresh_windows();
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

/// The tint chosen in the Settings panel.
pub fn tint_choice(cx: &App) -> TintChoice {
    ActiveTheme::current(cx).tint_choice
}

/// The tint "System" gives now.
pub fn system_tint(cx: &App) -> Tint {
    TintChoice::System.tint(ActiveTheme::current(cx).system_accent)
}

/// The appearance chosen in the Settings panel.
pub fn appearance(cx: &App) -> Appearance {
    ActiveTheme::current(cx).appearance
}

/// Sets the theme from this device's preferences and the system's accent
/// colour (`None` where it has none), before any window opens.
pub fn install(
    tint_choice: TintChoice,
    appearance: Appearance,
    system_accent: Option<Rgba>,
    cx: &mut App,
) {
    cx.set_window_appearance(appearance.forced_window_appearance());
    let system_mode = Mode::of_system(cx.window_appearance());
    cx.set_global(ActiveTheme::new(
        tint_choice,
        appearance,
        system_mode,
        system_accent,
    ));
}

/// A tint choice of the Settings panel: the whole app takes the tint at
/// once.
pub fn set_tint(tint_choice: TintChoice, cx: &mut App) {
    ActiveTheme {
        tint_choice,
        ..ActiveTheme::current(cx)
    }
    .refreshed()
    .apply(cx);
}

/// The system's accent colour, read again (when a window comes back to
/// the front, as the user may have changed it meanwhile): with the
/// "System" tint, the app takes the new tint.
pub fn set_system_accent(system_accent: Option<Rgba>, cx: &mut App) {
    ActiveTheme {
        system_accent,
        ..ActiveTheme::current(cx)
    }
    .refreshed()
    .apply(cx);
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
    ActiveTheme {
        appearance,
        system_mode,
        ..ActiveTheme::current(cx)
    }
    .refreshed()
    .apply(cx);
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
            ActiveTheme {
                system_mode,
                ..ActiveTheme::current(cx)
            }
            .refreshed()
            .apply(cx);
        })
        .detach();
}

/// The system's mode, as last known.
fn system_mode(cx: &App) -> Mode {
    ActiveTheme::current(cx).system_mode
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
            install(TintChoice::Chosen(Tint::Blue), Appearance::System, None, cx);
            set_tint(TintChoice::Chosen(Tint::Sage), cx);
            assert_eq!(palette(cx).tint, Tint::Sage);
            assert_eq!(*palette(cx), Palette::new(Tint::Sage, Mode::Light));
        });
    }

    #[gpui::test]
    fn choosing_dark_turns_the_app_dark_and_system_turns_it_back(cx: &mut TestAppContext) {
        cx.update(|cx| {
            install(TintChoice::Chosen(Tint::Ink), Appearance::System, None, cx);
            set_appearance(Appearance::Dark, cx);
            assert_eq!(palette(cx).mode, Mode::Dark);
            assert_eq!(palette(cx).tint, Tint::Ink);
            // The test platform's system is light.
            set_appearance(Appearance::System, cx);
            assert_eq!(palette(cx).mode, Mode::Light);
        });
    }

    #[gpui::test]
    fn the_system_tint_follows_the_system_accent(cx: &mut TestAppContext) {
        let green = Rgba {
            r: 0.38,
            g: 0.73,
            b: 0.27,
            a: 1.,
        };
        cx.update(|cx| {
            install(TintChoice::System, Appearance::Light, None, cx);
            assert_eq!(palette(cx).tint, Tint::Blue, "no accent: Blue");
            set_system_accent(Some(green), cx);
            assert_eq!(palette(cx).tint, Tint::Sage);
            assert_eq!(system_tint(cx), Tint::Sage);
            set_tint(TintChoice::Chosen(Tint::Lilac), cx);
            assert_eq!(palette(cx).tint, Tint::Lilac);
            assert_eq!(system_tint(cx), Tint::Sage, "still known for the Settings");
        });
    }
}
