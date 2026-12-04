//! The accent colour the user picked for the whole system, which the
//! "System" tint follows (ADR 0046 in the docs repository).
//!
//! - **macOS** gives it as a colour (`NSColor.controlAccentColor`), read
//!   at once.
//! - **Linux** (GNOME 47 and later, KDE) gives it through the desktop
//!   portal's `accent-color` setting, over D-Bus: the answer comes later,
//!   so the app starts in Blue and takes the tint when it arrives.
//! - Elsewhere there is none yet, and the "System" tint is Blue.
//!
//! The user changes the accent in the system's settings, outside the app:
//! the app reads it again each time its main window comes back to the
//! front ([`follow`]).

use gpui::{App, Context, Rgba, Window};

use crate::theme;

/// The system's accent colour as far as it can be known before any
/// window opens: macOS's; `None` elsewhere (on Linux, [`refresh`] asks
/// the portal).
pub fn initial() -> Option<Rgba> {
    #[cfg(target_os = "macos")]
    {
        macos_accent()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Reads the system's accent colour again and gives it to the theme: at
/// once on macOS, when the portal answers on Linux.
pub fn refresh(cx: &mut App) {
    #[cfg(target_os = "macos")]
    theme::set_system_accent(macos_accent(), cx);

    #[cfg(target_os = "linux")]
    apply_when_known(portal_accent(), cx);

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = cx;
}

/// Gives the theme the accent colour `accent` finds, once it has found
/// it (the portal answers over D-Bus), without holding the interface.
/// Only Linux asks this way; the tests run it on every system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn apply_when_known(accent: impl Future<Output = Option<Rgba>> + 'static, cx: &mut App) {
    cx.spawn(async move |cx| {
        let accent = accent.await;
        cx.update(|cx| theme::set_system_accent(accent, cx));
    })
    .detach();
}

/// Reads the accent colour again each time `window` comes back to the
/// front, as long as the view `cx` belongs to lives: with the "System"
/// tint, the app takes the tint of an accent changed meanwhile.
pub fn follow<View: 'static>(window: &mut Window, cx: &mut Context<View>) {
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            refresh(cx);
        }
    })
    .detach();
}

/// macOS's accent colour, in sRGB.
#[cfg(target_os = "macos")]
fn macos_accent() -> Option<Rgba> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    // The accent may be stored in any colour space: ask for it in sRGB,
    // the space the palette's rules start from.
    let accent =
        NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    accent_from_channels(
        accent.redComponent(),
        accent.greenComponent(),
        accent.blueComponent(),
    )
}

/// The desktop portal's accent colour; `None` when there is no portal,
/// it doesn't know the setting (GNOME before 47), or the user set none.
#[cfg(target_os = "linux")]
async fn portal_accent() -> Option<Rgba> {
    let settings = ashpd::desktop::settings::Settings::new().await.ok()?;
    let accent = settings.accent_color().await.ok()?;
    accent_from_channels(accent.red(), accent.green(), accent.blue())
}

/// An opaque sRGB colour from its channels, each from 0 to 1. The portal
/// writes a channel out of that range to say "no accent set": that gives
/// `None`.
fn accent_from_channels(red: f64, green: f64, blue: f64) -> Option<Rgba> {
    let in_range = |channel: f64| (0. ..=1.).contains(&channel);
    if !(in_range(red) && in_range(green) && in_range(blue)) {
        return None;
    }
    Some(Rgba {
        r: red as f32,
        g: green as f32,
        b: blue as f32,
        a: 1.,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn an_accent_found_later_tints_the_app(cx: &mut TestAppContext) {
        let green = accent_from_channels(0.23, 0.58, 0.29);
        cx.update(|cx| {
            theme::install(
                theme::TintChoice::System,
                theme::Appearance::Light,
                None,
                cx,
            );
            apply_when_known(async move { green }, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(theme::palette(cx).tint, theme::Tint::Sage));
    }

    #[test]
    fn channels_in_range_give_the_accent() {
        let accent = accent_from_channels(0.21, 0.52, 0.89).expect("an accent");
        assert!((accent.g - 0.52).abs() < 1e-6);
        assert_eq!(accent.a, 1.);
    }

    #[test]
    fn a_channel_out_of_range_means_no_accent() {
        assert_eq!(accent_from_channels(-1., -1., -1.), None);
        assert_eq!(accent_from_channels(0.2, 1.5, 0.3), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_always_gives_an_opaque_accent() {
        let accent = initial().expect("macOS has an accent colour");
        for channel in [accent.r, accent.g, accent.b] {
            assert!((0. ..=1.).contains(&channel), "{accent:?}");
        }
        assert_eq!(accent.a, 1.);
    }
}
