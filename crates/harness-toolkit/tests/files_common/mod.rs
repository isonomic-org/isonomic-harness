// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the files tests share: a kit over the memory store with Design
//! (`f1`, writable) and Notes (`f2`, read only) linked for `chat`, a way
//! to run one call as the host does, and the seeded generator of
//! `files_caps.rs`.

#![allow(dead_code)]

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::files::{FilesKit, MemoryFs};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::cell::Cell;
use std::sync::Arc;

/// Run a future that the memory store finishes at once.
pub fn poll<T>(f: BoxFuture<'_, T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut f = f;
    for _ in 0..1000 {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
    panic!("the memory store did not finish")
}

/// What one call gave.
#[derive(Debug)]
pub struct Done {
    /// The text of an ok result, or the message of an error.
    pub text: String,
    /// The error code, or `None` for an ok result.
    pub code: Option<String>,
    /// The result's meta.
    pub meta: Option<Value>,
    /// What `access` answered, when it answered an access.
    pub access: Option<harness_core::access::Access>,
}

impl Done {
    /// The text of an ok result; panics with the error otherwise.
    pub fn ok(&self) -> &str {
        assert!(self.code.is_none(), "{self:?}");
        &self.text
    }

    /// The code of an error; panics on an ok result.
    pub fn code(&self) -> &str {
        self.code
            .as_deref()
            .unwrap_or_else(|| panic!("ok: {}", self.text))
    }

    /// A meta field.
    pub fn meta(&self, key: &str) -> Option<&Value> {
        self.meta.as_ref().and_then(|m| m.get(key))
    }
}

/// A kit over a memory store.
pub struct Bench {
    pub fs: Arc<MemoryFs>,
    pub kit: Arc<FilesKit>,
    pub tools: Vec<Arc<dyn Tool>>,
    pub session: String,
    next: Cell<u32>,
}

/// Design and Notes linked for `chat`.
pub fn bench() -> Bench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.link("chat", "f2", "Notes", true);
    with_fs(fs)
}

/// A kit over `fs`.
pub fn with_fs(fs: Arc<MemoryFs>) -> Bench {
    let kit = FilesKit::new(fs.clone());
    with_kit(fs, kit)
}

/// A bench over a kit already made.
pub fn with_kit(fs: Arc<MemoryFs>, kit: Arc<FilesKit>) -> Bench {
    Bench {
        tools: kit.tools(),
        kit,
        fs,
        session: "s1".into(),
        next: Cell::new(0),
    }
}

/// An input object from JSON.
pub fn input(json: &str) -> Value {
    Value::parse_json(json).unwrap_or_else(|| panic!("bad test input {json}"))
}

impl Bench {
    /// The context of the next call.
    pub fn cx(&self, cap: Option<usize>) -> ToolCtx {
        self.next.set(self.next.get() + 1);
        ToolCtx {
            session: SessionId::from(self.session.as_str()),
            app: AppId::from("chat"),
            call: CallId::from(format!("cal_{:04}", self.next.get()).as_str()),
            now: 0,
            child: None,
            result_cap: cap,
            turn: None,
            asker: None,
            approved: false,
        }
    }

    /// The tool by name.
    pub fn tool(&self, name: &str) -> &Arc<dyn Tool> {
        self.tools
            .iter()
            .find(|t| t.spec().name == name)
            .expect("a files tool")
    }

    /// Resolve, then run, with the default cap.
    pub fn run(&self, name: &str, json: &str) -> Done {
        self.run_cap(name, json, None)
    }

    /// Resolve, then run: what the host does once policy allows the call.
    pub fn run_cap(&self, name: &str, json: &str, cap: Option<usize>) -> Done {
        self.run_input(name, &input(json), cap)
    }

    /// [`run_cap`](Self::run_cap) with an input value.
    pub fn run_input(&self, name: &str, input: &Value, cap: Option<usize>) -> Done {
        let t = self.tool(name);
        let c = self.cx(cap);
        let access = match poll(t.access(input, &c).expect("a files tool resolves")) {
            Ok(a) => a,
            Err(d) => return done(d, None),
        };
        match poll(t.call(input, &c)) {
            ToolOutput::Done(d) => done(d, Some(access)),
            ToolOutput::Ask(_) => panic!("files tools never ask"),
        }
    }
}

fn done(d: ToolDone, access: Option<harness_core::access::Access>) -> Done {
    let text = d
        .content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    Done {
        text,
        code: d.error.map(|e| e.code),
        meta: d.meta,
        access,
    }
}

/// The seeded generator of `files_caps.rs`.
pub struct Gen(pub u64);

impl Gen {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: u64) -> usize {
        (self.next() % n.max(1)) as usize
    }

    /// Up to `max` characters of a small alphabet with wide characters.
    pub fn word(&mut self, max: usize) -> String {
        const ALPHABET: &[&str] = &[
            "a", "b", "Z", "é", "漢", "🙂", " ", "\t", "-", "\u{2014}", ".",
        ];
        let len = self.below(max as u64 + 1);
        (0..len)
            .map(|_| ALPHABET[self.below(ALPHABET.len() as u64)])
            .collect()
    }
}
