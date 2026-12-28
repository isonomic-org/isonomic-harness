// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stress: many sessions across apps, driven from several OS threads over
//! a small thread-pool spawner, and isolation between apps under load.
//! Every multi-threaded test is bounded by a deadline so it cannot hang.

#![allow(deprecated)]
use harness_core::future::{iter, BoxFuture, BoxStream};
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, ModelEvent, ModelRequest, ModelStop};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

// ----- a tiny thread-pool spawner -----

struct Job {
    fut: Mutex<Option<BoxFuture<'static, ()>>>,
    queued: AtomicBool,
    tx: Mutex<Sender<Arc<Job>>>,
}

impl Wake for Job {
    fn wake(self: Arc<Self>) {
        if !self.queued.swap(true, SeqCst) {
            let tx = self.tx.lock().unwrap().clone();
            let _ = tx.send(self.clone());
        }
    }
}

struct Pool {
    tx: Mutex<Sender<Arc<Job>>>,
    stop: Arc<AtomicBool>,
    live: Arc<AtomicUsize>,
}

impl Pool {
    fn new(workers: usize) -> Arc<Self> {
        let (tx, rx) = channel::<Arc<Job>>();
        let rx: Arc<Mutex<Receiver<Arc<Job>>>> = Arc::new(Mutex::new(rx));
        let stop = Arc::new(AtomicBool::new(false));
        let live = Arc::new(AtomicUsize::new(0));
        for _ in 0..workers {
            let (rx, stop) = (rx.clone(), stop.clone());
            thread::spawn(move || {
                while !stop.load(SeqCst) {
                    let job = rx.lock().unwrap().recv_timeout(Duration::from_millis(20));
                    let Ok(job) = job else { continue };
                    job.queued.store(false, SeqCst);
                    let waker = Waker::from(job.clone());
                    let mut cx = Context::from_waker(&waker);
                    let mut slot = job.fut.lock().unwrap();
                    if let Some(f) = slot.as_mut() {
                        if f.as_mut().poll(&mut cx).is_ready() {
                            *slot = None;
                        }
                    }
                }
            });
        }
        Arc::new(Pool {
            tx: Mutex::new(tx),
            stop,
            live,
        })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
    }
}

impl Spawner for Pool {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let live = self.live.clone();
        live.fetch_add(1, SeqCst);
        let task: BoxFuture<'static, ()> = Box::pin(async move {
            task.await;
            live.fetch_sub(1, SeqCst);
        });
        let tx = self.tx.lock().unwrap().clone();
        let job = Arc::new(Job {
            fut: Mutex::new(Some(task)),
            queued: AtomicBool::new(true),
            tx: Mutex::new(tx.clone()),
        });
        let _ = tx.send(job);
    }

    // The watchdog never fires on its own here; tests tick by hand.
    fn sleep(&self, _ms: u64) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}

struct Unpark(thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Block this thread on `fut`, failing after `limit`.
fn wait<T>(fut: impl Future<Output = T>, limit: Duration) -> T {
    let mut fut = std::pin::pin!(fut);
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let end = Instant::now() + limit;
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        assert!(Instant::now() < end, "a host call never finished");
        thread::park_timeout(Duration::from_millis(5));
    }
}

const CALL: Duration = Duration::from_secs(20);

/// A model whose every reply streams in many small pieces.
struct Chatty;

impl ModelClient for Chatty {
    fn caps(&self, _model: &str) -> ModelCaps {
        ModelCaps {
            prefill: true,
            reasoning: false,
            tools: true,
            context_tokens: 32_768,
            tokens_per_kchar: None,
            vision: false,
            read_mtps: None,
            write_mtps: None,
        }
    }

    fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancelToken,
    ) -> BoxStream<'static, Result<ModelEvent, ErrorInfo>> {
        let mut v: Vec<Result<ModelEvent, ErrorInfo>> = (0..200)
            .map(|_| Ok(ModelEvent::Text("word ".into())))
            .collect();
        v.push(Ok(ModelEvent::Done {
            stop: ModelStop::End,
            usage: Usage::default(),
        }));
        iter(v)
    }
}

fn threaded_host(pool: Arc<Pool>, store: Arc<MemoryStore>, chatty: bool) -> Host {
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let model: Arc<dyn ModelClient> = match chatty {
        true => Arc::new(Chatty),
        false => Arc::new(ScriptedModel::default()),
    };
    let deps = Deps {
        store,
        model,
        clients: Arc::new(MemoryClients::default()),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: pool.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(pool)),
        locale: Arc::new(FixedLocale),
        grants: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        files: None,
        skills: None,
        web: Default::default(),
        presets: Arc::new(MemoryPresets::default()),
        exec: None,
        notifier: None,
        desktop: None,
    };
    let mut cfg = memory_config();
    cfg.watchdog_ms = 1_000_000;
    Host::new(deps, cfg)
}

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// The log is whole: seqs 1.. with no gap, and every turn and step closed.
fn whole(log: &[SessionEvent]) -> Result<(), String> {
    for (i, e) in log.iter().enumerate() {
        if e.seq != i as u64 + 1 {
            return Err(format!("seq {} at {}", e.seq, i + 1));
        }
    }
    let n = |k: &str| log.iter().filter(|e| e.event.type_name() == k).count();
    if n("turn.start") != n("turn.end") || n("step.start") != n("step.end") {
        return Err("an open turn or step".into());
    }
    Ok(())
}

/// Run `f` on its own thread, failing the test if it does not end in time.
fn bounded(limit: Duration, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        let _ = tx.send(r);
    });
    match rx.recv_timeout(limit) {
        Ok(Ok(())) => {}
        Ok(Err(p)) => std::panic::resume_unwind(p),
        Err(_) => panic!("deadlock: the test did not finish in {limit:?}"),
    }
}

fn faults(host: &Host) -> Vec<AuditRecord> {
    let all = wait(host.activity(&Caller::shell(), None), CALL).unwrap();
    all.into_iter()
        .filter(|r| r.kind == "session.fault")
        .collect()
}

/// Wait until no session of `ids` has a turn open, nor a step (the title
/// step runs after the turn ends).
fn settle(host: &Host, store: &MemoryStore, ids: &[SessionId]) {
    let end = Instant::now() + Duration::from_secs(30);
    for s in ids {
        loop {
            let snap = wait(host.open_session(&Caller::shell(), s), CALL).unwrap();
            if snap.turn_open.is_none() && whole(&store.events(s)).is_ok() {
                break;
            }
            if Instant::now() >= end {
                let t: Vec<String> = store
                    .events(s)
                    .iter()
                    .map(|e| format!("{}:{}", e.seq, e.event.type_name()))
                    .collect();
                panic!(
                    "{s} never settled: {:?} {:?} {t:?}",
                    snap.turn_open, snap.summary.status
                );
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The host, its store, and each driver's app and sessions.
type Driven = (Host, Arc<MemoryStore>, Vec<(Caller, Vec<SessionId>)>);

/// Drive `per` sessions of each of four apps from eight threads. With
/// `cancel`, every other send is cancelled at once, while the model task
/// on the pool still streams the reply; without it, each turn settles
/// before the next input. Returns the host, the store and the sessions.
fn drive(cancel: bool, per: usize) -> Driven {
    let pool = Pool::new(6);
    let store = Arc::new(MemoryStore::new());
    let host = threaded_host(pool, store.clone(), cancel);
    let apps = ["a1", "a2", "a3", "a4"];
    let mut joins = Vec::new();
    for t in 0..8usize {
        let (host, store) = (host.clone(), store.clone());
        let app = Caller::app(apps[t % apps.len()], AppKind::FirstParty);
        joins.push(thread::spawn(move || {
            let preset = PresetId::from("test");
            let mut mine = Vec::new();
            for _ in 0..per {
                let made = host.create_session(&app, &preset, CreateOptions::default());
                mine.push(wait(made, CALL).unwrap());
            }
            for round in 0..3 {
                for (i, s) in mine.iter().enumerate() {
                    let _ = wait(host.send(&app, s, text("Hi")), CALL);
                    if cancel && (i + round) % 2 == 0 {
                        let _ = wait(host.cancel(&app, s), CALL);
                    }
                    if !cancel {
                        settle(&host, &store, std::slice::from_ref(s));
                        wait(host.rename_session(&app, s, format!("n{i}")), CALL).unwrap();
                    }
                }
            }
            (app, mine)
        }));
    }
    let all: Vec<_> = joins
        .into_iter()
        .map(|j| j.join().expect("a driver thread panicked"))
        .collect();
    let ids: Vec<SessionId> = all.iter().flat_map(|(_, m)| m.clone()).collect();
    settle(&host, &store, &ids);
    (host, store, all)
}

/// Many threads drive hundreds of sessions of several apps at once, one
/// input per session at a time. Nothing deadlocks, no session fails,
/// every log stays whole, and each app lists only its own sessions.
#[test]
fn threads_drive_hundreds_of_sessions_without_faults() {
    bounded(Duration::from_secs(90), || {
        let (host, store, all) = drive(false, 30);
        assert_eq!(faults(&host), Vec::new());
        for (app, mine) in &all {
            for s in mine {
                whole(&store.events(s)).unwrap_or_else(|e| panic!("{s}: {e}"));
            }
            let filter = SessionFilter {
                limit: 1000,
                ..SessionFilter::default()
            };
            let rows = wait(host.list_sessions(app, filter), CALL).unwrap().items;
            assert_eq!(rows.len(), 60, "two threads per app, 30 sessions each");
            assert!(rows.iter().all(|r| Some(&r.app) == app.scope.app()));
            assert!(mine.iter().all(|s| rows.iter().any(|r| &r.id == s)));
        }
    });
}

/// A cancel from the caller's thread while the reply streams on a pool
/// thread: two inputs reach one loop at once. The host must append the
/// loop's events in the order the loop made them; it does not, the store
/// refuses the gap and the session fails. Other sessions stall: a step
/// starts and its reply never arrives (no stream is opened for it, or
/// the one opened is dropped after its first piece), so `settle` times
/// out on a turn left open.
#[test]
fn a_cancel_racing_the_stream_on_another_thread_never_fails_the_session() {
    bounded(Duration::from_secs(90), || {
        let (host, store, all) = drive(true, 20);
        let failed: Vec<String> = faults(&host).iter().map(|r| r.detail.clone()).collect();
        assert_eq!(failed, Vec::<String>::new(), "sessions failed");
        for (_, mine) in &all {
            for s in mine {
                whole(&store.events(s)).unwrap_or_else(|e| panic!("{s}: {e}"));
            }
        }
    });
}

/// Several threads write to a few sessions at once: renames and sends.
/// Same race as above, with no model in it.
#[test]
fn threads_writing_one_session_never_fail_it() {
    bounded(Duration::from_secs(90), || {
        let pool = Pool::new(6);
        let store = Arc::new(MemoryStore::new());
        let host = threaded_host(pool, store.clone(), false);
        let app = Caller::app("chat", AppKind::FirstParty);
        let mut hot = Vec::new();
        for _ in 0..4 {
            let made = host.create_session(&app, &PresetId::from("test"), Default::default());
            hot.push(wait(made, CALL).unwrap());
        }
        let mut joins = Vec::new();
        for t in 0..8usize {
            let (host, app, hot) = (host.clone(), app.clone(), hot.clone());
            joins.push(thread::spawn(move || {
                for i in 0..300usize {
                    let s = &hot[(t + i) % hot.len()];
                    let _ = wait(host.rename_session(&app, s, format!("t{t} {i}")), CALL);
                    if i % 50 == 0 {
                        let _ = wait(host.send(&app, s, text("Hi")), CALL);
                    }
                }
            }));
        }
        for j in joins {
            j.join().expect("a driver thread panicked");
        }
        let failed: Vec<String> = faults(&host).iter().map(|r| r.detail.clone()).collect();
        assert_eq!(failed, Vec::<String>::new(), "sessions failed under load");
        settle(&host, &store, &hot);
        for s in &hot {
            whole(&store.events(s)).unwrap_or_else(|e| panic!("{s}: {e}"));
        }
    });
}

// ----- isolation under load, on the deterministic spawner -----

fn post_tool() -> ToolSpec {
    ToolSpec {
        name: "post".into(),
        description: "Post a message.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ActsOutward],
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

/// Five apps with forty sessions each, every session waiting on a person:
/// an approval, a question, or (cancelled) nothing. No app can see, decide,
/// answer, drive, fork, subscribe to or rename another app's session, and
/// every attempt leaves the target's log as it was.
#[test]
fn two_hundred_sessions_across_five_apps_stay_apart() {
    let m = MemoryHost::new();
    let apps: Vec<Caller> = ["a1", "a2", "a3", "a4", "a5"]
        .iter()
        .map(|a| m.caller(&m.app_token(a, AppKind::FirstParty)))
        .collect();
    let mut owned: Vec<(usize, SessionId)> = Vec::new();
    for i in 0..200usize {
        let a = &apps[i % apps.len()];
        let made = m
            .host
            .create_session(a, &PresetId::from("test"), Default::default());
        let s = m.block_on(made).unwrap();
        m.block_on(m.host.register_client_tools(a, &s, vec![post_tool()]))
            .unwrap();
        match i % 3 {
            0 => m.model.calls(&[("post", "{}")]),
            1 => m
                .model
                .calls(&[("ask_user", "{\"prompt\":\"Which one?\"}")]),
            _ => m.model.text("Fine."),
        }
        m.block_on(m.host.send(a, &s, text("Go"))).unwrap();
        if i % 7 == 0 {
            m.block_on(m.host.cancel(a, &s)).unwrap();
        }
        owned.push((i % apps.len(), s));
    }
    let shell = Caller::shell();
    let all_pending = m.block_on(m.host.list_approvals(&shell)).unwrap();
    assert!(all_pending.len() > 50);
    for (k, a) in apps.iter().enumerate() {
        let mine = m.block_on(m.host.list_approvals(a)).unwrap();
        assert!(mine.iter().all(|p| Some(&p.owner) == a.scope.app()));
        let n = all_pending
            .iter()
            .filter(|p| Some(&p.owner) == a.scope.app())
            .count();
        assert_eq!(mine.len(), n, "app {k} sees all of its own approvals");
    }
    let nf = Err(HostError::NotFound);
    for (k, s) in &owned {
        let attacker = &apps[(k + 1) % apps.len()];
        let before = m.log(s);
        let snap = m.block_on(m.host.open_session(&shell, s)).unwrap();
        for id in &snap.approvals {
            let t = m.user_action(attacker, s, id);
            let d = m.host.decide_approval(
                attacker,
                s,
                id,
                DecisionInput::Allow,
                Some(Remember::Session),
                Some(t),
            );
            assert_eq!(m.block_on(d), nf);
        }
        for q in &snap.questions {
            let ans = AnswerInput {
                text: Some("the attacker's".into()),
                ..AnswerInput::default()
            };
            let t = Some(m.answer_action(attacker, s, q));
            let got = m.block_on(m.host.answer_question(attacker, s, q, ans, t));
            assert_eq!(got, nf);
        }
        let call = CallId::from("cal_0001");
        let out = ClientOutcome::Ok(vec![Block::text("forged")]);
        assert_eq!(
            m.block_on(m.host.client_tool_result(attacker, s, &call, out, None)),
            nf
        );
        assert_eq!(m.block_on(m.host.open_session(attacker, s)).map(|_| ()), nf);
        assert_eq!(
            m.block_on(m.host.send(attacker, s, text("x"))).map(|_| ()),
            nf
        );
        assert_eq!(m.block_on(m.host.cancel(attacker, s)), nf);
        assert_eq!(
            m.block_on(m.host.rename_session(attacker, s, "x".into())),
            nf
        );
        assert_eq!(m.block_on(m.host.archive_session(attacker, s, true)), nf);
        assert_eq!(m.block_on(m.host.subscribe(attacker, s, 0)).map(|_| ()), nf);
        assert_eq!(
            m.block_on(m.host.list_artifacts(attacker, s)).map(|_| ()),
            nf
        );
        let turn = TurnId::from("trn_0001");
        let fork =
            m.host
                .fork_session(attacker, s, ForkPoint::BeforeTurn(turn), ForkReason::Branch);
        assert_eq!(m.block_on(fork).map(|_| ()), nf);
        assert_eq!(m.log(s), before, "{s} changed by another app");
        assert!(gapless(&before), "{s}");
    }
    // Each app still decides its own, and its sessions go on.
    for (k, s) in owned.iter().take(30) {
        let a = &apps[*k];
        let snap = m.block_on(m.host.open_session(a, s)).unwrap();
        for id in &snap.approvals {
            let t = m.user_action(a, s, id);
            let d = m
                .host
                .decide_approval(a, s, id, DecisionInput::Deny, None, Some(t));
            m.block_on(d).unwrap();
        }
        assert!(gapless(&m.log(s)), "{s}");
    }
}

fn gapless(log: &[SessionEvent]) -> bool {
    log.iter().enumerate().all(|(i, e)| e.seq == i as u64 + 1)
}
