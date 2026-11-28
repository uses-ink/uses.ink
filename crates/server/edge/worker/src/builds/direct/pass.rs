//! One pass over the queue of builds, worked by [`Direct`] until it is empty.

use std::time::Duration;

use clock::Clock;
use control::{Control, Ports, Worked};
use watch::{Done, Worker};

use super::Direct;

/// A pass over the queue: it takes requests off the queue one at a time, each built by
/// [`Direct`], and stops when the queue is empty, a step failed, or the pass has worked its rounds.
#[derive(Debug)]
pub struct Pass<P: Ports, K> {
    control: Control<P>,
    ports: P,
    clock: K,
}

impl<P: Ports + Clone + 'static, K: Clock + Clone> Pass<P, K> {
    /// How many requests one pass works at most, so a request does not run the isolate for long.
    pub const ROUNDS: usize = 8;

    /// How long a request is held for a build before the queue offers it again.
    const LEASE: Duration = Duration::from_secs(120);

    /// What a worker rests on an empty queue; a pass never rests.
    const IDLE: Duration = Duration::from_secs(1);

    /// Builds over `control` and its `ports`, read by `clock`.
    pub const fn new(control: Control<P>, ports: P, clock: K) -> Self {
        Self { control, ports, clock }
    }

    /// Works the queue, and says what each step came to.
    pub async fn run(&self) -> Vec<Done> {
        let direct = Direct::new(self.ports.clone(), self.clock.clone());
        let worker = Worker::new(&self.control, direct, self.clock.clone(), (Self::LEASE, Self::IDLE));
        let mut done = Vec::new();
        for _ in 0..Self::ROUNDS {
            let step = worker.step().await;
            let last = matches!(&step, Done::Worked(Worked::Idle) | Done::Failed(_));
            done.push(step);
            if last {
                break;
            }
        }
        done
    }
}
