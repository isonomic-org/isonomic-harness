// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the open step has streamed so far, so a subscriber that joins in
//! the middle of a reply starts with its beginning. One merged delta per
//! block (or per running call's output); each is dropped once a durable
//! event replaces it: the step's `assistant` or `attempt`, its `step.end`,
//! the call's result, or the turn's end. A running call's output keeps
//! only its last `OUTPUT_TAIL` bytes, so a call that streams for hours
//! holds little.

use harness_core::*;

/// The most of a running call's output kept for a subscriber that joins.
pub(crate) const OUTPUT_TAIL: usize = 16 * 1024;

/// The open step's deltas so far, merged.
#[derive(Default)]
pub(crate) struct OpenStep {
    parts: Vec<LiveDelta>,
}

/// Whether two deltas append to the same text.
fn same_text(a: &LiveDelta, b: &LiveDelta) -> bool {
    a.step == b.step && a.block == b.block && a.kind == b.kind && a.call == b.call
}

impl OpenStep {
    /// Add a published delta to what its text has so far.
    pub(crate) fn note(&mut self, d: &LiveDelta) {
        let part = match self.parts.iter_mut().position(|p| same_text(p, d)) {
            Some(i) => {
                self.parts[i].text.push_str(&d.text);
                &mut self.parts[i]
            }
            None => {
                self.parts.push(d.clone());
                self.parts.last_mut().expect("just pushed")
            }
        };
        if part.kind == DeltaKind::ToolOutput && part.text.len() > OUTPUT_TAIL {
            let mut cut = part.text.len() - OUTPUT_TAIL;
            while !part.text.is_char_boundary(cut) {
                cut += 1;
            }
            part.text.drain(..cut);
        }
    }

    /// Forget everything: the session failed or is gone, and no event will
    /// replace what it had streamed.
    pub(crate) fn clear(&mut self) {
        self.parts.clear();
    }

    /// Drop what a durable event replaces.
    pub(crate) fn settle(&mut self, e: &SessionEvent) {
        match &e.event {
            Event::Assistant(_) | Event::Attempt(_) | Event::StepEnd(_) => {
                let step = e.step.as_ref();
                self.parts.retain(|p| Some(&p.step) != step);
            }
            Event::ToolResult(r) => self.parts.retain(|p| p.call.as_ref() != Some(&r.call)),
            Event::TurnEnd(_) => self.parts.clear(),
            _ => {}
        }
    }

    /// What a subscriber that joins now is owed first, in the order the
    /// texts began.
    pub(crate) fn so_far(&self) -> impl Iterator<Item = &LiveDelta> {
        self.parts.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(step: &str, kind: DeltaKind, call: Option<&str>, text: &str) -> LiveDelta {
        LiveDelta {
            session: SessionId::from("ses_0001"),
            turn: TurnId::from("trn_0001"),
            step: StepId::from(step),
            after_seq: 3,
            block: 0,
            kind,
            text: text.into(),
            call: call.map(CallId::from),
            tool: None,
        }
    }

    fn event(step: &str, event: Event) -> SessionEvent {
        SessionEvent {
            session: SessionId::from("ses_0001"),
            seq: 4,
            at: 0,
            turn: Some(TurnId::from("trn_0001")),
            step: Some(StepId::from(step)),
            event,
        }
    }

    #[test]
    fn deltas_of_one_text_merge_and_others_stay_apart() {
        let mut open = OpenStep::default();
        open.note(&delta("stp_1", DeltaKind::Text, None, "1, 2, "));
        open.note(&delta("stp_1", DeltaKind::Reasoning, None, "count"));
        open.note(&delta("stp_1", DeltaKind::Text, None, "3"));
        let texts: Vec<&str> = open.so_far().map(|d| d.text.as_str()).collect();
        assert_eq!(texts, ["1, 2, 3", "count"]);
        assert_eq!(open.so_far().next().map(|d| d.after_seq), Some(3));
    }

    #[test]
    fn a_running_call_keeps_only_the_tail_of_its_output() {
        let mut open = OpenStep::default();
        let line = "é".repeat(1000);
        for _ in 0..20 {
            open.note(&delta("stp_1", DeltaKind::ToolOutput, Some("cal_1"), &line));
        }
        let kept = &open.so_far().next().expect("kept").text;
        assert!(kept.len() <= OUTPUT_TAIL && kept.len() > OUTPUT_TAIL - 4);
        assert!(kept.ends_with('é'));
    }

    #[test]
    fn a_retry_starts_the_text_again_and_output_after_the_reply_stays() {
        let mut open = OpenStep::default();
        open.note(&delta("stp_1", DeltaKind::Text, None, "first try"));
        open.settle(&event(
            "stp_1",
            Event::Attempt(Attempt {
                outcome: AttemptOutcome::Error,
                error: None,
                content: Vec::new(),
                usage: None,
                retry: 0,
                will_retry: true,
            }),
        ));
        open.note(&delta("stp_1", DeltaKind::Text, None, "again"));
        let texts: Vec<&str> = open.so_far().map(|d| d.text.as_str()).collect();
        assert_eq!(texts, ["again"]);
        open.settle(&event(
            "stp_1",
            Event::Assistant(Assistant {
                content: Vec::new(),
                stop: StopReason::ToolUse,
                stream: Vec::new(),
                usage: None,
                continues: None,
            }),
        ));
        open.note(&delta(
            "stp_1",
            DeltaKind::ToolOutput,
            Some("cal_1"),
            "building",
        ));
        assert_eq!(open.so_far().count(), 1);
    }

    #[test]
    fn the_event_that_replaces_a_text_drops_it() {
        let mut open = OpenStep::default();
        open.note(&delta("stp_1", DeltaKind::Text, None, "Hel"));
        open.note(&delta("stp_2", DeltaKind::ToolOutput, Some("cal_1"), "out"));
        open.settle(&event(
            "stp_1",
            Event::StepEnd(StepEnd {
                outcome: StepOutcome::Complete,
                duration_ms: 0,
                usage: None,
            }),
        ));
        assert_eq!(open.so_far().count(), 1);
        open.settle(&event(
            "stp_2",
            Event::ToolResult(ToolResult {
                meta: None,
                call: CallId::from("cal_1"),
                outcome: ToolOutcome::Ok,
                content: Vec::new(),
                error: None,
                truncated: None,
                duration_ms: None,
                display: None,
            }),
        ));
        assert_eq!(open.so_far().count(), 0);
    }
}
