//! The builds of the hosted Worker (decisions 0280 and 0281): the Durable Object that owns one
//! handle's builds, the control plane it works them with, and the route that reads their live
//! log. The logic is `edge-object-build`'s machine behind `edge-worker`'s `Building`; this
//! module is the shell around it, which only a Worker can run.

mod failure;
mod object;
mod route;
mod stack;
mod unbuilt;

pub(crate) use failure::Failure;
pub use object::BuildObject;
pub(crate) use route::Live;
pub(crate) use stack::Stack;
