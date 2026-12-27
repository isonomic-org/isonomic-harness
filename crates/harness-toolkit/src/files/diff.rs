// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a change did to a file, by whole lines: counts always, and hunks
//! with three lines of context when the texts and the change are small.

/// The largest text, in bytes, that is diffed.
pub const DIFF_TEXT_MAX: usize = 262_144;
/// The edit distance past which the diff gives up.
pub const DIFF_DISTANCE_MAX: usize = 1_000;
/// Hunks over this many lines in all are not kept.
pub const HUNK_LINES_MAX: usize = 200;
/// Hunks over this many bytes in all are not kept.
pub const HUNK_BYTES_MAX: usize = 16_384;
const CONTEXT: usize = 3;

/// One group of changed lines with its context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// First old line, from 1 (1 when the old side is empty).
    pub old_start: usize,
    /// Old lines in the hunk.
    pub old_lines: usize,
    /// First new line, from 1.
    pub new_start: usize,
    /// New lines in the hunk.
    pub new_lines: usize,
    /// The lines, each with a prefix of space, `-` or `+`, ending `\n`.
    pub text: String,
}

/// What changed between two texts, by line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
    /// The hunks, when the diff ran and they are small.
    pub hunks: Option<Vec<Hunk>>,
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Del,
    Add,
}

/// The shortest edit script by the greedy forward method, or `None` past
/// [`DIFF_DISTANCE_MAX`].
fn script(a: &[&str], b: &[&str]) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m).min(DIFF_DISTANCE_MAX as isize);
    let off = max + 1;
    let mut v = vec![0isize; (2 * off + 1) as usize];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
                v[i + 1]
            } else {
                v[i - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                return Some(back(&trace, off, d, n, m));
            }
            k += 2;
        }
    }
    None
}

fn back(trace: &[Vec<isize>], off: isize, last: isize, n: isize, m: isize) -> Vec<Op> {
    let (mut x, mut y) = (n, m);
    let mut ops = Vec::new();
    for d in (0..=last).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let i = (k + off) as usize;
        let prev_k = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
            k + 1
        } else {
            k - 1
        };
        let px = v[(prev_k + off) as usize];
        let py = px - prev_k;
        while x > px && y > py {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            ops.push(if x == px { Op::Add } else { Op::Del });
        }
        x = px;
        y = py;
    }
    ops.reverse();
    ops
}

/// What changed from `old` to `new`.
pub fn delta(old: &str, new: &str) -> Delta {
    let (a, b) = (lines(old), lines(new));
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let post = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[pre..a.len() - post], &b[pre..b.len() - post]);
    let plain = Delta {
        added: bm.len(),
        removed: am.len(),
        hunks: None,
    };
    if old.len() > DIFF_TEXT_MAX || new.len() > DIFF_TEXT_MAX {
        return plain;
    }
    let Some(mid) = script(am, bm) else {
        return plain;
    };
    let mut ops = vec![Op::Same; pre];
    ops.extend(mid);
    ops.extend(std::iter::repeat_n(Op::Same, post));
    let added = ops.iter().filter(|o| **o == Op::Add).count();
    let removed = ops.iter().filter(|o| **o == Op::Del).count();
    let hunks = hunks(&ops, &a, &b);
    let lines: usize = hunks.iter().map(|h| h.text.lines().count()).sum();
    let bytes: usize = hunks.iter().map(|h| h.text.len()).sum();
    let small = lines <= HUNK_LINES_MAX && bytes <= HUNK_BYTES_MAX;
    Delta {
        added,
        removed,
        hunks: small.then_some(hunks),
    }
}

fn hunks(ops: &[Op], a: &[&str], b: &[&str]) -> Vec<Hunk> {
    // Runs of changes, as index ranges into `ops`, joined when their
    // context touches.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        if *op == Op::Same {
            continue;
        }
        match runs.last_mut() {
            Some(r) if i <= r.1 + 2 * CONTEXT => r.1 = i,
            _ => runs.push((i, i)),
        }
    }
    // Old and new line numbers before each op.
    let (mut oi, mut ni) = (0, 0);
    let mut at = Vec::with_capacity(ops.len() + 1);
    for op in ops {
        at.push((oi, ni));
        match op {
            Op::Same => (oi, ni) = (oi + 1, ni + 1),
            Op::Del => oi += 1,
            Op::Add => ni += 1,
        }
    }
    at.push((oi, ni));
    let show = |l: &str| {
        l.strip_suffix('\n')
            .map_or(l, |s| s.strip_suffix('\r').unwrap_or(s))
            .to_owned()
    };
    runs.into_iter()
        .map(|(s, e)| {
            let (s, e) = (s.saturating_sub(CONTEXT), (e + CONTEXT + 1).min(ops.len()));
            let mut text = String::new();
            let (mut dels, mut adds) = (String::new(), String::new());
            let flush = |text: &mut String, dels: &mut String, adds: &mut String| {
                text.push_str(dels);
                text.push_str(adds);
                dels.clear();
                adds.clear();
            };
            for i in s..e {
                let (o, n) = at[i];
                match ops[i] {
                    Op::Same => {
                        flush(&mut text, &mut dels, &mut adds);
                        text.push_str(&format!(" {}\n", show(a[o])));
                    }
                    Op::Del => dels.push_str(&format!("-{}\n", show(a[o]))),
                    Op::Add => adds.push_str(&format!("+{}\n", show(b[n]))),
                }
            }
            flush(&mut text, &mut dels, &mut adds);
            let ((o0, n0), (o1, n1)) = (at[s], at[e]);
            Hunk {
                old_start: if o1 > o0 { o0 + 1 } else { o0.max(1) },
                old_lines: o1 - o0,
                new_start: if n1 > n0 { n0 + 1 } else { n0.max(1) },
                new_lines: n1 - n0,
                text,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_changed_line_has_three_lines_of_context() {
        let old: String = (1..=10).map(|i| format!("{i}\n")).collect();
        let new = old.replace("5\n", "five\n");
        let d = delta(&old, &new);
        assert_eq!((d.added, d.removed), (1, 1));
        let h = d.hunks.unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(
            (
                h[0].old_start,
                h[0].old_lines,
                h[0].new_start,
                h[0].new_lines
            ),
            (2, 7, 2, 7)
        );
        assert_eq!(h[0].text, " 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n");
    }

    #[test]
    fn a_created_file_is_all_added() {
        let d = delta("", "a\nb\n");
        assert_eq!((d.added, d.removed), (2, 0));
        let h = d.hunks.unwrap();
        assert_eq!(
            (
                h[0].old_start,
                h[0].old_lines,
                h[0].new_start,
                h[0].new_lines
            ),
            (1, 0, 1, 2)
        );
        let big = delta(&"a\n".repeat(300), &"b\n".repeat(300));
        assert_eq!((big.added, big.removed, big.hunks), (300, 300, None));
    }
}
