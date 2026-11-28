//! The doodle theme through `engine::Theme`: what it adds to the quiet page (its look, its files,
//! a page of panels, its signature) and the rules no page of it may break.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_theme_doodle as theme_doodle;

use engine::{Said, Theme};
use model::highlight::{Highlight, Run, Unhighlighted};
use model::{Anchor, Block, Document, Inline, Level, LinkTarget, Page, PageKind, Route, Site, SiteParts};
use theme_doodle::{Doodle, Dress, Refused, Tokens};

/// Knows no language.
#[derive(Debug)]
struct Stand;

impl Highlight for Stand {
    type Error = std::convert::Infallible;

    fn highlight<'c>(&self, _language: &str, _code: &'c str) -> Result<Vec<Run<'c>>, Unhighlighted<Self::Error>> {
        Err(Unhighlighted::Unknown)
    }
}

fn text(text: &str) -> Inline {
    Inline::Text(text.to_owned())
}

fn para(inlines: Vec<Inline>) -> Block {
    Block::Paragraph(inlines)
}

fn doodle(pairs: &[(&'static str, &'static str)]) -> Doodle<Stand> {
    Doodle::dressed("https://ink.uses.ink".parse().unwrap(), Stand, Tokens::read(pairs.iter().copied()).unwrap())
}

fn page<'a>(site: &'a Site, route: &str) -> &'a Page {
    site.pages().iter().find(|page| page.route.as_str() == route).unwrap()
}

/// A page of panels: a hero with the action and the pen's note, a rule, a panel, a rule and a foot.
fn panels() -> Site {
    let words = |level, words: &str| Block::Heading {
        level: Level::new(level).unwrap(),
        anchor: Anchor::of_heading(words).unwrap(),
        inlines: vec![text(words)],
    };
    let blocks = vec![
        words(1, "your notes"),
        para(vec![text("a lede")]),
        para(vec![
            Inline::Code("github.com/you/notes".to_owned()),
            text(" "),
            Inline::Link {
                target: LinkTarget::External("https://uses.ink/start".parse().unwrap()),
                children: vec![text("publish it")],
            },
        ]),
        para(vec![Inline::Emphasis(vec![text("no config file")])]),
        Block::Rule,
        words(2, "second"),
        para(vec![text("an ordinary paragraph with "), Inline::Emphasis(vec![text("some")]), text(" emphasis")]),
        Block::Rule,
        para(vec![text("the foot")]),
    ];
    let home =
        Page::new("index.md".parse().unwrap(), Route::root(), PageKind::Home, "Landing").holding(Document::new(blocks));
    let mut parts =
        SiteParts::new(model::Identity::new("Landing", "en".parse().unwrap()), model::Root::Top, model::Layout::Flat);
    parts.home = Some(home.id);
    parts.pages = vec![home];
    Site::new(parts).unwrap()
}

#[test]
fn a_page_of_panels_is_cut_at_its_rules_and_speaks_in_the_pen_and_the_one_action() {
    let site = panels();
    let html = doodle(&[("layout", "panels")]).render(page(&site, "/"), &site, &mut Said::default()).unwrap();
    let html = html.as_ref();
    assert_eq!(html.matches("<section").count(), 2, "{html}");
    assert!(html.contains("hand-hero"), "the first panel is the hero: {html}");
    assert!(html.contains(r#"<footer class="hand-end"><p>the foot</p></footer>"#), "the last is the foot: {html}");
    assert!(!html.contains("<hr"), "a rule cuts a panel and is not drawn: {html}");
    assert!(html.contains(r#"<form class="hand-ask" action="https://uses.ink/start" method="get">"#), "{html}");
    assert!(html.contains(r#"placeholder="github.com/you/notes""#) && html.contains("publish it</button>"), "{html}");
    assert!(html.contains(r#"<p class="hand-say">no config file</p>"#), "{html}");
    assert!(html.contains("an ordinary paragraph with <em>some</em> emphasis"), "{html}");
    assert!(html.contains(r#"<img class="hand-logo" src="/marks/logo-open.svg""#), "{html}");
    assert!(!html.contains("quiet-foot"), "a page of panels has no footer of the theme's: {html}");
}

#[test]
fn without_panels_the_same_blocks_are_text_and_a_rule() {
    let site = panels();
    let html = doodle(&[]).render(page(&site, "/"), &site, &mut Said::default()).unwrap();
    let html = html.as_ref();
    for panel in ["<section", "hand-ask", "hand-say", "hand-end", "hand-logo"] {
        assert!(!html.contains(panel), "{panel} in {html}");
    }
    assert!(html.contains("<hr>"), "{html}");
    assert!(html.contains("made with uses.ink"), "the doodle theme signs the page: {html}");
}

#[test]
fn the_theme_serves_the_quiet_sheets_then_its_look_its_sheet_its_marks_and_its_faces() {
    let theme = doodle(&[]);
    let routes: Vec<String> = theme.assets().iter().map(|file| file.route.to_string()).collect();
    assert_eq!(routes[..4], ["/style.css", "/code.css", "/look.css", "/notebook.css"]);
    for served in ["/marks/frame.svg", "/marks/rule.svg", "/fonts/gaegu-bold.woff2"] {
        assert!(routes.iter().any(|route| route == served), "{served} in {routes:?}");
    }
    let look = String::from_utf8(theme.assets()[2].bytes.clone()).unwrap();
    assert!(look.contains("--paper: #ffffff") && !look.contains("prefers-color-scheme"), "{look}");
    let site = panels();
    let html = theme.render(page(&site, "/"), &site, &mut Said::default()).unwrap();
    let html = html.as_ref();
    assert!(html.contains(r#"<link rel="stylesheet" href="/look.css"><link rel="stylesheet" href="/notebook.css">"#));
}

#[test]
fn no_page_of_the_theme_runs_script() {
    let site = panels();
    for tokens in [&[][..], &[("layout", "panels")][..]] {
        let html = doodle(tokens).render(page(&site, "/"), &site, &mut Said::default()).unwrap();
        let html = html.as_ref().to_ascii_lowercase();
        assert!(!html.contains("<script") && !html.contains("javascript:") && !html.contains(" style="), "{html}");
    }
}

#[test]
fn a_token_changes_the_identity_and_the_theme_has_a_name_of_its_own() {
    let plain = doodle(&[]);
    assert_ne!(plain.identity(), doodle(&[("layout", "panels")]).identity());
    assert_eq!(plain.name(), "ink:theme-doodle");
}

#[test]
fn a_token_the_theme_does_not_declare_or_a_word_it_does_not_take_is_refused_naming_the_theme() {
    let unknown = Tokens::read([("look", "quiet")]).unwrap_err();
    assert_eq!(
        unknown,
        Refused::Unknown { theme: "ink:theme-doodle", token: "look".to_owned(), known: vec!["navigation", "layout"] }
    );
    let invalid = Tokens::read([("layout", "wall")]).unwrap_err();
    assert_eq!(
        invalid,
        Refused::Invalid {
            theme: "ink:theme-doodle",
            token: "layout",
            value: "wall".to_owned(),
            accepted: vec!["page", "panels"]
        }
    );
    let declared: Vec<_> = Tokens::declared().iter().map(|token| (token.name, token.default)).collect();
    assert_eq!(declared, [("navigation", "header"), ("layout", "page")]);
}
