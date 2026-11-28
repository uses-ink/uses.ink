//! What the approval page reads from an address and a form: the code the requester shows, the
//! fingerprint a person types, and what they decided (decision 0262). The dashboard checks only
//! their shape, so they can be written back into an address and sent on; the API's own approve
//! routes decide whether a code names a pending request and whether a fingerprint is the one asked.

use std::fmt;

use crate::Failure;
use crate::failure::{FieldError, Unrouted};
use crate::form::{Field, Form};

/// The code a requester shows and the address carries: 4 to 16 letters, digits and `-`, as in
/// `HHHH-HHHH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserCode(String);

impl UserCode {
    /// The most characters a code has.
    pub const LONGEST: usize = 16;
    /// The fewest.
    pub const SHORTEST: usize = 4;

    /// The code `text` is, when it has the shape of one.
    pub fn parse(text: &str) -> Option<Self> {
        let shaped = (Self::SHORTEST..=Self::LONGEST).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        shaped.then(|| Self(text.to_owned()))
    }

    /// As text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The code as an address segment reads it.
    pub(crate) fn segment(text: &str) -> Result<Self, Failure> {
        Self::parse(text).ok_or(Failure::Unrouted { source: Unrouted::Path })
    }
}

impl fmt::Display for UserCode {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

/// The fingerprint of a key, as a person types it from their terminal: 4 to 64 letters, digits and
/// `-`, trimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// The most characters a fingerprint has.
    pub const LONGEST: usize = 64;
    /// The fewest.
    pub const SHORTEST: usize = 4;

    /// The fingerprint `text` is, when it has the shape of one.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let shaped = (Self::SHORTEST..=Self::LONGEST).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        shaped.then(|| Self(text.to_owned()))
    }

    /// As text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

/// What a person decided about a request for a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Give the key, naming the fingerprint they compared.
    Allow(Fingerprint),
    /// Turn it down.
    Deny,
}

impl Verdict {
    /// The verdict a post to `/approve/<code>` (`allow`) or `/approve/<code>/deny` asks for.
    pub fn read(deny: bool, body: &Form) -> Result<Self, Failure> {
        if deny {
            return Ok(Self::Deny);
        }
        let typed = body.need(Field::Fingerprint)?;
        Fingerprint::parse(typed)
            .map(Self::Allow)
            .ok_or(Failure::Invalid { field: Field::Fingerprint, source: FieldError::Fingerprint })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_code_and_a_fingerprint_have_a_shape_and_nothing_more() {
        assert!(UserCode::parse("HHHH-HHHH").is_some());
        assert!(UserCode::parse("abc").is_none());
        assert!(UserCode::parse("HHHH/HHHH").is_none());
        assert!(UserCode::parse(&"A".repeat(17)).is_none());
        assert_eq!(
            Fingerprint::parse("  ABCD-EF12-34 ").map(|found| found.to_string()),
            Some("ABCD-EF12-34".to_owned())
        );
        assert!(Fingerprint::parse("ab cd").is_none());
    }

    #[test]
    fn a_deny_needs_no_fingerprint_and_an_allow_needs_one() {
        let empty = Form::default();
        assert_eq!(Verdict::read(true, &empty).unwrap(), Verdict::Deny);
        assert!(Verdict::read(false, &empty).is_err());
        let typed = Form::from("fingerprint=AAAA-BBBB-CC");
        assert!(matches!(Verdict::read(false, &typed), Ok(Verdict::Allow(_))));
        assert!(Verdict::read(false, &Form::from("fingerprint=%20")).is_err());
    }
}
