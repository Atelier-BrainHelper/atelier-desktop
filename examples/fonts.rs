//! Font check: the same text in a few fonts and sizes, to compare how GPUI
//! draws them on this Mac.
//!
//! GPUI 0.2.2 (crates.io) sized the glyph images of the macOS system font
//! (`.SystemUIFont`, San Francisco) a little too small, so the edges of some
//! letters were cut off; Zed fixed it later (zed-industries/zed pull request
//! 47001). This window compares that font with the free fonts we ship.
//!
//! ```text
//! cargo run --release --example fonts
//! ```

use gpui::{
    App, Bounds, Context, FontWeight, Render, SharedString, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size,
};

/// Fonts compared: the macOS system font, the two free fonts shipped with
/// the app (`assets/fonts/`), and a font installed with every macOS.
const FONT_FAMILIES: [&str; 4] = [".SystemUIFont", "Inter", "IBM Plex Sans", "Helvetica Neue"];

/// The free fonts shipped with the app (same files as `src/fonts.rs`).
const BUNDLED_FONTS: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"),
];

/// Text with letters that often show clipping: round letters at the start
/// (the left edge), descenders (g, j, p, y), accents and italics-like
/// slanted strokes.
const SAMPLE_TEXT: &str = "Quick jumpy foxes, “Ægir” — égalité, ça va? 0123456789";

struct FontCheck;

impl Render for FontCheck {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(22.))
            .bg(rgb(0xffffff))
            .text_color(rgb(0x37352f))
            .children(FONT_FAMILIES.map(|family| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .font_family(SharedString::from(family))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0x9b9a97))
                            .child(family),
                    )
                    .child(div().text_size(px(16.)).child(SAMPLE_TEXT))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(SAMPLE_TEXT),
                    )
                    .child(
                        div()
                            .text_size(px(40.))
                            .line_height(px(48.))
                            .font_weight(FontWeight::BOLD)
                            .child("Welcome to Atelier"),
                    )
            }))
    }
}

fn main() {
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let fonts = BUNDLED_FONTS
                .iter()
                .map(|bytes| std::borrow::Cow::Borrowed(*bytes))
                .collect();
            cx.text_system()
                .add_fonts(fonts)
                .expect("the bundled fonts are valid font files");
            let bounds = Bounds::centered(None, size(px(980.), px(820.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| FontCheck),
            )
            .expect("could not open the window");
            cx.activate(true);
        });
}
