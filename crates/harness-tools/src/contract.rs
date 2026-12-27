// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tool and kit contract suites, and [`ProbeKit`], the fake kit that
//! passes the kit suite (`docs/tools.md`). A kit of any package runs
//! [`kit_tally`] with a bench of its own; a tool runs [`tool_tally`].

use crate::{call_caught, Kit, Tool, ToolCtx, ToolOutput};
use harness_core::contract::{wait, Tally};
use harness_core::future::{ready, BoxFuture};
use harness_core::offer::bytes::{spec_bytes, SPEC_MAX};
use harness_core::*;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Cases of [`tool_tally`].
pub const CASES_TOOL: usize = 3;
/// Cases of [`kit_tally`].
pub const CASES_KIT: usize = 6;

/// The odd inputs every tool is called with, beside its own.
pub fn odd_inputs() -> Vec<Value> {
    let mut deep = Value::Null;
    for _ in 0..64 {
        deep = Value::Array(vec![deep]);
    }
    let obj = |pairs: Vec<(&str, Value)>| Value::object(pairs);
    vec![
        Value::Null,
        Value::Array(Vec::new()),
        Value::from("x"),
        Value::Number(Number::Unsigned(3)),
        obj(Vec::new()),
        obj(vec![(
            "a",
            obj(vec![("b", Value::Array(vec![1u64.into(), 2u64.into()]))]),
        )]),
        obj(vec![("path", Value::from("x".repeat(1024 * 1024)))]),
        obj(vec![("path", deep)]),
        obj(vec![("unknown_field", Value::Bool(true))]),
        obj(vec![("path", Value::Number(Number::Float(1.5)))]),
        obj(vec![("path", Value::Bool(false)), ("text", Value::Null)]),
        Value::Bool(true),
    ]
}

/// The spec limits of an engine tool (a short snake-case name, a one-line
/// description, at most four flat fields with short descriptions, and the
/// spec size), as one sentence on failure.
pub fn check_spec_limits(spec: &ToolSpec) -> Result<(), String> {
    let name_ok = spec.name.len() <= 24
        && spec
            .name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit());
    if !name_ok {
        return Err(format!(
            "{}: the name is not short lower snake case",
            spec.name
        ));
    }
    if spec.description.chars().count() > 140 || spec.description.contains('\n') {
        return Err(format!(
            "{}: the description is not one short line",
            spec.name
        ));
    }
    if let Some(Value::Object(props)) = spec.input_schema.get("properties") {
        if props.len() > 4 {
            return Err(format!("{}: more than 4 fields", spec.name));
        }
        for (field, p) in props {
            let kind = p.get("type").and_then(Value::as_str).unwrap_or("");
            if !["string", "integer", "number", "boolean"].contains(&kind) {
                return Err(format!("{}.{field}: not a flat field", spec.name));
            }
            let d = p.get("description").and_then(Value::as_str).unwrap_or("");
            if d.chars().count() > 40 {
                return Err(format!("{}.{field}: description over 40", spec.name));
            }
        }
    }
    match spec_bytes(spec) {
        n if n > SPEC_MAX => Err(format!("{}: {n} bytes", spec.name)),
        _ => Ok(()),
    }
}

/// The tool suite: the spec fits the spec limits, and `call` answers every one of
/// `inputs` and of [`odd_inputs`] with `Done` or `Ask`, without unwinding.
pub fn tool_tally(tool: &dyn Tool, cx: &ToolCtx, inputs: &[Value]) -> Tally {
    let mut all: Vec<Value> = inputs.to_vec();
    all.extend(odd_inputs());
    let mut t = Tally::new();
    t.case("spec_fits_the_limits", || {
        check_spec_limits(&tool.spec()).unwrap();
    });
    t.case("call_answers_every_input", || {
        for input in &all {
            let out = wait(call_caught(tool, input, cx));
            assert!(matches!(out, ToolOutput::Done(_) | ToolOutput::Ask(_)));
        }
    });
    t.case("call_does_not_unwind", || {
        for input in &all {
            let run = catch_unwind(AssertUnwindSafe(|| wait(tool.call(input, cx))));
            assert!(run.is_ok(), "{} panicked", tool.spec().name);
        }
    });
    t
}

/// What the kit suite needs beside the kit.
pub trait KitBench {
    /// The kit under test.
    fn kit(&self) -> Arc<dyn Kit>;
    /// Starts work for a call that does not end by itself.
    fn start(&self, session: &SessionId, call: &CallId);
    /// Units of running work for the call.
    fn running(&self, session: &SessionId, call: &CallId) -> usize;
    /// Units of kept data for the session.
    fn kept(&self, session: &SessionId) -> usize;
}

/// The kit suite: a stable name, repeatable tools, `stop` ends a call's
/// work, `forget` leaves nothing, `end` keeps data, and the revision never
/// goes down.
pub fn kit_tally(bench: &dyn KitBench) -> Tally {
    let kit = bench.kit();
    let (s, c) = (
        SessionId::new("ses_kit_suite"),
        CallId::new("call_kit_suite"),
    );
    let (app, class) = (AppId::new("app_kit_suite"), SessionClass::Interactive);
    let mut revs = vec![kit.revision()];
    let mut t = Tally::new();
    t.case("name_is_stable_and_not_empty", || {
        assert!(!kit.name().is_empty());
        assert_eq!(kit.name(), kit.name());
    });
    t.case("tools_is_cheap_and_repeatable", || {
        let names = || -> Vec<String> {
            let tools = kit.tools(&app, &s, &class);
            tools.iter().map(|t| t.spec().name).collect()
        };
        assert_eq!(names(), names());
    });
    revs.push(kit.revision());
    t.case("stop_ends_the_calls_work", || {
        kit.open(&s, None, &[]);
        bench.start(&s, &c);
        kit.stop(&s, &c);
        assert_eq!(bench.running(&s, &c), 0);
        kit.stop(&s, &c);
        assert_eq!(bench.running(&s, &c), 0);
    });
    revs.push(kit.revision());
    t.case("forget_leaves_nothing", || {
        kit.open(&s, None, &[]);
        bench.start(&s, &c);
        kit.stop(&s, &c);
        assert_eq!(wait(kit.forget(std::slice::from_ref(&s))), Ok(()));
        assert_eq!(bench.kept(&s), 0);
        assert_eq!(wait(kit.forget(std::slice::from_ref(&s))), Ok(()));
    });
    revs.push(kit.revision());
    t.case("end_keeps_data", || {
        kit.open(&s, None, &[]);
        bench.start(&s, &c);
        let kept = bench.kept(&s);
        wait(kit.end(std::slice::from_ref(&s)));
        assert_eq!(bench.kept(&s), kept);
        assert_eq!(bench.running(&s, &c), 0);
    });
    revs.push(kit.revision());
    t.case("revision_never_goes_down", || {
        assert!(revs.windows(2).all(|w| w[0] <= w[1]), "{revs:?}");
    });
    t
}

/// A fake kit that records each lifecycle call (`open:<name>`), counts
/// running work per call and kept units per session.
#[derive(Debug)]
pub struct ProbeKit {
    name: &'static str,
    log: Arc<Mutex<Vec<String>>>,
    state: Mutex<Probe>,
    revision: AtomicU64,
}

#[derive(Debug, Default)]
struct Probe {
    running: BTreeMap<(SessionId, CallId), usize>,
    kept: BTreeMap<SessionId, usize>,
    fail_forget: Vec<SessionId>,
    tools: Vec<(&'static str, &'static str)>,
}

/// A tool [`ProbeKit`] offers: no scope, no effects, answers `done`.
struct ProbeTool {
    name: &'static str,
    kit: &'static str,
}

impl Tool for ProbeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: "A probe.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: Vec::new(),
            concurrency: Concurrency::Parallel,
            scope: None,
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        ready(ToolOutput::Done(crate::ToolDone::ok("done")))
    }
    fn kit(&self) -> Option<offer::KitMember> {
        Some(offer::KitMember {
            kit: self.kit,
            core: false,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl ProbeKit {
    /// A kit named `name` with a log of its own.
    pub fn new(name: &'static str) -> Arc<Self> {
        Self::sharing(name, Arc::default())
    }

    /// A kit named `name` writing into `log`, so several kits share one.
    pub fn sharing(name: &'static str, log: Arc<Mutex<Vec<String>>>) -> Arc<Self> {
        Arc::new(Self {
            name,
            log,
            state: Mutex::default(),
            revision: AtomicU64::new(0),
        })
    }

    /// The lifecycle calls so far, as `<method>:<kit name>`.
    pub fn calls(&self) -> Vec<String> {
        lock(&self.log).clone()
    }

    /// `forget` of `session` fails from now on.
    pub fn fail_forget(&self, session: &SessionId) {
        lock(&self.state).fail_forget.push(session.clone());
    }

    /// From now on offer tools of these names, as members of `kit` (one
    /// of the preset kit names). The revision is not raised.
    pub fn offer(&self, kit: &'static str, names: &[&'static str]) {
        lock(&self.state).tools = names.iter().map(|n| (*n, kit)).collect();
    }

    /// Raise the revision.
    pub fn bump(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    /// Start work for a call: one unit running, one kept.
    pub fn start(&self, session: &SessionId, call: &CallId) {
        let mut st = lock(&self.state);
        *st.running
            .entry((session.clone(), call.clone()))
            .or_default() += 1;
        *st.kept.entry(session.clone()).or_default() += 1;
    }

    /// Units running for a call.
    pub fn running(&self, session: &SessionId, call: &CallId) -> usize {
        let st = lock(&self.state);
        st.running
            .get(&(session.clone(), call.clone()))
            .copied()
            .unwrap_or(0)
    }

    /// Units kept for a session.
    pub fn kept(&self, session: &SessionId) -> usize {
        lock(&self.state).kept.get(session).copied().unwrap_or(0)
    }

    fn note(&self, what: &str) {
        lock(&self.log).push(format!("{what}:{}", self.name));
    }
}

impl Kit for ProbeKit {
    fn name(&self) -> &'static str {
        self.name
    }
    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        let tools = lock(&self.state).tools.clone();
        let tool = |(name, kit)| Arc::new(ProbeTool { name, kit }) as Arc<dyn Tool>;
        tools.into_iter().map(tool).collect()
    }
    fn open(&self, _: &SessionId, _: Option<&SessionId>, _: &[SessionEvent]) {
        self.note("open");
    }
    fn fork(&self, _: &SessionId, _: Seq, _: &SessionId) {
        self.note("fork");
    }
    fn compacted(&self, _: &SessionId) {
        self.note("compacted");
    }
    fn stop(&self, session: &SessionId, call: &CallId) {
        self.note("stop");
        lock(&self.state)
            .running
            .remove(&(session.clone(), call.clone()));
    }
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.note("end");
        lock(&self.state)
            .running
            .retain(|(s, _), _| !sessions.contains(s));
        ready(())
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        self.note("forget");
        let mut st = lock(&self.state);
        if let Some(s) = sessions.iter().find(|s| st.fail_forget.contains(s)) {
            return ready(Err(format!("{} could not forget {s}", self.name)));
        }
        st.running.retain(|(s, _), _| !sessions.contains(s));
        st.kept.retain(|s, _| !sessions.contains(s));
        ready(Ok(()))
    }
    fn heard(&self, _: &SessionId, _: &[Block]) {
        self.note("heard");
    }
    fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }
}

/// The bench of [`ProbeKit`].
pub struct ProbeBench(pub Arc<ProbeKit>);

impl KitBench for ProbeBench {
    fn kit(&self) -> Arc<dyn Kit> {
        self.0.clone()
    }
    fn start(&self, session: &SessionId, call: &CallId) {
        self.0.start(session, call);
    }
    fn running(&self, session: &SessionId, call: &CallId) -> usize {
        self.0.running(session, call)
    }
    fn kept(&self, session: &SessionId) -> usize {
        self.0.kept(session)
    }
}
