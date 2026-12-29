// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress rows on readable text and the script hint.

use super::{read_any, Bench};
use crate::suite::Row;
use std::sync::Arc;

fn text_of<B: Bench>(web: &B, url: &str, html: &str) -> crate::web::Page {
    web.serve_html(url, html);
    read_any(web, url).expect("a page")
}

// T-WEB-06-1
fn hidden<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let html = concat!(
        "<h1>T</h1><p>Seen</p><p hidden>H1</p><p style=\"display: none\">H2</p>",
        "<div aria-hidden=\"true\">H3</div><template>H4</template>",
        "<p style=\"VISIBILITY:Hidden\">H5</p><input type=\"hidden\" value=\"H6\">"
    );
    let page = text_of(&**web, "https://h.example/", html);
    assert_eq!(page.text.trim_end(), "# T\n\nSeen");
    for h in ["H1", "H2", "H3", "H4", "H5", "H6"] {
        assert!(!page.text.contains(h), "{h} in {:?}", page.text);
    }
    None
}

fn marked<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let html = concat!(
        "<html><head><title>Forms</title></head><body>",
        "<h2>Two</h2><ul><li>One item</li></ul>",
        "<p>See <a href=\"/docs/a\">the docs</a>.</p>",
        "<table><tr><td>a</td><td>b</td></tr></table>",
        "<pre>let x = 1;</pre><img src=\"p.png\" alt=\"A cat\"><img src=\"q.png\">",
        "</body></html>"
    );
    let page = text_of(&**web, "https://m.example/page", html);
    assert_eq!(page.title, "Forms");
    for want in [
        "## Two",
        "- One item",
        "[the docs](https://m.example/docs/a)",
        "a | b",
        "```\nlet x = 1;\n```",
        "[image: A cat]",
    ] {
        assert!(page.text.contains(want), "{want:?} not in {:?}", page.text);
    }
    assert_eq!(page.text.matches("[image:").count(), 1);
    None
}

fn main_first<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let html = "<nav>Menu</nav><main><p>Body text</p></main><footer>Foot</footer>";
    let page = text_of(&**web, "https://main.example/", html);
    assert_eq!(page.text.trim_end(), "Body text");
    let html = "<nav>Menu</nav><div role=\"banner\">Top</div><p>Plain</p><aside>Side</aside>";
    let page = text_of(&**web, "https://nomain.example/", html);
    assert_eq!(page.text.trim_end(), "Plain");
    None
}

// T-WEB-11-1
fn script_shell<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let html =
        "<html><body><div id=\"root\">Loading</div><script src=\"/app.js\"></script></body></html>";
    let page = text_of(&**web, "https://shell.example/", html);
    assert!(page.needs_scripts);
    assert_eq!(page.text.trim_end(), "Loading");
    None
}

fn long_article<B: Bench>(web: &Arc<B>) -> Option<&'static str> {
    let words = "Plenty of words to read here. ".repeat(80);
    let script = format!("<script>{}</script>", "x".repeat(40_000));
    let html = format!("<div id=\"app\"><article><p>{words}</p></article></div>{script}<script src=\"/a.js\"></script>");
    let page = text_of(&**web, "https://long.example/", &html);
    assert!(!page.needs_scripts);
    None
}

/// The rows, in suite order.
pub(super) fn rows<B: Bench>() -> Vec<Row<B>> {
    vec![
        ("hidden_elements_are_not_in_readable_text", hidden::<B>),
        ("marked_text_forms", marked::<B>),
        ("main_content_is_preferred", main_first::<B>),
        ("script_shell_sets_needs_scripts", script_shell::<B>),
        ("a_long_article_does_not_need_scripts", long_article::<B>),
    ]
}
