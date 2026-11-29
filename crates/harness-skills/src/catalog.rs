// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The skill catalog: which enabled skills a session is offered, in what
//! order, and the prompt section that lists them inside the profile's
//! budget. The catalog is built once, when the session starts, so the
//! model's cached prompt survives.
//!
//! The merge by name, the single-line text and the way a tight budget is
//! shared between lines are ported from R1's skill catalog (see
//! THIRD-PARTY-NOTICES.md): every line in full when that fits; otherwise
//! every name, with the room left shared between the summaries one
//! character at a time in turn; otherwise names only, as many as fit. What
//! the budget leaves out is counted on a closing line, which is charged to
//! the budget too.

use crate::header;
use crate::store::{Root, SkillAt, StoredSkill};
use harness_core::skills::{SKILL_SEARCH, SKILL_VIEW};
use harness_core::Millis;

/// The longest summary on a catalog line, in characters.
pub const MAX_SUMMARY_CHARS: usize = 160;
/// The metadata key that holds a skill's summary.
pub const SUMMARY_KEY: &str = "isonomic-summary";
/// The metadata key that holds the kits a skill needs, separated by spaces.
pub const KITS_KEY: &str = "isonomic-kits";
/// The metadata key that holds a skill's version.
pub const VERSION_KEY: &str = "version";
const CUT: &str = "...";

/// A valid, enabled skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    /// Its name, which is its folder's name.
    pub name: String,
    /// Where it is.
    pub at: SkillAt,
    /// The header's description, on one line.
    pub description: String,
    /// The catalog summary: at most [`MAX_SUMMARY_CHARS`], on one line.
    pub summary: String,
    /// The kits it needs.
    pub kits: Vec<String>,
    /// Its version, when the header's metadata gives one.
    pub version: Option<String>,
    /// The store's hash of its content.
    pub hash: String,
    /// Whether the person pinned it.
    pub pinned: bool,
    /// When it was last loaded.
    pub last_used: Option<Millis>,
}

/// A stored skill the loader does not take, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// Where it is.
    pub at: SkillAt,
    /// Every reason, in words.
    pub reasons: Vec<String>,
}

/// Text on one line: runs of white space become one space, and control
/// characters are left out.
pub fn single_line(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters of `text`; a cut text ends in `...`.
pub fn cut_chars(text: &str, max: usize) -> String {
    if text.chars().nth(max).is_none() {
        return text.to_owned();
    }
    let keep = max.saturating_sub(CUT.chars().count());
    let end = text.char_indices().nth(keep).map_or(text.len(), |(i, _)| i);
    format!("{}{CUT}", &text[..end])
}

/// Read one stored skill and check it against the format.
pub fn read_skill(stored: &StoredSkill) -> Result<Skill, Refused> {
    let refuse = |reasons| Refused {
        at: stored.at.clone(),
        reasons,
    };
    let doc = header::read(&stored.document).map_err(|e| refuse(vec![e.to_string()]))?;
    let problems = doc.header.problems(Some(&stored.at.folder));
    if !problems.is_empty() {
        return Err(refuse(problems.iter().map(|p| p.message()).collect()));
    }
    let h = doc.header;
    let description = single_line(h.description.as_deref().unwrap_or(""));
    let summary = single_line(h.meta(SUMMARY_KEY).unwrap_or(&description));
    Ok(Skill {
        name: h.name.clone().unwrap_or_default(),
        at: stored.at.clone(),
        summary: cut_chars(&summary, MAX_SUMMARY_CHARS),
        description,
        kits: h
            .meta(KITS_KEY)
            .map(|k| k.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
        version: h.meta(VERSION_KEY).map(single_line),
        hash: stored.hash.clone(),
        pinned: stored.pinned,
        last_used: stored.last_used,
    })
}

/// Read every stored skill. Of two valid skills with one name the higher
/// root wins: personal over app, app over bundled. The skills come back
/// ordered by name.
pub fn load(stored: &[StoredSkill]) -> (Vec<Skill>, Vec<Refused>) {
    let (mut skills, mut refused): (Vec<Skill>, Vec<Refused>) = (Vec::new(), Vec::new());
    for s in stored {
        match read_skill(s) {
            Err(r) => refused.push(r),
            Ok(skill) => match skills.iter_mut().find(|k| k.name == skill.name) {
                Some(held) if held.at.root < skill.at.root => *held = skill,
                Some(_) => {}
                None => skills.push(skill),
            },
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    (skills, refused)
}

/// What a session may be offered.
#[derive(Clone, Copy, Debug)]
pub struct Selection<'a> {
    /// The preset's `[skills] use`: roots and skill names.
    pub sources: &'a [String],
    /// The kits the session offers a tool of.
    pub kits: &'a [String],
    /// The most skills the catalog lists; 0 offers none.
    pub entries: usize,
    /// The largest catalog section, in bytes.
    pub bytes: usize,
}

impl Selection<'_> {
    fn admits(&self, skill: &Skill) -> bool {
        // An entry that is a root's name is the root and never a skill.
        let named = |s: &String| match Root::parse(s) {
            Some(root) => root == skill.at.root,
            None => *s == skill.name,
        };
        self.sources.iter().any(named) && skill.kits.iter().all(|k| self.kits.contains(k))
    }

    /// The offer order: skills the preset names, in its order; then
    /// pinned ones; then the most recently used; then by name.
    fn rank(&self, skill: &Skill) -> (usize, bool, std::cmp::Reverse<Option<Millis>>) {
        let named = self
            .sources
            .iter()
            .position(|s| Root::parse(s).is_none() && *s == skill.name);
        (
            named.unwrap_or(usize::MAX),
            !skill.pinned,
            std::cmp::Reverse(skill.last_used),
        )
    }
}

/// What one session is offered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    /// Every skill the session may load, in offer order.
    pub skills: Vec<Skill>,
    /// The names on the catalog's lines, in order.
    pub listed: Vec<String>,
    /// The prompt section; `None` when no skill is offered.
    pub text: Option<String>,
}

impl Catalog {
    /// The skill tools this catalog brings: none without a section,
    /// `skill_view` with one, and `skill_search` when skills are left off
    /// its lines.
    pub fn tools(&self) -> Vec<&'static str> {
        match &self.text {
            None => Vec::new(),
            Some(_) if self.skills.len() > self.listed.len() => vec![SKILL_VIEW, SKILL_SEARCH],
            Some(_) => vec![SKILL_VIEW],
        }
    }
}

/// The section's first lines.
pub const INTRO: &str =
    "## Skills\nInstructions for kinds of task. Before a task one fits, load it with skill_view.";

/// The closing line that counts what the lines leave out.
fn marker(hidden: usize) -> String {
    format!("- {hidden} more: find them with skill_search.")
}

/// How much of each line fits: `None` leaves the line out, `Some(n)` keeps
/// its name and the first `n` characters of its summary.
fn allocate(lines: &[(&str, &str)], limit: usize) -> Vec<Option<usize>> {
    // Each line costs its text and the line break before it.
    let least = |name: &str| "- ".len() + name.len() + 1;
    let extra = |summary: &str| match summary.len() {
        0 => 0,
        n => ": ".len() + n,
    };
    let full: usize = lines.iter().map(|(n, s)| least(n) + extra(s)).sum();
    if full <= limit {
        return lines.iter().map(|(_, s)| Some(s.chars().count())).collect();
    }
    let names: usize = lines.iter().map(|(n, _)| least(n)).sum();
    if names > limit {
        let mut used = 0;
        return lines
            .iter()
            .map(|(n, _)| {
                let fits = used + least(n) <= limit;
                used += if fits { least(n) } else { 0 };
                fits.then_some(0)
            })
            .collect();
    }
    // Share what is left one character at a time, in turn, so no skill
    // takes the whole of it.
    let mut left = limit - names;
    let mut given = vec![(0usize, 0usize); lines.len()];
    let mut chars: Vec<_> = lines.iter().map(|(_, s)| s.char_indices()).collect();
    loop {
        let mut changed = false;
        for (i, (_, summary)) in lines.iter().enumerate() {
            let Some((at, c)) = chars[i].clone().next() else {
                continue;
            };
            let cost = extra(&summary[..at + c.len_utf8()]);
            let delta = cost - given[i].1;
            if delta <= left {
                chars[i].next();
                given[i] = (given[i].0 + 1, cost);
                left -= delta;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    given.into_iter().map(|(n, _)| Some(n)).collect()
}

/// The section for `listable` out of `total` offered skills, in at most
/// `bytes`, and the names on its lines. `None` when not one line fits.
fn render(listable: &[Skill], total: usize, bytes: usize) -> Option<(String, Vec<String>)> {
    let lines: Vec<(&str, &str)> = listable
        .iter()
        .map(|s| (s.name.as_str(), s.summary.as_str()))
        .collect();
    let room = |hidden: usize| {
        let closing = match hidden {
            0 => 0,
            n => marker(n).len() + 1,
        };
        bytes.checked_sub(INTRO.len() + closing)
    };
    let mut shares = allocate(&lines, room(total - listable.len())?);
    if shares.iter().any(Option::is_none) {
        // Lines are left out, so the closing line is needed: hold its
        // room back at its widest, and share again.
        shares = allocate(&lines, room(total)?);
    }
    let mut text = String::from(INTRO);
    let mut listed = Vec::new();
    for ((name, summary), share) in lines.iter().zip(&shares) {
        let Some(n) = share else { continue };
        let end = summary
            .char_indices()
            .nth(*n)
            .map_or(summary.len(), |c| c.0);
        text.push_str("\n- ");
        text.push_str(name);
        if end > 0 {
            text.push_str(": ");
            text.push_str(&summary[..end]);
        }
        listed.push((*name).to_owned());
    }
    if listed.is_empty() {
        return None;
    }
    if total > listed.len() {
        text.push('\n');
        text.push_str(&marker(total - listed.len()));
    }
    Some((text, listed))
}

/// The catalog for one session: the skills `selection` admits, in offer
/// order, and the section that fits its budget. With no budget, no
/// admitted skill, or no room for one line, nothing is offered.
pub fn build(skills: Vec<Skill>, selection: &Selection<'_>) -> Catalog {
    if selection.entries == 0 {
        return Catalog::default();
    }
    let mut skills: Vec<Skill> = skills.into_iter().filter(|s| selection.admits(s)).collect();
    skills.sort_by(|a, b| (selection.rank(a), &a.name).cmp(&(selection.rank(b), &b.name)));
    let listable = &skills[..skills.len().min(selection.entries)];
    match render(listable, skills.len(), selection.bytes) {
        Some((text, listed)) => Catalog {
            skills,
            listed,
            text: Some(text),
        },
        None => Catalog::default(),
    }
}
