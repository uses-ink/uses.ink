//! A folder read, as the files on disk or as a git repository at one commit, its `ink.toml`
//! parsed, and the site interpreted from both.

use std::collections::BTreeMap;
use std::path::Path;

use config::{Config, Parsed};
use engine::{BaseUrl, Blobs, Cache, Chosen, Engine, Formats, Host, Images, NoPins, RenderSettings, Theme, Understood};
use host_native::{Folder, Memory, Plugin, Read, Repository, Revision, Selected};
use model::record::{Build, Inputs};
use model::{Announcement, ContentPath, Diagnostic, Hash, Manifest, Notice, Problem, Snapshot, Subject, Version};

use crate::command::explain::asked::Asked;
use crate::command::format::Native;
use crate::command::pin::pins::Configured;
use crate::grammar::args::{Kind, Origin};
use crate::output::Io;
use crate::output::error::{Error, SourceError};
use crate::output::stage::{Plural, Sourced, StageLine, Verb};

/// The output folder when `ink build` is given no `-o`, inside the site's folder.
pub(crate) const DEFAULT_OUT: &str = ".ink/out";

/// The config file's path in the snapshot.
const CONFIG: &str = "ink.toml";

/// A folder to interpret.
#[derive(Debug)]
pub(crate) struct Source<'a> {
    pub(crate) dir: &'a Path,
    /// Folders in it holding this build's output, not read.
    pub(crate) output: Vec<ContentPath>,
    /// Whether it is read as a folder or a repository, and at which commit.
    origin: &'a Origin,
    /// The one decision whose ladder is traced, if one is asked for.
    pub(crate) asked: Option<Asked>,
}

/// How a folder is read, once [`Origin`] and the folder itself have said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Folder,
    /// A repository; `chosen` when nothing asked for it but the folder's `.git`, so it is said.
    Git {
        chosen: bool,
    },
}

/// Everything known after interpreting a folder.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) snapshot: Snapshot,
    pub(crate) store: Memory,
    /// The engine's decisions and site, `ink.toml`'s problems and the folder's notices among its
    /// diagnostics and notices.
    pub(crate) understood: Understood,
    /// What `ink.toml` said that applied.
    pub(crate) config: Config,
    /// The format the folder's markdown is read with natively.
    pub(crate) native: Native,
}

impl<'a> Source<'a> {
    /// The folder at `dir`, read as `origin` says; its default output folder, `.ink/out`, is not
    /// read when it exists.
    pub(crate) fn new(dir: &'a Path, origin: &'a Origin) -> Self {
        let output = DEFAULT_OUT.parse().ok().filter(|_| dir.join(DEFAULT_OUT).is_dir()).into_iter().collect();
        Self { dir, output, origin, asked: None }
    }

    /// How the folder is read: as `--source` says, else as a repository when it holds `.git`.
    /// `--rev` names a commit, so it needs a repository.
    fn reading(&self) -> Result<Reading, Error> {
        let versioned = std::fs::symlink_metadata(self.dir.join(".git")).is_ok();
        match (self.origin.source, self.origin.rev.is_some(), versioned) {
            (Some(Kind::Folder), true, _) | (None, true, false) => {
                Err(SourceError::Unversioned { dir: self.dir.to_path_buf() }.into())
            }
            (Some(Kind::Folder), false, _) | (None, false, false) => Ok(Reading::Folder),
            (Some(Kind::Git), _, _) | (None, true, true) => Ok(Reading::Git { chosen: false }),
            (None, false, true) => Ok(Reading::Git { chosen: true }),
        }
    }

    /// The folder read into `store`, with what the read has to say.
    fn read(&self, store: &mut Memory) -> Result<(Read, Vec<Notice>), Error> {
        let output = self.output.clone();
        let reading = self.reading()?;
        let read = match reading {
            Reading::Folder => Folder { output, ..Folder::new(self.dir) }.read(store),
            Reading::Git { .. } => {
                let revision = self.origin.rev.clone().map_or(Revision::Head, Revision::Spec);
                Repository { revision, output, ..Repository::new(self.dir) }.read(store)
            }
        }
        .map_err(SourceError::Refused)?;
        let mut notices = Vec::new();
        if let (Reading::Git { chosen: true }, Version::GitCommit(commit)) = (reading, read.snapshot.version()) {
            notices.push(Notice::new(Announcement::SourceGitChosen { commit: commit.to_string() }));
        }
        notices.extend(read.notices());
        notices.extend(read.snapshot.observed().lacks.iter().filter_map(model::Lack::notice));
        Ok((read, notices))
    }

    /// `ink.toml` of the snapshot, parsed; its problems are about the file.
    fn parse(snapshot: &Snapshot, store: &Memory) -> Parsed {
        let mut parsed = Parsed::default();
        let config_path: Option<ContentPath> = CONFIG.parse().ok();
        let entry = config_path.as_ref().and_then(|path| snapshot.entry(path).map(|entry| (path, entry.blob)));
        if let Some((path, blob)) = entry {
            let subject = Subject::File(path.clone());
            match store.read(&blob).map(|bytes| String::from_utf8(bytes.into_owned())) {
                Ok(Ok(text)) => {
                    parsed = Config::parse(&text);
                    for diagnostic in &mut parsed.diagnostics {
                        diagnostic.subject = Some(subject.clone());
                    }
                }
                Ok(Err(error)) => {
                    let problem = Problem::SourceFileEncoding { at: error.utf8_error().valid_up_to() as u64 };
                    parsed.diagnostics.push(Diagnostic::new(problem).on(subject));
                }
                Err(_) => {
                    let problem = Problem::SourceBlobMissing { path: path.clone() };
                    parsed.diagnostics.push(Diagnostic::new(problem).on(subject));
                }
            }
        }
        parsed
    }

    /// The source interpreted through the native format the folder calls for.
    pub(crate) fn load(self) -> Result<Loaded, Error> {
        self.interpret(|native| (native,))
    }

    /// The source interpreted through the formats `formats` gives for the native format the
    /// folder calls for.
    pub(crate) fn interpret<F: Formats>(self, formats: impl FnOnce(Native) -> F) -> Result<Loaded, Error> {
        let mut store = Memory::default();
        let (read, said) = self.read(&mut store)?;
        let snapshot = read.snapshot;
        let Parsed { config, diagnostics } = Self::parse(&snapshot, &store);
        let pins = Configured(&config);
        let asked = self.asked.as_ref().map(|Asked { code, subject }| (*code, subject.clone()));
        let chosen = Chosen::new(&snapshot, &pins, asked);
        let native = Native::try_from(chosen.format())?;
        let engine = Engine::new(&store, pins, formats(native), ());
        let mut understood = match self.asked {
            Some(Asked { code, subject }) => engine.trace(&snapshot, code, subject),
            None => engine.interpret(&snapshot),
        }
        .with(chosen);
        let stops = diagnostics.iter().any(|d| d.severity() == model::Severity::Error);
        understood.diagnostics.splice(0..0, diagnostics);
        if stops {
            understood.site = None;
        }
        understood.notices.splice(0..0, said);
        Ok(Loaded { snapshot, store, understood, config, native })
    }
}

/// The address a site is served at, and whether it was given or chosen.
#[derive(Clone, Debug)]
pub(crate) struct Address {
    pub(crate) base: BaseUrl,
    /// `build.address.default` when no address was given.
    pub(crate) chosen: Option<Notice>,
}

impl Address {
    /// The address when nothing says where the site is served: the preview's own.
    const DEFAULT: &'static str = "http://127.0.0.1:4000";

    /// `--base`, or the default with a notice saying so.
    pub(crate) fn from_flag(flag: Option<&str>) -> Result<Self, Error> {
        let written = flag.unwrap_or(Self::DEFAULT);
        let base: BaseUrl =
            written.parse().map_err(|source| SourceError::Base { written: written.to_owned(), source })?;
        let chosen =
            flag.is_none().then(|| Notice::new(Announcement::BuildAddressDefault { address: written.to_owned() }));
        Ok(Self { base, chosen })
    }
}

/// A site rendered, with everything said on the way from the folder to the deploy.
#[derive(Debug)]
pub(crate) struct Rendering {
    /// `None` when interpreting stopped on an error.
    pub(crate) deploy: Option<Manifest>,
    pub(crate) blobs: BTreeMap<Hash, Vec<u8>>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) notices: Vec<Notice>,
}

impl Loaded {
    /// Says what was read and what was understood of it, as two stage lines.
    pub(crate) fn staged(&self, io: &mut Io<'_>) -> Result<(), Error> {
        let files = self.snapshot.tree().iter().count();
        let read = format!("{} from {}", Plural(files, "file"), Sourced(self.snapshot.version()));
        io.stage(&StageLine::new(Verb::Read, read))?;
        let understood = &self.understood;
        let pages = understood.site.as_ref().map_or(0, |site| site.pages().len());
        let said = format!("{}, {}", Plural(pages, "page"), Plural(understood.decisions.len(), "decision"));
        io.stage(&StageLine::new(Verb::Understood, said))?;
        io.lap();
        Ok(())
    }

    /// Says the pages are rendered, and how long that took.
    pub(crate) fn rendered(&self, io: &mut Io<'_>) -> Result<(), Error> {
        let pages = self.understood.site.as_ref().map_or(0, |site| site.pages().len());
        let took = io.lap();
        io.stage(&StageLine::new(Verb::Rendered, Plural(pages, "page")).took(took))
    }

    /// The record of this build: its inputs, decisions, files and routes. The plugins are the
    /// ones compiled into ink, so none is listed.
    pub(crate) fn record(&self) -> Build {
        let config =
            CONFIG.parse().ok().and_then(|path: ContentPath| self.snapshot.entry(&path)).map(|entry| entry.blob);
        let inputs = Inputs::of(&self.snapshot, engine::RELEASE.into(), Vec::new(), config);
        self.understood.record(&self.snapshot, inputs)
    }

    /// Renders the site through the theme `[theme] use` chose (`ink:theme-quiet` when it names
    /// none), its images through the host's image work, if interpreting gave one.
    pub(crate) fn render<I: Images, C: Cache>(&self, address: &Address, host: Host<'_, I, C>) -> Rendering {
        match self.dressed(address) {
            Ok(theme) => self.through(address, &theme, host),
            Err(refused) => {
                let mut diagnostics = self.understood.diagnostics.clone();
                diagnostics.extend(refused);
                let mut notices = self.understood.notices.clone();
                notices.extend(address.chosen.clone());
                Rendering { deploy: None, blobs: BTreeMap::new(), diagnostics, notices }
            }
        }
    }

    /// The theme the components are asked for: the one `[theme] use` names, or the default one
    /// when it names none or one this host does not hold, which `render` refuses and says.
    pub(crate) fn plugin(&self) -> Plugin {
        self.config.theme_plugin().and_then(|asked| Plugin::named(&asked.value)).unwrap_or(Plugin::Quiet)
    }

    /// The tokens `[theme]` sets, each name and word as written: what a component is given.
    pub(crate) fn tokens(&self) -> Vec<(String, String)> {
        self.config.tokens().map(|(name, value)| (name.value.to_owned(), value.value.to_owned())).collect()
    }

    /// The theme `[theme]` chose with its tokens, or a diagnostic for each refusal, about
    /// `ink.toml` at the place it is written.
    fn dressed(&self, address: &Address) -> Result<Selected, Vec<Diagnostic>> {
        let file = CONFIG.parse().ok().map(Subject::File);
        Selected::choose(address.base.clone(), self.config.theme_plugin().as_ref(), self.config.tokens()).map_err(
            |refused| {
                let about = |diagnostic: Diagnostic| match &file {
                    Some(file) => diagnostic.on(file.clone()),
                    None => diagnostic,
                };
                refused.into_iter().map(about).collect()
            },
        )
    }

    /// Renders the site through `theme`, its images through `images`, if interpreting gave one.
    pub(crate) fn through<I: Images, T: Theme, C: Cache>(
        &self,
        address: &Address,
        theme: &T,
        host: Host<'_, I, C>,
    ) -> Rendering {
        let understood = &self.understood;
        let mut diagnostics = understood.diagnostics.clone();
        let mut notices = understood.notices.clone();
        notices.extend(address.chosen.clone());
        let Some(site) = &understood.site else {
            return Rendering { deploy: None, blobs: BTreeMap::new(), diagnostics, notices };
        };
        let engine = Engine::new(&self.store, NoPins, (), theme);
        let rendered = engine.render_with(site, &RenderSettings { base: address.base.clone() }, host);
        diagnostics.extend(rendered.diagnostics);
        notices.extend(rendered.notices);
        Rendering { deploy: Some(rendered.manifest), blobs: rendered.blobs, diagnostics, notices }
    }
}
