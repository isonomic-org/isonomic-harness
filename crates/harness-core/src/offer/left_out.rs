// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one line of the system text that names the tools a session can
//! reach only through `find_tool` (`docs/tools.md`).

/// A left-out tool as the line shows it. `summary` is `None` for a client
/// tool, whose words never enter the system text.
#[derive(Clone, Copy, Debug)]
pub struct LeftOut<'a> {
    /// The tool's name.
    pub name: &'a str,
    /// Its description, for an engine tool.
    pub summary: Option<&'a str>,
}

/// The line's budget on the smallest profile, names only.
pub const LINE_SMALL: usize = 240;
/// The line's budget on the other profiles, with summaries.
pub const LINE_LARGE: usize = 1_024;
/// A summary is the description cut to this many characters.
const SUMMARY_CHARS: usize = 80;
const HEAD: &str = "More tools through find_tool: ";

/// The line, or `None` when `tools` is empty. Within `budget` bytes:
/// with `summaries`, each engine tool as `name (summary)`; when that does
/// not fit, names only; when those do not fit, names are dropped from the
/// end and the line ends `, and N more.`
pub fn left_out_line(tools: &[LeftOut<'_>], budget: usize, summaries: bool) -> Option<String> {
    if tools.is_empty() {
        return None;
    }
    let names: Vec<String> = tools.iter().map(|t| t.name.to_owned()).collect();
    if summaries {
        let rich: Vec<String> = tools
            .iter()
            .map(|t| match t.summary.map(summary) {
                Some(s) if !s.is_empty() => format!("{} ({s})", t.name),
                _ => t.name.to_owned(),
            })
            .collect();
        let line = format!("{HEAD}{}.", rich.join(", "));
        if line.len() <= budget {
            return Some(line);
        }
    }
    let line = format!("{HEAD}{}.", names.join(", "));
    if line.len() <= budget {
        return Some(line);
    }
    for keep in (0..names.len()).rev() {
        let more = names.len() - keep;
        let shown = names[..keep].join(", ");
        let line = match keep {
            0 => format!("{HEAD}and {more} more."),
            _ => format!("{HEAD}{shown}, and {more} more."),
        };
        if line.len() <= budget {
            return Some(line);
        }
    }
    None
}

/// A description cut to 80 characters at a word end, without its last
/// full stop.
fn summary(text: &str) -> String {
    let text = text.trim();
    let cut: String = if text.chars().count() <= SUMMARY_CHARS {
        text.to_owned()
    } else {
        let head: String = text.chars().take(SUMMARY_CHARS + 1).collect();
        match head.rfind(' ') {
            Some(at) => head[..at].to_owned(),
            None => head.chars().take(SUMMARY_CHARS).collect(),
        }
    };
    cut.trim_end_matches(['.', ',', ';', ':', ' ']).to_owned()
}
