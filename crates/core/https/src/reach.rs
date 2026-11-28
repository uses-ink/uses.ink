//! Where an https connection may go: the hosts a redirect may lead to and the addresses a name may
//! resolve to.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

/// Where a connection may go. A git url is written by whoever owns the site, so the server that
/// connects to it must not be steered by it to a host of its own network (decision 0250).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// Hosts a redirect may lead to besides the host the url names, as names or address literals.
    pub hosts: Vec<String>,
    /// Whether a loopback, private, link-local or otherwise reserved address may be connected to:
    /// for a self-host whose forge is on its own network.
    pub private: bool,
}

impl Reach {
    /// Whether a redirect from `origin` may lead to `host`.
    pub(crate) fn leads(&self, origin: &str, host: &str) -> bool {
        origin == host || self.hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(host))
    }

    /// Admits `host` or says which address of it is reserved. An address literal is judged as
    /// written; a name is resolved and every address it has is judged.
    pub(crate) fn admit(&self, host: &Host<&str>) -> Result<(), Barred> {
        if self.private {
            return Ok(());
        }
        let found: Vec<IpAddr> = match host {
            Host::Ipv4(address) => vec![IpAddr::V4(*address)],
            Host::Ipv6(address) => vec![IpAddr::V6(*address)],
            Host::Domain(name) => (*name, 0)
                .to_socket_addrs()
                .map_err(|source| Barred::Lookup { host: (*name).to_owned(), source })?
                .map(|socket| socket.ip())
                .collect(),
        };
        match found.into_iter().find(|address| Zone(*address).reserved()) {
            Some(address) => Err(Barred::Address { host: host.to_string(), address }),
            None => Ok(()),
        }
    }

    /// The host of `url`, or the refusal of a url that has none.
    pub(crate) fn host_of(url: &Url) -> Result<Host<&str>, Barred> {
        url.host().ok_or_else(|| Barred::Scheme { url: url.to_string() })
    }

    /// The resolver that refuses a reserved address after the name is resolved, so a name that
    /// changes its answer between the check and the connection is caught.
    pub(crate) fn resolver(&self) -> Arc<Guard> {
        Arc::new(Guard { private: self.private })
    }
}

/// What a resolver fails with.
type Fault = Box<dyn std::error::Error + Send + Sync>;

/// An address and whether it is one a public forge never has.
struct Zone(IpAddr);

impl Zone {
    /// Loopback, unspecified, private, link-local, shared (carrier) space, broadcast, unique-local
    /// and the IPv4 addresses mapped into IPv6.
    fn reserved(&self) -> bool {
        match self.0 {
            IpAddr::V4(address) => Self::v4(address),
            IpAddr::V6(address) => Self::v6(address),
        }
    }

    fn v4(address: Ipv4Addr) -> bool {
        let [first, second, ..] = address.octets();
        address.is_loopback()
            || address.is_unspecified()
            || address.is_private()
            || address.is_link_local()
            || address.is_broadcast()
            || first == 0
            || (first == 100 && (64..128).contains(&second))
    }

    fn v6(address: Ipv6Addr) -> bool {
        let first = address.segments().first().copied().unwrap_or_default();
        match address.to_ipv4_mapped() {
            Some(mapped) => Self::v4(mapped),
            None => {
                address.is_loopback()
                    || address.is_unspecified()
                    || first & 0xfe00 == 0xfc00
                    || first & 0xffc0 == 0xfe80
            }
        }
    }
}

/// The DNS resolver of a connection: the system's, with a reserved address refused.
#[derive(Debug)]
pub(crate) struct Guard {
    private: bool,
}

impl Resolve for Guard {
    fn resolve(&self, name: Name) -> Resolving {
        let private = self.private;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let named = host.clone();
            let found = tokio::task::spawn_blocking(move || {
                (named.as_str(), 0).to_socket_addrs().map(Iterator::collect::<Vec<_>>)
            })
            .await
            .map_err(|source| Box::new(source) as Fault)?
            .map_err(|source| Box::new(Barred::Lookup { host: host.clone(), source }) as Fault)?;
            if !private && let Some(socket) = found.iter().find(|socket| Zone(socket.ip()).reserved()) {
                return Err(Box::new(Barred::Address { host, address: socket.ip() }) as Fault);
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Why a connection was not made: where it would go is not where this server may connect.
#[derive(Debug)]
#[non_exhaustive]
pub enum Barred {
    /// The address is not a url this server connects to: it is not `https` or it names no host.
    Scheme {
        /// The address, as written or as a redirect gave it.
        url: String,
    },
    /// The address could not be read as a url.
    Url {
        /// The address, as written.
        written: String,
        /// Why not.
        source: url::ParseError,
    },
    /// A redirect leads to a host the url does not name and the operator did not allow.
    Host {
        /// The host the redirect leads to.
        host: String,
        /// The host the url names.
        origin: String,
    },
    /// The host has an address no public forge has: loopback, private, link-local or reserved.
    Address {
        /// The host.
        host: String,
        /// The address that is refused.
        address: IpAddr,
    },
    /// The host did not resolve.
    Lookup {
        /// The host.
        host: String,
        /// What the system said.
        source: std::io::Error,
    },
    /// A redirect does not lead to the same request on another host: git would ask for something
    /// else there.
    Tail {
        /// Where the redirect leads.
        url: String,
    },
    /// The redirects of one request went on past the most followed.
    Hops {
        /// The most followed.
        limit: usize,
    },
    /// The https client that follows redirects could not be built.
    Client(crate::Misconfigured),
}

impl Barred {
    /// What to change so the connection is made, when the setting is the way: the flag to give.
    #[must_use]
    pub fn fix(&self) -> Option<String> {
        match self {
            Self::Host { host, .. } => Some(format!("run `ink serve --git-host {host}` to follow redirects to it")),
            Self::Address { host, .. } => {
                Some(format!("run `ink serve --git-private` if {host} is a forge on your own network"))
            }
            Self::Hops { .. } => Some("give the url the redirects lead to".to_owned()),
            Self::Scheme { .. } | Self::Url { .. } | Self::Lookup { .. } | Self::Tail { .. } | Self::Client(_) => None,
        }
    }
}

impl fmt::Display for Barred {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheme { url } => write!(out, "{url} is not an https address with a host"),
            Self::Url { written, .. } => write!(out, "{written} is not an address"),
            Self::Host { host, origin } => {
                write!(out, "a redirect from {origin} leads to {host}, which is not allowed")
            }
            Self::Address { host, address } => {
                write!(out, "{host} is {address}, an address on this server's own network")
            }
            Self::Lookup { host, .. } => write!(out, "{host} did not resolve"),
            Self::Tail { url } => write!(out, "a redirect to {url} does not lead to the same request"),
            Self::Hops { limit } => write!(out, "the redirects went on past {limit}"),
            Self::Client(_) => out.write_str("the https client could not be built"),
        }
    }
}

impl std::error::Error for Barred {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Url { source, .. } => Some(source),
            Self::Lookup { source, .. } => Some(source),
            Self::Client(source) => Some(source),
            Self::Scheme { .. } | Self::Host { .. } | Self::Address { .. } | Self::Tail { .. } | Self::Hops { .. } => {
                None
            }
        }
    }
}
