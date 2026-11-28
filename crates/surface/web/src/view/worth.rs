//! Which guesses are worth a look (decision 0261). A build records a decision for every page and
//! file, and most were assumed for want of anything to read: a page with no summary, a file with no
//! tags. Listing all of them buries the few that matter, so a decision is worth a look when all
//! three hold: nothing said its value (the default was taken), the default changes something a
//! visitor sees ([`Impact`]), and the owner can pin it (`ink.toml` can write its value). The rest
//! stay on the full list, which the page links with its count.

use control::Handle;
use model::decision::Basis;
use model::{AnyCode, AnyDecision};
use unspliced::{Halt, Render, Sink, html};

use crate::escaped::Escaped;
use crate::form::Asked;
use crate::route::Path;
use crate::style::look;
use crate::view::block::Link;

/// What a default decides that a visitor can see, most serious first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Impact {
    /// Whether the page or file is published at all: a default that keeps one out. A default that
    /// publishes it is what everyone expects.
    Reach,
    /// The address the page is served at.
    Address,
    /// The words on the page: its title, its language.
    Wording,
    /// Where the page sorts and what kind it is listed as.
    Order,
}

impl Impact {
    /// What the default decides, in the words of the red pen.
    pub const fn says(self) -> &'static str {
        match self {
            Self::Reach => "a default decides whether visitors can open it",
            Self::Address => "a default decides the address visitors and links use",
            Self::Wording => "a default decides the words visitors read",
            Self::Order => "a default decides where it sorts and what it is listed as",
        }
    }

    /// The impact of `decision`'s default, when it has one a visitor can see.
    pub fn of(decision: &AnyDecision) -> Option<Self> {
        match decision {
            AnyDecision::Publish(held) if !held.value => Some(Self::Reach),
            AnyDecision::Ignored(held) if held.value => Some(Self::Reach),
            AnyDecision::Slug(_) | AnyDecision::Home(_) => Some(Self::Address),
            AnyDecision::Title(_) | AnyDecision::SiteTitle(_) | AnyDecision::Language(_) => Some(Self::Wording),
            AnyDecision::Date(_) | AnyDecision::Kind(_) | AnyDecision::Nav(_) => Some(Self::Order),
            _ => None,
        }
    }
}

/// A guess worth a look: the decision, what it changes, and the text that pins it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worth {
    /// What the default decides.
    pub impact: Impact,
    /// The decision, whose value was assumed.
    pub decision: AnyDecision,
    /// What to write in `ink.toml` to pin the value it has now.
    pub pin: String,
}

impl Worth {
    /// How many a screen lists before it links the full list.
    pub const CAP: usize = 5;
    /// How many the Site screen shows beside its problems.
    pub const GLANCE: usize = 3;

    /// Whether `decision` is a guess: nothing said its value, so the default was taken. The full
    /// list is every guess.
    pub fn is_guess(decision: &AnyDecision) -> bool {
        decision.evidence().basis() == Basis::Assumed
    }

    /// `decision` as a guess worth a look, when it is one.
    pub fn of(decision: &AnyDecision) -> Option<Self> {
        if !Self::is_guess(decision) {
            return None;
        }
        let impact = Impact::of(decision)?;
        let pin = config::pins_into("", [decision]).ok()?.trim().to_owned();
        Some(Self { impact, decision: decision.clone(), pin })
    }

    /// The guesses worth a look among `decisions`, most serious first, then in the order the
    /// build decided them.
    pub fn ranked(decisions: &[AnyDecision]) -> Vec<Self> {
        let mut found: Vec<Self> = decisions.iter().filter_map(Self::of).collect();
        found.sort_by_key(|worth| worth.impact);
        found
    }

    /// How many guesses `decisions` hold in all.
    pub fn guesses(decisions: &[AnyDecision]) -> usize {
        decisions.iter().filter(|decision| Self::is_guess(decision)).count()
    }

    /// The decision's code.
    pub fn code(&self) -> AnyCode {
        self.decision.code()
    }
}

/// One guess worth a look, as an item: what it is about, what it decides, and the line that pins it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Item<'a> {
    pub(crate) handle: &'a Handle,
    pub(crate) worth: &'a Worth,
}

impl Render for Item<'_> {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let decision = &self.worth.decision;
        let (code, subject) = (decision.code(), decision.subject());
        let replay = Path::why(self.handle, &Asked { code, subject: subject.clone() });
        let (about, name) = (Escaped(&subject), code.name());
        html! {
            div.look::ITEM {
                span.look::RING aria-hidden="true" { "!" }
                div {
                    p { code.look::PATH { (about) } " " code.look::PATH { (name) } ": " (Escaped(diag::Value(decision))) }
                    p.look::WHY { "guessed: " (self.worth.impact.says()) }
                    p.look::META { "to pin it, write this in " code.look::PATH { "ink.toml" } ":" }
                    pre.look::PIN { (&self.worth.pin) }
                    p.look::META { (Link(&replay, "Replay the ladder")) }
                }
            }
        }
        .render(out)
    }
}

#[cfg(test)]
mod test {
    use model::code::{Home, Ignored, Publish, Summary, Title};
    use model::decision::{File, Site};
    use model::{ContentPath, Decision, DefaultReason, Evidence, Span};

    use super::*;

    fn path(text: &str) -> ContentPath {
        ContentPath::parse(text).unwrap()
    }

    fn assumed() -> Evidence {
        Evidence::Default { reason: DefaultReason::NothingMatched }
    }

    fn stated() -> Evidence {
        Evidence::Config { span: Span::new(0, 5).unwrap() }
    }

    #[test]
    fn only_a_guess_a_visitor_can_see_and_the_owner_can_pin_is_worth_a_look() {
        let title: AnyDecision = Decision::<Title>::new(File(path("a.md")), "A".to_owned(), assumed()).into();
        let said: AnyDecision = Decision::<Title>::new(File(path("b.md")), "B".to_owned(), stated()).into();
        let unseen: AnyDecision = Decision::<Summary>::new(File(path("c.md")), None, assumed()).into();
        let kept: AnyDecision = Decision::<Ignored>::new(File(path("d.md")), false, assumed()).into();
        let hidden: AnyDecision = Decision::<Ignored>::new(File(path("e.md")), true, assumed()).into();
        let shown: AnyDecision = Decision::<Publish>::new(File(path("f.md")), true, assumed()).into();
        let held: AnyDecision = Decision::<Publish>::new(File(path("g.md")), false, assumed()).into();
        assert_eq!(Worth::of(&shown), None, "a page published by default is no surprise");
        assert_eq!(Worth::of(&held).map(|worth| worth.impact), Some(Impact::Reach));
        assert_eq!(Worth::of(&title).map(|worth| worth.impact), Some(Impact::Wording));
        assert_eq!(Worth::of(&said), None, "a value somebody stated is no guess");
        assert_eq!(Worth::of(&unseen), None, "no visitor sees an empty summary");
        assert_eq!(Worth::of(&kept), None, "a file kept in is no surprise");
        assert_eq!(Worth::of(&hidden).map(|worth| worth.impact), Some(Impact::Reach));
        assert_eq!(Worth::guesses(&[title, said, unseen, kept, hidden]), 4);
    }

    #[test]
    fn the_pin_is_the_text_that_would_be_written() {
        let title: AnyDecision = Decision::<Title>::new(File(path("posts/a.md")), "A".to_owned(), assumed()).into();
        let worth = Worth::of(&title).unwrap();
        assert!(worth.pin.contains("posts/a.md"), "{}", worth.pin);
        assert!(worth.pin.contains("title = \"A\""), "{}", worth.pin);
        assert_eq!(config::pins_into("", [&title]).unwrap().trim(), worth.pin);
    }

    #[test]
    fn the_ranking_puts_what_decides_who_can_open_a_page_first_and_keeps_the_build_order() {
        let summary: AnyDecision = Decision::<Summary>::new(File(path("a.md")), None, assumed()).into();
        let first: AnyDecision = Decision::<Title>::new(File(path("b.md")), "B".to_owned(), assumed()).into();
        let second: AnyDecision = Decision::<Title>::new(File(path("c.md")), "C".to_owned(), assumed()).into();
        let hidden: AnyDecision = Decision::<Ignored>::new(File(path("d.md")), true, assumed()).into();
        let home: AnyDecision = Decision::<Home>::new(Site, Some(path("README.md")), assumed()).into();
        let ranked = Worth::ranked(&[summary, first.clone(), second.clone(), hidden.clone(), home.clone()]);
        let order: Vec<&AnyDecision> = ranked.iter().map(|worth| &worth.decision).collect();
        assert_eq!(order, [&hidden, &home, &first, &second]);
    }
}
