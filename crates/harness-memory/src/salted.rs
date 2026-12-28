// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The salted hash of a revision, over core's SHA-256.

use harness_core::hash::sha256_hex;

/// A revision's salted hash: SHA-256 over its salt, then its text as
/// UTF-8, in lowercase hex. This is the `hash` of its `memory_ref`.
pub fn salted_hash(salt: &[u8], text: &str) -> String {
    let mut data = salt.to_vec();
    data.extend_from_slice(text.as_bytes());
    sha256_hex(&data)
}

/// [`salted_hash`] over a revision's 16 salt bytes: the store's
/// `reference_hash`.
pub fn reference_hash(salt: &[u8; 16], text: &str) -> String {
    salted_hash(salt, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_salt_comes_first() {
        // Any salt goes first; these stand for the ones a store makes.
        let salts: Vec<Vec<u8>> = (0..3u8).map(|i| vec![i; 4]).collect();
        let mut joined = salts[1].clone();
        joined.extend_from_slice(b"c");
        assert_eq!(salted_hash(&salts[1], "c"), sha256_hex(&joined));
        assert_ne!(salted_hash(&salts[0], "tea"), salted_hash(&salts[2], "tea"));
    }
}
