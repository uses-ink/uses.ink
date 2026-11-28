//! The watcher that stops a process group when `xtask` dies without running its destructors.
//!
//! `wrangler dev` runs in a process group of its own, so that [`Session`](super::session::Session)
//! can stop it and the `workerd` it starts with one signal. The farm stops a job by signalling the
//! job's own groups, which does not reach that one: a job that timed out or was cancelled left
//! wrangler running, and it held its port and its memory for hours. The guard holds the other end
//! of a pipe: when `xtask` ends for any reason (a signal, a kill, a panic) the kernel closes the
//! pipe, the guard reads the end of file and stops the group. Nothing is polled.

use std::os::unix::process::CommandExt as _;
use std::process::{Child, ChildStdin, Command, Stdio};

use crate::worker::fault::Fault;

/// The script of the watcher: waits for the end of its input, then asks the group `$1` to stop,
/// and kills it if it is still there after five seconds. It runs the `kill` program and not the
/// shell's own, whose handling of `--` and of a negative process id differs between shells (`dash`
/// on the CI runners and `bash` on the farm).
const SCRIPT: &str = r#"cat >/dev/null
env kill -TERM -- "-$1" 2>/dev/null || exit 0
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25; do
  env kill -0 -- "-$1" 2>/dev/null || exit 0
  sleep 0.2
done
env kill -KILL -- "-$1" 2>/dev/null"#;

/// A watcher over one process group, alive while this value is.
#[derive(Debug)]
pub(super) struct Guard {
    /// The watcher itself, kept so that it is not reaped before it is done.
    watcher: Child,
    /// The write end of its pipe: dropped, or closed by this process ending, it fires.
    pipe: Option<ChildStdin>,
}

impl Guard {
    /// Starts a watcher over the process group `group`. It runs in a group of its own, so that
    /// the signal that stops a job does not stop it before it stops `group`.
    pub(super) fn start(group: u32) -> Result<Self, Fault> {
        let mut command = Command::new("sh");
        command
            .args(["-c", SCRIPT, "guard"])
            .arg(group.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let mut watcher = command.spawn().map_err(|source| Fault::Spawn { program: "sh".to_owned(), source })?;
        let pipe = watcher.stdin.take();
        Ok(Self { watcher, pipe })
    }
}

impl Drop for Guard {
    /// Fires the watcher and waits until it has stopped the group, so it is not left as a zombie.
    fn drop(&mut self) {
        drop(self.pipe.take());
        // the watcher ends as soon as the group is gone, and after five seconds at most
        drop(self.watcher.wait());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A shell that sleeps in a group of its own, as wrangler does.
    fn sleeper() -> Child {
        Command::new("sleep").arg("60").stdin(Stdio::null()).process_group(0).spawn().unwrap()
    }

    #[test]
    fn a_guard_stops_its_group_when_its_pipe_closes() {
        let mut sleeper = sleeper();
        let guard = Guard::start(sleeper.id()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert!(sleeper.try_wait().unwrap().is_none(), "the group stopped before the guard fired");
        // the guard waits for the group to be reaped, so it fires on a thread while this one reaps it
        let firing = std::thread::spawn(move || drop(guard));
        let status = sleeper.wait().unwrap();
        assert!(!status.success(), "the group ended by itself: {status}");
        firing.join().unwrap();
    }
}
