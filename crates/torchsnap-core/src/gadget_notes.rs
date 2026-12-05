// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Notes a gadget earns
//
// When the host refuses something a gadget sent that the user would have
// seen, such as an inline view, the launcher says so in its footer line,
// naming the gadget. A gadget that is refused on every keystroke would
// make the line flicker, so one note per gadget is let through in a
// window and the rest are held back (their `gadget.ui` record is the
// trace).
// =========================================================

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use torchsnap_gadget_ui::ui::clean_text;
use unicode_segmentation::UnicodeSegmentation;

use crate::wasm::runtime::clock::Clock;

/// How long a gadget's note keeps its next one out.
pub(crate) const NOTE_WINDOW: Duration = Duration::from_secs(2);

/// The most graphemes a note's text has.
const MAX_NOTE_GRAPHEMES: usize = 256;

/// What a gadget earned a footer line for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Note {
    pub gadget: String,
    pub text: String,
}

/// One cleaned line, cut with an ellipsis when it is too long.
pub(crate) fn line(text: &str) -> String {
    let cleaned = clean_text(text);
    let mut graphemes = cleaned.graphemes(true);
    let kept: Vec<&str> = graphemes.by_ref().take(MAX_NOTE_GRAPHEMES).collect();
    if graphemes.next().is_none() {
        return cleaned;
    }
    let mut cut: String = kept[..MAX_NOTE_GRAPHEMES - 1].concat();
    cut.push('…');
    cut
}

pub(crate) struct GadgetNotes {
    clock: Arc<dyn Clock>,
    last: Mutex<HashMap<String, Instant>>,
}

impl GadgetNotes {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            last: Mutex::default(),
        }
    }

    /// A note about `gadget`, unless it had one in the last window. The
    /// text is cleaned and cut like any line of gadget text.
    pub(crate) fn note(&self, gadget: &str, text: &str) -> Option<Note> {
        let now = self.clock.now();
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held_back = last
            .get(gadget)
            .is_some_and(|earlier| now.saturating_duration_since(*earlier) < NOTE_WINDOW);
        if held_back {
            return None;
        }
        last.insert(gadget.to_owned(), now);
        Some(Note {
            gadget: gadget.to_owned(),
            text: line(text),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::runtime::clock::FakeClock;

    fn notes() -> (GadgetNotes, Arc<FakeClock>) {
        let clock = FakeClock::new();
        (
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn Clock>),
            clock,
        )
    }

    #[test]
    fn the_first_note_of_a_gadget_goes_through_with_its_text() {
        let (notes, _) = notes();
        assert_eq!(
            notes.note("calc", "the inline view was refused"),
            Some(Note {
                gadget: "calc".into(),
                text: "the inline view was refused".into()
            })
        );
    }

    #[test]
    fn a_second_note_inside_the_window_is_held_back_and_one_after_it_goes_through() {
        let (notes, clock) = notes();
        assert!(notes.note("calc", "first").is_some());
        clock.advance(NOTE_WINDOW - Duration::from_millis(1));
        assert!(notes.note("calc", "second").is_none());
        clock.advance(Duration::from_millis(1));
        assert!(notes.note("calc", "third").is_some());
    }

    #[test]
    fn a_held_back_note_does_not_start_a_new_window() {
        let (notes, clock) = notes();
        assert!(notes.note("calc", "first").is_some());
        clock.advance(Duration::from_millis(1_500));
        assert!(notes.note("calc", "held").is_none());
        clock.advance(Duration::from_millis(600));
        assert!(
            notes.note("calc", "after the first window").is_some(),
            "2.1 s after the first note"
        );
    }

    #[test]
    fn each_gadget_has_its_own_window() {
        let (notes, _) = notes();
        assert!(notes.note("a", "x").is_some());
        assert!(notes.note("b", "x").is_some());
        assert!(notes.note("a", "x").is_none());
    }

    #[test]
    fn the_text_is_cleaned_and_cut_to_256_graphemes() {
        let (notes, _) = notes();
        let long = format!("a\u{202e}b\u{0}{}", "c".repeat(400));
        let note = notes.note("calc", &long).expect("a note");
        assert!(note.text.starts_with("ab"), "{}", note.text);
        assert!(!note.text.contains('\u{202e}'));
        assert_eq!(note.text.chars().count(), 256);
        assert!(note.text.ends_with('…'));
    }
}
