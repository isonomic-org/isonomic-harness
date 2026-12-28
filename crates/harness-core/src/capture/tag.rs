// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Language tags in their normal form.

/// A language tag in its normal form (`en-US`, `zh-Hant`, `es-419`), or
/// `None` when it is not one: a primary part of 2 or 3 letters, an optional
/// script of 4 letters, an optional region of 2 letters or 3 digits, joined
/// by `-` (`_` is taken for `-`).
pub fn language_tag(raw: &str) -> Option<String> {
    let mut parts = raw.split(['-', '_']);
    let primary = parts.next()?;
    let letters =
        |p: &str, n: &[usize]| n.contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphabetic());
    if !letters(primary, &[2, 3]) {
        return None;
    }
    let mut out = primary.to_ascii_lowercase();
    let mut next = parts.next();
    if let Some(script) = next.filter(|p| letters(p, &[4])) {
        out.push('-');
        out.push_str(&script[..1].to_ascii_uppercase());
        out.push_str(&script[1..].to_ascii_lowercase());
        next = parts.next();
    }
    if let Some(region) = next {
        let digits = region.len() == 3 && region.chars().all(|c| c.is_ascii_digit());
        if !letters(region, &[2]) && !digits {
            return None;
        }
        out.push('-');
        out.push_str(&region.to_ascii_uppercase());
    }
    parts.next().is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::language_tag;

    // T-AUD-20-3
    #[test]
    fn language_tag_is_normalised_or_refused() {
        let good = [
            ("en", "en"),
            ("EN_us", "en-US"),
            ("pt-br", "pt-BR"),
            ("zh-hant", "zh-Hant"),
            ("zh-HANT-tw", "zh-Hant-TW"),
            ("es-419", "es-419"),
            ("yue", "yue"),
        ];
        for (raw, tag) in good {
            assert_eq!(language_tag(raw).as_deref(), Some(tag), "{raw}");
        }
        for bad in [
            "", "e", "english", "en-", "en-USA", "en-1", "en-US-x", "e1", "en US",
        ] {
            assert_eq!(language_tag(bad), None, "{bad}");
        }
    }
}
