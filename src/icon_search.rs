//! The search of the icon picker: forgiving, and in English or French.
//!
//! A page icon is found by what it evokes, not only by its name. Each icon
//! has name words and keywords (`assets/search/`): 🐧 answers to `penguin`,
//! `pingouin`, `bird`, `oiseau`, `ice`. The search:
//!
//! - ignores case, accents and separators (`Bird, ICE` or `été`);
//! - finds the start or the middle of a word, as it is being typed;
//! - tolerates typing mistakes (`pinguin`, `pengiun`), on words of four
//!   letters or more that start with the right letter;
//! - treats several words as alternatives: icons matching the most words
//!   come first, then the best matches.

use std::cmp::Reverse;

use atelier_core::comparable_text;

/// How well a word matches a name word. Keywords count for less.
const EXACT_MATCH: u32 = 100;
const PREFIX_MATCH: u32 = 80;
const INNER_MATCH: u32 = 40;
const ONE_TYPO_MATCH: u32 = 35;
const TYPO_ON_START_MATCH: u32 = 28;
const TWO_TYPOS_MATCH: u32 = 18;

/// Shortest typed word searched inside other words: shorter ones would
/// match almost everything.
const INNER_MATCH_MIN_LENGTH: usize = 3;
/// Shortest typed word allowed one typing mistake.
const TYPO_MIN_LENGTH: usize = 4;
/// Shortest typed word allowed two typing mistakes.
const TWO_TYPOS_MIN_LENGTH: usize = 7;

/// What one icon is searched by.
pub struct IconKeywords {
    name_words: Vec<String>,
    keywords: Vec<String>,
}

impl IconKeywords {
    /// The keywords of an icon, from already comparable words.
    pub fn new(
        name_words: impl IntoIterator<Item = String>,
        keywords: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            name_words: name_words.into_iter().collect(),
            keywords: keywords.into_iter().collect(),
        }
    }

    /// How well the icon matches one typed word; 0 when it doesn't.
    fn score(&self, typed_word: &str) -> u32 {
        let best_of = |words: &[String]| {
            words
                .iter()
                .map(|word| match_quality(typed_word, word))
                .max()
                .unwrap_or(0)
        };
        best_of(&self.name_words).max(best_of(&self.keywords) * 7 / 10)
    }
}

/// The comparable words of a text: lowercase, without accents, split on
/// anything that isn't a letter or a digit.
pub fn comparable_words(text: &str) -> Vec<String> {
    comparable_text(text)
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// How `typed_word` matches `word`, 0 when it doesn't.
fn match_quality(typed_word: &str, word: &str) -> u32 {
    if word == typed_word {
        EXACT_MATCH
    } else if word.starts_with(typed_word) {
        PREFIX_MATCH
    } else if typed_word.chars().count() >= INNER_MATCH_MIN_LENGTH && word.contains(typed_word) {
        INNER_MATCH
    } else {
        typo_quality(typed_word, word)
    }
}

/// How close `typed_word` is to `word` despite typing mistakes, 0 when it
/// is too far. The first letter must be right: it is rarely mistyped, and
/// this keeps unrelated words out. One mistake is allowed on the start of a
/// word still being typed; two only on a long, whole word.
fn typo_quality(typed_word: &str, word: &str) -> u32 {
    let typed: Vec<char> = typed_word.chars().collect();
    if typed.len() < TYPO_MIN_LENGTH || word.chars().next() != typed.first().copied() {
        return 0;
    }
    let candidate: Vec<char> = word.chars().collect();
    let whole_word_distance = typing_distance(&typed, &candidate);
    let start_of_candidate = &candidate[..candidate.len().min(typed.len())];
    if whole_word_distance <= 1 {
        ONE_TYPO_MATCH
    } else if typing_distance(&typed, start_of_candidate) <= 1 {
        TYPO_ON_START_MATCH
    } else if typed.len() >= TWO_TYPOS_MIN_LENGTH && whole_word_distance == 2 {
        TWO_TYPOS_MATCH
    } else {
        0
    }
}

/// How many typing mistakes separate two words: a wrong, missing or extra
/// letter, or two letters swapped (the "optimal string alignment" distance).
fn typing_distance(first: &[char], second: &[char]) -> usize {
    let mut before_previous: Vec<usize> = vec![0; second.len() + 1];
    let mut previous: Vec<usize> = (0..=second.len()).collect();
    for (first_index, &first_letter) in first.iter().enumerate() {
        let mut current = vec![first_index + 1; second.len() + 1];
        for (second_index, &second_letter) in second.iter().enumerate() {
            let replacing = previous[second_index] + usize::from(first_letter != second_letter);
            let removing = previous[second_index + 1] + 1;
            let inserting = current[second_index] + 1;
            let mut distance = replacing.min(removing).min(inserting);
            let is_swap = first_index > 0
                && second_index > 0
                && first_letter == second[second_index - 1]
                && first[first_index - 1] == second_letter;
            if is_swap {
                distance = distance.min(before_previous[second_index - 1] + 1);
            }
            current[second_index + 1] = distance;
        }
        before_previous = std::mem::replace(&mut previous, current);
    }
    previous[second.len()]
}

/// The items matching `query`, best first; equal matches keep their order.
/// An empty query gives them all.
pub fn ranked<'items, Item: Copy>(
    query: &str,
    items: impl Iterator<Item = (Item, &'items IconKeywords)>,
) -> Vec<Item> {
    let typed_words = comparable_words(query);
    if typed_words.is_empty() {
        return items.map(|(item, _)| item).collect();
    }
    let mut matches: Vec<(usize, u32, Item)> = items
        .filter_map(|(item, keywords)| {
            let scores: Vec<u32> = typed_words
                .iter()
                .map(|typed_word| keywords.score(typed_word))
                .collect();
            let matched_words = scores.iter().filter(|score| **score > 0).count();
            (matched_words > 0).then(|| (matched_words, scores.iter().sum(), item))
        })
        .collect();
    // A stable sort: equal matches stay in the catalog's order.
    matches.sort_by_key(|&(matched_words, score, _)| Reverse((matched_words, score)));
    matches.into_iter().map(|(_, _, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keywords(name_words: &str, other_words: &str) -> IconKeywords {
        IconKeywords::new(comparable_words(name_words), comparable_words(other_words))
    }

    #[test]
    fn case_accents_and_separators_are_ignored() {
        assert_eq!(comparable_words(" Bird, ÉTÉ;ice "), ["bird", "ete", "ice"]);
    }

    #[test]
    fn typing_mistakes_are_counted() {
        let distance = |first: &str, second: &str| {
            let first: Vec<char> = first.chars().collect();
            let second: Vec<char> = second.chars().collect();
            typing_distance(&first, &second)
        };
        assert_eq!(distance("penguin", "penguin"), 0);
        assert_eq!(distance("pinguin", "penguin"), 1, "a wrong letter");
        assert_eq!(distance("pengin", "penguin"), 1, "a missing letter");
        assert_eq!(distance("pengiun", "penguin"), 1, "two letters swapped");
    }

    #[test]
    fn a_typo_needs_the_first_letter_and_a_long_enough_word() {
        assert_eq!(typo_quality("pinguin", "penguin"), ONE_TYPO_MATCH);
        assert_eq!(typo_quality("pingu", "penguin"), TYPO_ON_START_MATCH);
        assert_eq!(
            typo_quality("linguin", "penguin"),
            0,
            "another first letter"
        );
        assert_eq!(typo_quality("pen", "pan"), 0, "too short");
        assert_eq!(typo_quality("pinguin", "pinching"), 0, "too far");
    }

    #[test]
    fn the_closest_match_comes_first() {
        let exact = keywords("star", "");
        let start = keywords("starfish", "");
        let keyword_only = keywords("sky", "star");
        let items = [(3, &keyword_only), (2, &start), (1, &exact)];
        assert_eq!(ranked("star", items.into_iter()), [1, 2, 3]);
    }

    #[test]
    fn icons_matching_more_words_come_first() {
        let bird = keywords("sparrow", "bird");
        let penguin = keywords("penguin", "bird ice");
        let items = [(1, &bird), (2, &penguin)];
        assert_eq!(ranked("bird, ice", items.into_iter()), [2, 1]);
    }

    #[test]
    fn an_empty_query_keeps_everything_in_order() {
        let first = keywords("a", "");
        let second = keywords("b", "");
        let items = [(1, &first), (2, &second)];
        assert_eq!(ranked("  ", items.into_iter()), [1, 2]);
        assert!(ranked("zzz", items.into_iter()).is_empty());
    }
}
