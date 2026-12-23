// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Text ordering and matching shared by library browsing and smart mixes.

/// Case-insensitive sort key that orders embedded numbers by value, so `Track 2` precedes
/// `Track 10`. Each number is prefixed with its digit count, which sorts before its digits.
pub fn natural_key(text: &str) -> String {
    let mut key = String::with_capacity(text.len() + 4);
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        if ch.is_ascii_digit() {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let digits = rest[..end].trim_start_matches('0');
            let length = digits.len().min(usize::from(b'~' - b'0')) as u8;
            key.push(char::from(b'0' + length));
            key.push_str(digits);
            rest = &rest[end..];
        } else {
            key.extend(ch.to_lowercase());
            rest = &rest[ch.len_utf8()..];
        }
    }
    key
}

/// Whether `text` contains `needle`, which must already be lowercase, ignoring case.
pub fn contains_lowercase(text: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if !text.is_ascii() {
        return text.to_lowercase().contains(needle);
    }
    // Lowercased ASCII text cannot contain anything else.
    if !needle.is_ascii() || needle.len() > text.len() {
        return false;
    }
    let needle = needle.as_bytes();
    let (first, rest) = (needle[0], &needle[1..]);
    text.as_bytes().windows(needle.len()).any(|window| {
        window[0].to_ascii_lowercase() == first && window[1..].eq_ignore_ascii_case(rest)
    })
}

/// Words that must all appear in a track's descriptive text.
#[derive(Clone, Debug, Default)]
pub struct Words(Vec<String>);

impl Words {
    pub fn new(query: &str) -> Self {
        Self(
            query
                .to_lowercase()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, fields: &[&str]) -> bool {
        self.0
            .iter()
            .all(|word| fields.iter().any(|field| contains_lowercase(field, word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value_and_letters_ignore_case() {
        let mut names = vec![
            "Track 10",
            "track 9",
            "Track 100",
            "Track 2 b",
            "Track 02 a",
            "Abba",
            "abba 1",
            "Zebra",
            "1999",
            "50 Cent",
        ];
        names.sort_by_key(|name| natural_key(name));
        assert_eq!(
            names,
            [
                "50 Cent",
                "1999",
                "Abba",
                "abba 1",
                "Track 02 a",
                "Track 2 b",
                "track 9",
                "Track 10",
                "Track 100",
                "Zebra"
            ]
        );
    }

    #[test]
    fn matching_ignores_case_in_any_script() {
        assert!(contains_lowercase("Kind of BLUE", "of blue"));
        assert!(contains_lowercase("Björk ÅNGEST", "ångest"));
        assert!(contains_lowercase("anything", ""));
        assert!(!contains_lowercase("plain", "é"));
        assert!(!contains_lowercase("ab", "abc"));
        let words = Words::new("  Blue davis ");
        assert!(words.matches(&["Kind of Blue", "Miles Davis"]));
        assert!(!words.matches(&["Kind of Blue", "Coltrane"]));
        assert!(Words::new(" ").matches(&[]));
    }
}
