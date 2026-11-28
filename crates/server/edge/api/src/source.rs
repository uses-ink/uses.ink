//! Source upload: the tree of a folder, the blobs it is missing, and the build of it (`ink push`,
//! decision 0076).
//!
//! Three calls on one path. `POST` takes the tree (`uses.tree/v1`: every file by path, hash, size
//! and time), and answers which of its blobs the site's tenant does not hold yet, or, when it holds
//! them all, stores the tree, queues a build of it and says which build. `PUT` takes a tar archive
//! of blobs, each named by its hash, checks every one against its name and stores it. `GET` gives
//! the files of the latest tree back as a tar archive. The server keeps no upload session: the
//! tenant's blobs are the state, so an upload that stopped is resumed by sending the tree again,
//! and a request holds in memory at most the operator's `part` limit.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;

use authority_dns::Resolver;
use authority_forge::Transport;
use blob::{Blob, Chunks, Tenant};
use build::{BuildId, Tree, TreeError, Trigger};
use clock::{Clock, Draw};
use control::{NewJob, Ports, Requested, Site, SiteKind};
use model::{Bytes, ContentPath, Hash};
use serde::{Deserialize, Serialize};

use crate::Api;
use crate::archive::{self, Writer};
use crate::auth::credential::{Credentials, Principal};
use crate::fault::Fault;
use crate::limits::Limits;
use crate::reply::{Media, Reply, Status};

/// Why a tree or a batch of blobs is not taken.
#[derive(Debug)]
#[non_exhaustive]
pub enum Sourced {
    /// The body is not a tree.
    Tree(TreeError),
    /// More files than the limit.
    Files {
        /// How many the tree lists.
        count: u64,
        /// The limit.
        limit: u64,
    },
    /// A file larger than the limit.
    File {
        /// The file.
        path: ContentPath,
        /// Its size.
        size: Bytes,
        /// The limit.
        limit: u64,
    },
    /// A file larger than one request may carry.
    Part {
        /// The file.
        path: ContentPath,
        /// Its size.
        size: Bytes,
        /// The limit of a request's files together.
        limit: u64,
    },
    /// All files together larger than the limit.
    Total {
        /// Their size.
        size: Bytes,
        /// The limit.
        limit: u64,
    },
    /// A path longer than the limit.
    Name {
        /// The path.
        path: ContentPath,
        /// The limit.
        limit: usize,
    },
    /// A blob of the tree is held with another size than the tree says.
    Size {
        /// The file.
        path: ContentPath,
        /// What the tree says.
        listed: Bytes,
        /// What is held.
        held: Bytes,
    },
    /// An entry of a batch whose name is no hash.
    Unnamed {
        /// The name.
        name: String,
    },
    /// An entry of a batch whose bytes are not the hash it is named for.
    Mismatch {
        /// The name.
        name: Hash,
        /// What the bytes hash to.
        found: Hash,
    },
    /// The site takes builds of a git repository, not uploads.
    NotUpload,
    /// No tree has been pushed to the site.
    NoSource,
    /// The tree names a blob the tenant does not hold: a blob removed since the tree was stored.
    Absent {
        /// The blob.
        blob: Hash,
    },
    /// The zip archive a page posted cannot be read.
    Zip(archive::ZipError),
    /// The form a page posted is not one file.
    Form(archive::MultipartError),
}

impl fmt::Display for Sourced {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tree(_) => out.write_str("the body is not a tree of files"),
            Self::Files { count, limit } => write!(out, "the tree lists {count} files, over the limit of {limit}"),
            Self::File { path, size, limit } => {
                write!(out, "{path} is {} bytes, over the limit of {limit} a file", size.count())
            }
            Self::Part { path, size, limit } => write!(
                out,
                "{path} is {} bytes, more than the {limit} one upload request carries: the operator raises `--upload-part`",
                size.count()
            ),
            Self::Total { size, limit } => {
                write!(out, "the files hold {} bytes, over the limit of {limit}", size.count())
            }
            Self::Name { path, limit } => write!(out, "the path {path} is longer than the limit of {limit} bytes"),
            Self::Size { path, listed, held } => {
                write!(out, "{path} is listed as {} bytes, and the blob held is {} bytes", listed.count(), held.count())
            }
            Self::Unnamed { name } => write!(out, "{name:?} is no hash: a batch names each blob by its hash"),
            Self::Mismatch { name, found } => write!(out, "the blob named {name} hashes to {found}"),
            Self::NotUpload => out.write_str("this site is built from a git repository: it takes no upload"),
            Self::NoSource => out.write_str("no tree has been pushed to this site yet"),
            Self::Absent { blob } => write!(out, "the tree lists {blob}, which is no longer held"),
            Self::Zip(_) => out.write_str("the zip archive cannot be read"),
            Self::Form(_) => out.write_str("the form is not one file"),
        }
    }
}

impl Error for Sourced {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Tree(source) => Some(source),
            Self::Zip(source) => Some(source),
            Self::Form(source) => Some(source),
            _ => None,
        }
    }
}

impl Sourced {
    /// The name the refusal is answered under.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Tree(_) => "source.tree.unreadable",
            Self::Files { .. } => "source.files.over",
            Self::File { .. } => "source.file.over",
            Self::Part { .. } => "source.part.over",
            Self::Total { .. } => "source.total.over",
            Self::Name { .. } => "source.name.over",
            Self::Size { .. } => "source.size.mismatch",
            Self::Unnamed { .. } => "source.blob.unnamed",
            Self::Mismatch { .. } => "source.blob.mismatch",
            Self::NotUpload => "source.site.not-upload",
            Self::NoSource => "source.tree.none",
            Self::Absent { .. } => "source.blob.absent",
            Self::Zip(_) => "source.zip.unreadable",
            Self::Form(_) => "source.form.unreadable",
        }
    }

    /// The status it is answered with.
    pub const fn status(&self) -> Status {
        match self {
            Self::Files { .. } | Self::File { .. } | Self::Part { .. } | Self::Total { .. } | Self::Name { .. } => {
                Status::TooLarge
            }
            Self::NoSource => Status::NotFound,
            Self::Zip(
                archive::ZipError::Files { .. } | archive::ZipError::File { .. } | archive::ZipError::Total { .. },
            ) => Status::TooLarge,
            Self::Tree(_) | Self::Zip(_) | Self::Form(_) => Status::BadRequest,
            _ => Status::Unprocessable,
        }
    }
}

/// What a tree sent to `POST /v1/sites/{site}/source` came to.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Probed {
    /// Blobs are missing: send them, then send the tree again.
    Missing {
        /// The tree's hash.
        tree: Hash,
        /// The blobs the tenant does not hold, each once.
        missing: Vec<Hash>,
        /// How many bytes of files one `PUT` takes.
        part: u64,
    },
    /// Every blob is held: the tree is stored and a build of it is queued.
    Queued {
        /// The tree's hash.
        tree: Hash,
        /// The build.
        build: BuildId,
        /// How many files the tree lists.
        files: u64,
        /// How many bytes they hold.
        bytes: Bytes,
    },
    /// A build with this key is queued already.
    Duplicate,
}

/// What a batch sent to `PUT /v1/sites/{site}/source` came to.
#[derive(Debug, Serialize)]
pub struct Stored {
    /// How many blobs the batch held.
    pub blobs: u64,
    /// How many of them were new.
    pub created: u64,
    /// How many bytes it held.
    pub bytes: Bytes,
}

impl Limits {
    /// Whether `tree` is within these limits, and which limit it is over when not.
    pub(crate) fn admit(&self, tree: &Tree) -> Result<(), Sourced> {
        let count = tree.files().len() as u64;
        if count > self.files {
            return Err(Sourced::Files { count, limit: self.files });
        }
        for leaf in tree.files() {
            if leaf.path.as_str().len() > self.name {
                return Err(Sourced::Name { path: leaf.path.clone(), limit: self.name });
            }
            if leaf.size.count() > self.file {
                return Err(Sourced::File { path: leaf.path.clone(), size: leaf.size, limit: self.file });
            }
            if leaf.size.count() > self.part {
                return Err(Sourced::Part { path: leaf.path.clone(), size: leaf.size, limit: self.part });
            }
        }
        if tree.total().count() > self.archive {
            return Err(Sourced::Total { size: tree.total(), limit: self.archive });
        }
        Ok(())
    }

    /// What one batch of blobs may hold.
    pub const fn parts(&self) -> archive::Limits {
        archive::Limits { files: self.files, file: self.file, total: self.part, name: self.name }
    }
}

/// What starts a build of an uploaded tree: the build's id, and when it was asked for.
#[derive(Clone, Copy, Debug)]
pub struct Started {
    /// Sixteen fresh bytes, the build's id.
    pub id: [u8; 16],
    /// When it was asked for.
    pub at: jiff::Timestamp,
}

/// What a folder sent for a site comes to, whoever sent it: a signed `ink push`, or a person's
/// session on the dashboard (decision 0330). The caller has decided the site is the sender's.
#[derive(Debug)]
pub struct Sources<'a, P: Ports> {
    control: &'a control::Control<P>,
    limits: &'a Limits,
}

impl<'a, P: Ports + 'static> Sources<'a, P> {
    /// The uploads of `control`, within `limits`.
    pub const fn new(control: &'a control::Control<P>, limits: &'a Limits) -> Self {
        Self { control, limits }
    }

    /// The tenant of `site`, when the site takes uploads.
    pub fn tenant(site: &Site) -> Result<Tenant, Fault<P>> {
        if site.source != build::Source::Upload {
            return Err(Fault::Source(Sourced::NotUpload));
        }
        Ok(Tenant::try_from(site.id).map_err(control::Refusal::Tenant)?)
    }

    /// The bytes of a blob of the tenant.
    async fn held(&self, tenant: &Tenant, blob: Hash) -> Result<Vec<u8>, Fault<P>> {
        let read = self.control.ports().blob().get(tenant, blob).await.map_err(|error| Fault::Control(error.into()))?;
        let read = read.ok_or(Fault::Source(Sourced::Absent { blob }))?;
        read.all().await.map_err(|error| Fault::Control(error.into()))
    }

    /// The blobs `tree` is missing, or a build of it when none is.
    pub async fn probe(&self, site: &Site, started: Started, body: &[u8]) -> Result<Probed, Fault<P>> {
        let tenant = Self::tenant(site)?;
        let tree = Tree::read(body).map_err(|source| Fault::Source(Sourced::Tree(source)))?;
        self.limits.admit(&tree).map_err(Fault::Source)?;
        let blobs = self.control.ports().blob();
        let mut missing = BTreeSet::new();
        for leaf in tree.files() {
            match blobs.stat(&tenant, leaf.hash).await.map_err(|error| Fault::Control(error.into()))? {
                Some(held) if held != leaf.size => {
                    let (path, listed) = (leaf.path.clone(), leaf.size);
                    return Err(Fault::Source(Sourced::Size { path, listed, held }));
                }
                Some(_) => {}
                None => {
                    missing.insert(leaf.hash);
                }
            }
        }
        if missing.is_empty() {
            return self.queue(site, &tree, started).await;
        }
        Ok(Probed::Missing { tree: tree.hash(), missing: missing.into_iter().collect(), part: self.limits.part })
    }

    /// Stores the tree and queues a build of it: every blob it names is held.
    async fn queue(&self, site: &Site, tree: &Tree, started: Started) -> Result<Probed, Fault<P>> {
        let tenant = Self::tenant(site)?;
        let hash = tree.hash();
        let blobs = self.control.ports().blob();
        blobs.put(&tenant, hash, [tree.bytes()]).await.map_err(|error| Fault::Control(error.into()))?;
        let new = NewJob {
            id: BuildId::from_bytes(started.id),
            site: site.id,
            trigger: Trigger::Upload,
            dedupe: None,
            at: started.at,
        };
        match self.control.request_upload(new, hash).await? {
            Requested::Queued(build) => {
                Ok(Probed::Queued { tree: hash, build, files: tree.files().len() as u64, bytes: tree.total() })
            }
            _ => Ok(Probed::Duplicate),
        }
    }

    /// A batch of blobs, each checked against its name and stored.
    pub async fn parts(&self, site: &Site, body: &[u8]) -> Result<Stored, Fault<P>> {
        let tenant = Self::tenant(site)?;
        let batch = archive::Tree::read(body, &self.limits.parts()).map_err(Fault::Archive)?;
        let mut named = Vec::new();
        for (path, bytes) in batch.files() {
            let name: Hash = path
                .as_str()
                .parse()
                .map_err(|_| Fault::Source(Sourced::Unnamed { name: path.as_str().to_owned() }))?;
            let found = Hash::of(bytes);
            if found != name {
                return Err(Fault::Source(Sourced::Mismatch { name, found }));
            }
            named.push((name, bytes));
        }
        let blobs = self.control.ports().blob();
        let mut stored = Stored { blobs: 0, created: 0, bytes: Bytes(0) };
        for (name, bytes) in named {
            let put = blobs.put(&tenant, name, [bytes]).await.map_err(|error| Fault::Control(error.into()))?;
            stored.blobs += 1;
            stored.created += u64::from(put.created);
            stored.bytes = Bytes(stored.bytes.count().saturating_add(bytes.len() as u64));
        }
        Ok(stored)
    }

    /// A whole folder at once, already read from an archive: its blobs are stored, then a build.
    pub async fn whole(&self, site: &Site, started: Started, files: &archive::Tree) -> Result<Probed, Fault<P>> {
        let tenant = Self::tenant(site)?;
        let leaves = files
            .files()
            .map(|(path, bytes)| build::Leaf {
                path: path.clone(),
                hash: Hash::of(bytes),
                size: Bytes(bytes.len() as u64),
                modified: None,
            })
            .collect();
        let tree = Tree::of(leaves).map_err(|source| Fault::Source(Sourced::Tree(source)))?;
        self.limits.admit(&tree).map_err(Fault::Source)?;
        let blobs = self.control.ports().blob();
        for (_, bytes) in files.files() {
            blobs.put(&tenant, Hash::of(bytes), [bytes]).await.map_err(|error| Fault::Control(error.into()))?;
        }
        self.queue(site, &tree, started).await
    }

    /// The files of the latest tree of `site`, as a tar archive.
    pub async fn bundle(&self, site: &Site) -> Result<Vec<u8>, Fault<P>> {
        let tenant = Tenant::try_from(site.id).map_err(control::Refusal::Tenant)?;
        let hash = self.control.latest_tree(site.id).await?.ok_or(Fault::Source(Sourced::NoSource))?;
        let tree =
            Tree::read(&self.held(&tenant, hash).await?).map_err(|source| Fault::Source(Sourced::Tree(source)))?;
        let mut writer = Writer::new(self.limits.export);
        for leaf in tree.files() {
            writer.file(leaf.path.as_str(), &self.held(&tenant, leaf.hash).await?).map_err(Fault::Archive)?;
        }
        Ok(writer.finish())
    }
}

impl<P: Ports + 'static, C: Credentials, K: Clock, D: Draw, R: Resolver, T: Transport> Api<P, C, K, D, R, T> {
    /// The signed caller's own site, when it takes uploads.
    async fn uploads(&self, principal: Principal, id: control::Id<SiteKind>) -> Result<Site, Fault<P>> {
        let site = self.owned(principal, id).await?;
        Sources::<P>::tenant(&site)?;
        Ok(site)
    }

    /// What starts the build of an upload now.
    fn started(&self) -> Result<Started, Fault<P>> {
        Ok(Started { id: self.drawn()?, at: self.clock.now() })
    }

    /// `POST /v1/sites/{site}/source`: the blobs a tree is missing, or a build of it.
    pub(crate) async fn probe(
        &self,
        principal: Principal,
        id: control::Id<SiteKind>,
        body: &[u8],
    ) -> Result<Reply, Fault<P>> {
        let site = self.uploads(principal, id).await?;
        let probed = Sources::new(&self.control, &self.limits).probe(&site, self.started()?, body).await?;
        let status = if matches!(probed, Probed::Queued { .. }) { Status::Created } else { Status::Ok };
        Self::json(status, &probed)
    }

    /// `PUT /v1/sites/{site}/source`: a batch of blobs, each checked against its name.
    pub(crate) async fn parts(
        &self,
        principal: Principal,
        id: control::Id<SiteKind>,
        body: &[u8],
    ) -> Result<Reply, Fault<P>> {
        let site = self.uploads(principal, id).await?;
        let stored = Sources::new(&self.control, &self.limits).parts(&site, body).await?;
        Self::json(Status::Ok, &stored)
    }

    /// `GET /v1/sites/{site}/source`: the files of the latest tree, as a tar archive.
    pub(crate) async fn bundle(&self, principal: Principal, id: control::Id<SiteKind>) -> Result<Reply, Fault<P>> {
        let site = self.owned(principal, id).await?;
        let archive = Sources::new(&self.control, &self.limits).bundle(&site).await?;
        Ok(Reply::new(Status::Ok, Media::Tar, archive))
    }
}
