// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a page reads and writes values: what an item shows for a stored
//! value of any type, and what a typed draft turns into. No GPUI here, so
//! the rules get plain unit tests.

use serde_json::{Value, json};
use torchsnap_core::settings::page::{ChoiceOption, Condition};

use crate::ports::gadgets::PickedFile;

/// A toggle's state. Anything but a boolean reads as off.
pub fn read_toggle(stored: Option<&Value>) -> bool {
    stored.and_then(Value::as_bool).unwrap_or(false)
}

/// A slider's position, held inside its range. A stored value that is
/// not a number reads as the range's start.
pub fn read_slider(stored: Option<&Value>, min: f64, max: f64) -> f64 {
    stored
        .and_then(Value::as_f64)
        .map_or(min, |value| value.clamp(min, max))
}

/// The text a text item starts from.
pub fn read_text(stored: Option<&Value>) -> String {
    stored
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The text a number item starts from. A stored value that is not a
/// number reads as empty.
pub fn read_number_text(stored: Option<&Value>) -> String {
    stored
        .and_then(Value::as_f64)
        .map(number_text)
        .unwrap_or_default()
}

/// Whole numbers without a fraction (`5`, not `5.0`).
fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The option a choice shows: the stored value when it names an option,
/// otherwise the first option.
pub fn read_choice<'a>(stored: Option<&Value>, options: &'a [ChoiceOption]) -> Option<&'a str> {
    let listed = stored
        .and_then(Value::as_str)
        .and_then(|value| options.iter().find(|option| option.value == value));
    listed
        .or_else(|| options.first())
        .map(|option| option.value.as_str())
}

/// What a slider writes. Integer sliders write JSON integers, so a gadget
/// that reads the key as an integer never finds a float.
pub fn slider_value(value: f64, integer: bool) -> Value {
    if integer {
        Value::from(value.round() as i64)
    } else {
        Value::from(value)
    }
}

/// The value a number draft stands for, or the note to show under the
/// field.
pub fn parse_number(
    draft: &str,
    integer: bool,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<Value, String> {
    let draft = draft.trim();
    let parsed = draft.parse::<f64>().ok().filter(|value| value.is_finite());
    let Some(number) = parsed else {
        return Err("Enter a number.".to_owned());
    };
    // `i64` parsing is what makes a draft whole: `5.5` and `5e3` are
    // numbers but not integers.
    let whole = draft.parse::<i64>().ok();
    if integer && whole.is_none() {
        return Err("Enter a whole number.".to_owned());
    }

    let too_small = min.is_some_and(|min| number < min);
    let too_large = max.is_some_and(|max| number > max);
    if too_small || too_large {
        return Err(match (min, max) {
            (Some(min), Some(max)) => {
                format!(
                    "Enter a number from {} to {}.",
                    number_text(min),
                    number_text(max)
                )
            }
            (Some(min), None) => format!("Enter a number of {} or more.", number_text(min)),
            (None, Some(max)) => format!("Enter a number of {} or less.", number_text(max)),
            (None, None) => unreachable!("a limit was exceeded, so one exists"),
        });
    }
    Ok(match whole {
        Some(whole) if integer => Value::from(whole),
        _ => Value::from(number),
    })
}

/// The name of the file a `file` item shows: the `name` of the record the
/// host stored for a pick. The empty string, which stands for no file, and
/// any other value read as no file.
pub fn read_file_name(stored: Option<&Value>) -> Option<&str> {
    stored?
        .get("name")?
        .as_str()
        .filter(|name| !name.is_empty())
}

/// The record a pick is stored as. Its time moves past the one of the
/// record that is stored, so a file picked again changes the value, and the
/// gadget that watches the key hears of it, also when the clock has not
/// moved or went back.
pub fn pick_record(picked: &PickedFile, current: Option<&Value>) -> Value {
    let before = current
        .and_then(|record| record.get("picked_at"))
        .and_then(Value::as_i64);
    let picked_at = match before {
        Some(before) if picked.picked_at <= before => before.saturating_add(1),
        _ => picked.picked_at,
    };
    json!({ "name": picked.name, "size": picked.size, "picked_at": picked_at })
}

/// The extensions of a `file` item as a person lists them: `.txt`,
/// `.txt or .gz`, `.txt, .gz or .zip`.
pub fn extension_list(extensions: &[String]) -> String {
    let dotted: Vec<String> = extensions
        .iter()
        .map(|extension| format!(".{extension}"))
        .collect();
    match dotted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [front @ .., last] => format!("{} or {last}", front.join(", ")),
    }
}

/// Whether every condition holds for the values `lookup` returns.
pub fn all_hold<'a>(conditions: &[Condition], lookup: impl Fn(&str) -> Option<&'a Value>) -> bool {
    conditions
        .iter()
        .all(|condition| condition.holds(lookup(&condition.key)))
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
