// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits' specs, and the two names kept for computer
//! control (`docs/kits-web.md`). The tools live in harness-toolkit.

use super::{field, KitField, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::payload::ToolSpec;

const FETCH: &[Effect] = &[Effect::IngestsUntrustedContent, Effect::ActsOutward];
const READ: &[Effect] = &[Effect::IngestsUntrustedContent];
const SAVE: &[Effect] = &[
    Effect::ActsOutward,
    Effect::IngestsUntrustedContent,
    Effect::ModifiesData,
];

const URL: KitField = field("url", "string", "Full address, starting https://", true);
const PAGE: KitField = field("page", "string", "Page id, like p1", true);
const PART: KitField = field("part", "integer", "Part to show, from 1", false);
const FIND: KitField = field("find", "string", "Only lines containing this", false);

/// A spec of these kits, with its scope kind and how it runs beside
/// other calls.
#[allow(clippy::too_many_arguments)]
const fn spec(
    kit: &'static str,
    name: &'static str,
    description: &'static str,
    fields: &'static [KitField],
    effects: &'static [Effect],
    scope: ScopeKind,
    concurrency: Concurrency,
    core: bool,
    since_revision: u32,
) -> KitSpec {
    KitSpec {
        kit,
        name,
        description,
        fields,
        effects,
        concurrency,
        scope,
        core,
        since_revision,
    }
}

/// The web kit: `read_url`, which needs no outside service; `web_search`,
/// registered only when the host has a search provider; and `save_url`,
/// registered only when the service saves files and the host has a file
/// service. Reading and searching run beside other calls; saving runs
/// alone and acts on the folder the file goes to.
pub const WEB_SPECS: &[KitSpec] = &[
    spec(
        "web",
        "read_url",
        "Read a web page as text, in parts. No scripts run.",
        &[URL, PART, FIND],
        FETCH,
        ScopeKind::Web,
        Concurrency::Parallel,
        true,
        1,
    ),
    spec(
        "web",
        "web_search",
        "Search the web: up to five results with title, address and extract.",
        &[
            field("query", "string", "Words to search for", true),
            field("recent", "string", "day, week, month or year", false),
        ],
        FETCH,
        ScopeKind::Web,
        Concurrency::Parallel,
        true,
        1,
    ),
    spec(
        "web",
        "save_url",
        "Save the file at a web address into a linked folder.",
        &[
            URL,
            field("path", "string", "New file path in a linked folder", true),
        ],
        SAVE,
        ScopeKind::Folder,
        Concurrency::Serial,
        false,
        2,
    ),
];

/// The browser kit: open, read and act are core; every tool runs alone.
/// `page_act` acts on the site of the frame its element is in; the others
/// on the web.
pub const BROWSER_SPECS: &[KitSpec] = &[
    spec(
        "browser",
        "page_open",
        "Open a web page in a browser. Lines with [ref=e3] can be acted on.",
        &[
            URL,
            field("page", "string", "Page id to reuse, like p1", false),
        ],
        FETCH,
        ScopeKind::Web,
        Concurrency::Serial,
        true,
        1,
    ),
    spec(
        "browser",
        "page_read",
        "Show an open page as it is now.",
        &[
            PAGE,
            field("show", "string", "page, controls, text or console", false),
            FIND,
            PART,
        ],
        READ,
        ScopeKind::Web,
        Concurrency::Serial,
        true,
        1,
    ),
    spec(
        "browser",
        "page_act",
        "Act on a page by ref: click, type, select, submit, press, hover, scroll, back, wait, accept, dismiss.",
        &[
            PAGE,
            field("ref", "string", "Like e3", false),
            field("action", "string", "One named above", true),
            field("text", "string", "Text, option or key", false),
        ],
        FETCH,
        ScopeKind::Site,
        Concurrency::Serial,
        true,
        1,
    ),
    spec(
        "browser",
        "page_close",
        "Close an open page.",
        &[PAGE],
        &[],
        ScopeKind::Web,
        Concurrency::Serial,
        false,
        1,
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
        ScopeKind::Web,
        Concurrency::Serial,
        true,
        1,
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
        ScopeKind::Web,
        Concurrency::Serial,
        true,
        1,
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
    /// The app's or the person's site list refuses the host.
    pub const SITE_BLOCKED: &str = "web.site_blocked";
    /// Ten requests went to the host in the last minute.
    pub const RATE_LIMITED: &str = "web.rate_limited";
    /// An approved call was redirected to another site.
    pub const REDIRECTED: &str = "web.redirected";
    /// The address or the query carries what looks like a key or token.
    pub const SECRET_IN_ADDRESS: &str = "web.secret_in_address";
    /// Every code of this module.
    pub const ALL: &[&str] = &[
        BLOCKED_ADDRESS,
        DISALLOWED,
        INSECURE,
        TOO_LARGE,
        NOT_TEXT,
        FAILED,
        SITE_BLOCKED,
        RATE_LIMITED,
        REDIRECTED,
        SECRET_IN_ADDRESS,
    ];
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
    /// The app's or the person's site list refuses the host.
    pub const SITE_BLOCKED: &str = "browser.site_blocked";
    /// A dialog is waiting on the page and the action does not answer it.
    pub const DIALOG_OPEN: &str = "browser.dialog_open";
    /// The person is using the browser.
    pub const PERSON_CONTROL: &str = "browser.person_control";
    /// Every code of this module.
    pub const ALL: &[&str] = &[
        UNKNOWN_PAGE,
        STALE_REF,
        TOO_MANY,
        BLOCKED_ADDRESS,
        SECRET_FIELD,
        FAILED,
        SITE_BLOCKED,
        DIALOG_OPEN,
        PERSON_CONTROL,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kits::kit_spec;
    use crate::offer::KITS;

    #[test]
    fn specs_are_flat_short_and_scoped() {
        let names = |specs: &[KitSpec]| specs.iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(WEB_SPECS), ["read_url", "web_search", "save_url"]);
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
                assert!(f.description.chars().count() <= 40, "{}.{}", s.name, f.name);
            }
            let spec = s.tool_spec();
            assert!(crate::offer::bytes::spec_bytes(&spec) <= 400, "{}", s.name);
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
        for name in [
            "read_url",
            "web_search",
            "save_url",
            "page_open",
            "page_act",
        ] {
            let s = kit_spec(name).unwrap();
            assert!(s.effects.contains(&ActsOutward), "{name}");
            assert!(s.effects.contains(&IngestsUntrustedContent), "{name}");
        }
        assert_eq!(
            kit_spec("page_read").unwrap().effects,
            [IngestsUntrustedContent]
        );
        assert!(kit_spec("page_close").unwrap().effects.is_empty());
        for s in &WEB_SPECS[..2] {
            assert_eq!(s.concurrency, Concurrency::Parallel);
            assert_eq!(s.scope, ScopeKind::Web);
        }
        // Saving acts on the folder the file goes to, alone, and changes
        // data besides fetching.
        let save = kit_spec("save_url").unwrap();
        assert_eq!(save.scope, ScopeKind::Folder);
        assert_eq!(save.concurrency, Concurrency::Serial);
        assert_eq!(save.effects.len(), 3);
        assert!(save.effects.contains(&Effect::ModifiesData));
        assert!(!save.core);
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
