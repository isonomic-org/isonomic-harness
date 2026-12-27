// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pattern program and its matcher: a set of program positions per
//! input character, each with the earliest start that reached it, so the
//! leftmost match is found in one pass without backtracking.

use super::{is_word, Assert, Item, Node, Set};

/// One step of the program.
#[derive(Clone, Debug)]
pub(super) enum Op {
    /// Take one character of this set.
    Take(Set),
    /// A zero-width test.
    Test(Assert),
    /// Go on at both, the first preferred.
    Split(usize, usize),
    /// Go on there.
    Jump(usize),
    /// A match.
    Done,
}

fn low(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn fold_set(set: &Set) -> Set {
    match set {
        Set::Char(c) => Set::Char(low(*c)),
        Set::Class(neg, items) => {
            let items = items
                .iter()
                .map(|i| match i {
                    Item::Range(a, b) => Item::Range(low(*a), low(*b)),
                    other => other.clone(),
                })
                .collect();
            Set::Class(*neg, items)
        }
        Set::Any => Set::Any,
    }
}

fn emit(node: &Node, fold: bool, out: &mut Vec<Op>) {
    match node {
        Node::One(set) => out.push(Op::Take(if fold { fold_set(set) } else { set.clone() })),
        Node::Assert(a) => out.push(Op::Test(*a)),
        Node::Concat(items) => items.iter().for_each(|n| emit(n, fold, out)),
        Node::Alt(branches) => {
            let mut jumps = Vec::new();
            for (i, b) in branches.iter().enumerate() {
                if i + 1 < branches.len() {
                    let split = out.len();
                    out.push(Op::Split(split + 1, 0));
                    emit(b, fold, out);
                    jumps.push(out.len());
                    out.push(Op::Jump(0));
                    let next = out.len();
                    out[split] = Op::Split(split + 1, next);
                } else {
                    emit(b, fold, out);
                }
            }
            let end = out.len();
            for j in jumps {
                out[j] = Op::Jump(end);
            }
        }
        Node::Repeat(inner, lo, hi) => {
            for _ in 0..*lo {
                emit(inner, fold, out);
            }
            match hi {
                None => {
                    let split = out.len();
                    out.push(Op::Split(split + 1, 0));
                    emit(inner, fold, out);
                    out.push(Op::Jump(split));
                    let end = out.len();
                    out[split] = Op::Split(split + 1, end);
                }
                Some(hi) => {
                    let mut splits = Vec::new();
                    for _ in *lo..*hi {
                        splits.push(out.len());
                        out.push(Op::Split(0, 0));
                        emit(inner, fold, out);
                    }
                    let end = out.len();
                    for s in splits {
                        out[s] = Op::Split(s + 1, end);
                    }
                }
            }
        }
    }
}

/// The program of a tree.
pub(super) fn compile(tree: &Node, fold: bool) -> Vec<Op> {
    let mut out = Vec::new();
    emit(tree, fold, &mut out);
    out.push(Op::Done);
    out
}

fn takes(set: &Set, c: char) -> bool {
    let item = |i: &Item| match i {
        Item::Range(a, b) => *a <= c && c <= *b,
        Item::Digit(yes) => c.is_ascii_digit() == *yes,
        Item::Word(yes) => is_word(c) == *yes,
        Item::Space(yes) => c.is_whitespace() == *yes,
    };
    match set {
        Set::Char(x) => *x == c,
        Set::Any => true,
        Set::Class(neg, items) => items.iter().any(item) != *neg,
    }
}

/// Add `pc` and what it reaches without taking a character, at a position
/// between `before` and `after`, for a match that started at `start`.
fn add(
    prog: &[Op],
    list: &mut Vec<(usize, usize)>,
    on: &mut [bool],
    pc: usize,
    start: usize,
    near: (Option<char>, Option<char>),
) {
    if on[pc] {
        return;
    }
    on[pc] = true;
    match &prog[pc] {
        Op::Jump(to) => add(prog, list, on, *to, start, near),
        Op::Split(a, b) => {
            add(prog, list, on, *a, start, near);
            add(prog, list, on, *b, start, near);
        }
        Op::Test(t) => {
            let word = |c: Option<char>| c.is_some_and(is_word);
            let pass = match t {
                Assert::Start => near.0.is_none(),
                Assert::End => near.1.is_none(),
                Assert::Boundary => word(near.0) != word(near.1),
            };
            if pass {
                add(prog, list, on, pc + 1, start, near);
            }
        }
        Op::Take(_) | Op::Done => list.push((pc, start)),
    }
}

/// The byte offset where the leftmost match in `line` starts.
pub(super) fn find(prog: &[Op], fold: bool, line: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let shown = |i: usize| chars.get(i).map(|(_, c)| if fold { low(*c) } else { *c });
    let mut now: Vec<(usize, usize)> = Vec::new();
    let mut best: Option<usize> = None;
    for i in 0..=chars.len() {
        let near = (i.checked_sub(1).and_then(shown), shown(i));
        let offset = chars.get(i).map_or(line.len(), |(o, _)| *o);
        let mut on = vec![false; prog.len()];
        let mut list = Vec::new();
        for &(pc, start) in &now {
            add(prog, &mut list, &mut on, pc, start, near);
        }
        if best.is_none() {
            add(prog, &mut list, &mut on, 0, offset, near);
        }
        // Threads are in order of their start: a match ends every later one.
        if let Some(k) = list
            .iter()
            .position(|(pc, _)| matches!(prog[*pc], Op::Done))
        {
            best = Some(list[k].1);
            list.truncate(k);
        }
        if list.is_empty() && best.is_some() {
            return best;
        }
        let Some(c) = shown(i) else { break };
        now = list
            .into_iter()
            .filter(|(pc, _)| matches!(&prog[*pc], Op::Take(set) if takes(set, c)))
            .map(|(pc, start)| (pc + 1, start))
            .collect();
    }
    best
}
