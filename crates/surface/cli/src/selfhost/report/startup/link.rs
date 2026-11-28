//! The first-run link on its own: what a start that is told to be quiet still says.

use crate::output::term::{Doc, Line, Rail, Render, Role};

use super::{Admin, Span, Startup};

/// The first-run link and how long it works. It is the product of the start, so it is shown
/// whatever the run's quiet level is: without it the only way in is to start again.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link<'a> {
    link: &'a str,
    valid: &'a Span,
}

impl<'a> Link<'a> {
    /// A link to show, and how long it works.
    pub(crate) const fn new(link: &'a str, valid: &'a Span) -> Self {
        Self { link, valid }
    }
}

impl Startup {
    /// The link this start made, or nothing when it made none.
    pub(crate) fn link(&self) -> Option<Link<'_>> {
        match &self.admin {
            Admin::Issued { link, valid } => Some(Link { link, valid }),
            Admin::Kept | Admin::Unminted | Admin::Off => None,
        }
    }
}

impl Render for Link<'_> {
    fn render(&self, into: &mut Doc) {
        let top = Line::new()
            .strong(Role::Heading, "admin link")
            .pad(2)
            .with(Role::Quiet, "works for ")
            .then(self.valid.line())
            .with(Role::Quiet, ", shown once and kept nowhere");
        let rail = Rail {
            top,
            rows: vec![vec![Line::new().strong(Role::Link, self.link)]],
            foot: Line::new().with(Role::Quiet, "opening it signs you in as the owner; lost it? ").with(
                Role::Literal,
                "ink serve --admin-link",
            ),
            flex: None,
        };
        rail.render(into);
    }
}

/// What `ink serve --admin-link --json` prints: `uses.admin-link/v1`.
#[derive(Debug, serde::Serialize)]
pub(crate) struct Relinked<'a> {
    schema: &'static str,
    /// The link. A secret: opening it signs in as the owner.
    link: &'a str,
    /// Seconds it works.
    valid: u64,
    /// `first-run` for a new first-run link, `sign-in` for a sign-in link for the owner's address.
    kind: &'static str,
}

impl<'a> Relinked<'a> {
    /// The document for a link made.
    pub(crate) fn of(made: &crate::selfhost::product::Reissued, link: &'a str) -> Self {
        Self {
            schema: "uses.admin-link/v1",
            link,
            valid: made.valid.0.as_secs(),
            kind: if made.first { "first-run" } else { "sign-in" },
        }
    }
}
