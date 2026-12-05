// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Files the system opens with Torchsnap, buffered until the install
//! model takes them.
//!
//! Paths arrive from three places: macOS's open-URLs callback (a
//! `.torchsnap` archive double-clicked in Finder), the command line, and a
//! second launch forwarded by the single-instance guard. The first two can
//! come before the install model exists, so the intake keeps them until
//! `install::attach_intake` (start step 18) attaches its sink; after that
//! it hands every path over at once.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::Application;

type Sink = Arc<dyn Fn(Vec<PathBuf>) + Send + Sync>;

enum State {
    Buffering(Vec<PathBuf>),
    Attached(Sink),
}

pub struct OpenIntake {
    state: Mutex<State>,
}

impl Default for OpenIntake {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::Buffering(Vec::new())),
        }
    }
}

/// The process's intake. A static rather than a GPUI global, since the
/// open-URLs callback runs without an `App` and the single-instance guard
/// runs before `Application` exists.
pub fn intake() -> &'static OpenIntake {
    static INTAKE: OnceLock<OpenIntake> = OnceLock::new();
    INTAKE.get_or_init(OpenIntake::default)
}

impl OpenIntake {
    /// Hands `paths` to the attached sink, or keeps them until one
    /// attaches. An empty list is ignored.
    pub fn push(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let sink = {
            let mut state = self.lock();
            match &mut *state {
                State::Buffering(buffered) => {
                    buffered.extend(paths);
                    return;
                }
                State::Attached(sink) => sink.clone(),
            }
        };
        sink(paths);
    }

    /// Attaches the sink and hands it everything buffered so far, in
    /// arrival order. Delivery of the buffer holds the intake's lock, so a
    /// path pushed meanwhile follows the buffered ones; the sink must
    /// therefore not push into the intake itself. A second attach replaces
    /// the sink.
    pub fn attach(&self, sink: impl Fn(Vec<PathBuf>) + Send + Sync + 'static) {
        let sink: Sink = Arc::new(sink);
        let mut state = self.lock();
        let previous = std::mem::replace(&mut *state, State::Attached(sink.clone()));
        if let State::Buffering(buffered) = previous
            && !buffered.is_empty()
        {
            sink(buffered);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // Each critical section is a single replace or extend, so a panic
        // in another holder cannot leave the state half-written.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Registers the intake on the application builder (start step 4).
pub fn register(application: Application) -> Application {
    application.on_open_urls(|urls| intake().push(paths_from_urls(&urls)));
    application
}

/// The scheme of `url` for a log line, or a word when it has none: at most
/// 32 characters of letters, digits, `+`, `-` and `.`.
fn scheme_of(url: &str) -> String {
    match url.split_once(':') {
        Some((scheme, _))
            if !scheme.is_empty()
                && scheme.len() <= 32
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) =>
        {
            scheme.to_owned()
        }
        _ => "no scheme".to_owned(),
    }
}

/// The local paths among `urls`. macOS hands over `file://` URLs with
/// percent-encoded paths; any other scheme is logged and dropped.
pub fn paths_from_urls(urls: &[String]) -> Vec<PathBuf> {
    urls.iter()
        .filter_map(|url| match url.strip_prefix("file://") {
            Some(path) => percent_decode(path).map(PathBuf::from),
            None => {
                // Only the scheme is named: the rest of a URL can hold what a
                // person typed, and a warning reaches the log file.
                log::warn!(
                    "ignored an opened URL that is not a file ({})",
                    scheme_of(url)
                );
                None
            }
        })
        .collect()
}

/// Decodes `%XX` escapes. `None` for a broken escape or a result that is
/// not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Received = Arc<Mutex<Vec<Vec<PathBuf>>>>;

    fn recording_sink() -> (Received, impl Fn(Vec<PathBuf>) + Send + Sync + 'static) {
        let received = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let received = received.clone();
            move |paths| received.lock().expect("no panics while held").push(paths)
        };
        (received, sink)
    }

    #[test]
    fn a_url_that_is_not_a_file_is_logged_by_its_scheme_only() {
        let records = crate::test_support::log_capture::logged_during(|| {
            let paths = paths_from_urls(&["https://example.org/?q=SECRET".to_owned()]);
            assert!(paths.is_empty());
        });

        let ours: Vec<_> = records
            .iter()
            .filter(|record| record.message.contains("not a file"))
            .collect();
        assert_eq!(ours.len(), 1, "{records:?}");
        assert!(ours[0].message.contains("https"), "{}", ours[0].message);
        assert!(!ours[0].message.contains("SECRET"), "{}", ours[0].message);
    }

    #[test]
    fn paths_before_the_attach_are_buffered_and_handed_over_in_order() {
        let intake = OpenIntake::default();
        intake.push(vec![PathBuf::from("/a.torchsnap")]);
        intake.push(vec![PathBuf::from("/b.torchsnap")]);
        let (received, sink) = recording_sink();

        intake.attach(sink);

        assert_eq!(
            *received.lock().expect("no panics while held"),
            [vec![
                PathBuf::from("/a.torchsnap"),
                PathBuf::from("/b.torchsnap")
            ]]
        );
    }

    #[test]
    fn paths_after_the_attach_go_to_the_sink_at_once() {
        let intake = OpenIntake::default();
        let (received, sink) = recording_sink();
        intake.attach(sink);

        intake.push(vec![PathBuf::from("/c.torchsnap")]);

        assert_eq!(
            *received.lock().expect("no panics while held"),
            [vec![PathBuf::from("/c.torchsnap")]]
        );
    }

    #[test]
    fn an_attach_with_nothing_buffered_and_an_empty_push_deliver_nothing() {
        let intake = OpenIntake::default();
        let (received, sink) = recording_sink();
        intake.attach(sink);
        intake.push(Vec::new());
        assert!(received.lock().expect("no panics while held").is_empty());
    }

    #[test]
    fn file_urls_become_decoded_paths_and_other_urls_are_dropped() {
        let urls = [
            "file:///Users/jane/Downloads/My%20Gadget.torchsnap".to_owned(),
            "https://torchsnap.app/".to_owned(),
            "file:///broken%2".to_owned(),
        ];
        assert_eq!(
            paths_from_urls(&urls),
            [PathBuf::from("/Users/jane/Downloads/My Gadget.torchsnap")]
        );
    }
}
