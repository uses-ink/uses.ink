//! The approval page: the page `ink login` prints the address of (decision 0262). A person who is
//! signed in sees what asked for a key (its label, its reach and the fingerprint to compare with
//! their terminal), and approves or denies it with a plain form. The page decides nothing: the API's
//! own approve routes check the session, the step-up, the gate on wrong codes and the fingerprint.

use std::fmt;

use jiff::Timestamp;
use unspliced::keyword::{ButtonType, InputType};
use unspliced::{Halt, Render, Sink, html};

use control::{AccountKind, Id};

use crate::approve::UserCode;
use crate::escaped::Escaped;
use crate::route::Path;
use crate::shell::{Frame, View};
use crate::style::look;
use crate::view::block::{Link, Post};
use crate::view::time::Ago;

/// What a key would be allowed to do, as the request asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    /// `device` for a person's machine, `deploy` for one site's.
    pub kind: String,
    /// The site of a deploy key.
    pub site: Option<String>,
    /// What it may do, by name.
    pub rights: Vec<String>,
    /// How long it lives.
    pub lifetime: String,
}

/// A request for a key that waits for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// Where the page sits.
    pub frame: Frame,
    /// The code the requester shows.
    pub code: UserCode,
    /// What the requester called itself.
    pub label: String,
    /// The fingerprint of the key, which the person compares with what their terminal prints.
    pub fingerprint: String,
    /// What the key would reach.
    pub reach: Reach,
    /// When it asked.
    pub asked: Timestamp,
    /// What time it is, for the times said as how long ago.
    pub now: Timestamp,
    /// The organizations the person is in, which a deploy key may be given to instead of them.
    pub orgs: Vec<(Id<AccountKind>, String)>,
}

impl Pending {
    /// The same page offering to give a deploy key to one of `orgs` instead of the person.
    #[must_use]
    pub fn with_orgs(self, orgs: Vec<(Id<AccountKind>, String)>) -> Self {
        Self { orgs, ..self }
    }

    /// The page for the request `code` names.
    pub fn new(
        code: UserCode,
        (label, fingerprint): (String, String),
        reach: Reach,
        times: (Timestamp, Timestamp),
    ) -> Self {
        Self {
            frame: Frame::elsewhere(),
            code,
            label,
            fingerprint,
            reach,
            asked: times.0,
            now: times.1,
            orgs: Vec::new(),
        }
    }
}

impl View for Pending {
    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn title(&self) -> impl fmt::Display + '_ {
        "Approve a key"
    }

    fn body(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let (allow, deny) = (Path::approve(&self.code), Path::deny(&self.code));
        let reach = &self.reach;
        html! {
            p.look::LEDE { "Something asked to act as you. Approve it only if you started this, and only if the fingerprint below is the one your terminal printed." }
            dl.look::RECORD {
                div { dt { "called" } dd { (Escaped(&self.label)) } }
                div { dt { "asked" } dd { (Ago { at: self.asked, now: self.now }) } }
                div { dt { "kind" } dd { (Escaped(&reach.kind)) @if let Some(site) = &reach.site { " for site " code.look::PATH { (Escaped(site)) } } } }
                div { dt { "may" } dd { @if reach.rights.is_empty() { "nothing" } @else { (Escaped(reach.rights.join(", "))) } } }
                div { dt { "lives" } dd { (Escaped(&reach.lifetime)) } }
                div { dt { "fingerprint" } dd { code.look::BIG { (Escaped(&self.fingerprint)) } } }
            }
            (Post { to: &allow, name: "Approve", body: html! {
                div.look::STACK {
                    label { "Type the fingerprint your terminal printed" input type=(InputType::Text) name="fingerprint" autocomplete="off" required maxlength="64"; }
                    (Owners(self))
                    button.look::MAIN type=(ButtonType::Submit) { "Approve" }
                }
            } })
            (Post { to: &deny, name: "Deny", body: html! {
                button.look::DANGER type=(ButtonType::Submit) { "Deny" }
            } })
            p.look::HINT { "Approving needs a passkey sign-in from the last few minutes. If there is none, the next page says so and what to do." }
        }
        .render(out)
    }
}

/// The choice of who gets a deploy key: the person, or an organization they are in. A device key
/// is always the person's, so it has no choice.
#[derive(Clone, Copy, Debug)]
struct Owners<'a>(&'a Pending);

impl Render for Owners<'_> {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let wants = self.0.reach.kind == "deploy" && !self.0.orgs.is_empty();
        html! {
            @if wants {
                label { "Give the key to"
                    select name="org" {
                        option value="" { "me" }
                        @for (id, name) in &self.0.orgs { option value=(Escaped(id.to_string())) { (Escaped(name)) } }
                    }
                }
                p.look::HINT { "A key given to an organization belongs to it and outlives you, with no more than your role there holds." }
            }
        }
        .render(out)
    }
}

/// What a person decided.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Decided {
    /// The key was given.
    Approved {
        /// The fingerprint of the key that was approved.
        fingerprint: String,
        /// When it stops working.
        expires: Option<Timestamp>,
    },
    /// The request was turned down.
    Denied,
}

/// What the page says after a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    /// Where the page sits.
    pub frame: Frame,
    /// What was decided.
    pub decided: Decided,
    /// What time it is, for the times said as how long ago.
    pub now: Timestamp,
}

impl Settled {
    /// The page for `decided`.
    pub fn new(decided: Decided, now: Timestamp) -> Self {
        Self { frame: Frame::elsewhere(), decided, now }
    }
}

impl View for Settled {
    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn title(&self) -> impl fmt::Display + '_ {
        match self.decided {
            Decided::Approved { .. } => "Approved",
            Decided::Denied => "Denied",
        }
    }

    fn body(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let account = Path::account();
        match &self.decided {
            Decided::Approved { fingerprint, expires } => html! {
                p.look::LEDE { "The key " code.look::PATH { (Escaped(fingerprint)) } " can act as you now" @if let Some(ends) = expires { ", until " (Ago { at: *ends, now: self.now }) } ". Your terminal picks it up on its own." }
                p { (Link(&account, "Back to your account")) }
            }
            .render(out),
            Decided::Denied => html! {
                p.look::LEDE { "The request was turned down. Nothing was given to whatever asked." }
                p { (Link(&account, "Back to your account")) }
            }
            .render(out),
        }
    }
}
