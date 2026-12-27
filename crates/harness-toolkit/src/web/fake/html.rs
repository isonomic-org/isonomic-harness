// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake's small HTML reader, a documented subset: start and end tags
//! with quoted or bare attributes, text, comments, the entities `&amp;
//! &lt; &gt; &quot; &#39; &nbsp;` and decimal `&#N;`, void elements, and
//! an unclosed element ending where its parent ends. No scripts, no style
//! sheets. It applies the readable-text rules 6.1 to 6.6 of
//! `docs/kits-web.md` and measures the signals of rule 11.1; markup
//! outside the subset is read as text.

use crate::web::text::{needs_scripts, Signals, UNSAFE_MARKUP};
use crate::web::MAX_TEXT;

/// The deepest nesting converted.
const MAX_NESTING: usize = 512;

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];
const RAW: &[&str] = &["script", "style", "textarea", "title"];
const DROPPED: &[&str] = &[
    "script", "style", "noscript", "template", "iframe", "object", "embed", "head",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "header",
    "hr",
    "html",
    "main",
    "nav",
    "p",
    "section",
    "summary",
    "tbody",
    "thead",
    "tfoot",
];
const ROOT_IDS: &[&str] = &["root", "app", "__next", "__nuxt", "svelte"];

#[derive(Debug, Default)]
struct El {
    tag: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Kid>,
}

#[derive(Debug)]
enum Kid {
    El(El),
    Text(String),
}

impl El {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn els(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|k| match k {
            Kid::El(e) => Some(e),
            Kid::Text(_) => None,
        })
    }

    /// Every text below, as written.
    fn raw(&self, out: &mut String) {
        for k in &self.kids {
            match k {
                Kid::Text(t) => out.push_str(t),
                Kid::El(e) => e.raw(out),
            }
        }
    }

    fn find(&self, want: &dyn Fn(&El) -> bool) -> Option<&El> {
        if want(self) {
            return Some(self);
        }
        self.els().find_map(|e| e.find(want))
    }

    /// Hidden by attribute or inline style, or never shown (rule 6.2).
    fn hidden(&self) -> bool {
        let style: String = self
            .attr("style")
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        DROPPED.contains(&self.tag.as_str())
            || self.attr("hidden").is_some()
            || self
                .attr("aria-hidden")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            || (self.tag == "input"
                && self
                    .attr("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("hidden")))
            || style.contains("display:none")
            || style.contains("visibility:hidden")
            || style.contains("visibility:collapse")
    }

    /// Left out of the body when there is no main content (rule 6.4).
    fn chrome(&self) -> bool {
        let role = self.attr("role").unwrap_or("").to_ascii_lowercase();
        ["nav", "aside", "footer"].contains(&self.tag.as_str())
            || ["navigation", "banner", "contentinfo", "dialog"].contains(&role.as_str())
    }
}

fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[..rest.len().min(12)].find(';');
        let named = end.map(|e| (&rest[1..e], e));
        let decoded = named.and_then(|(name, e)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "#39" => '\'',
                "nbsp" => ' ',
                n => char::from_u32(n.strip_prefix('#')?.parse().ok()?)?,
            };
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A start tag's name and attributes, from the text between `<` and `>`.
fn start_tag(inner: &str) -> (String, Vec<(String, String)>) {
    let inner = inner.trim_end_matches('/');
    let name_end = inner
        .find(|c: char| c.is_whitespace())
        .unwrap_or(inner.len());
    let name = inner[..name_end].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut rest = inner[name_end..].trim_start();
    while !rest.is_empty() {
        let n_end = rest
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(rest.len());
        let attr = rest[..n_end].to_ascii_lowercase();
        rest = rest[n_end..].trim_start();
        let mut value = String::new();
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            let (v, after) = match r.chars().next() {
                Some(q @ ('"' | '\'')) => match r[1..].find(q) {
                    Some(e) => (&r[1..1 + e], &r[2 + e..]),
                    None => (&r[1..], ""),
                },
                _ => {
                    let e = r.find(char::is_whitespace).unwrap_or(r.len());
                    (&r[..e], &r[e..])
                }
            };
            value = entities(v);
            rest = after.trim_start();
        }
        if !attr.is_empty() {
            attrs.push((attr, value));
        }
    }
    (name, attrs)
}

/// The tree of `html`, or `None` when it nests past [`MAX_NESTING`].
fn tree(html: &str) -> Option<El> {
    let mut stack = vec![El::default()];
    let mut rest = html;
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            push_text(&mut stack, rest);
            break;
        };
        push_text(&mut stack, &rest[..i]);
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        let Some(close) = rest.find('>') else {
            push_text(&mut stack, rest);
            break;
        };
        let inner = &rest[1..close];
        rest = &rest[close + 1..];
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(at) = stack.iter().rposition(|e| e.tag == name) {
                while stack.len() > at.max(1) {
                    close_top(&mut stack);
                }
            }
            continue;
        }
        let ok = inner.starts_with(|c: char| c.is_ascii_alphabetic());
        if !ok {
            if !inner.starts_with('!') && !inner.starts_with('?') {
                push_text(&mut stack, &format!("<{inner}>"));
            }
            continue;
        }
        let (tag, attrs) = start_tag(inner);
        let el = El {
            tag: tag.clone(),
            attrs,
            kids: Vec::new(),
        };
        if VOID.contains(&tag.as_str()) || inner.ends_with('/') {
            if let Some(top) = stack.last_mut() {
                top.kids.push(Kid::El(el));
            }
            continue;
        }
        stack.push(el);
        if stack.len() > MAX_NESTING + 1 {
            return None;
        }
        if RAW.contains(&tag.as_str()) {
            let end = format!("</{tag}");
            let lower = rest.to_ascii_lowercase();
            let e = lower.find(&end).unwrap_or(rest.len());
            let text = &rest[..e];
            let text = match tag.as_str() {
                "script" | "style" => text.to_owned(),
                _ => entities(text),
            };
            if let Some(top) = stack.last_mut() {
                top.kids.push(Kid::Text(text));
            }
            rest = rest[e..].find('>').map_or("", |g| &rest[e + g + 1..]);
            close_top(&mut stack);
        }
    }
    while stack.len() > 1 {
        close_top(&mut stack);
    }
    stack.pop()
}

fn push_text(stack: &mut [El], text: &str) {
    if let (Some(top), false) = (stack.last_mut(), text.is_empty()) {
        top.kids.push(Kid::Text(entities(text)));
    }
}

fn close_top(stack: &mut Vec<El>) {
    if let Some(el) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.kids.push(Kid::El(el));
        }
    }
}

/// `href` made absolute against `base`.
fn absolute(base: &str, href: &str) -> String {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") || lower.contains(':') {
        return href.to_owned();
    }
    let origin_end = base
        .find("://")
        .map(|s| s + 3)
        .and_then(|s| base[s..].find('/').map(|e| s + e))
        .unwrap_or(base.len());
    let origin = &base[..origin_end];
    if let Some(rest) = href.strip_prefix("//") {
        return format!("https://{rest}");
    }
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    let page = base.split(['?', '#']).next().unwrap_or(base);
    if href.starts_with('#') || href.starts_with('?') {
        return format!("{page}{href}");
    }
    let dir = page
        .rfind('/')
        .filter(|i| *i >= origin_end)
        .map_or(origin.to_owned() + "/", |i| page[..=i].to_owned());
    format!("{dir}{href}")
}

/// Source line breaks are white space; only `br` breaks a line.
fn spaced(t: &str) -> String {
    t.replace(['\n', '\r', '\t'], " ")
}

/// Text in marked form, rules 6.1 and 6.6.
struct Writer<'a> {
    base: &'a str,
    blocks: Vec<String>,
    line: String,
}

impl Writer<'_> {
    fn flush(&mut self) {
        let text: Vec<String> = self
            .line
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect();
        if !text.is_empty() {
            self.blocks.push(text.join("\n"));
        }
        self.line.clear();
    }

    fn inline_of(&self, el: &El) -> String {
        let mut w = Writer {
            base: self.base,
            blocks: Vec::new(),
            line: String::new(),
        };
        w.inline(el);
        w.line.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn inline(&mut self, el: &El) {
        for k in &el.kids {
            match k {
                Kid::Text(t) => self.line.push_str(&spaced(t)),
                Kid::El(e) if e.hidden() => {}
                Kid::El(e) => self.inline_el(e),
            }
        }
    }

    fn inline_el(&mut self, e: &El) {
        match e.tag.as_str() {
            "br" => self.line.push('\n'),
            "img" => match e.attr("alt").map(str::trim) {
                Some(alt) if !alt.is_empty() => self.line.push_str(&format!("[image: {alt}]")),
                _ => {}
            },
            "a" => {
                let text = self.inline_of(e);
                match e.attr("href") {
                    Some(h) if !h.trim().is_empty() => {
                        let to = absolute(self.base, h.trim());
                        self.line.push_str(&format!("[{text}]({to})"));
                    }
                    _ => self.line.push_str(&text),
                }
            }
            _ => self.inline(e),
        }
    }

    fn list(&self, el: &El, depth: usize, out: &mut Vec<String>) {
        for li in el.els().filter(|e| !e.hidden()) {
            if li.tag != "li" {
                continue;
            }
            let own = El {
                tag: "li".into(),
                attrs: Vec::new(),
                kids: Vec::new(),
            };
            let mut flat = own;
            for k in &li.kids {
                if let Kid::El(n) = k {
                    if n.tag == "ul" || n.tag == "ol" {
                        continue;
                    }
                }
                flat.kids.push(match k {
                    Kid::Text(t) => Kid::Text(t.clone()),
                    Kid::El(n) => Kid::El(copy(n)),
                });
            }
            out.push(format!("{}- {}", "  ".repeat(depth), self.inline_of(&flat)));
            for n in li
                .els()
                .filter(|n| (n.tag == "ul" || n.tag == "ol") && !n.hidden())
            {
                self.list(n, depth + 1, out);
            }
        }
    }

    fn rows(&self, el: &El, out: &mut Vec<String>) {
        for e in el.els().filter(|e| !e.hidden()) {
            match e.tag.as_str() {
                "tr" => {
                    let cells: Vec<String> = e
                        .els()
                        .filter(|c| (c.tag == "td" || c.tag == "th") && !c.hidden())
                        .map(|c| self.inline_of(c))
                        .collect();
                    out.push(cells.join(" | "));
                }
                _ => self.rows(e, out),
            }
        }
    }

    fn block(&mut self, el: &El) {
        for k in &el.kids {
            let e = match k {
                Kid::Text(t) => {
                    self.line.push_str(&spaced(t));
                    continue;
                }
                Kid::El(e) if e.hidden() => continue,
                Kid::El(e) => e,
            };
            let tag = e.tag.as_str();
            let heading = tag.len() == 2
                && tag.starts_with('h')
                && (b'1'..=b'6').contains(&tag.as_bytes()[1]);
            if heading {
                self.flush();
                let n = usize::from(tag.as_bytes()[1] - b'0');
                self.blocks
                    .push(format!("{} {}", "#".repeat(n), self.inline_of(e)));
            } else if tag == "ul" || tag == "ol" {
                self.flush();
                let mut lines = Vec::new();
                self.list(e, 0, &mut lines);
                if !lines.is_empty() {
                    self.blocks.push(lines.join("\n"));
                }
            } else if tag == "table" {
                self.flush();
                let mut lines = Vec::new();
                self.rows(e, &mut lines);
                self.blocks.push(lines.join("\n"));
            } else if tag == "pre" {
                self.flush();
                let mut raw = String::new();
                e.raw(&mut raw);
                self.blocks
                    .push(format!("```\n{}\n```", raw.trim_matches('\n')));
            } else if BLOCKS.contains(&tag) || tag == "li" {
                self.flush();
                self.block(e);
                self.flush();
            } else {
                self.inline_el(e);
            }
        }
    }
}

fn copy(e: &El) -> El {
    El {
        tag: e.tag.clone(),
        attrs: e.attrs.clone(),
        kids: e
            .kids
            .iter()
            .map(|k| match k {
                Kid::Text(t) => Kid::Text(t.clone()),
                Kid::El(n) => Kid::El(copy(n)),
            })
            .collect(),
    }
}

/// What the reader makes of a document.
pub(crate) struct Read {
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) cut: bool,
    pub(crate) needs_scripts: bool,
}

fn measure(el: &El, s: &mut Signals) {
    match el.tag.as_str() {
        "script" => {
            let mut raw = String::new();
            el.raw(&mut raw);
            s.script_bytes += raw.len();
            s.external_script |= el.attr("src").is_some();
        }
        "noscript" => {
            let mut raw = String::new();
            el.raw(&mut raw);
            let t = raw.to_ascii_lowercase();
            s.noscript_warning |=
                (t.contains("enable") || t.contains("require")) && t.contains("script");
        }
        _ => {}
    }
    if el.attr("id").is_some_and(|id| ROOT_IDS.contains(&id)) {
        let mut raw = String::new();
        el.raw(&mut raw);
        s.empty_root |= raw.trim().len() < 80;
    }
    el.els().for_each(|e| measure(e, s));
}

/// Read `html` served at `base`.
pub(crate) fn read(html: &str, base: &str) -> Read {
    let Some(doc) = tree(html) else {
        return Read {
            title: String::new(),
            text: UNSAFE_MARKUP.to_owned(),
            cut: false,
            needs_scripts: false,
        };
    };
    let mut title = String::new();
    if let Some(t) = doc.find(&|e| e.tag == "title") {
        t.raw(&mut title);
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = harness_tools::parts::clip(&title, 120);
    let main = doc.find(&|e| e.tag == "main" || e.tag == "article");
    let mut w = Writer {
        base,
        blocks: Vec::new(),
        line: String::new(),
    };
    match main {
        Some(m) => w.block(&El {
            tag: "div".into(),
            attrs: Vec::new(),
            kids: vec![Kid::El(copy(m))],
        }),
        None => {
            let body = doc.find(&|e| e.tag == "body").unwrap_or(&doc);
            w.block(&strip_chrome(body));
        }
    }
    w.flush();
    let mut text = w.blocks.join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let mut cut = false;
    if text.len() > MAX_TEXT {
        let at = text[..MAX_TEXT].rfind('\n').map_or(0, |i| i + 1);
        text.truncate(at);
        cut = true;
    }
    let mut s = Signals {
        text_bytes: text.trim().len(),
        ..Signals::default()
    };
    measure(&doc, &mut s);
    Read {
        title,
        text,
        cut,
        needs_scripts: needs_scripts(s),
    }
}

fn strip_chrome(el: &El) -> El {
    El {
        tag: el.tag.clone(),
        attrs: el.attrs.clone(),
        kids: el
            .kids
            .iter()
            .filter_map(|k| match k {
                Kid::Text(t) => Some(Kid::Text(t.clone())),
                Kid::El(e) if e.chrome() => None,
                Kid::El(e) => Some(Kid::El(strip_chrome(e))),
            })
            .collect(),
    }
}
