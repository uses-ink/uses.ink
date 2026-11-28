//! The tokens `ink:theme-doodle` declares, set in a site's `[theme]` table: the [`Navigation`] it
//! draws, which is the quiet theme's own token, and the [`Flow`] its page takes. The look itself
//! (palette, faces and sizes of `crates/core/token/token.toml`) is the theme's and is not a
//! token: a site that wants another look uses another theme.
//!
//! ```toml
//! [theme]
//! use = "ink:theme-doodle"
//! navigation = "docs"      # a sidebar, previous and next links, an outline of the page
//! layout = "panels"        # a page of panels, each cut from the last by a rule
//! ```

use engine::File;
use model::Block;
use theme_quiet::{Declared, Dress, Foot, Mark, Navigation, Refused, Word, Writer};
use unspliced::{Class, Halt, Sink, Url, html};

use crate::notebook::{Notebook, hand};
use crate::panels::{Opening, Panels};
use crate::voice::Voice;

/// How a page's blocks are arranged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Flow {
    /// One column of blocks: an article, a post, a page of the docs.
    #[default]
    Page,
    /// Panels: the blocks between two rules are a section of their own, the first is the hero and
    /// the last is the foot (decision 0181).
    Panels,
}

impl Word for Flow {
    const TOKEN: &'static str = "layout";
    const WORDS: &'static [(&'static str, Self)] = &[("page", Self::Page), ("panels", Self::Panels)];
}

/// What a site set for the doodle theme: every token, each at its default until it says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Tokens {
    /// What is drawn around a page.
    pub navigation: Navigation,
    /// How a page's blocks are arranged.
    pub layout: Flow,
}

impl Tokens {
    /// Whether the page is a page of panels, which has no footer of the theme's: its last panel is one.
    const fn is_panels(self) -> bool {
        matches!(self.layout, Flow::Panels)
    }
}

impl Dress for Tokens {
    const NAME: &'static str = "ink:theme-doodle";

    fn navigation(&self) -> Navigation {
        self.navigation
    }

    fn declared() -> Vec<Declared> {
        vec![Declared::of::<Navigation>(), Declared::of::<Flow>()]
    }

    fn set(self, name: &str, value: &str) -> Result<Self, Refused> {
        match name {
            Navigation::TOKEN => Ok(Self { navigation: Navigation::parse(value, Self::NAME)?, ..self }),
            Flow::TOKEN => Ok(Self { layout: Flow::parse(value, Self::NAME)?, ..self }),
            _ => Err(Refused::Unknown {
                theme: Self::NAME,
                token: name.to_owned(),
                known: vec![Navigation::TOKEN, Flow::TOKEN],
            }),
        }
    }

    fn words(&self) -> Vec<(&'static str, &'static str)> {
        vec![(Navigation::TOKEN, self.navigation.word()), (Flow::TOKEN, self.layout.word())]
    }

    fn files(&self) -> Vec<File> {
        Notebook::files()
    }

    fn sheets(&self) -> &'static [&'static str] {
        Notebook::SHEETS
    }

    fn sources() -> &'static [&'static [u8]] {
        &[
            include_bytes!("lib.rs"),
            include_bytes!("tokens.rs"),
            include_bytes!("notebook.rs"),
            include_bytes!("panels.rs"),
            include_bytes!("voice.rs"),
        ]
    }

    fn body(&self) -> Option<Class> {
        self.is_panels().then_some(hand::SHOW)
    }

    fn logo(&self) -> Option<Mark> {
        self.is_panels().then_some(Mark { class: hand::LOGO, route: Notebook::LOGO, size: 44 })
    }

    fn opened<'a>(&self, blocks: &'a [Block]) -> &'a [Block] {
        Opening::links(blocks).1
    }

    /// The signature: the feed when there is one, and the one line uses.ink signs; a page of
    /// panels has none, since its last panel is one.
    fn foot(&self, foot: Foot<'_>, out: &mut dyn Sink) -> Result<(), Halt> {
        if self.is_panels() {
            return Ok(());
        }
        let feed = Url::new(Notebook::FEED);
        let signed = html! {
            @if foot.feeds { a href=(feed) { "feed" } }
            @if let Ok(home) = Url::checked("https://uses.ink") {
                a.hand::MADE href=(home) {
                    img src=(Url::new(Notebook::MARK)) alt="" width=(22) height=(22);
                    "made with uses.ink"
                }
            }
        };
        foot.around(signed, out)
    }

    fn arrange<H: model::highlight::Highlight, R: engine::Sink + ?Sized>(
        &self,
        writer: &mut Writer<'_, H, R, Self>,
        blocks: &[Block],
    ) {
        match self.layout {
            Flow::Page => model::Visit::blocks(writer, blocks),
            Flow::Panels => Panels::arrange(writer, blocks),
        }
    }

    fn paragraph<H: model::highlight::Highlight, R: engine::Sink + ?Sized>(
        &self,
        writer: &mut Writer<'_, H, R, Self>,
        inlines: &[model::Inline],
    ) {
        match self.layout {
            Flow::Page => writer.plain(inlines),
            Flow::Panels => Voice::of(inlines).write(writer, inlines),
        }
    }
}
