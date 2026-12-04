//! How the keys of a US keyboard are typed on a few Linux layouts.
//!
//! On Linux, GPUI reports a key pressed with a modifier by the character it
//! types without Shift: `&` for the AZERTY key labelled `1`. A character
//! outside ASCII is reported by its name (`eacute` for `é`), and a key
//! that types nothing by itself (a dead key, like AZERTY's `^`) by the US
//! character at its place (`[`). So each table gives, for a US key, the key
//! GPUI reports and what its cap shows.
//!
//! The tables only hold the US keys the app's shortcuts use, other than
//! letters (letters are reported as themselves on every layout). They
//! follow macOS where they can, so a shortcut is on the same key on both
//! systems: `[` is `^` on AZERTY, `ö` on QWERTZ. Any layout missing here
//! keeps the US keys: the shortcuts then work by typing their character
//! (Ctrl+Shift+: for Ctrl+/ on AZERTY), and show the US key.

use std::collections::HashMap;

use super::keyboard::KeyEquivalent;

/// One US key typed differently: its US character, the key GPUI reports,
/// what the key's cap shows.
type Equivalent = (char, &'static str, &'static str);

/// French AZERTY, with dead keys (`^` types nothing by itself).
const FRENCH: &[Equivalent] = &[
    ('1', "&", "&"),
    ('2', "eacute", "é"),
    ('3', "\"", "\""),
    ('4', "'", "'"),
    ('5', "(", "("),
    ('6', "-", "-"),
    ('7', "egrave", "è"),
    ('8', "_", "_"),
    ('9', "ccedilla", "ç"),
    ('0', "agrave", "à"),
    ('/', ":", ":"),
    ('[', "[", "^"),
    (']', "$", "$"),
    ('\\', "*", "*"),
];

/// Belgian AZERTY, with dead keys.
const BELGIAN: &[Equivalent] = &[
    ('1', "&", "&"),
    ('2', "eacute", "é"),
    ('3', "\"", "\""),
    ('4', "'", "'"),
    ('5', "(", "("),
    ('6', "section", "§"),
    ('7', "egrave", "è"),
    ('8', "!", "!"),
    ('9', "ccedilla", "ç"),
    ('0', "agrave", "à"),
    ('/', ":", ":"),
    ('[', "[", "^"),
    (']', "$", "$"),
    ('\\', "\\", "µ"),
];

/// German QWERTZ (also used in Austria): the digits are where they are on
/// a US keyboard.
const GERMAN: &[Equivalent] = &[
    ('/', "ssharp", "ß"),
    ('[', ";", "ö"),
    (']', "'", "ä"),
    ('\\', "#", "#"),
];

/// The US keys typed differently on the layout named `layout_name` (as
/// GPUI gives it: "French", "German (Austria)"). Empty for a layout the app
/// doesn't know, which then keeps the US keys.
pub(super) fn equivalents(layout_name: &str) -> HashMap<char, KeyEquivalent> {
    let (table, dead_circumflex): (&[Equivalent], bool) = match layout_name {
        "French" | "French (alt.)" | "French (legacy, alt.)" => (FRENCH, true),
        "French (no dead keys)"
        | "French (alt., no dead keys)"
        | "French (legacy, alt., no dead keys)" => (FRENCH, false),
        "Belgian" | "Belgian (alt.)" => (BELGIAN, true),
        "Belgian (no dead keys)" | "Belgian (alt., no dead keys)" => (BELGIAN, false),
        "German" | "German (no dead keys)" | "German (Austria)" => (GERMAN, true),
        _ => (&[], true),
    };
    table
        .iter()
        .map(|&(us_key, typed_key, keycap)| {
            // Without dead keys, `^` types itself and is reported as such.
            let typed_key = if !dead_circumflex && keycap == "^" {
                "^"
            } else {
                typed_key
            };
            (
                us_key,
                KeyEquivalent {
                    typed_key: typed_key.to_string(),
                    keycap: keycap.to_string(),
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_layout_types_two_us_keys_on_the_same_key() {
        for table in [FRENCH, BELGIAN, GERMAN] {
            let mut typed_keys: Vec<&str> = table.iter().map(|&(_, typed, _)| typed).collect();
            typed_keys.sort_unstable();
            let count = typed_keys.len();
            typed_keys.dedup();
            assert_eq!(typed_keys.len(), count, "{table:?}");
        }
    }

    #[test]
    fn without_dead_keys_the_circumflex_types_itself() {
        let with_dead_keys = equivalents("French");
        let without = equivalents("French (no dead keys)");
        assert_eq!(with_dead_keys[&'['].typed_key, "[");
        assert_eq!(without[&'['].typed_key, "^");
        assert_eq!(without[&'['].keycap, "^");
    }

    #[test]
    fn an_unknown_layout_has_no_equivalents() {
        assert!(equivalents("English (US)").is_empty());
    }
}
