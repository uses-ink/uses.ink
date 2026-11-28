//! The Deploys screen: what happened when. Every build with the deploy it made, its log, and a
//! rollback for each deploy that is not live.

use std::fmt;

use control::Handle;
use jiff::Timestamp;
use unspliced::keyword::ButtonType;
use unspliced::{Halt, Lazy, Render, Sink, html};

use crate::escaped::Escaped;
use crate::route::{Path, Screen};
use crate::shell::{Frame, View};
use crate::style::look;
use crate::view::block::{Attempt, Badge, Empty, Holds, Id, Log, Outside, Post, Serving};
use crate::view::facts::Origin;
use crate::view::time::Ago;
use crate::view::word::Word;

/// A preview of a branch, as the Deploys screen lists it (decision 0091).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// The label, made from the branch name.
    pub label: String,
    /// Where it is served: anyone with the address can open it.
    pub url: String,
    /// How many files it holds.
    pub files: u64,
    /// When it ends.
    pub ends: Timestamp,
}

/// What the Deploys screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deploys {
    /// Where the page sits.
    pub frame: Frame,
    /// The site's handle.
    pub handle: Handle,
    /// What it serves now.
    pub serving: Serving,
    /// Every build, newest first.
    pub history: Vec<Attempt>,
    /// The previews of branches that have not ended, newest first.
    pub previews: Vec<Branch>,
    /// What time it is, for the times said as how long ago.
    pub now: Timestamp,
}

impl Deploys {
    /// A Deploys screen for `handle`, at the time `now`.
    pub fn new(handle: Handle, serving: Serving, history: Vec<Attempt>, now: Timestamp) -> Self {
        Self { frame: Frame::of(&handle, Screen::Deploys), handle, serving, history, previews: Vec::new(), now }
    }

    /// The same screen listing `previews` of branches.
    #[must_use]
    pub fn with_previews(mut self, previews: Vec<Branch>) -> Self {
        self.previews = previews;
        self
    }
}

impl View for Deploys {
    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn title(&self) -> impl fmt::Display + '_ {
        "Deploys"
    }

    fn refresh(&self) -> bool {
        self.history.iter().any(Attempt::is_running)
    }

    fn body(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let resume = Path::act(&self.handle, "resume");
        html! {
            p.look::LEDE { "Every build and the deploy it made, newest first. Open a build for its log." }
            @if matches!(self.serving, Serving::Paused(_)) {
                div.look::BANNER role="status" {
                    p { strong { "Publishing is paused." } " Resume to publish new builds again." }
                    (Post { to: &resume, name: "Resume publishing", body: html! {
                        button.look::MAIN type=(ButtonType::Submit) { "Resume publishing" }
                    } })
                }
            }
            @if self.history.is_empty() {
                (Empty {
                    title: "No deploys yet",
                    what: "A deploy is the hashed result of one build. Press Build now on the Site screen, or push your source with `ink push`, and it is listed here.",
                })
            } @else {
                @if self.refresh() { p.look::NOTE role="status" { "A build is running. This page checks again every few seconds until it ends." } }
                (Lazy(|out: &mut dyn Sink| self.table(out)))
            }
            @if !self.previews.is_empty() {
                (Lazy(|out: &mut dyn Sink| self.branches(out)))
            }
        }
        .render(out)
    }
}

impl Deploys {
    fn branches(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        html! {
            h2 { "Branch previews" }
            p.look::LEDE { "Public to anyone with the address, not listed anywhere, and removed when they end." }
            ol.look::DEPLOYS aria-label="Branch previews" {
                @for branch in &self.previews {
                    li {
                        div.look::DEP {
                            div.look::HEAD {
                                span.look::STATE.look::RUN { "preview" }
                                code.look::PATH { (Escaped(&branch.label)) }
                            }
                            p { (Outside(&branch.url)) " " span.look::WHY { "anyone with the address can open it. gone " (Ago { at: branch.ends, now: self.now }) "." } }
                            p.look::META { (branch.files) @if branch.files == 1 { " file" } @else { " files" } }
                        }
                    }
                }
            }
        }
        .render(out)
    }

    fn table(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        html! {
            ol.look::DEPLOYS aria-label="Builds and deploys" {
                @for attempt in &self.history { li { (Lazy(move |out: &mut dyn Sink| self.row(attempt, out))) } }
            }
        }
        .render(out)
    }

    /// One build as a card: its state, the deploy it made, its log, and the way back to it.
    fn row(&self, attempt: &Attempt, out: &mut dyn Sink) -> Result<(), Halt> {
        let rollback = Path::act(&self.handle, "rollback");
        let (facts, requested) = (&attempt.facts, Ago { at: attempt.requested, now: self.now });
        let back = attempt.deploy.as_ref().filter(|deploy| !deploy.is_live);
        html! {
            div.look::DEP {
                div.look::HEAD {
                    (Badge(attempt))
                    @if let Some(deploy) = &attempt.deploy { (Id(deploy.id)) }
                    @if facts.origin != Origin::Unknown { span { (Escaped(&facts.origin)) } }
                    span.look::META { (requested) @if let Some(took) = facts.took() { ", " (Escaped(took)) } ", set off by " (Escaped(Word(attempt.trigger))) }
                    (Log(&self.handle, attempt.build))
                    @if let Some(deploy) = back {
                        (Post { to: &rollback, name: "Put this one back live", body: html! {
                            input type=(unspliced::keyword::InputType::Hidden) name="deploy" value=(Escaped(deploy.id));
                            button.look::MAIN type=(ButtonType::Submit) { "Put this one back live" }
                        } })
                    }
                }
                @if let Some(deploy) = &attempt.deploy {
                    p {
                        (Holds(deploy, facts)) "."
                        @if let Some(change) = &facts.change { " " (change) }
                    }
                    @if back.is_some() { p.look::WHY { "putting it back pauses new builds going live, until you resume." } }
                } @else {
                    p {
                        @if let Some(reason) = &facts.reason { span.look::WHY { (Escaped(reason)) } " " }
                        "nothing was published; the site kept serving what it served before."
                    }
                }
            }
        }
        .render(out)
    }
}
