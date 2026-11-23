//! The fonts shipped inside the app, so text looks the same on macOS,
//! Windows and Linux, whatever fonts the computer has.
//!
//! - **Inter** (the interface and the text of pages on Windows and Linux; on
//!   macOS, the app uses San Francisco, the system's font, which Apple's
//!   license doesn't let an app ship). Each weight comes with its italic:
//!   GPUI draws italic text upright when the font has no italic file.
//! - **Lora**: the serif font a block can be drawn in (the block menu's
//!   "Font"), being tried the same way.
//! - **IBM Plex Sans** and **Source Serif 4**: previous candidates, kept
//!   until the choice is final.
//! - **Lilex Nerd Font Mono**: code, in the fixed-width version whose icons
//!   keep the width of one character.
//!
//! All of them are under the SIL Open Font License 1.1 (see the `OFL.txt` file next
//! to each font in `assets/fonts/`): free to ship inside the app.

use std::borrow::Cow;

use gpui::App;

/// The font files, read into the program when it is compiled (about 16 MB),
/// so the app never depends on files next to it.
const BUNDLED_FONTS: [&[u8]; 26] = [
    include_bytes!("../assets/fonts/lora/Lora-Regular.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-Medium.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-SemiBold.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-Bold.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-Italic.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-MediumItalic.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-SemiBoldItalic.ttf"),
    include_bytes!("../assets/fonts/lora/Lora-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-MediumItalic.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBoldItalic.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-Regular.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-It.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-Bold.ttf"),
    include_bytes!("../assets/fonts/source-serif-4/SourceSerif4-BoldIt.ttf"),
    include_bytes!("../assets/fonts/lilex-nerd-font/LilexNerdFontMono-Regular.ttf"),
    include_bytes!("../assets/fonts/lilex-nerd-font/LilexNerdFontMono-Italic.ttf"),
    include_bytes!("../assets/fonts/lilex-nerd-font/LilexNerdFontMono-Bold.ttf"),
    include_bytes!("../assets/fonts/lilex-nerd-font/LilexNerdFontMono-BoldItalic.ttf"),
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::BUNDLED_FONTS;
    use crate::theme;

    #[test]
    fn the_code_font_ships_with_the_app() {
        // Font files store their family name in UTF-16, big-endian.
        let family_name: Vec<u8> = theme::CODE_FONT_FAMILY
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        assert!(BUNDLED_FONTS.iter().any(|font| {
            font.windows(family_name.len())
                .any(|window| window == family_name)
        }));
    }

    /// What a font file says of itself: its family, weight (400 regular,
    /// 700 bold…) and whether it is italic.
    #[derive(Debug)]
    struct FaceInfo {
        family: String,
        weight: u16,
        italic: bool,
    }

    /// Reads a table's bytes from a TrueType file by its tag (`b"OS/2"`).
    fn table<'font>(font: &'font [u8], tag: &[u8; 4]) -> &'font [u8] {
        let read_u16 = |at: usize| u16::from_be_bytes([font[at], font[at + 1]]);
        let read_u32 = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap());
        let table_count = read_u16(4) as usize;
        (0..table_count)
            .map(|table_index| 12 + 16 * table_index)
            .find(|&record| &font[record..record + 4] == tag)
            .map(|record| {
                let offset = read_u32(record + 8) as usize;
                let length = read_u32(record + 12) as usize;
                &font[offset..offset + length]
            })
            .expect("every bundled font has this table")
    }

    /// The family (typographic family when there is one, as Inter Medium
    /// says "Inter"), weight and italic flag of a font file.
    fn face_info(font: &[u8]) -> FaceInfo {
        let os2 = table(font, b"OS/2");
        let weight = u16::from_be_bytes([os2[4], os2[5]]);
        // fsSelection, bit 0: italic.
        let italic = u16::from_be_bytes([os2[62], os2[63]]) & 1 == 1;
        let names = table(font, b"name");
        let read_u16 = |at: usize| u16::from_be_bytes([names[at], names[at + 1]]) as usize;
        let strings_start = read_u16(4);
        let windows_name = |wanted_id: usize| {
            (0..read_u16(2)).find_map(|record_index| {
                let record = 6 + 12 * record_index;
                let (platform, name_id) = (read_u16(record), read_u16(record + 6));
                (platform == 3 && name_id == wanted_id).then(|| {
                    let (length, offset) = (read_u16(record + 8), read_u16(record + 10));
                    let bytes = &names[strings_start + offset..strings_start + offset + length];
                    let units: Vec<u16> = bytes
                        .chunks(2)
                        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                        .collect();
                    String::from_utf16(&units).unwrap()
                })
            })
        };
        let family = windows_name(16)
            .or_else(|| windows_name(1))
            .expect("every bundled font has a family name");
        FaceInfo {
            family,
            weight,
            italic,
        }
    }

    #[test]
    fn every_weight_of_a_page_font_has_its_italic() {
        // Upright and italic weights of each family.
        let mut weights: BTreeMap<String, (BTreeSet<u16>, BTreeSet<u16>)> = BTreeMap::new();
        for font in BUNDLED_FONTS {
            let face = face_info(font);
            let (upright, italic) = weights.entry(face.family).or_default();
            if face.italic {
                italic.insert(face.weight);
            } else {
                upright.insert(face.weight);
            }
        }
        // Without its italic file, GPUI draws italic text upright.
        for family in ["Inter", theme::SERIF_FONT_FAMILY] {
            let (upright, italic) = &weights[family];
            assert_eq!(upright, italic, "{family}: upright and italic weights");
        }
    }
}
