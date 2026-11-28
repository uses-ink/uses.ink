//! The commands that publish a folder: `ink init`, `ink push`, `ink status`, `ink watch`,
//! `ink logs` and `ink export` (decisions 0077 and 0300).
//!
//! They talk to the signed API of `edge/api` through the machinery in [`crate::deploy`], and know
//! their folder by the link file `ink init` wrote.

mod export;
mod follow;
mod init;
mod link;
mod logs;
mod push;
mod said;
mod status;
pub(crate) mod view;
mod watch;

pub(crate) use export::Export;
pub(crate) use init::Init;
pub(crate) use link::Link;
pub(crate) use link::LinkError;
pub(crate) use logs::Logs;
pub(crate) use push::Push;
pub(crate) use status::Status;
pub(crate) use watch::Watch;
