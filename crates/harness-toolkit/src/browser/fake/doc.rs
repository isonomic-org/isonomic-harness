// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scripted page: its title and elements, top to bottom, what each
//! element does when acted on, and what the page does as it loads. The
//! suites serve these; a real backend's bench serves the same pages from
//! a local server.

/// What an element is.
#[derive(Clone, Debug)]
pub(super) enum Kind {
    Heading,
    Text,
    Link(String),
    Field,
    Secret,
    Button(Option<String>),
    Select(Vec<String>),
    Checkbox,
    Frame { site: Option<String>, hidden: bool },
}

impl Kind {
    pub(super) fn role(&self) -> &'static str {
        match self {
            Kind::Heading => "heading",
            Kind::Text => "text",
            Kind::Link(_) => "link",
            Kind::Field | Kind::Secret => "textbox",
            Kind::Button(_) => "button",
            Kind::Select(_) => "combobox",
            Kind::Checkbox => "checkbox",
            Kind::Frame { .. } => "frame",
        }
    }

    /// Whether it can be acted on, and so has a ref.
    pub(super) fn acts(&self) -> bool {
        !matches!(self, Kind::Heading | Kind::Text | Kind::Frame { .. })
    }
}

/// What clicking an element makes the page do, beside where it leads.
#[derive(Clone, Debug, Default)]
pub(super) struct Does {
    pub(super) alert: Option<String>,
    pub(super) confirm: Option<String>,
    pub(super) prompt: Option<(String, String)>,
    pub(super) download: Option<(String, String, String)>,
    pub(super) window: Option<String>,
    pub(super) reveal: Option<(String, u64)>,
    pub(super) errors: u32,
    pub(super) slow: u64,
    pub(super) permission: Option<String>,
    pub(super) chooser: bool,
}

/// One element.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) value: Option<String>,
    pub(super) states: Vec<String>,
    pub(super) does: Does,
    pub(super) depth: u8,
    /// The site of the frame it is in, when another site's.
    pub(super) site: Option<String>,
}

impl Item {
    pub(super) fn label(&self) -> String {
        format!("{} \"{}\"", self.kind.role(), self.name)
    }
}

/// A scripted page: a title and its elements, top to bottom.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub(super) title: String,
    pub(super) items: Vec<Item>,
    pub(super) readable: Option<String>,
    pub(super) console: Vec<(&'static str, String)>,
    pub(super) requests: Vec<String>,
    pub(super) restless: bool,
    pub(super) load_ms: u64,
    pub(super) stores: Option<String>,
    pub(super) shows_storage: bool,
    frames: Vec<Option<String>>,
}

impl Doc {
    /// A page with a title and nothing on it.
    pub fn new(title: &str) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    fn with(mut self, kind: Kind, name: &str) -> Self {
        let site = self.frames.iter().rev().find_map(Clone::clone);
        self.items.push(Item {
            kind,
            name: name.into(),
            value: None,
            states: Vec::new(),
            does: Does::default(),
            depth: self.frames.len() as u8,
            site,
        });
        self
    }

    fn last(mut self, f: impl FnOnce(&mut Item)) -> Self {
        if let Some(item) = self.items.last_mut() {
            f(item);
        }
        self
    }

    /// A heading.
    pub fn heading(self, name: &str) -> Self {
        self.with(Kind::Heading, name)
    }

    /// A run of text.
    pub fn text(self, text: &str) -> Self {
        self.with(Kind::Text, text)
    }

    /// A link to another address; a scheme that is not the web's hands
    /// off to another application.
    pub fn link(self, name: &str, to: &str) -> Self {
        self.with(Kind::Link(to.into()), name)
    }

    /// A text field.
    pub fn field(self, name: &str) -> Self {
        self.with(Kind::Field, name)
    }

    /// A field that takes a secret: typing into it is refused.
    pub fn secret(self, name: &str) -> Self {
        self.with(Kind::Secret, name)
    }

    /// A button; with `to`, clicking it or submitting the page's form
    /// leads there.
    pub fn button(self, name: &str, to: Option<&str>) -> Self {
        self.with(Kind::Button(to.map(str::to_owned)), name)
    }

    /// A list to pick one option from.
    pub fn select(self, name: &str, options: &[&str]) -> Self {
        let options = options.iter().map(|o| (*o).to_owned()).collect();
        self.with(Kind::Select(options), name)
    }

    /// A box to check.
    pub fn checkbox(self, name: &str) -> Self {
        self.with(Kind::Checkbox, name)
    }

    /// A frame; the elements after it, up to [`end_frame`](Self::end_frame),
    /// are inside. With `site`, the frame is another site's.
    pub fn frame(self, name: &str, site: Option<&str>) -> Self {
        let site = site.map(str::to_owned);
        let mut doc = self.with(
            Kind::Frame {
                site: site.clone(),
                hidden: false,
            },
            name,
        );
        doc.frames.push(site);
        doc
    }

    /// The end of the innermost frame.
    pub fn end_frame(mut self) -> Self {
        self.frames.pop();
        self
    }

    /// A frame that is not shown.
    pub fn hidden_frame(self, site: &str) -> Self {
        let kind = Kind::Frame {
            site: Some(site.into()),
            hidden: true,
        };
        self.with(kind, "")
    }

    /// The last element holds `value`.
    pub fn holding(self, value: &str) -> Self {
        self.last(|i| i.value = Some(value.into()))
    }

    /// The last element is checked.
    pub fn checked(self) -> Self {
        self.last(|i| i.states.push("checked".into()))
    }

    /// The last element is disabled.
    pub fn disabled(self) -> Self {
        self.last(|i| i.states.push("disabled".into()))
    }

    /// Clicking the last element shows an alert.
    pub fn alerts(self, text: &str) -> Self {
        self.last(|i| i.does.alert = Some(text.into()))
    }

    /// Clicking the last element opens a confirm.
    pub fn confirms(self, text: &str) -> Self {
        self.last(|i| i.does.confirm = Some(text.into()))
    }

    /// Clicking the last element opens a prompt with a default answer.
    pub fn prompts(self, text: &str, default: &str) -> Self {
        self.last(|i| i.does.prompt = Some((text.into(), default.into())))
    }

    /// Clicking the last element starts a download.
    pub fn downloads(self, name: &str, kind: &str, address: &str) -> Self {
        let d = (name.into(), kind.into(), address.into());
        self.last(|i| i.does.download = Some(d))
    }

    /// Clicking the last element opens `url` in another page.
    pub fn opens_page(self, url: &str) -> Self {
        self.last(|i| i.does.window = Some(url.into()))
    }

    /// Clicking the last element shows `text` `after_ms` later.
    pub fn reveals(self, text: &str, after_ms: u64) -> Self {
        self.last(|i| i.does.reveal = Some((text.into(), after_ms)))
    }

    /// Clicking the last element raises `n` uncaught errors.
    pub fn raises(self, n: u32) -> Self {
        self.last(|i| i.does.errors = n)
    }

    /// Acting on the last element takes `ms`.
    pub fn slow(self, ms: u64) -> Self {
        self.last(|i| i.does.slow = ms)
    }

    /// Clicking the last element asks for a permission, like `your
    /// location`.
    pub fn asks_for(self, what: &str) -> Self {
        self.last(|i| i.does.permission = Some(what.into()))
    }

    /// Clicking the last element opens a file chooser.
    pub fn chooses_file(self) -> Self {
        self.last(|i| i.does.chooser = true)
    }

    /// The page's readable text, as `page_read` with `show=text` gives it.
    pub fn readable(mut self, text: &str) -> Self {
        self.readable = Some(text.into());
        self
    }

    /// The page logs a message as it loads.
    pub fn logs(mut self, level: &'static str, text: &str) -> Self {
        self.console.push((level, text.into()));
        self
    }

    /// The page asks for these sub-resources as it loads.
    pub fn requests(mut self, urls: &[&str]) -> Self {
        self.requests = urls.iter().map(|u| (*u).to_owned()).collect();
        self
    }

    /// The page never rests: it changes all the time.
    pub fn restless(mut self) -> Self {
        self.restless = true;
        self
    }

    /// The page takes `ms` to load.
    pub fn loads_in(mut self, ms: u64) -> Self {
        self.load_ms = ms;
        self
    }

    /// The page stores `value` in the session's profile as it loads.
    pub fn stores(mut self, value: &str) -> Self {
        self.stores = Some(value.into());
        self
    }

    /// The page shows what the session's profile holds.
    pub fn shows_storage(mut self) -> Self {
        self.shows_storage = true;
        self
    }

    /// Where the page's form leads: its first button that leads anywhere.
    pub(super) fn form(&self) -> Option<&str> {
        self.items.iter().find_map(|i| match &i.kind {
            Kind::Button(Some(to)) => Some(to.as_str()),
            _ => None,
        })
    }
}
