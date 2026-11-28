//! The jobs of a host: its holders, its running and queued rows.

use std::time::Duration;

use crate::cli::name::JobId;
use crate::host::{JobReadFault, Load};

/// One job a host lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobRow {
    pub(crate) id: JobId,
    pub(crate) state: JobState,
    /// Seconds since the epoch: when it started, was queued or ended.
    pub(crate) at: u64,
    pub(crate) shown: String,
    /// The probe's line, when it could not say how the job ended ([`JobState::Unknown`]).
    pub(crate) quoted: Option<String>,
}

/// Where a listed job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobState {
    Queued,
    Running,
    /// Ended with `code` after `ran`.
    Done {
        code: i32,
        ran: Duration,
    },
    /// Its body died without a result.
    Lost,
    /// It ended, and the host holds no exit code that is a number.
    Unknown,
}

/// Who holds a busy slot: the body of the job that took it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Holder {
    pub(crate) slot: u32,
    pub(crate) pid: u32,
    /// Seconds since the epoch: when it took the slot.
    pub(crate) since: u64,
    /// Whether that process still runs; if not, something else keeps the lock.
    pub(crate) alive: bool,
}

impl Holder {
    /// How long a slot may be busy on a quiet host before it looks stuck.
    pub(super) const PATIENCE: u64 = 300;
    /// A load under this, in hundredths, is a host doing nothing.
    pub(super) const QUIET: Load = Load(100);

    /// Reads `<slot> <pid> <since> <alive|gone>`.
    pub(super) fn read(rest: &str) -> Option<Self> {
        let mut words = rest.split(' ');
        let slot = words.next()?.parse().ok()?;
        let pid = words.next()?.parse().ok()?;
        let since = words.next()?.parse().ok()?;
        let alive = match words.next()? {
            "alive" => true,
            "gone" => false,
            _ => return None,
        };
        Some(Self { slot, pid, since, alive })
    }
}

impl JobRow {
    /// Reads `<id> <state> <epoch> ...`: a finished job's rest is `<rc> <secs> <command>`, any
    /// other's is the command. A finished job whose code is not a number is [`JobState::Unknown`],
    /// and keeps the line it was read from.
    pub(super) fn read(rest: &str) -> Result<Self, JobReadFault> {
        let mut words = rest.splitn(4, ' ');
        let id: JobId = words.next().unwrap_or("").parse().map_err(JobReadFault::Id)?;
        let state = words.next().unwrap_or("");
        let at: u64 = words.next().unwrap_or("").parse().map_err(JobReadFault::Int)?;
        let tail = words.next().unwrap_or("");
        let (state, shown) = match state {
            "queued" => (JobState::Queued, tail),
            "running" => (JobState::Running, tail),
            "lost" => (JobState::Lost, tail),
            "unknown" => (JobState::Unknown, tail),
            "done" => Self::ended(tail),
            other => return Err(JobReadFault::State { given: other.to_owned() }),
        };
        let quoted = (state == JobState::Unknown).then(|| rest.to_owned());
        Ok(Self { id, state, at, shown: shown.to_owned(), quoted })
    }

    /// Reads `<rc> <secs> <command>`; with no number for `rc` the job ended in a way unknown.
    fn ended(tail: &str) -> (JobState, &str) {
        let mut parts = tail.splitn(3, ' ');
        let code = parts.next().unwrap_or("").parse::<i32>();
        let ran = parts.next().unwrap_or("").parse::<u64>();
        match (code, ran) {
            (Ok(code), Ok(ran)) => (JobState::Done { code, ran: Duration::from_secs(ran) }, parts.next().unwrap_or("")),
            (Err(_), Ok(_)) => (JobState::Unknown, parts.next().unwrap_or("")),
            _ => (JobState::Unknown, tail),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{Host, Snapshot};

    const PROBE: [&str; 9] = [
        "now 10000",
        "arch x86_64",
        "cores 12",
        "load 0.20",
        "slots 2",
        "slot 0 busy",
        "holder 0 4242 9000 alive",
        "slot 1 free",
        "queued 0",
    ];

    #[test]
    fn a_busy_slot_shows_its_holder_and_is_wedged_when_old_on_a_quiet_host() {
        let snap = Snapshot::read(&Host::local(), &PROBE.join("\n")).unwrap();
        assert_eq!(snap.holders, [Holder { slot: 0, pid: 4242, since: 9000, alive: true }]);
        let shown = snap.to_string();
        assert!(shown.contains("slot 0 held by pid 4242 for 1000 s") && shown.contains("wedged?"), "{shown}");
        let young = PROBE.join("\n").replace("9000", "9900");
        assert!(!Snapshot::read(&Host::local(), &young).unwrap().to_string().contains("wedged?"));
        let busy = PROBE.join("\n").replace("load 0.20", "load 5.00");
        assert!(
            !Snapshot::read(&Host::local(), &busy).unwrap().to_string().contains("wedged?"),
            "a busy host is working"
        );
        let gone = busy.replace("alive", "gone");
        let shown = Snapshot::read(&Host::local(), &gone).unwrap().to_string();
        assert!(shown.contains("gone") && shown.contains("wedged?"), "{shown}");
        assert!(Snapshot::read(&Host::local(), &PROBE.join("\n").replace("alive", "maybe")).is_err());
    }

    /// The line a host printed for a job killed by its timeout whose `rc` was read empty.
    const EMPTY: &str = "job farm-a.1a222a2111c0 done 1795879479  1503 cargo nextest run --locked";

    #[test]
    fn a_job_with_an_empty_exit_is_unknown_and_quotes_its_line() {
        let row = JobRow::read(EMPTY.strip_prefix("job ").unwrap()).unwrap();
        assert_eq!(row.state, JobState::Unknown);
        assert_eq!((row.at, row.shown.as_str()), (1_795_879_479, "cargo nextest run --locked"));
        assert_eq!(row.quoted.as_deref(), EMPTY.strip_prefix("job "));
        let junk = JobRow::read("farm-a.1a2 done 5 x y cargo check").unwrap();
        assert_eq!((junk.state, junk.shown.as_str()), (JobState::Unknown, "x y cargo check"));
    }

    #[test]
    fn one_unreadable_job_line_does_not_fail_the_probe() {
        let text =
            format!("{}\n{EMPTY}\njob not-a-job done 1 0 1 x\njob farm-a.1a2 done 5 0 7 cargo check", PROBE.join("\n"));
        let snap = Snapshot::read(&Host::local(), &text).unwrap();
        assert_eq!(snap.jobs.len(), 2);
        assert_eq!(snap.jobs.first().map(|job| job.state), Some(JobState::Unknown));
        assert_eq!(
            snap.jobs.get(1).map(|job| job.state),
            Some(JobState::Done { code: 0, ran: Duration::from_secs(7) })
        );
        let [bad] = snap.unread.as_slice() else { panic!("{:?}", snap.unread) };
        assert!(bad.contains("job not-a-job done 1 0 1 x"), "{bad}");
        let shown = snap.to_string();
        assert!(shown.contains("unknown") && shown.contains("1795879479  1503"), "{shown}");
        assert!(shown.contains("not-a-job"), "{shown}");
    }
}
