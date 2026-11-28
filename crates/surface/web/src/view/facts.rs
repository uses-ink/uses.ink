//! What a build and its deploy are known to have done, each fact from the place that records it
//! (decision 0260): the commit and the branch the build wrote in its log, the page count and the
//! changes from the deploys' manifests, the time from the log's `finished` entry. A fact nobody
//! recorded is absent here and absent on the page, never filled in.

use std::fmt;
use std::time::Duration;

use unspliced::{Halt, Render, Sink, html};

use crate::escaped::Escaped;
use crate::style::look;
use crate::view::time::Took;

/// Where a build read its source from, as the build's log says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Origin {
    /// The log does not say: a build from before the log recorded it, or one that never read.
    #[default]
    Unknown,
    /// A tree sent with `ink push`.
    Upload,
    /// A folder on the builder's disk.
    Folder,
    /// A git commit, with the branch the build asked for when it asked for one.
    Git {
        /// The revision the site's source names; none for the repository's default branch.
        branch: Option<String>,
        /// The commit read, as written in the log.
        commit: String,
    },
}

impl Origin {
    /// How many digits of a commit people write.
    const SHORT: usize = 7;
}

impl fmt::Display for Origin {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => Ok(()),
            Self::Upload => out.write_str("an upload"),
            Self::Folder => out.write_str("a folder"),
            Self::Git { branch, commit } => {
                let short = commit.get(..Self::SHORT).unwrap_or(commit);
                match branch {
                    Some(branch) => write!(out, "{branch} at {short}"),
                    None => write!(out, "the default branch at {short}"),
                }
            }
        }
    }
}

/// Why a build did not make a deploy: the code of the diagnostic that stopped it and what it was
/// about, as the log wrote them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    /// The problem's code, `noun.noun.reason`.
    pub code: String,
    /// The file or part of the site it was about, when it was about one.
    pub subject: Option<String>,
}

impl fmt::Display for Reason {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.subject {
            Some(subject) => write!(out, "{} at {subject}", self.code),
            None => out.write_str(&self.code),
        }
    }
}

/// What a deploy changed on the site against the one before it: the pages (routes of HTML) it
/// added, edited and no longer serves. These are routes, not source files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Pages the deploy serves and the one before did not.
    pub added: Vec<String>,
    /// Pages both serve whose bytes differ.
    pub edited: Vec<String>,
    /// Pages the one before served and this does not.
    pub removed: Vec<String>,
}

impl Change {
    /// How many names a line lists before it says how many more there are.
    const SHOWN: usize = 3;

    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.edited.is_empty() && self.removed.is_empty()
    }
}

/// A list of pages in a line: the first few, then how many more.
#[derive(Clone, Copy, Debug)]
struct Pages<'a>(&'a [String]);

impl Render for Pages<'_> {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let (shown, more) = self.0.split_at(self.0.len().min(Change::SHOWN));
        html! {
            @for (at, page) in shown.iter().enumerate() { @if at > 0 { ", " } code.look::PATH { (Escaped(page)) } }
            @if !more.is_empty() { " and " (more.len()) " more" }
        }
        .render(out)
    }
}

impl Render for Change {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        html! {
            @if !self.added.is_empty() { "added " (Pages(&self.added)) @if !self.edited.is_empty() || !self.removed.is_empty() { ", " } }
            @if !self.edited.is_empty() { "edited " (Pages(&self.edited)) @if !self.removed.is_empty() { ", " } }
            @if !self.removed.is_empty() { "removed " (Pages(&self.removed)) }
            @if !self.is_empty() { "." }
        }
        .render(out)
    }
}

/// What is known of one build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Where its source came from.
    pub origin: Origin,
    /// How long the build took, as it said when it ended.
    pub wall: Option<Duration>,
    /// How many HTML pages its deploy serves.
    pub pages: Option<u64>,
    /// What it changed against the deploy before it; none when there is no deploy before it.
    pub change: Option<Change>,
    /// Why it made no deploy.
    pub reason: Option<Reason>,
}

impl Facts {
    /// The same facts with the page count of the deploy.
    #[must_use]
    pub fn paged(self, pages: u64) -> Self {
        Self { pages: Some(pages), ..self }
    }

    /// The same facts with what the deploy changed.
    #[must_use]
    pub fn changed(self, change: Change) -> Self {
        Self { change: Some(change), ..self }
    }

    /// The build's time, said short, when it is known.
    pub fn took(&self) -> Option<Took> {
        self.wall.map(Took)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn said(change: &Change) -> String {
        let mut page = String::new();
        change.render(&mut page).unwrap();
        page
    }

    fn pages(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_change_lists_three_pages_and_counts_the_rest() {
        let change =
            Change { added: pages(&["/a/", "/b/", "/c/", "/d/", "/e/"]), edited: pages(&["/about/"]), removed: vec![] };
        let page = said(&change);
        assert!(page.contains("added "), "{page}");
        assert!(page.contains(" and 2 more, edited "), "{page}");
        assert!(!page.contains("/d/"), "{page}");
        assert!(page.ends_with('.'), "{page}");
    }

    #[test]
    fn an_empty_change_says_nothing() {
        assert_eq!(said(&Change::default()), "");
    }

    #[test]
    fn an_origin_is_said_the_way_the_log_wrote_it() {
        let commit = "c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2".to_owned();
        let named = Origin::Git { branch: Some("main".to_owned()), commit: commit.clone() };
        assert_eq!(named.to_string(), "main at c3d4e5f");
        assert_eq!(Origin::Git { branch: None, commit }.to_string(), "the default branch at c3d4e5f");
        assert_eq!(Origin::Upload.to_string(), "an upload");
        assert_eq!(Origin::Unknown.to_string(), "");
    }
}
