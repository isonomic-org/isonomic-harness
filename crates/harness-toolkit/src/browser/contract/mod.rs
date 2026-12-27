// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The surface contract: what every [`Surface`] must do. The scripted
//! fake passes it here; the engine's browser backends run the same
//! suite over local pages. A service gives the suite a [`Bench`] that
//! serves the suite's pages; the suite runs by rows and gives back what
//! it [`Ran`].

mod acts;
mod control;
mod dialogs;
mod events;
mod pages;
mod text;

pub use crate::suite::Ran;

use super::{Action, Doc, ScriptedSurface, Surface, Target, View, MAX_PAGES};
use crate::files::contract::wait;
use crate::suite::{run_rows, step, Row};
use crate::web::WebResult;
use harness_core::contract::{check_tally, Tally};
use harness_core::kits::browser_errors as code;
use harness_core::SessionId;
use std::sync::Arc;

/// What the suite needs beside the service: pages served, a clock to
/// move, and what the service did outside the pages.
pub trait Bench: Surface {
    /// Serve the pages [`pages`] lists at their addresses.
    fn serve_all(&self, pages: Vec<(&'static str, Doc)>);
    /// Serve one page.
    fn serve_doc(&self, url: &str, doc: Doc);
    /// The service's clock, in milliseconds.
    fn now(&self) -> u64;
    /// Move the clock on.
    fn advance(&self, ms: u64);
    /// From now on, calls that take time wait for [`advance`](Self::advance).
    fn hold_clock(&self);
    /// The hosts sub-resources were fetched from, in order.
    fn connections(&self) -> Vec<String>;
    /// The answers prompts were given, in order.
    fn answers(&self) -> Vec<String>;
    /// How many files the service wrote anywhere.
    fn files_written(&self) -> usize;
}

impl Bench for ScriptedSurface {
    fn serve_all(&self, pages: Vec<(&'static str, Doc)>) {
        for (url, doc) in pages {
            self.serve(url, doc);
        }
    }
    fn serve_doc(&self, url: &str, doc: Doc) {
        self.serve(url, doc);
    }
    fn now(&self) -> u64 {
        ScriptedSurface::now(self)
    }
    fn advance(&self, ms: u64) {
        ScriptedSurface::advance(self, ms);
    }
    fn hold_clock(&self) {
        ScriptedSurface::hold_clock(self);
    }
    fn connections(&self) -> Vec<String> {
        ScriptedSurface::connections(self)
    }
    fn answers(&self) -> Vec<String> {
        ScriptedSurface::answers(self)
    }
    fn files_written(&self) -> usize {
        0
    }
}

/// The start page.
pub const HOME: &str = "https://shop.example.org/";
/// A page on the same site, behind the home page's link and its form.
pub const RESULTS: &str = "https://shop.example.org/results";
/// A page on another site, behind a link.
pub const ELSEWHERE: &str = "https://pay.example.net/checkout";

/// The suite's pages: a home page with a link to another site, a search
/// field, a password field, a list, and a button that leads on; a
/// results page; and a page on another site.
pub fn pages() -> Vec<(&'static str, Doc)> {
    vec![
        (
            HOME,
            Doc::new("Shop")
                .heading("Shop")
                .text("Tea and teapots.")
                .link("Checkout", ELSEWHERE)
                .field("Search")
                .secret("Password")
                .select("Sort by", &["Price", "Name"])
                .button("Go", Some(RESULTS)),
        ),
        (
            RESULTS,
            Doc::new("Results")
                .heading("Results")
                .text("Green tea, 4.50")
                .link("Home", HOME),
        ),
        (
            ELSEWHERE,
            Doc::new("Checkout").heading("Pay").button("Pay now", None),
        ),
    ]
}

pub(crate) fn s(id: &str) -> SessionId {
    SessionId::from(id)
}

pub(crate) fn code_of<T: std::fmt::Debug>(r: WebResult<T>) -> &'static str {
    r.expect_err("the service must refuse this").code
}

/// The ref of the element whose line holds `name`, from a page's text.
pub fn ref_of(view: &View, name: &str) -> String {
    let line = view.text.lines().find(|l| l.contains(name));
    let line = line.unwrap_or_else(|| panic!("no line with {name} in:\n{}", view.text));
    let from = line.find("[ref=").expect("the element has a ref") + 5;
    let len = line[from..].find(']').expect("the ref is closed");
    line[from..from + len].to_owned()
}

pub(crate) fn target<B: Bench>(
    b: &B,
    session: &str,
    view: &View,
    name: &str,
    a: Action,
) -> WebResult<Target> {
    let r = ref_of(view, name);
    wait(b.target(&s(session), &view.page, Some(&r), a))
}

/// The canary row: the service under test opens what the bench serves.
pub const CANARY: &str = "surface_canary_opens_the_served_page";

/// The counted cases of [`tally`], in order.
const CASES: [&str; 11] = [
    "a_page_opens_with_an_id_its_title_address_and_site_and_text",
    "insecure_private_and_local_addresses_never_open_a_page_that",
    "another_session_sees_none_of_it_an_unknown_page_there",
    "typing_into_a_password_field_is_refused_before_and_at_the",
    "a_ref_that_is_not_on_the_page_is_stale_so_is_an_action_an",
    "typing_shows_in_the_page_s_text_on_the_same_site_with_the",
    "submitting_leads_on_a_new_address_fresh_refs_and_every",
    "back_returns_and_what_was_typed_there_is_gone_or_kept_as_the",
    "moving_to_another_site_changes_the_site_an_action_there_is",
    "at_most_three_pages_reusing_one_is_not_a_fourth_a_closed",
    "nothing_one_session_stored_is_readable_by_the_next_what_was",
];

/// The number of cases [`tally`] runs.
pub const CASES_RUN: usize = 11;

/// Every row of the surface suite, in order: the canary, the counted
/// cases, then the rows by file.
pub const SURFACE_ROWS: &[&str] = &[
    CANARY,
    CASES[0],
    CASES[1],
    CASES[2],
    CASES[3],
    CASES[4],
    CASES[5],
    CASES[6],
    CASES[7],
    CASES[8],
    CASES[9],
    CASES[10],
    "fourth_page_is_refused_and_reuse_is_not_a_fourth",
    "idle_page_is_closed_after_thirty_minutes",
    "page_opened_by_a_page_takes_a_slot_or_is_closed",
    "blocked_sub_resources_are_counted_in_the_head",
    "page_text_shows_values_options_states_and_no_secret",
    "page_text_stops_at_800_lines",
    "readable_text_comes_from_the_live_document",
    "console_keeps_the_last_fifty_messages",
    "type_replaces_the_field_content",
    "ambiguous_option_is_refused_with_both_labels",
    "wait_returns_when_the_text_appears",
    "wait_that_times_out_is_not_an_error",
    "target_in_a_foreign_frame_carries_the_frame_site",
    "confirm_is_held_and_blocks_other_actions",
    "alert_is_closed_and_reported",
    "prompt_without_text_sends_the_default",
    "typing_into_a_secret_field_is_refused",
    "reads_and_actions_are_refused_while_the_person_holds_the_browser",
    "takeover_during_a_call_voids_its_result",
    "stop_ends_a_running_page_call",
    "new_errors_are_counted_in_the_action_head",
    "page_started_download_is_cancelled_and_reported",
    "application_hand_off_is_refused",
];

fn canary<B: Bench>(b: &Arc<B>) -> Option<&'static str> {
    let url = "https://canary.example/";
    b.serve_doc(url, Doc::new("Canary 7f3a").text("canary"));
    let view = wait(b.open(&s("s1"), url, None)).expect("the canary page opens");
    assert_eq!(view.title, "Canary 7f3a");
    assert!(view.text.contains("canary"));
    None
}

/// Open `url` in a new page of session `s1`.
pub(crate) fn open<B: Bench>(b: &B, url: &str) -> View {
    wait(b.open(&s("s1"), url, None)).unwrap_or_else(|e| panic!("{url} opens: {e:?}"))
}

/// Act on the element named `name` of `view`, in session `s1`.
pub(crate) fn act<B: Bench>(
    b: &B,
    view: &View,
    name: &str,
    a: Action,
    text: &str,
) -> WebResult<super::Acted> {
    let at = target(b, "s1", view, name, a)?;
    wait(b.act(&at, a, text))
}

/// Run the suite; panics on the first broken rule, with its row's name
/// first. `make` builds a service with no page open. Gives what ran and
/// what was skipped; check it with [`Ran::assert_complete`].
pub fn run<B: Bench + 'static>(make: impl Fn() -> B) -> Ran {
    let mut ran = Ran::default();
    let first: Vec<Row<B>> = vec![(CANARY, canary::<B>)];
    run_rows(&mut ran, first, &make);
    let t = tally(&make);
    check_tally(&t, CASES_RUN, &[]).unwrap_or_else(|e| panic!("browser contract: {e}"));
    ran.rows.extend(CASES);
    let rows = pages::rows::<B>()
        .into_iter()
        .chain(text::rows::<B>())
        .chain(acts::rows::<B>())
        .chain(dialogs::rows::<B>())
        .chain(control::rows::<B>())
        .chain(events::rows::<B>());
    run_rows(&mut ran, rows.collect(), &make);
    ran
}

/// Every case of the suite, counted; panics on the first broken rule,
/// with its case's name first. Each case goes on from where the one
/// before it left the service. `make` builds a service with no page open.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let b = make();
    b.serve_all(pages());
    let (one, two) = (s("s1"), s("s2"));

    let home = step(&mut t, CASES[0], || {
        // A page opens with an id, its title, address and site, and text
        // whose elements to act on carry refs.
        let home = wait(b.open(&one, HOME, None)).expect("the home page opens");
        assert_eq!(home.title, "Shop");
        assert_eq!(home.address, HOME);
        assert_eq!(home.site, "example.org");
        assert!(home.text.contains("Tea and teapots."));
        for name in ["Checkout", "Search", "Password", "Sort by", "Go"] {
            assert!(ref_of(&home, name).starts_with('e'), "{name}");
        }
        assert_eq!(wait(b.read(&one, &home.page)).as_ref(), Ok(&home));
        assert_eq!(b.pages(&one).len(), 1);
        home
    });

    t.case(CASES[1], || {
        // Insecure, private and local addresses never open; a page that is
        // not there fails; none of them leaves a page behind.
        for url in [
            "ftp://shop.example.org/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://169.254.169.254/",
            "https://localhost/",
            "file:///etc/hosts",
        ] {
            assert_eq!(
                code_of(wait(b.open(&one, url, None))),
                code::BLOCKED_ADDRESS,
                "{url}"
            );
        }
        let missing = "https://shop.example.org/missing";
        assert_eq!(code_of(wait(b.open(&one, missing, None))), code::FAILED);
        assert_eq!(b.pages(&one).len(), 1);
    });

    t.case(CASES[2], || {
        // Another session sees none of it: an unknown page there.
        assert!(b.pages(&two).is_empty());
        assert_eq!(code_of(wait(b.read(&two, &home.page))), code::UNKNOWN_PAGE);
        let theirs = wait(b.target(&two, &home.page, None, Action::Scroll));
        assert_eq!(code_of(theirs), code::UNKNOWN_PAGE);
        assert_eq!(code_of(wait(b.close(&two, &home.page))), code::UNKNOWN_PAGE);
        assert_eq!(code_of(wait(b.read(&one, "p99"))), code::UNKNOWN_PAGE);
        assert_eq!(
            code_of(wait(b.open(&one, HOME, Some("p99")))),
            code::UNKNOWN_PAGE
        );
    });

    let field = step(&mut t, CASES[3], || {
        // Typing into a password field is refused, before and at the act.
        let secret = target(&b, "s1", &home, "Password", Action::Type);
        assert_eq!(code_of(secret), code::SECRET_FIELD);
        let field = target(&b, "s1", &home, "Search", Action::Type).expect("a text field");
        let forged = Target {
            element: Some(ref_of(&home, "Password")),
            ..field.clone()
        };
        let typed = wait(b.act(&forged, Action::Type, "hunter2"));
        assert_eq!(code_of(typed), code::SECRET_FIELD);
        let after = wait(b.read(&one, &home.page)).expect("still open");
        assert!(!after.text.contains("hunter2"));
        field
    });

    t.case(CASES[4], || {
        // A ref that is not on the page is stale; so is an action an element
        // cannot take refused.
        let none = wait(b.target(&one, &home.page, Some("e9999"), Action::Click));
        assert_eq!(code_of(none), code::STALE_REF);
        assert_eq!(
            code_of(target(&b, "s1", &home, "Checkout", Action::Type)),
            code::FAILED
        );
    });

    t.case(CASES[5], || {
        // Typing shows in the page's text, on the same site, with the page's
        // target naming the site and the element.
        assert_eq!(field.site, "example.org");
        assert!(field.label.contains("Search"));
        let acted = wait(b.act(&field, Action::Type, "green tea")).expect("typed");
        assert!(acted.view.text.contains("green tea"));
        assert_eq!(acted.view.address, HOME);
        assert!(!acted.changed.is_empty());
    });

    t.case(CASES[6], || {
        // Submitting leads on: a new address, fresh refs, and every earlier
        // ref and target stale.
        let now = wait(b.read(&one, &home.page)).expect("read");
        let go = target(&b, "s1", &now, "Search", Action::Submit).expect("a form");
        let old_link = target(&b, "s1", &now, "Checkout", Action::Click).expect("a link");
        let old_ref = ref_of(&now, "Checkout");
        let results = wait(b.act(&go, Action::Submit, ""))
            .expect("submitted")
            .view;
        assert_eq!(results.address, RESULTS);
        assert_eq!(results.page, home.page);
        assert!(results.text.contains("Green tea"));
        assert_eq!(
            code_of(wait(b.act(&old_link, Action::Click, ""))),
            code::STALE_REF
        );
        let stale = wait(b.target(&one, &home.page, Some(&old_ref), Action::Click));
        assert_eq!(code_of(stale), code::STALE_REF);
        assert_eq!(
            wait(b.read(&one, &home.page)).map(|v| v.address).as_deref(),
            Ok(RESULTS)
        );
    });

    let home_again = step(&mut t, CASES[7], || {
        // Back returns, and what was typed there is gone or kept as the
        // browser keeps it; the address is the earlier one.
        let back = wait(b.target(&one, &home.page, None, Action::Back)).expect("back needs no ref");
        let home_again = wait(b.act(&back, Action::Back, ""))
            .expect("went back")
            .view;
        assert_eq!(home_again.address, HOME);
        home_again
    });

    t.case(CASES[8], || {
        // Moving to another site changes the site an action there is on.
        let link = target(&b, "s1", &home_again, "Checkout", Action::Click).expect("a link");
        assert_eq!(link.site, "example.org");
        let away = wait(b.act(&link, Action::Click, "")).expect("clicked").view;
        assert_eq!(away.address, ELSEWHERE);
        assert_eq!(away.site, "example.net");
        let pay = target(&b, "s1", &away, "Pay now", Action::Click).expect("a button");
        assert_eq!(pay.site, "example.net");
        // A target resolved on one site never acts on another.
        let moved = Target {
            site: "example.org".into(),
            ..pay.clone()
        };
        assert_eq!(
            code_of(wait(b.act(&moved, Action::Click, ""))),
            code::STALE_REF
        );
    });

    let fresh = step(&mut t, CASES[9], || {
        // At most three pages; reusing one is not a fourth; a closed page is
        // gone, makes room, and its id is not given again.
        let mut ids = vec![home.page.clone()];
        for _ in 1..MAX_PAGES {
            ids.push(wait(b.open(&one, RESULTS, None)).expect("room").page);
        }
        assert_eq!(code_of(wait(b.open(&one, HOME, None))), code::TOO_MANY);
        let reused = wait(b.open(&one, HOME, Some(&ids[1]))).expect("reuse is not a new page");
        assert_eq!(
            (reused.page.as_str(), reused.address.as_str()),
            (ids[1].as_str(), HOME)
        );
        assert_eq!(b.pages(&one).len(), MAX_PAGES);
        wait(b.close(&one, &ids[1])).expect("closed");
        assert_eq!(code_of(wait(b.read(&one, &ids[1]))), code::UNKNOWN_PAGE);
        assert_eq!(code_of(wait(b.close(&one, &ids[1]))), code::UNKNOWN_PAGE);
        let fresh = wait(b.open(&one, HOME, None)).expect("room again");
        assert!(!ids.contains(&fresh.page));
        let listed: Vec<String> = b.pages(&one).into_iter().map(|p| p.page).collect();
        assert_eq!(listed, [ids[0].clone(), ids[2].clone(), fresh.page.clone()]);
        // The limit is each session's own.
        wait(b.open(&two, HOME, None)).expect("another session has its own pages");
        fresh
    });

    t.case(CASES[10], || {
        // Nothing one session stored is readable by the next: what was typed
        // in one is not on the other's page, and a forgotten session's pages
        // and profile are gone while the other's stay.
        let mine = wait(b.read(&one, &fresh.page)).expect("read");
        let typed = target(&b, "s1", &mine, "Search", Action::Type).expect("a field");
        wait(b.act(&typed, Action::Type, "only mine")).expect("typed");
        let theirs = b.pages(&two);
        let theirs = wait(b.read(&two, &theirs[0].page)).expect("read");
        assert!(!theirs.text.contains("only mine"));
        wait(b.forget(std::slice::from_ref(&one)));
        assert!(b.pages(&one).is_empty());
        assert_eq!(code_of(wait(b.read(&one, &fresh.page))), code::UNKNOWN_PAGE);
        assert_eq!(
            code_of(wait(b.act(&typed, Action::Type, "x"))),
            code::UNKNOWN_PAGE
        );
        assert_eq!(b.pages(&two).len(), 1);
        let again = wait(b.open(&one, HOME, None)).expect("a new profile");
        assert!(!again.text.contains("only mine"));
    });
    t
}
