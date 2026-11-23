//! The main color of an emoji, for the page's softened content under the
//! floating sidebar (ADR 0015).
//!
//! GPUI doesn't give access to an emoji's pixels. Once blurred, an emoji is
//! only a patch of color, so a table of common emoji and a color per Unicode
//! family are enough.

use gpui::{Hsla, rgb};

/// Used when nothing better is known.
const NEUTRAL_COLOR: u32 = 0x9aa3ab;

/// Common emoji, with their main color.
const EMOJI_COLORS: &[(char, u32)] = &[
    ('📜', 0xc9a36a),
    ('🧠', 0xf2a0b5),
    ('😌', 0xf9c83a),
    ('☺', 0xf9c83a),
    ('🧊', 0x8fd3f0),
    ('📃', 0xd9dde0),
    ('📄', 0xd9dde0),
    ('📑', 0xd9dde0),
    ('📝', 0xe8d9a8),
    ('📷', 0x4a4f57),
    ('📸', 0x4a4f57),
    ('🛋', 0x5b8fd6),
    ('🗝', 0x9a8f7a),
    ('🔑', 0xf0c04a),
    ('🔍', 0x8aa8c8),
    ('🔎', 0x8aa8c8),
    ('🌱', 0x6fbf4a),
    ('🌍', 0x4f9be0),
    ('🌎', 0x4f9be0),
    ('🌏', 0x4f9be0),
    ('🗳', 0x7fb2d9),
    ('🔥', 0xf2702a),
    ('👋', 0xf7c23c),
    ('📚', 0x5f9a5a),
    ('📥', 0x3f88d8),
    ('🧋', 0xb98a5e),
    ('🗃', 0xa8b0b8),
    ('❤', 0xe8374a),
    ('⭐', 0xf7c600),
    ('🌟', 0xf7c600),
    ('✅', 0x4cbb6c),
    ('❌', 0xe04a4a),
    ('⚠', 0xf5c518),
    ('💡', 0xf7d54a),
    ('📌', 0xe0454a),
    ('📅', 0xe25a5a),
    ('🗓', 0xe25a5a),
    ('🎯', 0xe14b4b),
    ('🚀', 0xd95f5f),
];

/// The main color of each family of emoji, by Unicode range.
const FAMILY_COLORS: &[(u32, u32, u32)] = &[
    (0x1F300, 0x1F32F, 0x6fa8dc), // weather and the Earth
    (0x1F330, 0x1F344, 0x6fbb55), // plants
    (0x1F345, 0x1F37F, 0xe8935a), // food and drinks
    (0x1F380, 0x1F3FF, 0xe87a7a), // celebrations and sports
    (0x1F400, 0x1F43F, 0xb98f63), // animals
    (0x1F440, 0x1F4FF, 0xa6adb5), // people and objects
    (0x1F500, 0x1F5FF, 0x7f98b5), // symbols
    (0x1F600, 0x1F64F, 0xf7c83c), // faces
    (0x1F680, 0x1F6FF, 0xd9696a), // transport
    (0x1F900, 0x1F9FF, 0xc8a27a), // more people, animals and objects
    (0x2600, 0x27BF, 0xf2c14e),   // weather and signs
];

/// The main color of `emoji`.
pub(super) fn emoji_color(emoji: char) -> Hsla {
    rgb(emoji_color_value(emoji)).into()
}

fn emoji_color_value(emoji: char) -> u32 {
    if let Some((_, color)) = EMOJI_COLORS.iter().find(|(known, _)| *known == emoji) {
        return *color;
    }
    let code_point = u32::from(emoji);
    FAMILY_COLORS
        .iter()
        .find(|(first, last, _)| (*first..=*last).contains(&code_point))
        .map_or(NEUTRAL_COLOR, |(_, _, color)| *color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_emoji_has_its_own_color() {
        assert_eq!(emoji_color_value('🔥'), 0xf2702a);
    }

    #[test]
    fn an_unlisted_emoji_takes_the_color_of_its_family() {
        assert_eq!(emoji_color_value('😀'), 0xf7c83c);
        assert_eq!(emoji_color_value('🐶'), 0xb98f63);
    }

    #[test]
    fn anything_else_is_neutral() {
        assert_eq!(emoji_color_value('a'), NEUTRAL_COLOR);
    }
}
