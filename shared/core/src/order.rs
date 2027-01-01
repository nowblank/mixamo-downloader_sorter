//! Puts names in the order a person expects: "apple", "Apple", "banana".

use std::cmp::Ordering;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Signs come before digits, digits before letters. This is the order most languages share.
fn rank(c: char) -> (u8, u32) {
    const SIGNS: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    match SIGNS.find(c) {
        _ if c.is_whitespace() => (0, 0),
        Some(i) => (0, i as u32 + 1),
        None if c.is_ascii_digit() => (1, c as u32),
        None => (2, c as u32),
    }
}

/// Compares letters first. Accents and capitals only decide between names that are otherwise the same.
pub fn compare(a: &str, b: &str) -> Ordering {
    let plain = |s: &str| s.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).map(rank).collect::<Vec<_>>();
    let marks = |s: &str| s.nfkd().filter(|c| is_combining_mark(*c)).count();
    plain(a).cmp(&plain(b)).then_with(|| marks(a).cmp(&marks(b))).then_with(|| {
        let capitals = |s: &str| s.nfkd().map(|c| c.is_uppercase()).collect::<Vec<_>>();
        capitals(a).cmp(&capitals(b))
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn in_the_usual_order() {
        let mut all = ["b", "B-side", "a", "É", "e", "E", "10", "2", "_x", "a b", "ab", "a-b", "A"];
        all.sort_by(|a, b| super::compare(a, b));
        assert_eq!(all, ["_x", "10", "2", "a", "A", "a b", "a-b", "ab", "b", "B-side", "e", "E", "É"]);
    }
}
