//! What a page's icon can be: the symbols shipped with the app
//! (`assets/page-icons/`, from Ionicons, MIT) and the emoji, with the search
//! of the icon picker.
//!
//! A page saves a symbol by its name, so these names must never change: a
//! name removed from this list makes older pages fall back to the default
//! icon.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::icon_search::{IconKeywords, comparable_words, ranked};

/// The newest Unicode version whose emoji are offered: newer ones may be
/// drawn as empty boxes on systems that don't have them yet.
const NEWEST_EMOJI_VERSION: emojis::UnicodeVersion = emojis::UnicodeVersion::new(15, 0);

/// English and French keywords of the emoji (see `assets/search/`).
const EMOJI_KEYWORDS: &str = include_str!("../assets/search/emoji-keywords.tsv");
/// English and French keywords of the symbols.
const SYMBOL_KEYWORDS: &str = include_str!("../assets/search/symbol-keywords.tsv");

/// One symbol of the set.
pub struct PageSymbol {
    /// Its stable name, saved in pages.
    pub name: &'static str,
    /// The path GPUI asks the assets for.
    pub path: &'static str,
    /// The SVG file, read into the program when it is compiled.
    pub bytes: &'static [u8],
}

/// Builds [`PAGE_SYMBOLS`] from the names of the files.
macro_rules! page_symbols {
    ($($name:literal),* $(,)?) => {
        /// Every symbol a page can use, in the order of the picker.
        pub const PAGE_SYMBOLS: &[PageSymbol] = &[
            $(PageSymbol {
                name: $name,
                path: concat!("page-icons/", $name, ".svg"),
                bytes: include_bytes!(concat!("../assets/page-icons/", $name, ".svg")),
            }),*
        ];
    };
}

page_symbols!(
    "document",
    "folder",
    "book",
    "bookmark",
    "star",
    "heart",
    "flag",
    "sparkles",
    "flame",
    "flash",
    "rocket",
    "planet",
    "globe",
    "map",
    "location",
    "navigate",
    "airplane",
    "briefcase",
    "school",
    "people",
    "mail",
    "chatbubbles",
    "call",
    "megaphone",
    "notifications",
    "time",
    "checkbox",
    "stats-chart",
    "layers",
    "grid",
    "shapes",
    "square",
    "triangle",
    "ellipse",
    "copy",
    "file-tray",
    "code",
    "terminal",
    "bug",
    "build",
    "construct",
    "extension-puzzle",
    "flask",
    "nuclear",
    "key",
    "lock-closed",
    "eye",
    "image",
    "videocam",
    "musical-notes",
    "volume-high",
    "color-palette",
    "brush",
    "game-controller",
    "american-football",
    "baseball",
    "barbell",
    "basket",
    "shirt",
    "gift",
    "ticket",
    "card",
    "cash",
    "wallet",
    "cafe",
    "restaurant",
    "fast-food",
    "pizza",
    "ice-cream",
    "egg",
    "fish",
    "paw",
    "leaf",
    "water",
    "cloud",
    "sunny",
    "moon",
    "bed",
    "skull",
    "warning",
    "trash",
);

/// The path of the symbol called `name`, `None` if the app doesn't have it.
pub fn symbol_path(name: &str) -> Option<&'static str> {
    PAGE_SYMBOLS
        .iter()
        .find(|symbol| symbol.name == name)
        .map(|symbol| symbol.path)
}

/// The catalog's emoji, with what they are searched by and their category.
struct CatalogEmoji {
    emoji: &'static str,
    group: emojis::Group,
    keywords: IconKeywords,
}

/// One line of the keyword files: the icon, its name words, its keywords.
fn keyword_lines(file: &'static str) -> HashMap<&'static str, (&'static str, &'static str)> {
    file.lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            Some((columns.next()?, (columns.next()?, columns.next()?)))
        })
        .collect()
}

/// Words separated by spaces, as owned strings.
fn owned_words(words: &str) -> impl Iterator<Item = String> + '_ {
    words.split_whitespace().map(str::to_string)
}

/// Every emoji offered, read once: parsing the keywords is too slow to do
/// at each key press.
fn emoji_catalog() -> &'static [CatalogEmoji] {
    static CATALOG: OnceLock<Vec<CatalogEmoji>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let keyword_file = keyword_lines(EMOJI_KEYWORDS);
        emojis::iter()
            .filter(|emoji| emoji.unicode_version() <= NEWEST_EMOJI_VERSION)
            .map(|emoji| {
                // The keyword files leave out the invisible variation
                // selector some emoji end with.
                let key = emoji.as_str().replace('\u{fe0f}', "");
                let (file_names, file_keywords) =
                    keyword_file.get(key.as_str()).copied().unwrap_or(("", ""));
                let name_words = comparable_words(emoji.name())
                    .into_iter()
                    .chain(owned_words(file_names));
                let keywords = emoji
                    .shortcodes()
                    .flat_map(comparable_words)
                    .chain(owned_words(file_keywords));
                CatalogEmoji {
                    emoji: emoji.as_str(),
                    group: emoji.group(),
                    keywords: IconKeywords::new(name_words, keywords),
                }
            })
            .collect()
    })
}

/// Every symbol with what it is searched by, read once.
fn symbol_catalog() -> &'static [(&'static str, IconKeywords)] {
    static CATALOG: OnceLock<Vec<(&'static str, IconKeywords)>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let keyword_file = keyword_lines(SYMBOL_KEYWORDS);
        PAGE_SYMBOLS
            .iter()
            .map(|symbol| {
                let (file_names, file_keywords) =
                    keyword_file.get(symbol.name).copied().unwrap_or(("", ""));
                let keywords = IconKeywords::new(
                    comparable_words(symbol.name)
                        .into_iter()
                        .chain(owned_words(file_names)),
                    owned_words(file_keywords),
                );
                (symbol.name, keywords)
            })
            .collect()
    })
}

/// The names of the symbols matching `query`, best first (all of them when
/// empty).
pub fn matching_symbols(query: &str) -> Vec<&'static str> {
    ranked(
        query,
        symbol_catalog()
            .iter()
            .map(|(name, keywords)| (*name, keywords)),
    )
}

/// The emoji matching `query`, best first (all of them when empty, in
/// Unicode's order: smileys first).
pub fn matching_emoji(query: &str) -> Vec<&'static str> {
    ranked(
        query,
        emoji_catalog()
            .iter()
            .map(|entry| (entry.emoji, &entry.keywords)),
    )
}

/// The emoji's categories, in order: each one's name, and the position in
/// the full list ([`matching_emoji`] of nothing) of its first emoji.
pub fn emoji_sections() -> Vec<(&'static str, usize)> {
    let mut sections = Vec::new();
    let mut current_group = None;
    for (position, entry) in emoji_catalog().iter().enumerate() {
        if current_group != Some(entry.group) {
            current_group = Some(entry.group);
            sections.push((group_label(entry.group), position));
        }
    }
    sections
}

/// The name of an emoji category, as shown in the picker.
fn group_label(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys & emotion",
        emojis::Group::PeopleAndBody => "People",
        emojis::Group::AnimalsAndNature => "Animals & nature",
        emojis::Group::FoodAndDrink => "Food & drink",
        emojis::Group::TravelAndPlaces => "Travel & places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_symbol_an_import_can_give_is_in_the_set() {
        for name in atelier_core::IMPORT_SYMBOLS {
            assert!(
                PAGE_SYMBOLS.iter().any(|symbol| symbol.name == *name),
                "the import gives “{name}”, which the app doesn't have"
            );
        }
    }

    #[test]
    fn symbols_have_unique_names_a_page_can_save() {
        let names: HashSet<&str> = PAGE_SYMBOLS.iter().map(|symbol| symbol.name).collect();
        assert_eq!(names.len(), PAGE_SYMBOLS.len());
        for name in names {
            assert!(
                name.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
                "{name}"
            );
        }
    }

    #[test]
    fn every_symbol_is_a_plain_svg() {
        for symbol in PAGE_SYMBOLS {
            let svg = std::str::from_utf8(symbol.bytes).unwrap();
            assert!(svg.starts_with("<svg"), "{}", symbol.name);
            assert!(!svg.contains("<script"), "{}", symbol.name);
        }
    }

    #[test]
    fn a_symbol_is_found_by_its_name_only_if_the_app_has_it() {
        assert_eq!(symbol_path("airplane"), Some("page-icons/airplane.svg"));
        assert_eq!(symbol_path("not-a-symbol"), None);
    }

    #[test]
    fn symbols_are_searched_by_their_name() {
        assert_eq!(matching_symbols("AIRP")[0], "airplane");
        assert_eq!(matching_symbols("avion")[0], "airplane", "in French");
        assert_eq!(matching_symbols("coffee")[0], "cafe", "by what it evokes");
        assert_eq!(matching_symbols("").len(), PAGE_SYMBOLS.len());
        assert!(matching_symbols("zzz").is_empty());
    }

    #[test]
    fn a_penguin_is_found_by_everything_it_evokes() {
        for query in ["penguin", "pinguin", "pengiun", "pingouin", "manchot"] {
            assert_eq!(matching_emoji(query)[0], "🐧", "{query}");
        }
        for query in ["bird", "ice", "oiseau", "banquise", "antarctica"] {
            assert!(matching_emoji(query).contains(&"🐧"), "{query}");
        }
        assert_eq!(matching_emoji("bird, ice, pinguin")[0], "🐧");
    }

    #[test]
    fn every_emoji_category_is_listed_once_in_order() {
        let sections = emoji_sections();
        assert_eq!(sections.len(), 9);
        assert_eq!(sections[0], ("Smileys & emotion", 0));
        assert_eq!(sections[8].0, "Flags");
        assert!(sections.windows(2).all(|pair| pair[0].1 < pair[1].1));
    }

    #[test]
    fn emoji_are_searched_by_name_and_shortcode() {
        assert!(matching_emoji("rocket").contains(&"🚀"));
        assert!(matching_emoji("thumbs up").contains(&"👍"));
        assert!(matching_emoji("+1").contains(&"👍"));
        assert!(matching_emoji("zzzzzz").is_empty());
        assert!(matching_emoji("").len() > 1000);
    }
}
