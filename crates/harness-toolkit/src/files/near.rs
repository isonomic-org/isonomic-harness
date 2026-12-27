// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Close names for a path that is not there: the names of the deepest
//! folder that is, nearest by edit distance first.

/// The edit distance (insert, delete, replace, each 1) over characters.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// Up to `max` of `names` close to `asked`, nearest first, ties by name:
/// a name is close when its distance from `asked`, both in lower case, is
/// at most half the asked name's length, rounded up.
pub fn close_names<'a>(asked: &str, names: &[&'a str], max: usize) -> Vec<&'a str> {
    let low: Vec<char> = asked.to_lowercase().chars().collect();
    let bound = low.len().div_ceil(2);
    let mut near: Vec<(usize, &str)> = names
        .iter()
        .map(|n| {
            let other: Vec<char> = n.to_lowercase().chars().collect();
            (distance(&low, &other), *n)
        })
        .filter(|(d, _)| *d <= bound)
        .collect();
    near.sort();
    near.into_iter().take(max).map(|(_, n)| n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_first_then_by_name() {
        let names = ["notes.md", "note.txt", "notes-old.md", "zebra.md"];
        assert_eq!(close_names("note.md", &names, 3), ["notes.md", "note.txt"]);
        assert_eq!(close_names("docs", &["doc", "pictures"], 3), ["doc"]);
        assert!(close_names("x", &["abc"], 3).is_empty());
    }
}
