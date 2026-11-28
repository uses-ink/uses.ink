//! Whole lines out of the chunks a container's answer comes in.

use std::fmt;

/// A line longer than the limit: the stream is not one a builder writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong {
    /// How many bytes were held without a line ending.
    pub held: usize,
    /// The limit.
    pub limit: usize,
}

impl fmt::Display for TooLong {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} bytes arrived without a line ending, past the limit of {}", self.held, self.limit)
    }
}

impl std::error::Error for TooLong {}

/// Cuts a stream of chunks into lines, whatever the chunks' boundaries are.
#[derive(Debug)]
pub struct Lines {
    held: Vec<u8>,
    limit: usize,
}

impl Lines {
    /// A splitter that holds at most `limit` bytes of an unfinished line.
    pub const fn new(limit: usize) -> Self {
        Self { held: Vec::new(), limit }
    }

    /// Takes a chunk and gives every line it finishes, without their line endings; empty lines
    /// are not lines.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, TooLong> {
        let mut done = Vec::new();
        for piece in chunk.split_inclusive(|byte| *byte == b'\n') {
            self.held.extend_from_slice(piece);
            let ended = self.held.last() == Some(&b'\n');
            if ended {
                self.held.pop();
            }
            if self.held.len() > self.limit {
                return Err(TooLong { held: self.held.len(), limit: self.limit });
            }
            if ended {
                let line = std::mem::take(&mut self.held);
                if !line.is_empty() {
                    done.push(line);
                }
            }
        }
        Ok(done)
    }

    /// What is held of a line that never ended.
    pub fn rest(&self) -> &[u8] {
        &self.held
    }
}
