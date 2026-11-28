//! The HTTP entry.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use build_container::Via;
use build_container::wire::{Done, Frame, Job};
use build_process::{Chain, Lines, Runner};
use bytes::Bytes;
use tokio::sync::mpsc;

use crate::http::{Failure as Gateway, Http};

/// What the entry is set up with, from the environment.
#[derive(Debug)]
pub(crate) struct Settings {
    /// The port to listen on (`BUILDER_PORT`, default 8080).
    pub port: u16,
    /// Where the blob gateway is (`GATEWAY`, default `http://blobs.internal`).
    pub gateway: String,
}

/// What stops the entry.
#[derive(Debug)]
pub(crate) enum Failure {
    /// A variable is not usable.
    Setting {
        /// Its name.
        name: &'static str,
        /// What it held.
        value: String,
    },
    /// The async runtime did not start.
    Runtime(std::io::Error),
    /// The gateway address is not usable.
    Gateway(Gateway),
    /// The port could not be bound.
    Bind(std::io::Error),
    /// The server stopped.
    Serve(std::io::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setting { name, value } => write!(out, "the variable {name} holds {value:?}, which is not usable"),
            Self::Runtime(_) => out.write_str("the async runtime did not start"),
            Self::Gateway(_) => out.write_str("the gateway address is not usable"),
            Self::Bind(_) => out.write_str("the port could not be bound"),
            Self::Serve(_) => out.write_str("the server stopped"),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runtime(source) | Self::Bind(source) | Self::Serve(source) => Some(source),
            Self::Gateway(source) => Some(source),
            Self::Setting { .. } => None,
        }
    }
}

impl Settings {
    /// Reads `BUILDER_PORT` and `GATEWAY`.
    pub(crate) fn from_env() -> Result<Self, Failure> {
        let port = match std::env::var("BUILDER_PORT") {
            Ok(value) => value.parse().map_err(|_| Failure::Setting { name: "BUILDER_PORT", value })?,
            Err(_) => 8080,
        };
        let gateway = std::env::var("GATEWAY").unwrap_or_else(|_| "http://blobs.internal".to_owned());
        Ok(Self { port, gateway })
    }
}

/// What every request shares.
struct Shared {
    http: Http,
    busy: AtomicBool,
}

/// Sends each line to the response as the build says it.
struct Sender(mpsc::UnboundedSender<Result<Bytes, std::io::Error>>);

impl Lines for Sender {
    fn line(&mut self, line: Vec<u8>) {
        // a closed receiver means the Durable Object stopped listening: the build runs to its end
        self.0.send(Ok(Bytes::from(line))).ok();
    }
}

/// The server.
pub(crate) struct Server;

impl Server {
    /// Serves until the process is stopped.
    pub(crate) async fn run(address: SocketAddr, settings: Settings) -> Result<(), Failure> {
        let http = Http::new(&settings.gateway).map_err(Failure::Gateway)?;
        let shared = Arc::new(Shared { http, busy: AtomicBool::new(false) });
        let app = Router::new()
            .route("/health", get(|| std::future::ready(StatusCode::OK)))
            .route(
                "/build",
                post(|state: State<Arc<Shared>>, body: Bytes| std::future::ready(Shared::build(state, body))),
            )
            .with_state(shared);
        let listener = tokio::net::TcpListener::bind(address).await.map_err(Failure::Bind)?;
        axum::serve(listener, app).await.map_err(Failure::Serve)
    }
}

impl Shared {
    fn build(State(shared): State<Arc<Self>>, body: Bytes) -> Response {
        if shared.busy.swap(true, Ordering::AcqRel) {
            return (StatusCode::CONFLICT, "a build is running\n").into_response();
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let worker = Arc::clone(&shared);
        std::thread::spawn(move || {
            let mut out = Sender(tx);
            match serde_json::from_slice::<Job>(&body) {
                Ok(job) => pollster::block_on(Runner::new(Via(worker.http.clone())).answer(&job, &mut out)),
                Err(error) => {
                    let chain = Chain::of(&error).0;
                    out.line(Frame::last(&Done::Failed { chain }).unwrap_or_default());
                }
            }
            worker.busy.store(false, Ordering::Release);
        });
        let stream = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|item| (item, rx)) });
        let mut response = Response::new(Body::from_stream(stream));
        response.headers_mut().insert("content-type", HeaderValue::from_static("application/x-ndjson"));
        response
    }
}
