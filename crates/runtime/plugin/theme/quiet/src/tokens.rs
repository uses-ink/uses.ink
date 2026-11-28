//! The tokens a theme built on the quiet page declares, set in a site's `[theme]` table, and the
//! [`Dress`] a theme is: its tokens and what it adds to the page. Each token is a word out of a
//! closed set, so a value the theme does not know is refused with the words it does, never
//! ignored.
//!
//! The quiet theme declares one token, [`Navigation`]:
//!
//! ```toml
//! [theme]
//! use = "ink:theme-quiet"
//! navigation = "docs"      # a sidebar, previous and next links, an outline of the page
//! ```

use std::fmt;

use engine::File;
use model::{Block, Diagnostic, Inline, Problem, Spanned};
use unspliced::{Class, Halt, Render, Sink, html};

use crate::document::Writer;
use crate::style::quiet;

/// A token's words, each beside the value it means.
pub trait Word: Copy + Default + PartialEq + 'static {
    /// The token's name, as `[theme]` writes it.
    const TOKEN: &'static str;
    /// Every value, by the word that sets it.
    const WORDS: &'static [(&'static str, Self)];

    /// The value `word` sets for `theme`, or the refusal that lists the words.
    ///
    /// # Errors
    ///
    /// [`Refused::Invalid`] when `word` is not one of the words.
    fn parse(word: &str, theme: &'static str) -> Result<Self, Refused> {
        Self::WORDS.iter().find(|(known, _)| *known == word).map(|(_, value)| *value).ok_or_else(|| Refused::Invalid {
            theme,
            token: Self::TOKEN,
            value: word.to_owned(),
            accepted: Self::WORDS.iter().map(|(known, _)| *known).collect(),
        })
    }

    /// The words, which are what a declaration lists.
    fn words() -> Vec<&'static str> {
        Self::WORDS.iter().map(|(word, _)| *word).collect()
    }

    /// The word that sets this value.
    fn word(self) -> &'static str {
        Self::WORDS.iter().find(|(_, value)| *value == self).map_or("", |(word, _)| *word)
    }
}

/// What is drawn around a page besides its header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Navigation {
    /// The header's links and nothing else.
    #[default]
    Header,
    /// A sidebar of the site's folders, previous and next links, and an outline of the page.
    Docs,
}

impl Word for Navigation {
    const TOKEN: &'static str = "navigation";
    const WORDS: &'static [(&'static str, Self)] = &[("header", Self::Header), ("docs", Self::Docs)];
}

/// One token the theme declares: its name, the words it takes and the one it has by default.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Declared {
    /// As `[theme]` writes it.
    pub name: &'static str,
    /// The words it takes.
    pub accepts: Vec<&'static str>,
    /// What it is when unset.
    pub default: &'static str,
}

impl Declared {
    /// The declaration of the token `W`.
    pub fn of<W: Word>() -> Self {
        Self { name: W::TOKEN, accepts: W::words(), default: W::default().word() }
    }
}

/// Why a token was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The theme has no such token.
    Unknown {
        /// The theme's name.
        theme: &'static str,
        /// As written.
        token: String,
        /// The tokens it has.
        known: Vec<&'static str>,
    },
    /// The token takes other words.
    Invalid {
        /// The theme's name.
        theme: &'static str,
        /// The token.
        token: &'static str,
        /// As written.
        value: String,
        /// The words it takes.
        accepted: Vec<&'static str>,
    },
}

impl Refused {
    /// The diagnostic's problem.
    pub fn problem(&self) -> Problem {
        let words = |words: &[&str]| words.iter().map(|word| format!("`{word}`")).collect::<Vec<_>>().join(", ");
        match self {
            Self::Unknown { theme, token, known } => {
                Problem::ThemeTokenUnknown { theme: (*theme).to_owned(), token: token.clone(), known: words(known) }
            }
            Self::Invalid { theme, token, value, accepted } => Problem::ThemeTokenInvalid {
                theme: (*theme).to_owned(),
                token: (*token).to_owned(),
                value: value.clone(),
                accepted: words(accepted),
            },
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { token, known, .. } => {
                write!(out, "`{token}` is not a token of the theme; it has {known:?}")
            }
            Self::Invalid { token, value, accepted, .. } => {
                write!(out, "`{value}` is not a value of `{token}`; it takes {accepted:?}")
            }
        }
    }
}

impl std::error::Error for Refused {}

/// A picture the header draws before the site's name.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// Its class.
    pub class: Class,
    /// Where it is served.
    pub route: &'static str,
    /// Its side, in pixels.
    pub size: u32,
}

/// What the page writer needs to say of a footer.
#[derive(Clone, Copy, Debug)]
pub struct Foot<'a> {
    /// The site's title.
    pub title: &'a str,
    /// Whether the engine writes feeds for the site.
    pub feeds: bool,
}

impl Foot<'_> {
    /// Writes the page's `<footer>` around `content`.
    ///
    /// # Errors
    ///
    /// [`Halt`] when `out` refuses a write.
    pub fn around(&self, content: impl Render, out: &mut dyn Sink) -> Result<(), Halt> {
        html! { footer.quiet::FOOT { (content) } }.render(out)
    }
}

/// What a theme built on the quiet page is: the tokens a site set for it, and what it adds to
/// the page around them. [`Tokens`] is the quiet theme's own and adds nothing; a theme that
/// wears the quiet page differently (`ink:theme-doodle`) implements the hooks it changes and
/// leaves the rest at their plain defaults, so the two share every rule of the page and none
/// of its stylesheet is written twice.
pub trait Dress: Copy + fmt::Debug + Default + PartialEq + 'static {
    /// The theme's name, as diagnostics and the plugin boundary show it.
    const NAME: &'static str;

    /// What is drawn around a page.
    fn navigation(&self) -> Navigation;

    /// Every token the theme declares, in the order a site is told of them.
    fn declared() -> Vec<Declared>;

    /// These tokens with `name` set to `value`.
    ///
    /// # Errors
    ///
    /// [`Refused`] when the theme declares no token `name`, or `value` is not one of its words.
    fn set(self, name: &str, value: &str) -> Result<Self, Refused>;

    /// Each token with the word that sets it, in declaration order: what a theme's identity and
    /// a cache key are made from.
    fn words(&self) -> Vec<(&'static str, &'static str)>;

    /// The tokens `pairs` set, name and value each, the first refusal if any is.
    ///
    /// # Errors
    ///
    /// The first [`Refused`] of the pairs.
    fn read<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Self, Refused> {
        pairs.into_iter().try_fold(Self::default(), |tokens, (name, value)| tokens.set(name, value))
    }

    /// The tokens a site wrote, each name and word with the place it was written, or a diagnostic
    /// for every one the theme refuses: at the name when the theme has no such token, at the
    /// word when it takes other words. The caller says which file the places are in.
    ///
    /// # Errors
    ///
    /// One [`Diagnostic`] for each token refused.
    fn gather<'a>(
        written: impl IntoIterator<Item = (Spanned<&'a str>, Spanned<&'a str>)>,
    ) -> Result<Self, Vec<Diagnostic>> {
        let (mut tokens, mut refused) = (Self::default(), Vec::new());
        for (name, value) in written {
            match tokens.set(name.value, value.value) {
                Ok(set) => tokens = set,
                Err(why) => {
                    let at = if matches!(why, Refused::Invalid { .. }) { value.span } else { name.span };
                    refused.push(Diagnostic::new(why.problem()).at(at));
                }
            }
        }
        if refused.is_empty() { Ok(tokens) } else { Err(refused) }
    }

    /// The files the theme serves besides the quiet stylesheets.
    fn files(&self) -> Vec<File> {
        Vec::new()
    }

    /// The routes of the stylesheets every page links after the quiet ones.
    fn sheets(&self) -> &'static [&'static str] {
        &[]
    }

    /// Every source file of the theme's own code, so its identity changes with it.
    fn sources() -> &'static [&'static [u8]] {
        &[]
    }

    /// A class of the page's `<body>`.
    fn body(&self) -> Option<Class> {
        None
    }

    /// A mark drawn before the site's name in the header.
    fn logo(&self) -> Option<Mark> {
        None
    }

    /// The blocks of a page that the page's own title heading is looked for in: a theme whose
    /// pages open with a line of its own skips it here.
    fn opened<'a>(&self, blocks: &'a [Block]) -> &'a [Block] {
        blocks
    }

    /// Writes the footer of the page.
    ///
    /// # Errors
    ///
    /// [`Halt`] when `out` refuses a write.
    fn foot(&self, foot: Foot<'_>, out: &mut dyn Sink) -> Result<(), Halt> {
        foot.around(html! { p { (foot.title) } }, out)
    }

    /// Writes a page's blocks. The plain way is one after another.
    fn arrange<H: model::highlight::Highlight, R: engine::Sink + ?Sized>(
        &self,
        writer: &mut Writer<'_, H, R, Self>,
        blocks: &[Block],
    ) {
        model::Visit::blocks(writer, blocks);
    }

    /// Writes a paragraph. The plain way is a `<p>` of its text.
    fn paragraph<H: model::highlight::Highlight, R: engine::Sink + ?Sized>(
        &self,
        writer: &mut Writer<'_, H, R, Self>,
        inlines: &[Inline],
    ) {
        writer.plain(inlines);
    }
}

/// What a site set for the quiet theme: every token, each at its default until it says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Tokens {
    /// What is drawn around a page.
    pub navigation: Navigation,
}

impl Dress for Tokens {
    const NAME: &'static str = "ink:theme-quiet";

    fn navigation(&self) -> Navigation {
        self.navigation
    }

    fn declared() -> Vec<Declared> {
        vec![Declared::of::<Navigation>()]
    }

    fn set(self, name: &str, value: &str) -> Result<Self, Refused> {
        match name {
            Navigation::TOKEN => Ok(Self { navigation: Navigation::parse(value, Self::NAME)? }),
            _ => Err(Refused::Unknown { theme: Self::NAME, token: name.to_owned(), known: vec![Navigation::TOKEN] }),
        }
    }

    fn words(&self) -> Vec<(&'static str, &'static str)> {
        vec![(Navigation::TOKEN, self.navigation.word())]
    }
}
