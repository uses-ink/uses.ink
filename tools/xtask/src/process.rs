//! Child processes run to completion, their failures kept whole: the exit status and stderr as
//! given, the I/O and parse errors as sources.

use std::fmt;
use std::io::Write as _;
use std::process::{Command, ExitStatus, Stdio};
use std::string::FromUtf8Error;

use serde::de::DeserializeOwned;

/// A command to run once, capturing its stdout and stderr.
#[derive(Debug)]
pub(crate) struct Process(Command);

impl From<Command> for Process {
    fn from(command: Command) -> Self {
        Self(command)
    }
}

impl Process {
    /// Runs it with `input` on stdin, and returns its stdout once it exits with success.
    pub(crate) fn stdout(mut self, input: &[u8]) -> Result<Vec<u8>, Failure> {
        let mut child = self
            .0
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(Failure::Spawn)?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).map_err(Failure::Stdin)?;
        }
        let done = child.wait_with_output().map_err(Failure::Wait)?;
        if done.status.success() {
            Ok(done.stdout)
        } else {
            Err(Failure::Exit { status: done.status, stderr: done.stderr })
        }
    }

    /// Runs it with the caller's stdin, stdout and stderr, and fails unless it exits with success.
    /// Its stderr went to the person, so the failure holds none.
    pub(crate) fn status(mut self) -> Result<(), Failure> {
        let status = self.0.status().map_err(Failure::Spawn)?;
        if status.success() { Ok(()) } else { Err(Failure::Exit { status, stderr: Vec::new() }) }
    }

    /// Its stdout, as UTF-8 text.
    pub(crate) fn text(self, input: &[u8]) -> Result<String, Failure> {
        String::from_utf8(self.stdout(input)?).map_err(Failure::Utf8)
    }

    /// Its stdout as JSON, whatever its exit status: for a command whose JSON says how it went.
    pub(crate) fn answer<T: DeserializeOwned>(mut self) -> Result<T, Failure> {
        let done = self.0.stdin(Stdio::null()).stderr(Stdio::inherit()).output().map_err(Failure::Spawn)?;
        Failure::parsed(&done.stdout)
    }

    /// Its stdout, as JSON.
    pub(crate) fn json<T: DeserializeOwned>(self) -> Result<T, Failure> {
        Failure::parsed(&self.stdout(&[])?)
    }
}

/// How a child process failed.
#[derive(Debug)]
pub(crate) enum Failure {
    /// It could not be started.
    Spawn(std::io::Error),
    /// Its input could not be written.
    Stdin(std::io::Error),
    /// Waiting for it, or reading its output, failed.
    Wait(std::io::Error),
    /// It exited without success.
    Exit { status: ExitStatus, stderr: Vec<u8> },
    /// Its output is not UTF-8.
    Utf8(FromUtf8Error),
    /// Its output is not the JSON expected: what was read, and what it is instead.
    Json { source: serde_json::Error, output: Vec<u8> },
}

impl Failure {
    /// `output` as the JSON `T`, or the failure that holds what it said.
    fn parsed<T: DeserializeOwned>(output: &[u8]) -> Result<T, Self> {
        serde_json::from_slice(output).map_err(|source| Self::Json { source, output: output.to_vec() })
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(_) => write!(out, "it could not be started"),
            Self::Stdin(_) => write!(out, "its input could not be written"),
            Self::Wait(_) => write!(out, "its output could not be read"),
            Self::Exit { status, stderr } => {
                write!(out, "it ended with {status}")?;
                match String::from_utf8_lossy(stderr).trim_end() {
                    "" => Ok(()),
                    text => write!(out, ", saying:\n{text}"),
                }
            }
            Self::Utf8(_) => write!(out, "its output is not UTF-8"),
            Self::Json { output, .. } => {
                write!(
                    out,
                    "its output is not the JSON expected, it said:\n{}",
                    String::from_utf8_lossy(output).trim_end()
                )
            }
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(source) | Self::Stdin(source) | Self::Wait(source) => Some(source),
            Self::Exit { .. } => None,
            Self::Utf8(source) => Some(source),
            Self::Json { source, .. } => Some(source),
        }
    }
}
