//! The plan the task hands the browser's driver, `tools/shoot/shoot.mjs`, as JSON.

use std::path::{Path, PathBuf};

use self::Act::{Focus, Hover, Press};

use serde::Serialize;

use super::fault::Fault;

/// One page to take a picture of, at every width.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Shot {
    /// The picture's name: `<name>-<width>.png`.
    pub(crate) name: String,
    /// Where the browser loads it.
    pub(crate) url: String,
    /// The name of the sign-in the page is drawn after, if any.
    pub(crate) login: Option<String>,
    /// The status the page answers with: 200 unless it is an error page that is looked at.
    pub(crate) status: u16,
    /// Elements to put in a state and take a close picture of.
    pub(crate) states: Vec<State>,
    /// Milliseconds to wait after the load before the picture at rest: a page that draws itself in
    /// inside an image has no signal to wait for.
    pub(crate) settle: u32,
    /// Moments after the page loads, in milliseconds, at which the page is taken as it is
    /// then, with motion on.
    pub(crate) motion: Vec<u32>,
    /// Whether the log lists the box and the type size of every element worth comparing, to read
    /// the numbers of a layout beside another's.
    pub(crate) boxes: bool,
}

impl Shot {
    /// A page with no state and no motion: one picture at rest.
    pub(crate) fn at(name: String, url: String) -> Self {
        Self { name, url, login: None, status: 200, states: Vec::new(), settle: 0, motion: Vec::new(), boxes: false }
    }

    /// This page, also taken in `states`.
    #[must_use]
    pub(crate) fn seen(mut self, states: &[State]) -> Self {
        self.states = states.to_vec();
        self
    }

    /// This page, waited for `settle` milliseconds before its picture at rest.
    #[must_use]
    pub(crate) fn settled(mut self, settle: u32) -> Self {
        self.settle = settle;
        self
    }

    /// This page, with the boxes of its elements listed in the log.
    #[must_use]
    pub(crate) const fn boxed(mut self) -> Self {
        self.boxes = true;
        self
    }

    /// This page, also taken at `moments` after it loads.
    #[must_use]
    pub(crate) fn moving(mut self, moments: &[u32]) -> Self {
        self.motion = moments.to_vec();
        self
    }
}

/// What the driver does to an element before it takes the picture of it.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Act {
    /// The pointer rests on it.
    Hover,
    /// The pointer rests on it with the button down.
    Press,
    /// The keyboard reaches it, so its focus ring shows.
    Focus,
}

/// One element in one state: a close picture of it, with motion on, after a wait.
#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct State {
    /// The suffix of the picture's name.
    pub(crate) name: &'static str,
    /// The first element this CSS selector matches; none is an error.
    pub(crate) selector: &'static str,
    /// What is done to it.
    pub(crate) act: Act,
    /// How long after the act, in milliseconds, the picture is taken.
    pub(crate) wait: u32,
}

impl State {
    /// `selector` after `act`, taken `wait` milliseconds later, named `name`.
    pub(crate) const fn new(name: &'static str, selector: &'static str, act: Act, wait: u32) -> Self {
        Self { name, selector, act, wait }
    }
}

/// A sign-in the driver does once, in a browser of its own, and keeps the session of.
#[derive(Debug, Serialize)]
pub(crate) struct Login {
    /// What shots call it.
    pub(crate) name: String,
    /// The link, opened and confirmed with its button.
    pub(crate) url: String,
}

/// A folder the driver serves itself, for what `ink serve` does not serve: the mock.
#[derive(Debug, Serialize)]
pub(crate) struct Static {
    /// The folder.
    pub(crate) root: PathBuf,
    /// The loopback port.
    pub(crate) port: u16,
}

/// What a run adds to its shots: a folder the driver serves, and the sign-ins the shots refer to.
#[derive(Debug, Default)]
pub(crate) struct Setting {
    /// A folder to serve for the shots, if any.
    pub(crate) serve: Option<Static>,
    /// The sign-ins.
    pub(crate) logins: Vec<Login>,
}

/// What the driver is asked: the pictures, or only whether a browser starts.
#[derive(Debug, Serialize)]
pub(crate) struct Plan {
    /// True to start the browser, draw one page and say nothing else.
    pub(crate) probe: bool,
    /// Where the pictures are written.
    pub(crate) out: PathBuf,
    /// The viewport widths.
    pub(crate) widths: Vec<u32>,
    /// The pages.
    pub(crate) shots: Vec<Shot>,
    /// A folder to serve for the shots, if any.
    pub(crate) serve: Option<Static>,
    /// The sign-ins the shots refer to.
    pub(crate) logins: Vec<Login>,
}

impl Plan {
    /// Writes it to `path`, and the folder above it.
    pub(crate) fn write(&self, path: &Path) -> Result<(), Fault> {
        let file = |source| Fault::File { path: path.to_path_buf(), source };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(file)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(Fault::Plan)?;
        std::fs::write(path, json).map_err(file)
    }
}

/// The states looked at, by page.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Looks;

impl Looks {
    /// A tab, the build button and the link out of the dashboard's site page.
    pub(crate) const SITE: [State; 11] = [
        State::new("tab-early", "nav[aria-label=Screens] li:nth-child(2) a", Hover, 50),
        State::new("tab-hover", "nav[aria-label=Screens] li:nth-child(2) a", Hover, 400),
        State::new("tab-focus", "nav[aria-label=Screens] li:nth-child(3) a", Focus, 400),
        State::new("build-hover", "main button:text-is(\"Build now\")", Hover, 400),
        State::new("build-press", "main button:text-is(\"Build now\")", Press, 400),
        State::new("build-focus", "main button:text-is(\"Build now\")", Focus, 400),
        State::new("open-hover", "main a:text-is(\"Open it\")", Hover, 400),
        State::new("open-press", "main a:text-is(\"Open it\")", Press, 400),
        State::new("open-focus", "main a:text-is(\"Open it\")", Focus, 400),
        State::new("link-hover", "main p a[href^=http]", Hover, 400),
        State::new("link-focus", "main p a[href^=http]", Focus, 400),
    ];

    /// A filter button and a link row of the deploys page.
    pub(crate) const DEPLOYS: [State; 3] = [
        State::new("button-hover", "main button", Hover, 400),
        State::new("button-press", "main button", Press, 400),
        State::new("button-focus", "main button", Focus, 400),
    ];

    /// A field, and the buttons beside it.
    pub(crate) const SETTINGS: [State; 4] = [
        State::new("field-focus", "main input[type=text]", Focus, 400),
        State::new("button-hover", "main button", Hover, 400),
        State::new("button-press", "main button", Press, 400),
        State::new("button-focus", "main button", Focus, 400),
    ];

    /// The landing's address field and its yellow button.
    pub(crate) const LANDING: [State; 4] = [
        State::new("go-hover", ".hand-go", Hover, 400),
        State::new("go-press", ".hand-go", Press, 400),
        State::new("go-focus", ".hand-go", Focus, 400),
        State::new("field-focus", ".hand-field input", Focus, 400),
    ];

    /// Milliseconds the landing takes to draw itself, with a margin: its picture at rest is taken after.
    pub(crate) const DRAWN: u32 = 7000;

    /// Milliseconds after the landing loads at which its picture is taken: before anything is
    /// drawn, as the first strokes land, through the middle, and when it is done.
    pub(crate) const MOMENTS: [u32; 7] = [0, 300, 700, 1200, 1800, 2600, 4200];

    /// A link of the docs home page, caught as the highlighter grows and when it is done, and
    /// the header's.
    pub(crate) const HOME: [State; 4] = [
        State::new("link-early", "article a:not(.quiet-anchor)", Hover, 70),
        State::new("link-hover", "article a:not(.quiet-anchor)", Hover, 400),
        State::new("link-focus", "article a:not(.quiet-anchor)", Focus, 400),
        State::new("nav-hover", ".quiet-head nav a", Hover, 400),
    ];

    /// The pager and the sidebar of a docs post.
    pub(crate) const POST: [State; 3] = [
        State::new("pager-hover", ".quiet-pager a", Hover, 400),
        State::new("pager-focus", ".quiet-pager a", Focus, 400),
        State::new("side-hover", ".quiet-side a", Hover, 400),
    ];
}
