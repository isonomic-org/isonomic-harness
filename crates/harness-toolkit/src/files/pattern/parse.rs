// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pattern parser: the syntax tree, or the reason a pattern does not
//! compile and the character (from 1) where.

use super::{Assert, BadPattern, Item, Node, Set};

/// The characters `\` makes literal.
const ESCAPABLE: &str = "\\.[](){}*+?^$/-|";
/// The most a counted repeat may ask for.
const COUNT_MAX: u32 = 100;

struct Parser {
    chars: Vec<char>,
    at: usize,
}

fn bad(reason: &'static str, at: usize) -> BadPattern {
    BadPattern { reason, at: at + 1 }
}

/// The tree and whether the whole pattern ignores letter case.
pub(super) fn parse(pattern: &str) -> Result<(Node, bool), BadPattern> {
    let mut p = Parser {
        chars: pattern.chars().collect(),
        at: 0,
    };
    let fold = p.chars.starts_with(&['(', '?', 'i', ')']);
    if fold {
        p.at = 4;
    }
    let tree = p.alt()?;
    match p.peek() {
        Some(')') => Err(bad("unmatched )", p.at)),
        _ => Ok((tree, fold)),
    }
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek();
        self.at += usize::from(c.is_some());
        c
    }

    fn alt(&mut self) -> Result<Node, BadPattern> {
        let mut branches = vec![self.concat()?];
        while self.peek() == Some('|') {
            self.at += 1;
            branches.push(self.concat()?);
        }
        Ok(match branches.len() {
            1 => branches.remove(0),
            _ => Node::Alt(branches),
        })
    }

    fn concat(&mut self) -> Result<Node, BadPattern> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let start = self.at;
            let atom = self.atom()?;
            items.push(self.repeats(atom, start)?);
        }
        Ok(Node::Concat(items))
    }

    /// A counted repeat's `{n}`, `{n,}` or `{n,m}`, after the `{`.
    fn count(&mut self, open: usize) -> Result<(u32, Option<u32>), BadPattern> {
        let number = |p: &mut Parser| {
            let from = p.at;
            while p.peek().is_some_and(|c| c.is_ascii_digit()) {
                p.at += 1;
            }
            let digits: String = p.chars[from..p.at].iter().collect();
            digits.parse::<u32>().ok()
        };
        let wrong = bad("bad repeat count", open);
        let lo = number(self).ok_or(wrong.clone())?;
        let hi = match self.next() {
            Some('}') => Some(lo),
            Some(',') if self.peek() == Some('}') => {
                self.at += 1;
                None
            }
            Some(',') => {
                let hi = number(self).ok_or(wrong.clone())?;
                (self.next() == Some('}'))
                    .then_some(Some(hi))
                    .ok_or(wrong.clone())?
            }
            _ => return Err(wrong),
        };
        if lo > COUNT_MAX || hi.is_some_and(|h| h < lo || h > COUNT_MAX) {
            return Err(wrong);
        }
        Ok((lo, hi))
    }

    fn repeats(&mut self, mut atom: Node, start: usize) -> Result<Node, BadPattern> {
        let mut repeated = false;
        loop {
            let at = self.at;
            let (lo, hi) = match self.peek() {
                Some('*') => (0, None),
                Some('+') => (1, None),
                Some('?') => (0, Some(1)),
                Some('{') => {
                    self.at += 1;
                    let n = self.count(at)?;
                    self.at -= 1;
                    n
                }
                _ => return Ok(atom),
            };
            self.at += 1;
            if repeated || matches!(atom, Node::Assert(_)) {
                return Err(bad("nothing to repeat", at.max(start)));
            }
            repeated = true;
            match self.peek() {
                Some('?') => self.at += 1,
                Some('+') => return Err(bad("not supported", self.at)),
                _ => {}
            }
            atom = Node::Repeat(Box::new(atom), lo, hi);
        }
    }

    fn atom(&mut self) -> Result<Node, BadPattern> {
        let at = self.at;
        let c = self.next().unwrap_or('\0');
        Ok(match c {
            '(' => {
                if self.peek() == Some('?') {
                    let rest: String = self.chars[self.at..].iter().take(2).collect();
                    if rest != "?:" {
                        return Err(bad("not supported", at));
                    }
                    self.at += 2;
                }
                let inner = self.alt()?;
                if self.next() != Some(')') {
                    return Err(bad("unclosed group", at));
                }
                inner
            }
            '*' | '+' | '?' | '{' => return Err(bad("nothing to repeat", at)),
            '[' => self.class(at)?,
            '.' => Node::One(Set::Any),
            '^' => Node::Assert(Assert::Start),
            '$' => Node::Assert(Assert::End),
            '\\' => self
                .escape(at, false)?
                .map_or(Node::Assert(Assert::Boundary), |s| match s {
                    Escaped::Item(i) => Node::One(Set::Class(false, vec![i])),
                    Escaped::Char(c) => Node::One(Set::Char(c)),
                }),
            c => Node::One(Set::Char(c)),
        })
    }

    /// After a `\`: a class item, a character, or `None` for `\b`.
    fn escape(&mut self, at: usize, in_class: bool) -> Result<Option<Escaped>, BadPattern> {
        let Some(c) = self.next() else {
            return Err(bad("trailing backslash", at));
        };
        Ok(Some(match c {
            'd' | 'D' => Escaped::Item(Item::Digit(c == 'd')),
            'w' | 'W' => Escaped::Item(Item::Word(c == 'w')),
            's' | 'S' => Escaped::Item(Item::Space(c == 's')),
            't' => Escaped::Char('\t'),
            'b' if !in_class => return Ok(None),
            '1'..='9' | 'p' | 'P' | 'x' | 'u' | 'A' | 'z' | 'Z' | 'B' => {
                return Err(bad("not supported", at))
            }
            c if ESCAPABLE.contains(c) => Escaped::Char(c),
            _ => return Err(bad("unknown escape", at)),
        }))
    }

    fn class(&mut self, open: usize) -> Result<Node, BadPattern> {
        let unclosed = bad("unclosed [", open);
        if self.peek() == Some('[') && self.chars.get(self.at + 1) == Some(&':') {
            return Err(bad("not supported", self.at));
        }
        let negate = self.peek() == Some('^');
        self.at += usize::from(negate);
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let at = self.at;
            let c = self.next().ok_or(unclosed.clone())?;
            let item = match c {
                ']' if !first => return Ok(Node::One(Set::Class(negate, items))),
                '\\' => match self.escape(at, true)? {
                    Some(Escaped::Item(i)) => {
                        items.push(i);
                        first = false;
                        continue;
                    }
                    Some(Escaped::Char(c)) => c,
                    None => unreachable!("no boundary inside a class"),
                },
                c => c,
            };
            first = false;
            let ranged =
                self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|n| *n != ']');
            if !ranged {
                items.push(Item::Range(item, item));
                continue;
            }
            self.at += 1;
            let hi_at = self.at;
            let hi = match self.next().ok_or(unclosed.clone())? {
                '\\' => match self.escape(hi_at, true)? {
                    Some(Escaped::Char(c)) => c,
                    _ => return Err(bad("unknown escape", hi_at)),
                },
                c => c,
            };
            items.push(Item::Range(item, hi));
        }
    }
}

enum Escaped {
    Item(Item),
    Char(char),
}
