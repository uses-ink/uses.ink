//! What the courier says, into the Worker's log.

use edge_api::{Note, Notes};
use worker::{console_error, console_log};

/// The courier's notes as lines of the Worker's log: what was sent or dropped, and why a message
/// was not sent with the causes below the one that names the address.
#[derive(Clone, Copy, Debug, Default)]
pub struct Telling;

impl Notes for Telling {
    fn note(&self, note: &Note) {
        match note {
            Note::Failed { source } => {
                // the first cause names the address; what is under it says why
                let mut said = vec![note.to_string()];
                let mut next = source.cause().source();
                while let Some(cause) = next {
                    said.push(cause.to_string());
                    next = cause.source();
                }
                console_error!("{}", said.join(": "));
            }
            other => console_log!("{other}"),
        }
    }
}
