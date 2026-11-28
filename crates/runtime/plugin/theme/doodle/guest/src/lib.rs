//! `ink:theme-doodle` as a wasm component: the doodle theme's native core
//! (`uses-ink-theme-doodle`) behind the `ink:theme` world, its code highlighted and its
//! diagnostics recorded through the host ([`sdk::Host`]). Built for `wasm32-unknown-unknown` and
//! wrapped with `wit-component` by `cargo xtask component` (decision 0035).

mod bind;

use engine::{BaseUrl, Theme};
use model::{Diagnostic, Page, Problem, Site};
use sdk::Host;
use sdk::bind::ink::host::diagnostic;
use sdk::bind::ink::model::{diagnostic as said, file, site as sited};
use theme_doodle::Dress as _;

use bind::exports::pages::{Guest, GuestRenderer};

/// The theme, as the component exports it.
pub(crate) struct Doodle;

impl Doodle {
    const NAME: &'static str = "ink:theme-doodle";

    /// The tokens the site set, or the diagnostic of the first the theme refuses.
    fn tokens(wire: &[sited::Token]) -> Result<theme_doodle::Tokens, Box<Diagnostic>> {
        theme_doodle::Tokens::read(wire.iter().map(|token| (token.name.as_str(), token.value.as_str())))
            .map_err(|refused| Box::new(Diagnostic::new(refused.problem())))
    }

    /// A value the host sent that the model refuses.
    fn malformed(reason: &impl std::error::Error) -> Diagnostic {
        Diagnostic::new(Problem::PluginValueMalformed { plugin: Self::NAME.to_owned(), reason: reason.to_string() })
    }
}

impl bind::Guest for Doodle {
    fn name() -> String {
        Self::NAME.to_owned()
    }

    /// The theme's files for the tokens the site set; one the boundary cannot carry is left out
    /// and said, and tokens the theme refuses are said and set aside.
    fn assets(tokens: Vec<sited::Token>) -> Vec<file::File> {
        let tokens = Self::tokens(&tokens).unwrap_or_else(|refused| {
            diagnostic::emit(&Host::carried(&refused));
            theme_doodle::Tokens::default()
        });
        let mut files = Vec::new();
        for asset in theme_doodle::Doodle::<Host>::files(&tokens) {
            match file::File::try_from(asset) {
                Ok(file) => files.push(file),
                Err(unmirrored) => diagnostic::emit(&Host::carried(&Diagnostic::new(Problem::PluginValueUnmirrored {
                    reason: unmirrored.to_string(),
                }))),
            }
        }
        files
    }
}

impl Guest for Doodle {
    type Renderer = Renderer;
}

/// The theme over one site, or why the host's site or address was refused.
pub(crate) struct Renderer(Result<(theme_doodle::Doodle<Host>, Site), said::Diagnostic>);

impl GuestRenderer for Renderer {
    fn new(base: String, tokens: Vec<sited::Token>, site: sited::Site) -> Self {
        let base = base.parse::<BaseUrl>().map_err(|refused| Host::carried(&Doodle::malformed(&refused)));
        let site = Site::try_from(site).map_err(|refused| Host::carried(&Doodle::malformed(&refused)));
        let tokens = Doodle::tokens(&tokens).map_err(|refused| Host::carried(&refused));
        Self(base.and_then(|base| Ok((theme_doodle::Doodle::dressed(base, Host, tokens?), site?))))
    }

    fn render(&self, page: sited::Page) -> Result<String, said::Diagnostic> {
        let (theme, site) = self.0.as_ref().map_err(Clone::clone)?;
        let page = Page::try_from(page).map_err(|refused| Host::carried(&Doodle::malformed(&refused)))?;
        theme
            .render(&page, site, &mut Host)
            .map(|html| html.as_ref().to_owned())
            .map_err(|refused| Host::carried(&refused))
    }
}
