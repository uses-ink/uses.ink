//! The rule over goldens: the header of every `.snap` is the one the fixture harness writes now,
//! and what it names still exists. A golden is written by insta with a header of `source` (the
//! test file) and, for a golden of an input file, `input_file`, both relative to the workspace
//! root. A header from before that form (a crate-relative path, an `assertion_line`, an
//! `expression`) or one that names a file that is gone is stale: the test it came from moved or
//! was deleted. `INSTA_UPDATE=always` writes a golden with the current header again (docs/workflow.md).

use std::fmt;
use std::path::{Path, PathBuf};

use crate::layout::model::Workspace;
use crate::layout::{Problem, Problems, Rule};

/// The headers of every golden in the tree.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Goldens;

/// Why a golden's header is stale, or the golden has no test.
#[derive(Debug)]
pub(crate) enum Flaw {
    /// The file cannot be read.
    Unread(std::io::Error),
    /// The file does not open with an insta header.
    Headerless,
    /// A key the current form does not write.
    Key(String),
    /// A header with no `source`.
    Sourceless,
    /// A `source` that is not a Rust file relative to the workspace root.
    Source(String),
    /// An `input_file` that is not a file beside the golden with its name: nothing reads this
    /// golden any more, or it was written before the path was relative to the root.
    Input(String),
}

impl fmt::Display for Flaw {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unread(source) => write!(out, "cannot be read: {source}"),
            Self::Headerless => write!(out, "has no insta header ({})", Goldens::HINT),
            Self::Key(key) => {
                write!(out, "has a header key `{key}` the current form does not write ({})", Goldens::HINT)
            }
            Self::Sourceless => write!(out, "has a header without `source` ({})", Goldens::HINT),
            Self::Source(found) => {
                write!(
                    out,
                    "names `{found}` as its source, which is no Rust file of the workspace: the test moved or is gone ({})",
                    Goldens::HINT
                )
            }
            Self::Input(found) => {
                write!(
                    out,
                    "names `{found}` as its input, which is not a file beside it: a golden no test reads ({})",
                    Goldens::HINT
                )
            }
        }
    }
}

impl std::error::Error for Flaw {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unread(source) => Some(source),
            _ => None,
        }
    }
}

impl Goldens {
    /// The extension of a golden.
    const EXTENSION: &'static str = "snap";

    /// What to do about a stale header.
    const HINT: &'static str = "refresh it with `farm bless`, or delete the golden if no test reads it";

    /// What is wrong with the golden at `path` holding `text`, where `exists` says whether a path
    /// relative to the root is a file.
    pub(crate) fn flaw(path: &Path, text: &str, exists: impl Fn(&Path) -> bool) -> Option<Flaw> {
        let Some(header) = text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")).map(|(h, _)| h)
        else {
            return Some(Flaw::Headerless);
        };
        let mut source = None;
        let mut input = None;
        for line in header.lines() {
            match line.split_once(": ") {
                Some(("source", value)) => source = Some(value),
                Some(("input_file", value)) => input = Some(value),
                _ => return Some(Flaw::Key(line.split(':').next().unwrap_or(line).to_owned())),
            }
        }
        let Some(source) = source else { return Some(Flaw::Sourceless) };
        if Path::new(source).extension().is_none_or(|e| e != "rs") || !exists(Path::new(source)) {
            return Some(Flaw::Source(source.to_owned()));
        }
        let beside = |input: &str| {
            let input = Path::new(input);
            input.parent() == path.parent() && input.file_stem() == path.file_stem() && exists(input)
        };
        input.filter(|input| !beside(input)).map(|input| Flaw::Input(input.to_owned()))
    }
}

impl Rule for Goldens {
    const NAME: &'static str = "goldens";

    fn check(&self, workspace: &Workspace, problems: &mut Problems) {
        let files: std::collections::BTreeSet<&PathBuf> = workspace.entries.iter().collect();
        for path in workspace.entries.iter().filter(|p| p.extension().is_some_and(|e| e == Self::EXTENSION)) {
            let flaw = match std::fs::read_to_string(workspace.root.join(path)) {
                Ok(text) => Self::flaw(path, &text, |file| files.contains(&file.to_path_buf())),
                Err(source) => Some(Flaw::Unread(source)),
            };
            if let Some(flaw) = flaw {
                problems.push(Problem::Golden { path: path.clone(), flaw });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &str = "crates/a/fixture/x.snap";

    fn flaw(text: &str) -> Option<Flaw> {
        let files = ["crates/a/tests/fixture.rs", "crates/a/fixture/x.toml"];
        Goldens::flaw(Path::new(GOLDEN), text, |path| files.iter().any(|f| Path::new(f) == path))
    }

    #[test]
    fn the_current_form_is_clean() {
        assert!(flaw("---\nsource: crates/a/tests/fixture.rs\n---\nbody\n").is_none());
        let with_input = "---\nsource: crates/a/tests/fixture.rs\ninput_file: crates/a/fixture/x.toml\n---\nbody\n";
        assert!(flaw(with_input).is_none());
    }

    #[test]
    fn a_header_of_the_old_form_is_stale() {
        assert!(
            matches!(flaw("---\nsource: a/tests/fixture.rs\n---\nb\n"), Some(Flaw::Source(s)) if s == "a/tests/fixture.rs")
        );
        let extra = "---\nsource: crates/a/tests/fixture.rs\nassertion_line: 3\n---\nb\n";
        assert!(matches!(flaw(extra), Some(Flaw::Key(key)) if key == "assertion_line"));
        let relative = "---\nsource: crates/a/tests/fixture.rs\ninput_file: a/fixture/x.toml\n---\nb\n";
        assert!(matches!(flaw(relative), Some(Flaw::Input(_))));
    }

    #[test]
    fn a_golden_with_no_header_or_no_source_is_refused() {
        assert!(matches!(flaw("body only\n"), Some(Flaw::Headerless)));
        assert!(matches!(flaw("---\ninput_file: crates/a/fixture/x.toml\n---\nb\n"), Some(Flaw::Sourceless)));
    }

    #[test]
    fn a_golden_whose_input_is_gone_is_an_orphan() {
        let gone = "---\nsource: crates/a/tests/fixture.rs\ninput_file: crates/a/fixture/y.toml\n---\nb\n";
        assert!(matches!(flaw(gone), Some(Flaw::Input(input)) if input == "crates/a/fixture/y.toml"));
    }
}
