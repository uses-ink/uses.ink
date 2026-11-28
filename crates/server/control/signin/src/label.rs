//! What a person calls a session.

use std::fmt;

/// A name a person gives a session, such as the device it is on: text from the person, never a
/// fact. Printable, one line, and at most [`Label::LONGEST`] characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label(String);

/// Text that is no session label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LabelError {
    /// Nothing.
    Empty,
    /// Longer than [`Label::LONGEST`] characters.
    Long {
        /// How many.
        found: usize,
    },
    /// A control character, at this offset.
    Control {
        /// The offset.
        at: usize,
    },
}

impl fmt::Display for LabelError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => out.write_str("a session name is not empty"),
            Self::Long { found } => write!(out, "a session name is at most {} characters, not {found}", Label::LONGEST),
            Self::Control { at } => write!(out, "character {at} of the session name is a control character"),
        }
    }
}

impl std::error::Error for LabelError {}

impl Label {
    /// The most characters a label has.
    pub const LONGEST: usize = 64;

    /// `text` as a label.
    pub fn parse(text: &str) -> Result<Self, LabelError> {
        let found = text.chars().count();
        if found == 0 {
            return Err(LabelError::Empty);
        }
        if found > Self::LONGEST {
            return Err(LabelError::Long { found });
        }
        match text.chars().position(char::is_control) {
            Some(at) => Err(LabelError::Control { at }),
            None => Ok(Self(text.to_owned())),
        }
    }

    /// The label.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Label {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_label_is_one_printable_line_of_bounded_length() {
        assert!(Label::parse("laptop").is_ok());
        assert_eq!(Label::parse(""), Err(LabelError::Empty));
        assert_eq!(Label::parse("a\nb"), Err(LabelError::Control { at: 1 }));
        assert_eq!(Label::parse(&"x".repeat(65)), Err(LabelError::Long { found: 65 }));
    }
}
