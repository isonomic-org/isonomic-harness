// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tap on other apps' sound covers (rules AUD-06, AUD-07).

use harness_core::capture::SystemPath;

/// A process and its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proc {
    /// Its id.
    pub pid: u32,
    /// Its parent's id.
    pub parent: u32,
}

/// What a tap is asked to cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapScope {
    /// Every app but the product.
    All,
    /// An app, by its root process.
    App(u32),
}

/// The processes a tap names: the ones to hear, or with `excluding` the
/// ones to leave out of everything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapPlan {
    /// Ascending.
    pub pids: Vec<u32>,
    /// `pids` are left out; everything else is heard.
    pub excluding: bool,
}

/// The plan for `scope`. `own` are the product's processes, the speech
/// player among them: never heard. An app scope never widens to all: a
/// root that is gone gives a tap that hears nothing.
pub fn tap_plan(procs: &[Proc], scope: TapScope, own: &[u32]) -> TapPlan {
    let root = match scope {
        TapScope::All => {
            let mut pids = own.to_vec();
            pids.sort_unstable();
            pids.dedup();
            return TapPlan {
                pids,
                excluding: true,
            };
        }
        TapScope::App(root) => root,
    };
    let mut pids = Vec::new();
    if procs.iter().any(|p| p.pid == root) {
        for p in procs {
            if reaches(procs, p.pid, root) && !own.contains(&p.pid) {
                pids.push(p.pid);
            }
        }
    }
    pids.sort_unstable();
    pids.dedup();
    TapPlan {
        pids,
        excluding: false,
    }
}

/// Whether `pid`'s chain of parents reaches `root` (or is `root`).
fn reaches(procs: &[Proc], mut pid: u32, root: u32) -> bool {
    for _ in 0..=procs.len() {
        if pid == root {
            return true;
        }
        match procs.iter().find(|p| p.pid == pid) {
            Some(p) if p.parent != p.pid => pid = p.parent,
            _ => return false,
        }
    }
    false
}

/// How the computer's sound is read on a system version `(major, minor)`:
/// under 13.0 not at all, to 14.3 through the screen-capture path, then a
/// tap. Not a setting.
pub fn system_path(os: (u32, u32)) -> Option<SystemPath> {
    match os {
        (major, _) if major < 13 => None,
        (13, _) | (14, 0..=3) => Some(SystemPath::Screen),
        _ => Some(SystemPath::Tap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32) -> Proc {
        Proc { pid, parent }
    }

    // T-AUD-06-1
    #[test]
    fn tap_plan_includes_descendants_of_the_app() {
        let procs = [
            p(1, 1),
            p(100, 1),
            p(101, 100),
            p(102, 101),
            p(200, 1),
            p(300, 102),
        ];
        let plan = tap_plan(&procs, TapScope::App(100), &[300]);
        assert_eq!(
            plan,
            TapPlan {
                pids: vec![100, 101, 102],
                excluding: false
            }
        );
        let all = tap_plan(&procs, TapScope::All, &[300, 50, 50]);
        assert_eq!(
            all,
            TapPlan {
                pids: vec![50, 300],
                excluding: true
            }
        );
    }

    // T-AUD-06-2
    #[test]
    fn tap_plan_never_widens_an_app_scope() {
        let procs = [p(1, 1), p(100, 1)];
        let gone = tap_plan(&procs, TapScope::App(999), &[]);
        assert_eq!(
            gone,
            TapPlan {
                pids: vec![],
                excluding: false
            }
        );
    }

    // T-AUD-07-1
    #[test]
    fn system_path_by_os_version() {
        assert_eq!(system_path((12, 7)), None);
        assert_eq!(system_path((13, 0)), Some(SystemPath::Screen));
        assert_eq!(system_path((14, 3)), Some(SystemPath::Screen));
        assert_eq!(system_path((14, 4)), Some(SystemPath::Tap));
        assert_eq!(system_path((15, 0)), Some(SystemPath::Tap));
    }
}
