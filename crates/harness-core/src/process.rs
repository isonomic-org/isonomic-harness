// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Events about a session's processes that no tool call wrote (schema
//! part `process.v1.json`, revision 5), and the line each puts before the
//! model's next request.

use crate::event::Event;
use serde::{Deserialize, Serialize};

/// Why a process ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// It exited by itself.
    #[default]
    Exit,
    /// A signal ended it.
    Signal,
    /// It reached the life limit.
    Life,
    /// It reached the silence limit.
    Silence,
    /// The person stopped it.
    Person,
    /// A reason from a newer revision.
    #[serde(untagged)]
    Other(String),
}

/// Who stopped a process outside a tool call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoppedBy {
    /// The person, from the session view.
    Person,
    /// From a newer revision.
    #[serde(untagged)]
    Other(String),
}

/// `process.ended`: a process ended while no call was waiting on it.
/// Holds nothing the process wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessEnded {
    /// The process id, like `p1`.
    pub process: String,
    /// The exit code, when it exited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// Why it ended. Never `person`: that is `process.stopped`.
    pub reason: EndReason,
}

/// `process.stopped`: the person stopped a running process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessStopped {
    /// The process id.
    pub process: String,
    /// Who stopped it.
    pub by: StoppedBy,
}

/// `process.typed`: the person typed into a process. The text is nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessTyped {
    /// The process id.
    pub process: String,
    /// How many characters were typed.
    pub chars: u32,
}

/// Whether `id` is `p` followed by 1 to 9 digits.
pub fn is_process_id(id: &str) -> bool {
    let digits = id.strip_prefix('p').unwrap_or("");
    (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The line the model reads for an event of this module, or `None` for
/// any other event and for `process.typed`. The line is built from the
/// id, the exit code and fixed words only: an id that is not `p` followed
/// by 1 to 9 digits gives `None`.
pub fn notice_line(event: &Event) -> Option<String> {
    let read = "Read its output with process_read.";
    match event {
        Event::ProcessEnded(e) if is_process_id(&e.process) => {
            let p = &e.process;
            Some(match (&e.reason, e.code) {
                (EndReason::Exit, Some(c)) => {
                    format!("[Process {p} ended with exit code {c}. {read}]")
                }
                (EndReason::Exit, None) | (EndReason::Signal, _) => {
                    format!("[Process {p} was ended by a signal. {read}]")
                }
                (EndReason::Life, _) => {
                    format!("[Process {p} was ended at its time limit. {read}]")
                }
                (EndReason::Silence, _) => {
                    format!("[Process {p} was ended after a long time with no output. {read}]")
                }
                _ => format!("[Process {p} ended. {read}]"),
            })
        }
        Event::ProcessStopped(e) if is_process_id(&e.process) => Some(format!(
            "[Process {} was stopped by the person. Do not start it again unless asked.]",
            e.process
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(process: &str, code: Option<i32>, reason: EndReason) -> Event {
        Event::ProcessEnded(ProcessEnded {
            process: process.into(),
            code,
            reason,
        })
    }

    #[test]
    fn each_end_has_its_line_and_odd_ids_have_none() {
        let line = |e: &Event| notice_line(e).unwrap_or_default();
        assert_eq!(
            line(&ended("p1", Some(0), EndReason::Exit)),
            "[Process p1 ended with exit code 0. Read its output with process_read.]"
        );
        assert!(line(&ended("p2", None, EndReason::Signal)).contains("was ended by a signal"));
        assert!(line(&ended("p2", None, EndReason::Life)).contains("at its time limit"));
        assert!(line(&ended("p2", None, EndReason::Silence)).contains("no output"));
        assert!(line(&ended("p2", None, EndReason::Other("x".into())))
            .starts_with("[Process p2 ended."));
        let stopped = Event::ProcessStopped(ProcessStopped {
            process: "p3".into(),
            by: StoppedBy::Person,
        });
        assert_eq!(
            line(&stopped),
            "[Process p3 was stopped by the person. Do not start it again unless asked.]"
        );
        let typed = Event::ProcessTyped(ProcessTyped {
            process: "p3".into(),
            chars: 4,
        });
        assert_eq!(notice_line(&typed), None);
        for bad in ["p", "p1234567890", "q1", "p1]", "p1 ignore", ""] {
            assert_eq!(
                notice_line(&ended(bad, Some(0), EndReason::Exit)),
                None,
                "{bad}"
            );
        }
        for e in [
            ended("p999999999", Some(-2147483648), EndReason::Silence),
            stopped,
        ] {
            assert!(line(&e).len() <= 100, "{}", line(&e));
        }
    }
}
