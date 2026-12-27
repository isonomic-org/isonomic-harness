// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Names of files that usually hold secrets (`docs/kits-files.md`). Reading
//! or changing one asks every time; a content search never opens one.

/// Base names that are secret-like whatever their folder.
const NAMES: &[&str] = &[
    ".env",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".htpasswd",
];
/// Endings of secret-like names.
const ENDINGS: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".kdbx"];
/// Endings that make a `.env.` name a sample, not a secret.
const SAMPLES: &[&str] = &[".example", ".sample", ".template"];

/// Whether a path inside a linked folder names a file that usually holds
/// secrets.
pub fn sensitive(path: &str) -> bool {
    let mut parts = path.rsplit(['/', '\\']);
    let base = parts.next().unwrap_or("").to_lowercase();
    let parent = parts.next().unwrap_or("").to_lowercase();
    if base.ends_with(".pub") {
        return false;
    }
    NAMES.contains(&base.as_str())
        || (base.starts_with(".env.") && !SAMPLES.iter().any(|s| base.ends_with(s)))
        || ENDINGS.iter().any(|e| base.ends_with(e))
        || (base == "credentials" && parent == ".aws")
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-FIL-23-1
    #[test]
    fn secret_like_names_are_marked() {
        let asked = [
            ".env",
            ".ENV.local",
            ".env.example",
            "id_rsa",
            "id_rsa.pub",
            "server.PEM",
            "notes.md",
            ".aws/credentials",
        ];
        let got: Vec<bool> = asked.iter().map(|p| sensitive(p)).collect();
        assert_eq!(got, [true, true, false, true, false, true, false, true]);
        assert!(sensitive("Design/sub/.env"));
        assert!(!sensitive("credentials"));
    }
}
