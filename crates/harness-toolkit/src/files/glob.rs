// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Wildcards for names (`docs/kits-files.md`), matched without letter
//! case: `*` any run of characters but `/`; `**` any run with `/` (as a
//! whole segment `**/` also matches no segment); `?` one character but
//! `/`; `[abc]`, `[a-z]`, `[!a]` or `[^a]` one character of the class;
//! `{a,b}` one of the alternatives (not nested; each may hold `*` and
//! `?`); `\` makes the next character literal. Written by hand.

/// The longest pattern, in bytes.
pub const PATTERN_MAX: usize = 1000;

/// A wildcard or pattern error: the reason and the character position,
/// from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPattern {
    /// Why it does not compile.
    pub reason: &'static str,
    /// Where, in characters from 1.
    pub at: usize,
}

impl BadPattern {
    /// "The pattern does not compile: REASON at character N."
    pub fn message(&self) -> String {
        format!(
            "The pattern does not compile: {} at character {}.",
            self.reason, self.at
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Char(char),
    /// `*`: a run without `/`.
    Star,
    /// `**`: any run.
    Stars,
    /// `**/` at a segment start: no segment, or any run ending in `/`.
    StarsSlash,
    /// `?`.
    One,
    /// A class: negated, and its ranges.
    Class(bool, Vec<(char, char)>),
    /// Alternatives.
    Alt(Vec<Vec<Token>>),
}

/// A compiled wildcard.
#[derive(Clone, Debug)]
pub struct Glob {
    tokens: Vec<Token>,
    slash: bool,
}

fn low(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn class(chars: &[char], i: &mut usize, open: usize) -> Result<Token, BadPattern> {
    let unclosed = BadPattern {
        reason: "unclosed [",
        at: open + 1,
    };
    let neg = matches!(chars.get(*i), Some('!' | '^'));
    if neg {
        *i += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    loop {
        let mut c = *chars.get(*i).ok_or(unclosed.clone())?;
        if c == ']' && !first {
            *i += 1;
            return Ok(Token::Class(neg, ranges));
        }
        first = false;
        if c == '\\' {
            *i += 1;
            c = *chars.get(*i).ok_or(unclosed.clone())?;
        }
        *i += 1;
        let mut hi = c;
        if chars.get(*i) == Some(&'-') && chars.get(*i + 1).is_some_and(|n| *n != ']') {
            hi = chars[*i + 1];
            *i += 2;
        }
        ranges.push((low(c), low(hi)));
    }
}

fn tokens(chars: &[char], i: &mut usize, inside: bool) -> Result<Vec<Token>, BadPattern> {
    let mut out = Vec::new();
    while let Some(&c) = chars.get(*i) {
        if inside && (c == ',' || c == '}') {
            break;
        }
        *i += 1;
        out.push(match c {
            '\\' => {
                let next = chars.get(*i).copied();
                *i += usize::from(next.is_some());
                Token::Char(low(next.unwrap_or('\\')))
            }
            '*' if chars.get(*i) == Some(&'*') => {
                *i += 1;
                let starts = *i == 2 || chars.get(*i - 3) == Some(&'/');
                if starts && chars.get(*i) == Some(&'/') {
                    *i += 1;
                    Token::StarsSlash
                } else {
                    Token::Stars
                }
            }
            '*' => Token::Star,
            '?' => Token::One,
            '[' => class(chars, i, *i - 1)?,
            '{' if !inside => {
                let open = *i - 1;
                let mut alts = Vec::new();
                loop {
                    alts.push(tokens(chars, i, true)?);
                    match chars.get(*i) {
                        Some(',') => *i += 1,
                        Some('}') => {
                            *i += 1;
                            break;
                        }
                        _ => {
                            return Err(BadPattern {
                                reason: "unclosed {",
                                at: open + 1,
                            })
                        }
                    }
                }
                Token::Alt(alts)
            }
            c => Token::Char(low(c)),
        });
    }
    Ok(out)
}

fn run(t: &[Token], s: &[char]) -> bool {
    let Some((first, rest)) = t.split_first() else {
        return s.is_empty();
    };
    match first {
        Token::Char(c) => s.first() == Some(c) && run(rest, &s[1..]),
        Token::One => s.first().is_some_and(|c| *c != '/') && run(rest, &s[1..]),
        Token::Class(neg, ranges) => {
            s.first().is_some_and(|c| {
                let hit = ranges.iter().any(|(a, b)| a <= c && c <= b);
                hit != *neg && *c != '/'
            }) && run(rest, &s[1..])
        }
        Token::Star => (0..=s.len())
            .take_while(|&n| n == 0 || s[n - 1] != '/')
            .any(|n| run(rest, &s[n..])),
        Token::Stars => (0..=s.len()).any(|n| run(rest, &s[n..])),
        Token::StarsSlash => {
            run(rest, s) || (1..=s.len()).any(|n| s[n - 1] == '/' && run(rest, &s[n..]))
        }
        Token::Alt(alts) => alts.iter().any(|a| {
            let mut whole = a.clone();
            whole.extend_from_slice(rest);
            run(&whole, s)
        }),
    }
}

impl Glob {
    /// Compile a wildcard.
    pub fn compile(pattern: &str) -> Result<Glob, BadPattern> {
        if pattern.len() > PATTERN_MAX {
            return Err(BadPattern {
                reason: "pattern too long",
                at: PATTERN_MAX + 1,
            });
        }
        let chars: Vec<char> = pattern.chars().collect();
        let tokens = tokens(&chars, &mut 0, false)?;
        Ok(Glob {
            slash: pattern.contains('/'),
            tokens,
        })
    }

    /// Whether the pattern holds `*`, `?`, `[` or `{` outside an escape.
    pub fn is_wild(query: &str) -> bool {
        let mut escaped = false;
        for c in query.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '*' | '?' | '[' | '{' => return true,
                _ => {}
            }
        }
        false
    }

    /// `path` is inside the searched folder, `/` separated. A pattern
    /// without `/` is matched against the base name at any depth.
    pub fn matches(&self, path: &str) -> bool {
        let target = match self.slash {
            true => path,
            false => path.rsplit('/').next().unwrap_or(path),
        };
        self.matches_whole(target)
    }

    /// Whether the pattern matches all of `text`.
    pub fn matches_whole(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().map(low).collect();
        run(&self.tokens, &chars)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &str, s: &str) -> bool {
        Glob::compile(p).unwrap().matches(s)
    }

    #[test]
    fn the_wildcard_subset() {
        assert!(m("*.md", "sub/b.MD"));
        assert!(!m("*.md", "a.mdx"));
        assert!(m("sub/*.md", "sub/b.md") && !m("sub/*.md", "sub/x/b.md"));
        assert!(m("**/b.md", "b.md") && m("**/b.md", "x/y/b.md"));
        assert!(m("a/**", "a/b/c"));
        assert!(m("?.md", "a.md") && !m("?.md", "ab.md"));
        assert!(m("[a-c].md", "b.md") && !m("[!a-c].md", "b.md") && m("[^a].md", "z.md"));
        assert!(m("*.{md,txt}", "a.txt") && !m("*.{md,txt}", "a.rs"));
        assert!(m("a\\*b", "a*b") && !m("a\\*b", "axb"));
        assert!(Glob::is_wild("*.md") && !Glob::is_wild("a\\*b") && !Glob::is_wild("notes"));
        let bad = Glob::compile("a[bc").unwrap_err();
        assert_eq!(
            bad.message(),
            "The pattern does not compile: unclosed [ at character 2."
        );
        assert_eq!(Glob::compile("x{a,b").unwrap_err().reason, "unclosed {");
        let long = Glob::compile(&"a".repeat(1001)).unwrap_err();
        assert_eq!((long.reason, long.at), ("pattern too long", 1001));
    }
}
