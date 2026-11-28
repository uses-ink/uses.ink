//! The product Worker (decision 0201): one `fetch` that answers the API on its own host and serves
//! sites on every other, over D1, R2, Queues, a secret binding and the nonce Durable Object.
//!
//! It is a Worker's alone: a binding and a request exist nowhere else, so a native build of this
//! crate is empty. The bindings and variables it reads are declared in `wrangler.toml` beside it,
//! and `README.md` says what a deploy needs.

#![cfg(target_arch = "wasm32")]

mod builds;
mod object;
mod product;

pub use builds::BuildObject;
pub use object::NonceObject;
use product::Product;
use worker::{Context, Env, MessageBatch, Request, Response, Result, ScheduleContext, ScheduledEvent, event};

/// The Worker's `fetch`: the isolate's product answers, or says why it could not start.
#[event(fetch)]
pub async fn fetch(request: Request, env: Env, ctx: Context) -> Result<Response> {
    // only a loopback the build object made carries these props: the builder's container asks
    if let Some(egress) = builds::Egress::of(&ctx) {
        return egress.respond(request, &env).await;
    }
    match Product::of(&env) {
        Ok(product) => match builds::Live::of(&request) {
            Some(live) => live.respond(&product, &env, request).await,
            None => product.respond(request, &ctx).await,
        },
        Err(error) => error.respond(),
    }
}

/// A Cron tick (decision 0283): polls one window of the watched sites and hands out what is due.
/// A failure is logged and rethrown, so the platform counts the invocation as failed.
#[event(scheduled)]
pub async fn scheduled(event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let ticked = match builds::Tick::of(&env) {
        Ok(tick) => tick.run(event.schedule()).await,
        Err(error) => Err(error),
    };
    match ticked {
        Ok(drained) => worker::console_log!("tick: {drained:?}"),
        Err(error) => worker::console_error!("tick failed: {error}"),
    }
}

/// A wake-up from the queue (decision 0132): its body says nothing, the rows are read.
#[event(queue)]
pub async fn queue(batch: MessageBatch<serde::de::IgnoredAny>, env: Env, _ctx: Context) -> Result<()> {
    let drained = match builds::Stack::of(&env) {
        Ok(stack) => builds::Wake::of(&env, &stack).drain().await,
        Err(failure) => Err(worker::Error::from(failure)),
    };
    match drained {
        Ok(drained) => {
            worker::console_log!("wake: {drained:?}");
            batch.ack_all();
            Ok(())
        }
        Err(error) => {
            worker::console_error!("wake failed: {error}");
            batch.retry_all();
            Err(error)
        }
    }
}
