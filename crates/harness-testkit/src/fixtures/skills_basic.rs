// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! skills-basic: a session on the Intel profile that is offered skills. Its
//! system prompt ends with the catalog; a skill is loaded, a long one is
//! loaded in two parts, one of its files is shown, a skill that needs a kit
//! the session does not offer cannot be loaded, and a search finds a skill
//! the catalog had no room for, which is then loaded. No load or search
//! asks. The preset allows saving: the session proposes a skill, the
//! person is asked with the whole text, offered "once" only, and says no,
//! so nothing is saved. The results are what the skill tools return over
//! this seed; harness-skills' tests replay every recorded call to check.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::access::{PreviewItem, Scope};
use harness_core::skills::{SKILLS_SCOPE_ID, SKILL_SPECS};
use harness_core::*;

/// The preset's `[skills] use`.
pub const SOURCES: &[&str] = &["bundled", "personal"];
/// The result cap the session's tools were given: the Intel profile's.
pub const CAP: usize = 2 * 1024;
/// The preset's own prompt.
pub const PROMPT: &str = "You are a helpful assistant.";

/// The catalog the session was offered: eight lines in 600 bytes, the
/// pinned skill first, and three skills left to `skill_search`.
pub const CATALOG: &str = "## Skills\nInstructions for kinds of task. Before a task one fits, load it with skill_view.\n- review-code: Review a change for bugs and unclear names.\n- check-links: Find links that no longer work.\n- clean-tables: Tidy a table of data before using it.\n- draft-reply: Draft a short, polite reply.\n- explain-code: Explain what a piece of code does.\n- fix-tests: Find why a test fails and fix the cause.\n- my-style: Write the way I like.\n- name-files: Name files so they sort well.\n- 3 more: find them with skill_search.";

/// The bundled skills that need no kit, as (name, summary).
const PLAIN: &[(&str, &str)] = &[
    ("check-links", "Find links that no longer work."),
    ("clean-tables", "Tidy a table of data before using it."),
    ("draft-reply", "Draft a short, polite reply."),
    ("explain-code", "Explain what a piece of code does."),
    ("fix-tests", "Find why a test fails and fix the cause."),
    ("name-files", "Name files so they sort well."),
    ("plan-steps", "Break a task into small steps."),
    ("sum-up", "Sum up a long text in a few lines."),
    ("write-notes", "Turn a talk into clear notes."),
];

/// The instructions of review-code: long enough for two parts.
pub fn review_body() -> String {
    let mut body =
        String::from("# Review a change\n\nRead the whole change before you say anything.\n");
    for i in 1..=44 {
        body.push_str(&format!(
            "{i}. Check point {i}: say what you looked at and what you found.\n"
        ));
    }
    body.push_str("Close with the one thing to fix first.");
    body
}

/// One enabled skill of the seed.
pub struct Seed {
    /// `bundled` or `personal`.
    pub root: &'static str,
    /// The folder, which is the name.
    pub folder: &'static str,
    /// Its `SKILL.md`.
    pub document: String,
    /// Whether the person pinned it.
    pub pinned: bool,
    /// Files beside `SKILL.md`, as (path, text).
    pub files: &'static [(&'static str, &'static str)],
}

/// The enabled skills before the session. The personal one is approved.
pub fn seed() -> Vec<Seed> {
    let doc = |name: &str, summary: &str, extra: &str, body: &str| {
        format!("---\nname: {name}\ndescription: {summary}\n{extra}---\n{body}\n")
    };
    let mut out: Vec<Seed> = PLAIN
        .iter()
        .map(|(name, summary)| Seed {
            root: "bundled",
            folder: name,
            document: doc(
                name,
                summary,
                "",
                &format!("# {name}\n\n{summary} Work in small steps and say what you did."),
            ),
            pinned: false,
            files: &[],
        })
        .collect();
    out.push(Seed {
        root: "bundled",
        folder: "review-code",
        document: doc(
            "review-code",
            "Review a change for bugs and unclear names. Use when the person asks for a review.",
            "license: Apache-2.0\nmetadata:\n  version: \"1.2\"\n  isonomic-summary: Review a change for bugs and unclear names.\n",
            &review_body(),
        ),
        pinned: true,
        files: &[
            ("references/checklist.md", "- Names say what things are.\n- Errors are handled.\n"),
            ("scripts/lint.sh", "echo lint\n"),
        ],
    });
    out.push(Seed {
        root: "bundled",
        folder: "tidy-folder",
        document: doc(
            "tidy-folder",
            "Sort a folder's files into subfolders.",
            "metadata:\n  isonomic-kits: files\n",
            "List the folder, then move each file.",
        ),
        pinned: false,
        files: &[],
    });
    out.push(Seed {
        root: "personal",
        folder: "my-style",
        document: doc(
            "my-style",
            "Write the way I like.",
            "",
            "Short sentences. No exclamation marks.",
        ),
        pinned: false,
        files: &[],
    });
    out
}

fn offered() -> Vec<ToolSpec> {
    // By name, as the host's registry orders them.
    let mut specs: Vec<ToolSpec> = SKILL_SPECS.iter().map(|s| s.tool_spec()).collect();
    specs.sort_by(|a, b| a.name.cmp(&b.name));
    specs
}

fn spec(name: &str) -> ToolSpec {
    harness_core::skills::skill_tool_spec(name)
        .map(|s| s.tool_spec())
        .unwrap_or_else(|| panic!("{name} is a skill tool"))
}

/// What a load records: the skill, its root, the store's hash, the part,
/// and the version and file when there is one.
struct Load<'a> {
    skill: &'a str,
    root: &'a str,
    hash: &'a str,
    part: (u64, u64),
    version: Option<&'a str>,
    file: Option<&'a str>,
}

fn view(r: &mut Recorder, s: &mut Ctx, id: &str, input: Value, load: Load<'_>, out: &str) {
    let mut facts = vec![
        ("skill", Value::from(load.skill)),
        ("root", Value::from(load.root)),
        ("hash", Value::from(load.hash)),
        ("part", Value::from(load.part.0)),
        ("parts", Value::from(load.part.1)),
    ];
    if let Some(v) = load.version {
        facts.push(("version", Value::from(v)));
    }
    if let Some(f) = load.file {
        facts.push(("file", Value::from(f)));
    }
    let done = ToolResult {
        meta: Some(Value::object(facts)),
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.call(s, call(id, &spec("skill_view"), input, None));
    r.result(s, done, 20);
}

fn open(r: &mut Recorder, s: &mut Ctx, says: &str, first: bool) {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    r.context(s, None);
    r.step(s, Purpose::Reply, first.then(offered));
    r.reply(
        s,
        text("Let me check my skills."),
        StopReason::ToolUse,
        None,
    );
}

fn close(r: &mut Recorder, s: &mut Ctx, answer: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text(answer), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
    r.advance(20_000);
}

fn named(name: &str) -> Value {
    Value::object([("name", Value::from(name))])
}

/// The hashes the fake store gives the seed's skills.
const HASH_SUM_UP: &str = "8d1e4ed67710547a";
const HASH_REVIEW: &str = "4f4cf92bc8a0a1f2";
const HASH_PLAN: &str = "c321e1704ef83502";
/// Where review-code's first part ends.
const CUT: usize = 1875;

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Intel);
    r.preset_prompt(&mut s, &format!("{PROMPT}\n\n{CATALOG}"));

    open(&mut r, &mut s, "Sum up this article for me.", true);
    let load = |skill, hash, part| Load {
        skill,
        root: "bundled",
        hash,
        part,
        version: None,
        file: None,
    };
    view(
        &mut r,
        &mut s,
        "cal_0001",
        named("sum-up"),
        load("sum-up", HASH_SUM_UP, (1, 1)),
        "Skill sum-up (bundled): part 1 of 1.\n\n# sum-up\n\nSum up a long text in a few lines. Work in small steps and say what you did.",
    );
    close(&mut r, &mut s, "Here is the article in three lines.");

    open(&mut r, &mut s, "Now review my change.", false);
    let body = review_body();
    let review = |part, file| Load {
        version: Some("1.2"),
        file,
        ..load("review-code", HASH_REVIEW, part)
    };
    view(
        &mut r,
        &mut s,
        "cal_0002",
        named("review-code"),
        review((1, 2), None),
        &format!(
            "Skill review-code (bundled): part 1 of 2. Next: part 2.\n\n{}",
            &body[..CUT]
        ),
    );
    let second = Value::object([
        ("name", Value::from("review-code")),
        ("part", Value::from(2u64)),
    ]);
    view(
        &mut r,
        &mut s,
        "cal_0003",
        second,
        review((2, 2), None),
        &format!(
            "Skill review-code (bundled): part 2 of 2.\n\n{}\n\nFiles, shown with file: references/checklist.md",
            &body[CUT..]
        ),
    );
    let file = Value::object([
        ("name", Value::from("review-code")),
        ("file", Value::from("references/checklist.md")),
    ]);
    view(
        &mut r,
        &mut s,
        "cal_0004",
        file,
        review((1, 1), Some("references/checklist.md")),
        "Skill review-code (bundled), file references/checklist.md: part 1 of 1.\n\n- Names say what things are.\n- Errors are handled.\n",
    );
    close(
        &mut r,
        &mut s,
        "The change reads well; fix the unclear name first.",
    );

    open(
        &mut r,
        &mut s,
        "Tidy my folder, then plan the release.",
        false,
    );
    let message = "No skill named tidy-folder is offered. Skills: review-code, check-links, clean-tables, draft-reply, explain-code, fix-tests, my-style, name-files, plan-steps, sum-up, write-notes.";
    let failed = ToolResult {
        error: Some(ErrorInfo::new("skills.not_found", message)),
        ..result("cal_0005", ToolOutcome::Error, text(message))
    };
    r.call(
        &mut s,
        call("cal_0005", &spec("skill_view"), named("tidy-folder"), None),
    );
    r.result(&mut s, failed, 0);
    let query = Value::object([("query", Value::from("plan the steps of a task"))]);
    r.call(&mut s, call("cal_0006", &spec("skill_search"), query, None));
    let found = "Load one with skill_view.\n- plan-steps: Break a task into small steps.";
    r.result(&mut s, result("cal_0006", ToolOutcome::Ok, text(found)), 10);
    view(
        &mut r,
        &mut s,
        "cal_0007",
        named("plan-steps"),
        load("plan-steps", HASH_PLAN, (1, 1)),
        "Skill plan-steps (bundled): part 1 of 1.\n\n# plan-steps\n\nBreak a task into small steps. Work in small steps and say what you did.",
    );
    close(
        &mut r,
        &mut s,
        "I have no way to work in your folders here. For the release, here are the steps.",
    );

    open(&mut r, &mut s, "Keep that release plan as a skill.", false);
    refused_save(&mut r, &mut s);
    close(&mut r, &mut s, "Understood, I did not save it.");
    r.finish()
}

/// The skill the session proposes, as (name, description, text).
pub const SAVE: (&str, &str, &str) = (
    "plan-release",
    "Plan a release in small steps. Use when the person asks what is left before a release.",
    "# Plan a release\n\n1. List what changed since the last release.\n2. Mark what still needs a test.\n3. Name the one thing that could stop the release.\n4. Give the steps in order, each with its owner.",
);

/// What the person sees the save's scope called.
pub const SAVE_LABEL: &str = "Your skills";

/// A save that asks and is denied: the approval names the person's own
/// skills, shows the name, the description and the whole text, cannot be
/// undone and offers "once" only. Nothing is saved.
fn refused_save(r: &mut Recorder, s: &mut Ctx) {
    let id = "cal_0008";
    let input = Value::object([
        ("name", Value::from(SAVE.0)),
        ("description", Value::from(SAVE.1)),
        ("text", Value::from(SAVE.2)),
    ]);
    let tool = spec("skill_save");
    // The loop's summary: the tool and its input, cut at 200 bytes.
    let mut summary = format!(
        "{} {}",
        tool.name,
        serde_json::to_string(&input).unwrap_or_default()
    );
    let mut cut = 197;
    while !summary.is_char_boundary(cut) {
        cut -= 1;
    }
    summary.truncate(cut);
    summary.push('…');
    r.call(s, call(id, &tool, input, None));
    let approval = ApprovalId::new(r.id("apv"));
    let item = |label: &str, value: &str| PreviewItem {
        label: label.to_owned(),
        value: value.to_owned(),
    };
    r.emit(
        s,
        Event::ApprovalRequest(ApprovalRequest {
            approval: approval.clone(),
            call: Some(CallId::from(id)),
            summary,
            rule: ApprovalRule::Grant,
            effects: tool.effects.clone(),
            expires_at: Some(r.now() + 300_000),
            scope: Some(Scope {
                kind: ScopeKind::Skills,
                id: SKILLS_SCOPE_ID.to_owned(),
                label: SAVE_LABEL.to_owned(),
            }),
            preview: vec![
                item("Name", SAVE.0),
                item("Description", SAVE.1),
                item("Instructions", SAVE.2),
            ],
            reversible: Some(false),
            remember: Some(Remember::Once),
            confirm: None,
            calls: Vec::new(),
        }),
    );
    r.advance(4_000);
    r.emit(
        s,
        Event::ApprovalDecision(ApprovalDecision {
            approval,
            decision: Decision::Deny,
            basis: Basis::User,
            by: by(DeciderScope::Shell, None),
            answer: None,
            reason: None,
            remember: None,
        }),
    );
    r.result(
        s,
        result(
            id,
            ToolOutcome::Denied,
            text("The person denied this action. Do not retry it unless they ask."),
        ),
        0,
    );
}
