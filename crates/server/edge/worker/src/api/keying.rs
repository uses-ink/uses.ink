//! What keys and their enrolment are set by on the Worker (decision 0271): lifetimes, the gate
//! of the approval codes and the rates of asking, as typed values read from variables.

use control::keys::Settings;
use control::signin::Ttl;
use edge_api::{Closing, Rate};

use crate::api::reading::Reading;
use crate::api::{Unready, Vars};

/// The lifetimes of keys, how the approval gate closes, and the rates of asks that need no key.
#[derive(Clone, Copy, Debug)]
pub struct Keying {
    settings: Settings,
    closing: Closing,
    enrolments: Option<Rate>,
    reports: Option<Rate>,
}

impl Keying {
    /// Reads the variables, each over the self-host's default: `KEY_DEVICE`, `KEY_DEPLOY` and
    /// `KEY_CEILING` (how long a key lives, as `180d`), `ENROL_TTL` (how long a person has to
    /// approve), `ENROL_GUESSES`, `ENROL_WAITING` and `ENROL_CLOSED` (when the gate closes and for
    /// how long), and `ENROL_LIMIT` and `ABUSE_LIMIT` (asks from one source, as `5/1h`).
    pub(crate) fn read<V: Vars>(reading: &Reading<'_, V>) -> Result<Self, Unready> {
        let defaults = Settings::default();
        let ttl = |name: &'static str, default: Ttl| Ok::<_, Unready>(reading.parsed::<Ttl>(name)?.unwrap_or(default));
        let settings = Settings {
            device: ttl("KEY_DEVICE", defaults.device)?,
            deploy: ttl("KEY_DEPLOY", defaults.deploy)?,
            ceiling: ttl("KEY_CEILING", defaults.ceiling)?,
            enrol: ttl("ENROL_TTL", defaults.enrol)?,
            kept: defaults.kept,
        };
        let rules = Closing::default();
        let guesses = match reading.number("ENROL_GUESSES")? {
            Some(guesses) => u32::try_from(guesses).map_err(Unready::invalid("ENROL_GUESSES"))?,
            None => rules.guesses,
        };
        let closing = Closing {
            guesses,
            waiting: reading.number("ENROL_WAITING")?.unwrap_or(rules.waiting),
            closed: ttl("ENROL_CLOSED", rules.closed)?,
        };
        Ok(Self {
            settings,
            closing,
            enrolments: reading.parsed::<Rate>("ENROL_LIMIT")?,
            reports: reading.parsed::<Rate>("ABUSE_LIMIT")?,
        })
    }

    /// The lifetimes of keys and of an ask.
    pub const fn settings(&self) -> Settings {
        self.settings
    }

    /// How the gate of the approval codes closes.
    pub const fn closing(&self) -> Closing {
        self.closing
    }

    /// The rate of asks to enrol from one source, when the operator set one.
    pub const fn enrolments(&self) -> Option<Rate> {
        self.enrolments
    }

    /// The rate of abuse reports from one source, when the operator set one.
    pub const fn reports(&self) -> Option<Rate> {
        self.reports
    }
}
