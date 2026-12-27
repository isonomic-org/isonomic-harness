// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A command line split into simple commands, the way a shell would split
//! it, far enough to find each program and its words.

/// One simple command: its words, and whether it reads the output of the
/// one before it. A command whose output another takes as its text (a
/// command or process substitution) is preceded by one ending in `$(`.
#[derive(Debug, Default)]
pub(super) struct Simple {
    pub(super) words: Vec<String>,
    pub(super) piped: bool,
}

/// Split a command line into simple commands. Single quotes hold
/// everything; double quotes hold everything but a command substitution;
/// a backslash takes the next character as it is. The flag is false when
/// a quote or a substitution was left open.
#[allow(unused_assignments)]
pub(super) fn split(command: &str) -> (Vec<Simple>, bool) {
    let mut out: Vec<Simple> = Vec::new();
    let mut cur = Simple::default();
    let mut word = String::new();
    let mut has_word = false;
    let (mut single, mut double, mut ticked) = (false, false, false);
    // The quoting each open bracket interrupted, to take up again after it.
    let mut outer: Vec<bool> = Vec::new();
    let mut chars = command.chars().peekable();
    macro_rules! end_word {
        () => {
            if has_word {
                cur.words.push(std::mem::take(&mut word));
                has_word = false;
            }
        };
    }
    macro_rules! end_command {
        ($piped:expr) => {
            end_word!();
            let next = Simple {
                piped: $piped,
                ..Simple::default()
            };
            let done = std::mem::replace(&mut cur, next);
            if !done.words.is_empty() {
                out.push(done);
            } else {
                // Nothing stood between two separators: what the earlier
                // one said still holds.
                cur.piped |= done.piped;
            }
        };
    }
    while let Some(c) = chars.next() {
        if single {
            if c == '\'' {
                single = false;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    if n != '\n' {
                        word.push(n);
                        has_word = true;
                    }
                }
            }
            '\'' if !double => {
                single = true;
                has_word = true;
            }
            '"' => {
                double = !double;
                has_word = true;
            }
            '$' if chars.peek() == Some(&'(') => {
                chars.next();
                end_word!();
                cur.words.push("$(".into());
                end_command!(false);
                outer.push(double);
                double = false;
            }
            '`' => {
                ticked = !ticked;
                end_word!();
                if ticked {
                    cur.words.push("$(".into());
                }
                end_command!(false);
                // Inside double quotes the backticked command still runs:
                // its words are read apart, and the quotes taken up after.
                if ticked {
                    outer.push(double);
                    double = false;
                } else {
                    double = outer.pop().unwrap_or(false);
                }
            }
            _ if double => word.push(c),
            '<' if chars.peek() == Some(&'(') => {
                chars.next();
                end_word!();
                cur.words.push("$(".into());
                end_command!(false);
                outer.push(false);
            }
            '(' => {
                end_command!(false);
                outer.push(false);
            }
            ')' => {
                end_command!(false);
                double = outer.pop().unwrap_or(false);
            }
            '{' if !has_word => {
                // `{rm,-rf,build}` expands to the words `rm -rf build`.
                match braced(&mut chars) {
                    Some(words) => {
                        end_word!();
                        cur.words.extend(words);
                    }
                    None => {
                        end_command!(false);
                    }
                }
            }
            ';' | '\n' | '{' | '}' => {
                end_command!(false);
            }
            '&' => {
                if word.ends_with('<') {
                    // `<&3` copies an input: part of its word.
                    word.push(c);
                } else if chars.peek() == Some(&'>') {
                    // `&>` is a redirect: the `>` that follows takes it.
                    end_word!();
                } else {
                    if chars.peek() == Some(&'&') {
                        chars.next();
                    }
                    end_command!(false);
                }
            }
            '|' => {
                let or = chars.peek() == Some(&'|');
                // `||` and `|&` are both two characters.
                if or || chars.peek() == Some(&'&') {
                    chars.next();
                }
                end_command!(!or);
            }
            '>' => {
                // The redirect is its own word, so its target is the next.
                // A number before it only names what is redirected.
                let digits = !word.is_empty() && word.chars().all(|d| d.is_ascii_digit());
                if digits {
                    word.clear();
                    has_word = false;
                }
                end_word!();
                // `>>`, `>|` and `>&` are each one redirect: in `2>&1` the
                // `&` separates nothing.
                if matches!(chars.peek(), Some(&'>') | Some(&'|') | Some(&'&')) {
                    chars.next();
                }
                cur.words.push(">".into());
            }
            c if c.is_whitespace() => {
                end_word!();
            }
            _ => {
                word.push(c);
                has_word = true;
            }
        }
    }
    let whole = !single && !double && !ticked && outer.is_empty();
    end_command!(false);
    (out, whole)
}

/// After a `{`: when what follows up to the `}` is a list with commas and
/// no spaces, its items, and the iterator moved past the `}`. Otherwise
/// `None`, with the iterator as it was.
fn braced(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<Vec<String>> {
    let mut ahead = chars.clone();
    let mut inner = String::new();
    loop {
        match ahead.next()? {
            '}' => break,
            c if c.is_whitespace() || "{;&|<>()'\"\\`$".contains(c) => return None,
            c => inner.push(c),
        }
    }
    if !inner.contains(',') {
        return None;
    }
    *chars = ahead;
    // An empty item expands to no word at all.
    let items = inner.split(',').filter(|i| !i.is_empty());
    Some(items.map(str::to_owned).collect())
}
