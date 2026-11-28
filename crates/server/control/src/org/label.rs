//! What the owner called a member when adding them.

use std::fmt;
use std::str::FromStr;

/// What an organization's owner typed for a member: one line of text, 1 to 64 characters. It is
/// what the owner already knows about the person (a name, an address they were told), kept as
/// typed. The control plane holds no address of an account, so it is not looked up and nothing
/// here can be used to find out whether an address has an account.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label(String);

impl Label {
    /// The most characters a label has.
    pub const MAX: usize = 64;

    /// The label as written, trimmed.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Label {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

/// A label that cannot be one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LabelError {
    /// Nothing but space.
    Empty,
    /// More than [`Label::MAX`] characters.
    Long {
        /// How many it has.
        found: usize,
    },
    /// A control character, such as a line break, at this character.
    Control {
        /// Where.
        at: usize,
    },
}

impl fmt::Display for LabelError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => out.write_str("a label has some text, or is left out"),
            Self::Long { found } => {
                write!(out, "a label has at most {} characters, this one has {found}", Label::MAX)
            }
            Self::Control { at } => write!(out, "a label is one line of text: character {at} is a control character"),
        }
    }
}

impl std::error::Error for LabelError {}

impl FromStr for Label {
    type Err = LabelError;

    fn from_str(text: &str) -> Result<Self, LabelError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(LabelError::Empty);
        }
        if let Some((at, _)) = text.chars().enumerate().find(|(_, c)| c.is_control()) {
            return Err(LabelError::Control { at });
        }
        let found = text.chars().count();
        if found > Self::MAX {
            return Err(LabelError::Long { found });
        }
        Ok(Self(text.to_owned()))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_label_is_one_trimmed_line_of_at_most_sixty_four_characters() {
        assert_eq!("  Ann at the club ".parse::<Label>().unwrap().as_str(), "Ann at the club");
        assert_eq!("   ".parse::<Label>(), Err(LabelError::Empty));
        assert_eq!("a\nb".parse::<Label>(), Err(LabelError::Control { at: 1 }));
        assert_eq!("x".repeat(65).parse::<Label>(), Err(LabelError::Long { found: 65 }));
        assert!("x".repeat(64).parse::<Label>().is_ok());
    }
}
