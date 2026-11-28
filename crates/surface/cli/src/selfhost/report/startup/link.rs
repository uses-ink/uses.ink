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
            foot: Line::new().with(Role::Quiet, "opening it signs you in as the owner"),
            flex: None,
        };
        rail.render(into);
    }
}
