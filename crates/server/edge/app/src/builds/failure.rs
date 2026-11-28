//! What a build host fails with before it can work.

use std::fmt;

use edge_worker::Unset;

use crate::product::Unstarted;

/// Why the build host could not start or answer.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The Worker's own variables or bindings are not usable.
    Product(Unstarted),
    /// The build settings are not usable.
    Settings(Unset),
    /// The platform failed a call of the object.
    Platform(worker::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Product(_) => out.write_str("the Worker is not ready to build"),
            Self::Settings(_) => out.write_str("the build settings are not usable"),
            Self::Platform(_) => out.write_str("the platform failed the build object"),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Product(source) => Some(source),
            Self::Settings(source) => Some(source),
            Self::Platform(source) => Some(source),
        }
    }
}

impl From<worker::Error> for Failure {
    fn from(source: worker::Error) -> Self {
        Self::Platform(source)
    }
}

impl From<Failure> for worker::Error {
    fn from(failure: Failure) -> Self {
        let mut said = vec![failure.to_string()];
        let mut next = std::error::Error::source(&failure);
        while let Some(cause) = next {
            said.push(cause.to_string());
            next = cause.source();
        }
        Self::RustError(said.join(": "))
    }
}
