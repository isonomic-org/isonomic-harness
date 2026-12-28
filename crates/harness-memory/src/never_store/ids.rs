// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bank account and government ID numbers.

use super::{digits, lower, tokens, value_after};

pub(super) const BANK: &[(&str, &str)] = &[
    ("account", "number"),
    ("account", "no"),
    ("acct", "no"),
    ("acct", "number"),
    ("routing", "number"),
    ("sort", "code"),
    ("bank", "account"),
];

pub(super) fn digits_value(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_digit() || c == '-') && digits(v) >= 6
}

/// A name of two words, then a value `ok` accepts.
pub(super) fn named_value(text: &str, names: &[(&str, &str)], ok: fn(&str) -> bool) -> bool {
    let toks = tokens(text);
    let low = lower(&toks);
    for i in 0..low.len().saturating_sub(1) {
        if names.contains(&(low[i].as_str(), low[i + 1].as_str())) {
            let (at, _) = value_after(&low, i + 2, &["number", "no"]);
            if toks.get(at).is_some_and(|v| ok(v)) {
                return true;
            }
        }
    }
    false
}

/// An IBAN: two capitals, two check digits and up to thirty capitals or
/// digits, in groups or not, whose checksum holds.
pub(super) fn has_iban(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for start in 0..chars.len() {
        let boundary = start == 0 || !chars[start - 1].is_ascii_alphanumeric();
        let head = chars.get(start..start + 4).is_some_and(|h| {
            h[0].is_ascii_uppercase()
                && h[1].is_ascii_uppercase()
                && h[2].is_ascii_digit()
                && h[3].is_ascii_digit()
        });
        if !boundary || !head {
            continue;
        }
        // The compact form, and where each group ended in it.
        let (mut compact, mut ends) = (String::new(), Vec::new());
        let mut i = start;
        while i < chars.len() && compact.len() < 34 {
            let c = chars[i];
            if c.is_ascii_uppercase() || c.is_ascii_digit() {
                compact.push(c);
            } else if c == ' ' && chars.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric()) {
                ends.push(compact.len());
            } else {
                break;
            }
            i += 1;
        }
        let end_ok = chars.get(i).is_none_or(|c| !c.is_ascii_alphanumeric());
        if end_ok {
            ends.push(compact.len());
        }
        if ends
            .iter()
            .any(|&n| (15..=34).contains(&n) && iban_ok(&compact[..n]))
        {
            return true;
        }
    }
    false
}

fn iban_ok(iban: &str) -> bool {
    let moved = iban[4..].chars().chain(iban[..4].chars());
    let mut rem: u32 = 0;
    for c in moved {
        let v = match c.to_digit(36) {
            Some(v) => v,
            None => return false,
        };
        rem = if v < 10 {
            (rem * 10 + v) % 97
        } else {
            (rem * 100 + v) % 97
        };
    }
    rem == 1
}

// ---- Government ID numbers ----

pub(super) const GOV: &[(&str, &str)] = &[
    ("passport", "number"),
    ("passport", "no"),
    ("national", "id"),
    ("national", "insurance"),
    ("social", "security"),
    ("tax", "id"),
    ("id", "number"),
    ("license", "number"),
    ("licence", "number"),
    ("ni", "number"),
];

pub(super) fn id_value(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && v.len() >= 5 && digits(v) >= 4
}

/// A US social security number, `ddd-dd-dddd`, in the ranges issued;
/// the caller reads spaced groups as dashed ones.
pub(super) fn has_ssn(text: &str) -> bool {
    let b = text.as_bytes();
    let edge = |i: usize| b.get(i).is_none_or(|c| !c.is_ascii_digit() && *c != b'-');
    (0..b.len().saturating_sub(10)).any(|i| {
        let s = &b[i..i + 11];
        let shape = s.iter().enumerate().all(|(j, c)| match j {
            3 | 6 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
        if !shape || (i > 0 && !edge(i - 1)) || !edge(i + 11) {
            return false;
        }
        let (area, group, serial) = (&s[0..3], &s[4..6], &s[7..11]);
        area != b"000" && area != b"666" && area[0] != b'9' && group != b"00" && serial != b"0000"
    })
}

/// A UK National Insurance number: two letters, six digits (in pairs or
/// not) and a letter A to D.
pub(super) fn has_ni(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    // The next character, after one optional space, if `want` takes it.
    fn take(chars: &[char], i: &mut usize, want: fn(char) -> bool) -> bool {
        if chars.get(*i) == Some(&' ') {
            *i += 1;
        }
        let ok = chars.get(*i).is_some_and(|c| want(*c));
        *i += 1;
        ok
    }
    let letter = |c: Option<&char>, not: &str| {
        c.is_some_and(|c| c.is_ascii_uppercase() && !not.contains(*c))
    };
    (0..chars.len()).any(|start| {
        if start > 0 && chars[start - 1].is_ascii_alphanumeric() {
            return false;
        }
        if !letter(chars.get(start), "DFIQUV") || !letter(chars.get(start + 1), "DFIOQUV") {
            return false;
        }
        let mut i = start + 2;
        let six = (0..6).all(|_| take(&chars, &mut i, |c| c.is_ascii_digit()));
        let suffix = six && take(&chars, &mut i, |c| ('A'..='D').contains(&c));
        let end = chars.get(i).is_none_or(|c| !c.is_ascii_alphanumeric());
        let prefix: String = chars[start..start + 2].iter().collect();
        suffix && end && !["BG", "GB", "NK", "KN", "TN", "NT", "ZZ"].contains(&prefix.as_str())
    })
}
