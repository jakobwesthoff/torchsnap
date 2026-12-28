// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a [`TextField`](super::TextField) describes to assistive
//! technology: the run node of its line with the place of each character,
//! the caret or selection in it and the active option of a list beside
//! the field.

use std::ops::Range;

use gpui::{Bounds, Pixels, ShapedLine, SharedString};
use unicode_segmentation::UnicodeSegmentation;

use crate::a11y::Role;

/// What the field measured of its painted line in one frame, kept for the
/// text run node. The node is described in `render`, one step before
/// layout, so the line of the same frame reaches it through a cell that
/// `TextElement::prepaint` fills.
pub(super) struct LineMeasure {
    pub(super) line: ShapedLine,
    /// Where the text element sits in the window, in logical pixels.
    pub(super) bounds: Bounds<Pixels>,
    pub(super) scroll_x: Pixels,
    /// Physical pixels per logical pixel. Node bounds are physical.
    pub(super) scale: f32,
}

/// Where the characters of a text run are on screen, in the physical
/// window pixels AccessKit nodes use. Positions and widths are relative to
/// the left edge of `bounds`, one per grapheme like the run's lengths.
pub(super) struct RunGeometry {
    pub(super) bounds: gpui::accesskit::Rect,
    pub(super) positions: Vec<f32>,
    pub(super) widths: Vec<f32>,
    pub(super) word_starts: Vec<u8>,
}

/// Whether the field measures its line for assistive technology: only
/// while a reader is connected, and never for a masked field, whose
/// characters are not exposed.
pub(super) fn should_measure(active: bool, masked: bool) -> bool {
    active && !masked
}

/// Grapheme indices at which the editor's words start (`EditorState`
/// moves by the same UAX 29 words). AccessKit stores them as `u8`, and the
/// consumer casts the end caret's index to `u8` as well, so a run of more
/// than 255 graphemes gets none rather than boundaries that wrap around.
pub(super) fn word_starts(text: &str) -> Vec<u8> {
    if text.graphemes(true).count() > usize::from(u8::MAX) {
        return Vec::new();
    }
    text.unicode_word_indices()
        .map(|(start, _)| {
            u8::try_from(text[..start].graphemes(true).count())
                .expect("a word starts inside at most 255 graphemes")
        })
        .collect()
}

impl RunGeometry {
    /// `None` when the measured line shows other text than `text` (the field
    /// was edited after the line was shaped), as positions of the wrong
    /// text would not match the run's lengths.
    pub(super) fn measure(text: &str, measure: &LineMeasure) -> Option<Self> {
        let scale = measure.scale;
        // The text element is as tall as one line; a scrolled field draws
        // its line shifted left, so the run starts left of the element.
        let left = f32::from(measure.bounds.left() - measure.scroll_x) * scale;
        let top = f32::from(measure.bounds.top()) * scale;
        let bottom = f32::from(measure.bounds.bottom()) * scale;
        let rect = |width: f32| gpui::accesskit::Rect {
            x0: f64::from(left),
            y0: f64::from(top),
            x1: f64::from(left + width),
            y1: f64::from(bottom),
        };

        // An empty field shows its placeholder in the measured line, which
        // is no text of the run. The run keeps a zero-width box where the
        // caret sits.
        if text.is_empty() {
            return Some(Self {
                bounds: rect(0.),
                positions: Vec::new(),
                widths: Vec::new(),
                word_starts: Vec::new(),
            });
        }
        if measure.line.text.as_ref() != text {
            return None;
        }

        let line_width = f32::from(measure.line.width) * scale;
        let positions: Vec<f32> = text
            .grapheme_indices(true)
            .map(|(start, _)| f32::from(measure.line.x_for_index(start)) * scale)
            .collect();
        let widths = positions
            .iter()
            .enumerate()
            .map(|(index, position)| {
                let end = positions.get(index + 1).copied().unwrap_or(line_width);
                (end - position).max(0.)
            })
            .collect();
        Some(Self {
            bounds: rect(line_width),
            positions,
            widths,
            word_starts: word_starts(text),
        })
    }
}

/// The run node of the whole line, with the geometry when there is some.
/// A screen reader reads the field's text and echoes typed characters from
/// it. A character is a grapheme, the unit the caret moves by, so the
/// lengths (in UTF-8 bytes) are per grapheme.
pub(super) fn text_run(text: &str, geometry: Option<&RunGeometry>) -> gpui::accesskit::Node {
    let mut run = gpui::accesskit::Node::new(Role::TextRun);
    run.set_value(text);
    run.set_character_lengths(
        text.graphemes(true)
            .map(|grapheme| u8::try_from(grapheme.len()).unwrap_or(u8::MAX))
            .collect::<Vec<_>>(),
    );
    if let Some(geometry) = geometry {
        run.set_bounds(geometry.bounds);
        run.set_character_positions(geometry.positions.clone());
        run.set_character_widths(geometry.widths.clone());
        run.set_word_starts(geometry.word_starts.clone());
        // The consumer computes no bounding boxes of a run without a
        // direction.
        run.set_text_direction(gpui::accesskit::TextDirection::LeftToRight);
    }
    run
}

/// The run node for `text` as `measure` describes the painted line.
pub(super) fn run_node(text: &str, measure: Option<&LineMeasure>) -> gpui::accesskit::Node {
    let geometry = measure.and_then(|measure| RunGeometry::measure(text, measure));
    text_run(text, geometry.as_ref())
}

/// Where the caret (a collapsed selection) or the selection sits in the
/// text run `run`, counted in graphemes like the run's lengths. A reversed
/// selection has its focus, the end the caret moves, at the start.
pub(super) fn text_selection(
    run: gpui::accesskit::NodeId,
    text: &str,
    selection: Range<usize>,
    reversed: bool,
) -> gpui::accesskit::TextSelection {
    let position = |offset: usize| gpui::accesskit::TextPosition {
        node: run,
        character_index: text[..offset].graphemes(true).count(),
    };
    let (start, end) = (position(selection.start), position(selection.end));
    let (anchor, focus) = if reversed { (end, start) } else { (start, end) };
    gpui::accesskit::TextSelection { anchor, focus }
}

/// The option of a list next to the field that a keyboard user has moved
/// to, while keyboard focus stays in the field (a combo box).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveOption {
    /// Tells options apart. A new key is a new node, which readers announce
    /// as a focus change.
    pub key: SharedString,
    /// What the reader says for the option.
    pub label: SharedString,
    /// Counted from 1.
    pub position: usize,
    pub size: usize,
}

/// The option as a node under the field. The field names it as its active
/// descendant, which AccessKit reports as the focused node. GPUI's own
/// `aria_active_descendant` needs the option below the focused element, and
/// the owner's list is a sibling of the field, so the field carries a node
/// of its own for the option.
pub(super) fn option_node(option: &ActiveOption) -> gpui::accesskit::Node {
    let mut node = gpui::accesskit::Node::new(Role::ListBoxOption);
    node.set_label(option.label.to_string());
    node.set_selected(true);
    node.set_position_in_set(option.position);
    node.set_size_of_set(option.size);
    node
}
