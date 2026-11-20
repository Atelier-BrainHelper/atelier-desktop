//! The fonts shipped inside the app, so text looks the same on macOS,
//! Windows and Linux, whatever fonts the computer has.
//!
//! - **Inter** (the interface and the text of pages): designed for screens,
//!   close to Apple's San Francisco.
//! - **IBM Plex Sans**: kept to compare with Inter (it is Zed's interface
//!   font).
//! - **Source Serif 4** (Adobe): the serif font a block can be drawn in
//!   (the block menu's "Font"), until the visual rework chooses for good.
//!
//! All three are under the SIL Open Font License 1.1 (see the `OFL.txt` file next
//! to each font in `assets/fonts/`): free to ship inside the app.

use std::borrow::Cow;

use gpui::App;

/// The font files, read into the program when it is compiled (about 2 MB),
/// so the app never depends on files next to it.
const BUNDLED_FONTS: [&[u8]; 10] = [
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-Regular.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-It.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-Bold.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-BoldIt.ttf"),
];

/// Makes the bundled fonts available to the whole app, by family name
/// (`"Inter"`, `"IBM Plex Sans"`, `"Source Serif 4"`). Called once at startup.
///
/// # Panics
///
/// If a bundled font file is damaged: they are part of the program, so this
/// can only be a build mistake.
pub fn load_bundled_fonts(cx: &App) {
    let fonts = BUNDLED_FONTS
        .iter()
        .map(|bytes| Cow::Borrowed(*bytes))
        .collect();
    cx.text_system()
        .add_fonts(fonts)
        .expect("the bundled fonts are valid font files");
}
