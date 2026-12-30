// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files suite, counted: each row is one case of a [`Tally`], named
//! by its function, so a failure names its row and a service that skips
//! rows is caught by [`harness_core::contract::check_tally`].

use super::*;
use harness_core::contract::Tally;

/// The number of cases [`tally`] runs.
pub const CASES: usize = 16;

/// The number of cases [`tally_reads`] runs.
pub const READ_CASES: usize = 6;

/// Run `$row(args)` as the case named after `$row`.
macro_rules! row {
    ($t:ident, $m:ident :: $row:ident ( $($arg:expr),* )) => {
        $t.case(stringify!($row), || $m::$row($($arg),*))
    };
    ($t:ident, $row:ident ( $($arg:expr),* )) => {
        $t.case(stringify!($row), || $row($($arg),*))
    };
}

/// Every row of the whole suite over fresh benches from `make`, counted.
/// Panics on the first failure, with the row's name first.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let make = &make;
    row!(
        t,
        links_are_per_app_and_checked_at_every_call(make, Rows::All)
    );
    row!(t, read_only_is_checked_when_the_call_runs(make));
    row!(t, links_on_disk_never_lead_out(make, Rows::All));
    row!(t, protected_places_are_never_changed(make));
    row!(t, writes_are_whole_and_reads_are_text(make, Rows::All));
    row!(t, moves_never_replace(make));
    row!(t, search_finds_names_and_text(make));
    row!(t, changes::every_change_can_be_undone(make));
    row!(t, changes::a_write_that_expects_what_was_read(make));
    row!(t, changes::changes_are_kept_per_session(make));
    row!(
        t,
        changes::forgetting_a_session_drops_what_was_kept_for_its_undo(make)
    );
    row!(
        t,
        changes::an_undo_waits_for_a_later_change_on_its_places(make)
    );
    row!(
        t,
        conflict::an_undo_never_replaces_a_change_made_another_way(make)
    );
    row!(t, version_control_is_closed_through_a_link(make));
    row!(t, listing::changes_are_listed_newest_first(make));
    row!(
        t,
        notes::instruction_file_linked_out_of_folder_is_refused(make)
    );
    t
}

/// Every row a service that only reads must pass, counted, as
/// [`run_reads`] runs them.
pub fn tally_reads<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let make = &make;
    row!(
        t,
        links_are_per_app_and_checked_at_every_call(make, Rows::Reads)
    );
    t.case("a_file_in_a_linked_folder_is_read", || {
        let b = arranged(make);
        let old = at("chat", "f2", "Archive", "old.md");
        assert_eq!(wait(b.read(&old, 1 << 20)).as_deref(), Ok("old\n"));
    });
    row!(t, links_on_disk_never_lead_out(make, Rows::Reads));
    row!(t, writes_are_whole_and_reads_are_text(make, Rows::Reads));
    row!(t, search_finds_names_and_text(make));
    row!(t, version_control_is_closed_through_a_link(make));
    t
}
