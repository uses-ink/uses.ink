//! The control plane over the Worker's bindings, as the build object and its consumers hold it.

use std::sync::Arc;

use blob_r2::R2;
use control::{Control, Origin};
use db_d1::D1;
use edge_worker::{Hosting, Platform, Settings, Vars};
use queue_cf::{Cf, Queues};
use queue_rows::Local;
use secret_worker::Worker;
use worker::Env;

use super::Failure;
use crate::product::Unstarted;

/// The row adapter, shared by every port that reads rows.
type Store = Arc<D1>;

/// The control plane's adapters.
pub(crate) type Ports = Arc<(Store, R2, Cf<Store, Queues>, Worker)>;

/// The variables of an environment: a plain variable, else a secret.
pub(crate) struct Bindings<'a>(pub(crate) &'a Env);

impl Vars for Bindings<'_> {
    fn var(&self, name: &str) -> Option<String> {
        self.0.var(name).or_else(|_| self.0.secret(name)).ok().map(|value| value.to_string())
    }
}

/// What a build host works with.
pub(crate) struct Stack {
    pub(crate) control: Control<Ports>,
    pub(crate) settings: Settings,
    pub(crate) clock: Platform,
}

impl Stack {
    /// The time now, from the Worker's clock.
    pub(crate) fn clock_now(&self) -> jiff::Timestamp {
        clock::Clock::now(&self.clock)
    }

    /// The time now in unix milliseconds, as the build object counts it.
    pub(crate) fn millis(&self) -> u64 {
        u64::try_from(self.clock_now().as_millisecond()).unwrap_or(0)
    }

    fn bound<T>(name: &'static str, found: worker::Result<T>) -> Result<T, Failure> {
        found.map_err(|source| Failure::Product(Unstarted::Binding { name, source }))
    }

    /// The stack over `env`.
    pub(crate) fn of(env: &Env) -> Result<Self, Failure> {
        let vars = Bindings(env);
        let hosting = Hosting::read(&vars).map_err(|source| Failure::Product(Unstarted::Variables(source)))?;
        let settings = Settings::read(&vars, Control::<Ports>::ATTEMPTS).map_err(Failure::Settings)?;
        let db: Store = Arc::new(D1::new(Self::bound("DB", env.d1("DB"))?));
        let queue = Cf::new(Local::new(Arc::clone(&db)), Queues::new(Self::bound("WAKE", env.queue("WAKE"))?));
        let secret =
            Worker::from_env(env, Worker::KEY).map_err(|source| Failure::Product(Unstarted::Sealing(source)))?;
        let ports: Ports = Arc::new((db, R2::new(Self::bound("BUCKET", env.bucket("BUCKET"))?), queue, secret));
        let origin: Origin = hosting.origin().clone();
        Ok(Self { control: Control::new(ports, origin), settings, clock: Platform })
    }
}
