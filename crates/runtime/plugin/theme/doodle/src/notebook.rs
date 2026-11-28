//! The files of the doodle look (decisions 0180 and 0360): the stylesheet of the
//! doodle design pass, its faces and the marks the pen drew for it. Every mark is a file that
//! `cargo xtask brand` wrote from `brand/figure.toml`; the stylesheet lays them out with CSS, so a
//! page carries no script and draws itself even where nothing else loads.
//!
//! The classes the markup of the look uses are declared here and given the one rule each needs to
//! be a class; the stylesheet's own rules are `assets/notebook.css`, written after them.

use engine::File;
use model::{MediaType, Route};

unspliced::css! {
    pub(crate) mod hand;

    .panel { display: block; }
    .hero { display: grid; }
    .end { display: flex; }
    .say { margin: 0; }
    .nav { display: flex; }
    .ask { display: grid; }
    .field { display: block; }
    .go { margin: 0; }
    .sr { position: absolute; left: -9999px; }
    .show { margin: 0; }
    .logo { display: inline-block; }
    .made { display: inline-flex; }
}

/// One file of the look: where it is served, what it is and its bytes.
#[derive(Clone, Copy, Debug)]
struct Part {
    route: &'static str,
    media: MediaType,
    bytes: &'static [u8],
}

/// The doodle look's files, as the theme serves them (the notebook of decision 0016).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Notebook;

impl Notebook {
    /// The stylesheet's route, linked after the look's custom properties.
    const SHEET: &'static str = "/notebook.css";
    /// The look's custom properties: the palette, faces and sizes of `token.toml`.
    const LOOK: &'static str = "/look.css";
    /// The stylesheets every page links after the quiet ones, in order.
    pub(crate) const SHEETS: &'static [&'static str] = &[Self::LOOK, Self::SHEET];
    /// The mark drawn before the site's name on a page of panels.
    pub(crate) const LOGO: &'static str = "/marks/logo-open.svg";
    /// The small mark of the signature.
    pub(crate) const MARK: &'static str = "/marks/mark.svg";
    /// Where the engine writes the feed of a site with dated posts.
    pub(crate) const FEED: &'static str = "/feed.xml";

    /// The stylesheet, the marks and the faces, in the order they are listed.
    const PARTS: &'static [Part] = &[
        Part {
            route: "/fonts/gaegu-regular.woff2",
            media: MediaType::Woff2,
            bytes: include_bytes!("../assets/fonts/Gaegu-Regular.woff2"),
        },
        Part {
            route: "/fonts/gaegu-bold.woff2",
            media: MediaType::Woff2,
            bytes: include_bytes!("../assets/fonts/Gaegu-Bold.woff2"),
        },
        Part {
            route: "/fonts/literata.woff2",
            media: MediaType::Woff2,
            bytes: include_bytes!("../assets/fonts/Literata.woff2"),
        },
        Part {
            route: "/fonts/literata-italic.woff2",
            media: MediaType::Woff2,
            bytes: include_bytes!("../assets/fonts/Literata-Italic.woff2"),
        },
        Part {
            route: "/fonts/monaspace-radon.woff2",
            media: MediaType::Woff2,
            bytes: include_bytes!("../assets/fonts/MonaspaceRadon-Regular.woff2"),
        },
        Part { route: "/marks/rule.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/rule.svg") },
        Part {
            route: "/marks/underline-ink.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/underline-ink.svg"),
        },
        Part {
            route: "/marks/underline-pen.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/underline-pen.svg"),
        },
        Part {
            route: "/marks/highlight.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/highlight.svg"),
        },
        Part { route: "/marks/bullet.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/bullet.svg") },
        Part { route: "/marks/circle.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/circle.svg") },
        Part { route: "/marks/frame.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/frame.svg") },
        Part {
            route: "/marks/patch-bucket-1.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-bucket-1.svg"),
        },
        Part {
            route: "/marks/patch-bucket-2.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-bucket-2.svg"),
        },
        Part {
            route: "/marks/patch-sky-1.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-sky-1.svg"),
        },
        Part {
            route: "/marks/patch-sky-2.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-sky-2.svg"),
        },
        Part {
            route: "/marks/patch-mint-1.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-mint-1.svg"),
        },
        Part {
            route: "/marks/patch-mint-2.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-mint-2.svg"),
        },
        Part {
            route: "/marks/patch-pink-1.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-pink-1.svg"),
        },
        Part {
            route: "/marks/patch-pink-2.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/patch-pink-2.svg"),
        },
        Part { route: "/marks/tape.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/tape.svg") },
        Part {
            route: "/marks/arrow-down.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/arrow-down.svg"),
        },
        Part {
            route: "/marks/note-arrow.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../assets/marks/note-arrow.svg"),
        },
        Part { route: "/marks/tick.svg", media: MediaType::Svg, bytes: include_bytes!("../assets/marks/tick.svg") },
        Part {
            route: "/marks/mark.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../../../../../../brand/mark.svg"),
        },
        Part {
            route: "/marks/logo-open.svg",
            media: MediaType::Svg,
            bytes: include_bytes!("../../../../../../brand/logo-open.svg"),
        },
    ];

    /// The stylesheet: the classes of [`hand`], then the rules of `assets/notebook.css`.
    fn sheet() -> Vec<u8> {
        let rules = include_str!("../assets/notebook.css");
        format!("{}\n{rules}", hand::SHEET.text()).into_bytes()
    }

    /// Every file of the look: its custom properties, its stylesheet, its faces and its marks. A
    /// route that does not parse is a bug in the list above and is left out; a test holds the
    /// list to its routes.
    pub(crate) fn files() -> Vec<File> {
        let look = Self::LOOK.parse::<Route>().ok().map(|route| File {
            route,
            media: MediaType::Css,
            bytes: token::Look::Doodle.css().as_bytes().to_vec(),
        });
        let sheet =
            Self::SHEET.parse::<Route>().ok().map(|route| File { route, media: MediaType::Css, bytes: Self::sheet() });
        let parts = Self::PARTS.iter().filter_map(|part| {
            part.route.parse::<Route>().ok().map(|route| File { route, media: part.media, bytes: part.bytes.to_vec() })
        });
        look.into_iter().chain(sheet).chain(parts).collect()
    }
}

#[cfg(test)]
mod test {
    use super::Notebook;

    #[test]
    fn every_part_of_the_look_has_a_route_and_bytes() {
        let files = Notebook::files();
        assert_eq!(files.len(), Notebook::PARTS.len() + 2, "a route of the look does not parse");
        assert!(files.iter().all(|file| !file.bytes.is_empty()));
    }
}
