// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ASCII form of a host name label that holds other letters: `xn--`
//! and the label's punycode (RFC 3492), as a URL's host is written. Only
//! letters whose ASCII form is certain are taken: lower-case letters of
//! the Latin, Greek and Cyrillic blocks, kana, Hangul syllables and the
//! common ideographs that the name mapping leaves as they are. Any other
//! letter is refused, so a pattern never stands for a host it does not
//! name. Pure functions.

const BASE: u32 = 36;
const T_MIN: u32 = 1;
const T_MAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;

/// Whether `c`, not ASCII, has one certain ASCII form in a host name.
pub(crate) fn certain(c: char) -> bool {
    let u = c as u32;
    let latin = (0xE0..=0xFF).contains(&u) && u != 0xF7;
    let latin_a = (0x100..=0x17F).contains(&u)
        && c.is_lowercase()
        && !matches!(u, 0x133 | 0x140 | 0x149 | 0x17F);
    let greek = (0x3AC..=0x3CE).contains(&u) && u != 0x3C2;
    let cyrillic = (0x430..=0x45F).contains(&u);
    let kana = (0x3041..=0x3096).contains(&u) || (0x30A1..=0x30FA).contains(&u);
    let hangul = (0xAC00..=0xD7A3).contains(&u);
    let ideograph = (0x4E00..=0x9FFF).contains(&u);
    latin || latin_a || greek || cyrillic || kana || hangul || ideograph
}

fn digit(d: u32) -> char {
    match d {
        0..=25 => (b'a' + d as u8) as char,
        _ => (b'0' + (d - 26) as u8) as char,
    }
}

fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > ((BASE - T_MIN) * T_MAX) / 2 {
        delta /= BASE - T_MIN;
        k += BASE;
    }
    k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
}

/// The punycode of `label`, without `xn--`; `None` on overflow.
pub(crate) fn encode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(|c| c as u32).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut h) = (INITIAL_N, 0u32, INITIAL_BIAS, basic);
    while (h as usize) < input.len() {
        let m = input.iter().copied().filter(|&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_encode_as_the_rfc_says() {
        for (label, code) in [
            ("bücher", "bcher-kva"),
            ("münchen", "mnchen-3ya"),
            ("ü", "tda"),
            ("пример", "e1afmkfd"),
            ("例子", "fsqu00a"),
        ] {
            assert_eq!(encode(label).as_deref(), Some(code), "{label}");
        }
    }

    #[test]
    fn only_certain_letters_are_taken() {
        for c in ['ü', 'é', 'ā', 'ž', 'ά', 'ж', 'あ', 'カ', '한', '例'] {
            assert!(certain(c), "{c}");
        }
        // Upper case, mapped, deviating, compatibility and marks.
        for c in ['Ü', 'ß', 'ſ', 'ĳ', 'ς', 'ａ', '①', 'ﬁ', '\u{308}', '÷'] {
            assert!(!certain(c), "{c}");
        }
    }
}
