// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// File pick
//
// A gadget with `[permissions.filesystem] pick = true` asks the user
// for one file. The host opens the system's file panel, checks the
// extension of the choice, and hands the gadget a reader for exactly
// that file. The choice grants nothing else.
//
// The panel is shown through `HostServices::pick_file`; the answer
// arrives on a channel. A task owned by the cap waits for it, so the
// gadget's one open panel stays marked as open until the user has
// answered, whether or not the gadget still waits for the answer.
// =========================================================

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::host_api::host::{HostError, HostServices, PickedPath};
use tokio::sync::oneshot;

use crate::caps::{FilesystemCap, FilesystemCapError, OpenedFile};

/// The caption of the confirm button of the panel.
const PANEL_PROMPT: &str = "Choose";

/// Why a pick gave no file.
#[derive(Debug, thiserror::Error)]
pub enum PickCapError {
    /// The manifest does not set `pick`.
    #[error("the manifest of the gadget does not set permissions.filesystem pick")]
    Denied,
    /// The gadget's panel is still open.
    #[error("a file panel is open already")]
    PanelOpen,
    /// The user chose a file the gadget did not ask for.
    #[error("{name} is not {wanted}")]
    WrongExtension { name: String, wanted: String },
    /// The host could not show the panel.
    #[error("the file panel failed")]
    Panel(#[source] HostError),
    /// The panel closed without an answer.
    #[error("the file panel closed without an answer")]
    PanelLost,
    /// The chosen file cannot be opened.
    #[error("the chosen file cannot be opened")]
    File(#[source] FilesystemCapError),
}

impl PickCapError {
    /// The text of the WIT variant's payload.
    pub fn guest_message(&self) -> String {
        use torchsnap_base::error::Chain;
        match self {
            Self::Panel(error) => format!("the file panel failed: {}", error.reported()),
            Self::File(error) => format!("the chosen file cannot be opened: {}", Chain(error)),
            other => other.to_string(),
        }
    }
}

/// The file the user chose, opened.
#[derive(Debug)]
pub struct PickedFile {
    /// The file's name without its directory.
    pub name: String,
    pub file: OpenedFile,
}

/// The pick of one gadget: the services that show the panel and whether
/// the gadget's panel is open.
pub(crate) struct FilePicker {
    services: Arc<dyn HostServices>,
    panel_open: Arc<AtomicBool>,
}

impl FilePicker {
    pub(crate) fn new(services: Arc<dyn HostServices>) -> Self {
        Self {
            services,
            panel_open: Arc::default(),
        }
    }
}

/// What a pick delivers: the opened file, `None` when the user cancelled.
pub type PickOutcome = Result<Option<PickedFile>, PickCapError>;

impl FilesystemCap {
    /// Opens the file panel and answers on the returned channel with what
    /// the user chose. A choice whose last extension is none of
    /// `extensions` (compared without regard to case, a leading dot
    /// ignored) is refused; an empty list takes any file. The panel is
    /// shown once at a time per gadget.
    ///
    /// The channel's sender lives in a task of the cap, so dropping the
    /// receiver leaves the panel on screen and marked as open until the
    /// user answers, and closes a file that is opened for nobody.
    pub fn start_pick(
        self: &Arc<Self>,
        extensions: Vec<String>,
    ) -> Result<oneshot::Receiver<PickOutcome>, PickCapError> {
        let picker = self.picker.as_ref().ok_or(PickCapError::Denied)?;
        if picker.panel_open.swap(true, Ordering::SeqCst) {
            return Err(PickCapError::PanelOpen);
        }
        let panel = picker.services.pick_file(PANEL_PROMPT);
        let panel_open = Arc::clone(&picker.panel_open);
        let filesystem = Arc::clone(self);
        let (deliver, delivered) = oneshot::channel();
        torchsnap_base::runtime::spawn(async move {
            let answer = panel.await;
            panel_open.store(false, Ordering::SeqCst);
            let outcome = match answer {
                Ok(answer) => settle(&filesystem, answer, &extensions),
                Err(_) => Err(PickCapError::PanelLost),
            };
            // The gadget may have stopped waiting; the file then closes.
            torchsnap_base::best_effort::discard(
                deliver.send(outcome),
                "the gadget may have stopped waiting",
            );
        });
        Ok(delivered)
    }
}

/// The user's answer as the gadget gets it.
fn settle(filesystem: &FilesystemCap, answer: PickedPath, extensions: &[String]) -> PickOutcome {
    let Some(chosen) = answer.map_err(PickCapError::Panel)? else {
        return Ok(None);
    };
    let name = chosen
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !has_listed_extension(&chosen, extensions) {
        return Err(PickCapError::WrongExtension {
            wanted: describe_wanted(extensions),
            name,
        });
    }
    let file = filesystem
        .open_picked(&chosen)
        .map_err(PickCapError::File)?;
    Ok(Some(PickedFile { name, file }))
}

/// Whether the last extension of `path` is one of `extensions`.
fn has_listed_extension(path: &Path, extensions: &[String]) -> bool {
    if extensions.is_empty() {
        return true;
    }
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| {
            extensions.iter().any(|listed| {
                listed
                    .trim_start_matches('.')
                    .eq_ignore_ascii_case(extension)
            })
        })
}

/// "a .txt or .gz file", for the refusal.
fn describe_wanted(extensions: &[String]) -> String {
    let dotted: Vec<String> = extensions
        .iter()
        .map(|extension| format!(".{}", extension.trim_start_matches('.')))
        .collect();
    match dotted.as_slice() {
        [] => "a file".to_owned(),
        [only] => format!("a {only} file"),
        [rest @ .., last] => format!("a {} or {last} file", rest.join(", ")),
    }
}

#[cfg(test)]
#[path = "file_pick_tests.rs"]
mod tests;
