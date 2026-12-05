// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::error::ManifestError;

/// Why a `schedule` is not a 5-field POSIX cron expression.
#[derive(Debug, thiserror::Error)]
pub enum ScheduleError {
    #[error(
        "expected 5-field POSIX cron `minute hour day month weekday`, got {found} field(s) \u{2014} \
         sub-minute scheduling and 6/7-field Quartz syntax are not supported"
    )]
    FieldCount { found: usize },
    #[error(transparent)]
    Syntax(#[from] cron::error::Error),
}

// =========================================================
// Schedules
// =========================================================

/// One `[schedules.<id>]` table: scheduled background work.
///
/// `cron` is a 5-field POSIX cron expression
/// (`minute hour day month weekday`). The host parses and validates it at
/// manifest load time and keeps the parsed `cron::Schedule` in the bridge.
/// This struct only carries the user-facing text so that
/// (de)serialization stays straightforward.
///
/// Sub-minute scheduling is rejected: the `cron` crate's own syntax has 6
/// or 7 fields, and the stricter 5-field form keeps the schedule space
/// predictable.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleDef {
    /// 5-field POSIX cron expression
    /// (`minute hour day month weekday`).
    pub cron: String,
}

/// Verify that every schedule is keyed by a valid id and holds a valid
/// 5-field POSIX cron expression. TOML itself refuses two tables with one
/// id.
///
/// Both checks happen at manifest load time so that broken schedules
/// surface as clean gadget-load errors instead of crashing the scheduler
/// later.
pub(crate) fn validate_schedules(
    schedules: &BTreeMap<String, ScheduleDef>,
) -> Result<(), ManifestError> {
    for (id, schedule) in schedules {
        crate::validate_entry_id("schedule", id)?;
        parse_cron_schedule(&schedule.cron).map_err(|source| ManifestError::InvalidSchedule {
            id: id.clone(),
            source,
        })?;
    }
    Ok(())
}

/// Parse a 5-field POSIX cron expression
/// (`minute hour day month weekday`) into a
/// `cron::Schedule`.
///
/// The `cron` crate uses Quartz-style 6/7-field syntax
/// (`sec min hour day month dow [year]`), so we wrap the
/// user's 5 fields with `0` for seconds and `*` for year.
/// A pre-check on the field count catches the most common
/// authoring errors — wrong number of fields, Quartz macros
/// like `@daily` — with a friendly message before delegating
/// to `cron` for full validation.
pub(crate) fn parse_cron_schedule(schedule: &str) -> Result<cron::Schedule, ScheduleError> {
    use std::str::FromStr;

    // Pre-check the field count so gadget authors who pass
    // a 4/6/7-field expression get a clear "expected
    // 5-field POSIX cron" message instead of an opaque
    // Quartz-internal error from the `cron` crate. The
    // wrapping below is still the actual validation
    // mechanism — this check just catches the common
    // failure modes early with a friendlier explanation.
    let field_count = schedule.split_whitespace().count();
    if field_count != 5 {
        return Err(ScheduleError::FieldCount { found: field_count });
    }

    // The `cron` crate uses Quartz-style 6/7-field syntax
    // (`sec min hour day month dow [year]`), so we wrap the
    // user's 5 fields with `0` for seconds and `*` for year.
    // This wrapping is also a defensive validation: a valid
    // 5-field POSIX expression becomes a valid 7-field
    // Quartz expression that `cron::Schedule::from_str`
    // accepts; a malformed expression that somehow has 5
    // tokens but isn't valid POSIX cron becomes a malformed
    // 7-field Quartz expression that the parser rejects
    // with its own error.
    let normalized = format!("0 {schedule} *");
    Ok(cron::Schedule::from_str(&normalized)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedules(entries: &[(&str, &str)]) -> BTreeMap<String, ScheduleDef> {
        entries
            .iter()
            .map(|(id, cron)| {
                (
                    (*id).to_owned(),
                    ScheduleDef {
                        cron: (*cron).to_owned(),
                    },
                )
            })
            .collect()
    }

    fn refusal(entries: &[(&str, &str)]) -> String {
        let error = validate_schedules(&schedules(entries)).unwrap_err();
        crate::chain::Chain(&error).to_string()
    }

    #[test]
    fn no_schedules_is_ok() {
        validate_schedules(&BTreeMap::new()).unwrap();
    }

    #[test]
    fn valid_5_field_cron_accepted() {
        validate_schedules(&schedules(&[("cleanup", "*/30 * * * *")])).unwrap();
        validate_schedules(&schedules(&[("daily", "0 4 * * *")])).unwrap();
    }

    #[test]
    fn six_field_cron_rejected() {
        // Quartz-style 6-field input is out of scope so gadgets cannot
        // schedule at second resolution.
        assert!(refusal(&[("bad", "0 */30 * * * *")]).contains("schedule"));
    }

    #[test]
    fn malformed_cron_rejected() {
        assert!(refusal(&[("bad", "not a cron")]).contains("schedule"));
    }

    #[test]
    fn empty_schedule_rejected() {
        assert!(refusal(&[("bad", "")]).contains("5-field"));
    }

    #[test]
    fn four_field_schedule_rejected() {
        assert!(refusal(&[("bad", "* * * *")]).contains("5-field"));
    }

    #[test]
    fn seven_field_schedule_rejected() {
        assert!(refusal(&[("bad", "0 */30 * * * * *")]).contains("5-field"));
    }

    #[test]
    fn all_wildcards_5_field_accepted() {
        validate_schedules(&schedules(&[("ok", "* * * * *")])).unwrap();
    }

    #[test]
    fn quartz_macro_at_daily_rejected() {
        // `@daily` is a single-token macro; the field count catches it
        // before the `cron` crate sees it.
        assert!(refusal(&[("bad", "@daily")]).contains("5-field"));
    }

    #[test]
    fn a_schedule_id_outside_the_charset_is_rejected() {
        assert!(refusal(&[("Bad_Id", "* * * * *")]).contains("schedule id"));
    }
}
