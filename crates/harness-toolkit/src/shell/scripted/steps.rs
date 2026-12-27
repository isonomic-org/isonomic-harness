// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a scripted command does, and a scripted process over the fake's
//! clock: its output as it comes, its end, its limits and its input.

use super::super::limits::{due, Clocks, Due};
use super::super::prompt::inferred_waiting;
use super::super::{Ended, ExecError, Limits, Output};
use harness_core::process::EndReason;
use harness_core::shell::OUTPUT_KEPT;
use harness_core::Millis;
use std::collections::VecDeque;

/// What a scripted command does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Ends within its wait.
    Exit {
        /// The exit code.
        code: i32,
        /// What it wrote.
        output: String,
    },
    /// Still running at the deadline. Each later read finds the next of
    /// `later`; with an `exit`, the read that finds the last also finds
    /// the end. Without one it runs until it is stopped.
    Stay {
        /// What it wrote before the deadline.
        first: String,
        /// What each later read finds, in order.
        later: Vec<String>,
        /// The exit code, if it ends by itself.
        exit: Option<i32>,
    },
    /// Runs on the fake's clock: each of `later` appears that many
    /// milliseconds after the start, and the exit likewise.
    Timed {
        /// What it writes at once.
        first: String,
        /// Output and when it comes, in milliseconds after the start.
        later: Vec<(u64, String)>,
        /// When it exits and with what code.
        exit: Option<(u64, i32)>,
    },
    /// Asks on a terminal and waits for input after `first`. Each write
    /// whose text equals the next expected one makes its paired output
    /// appear after the echo, and it waits again; after the last reply it
    /// ends with `exit`, or keeps waiting.
    Prompt {
        /// The first question.
        first: String,
        /// Each expected text and what follows it.
        replies: Vec<(String, String)>,
        /// The exit code after the last reply.
        exit: Option<i32>,
    },
    /// A reader: with its input closed it exits at once; on a terminal it
    /// echoes what is written and exits at the end of input.
    Reads {
        /// Its exit code.
        exit: i32,
    },
    /// Becomes a process that has already ended and was not read.
    Ended {
        /// Its exit code.
        code: i32,
        /// What it wrote.
        output: String,
    },
    /// Runs past the backend's hard limit and is ended there.
    Timeout {
        /// What it wrote.
        output: String,
    },
    /// Waits in the foreground until it is stopped.
    Hang {
        /// What it wrote before the stop.
        output: String,
    },
    /// Waits in the foreground until its deadline passes, which a test
    /// says with `ScriptedExec::deadline`. From then it is a process,
    /// before its run has given `Running`; a stop request no longer ends
    /// it. A stop request before the deadline ends it.
    Late {
        /// What it wrote before the deadline.
        first: String,
    },
    /// The backend refuses or fails.
    Fail(ExecError),
}

/// How a scripted process goes on.
pub(super) enum Kind {
    Stay {
        later: VecDeque<String>,
        exit: Option<i32>,
    },
    Timed {
        later: VecDeque<(u64, String)>,
        exit: Option<(u64, i32)>,
    },
    Prompt {
        replies: VecDeque<(String, String)>,
        exit: Option<i32>,
    },
    Reads {
        exit: i32,
    },
    Still,
}

/// One scripted process.
pub(super) struct Proc {
    pub(super) id: String,
    pub(super) folder: String,
    pub(super) command: String,
    pub(super) kind: Kind,
    pub(super) started: Millis,
    pub(super) touched: Millis,
    pub(super) last_output: Millis,
    /// Output not read yet, at most `OUTPUT_KEPT` bytes.
    pub(super) unread: String,
    pub(super) omitted: u64,
    /// The end of everything it wrote, for `peek`.
    pub(super) tail: String,
    pub(super) bytes: u64,
    pub(super) ended: Option<(Millis, Ended)>,
    pub(super) terminal: bool,
    pub(super) takes_input: bool,
    /// Reads waiting on it now.
    pub(super) watched: u32,
    /// It ended while no read waited, as the n-th such end.
    pub(super) unwatched: Option<u64>,
}

/// `text` with its oldest bytes dropped to at most `max`, and how many
/// were dropped.
pub(super) fn ring(text: &mut String, max: usize) -> u64 {
    if text.len() <= max {
        return 0;
    }
    let mut from = text.len() - max;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text.drain(..from);
    from as u64
}

impl Proc {
    pub(super) fn new(id: String, folder: &str, command: &str, kind: Kind, now: Millis) -> Self {
        Self {
            id,
            folder: folder.to_owned(),
            command: command.to_owned(),
            kind,
            started: now,
            touched: now,
            last_output: now,
            unread: String::new(),
            omitted: 0,
            tail: String::new(),
            bytes: 0,
            ended: None,
            terminal: false,
            takes_input: false,
            watched: 0,
            unwatched: None,
        }
    }

    pub(super) fn running(&self) -> bool {
        self.ended.is_none()
    }

    pub(super) fn wrote(&mut self, now: Millis, text: &str) {
        if text.is_empty() {
            return;
        }
        self.unread.push_str(text);
        self.omitted += ring(&mut self.unread, OUTPUT_KEPT);
        self.tail.push_str(text);
        ring(&mut self.tail, OUTPUT_KEPT);
        self.bytes += text.len() as u64;
        self.last_output = now;
        self.touched = now;
    }

    /// What is unread, taken.
    pub(super) fn take(&mut self) -> Output {
        Output {
            text: std::mem::take(&mut self.unread),
            omitted: std::mem::take(&mut self.omitted),
        }
    }

    pub(super) fn end(&mut self, at: Millis, ended: Ended, n: &mut u64) {
        if self.ended.is_some() {
            return;
        }
        self.ended = Some((at, ended));
        self.kind = Kind::Still;
        if self.watched == 0 {
            *n += 1;
            self.unwatched = Some(*n);
        }
    }

    /// Whether it is seen waiting for input: exactly from its step, or
    /// inferred from the silence behind an open line.
    pub(super) fn waiting(&self, now: Millis, exact: bool) -> bool {
        if !self.terminal || !self.running() {
            return false;
        }
        if !exact {
            return inferred_waiting(&self.tail, now.saturating_sub(self.last_output));
        }
        matches!(self.kind, Kind::Prompt { .. } | Kind::Reads { .. })
    }

    /// The next moment something happens to it by itself.
    pub(super) fn next(&self, limits: &Limits) -> Option<Millis> {
        let mut at: Vec<Millis> = Vec::new();
        if let Kind::Timed { later, exit } = &self.kind {
            at.extend(later.front().map(|(t, _)| self.started + t));
            at.extend(exit.map(|(t, _)| self.started + t));
        }
        let after = |from: Millis, s: u64| (s > 0).then(|| from + s * 1000);
        match self.ended {
            Some((e, _)) => at.extend(after(e, limits.kept_s)),
            None => {
                at.extend(after(self.started, limits.life_s));
                at.extend(after(self.touched, limits.silence_s));
            }
        }
        at.into_iter().min()
    }

    /// Everything due up to `now`, in time order. True when it is to be
    /// forgotten.
    pub(super) fn settle(&mut self, now: Millis, limits: &Limits, n: &mut u64) -> bool {
        while let Some(at) = self.next(limits).filter(|t| *t <= now) {
            if let Kind::Timed { later, exit } = &mut self.kind {
                if let Some((t, _)) = later.front() {
                    if self.started + t == at {
                        let (_, text) = later.pop_front().unwrap_or_default();
                        self.wrote(at, &text);
                        continue;
                    }
                }
                if let Some((t, code)) = *exit {
                    if self.started + t == at && later.is_empty() {
                        self.end(at, Ended::exit(code), n);
                        continue;
                    }
                }
            }
            let clocks = Clocks {
                started: self.started,
                touched: self.touched,
                ended: self.ended.as_ref().map(|(t, _)| *t),
            };
            match due(limits, &clocks, at) {
                Some(Due::Forget) => return true,
                Some(Due::Life) => self.end(at, limit(EndReason::Life), n),
                Some(Due::Silence) => self.end(at, limit(EndReason::Silence), n),
                None => {
                    // An exit scheduled before its last output: the output
                    // comes first.
                    if let Kind::Timed { later, .. } = &mut self.kind {
                        if let Some((_, text)) = later.pop_front() {
                            self.wrote(at, &text);
                            continue;
                        }
                    }
                    break;
                }
            }
        }
        false
    }
}

fn limit(reason: EndReason) -> Ended {
    Ended { code: None, reason }
}
