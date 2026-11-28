//! A build's stored log read back for the pages that show what it said. The log is NDJSON of the
//! build's events, and the diagnostics in it have no reader (a problem's many typed fields are
//! written, not read), so each line is read as JSON, and only what can be read typed is: the
//! decisions and the abilities the source had.

use std::fmt;
use std::time::Duration;

use model::{Ability, AnyDecision, Observed};
use serde_json::Value;
use web::view::{Facts, Origin, Reason, Recorded};
use web::{Cause, Failure, Part};

/// Why a stored log could not be read.
#[derive(Debug)]
#[non_exhaustive]
pub(crate) enum Unreadable {
    /// A line is not JSON.
    Json {
        /// Which line, counting from 1.
        line: usize,
        /// Why.
        source: serde_json::Error,
    },
    /// An event of a build that runs cannot be written as JSON.
    Live {
        /// Why.
        source: serde_json::Error,
    },
    /// A line says a decision, or what the source could do, that this version cannot read.
    Typed {
        /// Which event.
        event: &'static str,
        /// Why.
        source: serde_json::Error,
    },
}

impl fmt::Display for Unreadable {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json { line, .. } => write!(out, "line {line} of the stored build log is not JSON"),
            Self::Live { .. } => out.write_str("an event of the running build cannot be shown"),
            Self::Typed { event, .. } => write!(out, "a `{event}` event of the stored build log cannot be read"),
        }
    }
}

impl std::error::Error for Unreadable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json { source, .. } | Self::Live { source } | Self::Typed { source, .. } => Some(source),
        }
    }
}

impl From<Unreadable> for Failure {
    fn from(error: Unreadable) -> Self {
        Self::Store { part: Part::Records, source: Cause::of(&error) }
    }
}

/// The events of one stored log, in order.
#[derive(Debug)]
pub(crate) struct Replay(Vec<Value>);

impl Replay {
    /// The event whose line is `value` is called this.
    fn named(value: &Value) -> &str {
        value.get("event").and_then(Value::as_str).unwrap_or("event")
    }

    /// The event without its name: what is left to say.
    fn rest(value: &Value) -> String {
        let mut rest = value.clone();
        if let Value::Object(fields) = &mut rest {
            fields.remove("event");
        }
        rest.to_string()
    }

    /// The log `bytes` hold.
    pub(crate) fn read(bytes: &[u8]) -> Result<Self, Unreadable> {
        let mut events = Vec::new();
        for (at, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if !line.is_empty() {
                events.push(serde_json::from_slice(line).map_err(|source| Unreadable::Json { line: at + 1, source })?);
            }
        }
        Ok(Self(events))
    }

    /// The events a build that runs has said so far.
    pub(crate) fn running(events: &[build::Event]) -> Result<Self, Unreadable> {
        let values = events.iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>();
        values.map(Self).map_err(|source| Unreadable::Live { source })
    }

    /// Every event as a line of the page.
    pub(crate) fn recorded(&self) -> Vec<Recorded> {
        self.0.iter().map(Self::line).collect()
    }

    /// The events that say a problem: the diagnostics and the refusal.
    pub(crate) fn flagged(&self) -> Vec<Recorded> {
        self.0.iter().filter(|value| matches!(Self::named(value), "diagnosed" | "refused")).map(Self::line).collect()
    }

    fn line(value: &Value) -> Recorded {
        let event = Self::named(value);
        let failed = event == "finished" && value.get("status").and_then(Value::as_str) != Some("succeeded");
        Recorded { event: event.to_owned(), detail: Self::rest(value), bad: event == "refused" || failed }
    }

    /// Every decision the build recorded.
    pub(crate) fn decisions(&self) -> Result<Vec<AnyDecision>, Unreadable> {
        let mut found = Vec::new();
        for value in self.0.iter().filter(|value| Self::named(value) == "decided") {
            let mut fields = value.clone();
            if let Value::Object(map) = &mut fields {
                map.remove("event");
            }
            found
                .push(serde_json::from_value(fields).map_err(|source| Unreadable::Typed { event: "decided", source })?);
        }
        Ok(found)
    }

    /// What the source could do, as the fetch saw it. What it lacked is not read back.
    pub(crate) fn observed(&self) -> Result<Observed, Unreadable> {
        let fetched = self.0.iter().find(|value| Self::named(value) == "source-fetched");
        let has = fetched.and_then(|value| value.get("observed")).and_then(|seen| seen.get("has")).cloned();
        let has: Vec<Ability> = match has {
            Some(has) => {
                serde_json::from_value(has).map_err(|source| Unreadable::Typed { event: "source-fetched", source })?
            }
            None => Vec::new(),
        };
        Ok(Observed::new(has, Vec::new()))
    }

    /// How long the build took, as it said when it finished.
    pub(crate) fn wall(&self) -> Option<Duration> {
        let finished = self.0.iter().rev().find(|value| Self::named(value) == "finished")?;
        serde_json::from_value(finished.get("wall")?.clone()).ok()
    }

    /// Where the build read its source from: the commit its log says it fetched, with the revision
    /// it asked for, or the kind of source when it was no repository. A log with neither says
    /// nothing, and so does this.
    pub(crate) fn origin(&self) -> Origin {
        let version =
            self.0.iter().find(|value| Self::named(value) == "source-fetched").and_then(|value| value.get("version"));
        let reference = self
            .0
            .iter()
            .find(|value| Self::named(value) == "started")
            .and_then(|value| value.get("reference"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(Value::Object(version)) = version else { return Origin::Unknown };
        if let Some(commit) = version.get("git-commit").and_then(Value::as_str) {
            return Origin::Git { branch: reference, commit: commit.to_owned() };
        }
        if version.contains_key("upload") {
            Origin::Upload
        } else if version.contains_key("folder") {
            Origin::Folder
        } else {
            Origin::Unknown
        }
    }

    /// Why the build stopped, as its `refused` entry says: the problem's code and what it was about.
    pub(crate) fn reason(&self) -> Option<Reason> {
        let refused = self.0.iter().rev().find(|value| Self::named(value) == "refused")?;
        let code = match refused.get("problem")? {
            Value::Object(problem) => problem.keys().next()?.clone(),
            Value::String(code) => code.clone(),
            _ => return None,
        };
        let subject =
            refused.get("subject").and_then(|subject| subject.get("file")).and_then(Value::as_str).map(str::to_owned);
        Some(Reason { code, subject })
    }

    /// What the log says of the build: where it read from, how long it took and why it stopped.
    pub(crate) fn facts(&self) -> Facts {
        Facts { origin: self.origin(), wall: self.wall(), reason: self.reason(), ..Facts::default() }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn read(lines: &[&str]) -> Replay {
        Replay::read(lines.join("\n").as_bytes()).unwrap()
    }

    #[test]
    fn a_git_build_says_its_commit_and_the_revision_it_asked_for() {
        let commit = "c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2";
        let log = read(&[
            r#"{"event":"started","build":"b","trigger":"push","reference":"main"}"#,
            &format!(r#"{{"event":"source-fetched","version":{{"git-commit":"{commit}"}},"files":3}}"#),
        ]);
        assert_eq!(log.origin(), Origin::Git { branch: Some("main".to_owned()), commit: commit.to_owned() });
        let default = read(&[
            r#"{"event":"started","build":"b","trigger":"push","reference":null}"#,
            &format!(r#"{{"event":"source-fetched","version":{{"git-commit":"{commit}"}},"files":3}}"#),
        ]);
        assert_eq!(default.origin(), Origin::Git { branch: None, commit: commit.to_owned() });
    }

    #[test]
    fn an_upload_a_folder_and_an_old_log_are_told_apart() {
        assert_eq!(read(&[r#"{"event":"source-fetched","version":{"upload":"u1"}}"#]).origin(), Origin::Upload);
        assert_eq!(read(&[r#"{"event":"source-fetched","version":{"folder":{"hash":"x"}}}"#]).origin(), Origin::Folder);
        assert_eq!(read(&[r#"{"event":"started","build":"b","trigger":"push"}"#]).origin(), Origin::Unknown);
    }

    #[test]
    fn a_refusal_says_its_code_and_its_file() {
        let log = read(&[
            r#"{"event":"refused","problem":{"link.target.missing":{"target":"x"}},"subject":{"file":"posts/tools.md"}}"#,
        ]);
        let reason = log.reason().unwrap();
        assert_eq!(reason.code, "link.target.missing");
        assert_eq!(reason.subject.as_deref(), Some("posts/tools.md"));
        assert_eq!(read(&[r#"{"event":"finished","status":"failed"}"#]).reason(), None);
    }
}
