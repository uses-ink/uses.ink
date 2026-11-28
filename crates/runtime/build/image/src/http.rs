//! The gateway over HTTP/1.1, on a plain socket: how the builder in the container reaches the
//! blobs. The gateway is a name the Worker answers for, so there is no TLS to a host that is not
//! there, and no certificate store in the image to load.

use std::fmt;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use build_container::{Call, Reply, Transport};
use model::{Bytes, Hash};

/// What a call to the gateway fails with.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The socket failed.
    Socket(std::io::Error),
    /// The gateway refused, with this status.
    Status {
        /// What was asked.
        asked: &'static str,
        /// The status.
        status: u16,
    },
    /// The answer is not HTTP/1.1 this client reads.
    Answer {
        /// What is wrong with it.
        what: &'static str,
    },
    /// A call this build of the client does not make.
    Unknown,
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Socket(_) => out.write_str("the socket to the blob gateway failed"),
            Self::Status { asked, status } => write!(out, "the blob gateway answered {asked} with {status}"),
            Self::Answer { what } => write!(out, "the blob gateway's answer is not one this client reads: {what}"),
            Self::Unknown => out.write_str("the call is not one this gateway client makes"),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Socket(source) => Some(source),
            _ => None,
        }
    }
}

/// A gateway at `host:port`, reached with blocking sockets: a build is one blocking job at a time.
#[derive(Debug, Clone)]
pub(crate) struct Http {
    host: String,
    port: u16,
}

/// An answer, read whole.
struct Answered {
    status: u16,
    length: Option<u64>,
    body: Vec<u8>,
}

impl Http {
    /// How long a read or a write may wait.
    const WAIT: Duration = Duration::from_secs(120);

    /// The gateway at `base`, `http://host` or `http://host:port`.
    pub(crate) fn new(base: &str) -> Result<Self, Failure> {
        let rest =
            base.strip_prefix("http://").ok_or(Failure::Answer { what: "the gateway is not an http:// address" })?;
        let rest = rest.trim_end_matches('/');
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => {
                (host, port.parse().map_err(|_| Failure::Answer { what: "the gateway's port is not a number" })?)
            }
            None => (rest, 80),
        };
        Ok(Self { host: host.to_owned(), port })
    }

    fn exchange(&self, method: &str, hash: Hash, body: &[u8]) -> Result<Answered, Failure> {
        let mut stream = TcpStream::connect((self.host.as_str(), self.port)).map_err(Failure::Socket)?;
        stream.set_read_timeout(Some(Self::WAIT)).map_err(Failure::Socket)?;
        stream.set_write_timeout(Some(Self::WAIT)).map_err(Failure::Socket)?;
        let head = format!(
            "{method} /blobs/{hash} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            self.host,
            body.len()
        );
        stream.write_all(head.as_bytes()).map_err(Failure::Socket)?;
        stream.write_all(body).map_err(Failure::Socket)?;
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).map_err(Failure::Socket)?;
        Self::read(&bytes, method == "HEAD")
    }

    /// Reads one answer: its status, its `Content-Length` and its body, unchunked.
    fn read(bytes: &[u8], head_only: bool) -> Result<Answered, Failure> {
        let split = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .ok_or(Failure::Answer { what: "no end of headers" })?;
        let head = std::str::from_utf8(bytes.get(..split).unwrap_or_default())
            .map_err(|_| Failure::Answer { what: "headers are not text" })?;
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .ok_or(Failure::Answer { what: "no status line" })?;
        let (mut length, mut chunked) = (None, false);
        for line in lines {
            let Some((name, value)) = line.split_once(':') else { continue };
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().ok();
            } else if name.eq_ignore_ascii_case("transfer-encoding") && value.trim().eq_ignore_ascii_case("chunked") {
                chunked = true;
            }
        }
        let rest = bytes.get(split + 4..).unwrap_or_default();
        let body = if head_only {
            Vec::new()
        } else if chunked {
            Self::unchunk(rest)?
        } else {
            rest.to_vec()
        };
        Ok(Answered { status, length, body })
    }

    fn unchunk(mut rest: &[u8]) -> Result<Vec<u8>, Failure> {
        let mut out = Vec::new();
        loop {
            let end = rest
                .windows(2)
                .position(|window| window == b"\r\n")
                .ok_or(Failure::Answer { what: "a chunk size has no end" })?;
            let line = std::str::from_utf8(rest.get(..end).unwrap_or_default())
                .map_err(|_| Failure::Answer { what: "a chunk size is not text" })?;
            let size = usize::from_str_radix(line.split(';').next().unwrap_or_default().trim(), 16)
                .map_err(|_| Failure::Answer { what: "a chunk size is not hex" })?;
            rest = rest.get(end + 2..).unwrap_or_default();
            if size == 0 {
                return Ok(out);
            }
            out.extend_from_slice(rest.get(..size).ok_or(Failure::Answer { what: "a chunk is cut" })?);
            rest = rest.get(size + 2..).unwrap_or_default();
        }
    }
}

impl Transport for Http {
    type Error = Failure;

    #[expect(clippy::unused_async_trait_impl, reason = "a blocking socket: a build is one blocking job")]
    async fn send(&self, call: Call) -> Result<Reply, Failure> {
        let (asked, hash, body) = match call {
            Call::Put { hash, body } => ("PUT", hash, body),
            Call::Get(hash) => ("GET", hash, Vec::new()),
            Call::Head(hash) => ("HEAD", hash, Vec::new()),
            _ => return Err(Failure::Unknown),
        };
        let answer = self.exchange(asked, hash, &body)?;
        match (asked, answer.status) {
            ("PUT", 200 | 201) => Ok(Reply::Stored { created: answer.status == 201 }),
            ("GET", 200) => Ok(Reply::Found(answer.body)),
            ("HEAD", 200) => answer
                .length
                .map(|length| Reply::Size(Bytes(length)))
                .ok_or(Failure::Answer { what: "no content-length of a HEAD" }),
            ("GET" | "HEAD", 404) => Ok(Reply::Missing),
            (_, status) => Err(Failure::Status { asked, status }),
        }
    }
}
