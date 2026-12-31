// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::linux::formats::{Route, write_items};
use crate::linux::limits::CONTENT_READ_LIMITS;
use crate::{ClipContent, ImageFormat, WriteMarks};
use std::collections::HashMap;
use x11rb::protocol::xproto::Atom;

/// What a scripted owner answers for one type.
type Answer = fn() -> Result<Vec<u8>, ReadFailure>;

/// A conversion that answers each type from `answers` and refuses every
/// other one, and records the types it was asked for.
struct ScriptedOwner {
    answers: HashMap<&'static str, Answer>,
    asked: Vec<String>,
    /// How many bytes each of those conversions might take.
    allowed: Vec<usize>,
}

impl ScriptedOwner {
    fn new(answers: &[(&'static str, Answer)]) -> Self {
        ScriptedOwner {
            answers: answers.iter().copied().collect(),
            asked: Vec::new(),
            allowed: Vec::new(),
        }
    }

    fn capture(&mut self, offered: &[&str]) -> Result<Option<ClipboardChange>, CaptureEnd> {
        self.capture_within(offered, &CONTENT_READ_LIMITS)
    }

    /// An answer larger than its conversion may take is too large, as the
    /// reader has it.
    fn capture_within(
        &mut self,
        offered: &[&str],
        content_limits: &ReadLimits,
    ) -> Result<Option<ClipboardChange>, CaptureEnd> {
        capture_offer(offered, content_limits, |mime, limits| {
            self.asked.push(mime.to_owned());
            self.allowed.push(limits.max_bytes);
            let answer = match self.answers.get(mime) {
                Some(answer) => answer()?,
                None => return Err(ReadFailure::Refused),
            };
            if answer.len() > limits.max_bytes {
                return Err(ReadFailure::TooLarge {
                    limit: limits.max_bytes,
                });
            }
            Ok(answer)
        })
    }
}

fn hello() -> Result<Vec<u8>, ReadFailure> {
    Ok(b"hello".to_vec())
}

fn bold() -> Result<Vec<u8>, ReadFailure> {
    Ok(b"<b>hello</b>".to_vec())
}

fn refused() -> Result<Vec<u8>, ReadFailure> {
    Err(ReadFailure::Refused)
}

fn timed_out() -> Result<Vec<u8>, ReadFailure> {
    Err(ReadFailure::TimedOut)
}

fn superseded() -> Result<Vec<u8>, ReadFailure> {
    Err(ReadFailure::Superseded)
}

fn secret() -> Result<Vec<u8>, ReadFailure> {
    Ok(b"secret".to_vec())
}

/// Mousepad's targets (vm-logs/xfce/watch-x11.log:14).
const MOUSEPAD: &[&str] = &["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"];

fn plain(contents: Vec<ClipContent>) -> Option<ClipboardChange> {
    Some(ClipboardChange {
        contents,
        origin: ContentOrigin::default(),
    })
}

#[test]
fn mousepad_text_is_read_from_its_first_type() {
    let mut owner = ScriptedOwner::new(&[("text/plain;charset=utf-8", hello)]);
    assert_eq!(
        owner.capture(MOUSEPAD).expect("the capture ends normally"),
        plain(vec![ClipContent::Text("hello".to_owned())])
    );
    assert_eq!(owner.asked, ["text/plain;charset=utf-8"]);
}

#[test]
fn firefox_text_gives_text_and_html() {
    let mut owner = ScriptedOwner::new(&[("text/plain;charset=utf-8", hello), ("text/html", bold)]);
    assert_eq!(
        owner
            .capture(&["text/html", "UTF8_STRING", "text/plain;charset=utf-8"])
            .expect("the capture ends normally"),
        plain(vec![
            ClipContent::Text("hello".to_owned()),
            ClipContent::Html("<b>hello</b>".to_owned()),
        ])
    );
}

/// GPUI lists `text/plain;charset=utf-8` and refuses it
/// (vm-results-libs.md, Q6).
#[test]
fn a_refused_first_type_falls_back_to_the_next_of_its_row() {
    let mut owner = ScriptedOwner::new(&[
        ("text/plain;charset=utf-8", refused),
        ("UTF8_STRING", hello),
    ]);
    assert_eq!(
        owner.capture(MOUSEPAD).expect("the capture ends normally"),
        plain(vec![ClipContent::Text("hello".to_owned())])
    );
    assert_eq!(owner.asked, ["text/plain;charset=utf-8", "UTF8_STRING"]);
}

#[test]
fn an_image_that_times_out_keeps_the_text() {
    let mut owner = ScriptedOwner::new(&[
        ("text/plain;charset=utf-8", hello),
        ("image/png", timed_out),
    ]);
    assert_eq!(
        owner
            .capture(&["text/plain;charset=utf-8", "image/png"])
            .expect("the capture ends normally"),
        plain(vec![ClipContent::Text("hello".to_owned())])
    );
}

#[test]
fn a_newer_owner_change_ends_the_capture_without_a_change() {
    let mut owner = ScriptedOwner::new(&[
        ("text/plain;charset=utf-8", hello),
        ("text/html", superseded),
    ]);
    assert!(matches!(
        owner.capture(&["text/plain;charset=utf-8", "text/html"]),
        Err(CaptureEnd::Superseded)
    ));
}

#[test]
fn the_marker_wins_over_the_hint_and_nothing_is_read() {
    let mut owner = ScriptedOwner::new(&[("x-kde-passwordManagerHint", secret)]);
    let change = owner
        .capture(&[
            "text/plain",
            "x-kde-passwordManagerHint",
            "app.torchsnap.clipboard-self-write",
        ])
        .expect("the capture ends normally")
        .expect("an own write is delivered");
    assert!(change.origin.own_write);
    assert!(!change.origin.concealed);
    assert!(change.contents.is_empty());
    assert!(owner.asked.is_empty());
}

#[test]
fn a_secret_hint_conceals_and_reads_no_content() {
    let mut owner =
        ScriptedOwner::new(&[("x-kde-passwordManagerHint", secret), ("text/plain", hello)]);
    let change = owner
        .capture(&["text/plain", "x-kde-passwordManagerHint"])
        .expect("the capture ends normally")
        .expect("a concealed change is delivered");
    assert!(change.origin.concealed);
    assert!(change.contents.is_empty());
    assert_eq!(owner.asked, ["x-kde-passwordManagerHint"]);
}

#[test]
fn a_hint_that_cannot_be_read_conceals() {
    let mut owner = ScriptedOwner::new(&[("text/plain", hello)]);
    let change = owner
        .capture(&["text/plain", "x-kde-passwordManagerHint"])
        .expect("the capture ends normally")
        .expect("a concealed change is delivered");
    assert!(change.origin.concealed);
    assert!(change.contents.is_empty());
}

#[test]
fn a_change_without_a_readable_format_is_not_delivered() {
    let mut owner = ScriptedOwner::new(&[]);
    assert_eq!(
        owner
            .capture(&["text/plain", "image/png"])
            .expect("the capture ends normally"),
        None
    );
}

fn stopped() -> Result<Vec<u8>, ReadFailure> {
    Err(ReadFailure::Stopped)
}

/// A hint read that ends the capture must not count as a failed hint
/// read: a concealed change would be delivered for a clipboard that was
/// replaced already.
#[test]
fn a_superseded_hint_read_ends_the_capture_without_a_change() {
    let mut owner = ScriptedOwner::new(&[
        ("x-kde-passwordManagerHint", superseded),
        ("text/plain", hello),
    ]);
    assert!(matches!(
        owner.capture(&["text/plain", "x-kde-passwordManagerHint"]),
        Err(CaptureEnd::Superseded)
    ));
    assert_eq!(owner.asked, ["x-kde-passwordManagerHint"]);
}

#[test]
fn a_stopped_hint_read_ends_the_capture_without_a_change() {
    let mut owner = ScriptedOwner::new(&[
        ("x-kde-passwordManagerHint", stopped),
        ("text/plain", hello),
    ]);
    assert!(matches!(
        owner.capture(&["text/plain", "x-kde-passwordManagerHint"]),
        Err(CaptureEnd::Stopped)
    ));
    assert_eq!(owner.asked, ["x-kde-passwordManagerHint"]);
}

/// The marks of what `write` offers, read back by the capture.
fn origin_read_back(marks: &WriteMarks) -> ContentOrigin {
    let items = write_items(
        Route::X11,
        vec![ClipContent::Text("hello".to_owned())],
        marks,
    )
    .expect("a text has a type");
    let offered: Vec<&str> = items.iter().map(|(mime, _)| mime.as_str()).collect();
    capture_offer(&offered, &CONTENT_READ_LIMITS, |mime, _limits| {
        items
            .iter()
            .find(|(offered, _)| offered == mime)
            .map(|(_, bytes)| bytes.clone())
            .ok_or(ReadFailure::Refused)
    })
    .expect("the capture ends normally")
    .expect("the change is delivered")
    .origin
}

#[test]
fn the_marks_of_a_write_are_read_back() {
    let own_write = WriteMarks {
        own_write: true,
        ..WriteMarks::default()
    };
    let concealed = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };
    assert_eq!(
        origin_read_back(&WriteMarks::default()),
        ContentOrigin::default()
    );
    assert_eq!(
        origin_read_back(&own_write),
        ContentOrigin {
            own_write: true,
            ..ContentOrigin::default()
        }
    );
    assert_eq!(
        origin_read_back(&concealed),
        ContentOrigin {
            concealed: true,
            ..ContentOrigin::default()
        }
    );
}

fn rtf() -> Result<Vec<u8>, ReadFailure> {
    Ok(b"rtf!".to_vec())
}

/// The formats of one copy share its bound: each may take what the ones
/// before it left.
#[test]
fn a_format_gets_what_is_left_and_a_later_smaller_one_is_kept() {
    let ten_bytes = ReadLimits {
        max_bytes: 10,
        ..CONTENT_READ_LIMITS
    };
    let mut owner = ScriptedOwner::new(&[
        ("text/plain", hello),
        ("text/html", bold),
        ("text/rtf", rtf),
    ]);
    assert_eq!(
        owner
            .capture_within(&["text/rtf", "text/html", "text/plain"], &ten_bytes)
            .expect("the capture ends normally"),
        plain(vec![
            ClipContent::Text("hello".to_owned()),
            ClipContent::Rtf("rtf!".to_owned()),
        ])
    );
    assert_eq!(owner.asked, ["text/plain", "text/html", "text/rtf"]);
    assert_eq!(owner.allowed, [10, 5, 5]);
}

/// Names the targets 1 to the length of `names`: a `Some` is a type the crate
/// knows, a `None` one whose name the server has to say.
fn named(
    names: &[Option<&'static str>],
    server: impl Fn(Atom) -> Option<&'static str>,
) -> (Vec<String>, Vec<Atom>) {
    let targets: Vec<Atom> = (1..).take(names.len()).collect();
    let mut asked = Vec::new();
    let offered = offered_names(
        &targets,
        |atom| names[atom as usize - 1],
        |atoms| {
            asked.extend_from_slice(atoms);
            Ok::<_, ()>(
                atoms
                    .iter()
                    .map(|&atom| server(atom).map(str::to_owned))
                    .collect(),
            )
        },
    )
    .expect("the server answers");
    let names = offered.into_iter().map(|(_, name)| name).collect();
    (names, asked)
}

#[test]
fn no_name_is_asked_for_when_a_known_picture_type_is_offered() {
    let (offered, asked) = named(&[None, Some("image/png"), None], |_| {
        unreachable!("nothing is asked")
    });

    assert_eq!(offered, ["image/png"]);
    assert_eq!(asked, Vec::<Atom>::new());
}

#[test]
fn unknown_targets_are_named_in_their_place_among_the_others() {
    let (offered, _) = named(&[None, Some("text/html"), None, None], |atom| match atom {
        1 => Some("image/avif"),
        3 => None,
        _ => Some("image/heic"),
    });

    assert_eq!(offered, ["image/avif", "text/html", "image/heic"]);
}

#[test]
fn a_read_names_at_most_64_unknown_targets() {
    let (offered, asked) = named(&[None; 70], |_| Some("image/heic"));

    assert_eq!(asked.len(), 64);
    assert_eq!(offered.len(), 64);
}

#[test]
fn a_picture_of_a_type_the_crate_does_not_know_is_read() {
    let mut owner = ScriptedOwner::new(&[("image/avif", hello)]);

    let change = owner
        .capture(&["image/avif"])
        .expect("the capture ends normally");

    assert_eq!(
        change,
        plain(vec![ClipContent::Image {
            format: ImageFormat::Other("image/avif".to_owned()),
            bytes: b"hello".to_vec(),
        }])
    );
}
