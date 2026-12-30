// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! View lines, their escaping, diffs and the reading order of recognised
//! text.

use harness_senses::screen::diff::{apply, diff, render};
use harness_senses::screen::geometry::reading_order;
use harness_senses::screen::lines::{cut, escape, format_line, parse_line, Line, NAME_MAX};
use harness_senses::screen::Recognised;

fn line(
    depth: usize,
    role: &str,
    name: Option<&str>,
    value: Option<&str>,
    r: Option<&str>,
) -> Line {
    Line {
        depth,
        role: role.into(),
        name: name.map(Into::into),
        value: value.map(Into::into),
        states: Vec::new(),
        r#ref: r.map(Into::into),
    }
}

/// A small seeded generator.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

// T-CMP-01-3
#[test]
fn parse_line_reads_role_name_value_state_ref() {
    let l = parse_line("    checkbox \"Yearly billing\" = \"off\" (focused) [ref=e6]").unwrap();
    assert_eq!(l.depth, 2);
    assert_eq!(l.role, "checkbox");
    assert_eq!(l.name.as_deref(), Some("Yearly billing"));
    assert_eq!(l.value.as_deref(), Some("off"));
    assert_eq!(l.states, ["focused"]);
    assert_eq!(l.r#ref.as_deref(), Some("e6"));
    for bad in [
        " button",
        "widget \"x\"",
        "button \"x",
        "button (sleepy)",
        "button [ref=e1] x",
        "button (focused) (disabled)",
    ] {
        assert_eq!(parse_line(bad), None, "{bad}");
    }
}

// T-CMP-04-2
#[test]
fn names_cut_at_120_values_at_200() {
    let long = "n".repeat(500);
    let name = cut(&long, NAME_MAX);
    assert_eq!(name.chars().count(), 121);
    assert!(name.ends_with('…'));
    let value = cut(&long, 200);
    assert_eq!(value.chars().count(), 201);
    assert!(value.ends_with('…'));
    assert_eq!(cut("short", 120), "short");
}

// T-CMP-07-1
#[test]
fn diff_lists_added_changed_removed() {
    let old = [
        line(0, "button", Some("New"), None, Some("e1")),
        line(0, "textbox", Some("Title"), Some(""), Some("e2")),
        line(0, "text", Some("Empty"), None, None),
    ];
    let new = [
        line(0, "button", Some("New"), None, Some("e1")),
        line(0, "textbox", Some("Title"), Some("Milk"), Some("e2")),
        line(0, "button", Some("Save"), None, Some("e3")),
    ];
    let d = diff(Some(&old), &new);
    assert_eq!(
        render(&d, "Notes", "Shopping"),
        "Changes in Notes \"Shopping\": 1 added, 1 changed, 1 removed.\n\
         + button \"Save\" [ref=e3]\n\
         ~ textbox \"Title\" = \"Milk\" [ref=e2]\n\
         - text \"Empty\""
    );
    assert!(diff(None, &new).whole);
}

/// A random view: unique names, depths that never jump by more than one.
fn view(g: &mut Lcg, n: usize, next: &mut usize) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for _ in 0..n {
        let depth = match out.last() {
            Some(l) => (l.depth + 1).min(g.below(l.depth as u64 + 2) as usize),
            None => 0,
        };
        *next += 1;
        let value = (g.below(2) == 0).then(|| format!("v{}", g.below(5)));
        out.push(line(
            depth,
            "row",
            Some(&format!("n{next}")),
            value.as_deref(),
            None,
        ));
    }
    out
}

// T-CMP-07-3
#[test]
fn diff_applied_to_old_gives_new() {
    let mut g = Lcg(7);
    for _ in 0..500 {
        let mut next = 0;
        let n = g.below(200) as usize;
        let old = view(&mut g, n, &mut next);
        let mut new = old.clone();
        for _ in 0..g.below(50) {
            let at = g.below(new.len() as u64 + 1) as usize;
            match g.below(3) {
                0 => {
                    next += 1;
                    let depth = if at == 0 { 0 } else { new[at - 1].depth };
                    new.insert(
                        at,
                        line(depth, "text", Some(&format!("n{next}")), None, None),
                    );
                }
                1 if at < new.len() => new[at].value = Some(format!("w{}", g.below(9))),
                2 if at < new.len() && new.get(at + 1).is_none_or(|l| l.depth <= new[at].depth) => {
                    new.remove(at);
                }
                _ => {}
            }
        }
        let d = diff(Some(&old), &new);
        let mut got = apply(&old, &d);
        let mut want: Vec<Line> = new
            .iter()
            .map(|l| Line {
                depth: 0,
                r#ref: None,
                ..l.clone()
            })
            .collect();
        let key = |l: &Line| format!("{:?}", l);
        got.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(got, want);
    }
}

// T-CMP-08-2
#[test]
fn recognised_boxes_sort_by_baseline_then_x() {
    let b = |t: &str, x, y| Recognised {
        text: t.into(),
        x,
        y,
    };
    let boxes = [b("B", 200, 50), b("A", 20, 52), b("C", 20, 90)];
    let order: Vec<&str> = reading_order(&boxes, 8)
        .into_iter()
        .map(|i| boxes[i].text.as_str())
        .collect();
    assert_eq!(order, ["A", "B", "C"]);
}

// T-CMP-27-1
#[test]
fn forged_line_content_cannot_escape_quotes() {
    let mut g = Lcg(27);
    let alphabet: Vec<char> = "ab \"[]\n\r\t=()ref=e1".chars().collect();
    for _ in 0..500 {
        let len = g.below(301) as usize;
        let name: String = (0..len)
            .map(|_| alphabet[g.below(alphabet.len() as u64) as usize])
            .collect();
        let real = line(1, "button", Some(&escape(&name)), None, Some("e7"));
        let written = format_line(&real);
        assert!(!written.contains('\n') && !written.contains('\r'));
        assert!(written.matches("[ref=").count() <= 1, "{written}");
        let back = parse_line(&written).expect("one element");
        assert_eq!(back.r#ref.as_deref(), Some("e7"));
        assert_eq!(back, real);
        // A name that was never escaped is escaped as it is written.
        let raw = line(0, "button", Some(&name), None, Some("e7"));
        assert_eq!(
            parse_line(&format_line(&raw)).unwrap().r#ref.as_deref(),
            Some("e7")
        );
    }
}
