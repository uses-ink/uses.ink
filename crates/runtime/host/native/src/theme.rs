//! The theme a site chose: `[theme] use` read against the themes this host holds, and the tokens
//! the site set read by that theme's own declaration. A site that names no theme gets the quiet
//! one; one that names a theme this host does not hold is refused with the themes it does, never
//! given another theme in silence.

use engine::{BaseUrl, File, Html, Reads, Sink, Theme};
use model::{Diagnostic, Hash, Page, Problem, Site, Spanned};
use theme_doodle::Doodle;
use theme_quiet::{Dress, Quiet};

use crate::Grammars;

/// A theme this host holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Plugin {
    /// `ink:theme-quiet`, the basic theme and the default.
    Quiet,
    /// `ink:theme-doodle`, the drawn look of uses.ink.
    Doodle,
}

impl Plugin {
    /// Every theme, the default first.
    pub const ALL: [Self; 2] = [Self::Quiet, Self::Doodle];

    /// The theme's id, as `[theme] use` writes it.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Quiet => <theme_quiet::Tokens as Dress>::NAME,
            Self::Doodle => <theme_doodle::Tokens as Dress>::NAME,
        }
    }

    /// The theme named `id`, or `None` for one this host does not hold.
    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|plugin| plugin.id() == id)
    }

    /// The ids of every theme, in backticks and in order.
    fn listed() -> String {
        Self::ALL.iter().map(|plugin| format!("`{}`", plugin.id())).collect::<Vec<_>>().join(", ")
    }
}

/// A theme with the tokens a site set for it, ready to render.
#[derive(Debug)]
#[non_exhaustive]
pub enum Selected {
    /// The quiet theme.
    Quiet(Quiet<Grammars>),
    /// The doodle theme.
    Doodle(Doodle<Grammars>),
}

impl Selected {
    /// The theme `use` names, or the quiet one when it names none, with the tokens `written`, each
    /// name and word with its place.
    ///
    /// # Errors
    ///
    /// A diagnostic at the place `use` is written when this host does not hold the theme, and one
    /// for each token the theme refuses.
    pub fn choose<'a>(
        base: BaseUrl,
        plugin: Option<&Spanned<String>>,
        written: impl IntoIterator<Item = (Spanned<&'a str>, Spanned<&'a str>)>,
    ) -> Result<Self, Vec<Diagnostic>> {
        let chosen = match plugin {
            None => Plugin::Quiet,
            Some(asked) => Plugin::named(&asked.value).ok_or_else(|| {
                let problem = Problem::ThemePluginUnknown { theme: asked.value.clone(), themes: Plugin::listed() };
                vec![Diagnostic::new(problem).at(asked.span)]
            })?,
        };
        Ok(match chosen {
            Plugin::Quiet => {
                Self::Quiet(Quiet::new(base, Grammars::default()).tokened(theme_quiet::Tokens::gather(written)?))
            }
            Plugin::Doodle => {
                Self::Doodle(Doodle::dressed(base, Grammars::default(), theme_doodle::Tokens::gather(written)?))
            }
        })
    }

    /// Which theme it is.
    pub const fn plugin(&self) -> Plugin {
        match self {
            Self::Quiet(_) => Plugin::Quiet,
            Self::Doodle(_) => Plugin::Doodle,
        }
    }
}

impl Theme for Selected {
    fn name(&self) -> &str {
        self.plugin().id()
    }

    fn assets(&self) -> Vec<File> {
        match self {
            Self::Quiet(theme) => theme.assets(),
            Self::Doodle(theme) => theme.assets(),
        }
    }

    fn render<R: Sink + ?Sized>(&self, page: &Page, site: &Site, record: &mut R) -> Result<Html, Diagnostic> {
        match self {
            Self::Quiet(theme) => theme.render(page, site, record),
            Self::Doodle(theme) => theme.render(page, site, record),
        }
    }

    fn identity(&self) -> Option<Hash> {
        match self {
            Self::Quiet(theme) => theme.identity(),
            Self::Doodle(theme) => theme.identity(),
        }
    }

    fn reads(&self, page: &Page) -> Reads {
        match self {
            Self::Quiet(theme) => theme.reads(page),
            Self::Doodle(theme) => theme.reads(page),
        }
    }
}
