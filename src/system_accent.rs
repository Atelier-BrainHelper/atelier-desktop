//! The accent colour the user picked for the whole system, which the
//! "System" tint follows (ADR 0046 in the docs repository).
//!
//! macOS gives it as a colour (`NSColor.controlAccentColor`): the app reads
//! it at launch and again each time one of its windows comes back to the
//! front, since the user changes it in the System Settings, outside the
//! app. Elsewhere there is none yet, and the "System" tint is Blue.

use gpui::{Context, Rgba, Window};

use crate::theme;

/// The system's accent colour, in sRGB; `None` where the system has none
/// or doesn't say.
#[cfg(target_os = "macos")]
pub fn read() -> Option<Rgba> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    // The accent may be stored in any colour space: ask for it in sRGB,
    // the space the palette's rules start from.
    let accent =
        NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(Rgba {
        r: accent.redComponent() as f32,
        g: accent.greenComponent() as f32,
        b: accent.blueComponent() as f32,
        a: 1.,
    })
}

/// The system's accent colour: none on this system yet.
#[cfg(not(target_os = "macos"))]
pub fn read() -> Option<Rgba> {
    None
}

/// Reads the accent colour again each time `window` comes back to the
/// front, as long as the view `cx` belongs to lives: with the "System"
/// tint, the app takes the tint of an accent changed meanwhile.
pub fn follow<View: 'static>(window: &mut Window, cx: &mut Context<View>) {
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            theme::set_system_accent(read(), cx);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_always_gives_an_opaque_accent() {
        let accent = read().expect("macOS has an accent colour");
        for channel in [accent.r, accent.g, accent.b] {
            assert!((0. ..=1.).contains(&channel), "{accent:?}");
        }
        assert_eq!(accent.a, 1.);
    }
}
