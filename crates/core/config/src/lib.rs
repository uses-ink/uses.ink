//! `ink.toml`, the one optional file at a source's root: pins of decisions, the theme choice, the
//! image settings and which files are part of the site.
//!
//! **The decision code is the `ink.toml` path.** A sitewide code `site.home` is pinned by
//! `[site] home = ...`; a per-file code `page.title` on `posts/x.md` by
//! `[page."posts/x.md"] title = ...`, and `file.ignore` by `[file."x"] ignore = true`. The
//! table and key come from [`Code::NAME`], and a value is read and written by its type, so
//! nothing here lists a pin or a code by hand.
//!
//! ```toml
//! include = ["notes/2023.md"]
//! exclude = ["notes/private/**"]
//!
//! [theme]
//! use = "ink:theme-quiet"          # the theme plugin; omitted means the default theme
//! accent = "#2b59c3"               # every other key is a token the theme declared
//!
//! [image]
//! avif-quality = 70             # 1 to 100; `widths` and `jpeg-quality` too
//!
//! [site]
//! home = "README.md"               # pins site.home; false pins a generated listing
//!
//! [page."posts/old/x.md"]
//! title = "On shelves"             # pins page.title on posts/old/x.md
//!
//! [folder."notes"]
//! kind = "page"                    # every page in `notes/` is a page, dated or not
//! ```
//!
//! [`Config::parse`] never fails: problems are diagnostics with spans, and a key with a problem
//! is not applied. [`Config::pin`] gives the pin of one code, typed. [`pins`] and [`pins_into`]
//! go the other way, from decisions to the file. Every span is a byte range in the text given
//! to [`Config::parse`]; the caller knows which file that was and attaches the subject.
//!
//! The `toml` crate is seen only by `read`, `toml_edit` only by `write`.

mod folder;
mod image;
mod pattern;
mod pin;
mod read;
mod theme;
mod value;
mod write;

use std::collections::BTreeMap;
use std::ops::Range;

use model::{AnyCode, AnyDecision, AnyOf, Code, ContentPath, Diagnostic, PageKind, Section, Span, Spanned, Subject};

pub use folder::Folder;
pub use image::{Image, ImageError, Quality, Width, Widths};
pub use pattern::{Pattern, PatternError, Patterns};
pub use pin::Pinned;
pub use theme::{IdPart, Theme, ThemeId, ThemeIdError, Token};
pub use write::{IncludeError, Included, Listed, Listing, PinsError, SyntaxError, Unwritable};

/// A whole `ink.toml` that pins every decision: sitewide tables first, then the per-file tables
/// (`[file."..."]`, then `[page."..."]`), each sorted by path, keys in decision order. A later
/// decision with the same code and subject replaces an earlier one. A decision that cannot be
/// written is listed in a comment at the end, with its causes, never dropped.
pub fn pins<'a>(decisions: impl IntoIterator<Item = &'a AnyDecision>) -> String {
    write::Document::pins(decisions)
}

/// `existing` with every decision pinned in it: values already there are replaced in place,
/// keeping their comments; new tables go after the existing ones.
///
/// # Errors
///
/// [`PinsError`] when `existing` is not TOML, or a decision cannot be written in it.
pub fn pins_into<'a>(
    existing: &str,
    decisions: impl IntoIterator<Item = &'a AnyDecision>,
) -> Result<String, PinsError> {
    write::Document::pins_into(existing, decisions)
}

/// `existing` with `pattern` added to or removed from its top-level `include` list, which is made
/// when there is none to add to: comments and spacing stay, and a pattern already listed (or not
/// listed, for a removal) changes nothing.
///
/// # Errors
///
/// [`IncludeError`] when `existing` is not TOML, or its `include` is not an array of strings.
pub fn include_into(existing: &str, pattern: &Pattern, listing: Listing) -> Result<Included, IncludeError> {
    write::Includes::edit(existing, pattern, listing)
}

/// What `ink.toml` says. The default is what no `ink.toml` says: no pins, the default theme,
/// no patterns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Every pin, by subject (the site first, then files in path order) and code.
    pins: BTreeMap<Subject, BTreeMap<AnyCode, AnyOf<pin::Pins>>>,
    theme: Option<Theme>,
    image: Image,
    include: Patterns,
    exclude: Patterns,
    folders: Vec<Folder>,
}

/// The result of reading `ink.toml`: what applied, and every problem found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Every key that read cleanly.
    pub config: Config,
    /// Every problem, in the order the keys were written.
    pub diagnostics: Vec<Diagnostic>,
}

impl Config {
    /// Reads `ink.toml`. A syntax error gives the default config and one `config.syntax.invalid`
    /// per error; an unknown key is `config.key.unknown` and a value of the wrong shape is
    /// `config.value.invalid`, and neither is applied.
    pub fn parse(text: &str) -> Parsed {
        read::Reader::parse(text)
    }

    /// The pin of code `C` on `subject`, if `ink.toml` has one.
    pub fn pin<C: Code>(&self, subject: &C::Subject) -> Option<&Pinned<C>> {
        let subject: Subject = subject.clone().into();
        self.pins.get(&subject)?.get(&C::CODE)?.get::<C>()
    }

    /// Every file `ink.toml` pins something on, in path order, so a caller can say when one of
    /// them is not in the snapshot.
    pub fn pinned_files(&self) -> impl Iterator<Item = &ContentPath> {
        self.pins.keys().filter_map(|subject| match subject {
            Subject::File(path) => Some(path),
            _ => None,
        })
    }

    /// The `[theme]` table, if there is one.
    pub fn theme(&self) -> Option<&Theme> {
        self.theme.as_ref()
    }

    /// The theme `[theme] use` names, as written with its place, or `None` when the site names
    /// none and the default theme is meant.
    pub fn theme_plugin(&self) -> Option<Spanned<String>> {
        let plugin = self.theme.as_ref()?.plugin.as_ref()?;
        Some(Spanned::new(plugin.value.to_string(), plugin.span))
    }

    /// The tokens `[theme]` sets, each name and value as written with its place, in the order
    /// written.
    pub fn tokens(&self) -> impl Iterator<Item = (Spanned<&str>, Spanned<&str>)> {
        self.theme.iter().flat_map(|theme| theme.tokens.iter()).map(|token| {
            (
                Spanned::new(token.name.value.as_str(), token.name.span),
                Spanned::new(token.value.value.as_str(), token.value.span),
            )
        })
    }

    /// The `[image]` table: the keys it has, and the empty table when there is none.
    pub const fn image(&self) -> &Image {
        &self.image
    }

    /// `include = [...]`: files to publish that inference would leave out.
    pub fn include(&self) -> &Patterns {
        &self.include
    }

    /// `exclude = [...]`: files that are not part of the site.
    pub fn exclude(&self) -> &Patterns {
        &self.exclude
    }

    /// The `[folder]` tables, in the order written.
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// What the `[folder]` tables make of the page `file`: the `kind` of the deepest folder that
    /// holds it and says one, and where that is written.
    pub fn folder_kind(&self, file: &ContentPath) -> Option<(PageKind, Span)> {
        self.folders
            .iter()
            .filter(|folder| file.is_within(&folder.path) && *file != folder.path)
            .filter_map(|folder| folder.kind.as_ref().map(|kind| (folder.path.as_str().len(), kind)))
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, kind)| (kind.value, kind.span))
    }

    /// The folders that say a weight or an order, as the site's sections.
    pub fn sections(&self) -> Vec<Section> {
        self.folders.iter().filter_map(Folder::section).collect()
    }

    /// Records `pinned` for `C` on `subject`.
    pub(crate) fn insert<C: Code>(&mut self, subject: Subject, pinned: Pinned<C>) {
        self.pins.entry(subject).or_default().insert(C::CODE, AnyOf::new::<C>(pinned));
    }
}

/// A byte range toml or `toml_edit` gives, as a [`Span`]. They never give one that ends before
/// it starts; one that did would become the empty span at its start.
#[derive(Clone, Debug)]
pub(crate) struct Offsets(pub(crate) Range<usize>);

/// The empty span at the start of the text.
const START: Span = match Span::new(0, 0) {
    Ok(span) => span,
    // evaluated at compile time, and 0 is not after 0
    Err(_) => panic!("an empty span"),
};

impl From<Offsets> for Span {
    fn from(Offsets(range): Offsets) -> Self {
        Self::new(range.start, range.end.max(range.start)).unwrap_or(START)
    }
}
