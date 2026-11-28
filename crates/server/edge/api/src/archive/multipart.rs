//! The one file a page's form posts as `multipart/form-data`.
//!
//! A browser sends a file input as a multipart body whose first line is the boundary, so the
//! reader finds it there and needs no header. The body must be exactly one part named `archive`
//! with a file name, then the closing boundary: another field, a second file, bytes after the
//! end and a missing end are each a typed refusal that says which.

use std::fmt;

/// A body that is no form of one file, and the fact that makes it wrong.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MultipartError {
    /// The body does not start with a boundary line.
    NoBoundary,
    /// A boundary that is empty, over 70 bytes, or holds a byte a boundary may not.
    Boundary,
    /// A part whose headers do not end.
    Headers,
    /// A part that is not a file called `archive`.
    Part {
        /// The name it has, when it has one.
        name: Option<String>,
    },
    /// The body ends before the closing boundary.
    Unterminated,
    /// More than the one part.
    Extra,
    /// Bytes after the closing boundary.
    Trailing,
}

impl fmt::Display for MultipartError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBoundary => out.write_str("the body is no form: it does not start with a boundary line"),
            Self::Boundary => out.write_str("the form's boundary is empty, over 70 bytes or holds a byte it may not"),
            Self::Headers => out.write_str("the headers of the form's part do not end"),
            Self::Part { name: Some(name) } => {
                write!(out, "the form's part is called {name:?}, not a file called \"archive\"")
            }
            Self::Part { name: None } => out.write_str("the form's part is not a file called \"archive\""),
            Self::Unterminated => out.write_str("the form ends before its closing boundary"),
            Self::Extra => out.write_str("the form holds more than the one file"),
            Self::Trailing => out.write_str("the form has bytes after its closing boundary"),
        }
    }
}

impl std::error::Error for MultipartError {}

/// A form body to read the one file of.
#[derive(Clone, Copy, Debug)]
pub struct Multipart<'a>(&'a [u8]);

impl<'a> Multipart<'a> {
    /// The body of a form.
    pub const fn new(body: &'a [u8]) -> Self {
        Self(body)
    }

    /// The bytes of the one file, called `archive`.
    pub fn file(self) -> Result<&'a [u8], MultipartError> {
        let line = Self::find(self.0, b"\r\n").ok_or(MultipartError::NoBoundary)?;
        let first = self.0.get(..line).unwrap_or_default();
        let boundary = first.strip_prefix(b"--").ok_or(MultipartError::NoBoundary)?;
        let token = |byte: &u8| byte.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(byte);
        if boundary.is_empty() || boundary.len() > 70 || !boundary.iter().all(token) {
            return Err(MultipartError::Boundary);
        }
        let rest = self.0.get(line + 2..).unwrap_or_default();
        let split = Self::find(rest, b"\r\n\r\n").ok_or(MultipartError::Headers)?;
        let headers = String::from_utf8_lossy(rest.get(..split).unwrap_or_default());
        Self::named(&headers)?;
        let body = rest.get(split + 4..).unwrap_or_default();
        let closing = [b"\r\n".as_slice(), first].concat();
        let end = Self::find(body, &closing).ok_or(MultipartError::Unterminated)?;
        let after = body.get(end + closing.len()..).unwrap_or_default();
        match after {
            [b'-', b'-', tail @ ..] if tail.is_empty() || tail == b"\r\n" => Ok(body.get(..end).unwrap_or_default()),
            [b'-', b'-', ..] => Err(MultipartError::Trailing),
            [] => Err(MultipartError::Unterminated),
            _ => Err(MultipartError::Extra),
        }
    }

    /// Whether the headers say a file called `archive`.
    fn named(headers: &str) -> Result<(), MultipartError> {
        let line = headers.lines().find(|line| line.to_ascii_lowercase().starts_with("content-disposition:"));
        let line = line.ok_or(MultipartError::Part { name: None })?;
        let value = |key: &str| {
            let at = line.find(&format!("{key}=\""))? + key.len() + 2;
            let tail = line.get(at..)?;
            tail.split_once('"').map(|(value, _)| value.to_owned())
        };
        match (value("name"), value("filename")) {
            (Some(name), Some(_)) if name == "archive" => Ok(()),
            (name, _) => Err(MultipartError::Part { name }),
        }
    }

    /// Where `needle` first is in `hay`.
    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|window| window == needle)
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

    use super::*;

    fn body(name: &str, data: &[u8], end: &str) -> Vec<u8> {
        let head = format!(
            "--xB\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"a.zip\"\r\nContent-Type: application/zip\r\n\r\n"
        );
        [head.as_bytes(), data, format!("\r\n--xB{end}").as_bytes()].concat()
    }

    #[test]
    fn the_one_file_is_taken_with_its_bytes_exact() {
        let data = b"PK\x03\x04\r\n--not\r\n\x00";
        assert_eq!(Multipart::new(&body("archive", data, "--\r\n")).file().unwrap(), data);
        assert_eq!(Multipart::new(&body("archive", b"", "--")).file().unwrap(), b"");
    }

    #[test]
    fn anything_else_is_refused_by_what_it_is() {
        assert_eq!(Multipart::new(b"hello").file(), Err(MultipartError::NoBoundary));
        assert_eq!(Multipart::new(b"--\r\n").file(), Err(MultipartError::Boundary));
        assert!(matches!(
            Multipart::new(&body("other", b"x", "--")).file(),
            Err(MultipartError::Part { name: Some(_) })
        ));
        assert_eq!(Multipart::new(&body("archive", b"x", "\r\n")).file(), Err(MultipartError::Extra));
        assert_eq!(Multipart::new(&body("archive", b"x", "")).file(), Err(MultipartError::Unterminated));
        assert_eq!(Multipart::new(&body("archive", b"x", "--junk")).file(), Err(MultipartError::Trailing));
        let cut = body("archive", b"x", "--");
        assert_eq!(Multipart::new(&cut[..cut.len() - 9]).file(), Err(MultipartError::Unterminated));
    }
}
