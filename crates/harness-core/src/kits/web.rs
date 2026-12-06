// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits' specs, and the two names kept for computer
//! control (`docs/kits-web.md`). The tools live in harness-toolkit.

use super::{field, KitField, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::payload::ToolSpec;

const FETCH: &[Effect] = &[Effect::IngestsUntrustedContent, Effect::ActsOutward];
const READ: &[Effect] = &[Effect::IngestsUntrustedContent];

const URL: KitField = field(
    "url",
    "string",
    "The full address, starting with https://",
    true,
);
const PAGE: KitField = field("page", "string", "The page id, like p1", true);
const PART: KitField = field("part", "integer", "Which part to show, from 1", false);

const fn spec(
    kit: &'static str,
    name: &'static str,
    description: &'static str,
    fields: &'static [KitField],
    effects: &'static [Effect],
    core: bool,
) -> KitSpec {
    KitSpec {
        kit,
        name,
        description,
        fields,
        effects,
        concurrency: if matches!(kit.as_bytes(), b"web") {
            Concurrency::Parallel
        } else {
            Concurrency::Serial
        },
        scope: if matches!(name.as_bytes(), b"page_act") {
            ScopeKind::Site
        } else {
            ScopeKind::Web
        },
        core,
        since_revision: 1,
    }
}

/// The web kit: `read_url`, which needs no outside service, then
/// `web_search`, which is registered only when the host has a search
/// provider. Both run beside other calls.
pub const WEB_SPECS: &[KitSpec] = &[
    spec(
        "web",
        "read_url",
        "Read a web page as text, in parts. Scripts do not run. The header says how to get the next part.",
        &[URL, PART],
        FETCH,
        true,
    ),
    spec(
        "web",
        "web_search",
        "Search the web: up to five results, each with a title, an address and a short extract.",
        &[field("query", "string", "What to search for", true)],
        FETCH,
        true,
    ),
];

/// The browser kit: open, read and act are core; every tool runs alone.
/// `page_act` acts on the site its page is on; the others on the web.
pub const BROWSER_SPECS: &[KitSpec] = &[
    spec(
        "browser",
        "page_open",
        "Open a web page in a private browser. The result has a page id and the page as lines; [ref=e3] marks what page_act can use.",
        &[
            URL,
            field(
                "page",
                "string",
                "A page id to reuse, like p1; a new page when left out",
                false,
            ),
        ],
        FETCH,
        true,
    ),
    spec(
        "browser",
        "page_read",
        "Show an open page as it is now. find keeps only the lines that contain some text.",
        &[
            PAGE,
            field("find", "string", "Show only lines containing this", false),
            PART,
        ],
        READ,
        true,
    ),
    spec(
            "browser",
            "page_act",
            "Act on an open page: click, type, select, submit, back or scroll. Refs come from the page's latest text.",
            &[
                PAGE,
                field(
                    "ref",
                    "string",
                    "The element, like e3; not needed for back or scroll",
                    false,
                ),
                field(
                    "action",
                    "string",
                    "click, type, select, submit, back or scroll",
                    true,
                ),
                field(
                    "text",
                    "string",
                    "What to type or select; up or down for scroll",
                    false,
                ),
            ],
            FETCH,
            true,
    ),
    spec(
        "browser",
        "page_close",
        "Close an open page.",
        &[PAGE],
        &[],
        false,
    ),
];

/// The two names kept for computer control: reading a display and acting
/// on it, with the browser kit's read-then-act shape.
pub const SCREEN_NAMES: &[&str] = &["screen_read", "screen_act"];

/// The specs under [`SCREEN_NAMES`]. They exist so that nothing else takes
/// the names: of kind `cell`, in no kit a preset can be offered, and never
/// registered by the host. Their inputs and effects are placeholders until
/// the kit is specified.
pub fn screen_specs() -> Vec<ToolSpec> {
    SCREEN
        .iter()
        .map(|s| ToolSpec {
            kind: ToolKind::Cell,
            scope: Some(ScopeKind::Other("display".into())),
            ..s.tool_spec()
        })
        .collect()
}

const SCREEN: &[KitSpec] = &[
    spec(
        "computer",
        SCREEN_NAMES[0],
        "Show a Cell's display as lines; [ref=e3] marks what screen_act can use.",
        &[
            field("find", "string", "Show only lines containing this", false),
            PART,
        ],
        &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent],
        true,
    ),
    spec(
        "computer",
        SCREEN_NAMES[1],
        "Act on a Cell's display: click, type, select or scroll. Refs come from the display's latest text.",
        &[
            field("ref", "string", "The element, like e3", true),
            field("action", "string", "click, type, select or scroll", true),
            field("text", "string", "What to type or select", false),
        ],
        &[Effect::ActsOutward, Effect::ModifiesData],
        true,
    ),
];

/// The web kit's error codes.
pub mod web_errors {
    /// The address is private, loopback or link-local, or a redirect led
    /// to one.
    pub const BLOCKED_ADDRESS: &str = "web.blocked_address";
    /// The site's crawler rules do not allow the address, and the model
    /// chose it.
    pub const DISALLOWED: &str = "web.disallowed";
    /// Not a secure address.
    pub const INSECURE: &str = "web.insecure";
    /// The page is over the download limit.
    pub const TOO_LARGE: &str = "web.too_large";
    /// What is there is not text.
    pub const NOT_TEXT: &str = "web.not_text";
    /// The request failed, timed out, or redirected too often.
    pub const FAILED: &str = "web.failed";
}

/// The browser kit's error codes.
pub mod browser_errors {
    /// No open page has that id in this session.
    pub const UNKNOWN_PAGE: &str = "browser.unknown_page";
    /// The ref is not in the page's latest text.
    pub const STALE_REF: &str = "browser.stale_ref";
    /// Three pages are open already.
    pub const TOO_MANY: &str = "browser.too_many";
    /// The address is not secure, or is private, loopback or link-local.
    pub const BLOCKED_ADDRESS: &str = "browser.blocked_address";
    /// Typing into a password field.
    pub const SECRET_FIELD: &str = "browser.secret_field";
    /// The page did not load, or the element cannot take that action.
    pub const FAILED: &str = "browser.failed";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kits::kit_spec;
    use crate::offer::KITS;

    #[test]
    fn specs_are_flat_short_and_scoped() {
        let names = |specs: &[KitSpec]| specs.iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(WEB_SPECS), ["read_url", "web_search"]);
        assert_eq!(
            names(BROWSER_SPECS),
            ["page_open", "page_read", "page_act", "page_close"]
        );
        for s in WEB_SPECS.iter().chain(BROWSER_SPECS) {
            assert!(KITS.contains(&s.kit));
            assert!(s.fields.len() <= 4, "{}", s.name);
            assert!(s.description.chars().count() <= 140, "{}", s.name);
            for f in s.fields {
                assert!(["string", "integer", "boolean"].contains(&f.kind));
                assert!(f.description.chars().count() <= 80, "{}.{}", s.name, f.name);
            }
            assert_eq!(kit_spec(s.name).map(|k| k.name), Some(s.name));
            assert_eq!(s.tool_spec().kind, ToolKind::Engine);
        }
    }

    /// The web tools and the tools that open a page or act on one act
    /// outward and take in untrusted content; reading takes in untrusted
    /// content only; closing has no effect.
    #[test]
    fn effects_scopes_and_concurrency() {
        use Effect::{ActsOutward, IngestsUntrustedContent};
        for name in ["read_url", "web_search", "page_open", "page_act"] {
            let s = kit_spec(name).unwrap();
            assert!(s.effects.contains(&ActsOutward), "{name}");
            assert!(s.effects.contains(&IngestsUntrustedContent), "{name}");
        }
        assert_eq!(
            kit_spec("page_read").unwrap().effects,
            [IngestsUntrustedContent]
        );
        assert!(kit_spec("page_close").unwrap().effects.is_empty());
        for s in WEB_SPECS {
            assert_eq!(s.concurrency, Concurrency::Parallel);
            assert_eq!(s.scope, ScopeKind::Web);
        }
        for s in BROWSER_SPECS {
            assert_eq!(s.concurrency, Concurrency::Serial);
            let site = s.name == "page_act";
            assert_eq!(s.scope == ScopeKind::Site, site, "{}", s.name);
        }
    }

    #[test]
    fn the_screen_names_are_kept_and_never_a_kit_tool() {
        let specs = screen_specs();
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, SCREEN_NAMES);
        for s in &specs {
            assert_eq!(s.kind, ToolKind::Cell);
            assert!(kit_spec(&s.name).is_none());
        }
    }
}
