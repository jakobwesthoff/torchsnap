// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a page reads and writes values: what an item shows for a stored
//! value of any type, and what a typed draft turns into. No GPUI here, so
//! the rules get plain unit tests.

use serde_json::Value;
use torchsnap_core::settings::page::{ChoiceOption, Condition};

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

/// Whether every condition holds for the values `lookup` returns.
pub fn all_hold<'a>(conditions: &[Condition], lookup: impl Fn(&str) -> Option<&'a Value>) -> bool {
    conditions
        .iter()
        .all(|condition| condition.holds(lookup(&condition.key)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use torchsnap_core::settings::page::Test;

    use super::*;

    fn option(value: &str) -> ChoiceOption {
        ChoiceOption {
            value: value.to_owned(),
            label: value.to_uppercase(),
        }
    }

    #[test]
    fn a_toggle_reads_a_boolean_and_anything_else_as_off() {
        assert!(read_toggle(Some(&json!(true))));
        assert!(!read_toggle(Some(&json!(false))));
        assert!(!read_toggle(Some(&json!("true"))));
        assert!(!read_toggle(None));
    }

    #[test]
    fn a_slider_reads_inside_its_range_and_a_wrong_type_as_the_start() {
        assert_eq!(read_slider(Some(&json!(30)), 1.0, 365.0), 30.0);
        assert_eq!(read_slider(Some(&json!(2.5)), 1.0, 365.0), 2.5);
        assert_eq!(read_slider(Some(&json!(900)), 1.0, 365.0), 365.0);
        assert_eq!(read_slider(Some(&json!(-4)), 1.0, 365.0), 1.0);
        assert_eq!(read_slider(Some(&json!("30")), 1.0, 365.0), 1.0);
        assert_eq!(read_slider(None, 1.0, 365.0), 1.0);
    }

    #[test]
    fn text_reads_a_string_and_anything_else_as_empty() {
        assert_eq!(read_text(Some(&json!("hello"))), "hello");
        assert_eq!(read_text(Some(&json!(4))), "");
        assert_eq!(read_text(None), "");
    }

    #[test]
    fn a_number_shows_without_a_trailing_fraction() {
        assert_eq!(read_number_text(Some(&json!(5))), "5");
        assert_eq!(read_number_text(Some(&json!(5.0))), "5");
        assert_eq!(read_number_text(Some(&json!(2.5))), "2.5");
        assert_eq!(read_number_text(Some(&json!("5"))), "");
        assert_eq!(read_number_text(None), "");
    }

    #[test]
    fn a_choice_shows_a_listed_value_and_otherwise_the_first_option() {
        let options = [option("off"), option("full"), option("sidekick")];
        assert_eq!(read_choice(Some(&json!("full")), &options), Some("full"));
        assert_eq!(read_choice(Some(&json!("gone")), &options), Some("off"));
        assert_eq!(read_choice(Some(&json!(3)), &options), Some("off"));
        assert_eq!(read_choice(None, &options), Some("off"));
        assert_eq!(read_choice(None, &[]), None);
    }

    #[test]
    fn an_integer_slider_writes_a_json_integer() {
        assert_eq!(slider_value(30.0, true), json!(30));
        assert!(slider_value(30.0, true).is_i64());
        assert_eq!(slider_value(0.5, false), json!(0.5));
    }

    #[test]
    fn a_number_draft_parses_inside_its_limits() {
        assert_eq!(parse_number(" 12 ", true, None, None), Ok(json!(12)));
        assert_eq!(parse_number("2.5", false, None, None), Ok(json!(2.5)));
        assert_eq!(
            parse_number("5", false, Some(1.0), Some(10.0)),
            Ok(json!(5.0))
        );
    }

    #[test]
    fn a_number_draft_that_does_not_fit_says_why() {
        assert_eq!(
            parse_number("", true, None, None),
            Err("Enter a number.".to_owned())
        );
        assert_eq!(
            parse_number("abc", true, None, None),
            Err("Enter a number.".to_owned())
        );
        assert_eq!(
            parse_number("inf", false, None, None),
            Err("Enter a number.".to_owned())
        );
        assert_eq!(
            parse_number("2.5", true, None, None),
            Err("Enter a whole number.".to_owned())
        );
        assert_eq!(
            parse_number("0", true, Some(1.0), Some(10.0)),
            Err("Enter a number from 1 to 10.".to_owned())
        );
        assert_eq!(
            parse_number("11", true, Some(1.0), Some(10.0)),
            Err("Enter a number from 1 to 10.".to_owned())
        );
        assert_eq!(
            parse_number("0", true, Some(1.0), None),
            Err("Enter a number of 1 or more.".to_owned())
        );
        assert_eq!(
            parse_number("11", true, None, Some(10.0)),
            Err("Enter a number of 10 or less.".to_owned())
        );
    }

    fn condition(key: &str, test: Test) -> Condition {
        Condition {
            key: key.to_owned(),
            test,
        }
    }

    #[test]
    fn no_conditions_hold_trivially() {
        assert!(all_hold(&[], |_| None));
    }

    #[test]
    fn every_condition_must_hold() {
        let mode = json!("full");
        let sidekick = json!(false);
        let lookup = |key: &str| match key {
            "mode" => Some(&mode),
            "sidekick" => Some(&sidekick),
            _ => None,
        };
        let is_full = condition("mode", Test::Is(json!("full")));
        let not_sidekick = condition("sidekick", Test::IsNot(json!(true)));
        let is_off = condition("mode", Test::Is(json!("off")));
        assert!(all_hold(std::slice::from_ref(&is_full), lookup));
        assert!(all_hold(&[is_full.clone(), not_sidekick.clone()], lookup));
        assert!(!all_hold(&[is_full, not_sidekick, is_off], lookup));
    }

    #[test]
    fn a_missing_value_fails_is_and_passes_is_not() {
        assert!(!all_hold(&[condition("x", Test::Is(json!(true)))], |_| {
            None
        }));
        assert!(all_hold(
            &[condition("x", Test::IsNot(json!(true)))],
            |_| None
        ));
    }
}
