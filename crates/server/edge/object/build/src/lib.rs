//! The state machine of the Durable Object that owns the builds of one handle (decision 0281),
//! without a Worker in it, so it is tested natively and the object is a thin shell around it.
//!
//! A [`Machine`] holds at most one running build. An attempt is [`Machine::start`]ed with the
//! queue's own count of the delivery, so the number of tries is the queue's and never a second
//! one; it holds a lease that every event ([`Machine::emit`]) and quiet beat renews, and that
//! [`Machine::reap`] ends when it runs out, as it ends an attempt past its wall time. A failed
//! attempt with tries left is a [`State::Waiting`] with a backoff; one without is
//! [`State::Ended`] with the reason, a row that stays readable. [`Machine::cancel`] always ends
//! in a terminal state. The live log is the typed `build::Event` stream in a bounded [`Ring`]
//! whose events are numbered for life, read by [`Cursor`]: a reader that fell behind is told it
//! was [`Page::Truncated`], never skipped silently.
//!
//! The machine reads no clock: every call says what time it is.

mod limits;
mod machine;
mod ring;
mod state;
mod time;

pub use limits::{Backoff, LimitError, Limits};
pub use machine::{Cancelled, Finished, Machine, Next, Outcome, Reaped, Refused, Stale, Start, Started};
pub use ring::{Cursor, Entry, Page, Ring};
pub use state::{Ending, Last, Reason, Row, Run, State, Wait};
pub use time::Time;
