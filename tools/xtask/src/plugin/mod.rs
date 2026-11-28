//! The Obsidian plugin's gate (decision 0332): its packages installed from the committed
//! lockfile, its types checked, its bundle built and its tests run, all with the node and npm the
//! worker stage uses. Only the `x86_64` build hosts have them, so the farm job is placed there.

use std::path::Path;

use crate::check::Step;
use crate::error::Error;
use crate::report::Report;
use crate::worker::{Fault, Shell};

/// The plugin's folder, relative to the root.
const DIR: &str = "plugins/obsidian";

/// The plugin's checks, as one step of the gate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plugin;

impl Plugin {
    /// Installs from the lockfile, then runs each of the plugin's scripts in order.
    fn gate(shell: &Shell) -> Result<(), Fault> {
        let dir = shell.root().join(DIR);
        let lock = dir.join("package-lock.json");
        if !lock.exists() {
            return Err(Fault::Lock { path: lock });
        }
        let mut install = shell.command("npm", &dir);
        install.arg("ci");
        Shell::run(install)?;
        for script in ["check", "build", "test"] {
            let mut command = shell.command("npm", &dir);
            command.args(["run", script]);
            Shell::run(command)?;
        }
        Ok(())
    }
}

impl Step for Plugin {
    fn run(&self, root: &Path, report: &mut Report) {
        if let Err(fault) = Self::gate(&Shell::new(root)) {
            report.fail(Error::Plugin { fault });
        }
    }
}

impl std::fmt::Display for Plugin {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "npm ci, check, build and test in {DIR}")
    }
}
