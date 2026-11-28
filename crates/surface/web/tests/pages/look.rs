//! The dashboard's look: every file its pages borrow is served and drawn, every page names them,
//! the navigation is one landmark with one current tab, every mark is hidden from a reader, and
//! the text colours the stylesheet sets meet the contrast the decision promises.

use super::structure::Structure;
use super::{Fixtures, Pageable};
use token::{Colour, Rgb};
use uses_ink_web::view::{Account, SignIn};
use uses_ink_web::{Asset, Medium, Paint, Reply, Wobble};

/// A colour with the contrast it makes against another, by WCAG 2's formula.
struct Shade(Rgb);

impl Shade {
    fn luminance(&self) -> f64 {
        let Rgb(r, g, b) = self.0;
        let linear = |channel: u8| {
            let c = f64::from(channel) / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    fn against(&self, ground: &Self) -> f64 {
        let (a, b) = (self.luminance(), ground.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

impl From<Colour> for Shade {
    fn from(colour: Colour) -> Self {
        Self(colour.rgb())
    }
}

#[test]
fn every_page_names_every_file_it_borrows_and_each_is_served() {
    for (name, page) in Fixtures::pages() {
        for asset in Asset::ALL {
            // a signed-out page has no account tab, and so no face
            if asset == Asset::Face && !page.contains("href=\"/account\"") {
                continue;
            }
            // the flag is a figure of the hello of a site's page alone
            if asset == Asset::Flag && !page.contains("class=\"look-hello\"") {
                continue;
            }
            assert!(page.contains(asset.path()), "{name}: {}", asset.path());
        }
    }
    for asset in Asset::ALL {
        let bytes = asset.bytes();
        assert!(!bytes.is_empty(), "{}", asset.path());
        match asset.medium() {
            Medium::Font => assert!(bytes.starts_with(b"wOF2"), "{} is woff2", asset.path()),
            Medium::Image => assert!(String::from_utf8_lossy(&bytes).contains("<svg"), "{} is an svg", asset.path()),
            _ => assert!(String::from_utf8_lossy(&bytes).contains(":root"), "{} holds the tokens", asset.path()),
        }
        assert_eq!(Asset::named(asset.file()), Some(asset), "{} is found by its name", asset.path());
    }
}

#[test]
fn the_strokes_are_drawn_the_same_every_time_and_the_three_hands_differ() {
    let drawn: Vec<Vec<u8>> =
        [Asset::Outline(uses_ink_web::Wobble::First), Asset::Outline(uses_ink_web::Wobble::Second)]
            .iter()
            .map(|asset| asset.bytes().into_owned())
            .collect();
    assert_eq!(drawn[0], Asset::Outline(uses_ink_web::Wobble::First).bytes().into_owned());
    assert_ne!(drawn[0], drawn[1]);
}

#[test]
fn a_patch_is_a_small_rectangle_of_its_own_paint_drawn_the_same_every_time_and_differently_by_each_hand() {
    let patch =
        |paint: Paint, wobble: Wobble| String::from_utf8(Asset::Patch(paint, wobble).bytes().into_owned()).unwrap();
    for paint in [Paint::Bucket, Paint::Sky, Paint::Mint, Paint::Pink, Paint::Cloud] {
        let first = patch(paint, Wobble::First);
        assert!(
            first.contains(&format!("fill=\"{}\"", paint.colour().rgb())),
            "{paint:?} is painted in its own colour"
        );
        assert!(first.contains("viewBox=\"0 0 96 64\""), "{paint:?} is the patch the stylesheet slices");
        assert_eq!(first, patch(paint, Wobble::First), "{paint:?} is drawn the same every time");
        assert_ne!(first, patch(paint, Wobble::Second), "{paint:?} has two hands");
        assert_ne!(patch(paint, Wobble::Second), patch(paint, Wobble::Third), "{paint:?} has three hands");
    }
}

#[test]
fn the_policy_lets_the_page_load_its_faces_and_its_strokes_from_itself_and_nothing_else() {
    let csp =
        Reply::<super::routing::Replay>::HEADERS.iter().find(|(name, _)| *name == "content-security-policy").unwrap().1;
    assert!(
        csp.contains("font-src 'self'")
            && csp.contains("img-src 'self'")
            && csp.contains("style-src 'self' 'unsafe-inline'"),
        "{csp}"
    );
    assert!(
        csp.contains("default-src 'none'") && !csp.contains("data:") && !csp.contains("script-src 'unsafe-inline'"),
        "{csp}"
    );
}

#[test]
fn the_navigation_is_one_named_landmark_with_at_most_one_current_tab_and_every_mark_is_hidden() {
    for (name, page) in Fixtures::pages() {
        let structure = Structure(&page);
        assert_eq!(structure.tags("nav").len(), 1, "{name}: one nav");
        assert!(structure.tags("nav")[0].contains("aria-label=\"Screens\""), "{name}: the nav has a name");
        assert!(
            structure.tags("a").iter().filter(|tag| tag.contains("aria-current")).count() <= 1,
            "{name}: at most one current tab"
        );
        assert_eq!(structure.tags("main").len(), 1, "{name}: one main");
        assert_eq!(structure.tags("header").len(), 1, "{name}: one banner");
        for img in structure.tags("img") {
            assert!(img.contains("alt=\"\""), "{name}: a mark has no description: {img}");
        }
        for svg in structure.tags("svg") {
            assert!(svg.contains("aria-hidden=\"true\""), "{name}: a drawn mark is hidden: {svg}");
        }
    }
    let account = Account::new(Fixtures::at("2026-11-01T12:00:00Z"), vec![]).page();
    assert_eq!(
        Structure(&account).tags("a").iter().filter(|tag| tag.contains("aria-current")).count(),
        1,
        "the account page marks its own tab"
    );
    let signin = SignIn::new().page();
    assert_eq!(Structure(&signin).tags("a").iter().filter(|tag| tag.contains("aria-current")).count(), 0);
}

/// The stylesheet as the pages carry it, read as rules: each leaf block's declarations. What a rule
/// sets is read from the sheet itself, so a ground added to it is judged without the test knowing.
struct Rules(Vec<Vec<(String, String)>>);

impl Rules {
    fn of(page: &str) -> Self {
        let open = page.find("<style").unwrap();
        let from = open + page[open..].find('>').unwrap() + 1;
        let css = &page[from..from + page[from..].find("</style>").unwrap()];
        let (mut rules, mut depth, mut start) = (Vec::new(), 0_usize, 0_usize);
        for (at, c) in css.char_indices() {
            match c {
                '{' => {
                    depth += 1;
                    start = at + 1;
                }
                '}' => {
                    // a block that holds no block is a rule; one that holds blocks is only their frame
                    if css[start..at].find('{').is_none() && depth > 0 {
                        rules.push(Self::declarations(&css[start..at]));
                    }
                    depth = depth.saturating_sub(1);
                    start = at + 1;
                }
                _ => {}
            }
        }
        Self(rules)
    }

    fn declarations(body: &str) -> Vec<(String, String)> {
        body.split(';')
            .filter_map(|declaration| declaration.split_once(':'))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect()
    }

    /// The palette colours named by `var(--name)` in `value`, in order.
    fn colours(value: &str) -> Vec<Colour> {
        value
            .split("var(--")
            .skip(1)
            .filter_map(|rest| {
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
                Colour::ALL.iter().find(|colour| colour.name() == name).copied()
            })
            .collect()
    }

    /// What `property` is set to in `rule`, as palette colours.
    fn set(rule: &[(String, String)], property: &str) -> Vec<Colour> {
        rule.iter().filter(|(name, _)| name == property).flat_map(|(_, value)| Self::colours(value)).collect()
    }

    /// Every colour the sheet puts under text: a background, or the fill a box lays behind itself.
    fn grounds(&self) -> Vec<Colour> {
        let mut found: Vec<Colour> = self
            .0
            .iter()
            .flat_map(|rule| {
                ["background", "background-color", "--fill"].into_iter().flat_map(|property| Self::set(rule, property))
            })
            .collect();
        found.sort_by_key(|colour| colour.name());
        found.dedup();
        found
    }

    /// Where `text` is set on its own ground in one rule: the pairs a reader meets together.
    fn pairs(&self, text: Colour) -> Vec<(Colour, Colour)> {
        self.0
            .iter()
            .filter(|rule| Self::set(rule, "color").contains(&text))
            .flat_map(|rule| {
                let grounds = Self::set(rule, "background");
                grounds.into_iter().map(move |ground| (text, ground))
            })
            .collect()
    }
}

#[test]
fn the_text_colours_the_sheet_sets_meet_aa_on_the_grounds_they_sit_on() {
    let sheet = Rules::of(&SignIn::new().page());
    let grounds = sheet.grounds();
    // the sheet was read: the paper and the fills of the paint box are there
    for ground in [Colour::Paper, Colour::Bucket, Colour::Mint, Colour::Sky] {
        assert!(grounds.contains(&ground), "the sheet sets {} as a ground: {grounds:?}", ground.name());
    }
    // the default text is ink, and ink is read on every ground the sheet sets
    for ground in &grounds {
        let ratio = Shade::from(Colour::Ink).against(&Shade::from(*ground));
        assert!(ratio >= 4.5, "ink on {}: {ratio}", ground.name());
    }
    // a colour the sheet sets as text meets AA on the ground its own rule gives it
    let mut judged = 0;
    for text in [Colour::Ink, Colour::Pencil, Colour::Pen] {
        for (text, ground) in sheet.pairs(text) {
            let ratio = Shade::from(text).against(&Shade::from(ground));
            assert!(ratio >= 4.5, "{} on {}: {ratio}", text.name(), ground.name());
            judged += 1;
        }
    }
    assert!(judged >= 4, "the sheet sets text on its own grounds in several rules: {judged}");
    // pencil is set on paper, and the red pen is text only on paper: on a fill it is not readable,
    // so the sheet must never set it on one
    let pen = Shade::from(Colour::Pen).against(&Shade::from(Colour::Paper));
    assert!(pen >= 4.5, "pen on paper: {pen}");
    assert!(
        Shade::from(Colour::Pen).against(&Shade::from(Colour::Pink)) < 4.5,
        "the rule above is why red stays off pink"
    );
    assert!(sheet.pairs(Colour::Pen).iter().all(|(_, ground)| *ground == Colour::Paper), "pen only on paper");
}

#[test]
fn the_served_tokens_set_every_colour_and_face_the_sheet_reads_to_its_own_value() {
    let css = String::from_utf8(Asset::Tokens.bytes().into_owned()).unwrap();
    for colour in Colour::ALL {
        assert!(css.contains(&format!("--{}: {};", colour.name(), colour.rgb())), "--{}", colour.name());
    }
    for face in token::Face::ALL {
        assert!(css.contains(&format!("--{}:", face.name())), "--{}", face.name());
    }
}

// a corner of the small frame leaves a side of at least 48 px to stretch, and the big one 400
const _: () = assert!(Asset::LITTLE - 2 * 12 >= 48 && Asset::SQUARE - 2 * 12 >= 400);

/// The sheet as a page carries it, with every space squeezed out so a property is found by its text.
struct Sheet(String);

impl Sheet {
    fn read() -> Self {
        let page = SignIn::new().page();
        let start = page.find("<style>").unwrap() + "<style>".len();
        let end = page[start..].find("</style>").unwrap() + start;
        Self(page[start..end].split_whitespace().collect::<String>())
    }

    /// The body of the first rule whose selector holds `selector`.
    fn rule(&self, selector: &str) -> &str {
        let at = self.0.find(selector).unwrap();
        let open = self.0[at..].find('{').unwrap() + at + 1;
        &self.0[open..open + self.0[open..].find('}').unwrap()]
    }
}

#[test]
fn the_frames_keep_their_corners_and_stretch_only_their_sides_with_no_gap_in_a_line() {
    let sheet = Sheet::read();
    let frame = sheet.rule(".look-page::after,");
    // the corners are cut at the width they are drawn at, so they are never scaled
    assert!(frame.contains("border-image-slice:12;") && frame.contains("border-image-width:12px;"), "{frame}");
    assert!(frame.contains("border-image-repeat:stretch"), "{frame}");
    let small = sheet.rule("input[type=\"text\"],");
    assert!(small.contains("outline-small.svg") && small.contains("border-image-slice:12;"), "{small}");
    // a line stretched along its length keeps its pixels only when it is not snapped to the grid; the
    // mark and the flag are figures, drawn at their size and never stretched
    for asset in Asset::ALL
        .into_iter()
        .filter(|asset| asset.medium() == Medium::Image && !matches!(asset, Asset::Mark | Asset::Flag))
    {
        let svg = String::from_utf8(asset.bytes().into_owned()).unwrap();
        assert!(!svg.contains("crispEdges"), "{} would lose rows of a stretched line", asset.path());
    }
}

#[test]
fn the_tabs_and_buttons_are_lowercase_like_the_mocks_and_a_phone_gets_stacked_rows_not_a_table_to_scroll() {
    let sheet = Sheet::read();
    let case = sheet.rule(".look-tab,.look-open,");
    assert!(case.contains("text-transform:lowercase"), "{case}");
    let phone = &sheet.0[sheet.0.find("(max-width:40rem)").unwrap()..];
    let phone = &phone[..phone.find("(max-width:61.25rem)").unwrap()];
    assert!(phone.contains("tr{display:flex;") && phone.contains("table,tbody,tr{display:block;"), "{phone}");
}

#[test]
fn a_signed_out_page_offers_no_account_tab_and_a_way_to_sign_in() {
    let page = SignIn::new().page();
    assert!(!page.contains("href=\"/account\""), "no account to open: {page}");
    assert!(Structure(&page).tags("a").iter().any(|tag| tag.contains("href=\"/signin\"")), "{page}");
}
