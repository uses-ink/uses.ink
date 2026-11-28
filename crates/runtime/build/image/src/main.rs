//! The builder of a hosted build container (decision 0282): `POST /build` takes one job as JSON
//! and answers the events as lines, then a last line; `GET /health` says it is up.
//!
//! The container has no internet and no credential. Its blobs go through the gateway the Worker's
//! egress handler answers for (`GATEWAY`, default `http://blobs.internal`), and one build runs at
//! a time: a second job is refused with `409` until the first ends.

mod http;
mod serve;

use std::net::SocketAddr;

fn main() -> Result<(), serve::Failure> {
    let settings = serve::Settings::from_env()?;
    let address = SocketAddr::from(([0, 0, 0, 0], settings.port));
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(serve::Failure::Runtime)?
        .block_on(serve::Server::run(address, settings))
}
