// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Judging the effects of a background call
//
// A call that no user is waiting for (a timer tick, a setting
// change, a finished request, a scheduled task) still answers with
// effects. The host honours the ones that mean something without a
// caller and drops the rest. The SDK holds the same table on the
// guest side (`runtime::honoured`), but a guest cannot be trusted to
// apply it, so the host applies it again.
// =========================================================

use torchsnap_gadget_ui::Effect;

/// What the host does with the effects of one background call.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Judged {
    /// The effects to act on, in the order the gadget gave them.
    pub(crate) honoured: Vec<Effect>,
    /// How many effects of each kind were dropped, in order of first
    /// appearance. The caller writes one warn record per kind.
    pub(crate) dropped: Vec<(&'static str, usize)>,
}

/// What the host does with the effects a settings page action answered.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JudgedAction {
    /// The text of the first `show-message`: the action's failure.
    pub(crate) message: Option<String>,
    /// The effects that concern the gadget as a whole, in the order the
    /// gadget gave them.
    pub(crate) honoured: Vec<Effect>,
    /// How many effects of each kind were dropped, in order of first
    /// appearance. The caller writes one warn record per kind.
    pub(crate) dropped: Vec<(&'static str, usize)>,
}

/// Judges the effects of a settings page action. The user is in Settings,
/// so a `show-message` is the action's failure and `open-settings` has
/// nothing left to open. A problem report, its clearing and a request to
/// search again concern the gadget and are honoured as in a background
/// call. Everything
/// else, a second message included, is dropped.
pub(crate) fn judge_settings_action(effects: Vec<Effect>) -> JudgedAction {
    let mut judged = JudgedAction::default();
    for effect in effects {
        match effect {
            Effect::ShowMessage(text) if judged.message.is_none() => {
                judged.message = Some(text);
            }
            Effect::RefreshSearch | Effect::ReportProblem(_) | Effect::ClearProblem => {
                judged.honoured.push(effect)
            }
            Effect::OpenSettings => {}
            other => note_dropped(&mut judged.dropped, other.name()),
        }
    }
    judged
}

/// Counts one more dropped effect of kind `name`.
fn note_dropped(dropped: &mut Vec<(&'static str, usize)>, name: &'static str) {
    match dropped.iter_mut().find(|(known, _)| *known == name) {
        Some((_, count)) => *count += 1,
        None => dropped.push((name, 1)),
    }
}

/// Judges the effects of a background call. `stamped` is whether the call
/// descends from a user event that is still recent: then a `dismiss` or a
/// `show-message` is the answer to what the user just did. Without it only
/// the effects that concern the gadget itself count. Everything that
/// needs a direct stamp, or that a gadget has no business doing at
/// gadget scope, is dropped.
pub(crate) fn judge_background(stamped: bool, effects: Vec<Effect>) -> Judged {
    let mut judged = Judged::default();
    for effect in effects {
        let honoured = match &effect {
            Effect::RefreshSearch | Effect::ReportProblem(_) | Effect::ClearProblem => true,
            Effect::Dismiss | Effect::ShowMessage(_) => stamped,
            // `Effect` is non-exhaustive: a case added later is dropped until
            // this table names it.
            _ => false,
        };
        if honoured {
            judged.honoured.push(effect);
            continue;
        }
        note_dropped(&mut judged.dropped, effect.name());
    }
    judged
}

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_gadget_ui::ViewRequest;

    fn every_effect() -> Vec<Effect> {
        vec![
            Effect::Dismiss,
            Effect::Close,
            Effect::OpenView(ViewRequest::named("calendar")),
            Effect::OpenSettings,
            Effect::ShowMessage("done".into()),
            Effect::SetQuery("q".into()),
            Effect::Select("row".into()),
            Effect::RefreshSearch,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem,
            Effect::Extension {
                kind: "x".into(),
                args: vec![],
            },
        ]
    }

    #[test]
    fn without_a_stamp_only_the_gadget_wide_effects_count() {
        let judged = judge_background(false, every_effect());
        assert_eq!(
            judged.honoured,
            vec![
                Effect::RefreshSearch,
                Effect::ReportProblem("lost".into()),
                Effect::ClearProblem
            ]
        );
        let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "dismiss",
                "close",
                "open-view",
                "open-settings",
                "show-message",
                "set-query",
                "select",
                "extension"
            ]
        );
    }

    #[test]
    fn with_a_stamp_dismiss_and_show_message_count_too() {
        let judged = judge_background(true, every_effect());
        assert_eq!(
            judged.honoured,
            vec![
                Effect::Dismiss,
                Effect::ShowMessage("done".into()),
                Effect::RefreshSearch,
                Effect::ReportProblem("lost".into()),
                Effect::ClearProblem,
            ]
        );
        let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "close",
                "open-view",
                "open-settings",
                "set-query",
                "select",
                "extension"
            ]
        );
    }

    #[test]
    fn a_settings_action_takes_the_first_message_and_the_gadget_wide_effects() {
        let judged = judge_settings_action(every_effect());

        assert_eq!(judged.message.as_deref(), Some("done"));
        assert_eq!(
            judged.honoured,
            vec![
                Effect::RefreshSearch,
                Effect::ReportProblem("lost".into()),
                Effect::ClearProblem
            ]
        );
        let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "dismiss",
                "close",
                "open-view",
                "set-query",
                "select",
                "extension"
            ],
            "open-settings has nothing to open on a settings page and is not reported"
        );
    }

    #[test]
    fn a_second_message_of_a_settings_action_is_dropped_and_counted() {
        let judged = judge_settings_action(vec![
            Effect::ShowMessage("first".into()),
            Effect::ShowMessage("second".into()),
            Effect::ShowMessage("third".into()),
        ]);

        assert_eq!(judged.message.as_deref(), Some("first"));
        assert!(judged.honoured.is_empty());
        assert_eq!(judged.dropped, vec![("show-message", 2)]);
    }

    #[test]
    fn a_settings_action_with_no_effects_gives_an_empty_verdict() {
        assert_eq!(judge_settings_action(Vec::new()), JudgedAction::default());
    }

    #[test]
    fn dropped_effects_of_one_kind_are_counted_once_each() {
        let judged = judge_background(
            false,
            vec![Effect::Dismiss, Effect::RefreshSearch, Effect::Dismiss],
        );
        assert_eq!(judged.honoured, vec![Effect::RefreshSearch]);
        assert_eq!(judged.dropped, vec![("dismiss", 2)]);
    }

    #[test]
    fn no_effects_give_an_empty_verdict() {
        assert_eq!(judge_background(true, vec![]), Judged::default());
    }
}
