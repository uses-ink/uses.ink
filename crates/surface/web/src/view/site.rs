//! The Site screen: is it live, and what changed? State first, then the thing to fix, then
//! history (flow.md, section 8).

use std::fmt;

use control::Handle;
use jiff::Timestamp;
use model::{AnyDecision, Diagnostic, ExternalUrl, Observed};
use unspliced::keyword::ButtonType;
use unspliced::{Halt, Lazy, Render, Sink, Url, html};

use crate::asset::Asset;
use crate::escaped::Escaped;
use crate::route::{Path, Screen};
use crate::shell::{Frame, Glyph, View};
use crate::style::look;
use crate::view::block::{Attempt, Badge, Deploy, Empty, Holds, Id, Link, Log, Outside, Post, Problem, Serving};
use crate::view::facts::Origin;
use crate::view::stored::Recorded;
use crate::view::time::Ago;
use crate::view::word::Word;
use crate::view::worth::{Item, Worth};

/// What the Site screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    /// Where the page sits.
    pub frame: Frame,
    /// The site's handle.
    pub handle: Handle,
    /// Its address, `https://<handle>.uses.ink`.
    pub address: ExternalUrl,
    /// What it serves now.
    pub serving: Serving,
    /// The newest builds, newest first; the Site screen lists a handful and Deploys has the rest.
    pub recent: Vec<Attempt>,
    /// What the last build's source could and could not do.
    pub observed: Observed,
    /// The warnings and errors of the last build.
    pub problems: Vec<Diagnostic>,
    /// The problems of the last build as its stored log says them, for an edge that holds no
    /// typed diagnostics.
    pub flagged: Vec<Recorded>,
    /// Every decision of the deploy served, for the guesses worth a look.
    pub decisions: Vec<AnyDecision>,
    /// What time it is, for the times said as how long ago.
    pub now: Timestamp,
}

impl Site {
    /// A Site screen for `handle`, at the time `now`.
    pub fn new(handle: Handle, address: ExternalUrl, serving: Serving, now: Timestamp) -> Self {
        Self {
            frame: Frame::of(&handle, Screen::Site),
            handle,
            address,
            serving,
            recent: Vec::new(),
            observed: Observed::default(),
            problems: Vec::new(),
            flagged: Vec::new(),
            decisions: Vec::new(),
            now,
        }
    }

    /// The build that made the deploy served now, when it is among the recent ones.
    fn serving_attempt(&self) -> Option<(&Attempt, &Deploy)> {
        let pointer = self.serving.pointer()?;
        self.recent.iter().find_map(|attempt| {
            attempt.deploy.as_ref().filter(|deploy| deploy.id == pointer.deploy).map(|deploy| (attempt, deploy))
        })
    }
}

impl View for Site {
    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn title(&self) -> impl fmt::Display + '_ {
        &self.handle
    }

    fn refresh(&self) -> bool {
        self.recent.iter().any(Attempt::is_running)
    }

    fn body(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let address = self.address.to_string();
        html! {
            (Lazy(|out: &mut dyn Sink| self.state(out, &address)))
            (Lazy(|out: &mut dyn Sink| self.notices(out)))
            (Lazy(|out: &mut dyn Sink| self.sections(out)))
        }
        .render(out)
    }
}

impl Site {
    /// The paused banner, the running note and the button that builds now.
    fn notices(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let (build, resume) = (Path::act(&self.handle, "build"), Path::act(&self.handle, "resume"));
        let upload = Path::upload(&self.handle, "");
        html! {
            @if matches!(self.serving, Serving::Paused(_)) {
                div.look::BANNER role="status" {
                    p { strong { "Publishing is paused." } " A rollback paused it, so new builds are kept as previews and the site stays on the deploy below." }
                    (Post { to: &resume, name: "Resume publishing", body: html! {
                        button.look::MAIN type=(ButtonType::Submit) { "Resume publishing" }
                    } })
                }
            }
            @if self.recent.iter().any(Attempt::is_running) {
                p.look::NOTE role="status" { "A build is running. This page checks again every few seconds until it ends." }
            }
            (Post { to: &build, name: "Build now", body: html! {
                p { button.look::MAIN type=(ButtonType::Submit) { "Build now" } }
                p.look::HINT { "Reads the source again and publishes if anything changed. Nothing is written to your source." }
            } })
            p.look::HINT { a href=(&upload) { "Send a folder or a zip" } " from this browser, if the site takes uploads." }
        }
        .render(out)
    }

    /// What to fix, what the source can do, and the recent builds.
    fn sections(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let (deploys, understood) =
            (Path::of(Screen::Deploys, &self.handle), Path::of(Screen::Understood, &self.handle));
        let looks = Worth::ranked(&self.decisions);
        let more = format!("{} more guesses worth a look", looks.len().saturating_sub(Worth::GLANCE));
        html! {
            section aria-labelledby="fix" {
                h2 #fix { "Worth fixing" }
                @if self.problems.is_empty() && self.flagged.is_empty() && looks.is_empty() {
                    p { "Nothing to fix. The last build raised no warnings or errors, and nothing it guessed changes what a visitor sees." }
                } @else {
                    @for found in &self.problems { (Problem(found)) }
                    @for line in &self.flagged { div.look::ITEM { span.look::RING aria-hidden="true" { "!" } p.look::LINE { code.look::PATH { (&line.event) } " " (&line.detail) } } }
                    @for worth in looks.iter().take(Worth::GLANCE) { (Item { handle: &self.handle, worth }) }
                    @if looks.len() > Worth::GLANCE { p { (Link(&understood, &more)) } }
                    p { "Why a page looks as it does: " (Link(&understood, "What we understood")) "." }
                }
            }
            section aria-labelledby="recent" {
                h2 #recent { "Lately" }
                @if self.recent.is_empty() {
                    (Empty {
                        title: "No build yet",
                        what: "Nothing has been built for this site. Press Build now, or push your source with `ink push`, and the first deploy shows up here.",
                    })
                } @else {
                    (Lazy(|out: &mut dyn Sink| self.table(out)))
                    p { a.look::MORE href=(&deploys) { "All deploys" } }
                }
            }
            section aria-labelledby="facts" {
                h2 #facts { "Good to know" }
                (Lazy(|out: &mut dyn Sink| self.abilities(out)))
            }
        }
        .render(out)
    }

    /// The live address, the deploy served and the latest build: one hello, in the little guy's words.
    fn state(&self, out: &mut dyn Sink, address: &str) -> Result<(), Halt> {
        let big = match &self.serving {
            Serving::Nothing => "nothing is live yet.",
            Serving::Live(_) if self.problems.is_empty() => "it is live, and it went fine.",
            Serving::Live(_) => "it is live, with something to fix.",
            Serving::Paused(_) => "it is live, and paused.",
        };
        html! {
            @if let (Some(_), Ok(url)) = (self.serving.pointer(), Url::checked(address)) {
                a.look::OPEN href=(url) { "Open it" }
            }
            @match &self.serving {
                Serving::Nothing => {
                    p.look::LEDE { span.look::STATE.look::NONE { (Glyph("-", "nothing live")) } }
                },
                Serving::Live(pointer) => {
                    p.look::LEDE { span.look::STATE.look::LIVE { "live" } " is deploy " (Id(pointer.deploy)) (Lazy(|out: &mut dyn Sink| self.where_from(out))) ", published " (Ago { at: pointer.since, now: self.now }) }
                },
                Serving::Paused(pointer) => {
                    p.look::LEDE { span.look::STATE.look::PAUSED { "live, paused" } " is deploy " (Id(pointer.deploy)) (Lazy(|out: &mut dyn Sink| self.where_from(out))) ", published " (Ago { at: pointer.since, now: self.now }) }
                },
            }
            div.look::HELLO {
                img src=(Url::new(Asset::Flag.path())) alt="" width=110 height=138;
                div {
                    p.look::BIG { (big) }
                    @if self.serving.pointer().is_some() { p { "Serving " (Outside(address)) } } @else { p { "Nothing is published at " (Outside(address)) " yet." } }
                    (Lazy(|out: &mut dyn Sink| self.made(out)))
                    @if let Some(latest) = self.recent.first() {
                        p.look::META { "latest build " (Badge(latest)) " " (Ago { at: latest.requested, now: self.now }) ", by " (Escaped(Word(latest.trigger))) " " (Log(&self.handle, latest.build)) }
                    }
                }
            }
        }
        .render(out)
    }

    /// Where the live deploy's source came from, as a clause, when the build that made it says.
    fn where_from(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        match self.serving_attempt() {
            Some((attempt, _)) if attempt.facts.origin != Origin::Unknown => {
                html! { ", from " (Escaped(&attempt.facts.origin)) }.render(out)
            }
            _ => Ok(()),
        }
    }

    /// What the live deploy holds and what it changed: its pages, its time, its added and edited.
    fn made(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        match (self.serving_attempt(), self.serving.pointer()) {
            (Some((attempt, deploy)), _) => {
                let facts = &attempt.facts;
                html! {
                    p { (Holds(deploy, facts)) @if let Some(took) = facts.took() { ", built in " (Escaped(took)) } "."
                        @if let Some(change) = &facts.change { " " (change) } }
                }
                .render(out)
            }
            (None, Some(pointer)) => {
                html! { p { (pointer.files) " files, " (Escaped(pointer.bytes)) "." } }.render(out)
            }
            (None, None) => Ok(()),
        }
    }

    /// What the source can do, and what it lacks.
    fn abilities(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let has = &self.observed.has;
        let lacks = &self.observed.lacks;
        html! {
            ul.look::TICKS {
                @for ability in has { li { span.look::TICK aria-hidden="true" {} "the source reads: " (Escaped(Word(*ability))) } }
                @for lack in lacks { li { span.look::DASH aria-hidden="true" { "-" } "limited: " (Escaped(Word(lack.ability))) ", so " code.look::PATH { (lack.consequence.name()) } " may be a guess" } }
                @if has.is_empty() && lacks.is_empty() { li { span.look::DASH aria-hidden="true" { "-" } "not read yet: a build tells what its source can do (snapshot, history, watch, private)" } }
                li { span.look::TICK aria-hidden="true" {} "no visitor analytics. server logs are kept 7 days, only for abuse handling" }
            }
        }
        .render(out)
    }

    fn table(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        Builds { handle: &self.handle, attempts: &self.recent, now: self.now, caption: "Recent builds" }.render(out)
    }
}

/// A table of builds with the deploy each made.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Builds<'a> {
    pub(crate) handle: &'a Handle,
    pub(crate) attempts: &'a [Attempt],
    pub(crate) now: Timestamp,
    pub(crate) caption: &'a str,
}

impl Render for Builds<'_> {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        html! {
            div.look::TABLE role="region" aria-label=(self.caption) tabindex=0 {
                table {
                    caption { (self.caption) }
                    thead { tr { th scope="col" { "Deploy" } th scope="col" { "From" } th scope="col" { "When" } th scope="col" { "What happened" } } }
                    tbody {
                        @for attempt in self.attempts {
                            tr {
                                td { @if let Some(deploy) = &attempt.deploy { (Id(deploy.id)) } @else { (Log(self.handle, attempt.build)) } }
                                td { @if attempt.facts.origin == Origin::Unknown { (Escaped(Word(attempt.trigger))) } @else { (Escaped(&attempt.facts.origin)) } }
                                td { (Ago { at: attempt.requested, now: self.now }) }
                                td {
                                    (Badge(attempt)) " "
                                    @if let Some(deploy) = &attempt.deploy { (Holds(deploy, &attempt.facts)) }
                                    @else if let Some(reason) = &attempt.facts.reason { span.look::WHY { (Escaped(reason)) } }
                                    @else { span.look::META { "no deploy was made" } }
                                }
                            }
                        }
                    }
                }
            }
        }
        .render(out)
    }
}
