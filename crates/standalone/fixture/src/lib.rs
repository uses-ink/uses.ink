//! The fixture harness: every golden of a crate's `fixture/` directory compared through `insta`,
//! failing loudly (docs/conventions.md, Tests).
//!
//! [`files`] runs each `<name>.<extension>` input through a closure; [`cases`] takes outputs
//! built in code. Either way the output named `name` is compared with `<name>.snap`, and the run
//! fails, listing every reason at once, when:
//!
//! - there is nothing to compare (an empty suite);
//! - an input has no golden (outside update mode);
//! - a golden has no input, or a stray `.snap.new` or `.pending-snap` lies beside them;
//! - an output differs from its golden (insta prints the diff);
//! - in update mode (`INSTA_UPDATE=always` or `=new`), a golden was written: the run lists
//!   which, so an update never passes unnoticed. Read them, then run again without it.
//!   `always` also writes again a golden whose body is right, so its header (`source`,
//!   `input_file`) is the current one: that is how a stale header is refreshed, and
//!   `cargo xtask check lint` fails on a stale one.
//!
//! [`corpus`] generates the inputs benchmarks read. With the `origin` feature, `origin::Origin`
//! writes a small git repository for the tests that fetch.
//!
//! A directory is relative to the crate under test, which is where cargo and nextest run its
//! tests (and what the wasm32-wasip2 runner maps to `/`).
//!
//! ```no_run
//! #[test]
//! fn fixtures() {
//!     uses_ink_fixture::files("fixture", "md", |_path, bytes| String::from_utf8_lossy(bytes).to_uppercase());
//! }
//! ```

pub mod corpus;
#[cfg(feature = "origin")]
pub mod origin;

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// The extension of a golden.
const GOLDEN: &str = "snap";

/// Files insta leaves while an update waits for review.
const PENDING: &[&str] = &[".snap.new", ".pending-snap"];

/// Runs every `<name>.<extension>` file in `dir` through `render` (given its path and bytes) and
/// compares the output with `<name>.snap`. Panics with every failure listed.
pub fn files(dir: impl AsRef<Path>, extension: &str, mut render: impl FnMut(&Path, &[u8]) -> String) {
    let mut suite = Suite::new(dir.as_ref());
    for path in suite.entries() {
        let Some(name) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(extension)) else {
            continue;
        };
        let Some(name) = name.strip_suffix('.').filter(|name| !name.is_empty()) else { continue };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let output = render(&path, &bytes);
                suite.compare(name, Some(&path), &output);
            }
            Err(source) => suite.failures.push(Failure::Read { path: path.clone(), source }),
        }
    }
    suite.finish();
}

/// Compares each named output built in code with `<name>.snap` in `dir`. Panics with every
/// failure listed.
pub fn cases<N: AsRef<str>>(dir: impl AsRef<Path>, cases: impl IntoIterator<Item = (N, String)>) {
    let mut suite = Suite::new(dir.as_ref());
    for (name, output) in cases {
        suite.compare(name.as_ref(), None, &output);
    }
    suite.finish();
}

/// One run over a fixture directory.
#[derive(Debug)]
struct Suite {
    /// The directory, absolute.
    dir: PathBuf,
    update: bool,
    /// Set by `INSTA_UPDATE=always`: a golden whose body is right is written again, so its header
    /// is the one the harness writes now (insta leaves the file alone when the body matches).
    always: bool,
    /// The names compared so far.
    names: Vec<String>,
    failures: Vec<Failure>,
}

impl Suite {
    fn new(dir: &Path) -> Self {
        let mode = std::env::var("INSTA_UPDATE").unwrap_or_default();
        let update = matches!(mode.as_str(), "always" | "new");
        let always = mode == "always";
        let mut failures = Vec::new();
        let dir = match std::env::current_dir() {
            Ok(here) => here.join(dir),
            Err(source) => {
                failures.push(Failure::Read { path: PathBuf::from("."), source });
                dir.to_path_buf()
            }
        };
        let mut suite = Self { dir, update, always, names: Vec::new(), failures };
        let pending: Vec<PathBuf> = suite
            .entries()
            .into_iter()
            .filter(|path| path.to_str().is_some_and(|p| PENDING.iter().any(|suffix| p.ends_with(suffix))))
            .collect();
        suite.failures.extend(pending.into_iter().map(Failure::Pending));
        suite
    }

    /// The files in the directory, sorted; a directory that cannot be read is a failure.
    fn entries(&mut self) -> Vec<PathBuf> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(source) => {
                self.failures.push(Failure::Read { path: self.dir.clone(), source });
                return Vec::new();
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) if entry.file_type().is_ok_and(|kind| kind.is_file()) => paths.push(entry.path()),
                Ok(_) => {}
                Err(source) => self.failures.push(Failure::Read { path: self.dir.clone(), source }),
            }
        }
        paths.sort();
        paths
    }

    fn golden(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.{GOLDEN}"))
    }

    /// In `INSTA_UPDATE=always`, deletes a golden whose body is already `output`, so that insta
    /// writes it again with the current header. A body that differs is left for insta to diff.
    fn refresh_header(&mut self, golden: &Path, output: &str) {
        if !self.always || !Written::has_body(golden, output) {
            return;
        }
        if let Err(source) = std::fs::remove_file(golden) {
            self.failures.push(Failure::Read { path: golden.to_path_buf(), source });
        }
    }

    /// Compares `output` with the golden of `name` through insta.
    fn compare(&mut self, name: &str, input: Option<&Path>, output: &str) {
        if self.names.iter().any(|n| n == name) {
            self.failures.push(Failure::Twice(name.to_owned()));
            return;
        }
        self.names.push(name.to_owned());
        let golden = self.golden(name);
        if !self.update && !golden.is_file() {
            self.failures.push(Failure::Missing(golden));
            return;
        }
        let before = Written::of(&golden);
        self.refresh_header(&golden, output);
        let mut settings = insta::Settings::clone_current();
        settings.set_snapshot_path(&self.dir);
        settings.set_prepend_module_to_snapshot(false);
        settings.set_omit_expression(true);
        settings.remove_snapshot_suffix();
        if let Some(input) = input {
            settings.set_input_file(input);
        }
        // insta prints the diff and panics on a difference; the panic is one failure of many.
        let same = catch_unwind(AssertUnwindSafe(|| settings.bind(|| insta::assert_snapshot!(name, output))));
        if same.is_err() {
            self.failures.push(Failure::Differs(golden.clone()));
        }
        if self.update && Written::of(&golden) != before {
            self.failures.push(Failure::Updated(golden));
        }
    }

    /// Checks for goldens without an input and for an empty suite, then panics if anything
    /// failed.
    fn finish(mut self) {
        let orphans: Vec<PathBuf> = self
            .entries()
            .into_iter()
            .filter(|path| path.extension().is_some_and(|e| e == GOLDEN))
            .filter(|path| {
                let name = path.file_stem().and_then(|n| n.to_str());
                !name.is_some_and(|name| self.names.iter().any(|n| n == name))
            })
            .collect();
        self.failures.extend(orphans.into_iter().map(Failure::Orphan));
        if self.names.is_empty() {
            self.failures.push(Failure::Empty(self.dir.clone()));
        }
        assert!(self.failures.is_empty(), "{}", Report(&self.failures));
    }
}

/// What is on disk for a golden: its bytes, and whether insta left a pending `.snap.new` for it.
#[derive(Debug, PartialEq, Eq)]
struct Written {
    golden: Option<Vec<u8>>,
    pending: Option<Vec<u8>>,
}

impl Written {
    /// Whether the golden's text after its header is `output`, as insta compares them: line
    /// endings and trailing whitespace do not count.
    fn has_body(golden: &Path, output: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(golden) else { return false };
        let Some(rest) = text.strip_prefix("---\n") else { return false };
        let Some((_, body)) = rest.split_once("\n---\n") else { return false };
        body.replace("\r\n", "\n").trim_end() == output.replace("\r\n", "\n").trim_end()
    }

    fn of(golden: &Path) -> Self {
        let pending = golden.with_extension("snap.new");
        Self { golden: std::fs::read(golden).ok(), pending: std::fs::read(pending).ok() }
    }
}

/// One reason a fixture run fails.
#[derive(Debug)]
enum Failure {
    /// Nothing was compared.
    Empty(PathBuf),
    /// An output with no golden, outside update mode.
    Missing(PathBuf),
    /// A golden with no input or case.
    Orphan(PathBuf),
    /// An update waiting for review.
    Pending(PathBuf),
    /// Two outputs with one name.
    Twice(String),
    /// An output that differs from its golden.
    Differs(PathBuf),
    /// A golden written in update mode.
    Updated(PathBuf),
    /// A file or directory that could not be read.
    Read { path: PathBuf, source: std::io::Error },
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty(dir) => write!(out, "{}: no inputs, so nothing was compared", dir.display()),
            Self::Missing(golden) => {
                write!(out, "{}: no golden; write it with INSTA_UPDATE=new and read it", golden.display())
            }
            Self::Orphan(golden) => write!(out, "{}: a golden without an input", golden.display()),
            Self::Pending(path) => {
                write!(out, "{}: an update waiting for review; accept or delete it", path.display())
            }
            Self::Twice(name) => write!(out, "`{name}`: two outputs share the name"),
            Self::Differs(golden) => write!(out, "{}: the output differs (diff above)", golden.display()),
            Self::Updated(golden) => {
                write!(out, "{}: written in update mode; read it, then run without INSTA_UPDATE", golden.display())
            }
            Self::Read { path, source } => write!(out, "{}: cannot be read: {source}", path.display()),
        }
    }
}

/// Every failure of a run, a line each.
struct Report<'a>(&'a [Failure]);

impl fmt::Display for Report<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} fixture failure(s):", self.0.len())?;
        self.0.iter().try_for_each(|failure| write!(out, "\n  {failure}"))
    }
}
