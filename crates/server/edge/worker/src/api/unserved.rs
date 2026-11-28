//! What a caller is told when the Worker cannot serve (decision 0371): a code, its message and a
//! fix, and nothing of why. The cause carries the names of bindings, variables and hosts, so it is
//! the operator's: it goes to the Worker's log, once, and to no response.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::error::Error;

use edge_api::view::Problem;
use edge_api::{Media, Reply, Status};

/// Which part of the start failed, as far as a caller may be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// A variable is missing or unusable.
    Variables,
    /// A binding is not declared.
    Binding,
    /// The edge refused its own limits.
    Limits,
    /// The sealing key did not read.
    Sealing,
    /// The control plane did not answer when the Worker made its operator account.
    Control,
}

impl Kind {
    /// The fix every answer carries.
    pub const FIX: &'static str = "the operator log has the cause";

    /// The code of the catalog.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Variables => "worker.variables.unusable",
            Self::Binding => "worker.binding.missing",
            Self::Limits => "worker.limits.unusable",
            Self::Sealing => "worker.sealing.unusable",
            Self::Control => "worker.control.unready",
        }
    }

    /// What is wrong, without a name of the Worker's own.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Variables => "a variable of the Worker is missing or not usable",
            Self::Binding => "a binding of the Worker is not declared",
            Self::Limits => "the limits of the Worker are not usable",
            Self::Sealing => "the sealing key of the Worker is not usable",
            Self::Control => "the control plane did not answer",
        }
    }
}

/// A failure to serve: the kind a caller reads, and the whole chain of causes the log gets.
#[derive(Debug)]
pub struct Unserved {
    kind: Kind,
    chain: Vec<String>,
}

impl Unserved {
    /// The failure of `kind` whose error is `error`, with every cause below it.
    pub fn new(kind: Kind, error: &(dyn Error + 'static)) -> Self {
        let mut chain = vec![error.to_string()];
        let mut next = error.source();
        while let Some(cause) = next {
            chain.push(cause.to_string());
            next = cause.source();
        }
        Self { kind, chain }
    }

    /// The kind.
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// The answer: `503`, the code, its message and the fix, and no cause.
    pub fn reply(&self) -> Reply {
        let problem = Problem {
            problem: self.kind.code(),
            message: self.kind.message().to_owned(),
            causes: Vec::new(),
            fields: BTreeMap::from([("fix", Kind::FIX.to_owned())]),
        };
        Reply::new(Status::Unavailable, Media::Json, serde_json::to_vec(&problem).unwrap_or_default())
    }

    /// The line of the Worker's log: one JSON object with the typed code and the whole chain.
    pub fn line(&self) -> String {
        serde_json::json!({ "event": "worker.unserved", "code": self.kind.code(), "chain": self.chain }).to_string()
    }
}

/// What an isolate has said of its failures to serve, so each is said once and not on every
/// request that meets it: a failure is said when it is not the one said last, and a start that
/// works clears it, so the next failure is said again.
#[derive(Debug, Default)]
pub struct Seen(Cell<Option<Kind>>);

impl Seen {
    /// The line to log for `unserved`, or none when this kind was the last said.
    pub fn line(&self, unserved: &Unserved) -> Option<String> {
        if self.0.replace(Some(unserved.kind)) == Some(unserved.kind) {
            return None;
        }
        Some(unserved.line())
    }

    /// Forgets what was said: the Worker served.
    pub fn clear(&self) {
        self.0.set(None);
    }
}
