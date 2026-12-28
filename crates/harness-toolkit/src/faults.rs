// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Services that follow a fault plan, for tests of what the kits and the
//! host do when a file system, an exec backend or an egress fails, hangs
//! or panics. Each wraps a service and asks the plan first on every
//! operation it names: [`Fault::Fail`] returns the service's own kind of
//! failure, [`Fault::Hang`] a future that never completes,
//! [`Fault::Panic`] panics with `"fault plan: <op>"`, and no fault passes
//! the call through. Methods not named pass through without a count.

use crate::files::{self, Change, ChangeId, Entry, FileSystem, FsError, FsResult, Hit, Linked};
use crate::shell::{
    self, Command, ExecBackend, ExecError, ExecResult, Output, Process, Progress, Ran,
};
use crate::web::{self, Checked, Chosen, Egress, Page, WebError, WebResult};
use harness_core::fault::{never, Fault, FaultPlan};
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::web_errors;
use harness_core::{AppId, CallId, SessionId};
use std::sync::Arc;

/// The code of a file system or exec failure the plan asked for.
pub const FAULT: &str = "test.fault";

/// What one call of `op` does instead of its work: `Some` is the future
/// the call returns, `fail` making its failure.
fn faulted<'a, T: Send + 'static, E: Send + 'static>(
    plan: &FaultPlan,
    op: &str,
    fail: fn(String) -> E,
) -> Option<BoxFuture<'a, Result<T, E>>> {
    match plan.next(op)? {
        Fault::Fail => Some(ready(Err(fail(format!("fault plan: {op}"))))),
        Fault::Hang => Some(never()),
        Fault::Panic => panic!("fault plan: {op}"),
    }
}

fn fs_fault(message: String) -> FsError {
    FsError::new(FAULT, message)
}

fn exec_fault(message: String) -> ExecError {
    ExecError::new(FAULT, message)
}

fn web_fault(message: String) -> WebError {
    WebError::new(web_errors::FAILED, message)
}

/// A file system that follows a fault plan. Operations: `stat`, `list`,
/// `read`, `search`, `write`, `rename`, `trash`, `undo`; the `_with`
/// forms count as their plain operation. A failure is `test.fault`.
pub struct FaultyFiles<F: FileSystem> {
    /// The file system behind it.
    pub inner: F,
    /// The plan.
    pub plan: Arc<FaultPlan>,
}

impl<F: FileSystem> FaultyFiles<F> {
    /// Wrap a file system with an empty plan.
    pub fn new(inner: F) -> Self {
        Self {
            inner,
            plan: Arc::new(FaultPlan::new()),
        }
    }

    fn fault<'a, T: Send + 'static>(&self, op: &str) -> Option<BoxFuture<'a, FsResult<T>>> {
        faulted(&self.plan, op, fs_fault)
    }
}

impl<F: FileSystem> FileSystem for FaultyFiles<F> {
    fn linked(&self, app: &AppId) -> Vec<Linked> {
        self.inner.linked(app)
    }
    fn stat<'a>(&'a self, at: &'a files::Place) -> BoxFuture<'a, FsResult<Option<Entry>>> {
        self.fault("stat").unwrap_or_else(|| self.inner.stat(at))
    }
    fn list<'a>(&'a self, at: &'a files::Place) -> BoxFuture<'a, FsResult<Vec<Entry>>> {
        self.fault("list").unwrap_or_else(|| self.inner.list(at))
    }
    fn read<'a>(&'a self, at: &'a files::Place, max: usize) -> BoxFuture<'a, FsResult<String>> {
        self.fault("read")
            .unwrap_or_else(|| self.inner.read(at, max))
    }
    #[allow(deprecated)]
    fn search<'a>(
        &'a self,
        at: &'a files::Place,
        query: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>> {
        (self.fault("search")).unwrap_or_else(|| self.inner.search(at, query, text))
    }
    fn write<'a>(
        &'a self,
        at: &'a files::Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        (self.fault("write")).unwrap_or_else(|| self.inner.write(at, text, append, expect, by))
    }
    fn write_with<'a>(
        &'a self,
        at: &'a files::Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let pass = || self.inner.write_with(at, text, append, expect, by, keep);
        self.fault("write").unwrap_or_else(pass)
    }
    fn rename<'a>(
        &'a self,
        from: &'a files::Place,
        to: &'a files::Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>> {
        (self.fault("rename")).unwrap_or_else(|| self.inner.rename(from, to, by))
    }
    fn rename_with<'a>(
        &'a self,
        from: &'a files::Place,
        to: &'a files::Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        (self.fault("rename")).unwrap_or_else(|| self.inner.rename_with(from, to, by, keep))
    }
    fn trash<'a>(&'a self, at: &'a files::Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.fault("trash")
            .unwrap_or_else(|| self.inner.trash(at, by))
    }
    fn trash_with<'a>(
        &'a self,
        at: &'a files::Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        (self.fault("trash")).unwrap_or_else(|| self.inner.trash_with(at, by, keep))
    }
    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        self.fault("undo")
            .unwrap_or_else(|| self.inner.undo(app, by))
    }
    fn undo_with<'a>(
        &'a self,
        app: &'a AppId,
        by: &'a ChangeId,
        overwrite: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        (self.fault("undo")).unwrap_or_else(|| self.inner.undo_with(app, by, overwrite))
    }
    fn reversible(&self, folder: &str) -> bool {
        self.inner.reversible(folder)
    }
    fn reversible_at(&self, at: &files::Place) -> bool {
        self.inner.reversible_at(at)
    }
    fn changes<'a>(
        &'a self,
        app: &'a AppId,
        session: &'a SessionId,
        max: usize,
    ) -> BoxFuture<'a, Vec<Change>> {
        self.inner.changes(app, session, max)
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>> {
        self.inner.forget(sessions)
    }
}

/// The files suite runs over a faulty file system as over the one behind.
impl<F: files::contract::Bench> files::contract::Bench for FaultyFiles<F> {
    fn link(&self, app: &str, id: &str, label: &str, read_only: bool) {
        self.inner.link(app, id, label, read_only);
    }
    fn unlink(&self, app: &str, id: &str) {
        self.inner.unlink(app, id);
    }
    fn put(&self, folder: &str, path: &str, text: &str) {
        self.inner.put(folder, path, text);
    }
    fn symlink(&self, folder: &str, path: &str, to: Option<(&str, &str)>) {
        self.inner.symlink(folder, path, to);
    }
    fn snapshot(&self, folder: &str) -> Vec<(String, Option<String>)> {
        self.inner.snapshot(folder)
    }
}

/// An exec backend that follows a fault plan. Operation: `run`. A failure
/// is `test.fault`: the command did not run.
pub struct FaultyExec<E: ExecBackend> {
    /// The backend behind it.
    pub inner: E,
    /// The plan.
    pub plan: Arc<FaultPlan>,
}

impl<E: ExecBackend> FaultyExec<E> {
    /// Wrap a backend with an empty plan.
    pub fn new(inner: E) -> Self {
        Self {
            inner,
            plan: Arc::new(FaultPlan::new()),
        }
    }
}

impl<E: ExecBackend> ExecBackend for FaultyExec<E> {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn confined(&self) -> bool {
        self.inner.confined()
    }
    fn never(&self) -> Vec<String> {
        self.inner.never()
    }
    fn run<'a>(&'a self, command: &'a Command) -> BoxFuture<'a, ExecResult<Ran>> {
        let fault = faulted(&self.plan, "run", exec_fault);
        fault.unwrap_or_else(|| self.inner.run(command))
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        self.inner.read(session, process)
    }
    fn stop<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
    ) -> BoxFuture<'a, ExecResult<Output>> {
        self.inner.stop(session, process)
    }
    fn cancel(&self, session: &SessionId, call: &CallId) {
        self.inner.cancel(session, call);
    }
    fn processes(&self, session: &SessionId) -> Vec<Process> {
        self.inner.processes(session)
    }
    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.inner.end(sessions)
    }
    fn enforcement(&self) -> shell::Enforcement {
        self.inner.enforcement()
    }
    fn refused(&self, session: &SessionId, call: &CallId) -> Vec<shell::refused::Refused> {
        self.inner.refused(session, call)
    }
    fn shell(&self) -> &'static str {
        self.inner.shell()
    }
    fn platform(&self) -> &'static str {
        self.inner.platform()
    }
    fn limits(&self) -> shell::Limits {
        self.inner.limits()
    }
    fn read_within<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
        wait: shell::Wait,
    ) -> BoxFuture<'a, ExecResult<Progress>> {
        self.inner.read_within(session, process, wait)
    }
    fn write<'a>(
        &'a self,
        session: &'a SessionId,
        process: &'a str,
        typed: &'a shell::Typed,
        by: shell::Typist,
    ) -> BoxFuture<'a, ExecResult<()>> {
        self.inner.write(session, process, typed, by)
    }
    fn peek(&self, session: &SessionId, process: &str, max_bytes: usize) -> String {
        self.inner.peek(session, process, max_bytes)
    }
    fn glance(&self, session: &SessionId, process: &str, max_bytes: usize) -> String {
        self.inner.glance(session, process, max_bytes)
    }
    fn take_ended(&self) -> Vec<(SessionId, String, shell::Ended)> {
        self.inner.take_ended()
    }
    fn watch(&self, sink: Option<Arc<dyn shell::LiveSink>>) {
        self.inner.watch(sink);
    }
    fn heard(&self, session: &SessionId) {
        self.inner.heard(session);
    }
}

/// An egress that follows a fault plan. Operations: `check`, `read`. A
/// failure is `web.failed`, as for a site that cannot be reached.
pub struct FaultyEgress<E: Egress> {
    /// The egress behind it.
    pub inner: E,
    /// The plan.
    pub plan: Arc<FaultPlan>,
}

impl<E: Egress> FaultyEgress<E> {
    /// Wrap an egress with an empty plan.
    pub fn new(inner: E) -> Self {
        Self {
            inner,
            plan: Arc::new(FaultPlan::new()),
        }
    }
}

impl<E: Egress> Egress for FaultyEgress<E> {
    fn check<'a>(&'a self, app: &'a AppId, url: &'a str) -> BoxFuture<'a, WebResult<Checked>> {
        let fault = faulted(&self.plan, "check", web_fault);
        fault.unwrap_or_else(|| self.inner.check(app, url))
    }
    fn read<'a>(&'a self, at: &'a Checked, chosen: Chosen) -> BoxFuture<'a, WebResult<Page>> {
        let fault = faulted(&self.plan, "read", web_fault);
        fault.unwrap_or_else(|| self.inner.read(at, chosen))
    }
    fn read_with<'a>(
        &'a self,
        at: &'a Checked,
        how: web::ReadHow<'a>,
    ) -> BoxFuture<'a, WebResult<Page>> {
        let fault = faulted(&self.plan, "read", web_fault);
        fault.unwrap_or_else(|| self.inner.read_with(at, how))
    }
    fn save<'a>(
        &'a self,
        at: &'a Checked,
        chosen: web::Chosen,
        sites: &'a web::SiteRules,
        to: &'a crate::files::Place,
    ) -> BoxFuture<'a, WebResult<web::Saved>> {
        self.inner.save(at, chosen, sites, to)
    }
    fn saves(&self) -> bool {
        self.inner.saves()
    }
    fn backend(&self) -> &'static str {
        self.inner.backend()
    }
}

/// The egress suite runs over a faulty egress as over the one behind.
impl<E: web::contract::Bench> web::contract::Bench for FaultyEgress<E> {
    fn serve(&self, url: &str, title: &str, text: &str) {
        self.inner.serve(url, title, text);
    }
    fn redirect(&self, from: &str, to: &str) {
        self.inner.redirect(from, to);
    }
    fn oversized(&self, url: &str) {
        self.inner.oversized(url);
    }
    fn binary(&self, url: &str) {
        self.inner.binary(url);
    }
    fn disallow(&self, url: &str) {
        self.inner.disallow(url);
    }
    fn point(&self, host: &str, answers: &[&str]) {
        self.inner.point(host, answers);
    }
    fn connections(&self) -> Vec<(String, String)> {
        self.inner.connections()
    }
    fn serve_html(&self, url: &str, html: &str) {
        self.inner.serve_html(url, html);
    }
    fn serve_raw(&self, url: &str, content_type: Option<&str>, bytes: u64, declare: bool) {
        self.inner.serve_raw(url, content_type, bytes, declare);
    }
    fn status(&self, url: &str, code: u16) {
        self.inner.status(url, code);
    }
    fn rules(&self, host: &str, code: u16, text: &str) {
        self.inner.rules(host, code, text);
    }
    fn body_sent(&self, url: &str) -> u64 {
        self.inner.body_sent(url)
    }
    fn lookups(&self) -> Vec<String> {
        self.inner.lookups()
    }
    fn save_into(&self) -> Option<std::sync::Arc<dyn crate::files::FileSystem>> {
        self.inner.save_into()
    }
    fn saved(&self, folder: &str, path: &str) -> Option<u64> {
        self.inner.saved(folder, path)
    }
}
