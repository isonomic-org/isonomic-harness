// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The source half of the no-I/O check: which forbidden standard library
//! paths a Rust file names.
//!
//! The file is read as tokens, with comments and string literals left
//! out, so the check follows the paths the code names and not the text of
//! its lines:
//!
//! - every path of a `use` declaration is spelled out, so
//!   `use std::{fs, io::Write}` names `std::fs`;
//! - a glob import, or an alias, of a module that holds a forbidden path
//!   (`use std::*`, `use std::io as x`) is refused, since what it brings
//!   in cannot be followed. The module is known by its last segments, so
//!   one reached through an import is refused too (`use std::io;` then
//!   `use io::*`), and so is any module of that name;
//! - any path, imported or in code, is refused when it holds a forbidden
//!   path or the last segments of one (`io::stdout` for
//!   `std::io::stdout`, which an allowed `use std::io` would otherwise
//!   let through), wherever along the path they are.

/// Paths library source (`src/`) may not name: the file, network,
/// process, environment and OS modules, the standard streams, and the
/// system clock (time comes from the `Clock` trait). `std::time::Duration`
/// stays allowed.
pub const FORBIDDEN_PATHS: &[&str] = &[
    "std::fs",
    "std::net",
    "std::process",
    "std::env",
    "std::os",
    "std::io::stdin",
    "std::io::stdout",
    "std::io::stderr",
    "std::time::SystemTime",
    "std::time::Instant",
];

/// Paths a library crate's tests (`tests/`) may not name. Tests may read
/// and write files (snapshots) and read the environment.
pub const TEST_FORBIDDEN: &[&str] = &["std::net", "std::process"];

/// The findings of one crate's files, each `(path from the crate's
/// directory, text)`: one line per forbidden path a file names,
/// `<krate>/<file>:<line> names <path>`, in the order of `files`.
pub fn files(krate: &str, files: &[(String, String)], paths: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for (file, text) in files {
        for (line, bad) in forbidden(text, paths) {
            out.push(format!("{krate}/{file}:{line} names {bad}"));
        }
    }
    out
}

/// The forbidden paths `text` names, each with its line (from 1).
pub fn forbidden(text: &str, paths: &[&str]) -> Vec<(usize, String)> {
    let bad: Vec<Vec<&str>> = paths.iter().map(|p| p.split("::").collect()).collect();
    let toks = tokens(text);
    let mut found = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let line = toks[i].1;
        if toks[i].0 == "extern" && toks.get(i + 3).is_some_and(|t| t.0 == "as") {
            // `extern crate std as s` renames a crate that holds them.
            let renamed = toks.get(i + 2).map(|t| t.0.as_str());
            let held = bad.iter().filter(|b| Some(b[0]) == renamed);
            found.extend(held.map(|b| (line, b.join("::"))));
        }
        // `use<..>` in a bound is not an import.
        if toks[i].0 == "use" && toks.get(i + 1).is_none_or(|t| t.0 != "<") {
            let end = toks[i..]
                .iter()
                .position(|t| t.0 == ";")
                .map_or(toks.len(), |n| i + n);
            let mut uses = Vec::new();
            let body: Vec<&str> = toks[i + 1..end].iter().map(|t| t.0.as_str()).collect();
            expand(&body, &mut 0, &[], &mut uses);
            for u in &uses {
                if let Some(name) = used(u, &bad) {
                    found.push((line, name));
                }
            }
            i = end + 1;
            continue;
        }
        if !is_ident(&toks[i].0) {
            i += 1;
            continue;
        }
        let mut path = vec![toks[i].0.as_str()];
        let mut j = i + 1;
        while j + 1 < toks.len() && toks[j].0 == "::" && is_ident(&toks[j + 1].0) {
            path.push(toks[j + 1].0.as_str());
            j += 2;
        }
        for b in &bad {
            if names(&path, b) {
                found.push((line, b.join("::")));
            }
        }
        i = j;
    }
    found.sort();
    found.dedup();
    found
}

/// One path of a `use` declaration.
struct Use {
    path: Vec<String>,
    glob: bool,
    alias: bool,
}

/// The forbidden path a `use` path names, brings in whole, or renames.
fn used(u: &Use, bad: &[Vec<&str>]) -> Option<String> {
    let path: Vec<&str> = u.path.iter().map(String::as_str).collect();
    for b in bad {
        let inside = names(&path, b);
        if inside || ((u.glob || u.alias) && holds(&path, b)) {
            return Some(b.join("::"));
        }
    }
    None
}

/// Whether `path` may be a module that holds the forbidden path `bad`:
/// it ends with segments of `bad` that come before its last one, one
/// segment or more. `std`, `std::io` and a bare `io` (which an allowed
/// `use std::io` makes a name for the module) all hold `std::io::stdout`.
fn holds(path: &[&str], bad: &[&str]) -> bool {
    let within = &bad[..bad.len() - 1];
    (0..within.len())
        .any(|from| (from + 1..=within.len()).any(|to| path.ends_with(&within[from..to])))
}

/// Whether `path` names the forbidden path `bad`: it holds `bad`, or the
/// last segments of it (two or more), anywhere along it, so a path that
/// starts at `self`, `super` or an imported module is found too.
fn names(path: &[&str], bad: &[&str]) -> bool {
    (0..bad.len().saturating_sub(1)).any(|from| {
        let tail = &bad[from..];
        path.windows(tail.len()).any(|w| w == tail)
    })
}

/// Spell out a use tree: `a::{b, c::d}` is `a::b` and `a::c::d`.
fn expand(toks: &[&str], at: &mut usize, prefix: &[String], out: &mut Vec<Use>) {
    let mut path = prefix.to_vec();
    let (mut glob, mut alias) = (false, false);
    while *at < toks.len() {
        match toks[*at] {
            "{" => {
                *at += 1;
                while *at < toks.len() && toks[*at] != "}" {
                    expand(toks, at, &path, out);
                    if *at < toks.len() && toks[*at] == "," {
                        *at += 1;
                    }
                }
                *at += 1;
                return;
            }
            "," | "}" => break,
            "::" | "self" | "pub" => {}
            "*" => glob = true,
            "as" => {
                // `as _` only brings a trait's methods in.
                alias = toks.get(*at + 1).is_some_and(|n| *n != "_");
                *at += 1;
            }
            name => path.push(name.to_owned()),
        }
        *at += 1;
    }
    out.push(Use { path, glob, alias });
}

fn is_ident(t: &str) -> bool {
    t.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
}

/// The identifiers and punctuation of `text`, each with its line, without
/// comments, string literals and character literals.
fn tokens(text: &str) -> Vec<(String, usize)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch == '/' && next == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && next == Some('*') {
            let mut depth = 1;
            i += 2;
            while i < c.len() && depth > 0 {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 1;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 1;
                } else if c[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
        } else if ch == '"' {
            i = string_end(&c, i + 1, 0, &mut line);
        } else if ch == 'r' && raw_start(&c, i + 1).is_some() {
            let hashes = raw_start(&c, i + 1).unwrap_or(0);
            i = string_end(&c, i + 2 + hashes, hashes + 1, &mut line);
        } else if ch == '\'' {
            // A character literal closes within a few characters; a
            // lifetime does not close at all.
            let close = (i + 3..(i + 13).min(c.len())).find(|&k| c[k] == '\'');
            match (next, close) {
                (Some('\\'), Some(k)) => i = k + 1,
                (Some(_), _) if c.get(i + 2) == Some(&'\'') => i += 3,
                _ => i += 1,
            }
        } else if ch == 'r' && next == Some('#') {
            // A raw identifier is the identifier.
            i += 2;
        } else if ch.is_alphanumeric() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let word: String = c[start..i].iter().collect();
            // A byte or C string: its prefix is not a name, and a raw one
            // has no escapes.
            let raw = matches!(word.as_str(), "br" | "cr").then(|| raw_start(&c, i));
            match (word.as_str(), raw.flatten()) {
                (_, Some(hashes)) => i = string_end(&c, i + 1 + hashes, hashes + 1, &mut line),
                ("b" | "c", _) if c.get(i) == Some(&'"') => {}
                _ => out.push((word, line)),
            }
        } else if ch == ':' && next == Some(':') {
            out.push(("::".to_owned(), line));
            i += 2;
        } else {
            if !ch.is_whitespace() {
                out.push((ch.to_string(), line));
            }
            i += 1;
        }
    }
    out
}

/// The number of `#` before the quote of a raw string that starts at
/// `at` (just past its `r`), when one starts there.
fn raw_start(c: &[char], at: usize) -> Option<usize> {
    let hashes = c[at.min(c.len())..]
        .iter()
        .take_while(|x| **x == '#')
        .count();
    (c.get(at + hashes) == Some(&'"')).then_some(hashes)
}

/// The index just past a string's closing quote. `raw` is 0 for a plain
/// string, and one more than its number of `#` for a raw one.
fn string_end(c: &[char], mut i: usize, raw: usize, line: &mut usize) -> usize {
    while i < c.len() {
        match c[i] {
            '\n' => *line += 1,
            '\\' if raw == 0 => i += 1,
            '"' if raw == 0 => return i + 1,
            '"' if c[i + 1..].iter().take_while(|x| **x == '#').count() >= raw - 1 => {
                return i + raw;
            }
            _ => {}
        }
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::forbidden;

    const PATHS: &[&str] = &["std::fs", "std::net", "std::io::stdout"];

    fn names(text: &str) -> Vec<String> {
        forbidden(text, PATHS).into_iter().map(|f| f.1).collect()
    }

    #[test]
    fn a_grouped_or_nested_import_is_found() {
        assert_eq!(names("use std::fs;"), ["std::fs"]);
        assert_eq!(names("use std::{fs, sync::Arc};"), ["std::fs"]);
        assert_eq!(
            names("use std::{\n    io::{self, stdout},\n};"),
            ["std::io::stdout"]
        );
        assert_eq!(names("pub(crate) use ::std::fs::File as F;"), ["std::fs"]);
        assert_eq!(
            forbidden("\n\nuse std::{fs};", PATHS),
            [(3, "std::fs".to_owned())]
        );
    }

    #[test]
    fn a_glob_or_an_alias_of_a_holding_module_is_refused() {
        assert_eq!(names("use std::*;"), ["std::fs"]);
        assert_eq!(names("use std::io::*;"), ["std::io::stdout"]);
        assert_eq!(names("use std::io as sio;"), ["std::io::stdout"]);
        assert_eq!(names("use std as s;"), ["std::fs"]);
    }

    #[test]
    fn a_glob_or_an_alias_of_an_imported_module_is_refused() {
        // `use std::io` is allowed; what a later glob of `io` brings in,
        // a bare `stdout()` among it, cannot be followed.
        let glob = "use std::io;\nuse io::*;\nfn f() { stdout(); }";
        assert_eq!(forbidden(glob, PATHS), [(2, "std::io::stdout".to_owned())]);
        assert_eq!(names("use std::io;\nuse io as x;"), ["std::io::stdout"]);
        assert_eq!(names("use std::io;\nuse self::io::*;"), ["std::io::stdout"]);
        assert_eq!(
            names("use std::io::{self};\nuse io::{*};"),
            ["std::io::stdout"]
        );
        assert_eq!(names("use std::io::{self as x};"), ["std::io::stdout"]);
        assert_eq!(names("use ::std::{io::*};"), ["std::io::stdout"]);
        // A module that only shares a forbidden path's last segment, or
        // lies below an allowed one, holds nothing forbidden.
        assert_eq!(names("use crate::stdout::*;"), Vec::<String>::new());
        assert_eq!(names("use std::io::prelude::*;"), Vec::<String>::new());
        assert_eq!(names("use std::sync as s;"), Vec::<String>::new());
    }

    #[test]
    fn a_path_in_code_is_found_by_its_last_segments() {
        assert_eq!(names("fn f() { std::fs::read(\"x\"); }"), ["std::fs"]);
        assert_eq!(
            names("use std::io;\nfn f() { io::stdout(); }"),
            ["std::io::stdout"]
        );
        assert_eq!(
            names("fn f() -> ::std::net::TcpStream { todo!() }"),
            ["std::net"]
        );
    }

    #[test]
    fn a_path_is_found_however_it_is_reached_or_spelled() {
        assert_eq!(names("use std::io;\nuse io::stdout;"), ["std::io::stdout"]);
        assert_eq!(names("fn f() { self::io::stdout(); }"), ["std::io::stdout"]);
        assert_eq!(
            names("fn f() { super::io::stdout(); }"),
            ["std::io::stdout"]
        );
        assert_eq!(names("fn f() { std::r#fs::read(1); }"), ["std::fs"]);
        assert_eq!(names("use std::r#fs;"), ["std::fs"]);
        assert_eq!(
            names("extern crate std as s;"),
            ["std::fs", "std::io::stdout", "std::net"]
        );
        // Code after a byte string, raw or not, is still read.
        let after = "const X: &[u8] = br#\"\"\"#; use std::fs; const Y: &str = \"\";";
        assert_eq!(names(after), ["std::fs"]);
        let after = "const X: &[u8] = br\"\\\"; use std::fs; const Y: &str = \"\";";
        assert_eq!(names(after), ["std::fs"]);
        assert_eq!(
            names("const X: &[u8] = b\"use std::net\"; use std::fs;"),
            ["std::fs"]
        );
        // A `use<>` bound does not hide what follows it.
        let bound = "fn f() -> impl Sized + use<> { std::fs::read(1); }";
        assert_eq!(names(bound), ["std::fs"]);
    }

    #[test]
    fn what_is_allowed_or_not_code_passes() {
        let ok = [
            "use std::io::{self, Write as _};",
            "use std::sync::{Arc, Mutex};",
            "use std::collections::*;",
            "// use std::fs;\n/* std::fs /* nested */ std::net */",
            "const A: &str = \"use std::fs; std::net\";",
            "const B: &str = r#\"std::fs \" still \"# ;",
            "fn f<'a>(x: &'a str) -> char { let _ = '\"'; let _ = '\\''; 'x' }",
            "mod fs { pub fn read() {} }\nfn g() { fs::read(); files::fs::read(); }",
            "fn net() { let std = 1; let fs = std; }",
        ];
        for text in ok {
            assert_eq!(names(text), Vec::<String>::new(), "{text}");
        }
        // Code after a string or a character literal is still read.
        assert_eq!(names("const A: &str = \"x\"; use std::fs;"), ["std::fs"]);
        assert_eq!(names("const C: char = '\"'; use std::net;"), ["std::net"]);
    }
}
