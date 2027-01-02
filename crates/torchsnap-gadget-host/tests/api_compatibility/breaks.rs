// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of breaks made on purpose, `gadgets/released-api/
//! accepted-breaks.toml`.
//!
//! ```toml
//! [[break]]
//! released = "0.10.0"                               # the release it is made against
//! finding = "M4 manifests/gadgets/app-torchsnap-calculator.toml"
//! reason = "the host refuses a value it used to ignore"
//! ```
//!
//! An entry accepts the finding with the same rule whose path is the
//! entry's or starts with the entry's path and a `/`. It has to be as deep
//! as the item its rule reports on, so a package or an interface cannot be
//! accepted wholesale. A version rule is met by a bump and is never
//! accepted, except the move to another major (`R6 major`) of a release
//! before 1.0. An entry that accepts nothing is stale and fails, and from
//! major 1 on a break is a new major and no entry is allowed.
//!
//! Before 1.0 a new minor is a hard cut (ADR 63): from a release at 0.x
//! to a live contract of another `major.minor`, structural breaks need no
//! entry and an entry against that release fails, `R6 major` aside.
//!
//! An entry never stands in for a version bump. Within one minor, every
//! change of the WIT or the schema is also the finding `R6c`, so what an
//! entry can accept there is an `M4` with an unchanged schema.

use crate::Finding;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Break {
    pub released: String,
    pub finding: String,
    pub reason: String,
}

/// Reads the list. A file without entries is empty.
pub fn parse(text: &str) -> Result<Vec<Break>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut breaks = Vec::new();
    let entries = match table.get("break") {
        None => return Ok(breaks),
        Some(toml::Value::Array(entries)) => entries,
        Some(_) => return Err("`break` is a list of tables: use [[break]]".to_owned()),
    };
    for (index, entry) in entries.iter().enumerate() {
        let field = |name: &str| {
            entry
                .get(name)
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("entry {} has no text `{name}`", index + 1))
        };
        breaks.push(Break {
            released: field("released")?,
            finding: field("finding")?,
            reason: field("reason")?,
        });
    }
    Ok(breaks)
}

/// The rule and the path of an entry's `finding`.
fn split(finding: &str) -> (&str, &str) {
    finding.split_once(' ').unwrap_or((finding, ""))
}

/// How many `/` separated segments the item of a rule has at least: the
/// entry cannot be shallower.
fn depth_of(rule: &str) -> usize {
    match rule {
        "R1" | "R4" => 2,
        "R2" | "R3" => 3,
        "R5" => 5,
        "M4" => 2,
        "M1" | "M2" | "M3" => 1,
        _ => 1,
    }
}

/// Whether `entry` (a path) accepts `finding` (a path).
fn covers(entry: &str, finding: &str) -> bool {
    finding == entry
        || finding
            .strip_prefix(entry)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The major of a version such as `0.10.0`.
fn major(version: &str) -> Option<u64> {
    version.split('.').next()?.parse().ok()
}

/// The `major.minor` of a version such as `0.10.0`.
fn track(version: &str) -> Option<(u64, u64)> {
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Whether the live contract leaves the minor of a release before 1.0: a
/// hard cut. The runtime matches an import of a 0.x package only to the
/// same minor, so it refuses every gadget built for that release whatever
/// changed, and a structural break needs no entry.
fn hard_cut(released: &str, live: &str) -> bool {
    match (track(released), track(live)) {
        (Some(was), Some(now)) => was.0 == 0 && was != now,
        _ => false,
    }
}

/// Whether `finding` is one of the version rules (`R6a` to `R6c` and
/// `R6 major`), which hold across a hard cut too.
fn version_rule(finding: &Finding) -> bool {
    finding.rule.starts_with("R6")
}

/// Checks `findings` against the entries made against `released`, the
/// version of the released copy, for the live contract at `live`. Returns
/// what is wrong, in words: entries that may not exist, entries that
/// accept nothing and findings no entry accepts. Across a hard cut only
/// the version rules count, and `R6 major` keeps its entry, the
/// declaration of 1.0.
pub fn apply(released: &str, live: &str, breaks: &[Break], findings: &[Finding]) -> Vec<String> {
    let mut problems = Vec::new();
    let cut = hard_cut(released, live);

    for entry in breaks {
        let (rule, path) = split(&entry.finding);
        if major(&entry.released).is_none_or(|major| major >= 1) {
            problems.push(format!(
                "`{}` is made against {}: from 1.0 on a break is a new major, which first \
                 changes the guard",
                entry.finding, entry.released
            ));
            continue;
        }
        if entry.released != released {
            // History: an entry made against an older release.
            continue;
        }
        if matches!(rule, "R6a" | "R6b" | "R6c") {
            problems.push(format!(
                "`{}`: a version rule is met by a bump, not accepted",
                entry.finding
            ));
            continue;
        }
        if cut && rule != "R6" {
            problems.push(format!(
                "`{}` is made against {released}, and {live} is a new minor before 1.0: \
                 that hard cut needs no entry, remove it",
                entry.finding
            ));
            continue;
        }
        if path.split('/').count() < depth_of(rule) {
            problems.push(format!(
                "`{}` names more than the item its rule reports on: name the item",
                entry.finding
            ));
            continue;
        }
        let mut accepted_any = false;
        for finding in findings {
            if finding.rule == rule && covers(path, &finding.path) {
                accepted_any = true;
            }
        }
        if !accepted_any {
            problems.push(format!(
                "`{}` is stale: no finding is left for it",
                entry.finding
            ));
        }
    }

    for finding in findings {
        if cut && !version_rule(finding) {
            continue;
        }
        let accepted = breaks.iter().any(|entry| {
            let (rule, path) = split(&entry.finding);
            entry.released == released
                && major(&entry.released).is_some_and(|major| major == 0)
                && !matches!(rule, "R6a" | "R6b" | "R6c")
                && path.split('/').count() >= depth_of(rule)
                && finding.rule == rule
                && covers(path, &finding.path)
        });
        if !accepted {
            problems.push(format!(
                "{}: {}\n  Fix the change, or add it to accepted-breaks.toml with its reason \
                 (see \"Changing the gadget API\" in gadgets/released-api/README.md)",
                finding.id(),
                finding.text
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(rule: &str, path: &str) -> Finding {
        Finding::new(rule, path.to_owned(), "changed".to_owned())
    }

    fn entry(released: &str, text: &str) -> Break {
        Break {
            released: released.to_owned(),
            finding: text.to_owned(),
            reason: "on purpose".to_owned(),
        }
    }

    const RELEASED: &str = "0.10.0";

    /// The problems of a live contract at the released minor, where every
    /// structural break needs its entry.
    fn problems(entries: &[Break], findings: &[Finding]) -> Vec<String> {
        apply(RELEASED, RELEASED, entries, findings)
    }

    // ----- what an entry accepts ---------------------------

    #[test]
    fn an_entry_accepts_its_finding_and_the_findings_inside_its_item() {
        let entries = [entry(
            RELEASED,
            "R3 torchsnap:host/clipboard/clipboard-error",
        )];
        let inside = finding("R3", "torchsnap:host/clipboard/clipboard-error");
        let below = finding("R3", "torchsnap:host/clipboard/clipboard-error/other");
        assert_eq!(problems(&entries, &[inside, below]), Vec::<String>::new());
    }

    #[test]
    fn a_path_prefix_that_is_no_segment_does_not_match() {
        let entries = [entry(
            RELEASED,
            "R3 torchsnap:host/clipboard/clipboard-error",
        )];
        let other = finding("R3", "torchsnap:host/clipboard/clipboard-errors");
        let found = problems(&entries, &[other]);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("stale"), "{found:?}");
        assert!(found[1].contains("clipboard-errors"), "{found:?}");
    }

    #[test]
    fn an_entry_of_another_rule_does_not_accept() {
        let entries = [entry(RELEASED, "R2 torchsnap:host/clipboard/write-text")];
        let found = problems(
            &entries,
            &[finding("R3", "torchsnap:host/clipboard/write-text")],
        );
        assert_eq!(found.len(), 2, "{found:?}");
    }

    // ----- what an entry may not be ------------------------

    #[test]
    fn an_entry_shallower_than_the_item_of_its_rule_fails() {
        for text in [
            "R1 torchsnap:gadget",
            "R2 torchsnap:gadget/search",
            "R3 torchsnap:host/clipboard",
            "R4 torchsnap:gadget",
            "R5 torchsnap:gadget/world/gadget",
            "M4 manifests",
        ] {
            let (rule, path) = split(text);
            let entries = [entry(RELEASED, text)];
            let deeper = format!("{path}/some-rule");
            let found = problems(&entries, &[finding(rule, &deeper)]);
            assert!(
                found.iter().any(|line| line.contains("names more than")),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn the_version_rules_are_never_accepted() {
        for rule in ["R6a", "R6b", "R6c"] {
            let entries = [entry(RELEASED, &format!("{rule} torchsnap:host"))];
            let found = problems(&entries, &[finding(rule, "torchsnap:host")]);
            assert!(
                found.iter().any(|line| line.contains("met by a bump")),
                "{rule}: {found:?}"
            );
        }
    }

    #[test]
    fn a_new_major_is_accepted_before_1_0_only() {
        let wanted = [finding("R6", "major")];
        let entries = [entry(RELEASED, "R6 major")];
        assert_eq!(problems(&entries, &wanted), Vec::<String>::new());

        let late = [entry("1.0.0", "R6 major")];
        let found = apply("1.0.0", "2.0.0", &late, &wanted);
        assert!(
            found.iter().any(|line| line.contains("from 1.0 on")),
            "{found:?}"
        );
    }

    #[test]
    fn an_entry_that_accepts_nothing_is_stale() {
        let entries = [entry(RELEASED, "R2 torchsnap:gadget/search/search")];
        let found = problems(&entries, &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("stale"), "{found:?}");
    }

    #[test]
    fn an_entry_for_another_version_is_history() {
        let entries = [entry("0.9.0", "R2 torchsnap:gadget/search/search")];
        assert_eq!(problems(&entries, &[]), Vec::<String>::new());
        // ... and accepts nothing now.
        let found = problems(&entries, &[finding("R2", "torchsnap:gadget/search/search")]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn an_unaccepted_finding_names_the_file_and_the_readme_section() {
        let found = problems(&[], &[finding("R2", "torchsnap:gadget/search/search")]);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("R2 torchsnap:gadget/search/search: changed"));
        assert!(found[0].contains("accepted-breaks.toml"), "{found:?}");
        assert!(found[0].contains("Changing the gadget API"), "{found:?}");
    }

    // ----- a new minor before 1.0 is a hard cut -------------

    #[test]
    fn a_break_across_a_minor_before_1_0_needs_no_entry() {
        let found = apply(
            "0.10.0",
            "0.12.0",
            &[],
            &[
                finding("R2", "torchsnap:gadget/search/search"),
                finding("R5", "torchsnap:gadget/world/gadget/export/search"),
                finding("M4", "manifests/gadgets/app-torchsnap-hello-world.toml"),
            ],
        );
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn a_break_within_a_minor_still_needs_its_entry() {
        let changed = [finding("R2", "torchsnap:gadget/query/answer")];
        let found = apply("0.12.0", "0.12.0", &[], &changed);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("R2 torchsnap:gadget/query/answer"),
            "{found:?}"
        );
        let entries = [entry("0.12.0", "R2 torchsnap:gadget/query/answer")];
        assert_eq!(
            apply("0.12.0", "0.12.0", &entries, &changed),
            Vec::<String>::new()
        );
    }

    #[test]
    fn from_1_0_on_a_new_minor_is_no_hard_cut() {
        let found = apply(
            "1.0.0",
            "1.1.0",
            &[],
            &[finding("R2", "torchsnap:gadget/query/answer")],
        );
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn the_version_rules_hold_across_a_hard_cut() {
        let found = apply("0.10.0", "0.12.0", &[], &[finding("R6a", "torchsnap:host")]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("R6a torchsnap:host"), "{found:?}");
    }

    #[test]
    fn an_entry_a_hard_cut_makes_moot_fails() {
        let entries = [entry("0.10.0", "R2 torchsnap:gadget/search/search")];
        let found = apply(
            "0.10.0",
            "0.12.0",
            &entries,
            &[finding("R2", "torchsnap:gadget/search/search")],
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("hard cut"), "{found:?}");
    }

    /// The move from 0.x to 1.0 crosses a minor too, so its structural
    /// breaks need no entry; `R6 major` still does, as the declaration of
    /// 1.0.
    #[test]
    fn the_declaration_of_1_0_still_takes_its_entry() {
        let changed = [
            finding("R6", "major"),
            finding("R2", "torchsnap:gadget/query/answer"),
        ];
        let found = apply("0.12.0", "1.0.0", &[], &changed);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("R6 major"), "{found:?}");
        let declared = [entry("0.12.0", "R6 major")];
        assert_eq!(
            apply("0.12.0", "1.0.0", &declared, &changed),
            Vec::<String>::new()
        );
    }

    // ----- the file ----------------------------------------

    #[test]
    fn the_file_parses_to_its_entries() {
        let text = "[[break]]\nreleased = \"0.10.0\"\nfinding = \"R2 a/b/c\"\nreason = \"why\"\n";
        assert_eq!(
            parse(text).expect("parses"),
            [Break {
                released: "0.10.0".into(),
                finding: "R2 a/b/c".into(),
                reason: "why".into()
            }]
        );
        assert_eq!(parse("").expect("an empty list"), []);
    }

    #[test]
    fn an_entry_without_its_reason_is_refused() {
        let error = parse("[[break]]\nreleased = \"0.10.0\"\nfinding = \"R2 a/b/c\"\n")
            .expect_err("no reason");
        assert!(error.contains("`reason`"), "{error}");
    }
}
