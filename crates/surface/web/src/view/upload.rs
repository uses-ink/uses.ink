//! The page that sends a folder from the browser (decision 0330): a folder chosen or dropped, sent
//! by the page's script the way `ink push` sends it, or a zip posted by a plain form when the page
//! has no script. Both are the person's session, and the server enforces the budgets shown here.

use std::fmt;

use control::Handle;
use unspliced::keyword::{ButtonType, Hidden, InputType, Method};
use unspliced::{Halt, Render, Sink, Url, html};

use crate::escaped::Escaped;
use crate::route::{Path, Screen};
use crate::shell::{Frame, View};
use crate::style::look;

/// What one upload may hold, as the server limits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Files in the folder.
    pub files: u64,
    /// Bytes in one file.
    pub file: u64,
    /// Bytes in the whole folder, sent by the script.
    pub archive: u64,
    /// Bytes in a zip, which the server reads whole.
    pub part: u64,
}

/// What the upload page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    frame: Frame,
    handle: Handle,
    takes: bool,
    budget: Budget,
}

impl Upload {
    /// The page of the site `handle`, which `takes` uploads or is built from a repository.
    pub fn new(handle: Handle, takes: bool, budget: Budget) -> Self {
        Self { frame: Frame::of(&handle, Screen::Site), handle, takes, budget }
    }
}

impl View for Upload {
    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn title(&self) -> impl fmt::Display + '_ {
        "Send a folder"
    }

    fn body(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        if !self.takes {
            return html! {
                p.look::LEDE { "This site is built from a git repository, so it takes no upload. Change the repository, or make a site that takes uploads." }
            }
            .render(out);
        }
        let (zip, tree, blobs) =
            (Path::upload(&self.handle, ""), Path::upload(&self.handle, "tree"), Path::upload(&self.handle, "blobs"));
        let limits = self.budget;
        html! {
            p.look::LEDE { "Send the folder of " strong { (Escaped(&self.handle)) } " from this browser. It is the same upload `ink push` makes: your files are read here, only the ones the server lacks are sent, and a build is queued." }
            section aria-labelledby="folder" data-upload="" hidden=(Hidden::Hidden)
                data-tree=(tree.as_str()) data-blobs=(blobs.as_str())
                data-files=(limits.files.to_string()) data-file=(limits.file.to_string()) data-archive=(limits.archive.to_string()) {
                h2 #folder { "A folder" }
                div.look::STACK {
                    label { "Choose a folder, or drop one here " input type=(InputType::File) data-upload-folder=""; }
                    p data-upload-status="" role="status" {}
                    p data-upload-next="" hidden=(Hidden::Hidden) { a href=(Path::of(Screen::Deploys, &self.handle)) { "See the build" } }
                }
            }
            section aria-labelledby="zip" {
                h2 #zip { "Or a zip of the folder" }
                form method=(Method::Post) action=(&zip) enctype="multipart/form-data" aria-label="Send a zip" {
                    div.look::STACK {
                        label { "A zip archive " input type=(InputType::File) name="archive" accept=".zip,application/zip" required; }
                        button.look::MAIN type=(ButtonType::Submit) { "Send the zip" }
                    }
                }
                p.look::HINT { "A zip must be at most " (limits.part.to_string()) " bytes once unpacked. If one folder holds everything in it, that folder's name is not part of the paths." }
            }
        }
        .render(out)?;
        self.footer(out)
    }
}

impl Upload {
    /// What is sent, the note for no script, and the page script.
    fn footer(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let limits = self.budget;
        html! {
            h2 { "What is sent" }
            ul {
                li { "Everything but the folders " code { ".git" } ", " code { ".jj" } " and " code { ".uses" } ", which are never sent." }
                li { "At most " (limits.files.to_string()) " files, " (limits.file.to_string()) " bytes each, " (limits.archive.to_string()) " bytes together. The server refuses more, and says which limit." }
                li { "Your key is not used: the page sends with your session, from this address only." }
            }
            noscript { p { "The folder picker needs JavaScript. Without it, send a zip." } }
            script type="module" src=(Url::new("/upload.js")) {}
        }
        .render(out)
    }
}
