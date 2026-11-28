//! One run of `cargo xtask shoot`: the workspace, the host and the servers it started.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::fault::Fault;
use super::flags::Flags;
use super::host::Host;
use super::live::{Planted, Rig, Served, Servers};
use super::plan::{Login, Looks, Plan, Setting, Shot, Static};
use super::target::{Folder, Target};
use crate::report::{Line, Report};

/// What a run holds while it takes pictures.
#[derive(Debug)]
pub(super) struct Session {
    root: PathBuf,
    host: Host,
    flags: Flags,
    servers: Servers,
}

impl Session {
    /// The port the mock is served on, and the dashboard's.
    const MOCK: u16 = 8745;
    const DASH: u16 = 8744;

    /// A run in the workspace at `root`.
    pub(super) fn new(root: &Path, flags: &Flags) -> Self {
        Self { root: root.to_path_buf(), host: Host::new(root), flags: flags.clone(), servers: Servers::default() }
    }

    /// Says something in the report.
    fn say(report: &mut Report, text: String) {
        report.line(Line::Shoot { text });
    }

    /// The `ink` binary, built.
    fn ink(&self) -> Result<PathBuf, Fault> {
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args(["build", "-p", "uses-ink-cli"]).current_dir(&self.root);
        Host::run(cargo)?;
        Ok(self.root.join("target/debug/ink"))
    }

    /// Puts the lockfile in the report between markers, as the farm's log is the way back.
    pub(super) fn lock(&self, report: &mut Report) -> Result<(), Fault> {
        let text = self.host.resolve()?;
        Self::say(
            report,
            format!(
                "=====BEGIN tools/shoot/package-lock.json=====\n{text}\n=====END tools/shoot/package-lock.json====="
            ),
        );
        Ok(())
    }

    /// Installs the packages and the browser. A failed download is said, not fatal: the driver
    /// tries the static build of `@sparticuz/chromium` next and fails with every cause if none starts.
    fn prepare(&self, report: &mut Report) -> Result<(), Fault> {
        self.host.install()?;
        if let Err(fault) = self.host.fetch() {
            Self::say(report, format!("browser download failed, trying the static build: {fault}"));
        }
        Ok(())
    }

    /// Whether a browser starts here.
    pub(super) fn probe(&mut self, report: &mut Report) -> Result<(), Fault> {
        self.prepare(report)?;
        self.host.drive(&Plan {
            probe: true,
            out: self.root.join(Target::OUT),
            widths: Vec::new(),
            shots: Vec::new(),
            serve: None,
            logins: Vec::new(),
        })
    }

    /// Takes the pictures of `shots`, and stops the servers whatever happened.
    fn finish(&mut self, report: &mut Report, shots: Vec<Shot>, serve: Option<Static>) -> Result<(), Fault> {
        self.finish_as(report, shots, Setting { serve, logins: Vec::new() })
    }

    /// As `finish`, with sign-ins the shots refer to.
    fn finish_as(&mut self, report: &mut Report, shots: Vec<Shot>, setting: Setting) -> Result<(), Fault> {
        let Setting { serve, logins } = setting;
        let plan = Plan {
            probe: false,
            out: self.root.join(Target::OUT),
            widths: self.flags.widths.clone(),
            shots,
            serve,
            logins,
        };
        let driven = self.prepare(report).and_then(|()| self.host.drive(&plan));
        let stopped = std::mem::take(&mut self.servers).stop();
        driven?;
        stopped?;
        Self::say(report, format!("pictures are in {}", self.root.join(Target::OUT).display()));
        Ok(())
    }

    /// The landing page and the docs, built and served.
    pub(super) fn site(&mut self, report: &mut Report) -> Result<(), Fault> {
        self.ink()?;
        let mut shots = Vec::new();
        for folder in Folder::ALL {
            folder.build(&self.root)?;
            self.servers.add(folder.serve(&self.root)?);
            shots.extend(folder.shots(&self.root)?);
            Self::say(report, format!("{} built and served on {}", folder.dir, folder.address()));
        }
        self.finish(report, shots, None)
    }

    /// The pictures of the dashboard and the sign-ins they need, after the data is planted.
    fn views(planted: &Planted) -> (Vec<Shot>, Vec<Login>) {
        let base = format!("http://api.localhost:{}", Self::DASH);
        let shot = |name: &str, route: &str, login: Option<&str>| Shot {
            login: login.map(str::to_owned),
            ..Shot::at(format!("dash-{name}"), format!("{base}{route}"))
        };
        let shots = vec![
            shot("signin", "/signin", None),
            Shot { status: 401, ..shot("error-401", "/account", None) },
            shot("site", "/diary", Some("owner")).seen(&Looks::SITE),
            shot("understood", "/diary/understood", Some("owner")),
            shot("deploys", "/diary/deploys", Some("owner")).seen(&Looks::DEPLOYS),
            shot("settings", "/diary/settings", Some("owner")).seen(&Looks::SETTINGS),
            shot("account", "/account", Some("owner")),
            shot("approve", &planted.approve, Some("owner")),
            Shot { status: 404, ..shot("error-404", "/nobody-here", Some("owner")) },
            shot("fresh", "/account", Some("newcomer")),
        ];
        let logins = vec![
            Login { name: "owner".to_owned(), url: planted.owner.clone() },
            Login { name: "newcomer".to_owned(), url: planted.newcomer.clone() },
        ];
        (shots, logins)
    }

    /// The dashboard of `ink serve --data`: a data folder the real `ink` plants a site, deploys, a
    /// domain claim and an organization in, drawn signed out, as its owner and as a newcomer.
    pub(super) fn dashboard(&mut self, report: &mut Report) -> Result<(), Fault> {
        let ink = self.ink()?;
        let home = self.root.join(Host::HOME).join("dash");
        std::fs::remove_dir_all(&home).or_else(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(Fault::File { path: home.clone(), source })
            }
        })?;
        let (data, sites, log) = (home.join("data"), home.join("sites"), home.join("serve.log"));
        for dir in [&data, &sites] {
            std::fs::create_dir_all(dir).map_err(|source| Fault::File { path: dir.clone(), source })?;
        }
        let rig = Rig::new(&ink, &home, Self::DASH, &log);
        let address = SocketAddr::from(([127, 0, 0, 1], Self::DASH));
        let mut command = Command::new(&ink);
        command
            .arg("serve")
            .arg(&sites)
            .args(["--addr", &address.to_string(), "--api-host", "api.localhost", "--origin"])
            .arg(format!("http://api.localhost:{}", Self::DASH))
            .arg("--data")
            .arg(&data)
            .args(rig.flags());
        self.servers.add(Served::start(command, "dashboard", address, &log)?);
        let mut planted = rig.plant(&data)?;
        if let Some(asking) = planted.asking.take() {
            self.servers.add(asking);
        }
        Self::say(
            report,
            "planted: a site with three deploys, a domain claim, an organization with a member".to_owned(),
        );
        let (shots, logins) = Self::views(&planted);
        self.finish_as(report, shots, Setting { serve: None, logins })
    }

    /// The mock's pages, served by the driver from `--from`.
    pub(super) fn mock(&mut self, report: &mut Report) -> Result<(), Fault> {
        let from = self.root.join(self.flags.from.as_deref().unwrap_or_else(|| Path::new("tools/shoot/mock")));
        if !from.join("index.html").is_file() {
            return Err(Fault::Mock { path: from });
        }
        let port = Self::MOCK;
        let page =
            |name: &str, route: &str| Shot::at(format!("mock-{name}"), format!("http://127.0.0.1:{port}/{route}"));
        let shots = vec![
            page("landing", "index.html").boxed(),
            page("reader", "reader/index.html"),
            page("post", "reader/post.html"),
            page("dash-site", "dashboard/site.html").settled(3000).boxed(),
            page("dash-understood", "dashboard/understood.html").settled(3000),
            page("dash-deploys", "dashboard/deploys.html").settled(3000),
            page("dash-settings", "dashboard/settings.html").settled(3000),
        ];
        self.finish(report, shots, Some(Static { root: from, port }))
    }
}
