// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Logical paths: a linked folder's label, then a path inside it. The
//! resolver refuses anything that is not plainly inside a linked folder
//! before any service call: absolute and home paths, parent steps, and an
//! unknown first segment. Links on disk are the service's to refuse.

use super::{FsError, Linked};
use harness_core::kits::files_errors as code;
use harness_core::AppId;

/// A resolved place: for which app, which linked folder, and the path
/// inside it. The service checks again, when it acts, that the folder is
/// still linked for the app and still writable for a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The app the folder is linked for.
    pub app: AppId,
    /// The linked folder's id.
    pub folder: String,
    /// The linked folder's label.
    pub label: String,
    /// Linked for reading only, when it was resolved.
    pub read_only: bool,
    /// The path inside it, `/`-separated, empty for the folder itself.
    pub path: String,
}

use super::protect::{is_protected, VCS};

/// A name in lower case, all of Unicode: this check sees spellings only.
/// The engine's service compares what it opened, which also covers other
/// character forms.
fn folded(name: &str) -> String {
    name.to_lowercase()
}

impl Place {
    /// The grant scope of the folder it is in.
    pub fn scope(&self) -> harness_core::access::Scope {
        harness_core::access::Scope {
            kind: harness_core::ScopeKind::Folder,
            id: self.folder.clone(),
            label: self.label.clone(),
        }
    }

    /// The logical path, as the model writes it.
    pub fn logical(&self) -> String {
        if self.path.is_empty() {
            self.label.clone()
        } else {
            format!("{}/{}", self.label, self.path)
        }
    }

    /// Inside version-control metadata.
    pub fn in_vcs(&self) -> bool {
        self.path
            .split('/')
            .any(|s| VCS.contains(&folded(s).as_str()))
    }

    /// A place the read tools read, or why not: nothing inside
    /// version-control metadata. Every reader of linked folders asks it.
    pub fn readable(&self) -> Result<(), FsError> {
        match self.in_vcs() {
            true => Err(FsError::new(
                code::PROTECTED,
                "Version-control metadata is not read by these tools.",
            )),
            false => Ok(()),
        }
    }

    /// Something the kit never changes ([`super::protect`]).
    pub fn protected(&self) -> bool {
        is_protected(&self.logical())
    }

    /// The name of the last segment, or the label for the folder itself.
    pub fn name(&self) -> &str {
        self.path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.label)
    }
}

/// Resolve `path` against the folders linked for `app`.
pub fn resolve(app: &AppId, linked: &[Linked], path: &str) -> Result<Place, FsError> {
    let trimmed = path.trim();
    let not_linked = || {
        let names: Vec<&str> = linked.iter().map(|l| l.label.as_str()).collect();
        let list = if names.is_empty() {
            "No folders are linked.".to_owned()
        } else {
            format!("Linked folders: {}.", names.join(", "))
        };
        let shown: String = trimmed.chars().take(80).collect();
        FsError::new(
            code::NOT_LINKED,
            format!("Permission denied: {shown} is not a linked folder. {list}"),
        )
    };
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.starts_with('~')
        || trimmed.as_bytes().get(1) == Some(&b':')
    {
        return Err(not_linked());
    }
    let mut segments = Vec::new();
    for s in trimmed.split(['/', '\\']) {
        match s {
            "" | "." => {}
            ".." => {
                return Err(FsError::new(
                    code::OUTSIDE_FOLDER,
                    "Paths cannot step out with `..`; name the place inside the folder.",
                ))
            }
            s => segments.push(s),
        }
    }
    let (first, rest) = segments.split_first().ok_or_else(not_linked)?;
    let mut exact = linked.iter().filter(|l| l.label == *first);
    let folder = match (exact.next(), exact.next()) {
        (Some(_), Some(_)) => {
            return Err(FsError::new(
                code::NOT_LINKED,
                format!("Two linked folders are named {first}; rename one in Settings."),
            ))
        }
        (Some(f), _) => f,
        (None, _) => {
            let mut loose = linked
                .iter()
                .filter(|l| l.label.eq_ignore_ascii_case(first));
            match (loose.next(), loose.next()) {
                (Some(f), None) => f,
                _ => return Err(not_linked()),
            }
        }
    };
    if trimmed.chars().any(char::is_control) {
        return Err(FsError::new(
            code::NOT_FOUND,
            "Paths cannot hold control characters.",
        ));
    }
    Ok(Place {
        app: app.clone(),
        folder: folder.id.clone(),
        label: folder.label.clone(),
        read_only: folder.read_only,
        path: rest.join("/"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked() -> Vec<Linked> {
        vec![
            Linked {
                id: "f1".into(),
                label: "Design".into(),
                read_only: false,
            },
            Linked {
                id: "f2".into(),
                label: "Notes".into(),
                read_only: true,
            },
        ]
    }

    fn err(p: &str) -> &'static str {
        resolve(&AppId::from("chat"), &linked(), p)
            .unwrap_err()
            .code
    }

    #[test]
    fn resolves_inside_a_linked_folder() {
        let p = resolve(&AppId::from("chat"), &linked(), "Design/icons/./a.svg").unwrap();
        assert_eq!((p.folder.as_str(), p.path.as_str()), ("f1", "icons/a.svg"));
        assert_eq!(p.logical(), "Design/icons/a.svg");
        assert_eq!(
            resolve(&AppId::from("chat"), &linked(), "notes")
                .unwrap()
                .folder,
            "f2"
        );
        assert!(
            resolve(&AppId::from("chat"), &linked(), "Notes/x")
                .unwrap()
                .read_only
        );
        assert_eq!(
            resolve(&AppId::from("chat"), &linked(), "Design")
                .unwrap()
                .path,
            ""
        );
    }

    #[test]
    fn refuses_what_is_not_plainly_inside() {
        for p in ["", "/etc/passwd", "~/x", "C:\\x", "\\\\host\\x", "Other/x"] {
            assert_eq!(err(p), code::NOT_LINKED, "{p}");
        }
        for p in ["Design/../Notes/x", "Design/a/../../x", "Design\\..\\x"] {
            assert_eq!(err(p), code::OUTSIDE_FOLDER, "{p}");
        }
    }

    #[test]
    fn two_folders_with_one_label_are_refused() {
        let mut l = linked();
        l.push(Linked {
            id: "f3".into(),
            label: "Design".into(),
            read_only: true,
        });
        let e = resolve(&AppId::from("chat"), &l, "Design/a.md").unwrap_err();
        assert_eq!(e.code, code::NOT_LINKED);
        assert!(e.message.contains("Two linked folders"));
    }

    #[test]
    fn control_characters_are_refused() {
        assert_eq!(err("Design/a\u{0}b"), code::NOT_FOUND);
        assert_eq!(err("Design/a\nb"), code::NOT_FOUND);
    }

    #[test]
    fn protected_names() {
        let at = |p: &str| resolve(&AppId::from("chat"), &linked(), p).unwrap();
        assert!(at("Design/.git/config").protected());
        assert!(at("Design/sub/.JJ/x").protected());
        assert!(at("Design/AGENTS.md").protected());
        assert!(at("Design/sub/agents.MD").protected());
        assert!(at("Design/AGENTS.override.md").protected());
        assert!(at("Design/Sub/.GIT/x").protected());
        assert!(at("Design/ÄGENTS.md").name() == "ÄGENTS.md");
        assert!(!at("Design/gitignore").protected());
    }
    // T-FIL-01-1
    #[test]
    fn bzr_and_sl_metadata_is_protected() {
        let at = |p: &str| resolve(&AppId::from("chat"), &linked(), p).unwrap();
        assert!(at("Design/.bzr/x").in_vcs());
        assert!(at("Design/sub/.SL/y").in_vcs());
        let fs = std::sync::Arc::new(crate::files::MemoryFs::new());
        fs.link("chat", "f1", "Design", false);
        fs.put("f1", ".bzr/x", "x");
        let tools = crate::files::FilesKit::new(fs).tools();
        let read = tools.iter().find(|t| t.spec().name == "read_file").unwrap();
        let input = harness_core::Value::object([("path", "Design/.bzr/x".into())]);
        let cx = harness_tools::ToolCtx {
            session: harness_core::SessionId::from("s1"),
            app: AppId::from("chat"),
            call: harness_core::CallId::from("cal_0001"),
            now: 0,
            child: None,
            result_cap: None,
            turn: None,
            asker: None,
            approved: false,
        };
        let mut f = read.access(&input, &cx).expect("a files tool resolves");
        let mut poll = std::task::Context::from_waker(std::task::Waker::noop());
        let std::task::Poll::Ready(Err(done)) = f.as_mut().poll(&mut poll) else {
            panic!("the access is refused at once");
        };
        let e = done.error.expect("an error");
        assert_eq!(e.code, code::PROTECTED);
        assert_eq!(
            e.message,
            "Version-control metadata is not read by these tools."
        );
    }

    // T-FIL-01-2
    #[test]
    fn hostile_spellings_get_their_codes() {
        for p in ["", "/etc/passwd", "~/x", "C:\\x", "Other/x"] {
            assert_eq!(err(p), code::NOT_LINKED, "{p}");
        }
        assert_eq!(err("Design/../Notes/x"), code::OUTSIDE_FOLDER);
        assert_eq!(err("Design/a\u{0}b"), code::NOT_FOUND);
    }
}
