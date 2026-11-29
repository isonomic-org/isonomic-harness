// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The header reader's line grammar: the part of YAML the skill format
//! uses, and nothing else. A header is a mapping of `key: value` lines;
//! a value is plain text, quoted text, a block of text (`|` or `>`), or
//! one nested mapping of text values. Lists, flow collections, anchors,
//! aliases and tags are refused, as the format's reference validator
//! refuses them (R16). A skill file is outside input: nothing here panics,
//! and the work is bounded by the header's size.

use crate::header::HeaderError;

/// A value in the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// Text.
    Text(String),
    /// A nested mapping of text values, in the file's order.
    Map(Vec<(String, String)>),
}

struct Cursor<'a> {
    lines: Vec<&'a str>,
    at: usize,
}

fn syntax(line: usize, message: &str) -> HeaderError {
    HeaderError::Syntax {
        line: line + 1,
        message: message.to_owned(),
    }
}

/// Leading spaces. A tab in the indentation is refused.
fn indent(line: &str, no: usize) -> Result<usize, HeaderError> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    if line[spaces..].starts_with('\t') {
        return Err(syntax(no, "tabs cannot indent a header line"));
    }
    Ok(spaces)
}

fn skippable(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

/// `key: rest`, split at the first colon that ends the line or is followed
/// by white space.
fn split_key(content: &str) -> Option<(&str, &str)> {
    let mut from = 0;
    while let Some(i) = content[from..].find(':') {
        let at = from + i;
        let rest = &content[at + 1..];
        if rest.chars().next().is_none_or(char::is_whitespace) {
            return Some((content[..at].trim_end(), rest));
        }
        from = at + 1;
    }
    None
}

fn key_ok(key: &str) -> bool {
    !key.is_empty()
        && !key
            .chars()
            .any(|c| c.is_whitespace() || "\"'[]{},#&*!|>%@`".contains(c))
}

/// A plain value without its trailing comment.
fn uncomment(text: &str) -> &str {
    let mut prev_space = true;
    for (i, c) in text.char_indices() {
        if c == '#' && prev_space {
            return text[..i].trim_end();
        }
        prev_space = c.is_whitespace();
    }
    text.trim_end()
}

impl<'a> Cursor<'a> {
    fn peek(&mut self) -> Option<&'a str> {
        while self.lines.get(self.at).is_some_and(|l| skippable(l)) {
            self.at += 1;
        }
        self.lines.get(self.at).copied()
    }

    fn mapping(&mut self, level: usize, nested: bool) -> Result<Vec<(String, Node)>, HeaderError> {
        let mut out: Vec<(String, Node)> = Vec::new();
        while let Some(line) = self.peek() {
            let no = self.at;
            let ind = indent(line, no)?;
            if ind < level {
                break;
            }
            if ind > level {
                return Err(syntax(no, "unexpected indentation"));
            }
            let content = &line[ind..];
            if content == "-" || content.starts_with("- ") {
                return Err(if nested || !out.is_empty() {
                    syntax(no, "lists are not part of the skill format")
                } else {
                    HeaderError::NotAMapping
                });
            }
            let Some((key, rest)) = split_key(content) else {
                return Err(if nested || !out.is_empty() {
                    syntax(no, "expected `key: value`")
                } else {
                    HeaderError::NotAMapping
                });
            };
            if !key_ok(key) {
                return Err(syntax(no, "a key is plain text without spaces or quotes"));
            }
            if out.iter().any(|(k, _)| k == key) {
                return Err(syntax(no, "a key is given twice"));
            }
            self.at += 1;
            let value = self.value(rest, ind, no, nested)?;
            out.push((key.to_owned(), value));
        }
        Ok(out)
    }

    fn value(
        &mut self,
        rest: &'a str,
        key_indent: usize,
        no: usize,
        nested: bool,
    ) -> Result<Node, HeaderError> {
        let v = rest.trim_start();
        let v = if v.starts_with('#') { "" } else { v };
        let Some(first) = v.chars().next() else {
            return self.after_empty(key_indent, nested);
        };
        match first {
            '|' | '>' => self.block(uncomment(v), key_indent, no).map(Node::Text),
            '"' | '\'' => {
                let (text, after) = quoted(v, first, no)?;
                let after = after.trim_start();
                if !after.is_empty() && !after.starts_with('#') {
                    return Err(syntax(no, "text follows the closing quote"));
                }
                Ok(Node::Text(text))
            }
            '[' | '{' => Err(syntax(
                no,
                "flow collections are not part of the skill format",
            )),
            '&' | '*' | '!' => Err(syntax(
                no,
                "anchors, aliases and tags are not part of the skill format",
            )),
            '%' | '@' | '`' => Err(syntax(no, "a value cannot start with this character")),
            _ => {
                let mut text = uncomment(v).to_owned();
                self.continuation(key_indent, &mut text)?;
                Ok(Node::Text(text))
            }
        }
    }

    /// More-indented lines continue a plain value, joined by one space.
    fn continuation(&mut self, key_indent: usize, text: &mut String) -> Result<(), HeaderError> {
        while let Some(line) = self.peek() {
            if indent(line, self.at)? <= key_indent {
                break;
            }
            let more = uncomment(line.trim_start());
            // A key here is a line indented by mistake, not more text.
            if split_key(more).is_some() {
                return Err(syntax(self.at, "unexpected indentation"));
            }
            if !more.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(more);
            }
            self.at += 1;
        }
        Ok(())
    }

    /// An empty value: a nested mapping, a plain value on the next lines,
    /// or nothing.
    fn after_empty(&mut self, key_indent: usize, nested: bool) -> Result<Node, HeaderError> {
        let Some(line) = self.peek() else {
            return Ok(Node::Text(String::new()));
        };
        let no = self.at;
        let ind = indent(line, no)?;
        if ind <= key_indent {
            return Ok(Node::Text(String::new()));
        }
        let content = &line[ind..];
        if content == "-" || content.starts_with("- ") {
            return Err(syntax(no, "lists are not part of the skill format"));
        }
        if split_key(content).is_some_and(|(k, _)| key_ok(k)) {
            if nested {
                return Err(syntax(no, "a nested value must be text"));
            }
            let pairs = self.mapping(ind, true)?;
            let mut out = Vec::with_capacity(pairs.len());
            for (k, v) in pairs {
                match v {
                    Node::Text(t) => out.push((k, t)),
                    Node::Map(_) => return Err(syntax(no, "a nested value must be text")),
                }
            }
            return Ok(Node::Map(out));
        }
        let mut text = String::new();
        self.continuation(key_indent, &mut text)?;
        Ok(Node::Text(text))
    }

    /// A block of text: `|` keeps line breaks, `>` folds them to spaces.
    fn block(&mut self, head: &str, key_indent: usize, no: usize) -> Result<String, HeaderError> {
        let folded = head.starts_with('>');
        let (mut chomp, mut explicit) = (' ', None);
        for c in head[1..].chars() {
            match c {
                '-' | '+' if chomp == ' ' => chomp = c,
                '1'..='9' if explicit.is_none() => explicit = c.to_digit(10).map(|d| d as usize),
                _ => return Err(syntax(no, "text cannot follow `|` or `>` on its line")),
            }
        }
        let mut width = explicit.map(|d| key_indent + d);
        let mut lines: Vec<&str> = Vec::new();
        while let Some(line) = self.lines.get(self.at).copied() {
            if line.trim().is_empty() {
                lines.push("");
                self.at += 1;
                continue;
            }
            // Inside a block a tab after the indentation is text.
            let ind = line.len() - line.trim_start_matches(' ').len();
            if ind <= key_indent {
                break;
            }
            let w = *width.get_or_insert(ind);
            if ind < w {
                return Err(syntax(self.at, "a block line is indented too little"));
            }
            lines.push(&line[w..]);
            self.at += 1;
        }
        let trailing = lines.iter().rev().take_while(|l| l.is_empty()).count();
        let body = &lines[..lines.len() - trailing];
        let mut text = if folded {
            body.split(|l| l.is_empty())
                .map(|p| p.join(" "))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            body.join("\n")
        };
        match chomp {
            '-' => {}
            '+' => text.push_str(&"\n".repeat(trailing + usize::from(!body.is_empty()))),
            _ if !text.is_empty() => text.push('\n'),
            _ => {}
        }
        Ok(text)
    }
}

/// A quoted value on one line: the text, and what follows the closing
/// quote.
fn quoted(v: &str, quote: char, no: usize) -> Result<(String, &str), HeaderError> {
    let mut out = String::new();
    let mut chars = v[1..].char_indices();
    while let Some((i, c)) = chars.next() {
        if c == quote {
            let after = &v[1 + i + 1..];
            if quote == '\'' && after.starts_with('\'') {
                out.push('\'');
                chars.next();
                continue;
            }
            return Ok((out, after));
        }
        if c == '\\' && quote == '"' {
            let Some((_, e)) = chars.next() else { break };
            let code = |n: usize, chars: &mut std::str::CharIndices<'_>| {
                let hex: String = chars.take(n).map(|(_, h)| h).collect();
                (hex.len() == n && hex.chars().all(|h| h.is_ascii_hexdigit()))
                    .then(|| u32::from_str_radix(&hex, 16).ok())
                    .flatten()
                    .and_then(char::from_u32)
            };
            let made = match e {
                'n' => Some('\n'),
                't' => Some('\t'),
                'r' => Some('\r'),
                '0' => Some('\0'),
                '"' | '\\' | '/' | ' ' => Some(e),
                'x' => code(2, &mut chars),
                'u' => code(4, &mut chars),
                _ => None,
            };
            match made {
                Some(m) => out.push(m),
                None => return Err(syntax(no, "an escape in quoted text is not known")),
            }
            continue;
        }
        out.push(c);
    }
    Err(syntax(no, "quoted text must close on its own line"))
}

/// Read the header's lines into keys and values, in the file's order.
pub fn read(header: &str) -> Result<Vec<(String, Node)>, HeaderError> {
    let mut cursor = Cursor {
        lines: header.lines().collect(),
        at: 0,
    };
    let pairs = cursor.mapping(0, false)?;
    if pairs.is_empty() {
        return Err(HeaderError::NotAMapping);
    }
    Ok(pairs)
}
