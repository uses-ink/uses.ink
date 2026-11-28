//! The DNS authority's [`authority_dns::Resolver`] over DNS-over-HTTPS, in the JSON form that Cloudflare and Google
//! serve (decision 0275): a Worker has no sockets, so a TXT lookup is one `GET` of
//! `<server>?name=<host>&type=TXT` with `Accept: application/dns-json`.
//!
//! - [`Asker`] is the port: one `GET` that answers the body of a `200`. A Worker fills it with
//!   `fetch`; [`Fake`] answers from a table for tests.
//! - [`Doh`] is the resolver over an asker. It reads the answer into [`Reply`] and returns the TXT
//!   records, each as the one string its quoted pieces make.
//! - [`Undone`] is every way a lookup fails, with its cause: the call, the JSON, the response code
//!   of the nameserver. A name that does not exist is an empty list, as the port says.

mod asker;
mod doh;
mod fake;
mod reply;
mod undone;

pub use asker::Asker;
pub use doh::Doh;
pub use fake::{Fake, Refused};
pub use reply::{Answer, Reply};
pub use undone::Undone;
