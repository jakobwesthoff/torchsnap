// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The full text of every manifest validation error.
//!
//! A gadget author reads these in the install review and on the
//! Gadgets page, where `LoadFailure::reason` shows the first line. The
//! texts are the contract: each test pins one variant verbatim, so a
//! change of the error types cannot reword them unnoticed.

use super::Manifest;
use super::test_helpers::minimal;
use crate::gadget_host::LoadFailure;

/// The text the install review shows for a manifest that fails to
/// parse: the whole chain on one line.
fn rejected(extra: &str) -> String {
    let error: anyhow::Error = Manifest::parse(&minimal(extra)).expect_err(extra).into();
    format!("{error:#}")
}

/// The text the Gadgets page shows for the same manifest.
fn reason(extra: &str) -> String {
    let error: anyhow::Error = Manifest::parse(&minimal(extra)).expect_err(extra).into();
    LoadFailure::new("test".into(), None, error).reason()
}

// =========================================================
// [[permissions.command]]: the rule itself
// =========================================================

#[test]
fn command_rule_with_an_empty_binary() {
    assert_eq!(
        rejected("[[permissions.command]]\nbinary = \"\""),
        "`[[permissions.command]]` rule 0 has empty `binary`"
    );
}

#[test]
fn command_rule_with_a_nul_byte_in_the_binary() {
    assert_eq!(
        rejected("[[permissions.command]]\nbinary = \"a\\u0000b\""),
        "`[[permissions.command]]` rule 0 `binary` contains a NUL byte"
    );
}

#[test]
fn command_rule_with_a_relative_binary() {
    assert_eq!(
        rejected("[[permissions.command]]\nbinary = \"bin/tool\""),
        "Command rule 0: the binary \"bin/tool\" must be an absolute path or a bare program name"
    );
}

#[test]
fn command_rule_for_an_opener() {
    assert_eq!(
        rejected("[[permissions.command]]\nbinary = \"/usr/bin/open\""),
        "Command rule 0: the binary \"/usr/bin/open\" is an opener, which starts whatever \
         application is registered for its argument; use `[permissions.opener] open-path = true` \
         instead"
    );
}

#[test]
fn command_rule_with_an_argument_after_rest() {
    assert_eq!(
        rejected(
            "[[permissions.command]]\nbinary = \"ls\"\n\
             argv = [{ kind = \"rest\", constraint = { kind = \"any-string\" } }, { kind = \"any-string\" }]"
        ),
        "`[[permissions.command]]` rule 0 declares an argv constraint at position 1 after a \
         `rest` constraint \u{2014} `rest` must be the trailing position"
    );
}

#[test]
fn command_rule_with_a_zero_ceiling() {
    for field in ["timeout-ms-max", "max-output-bytes", "max-stdin-bytes"] {
        assert_eq!(
            rejected(&format!(
                "[[permissions.command]]\nbinary = \"ls\"\n{field} = 0"
            )),
            format!(
                "`[[permissions.command]]` rule 0 `{field}` is 0, which allows no invocation \
                 to succeed; use a positive limit or remove the key"
            )
        );
    }
}

#[test]
fn two_command_rules_that_can_accept_the_same_call() {
    assert_eq!(
        rejected(
            "[[permissions.command]]\nbinary = \"ls\"\n[[permissions.command]]\nbinary = \"ls\""
        ),
        "`[[permissions.command]]` rules 0 and 1 both grant `ls` and accept \
         potentially-overlapping argv shapes \u{2014} split or merge them so each invocation \
         matches exactly one rule"
    );
}

#[test]
fn the_second_rule_carries_its_own_index() {
    assert_eq!(
        rejected(
            "[[permissions.command]]\nbinary = \"ls\"\nargv = [{ kind = \"literal\", value = \"a\" }]\n\
             [[permissions.command]]\nbinary = \"\""
        ),
        "`[[permissions.command]]` rule 1 has empty `binary`"
    );
}

// =========================================================
// [[permissions.command]]: argv constraints
// =========================================================

/// A rule with one argv constraint, written as inline TOML.
fn argv(constraint: &str) -> String {
    format!("[[permissions.command]]\nbinary = \"ls\"\nargv = [{constraint}]")
}

#[test]
fn argv_literal_with_an_unknown_variable() {
    assert_eq!(
        rejected(&argv("{ kind = \"literal\", value = \"${nope}\" }")),
        "rule 0 argv[0].value: unknown variable `${nope}` in `${nope}`"
    );
}

#[test]
fn argv_literal_with_an_unterminated_variable() {
    assert_eq!(
        rejected(&argv("{ kind = \"literal\", value = \"${nope\" }")),
        "rule 0 argv[0].value: unterminated `${...}` reference at `${nope` in `${nope`"
    );
}

#[test]
fn argv_enum_without_values() {
    assert_eq!(
        rejected(&argv("{ kind = \"enum\", values = [] }")),
        "rule 0 argv[0] `enum` constraint has empty `values` list"
    );
}

#[test]
fn argv_enum_with_an_unknown_variable() {
    assert_eq!(
        rejected(&argv("{ kind = \"enum\", values = [\"a\", \"${nope}\"] }")),
        "rule 0 argv[0].values: unknown variable `${nope}` in `${nope}`"
    );
}

#[test]
fn argv_glob_with_an_empty_pattern() {
    assert_eq!(
        rejected(&argv("{ kind = \"glob\", pattern = \"\" }")),
        "rule 0 argv[0] `glob` constraint has empty `pattern`"
    );
}

#[test]
fn argv_glob_that_does_not_compile() {
    assert_eq!(
        rejected(&argv("{ kind = \"glob\", pattern = \"[\" }")),
        "rule 0 argv[0] `glob` pattern `[` does not compile: error parsing glob '['\
         : unclosed character class; missing ']'"
    );
}

#[test]
fn argv_regex_that_does_not_compile() {
    assert_eq!(
        rejected(&argv("{ kind = \"regex\", pattern = \"(\" }")),
        "rule 0 argv[0] `regex` pattern `(` does not compile: regex parse error:\n    \
         ^(?:()$\n     ^\nerror: unclosed group"
    );
}

#[test]
fn argv_path_under_with_an_empty_root() {
    assert_eq!(
        rejected(&argv("{ kind = \"path-under\", root = \"\" }")),
        "rule 0 argv[0] `path-under` constraint has empty `root`"
    );
}

#[test]
fn argv_path_under_with_an_unknown_variable() {
    assert_eq!(
        rejected(&argv("{ kind = \"path-under\", root = \"${nope}/x\" }")),
        "rule 0 argv[0].root: unknown variable `${nope}` in `${nope}/x`"
    );
}

#[test]
fn argv_rest_nested_in_rest() {
    assert_eq!(
        rejected(&argv(
            "{ kind = \"rest\", constraint = { kind = \"rest\", constraint = { kind = \"any-string\" } } }"
        )),
        "rule 0 argv[0] declares a `rest` constraint nested inside another `rest` \u{2014} \
         `rest` may only appear at the top level"
    );
}

#[test]
fn argv_inside_rest_is_checked_like_any_other() {
    assert_eq!(
        rejected(&argv(
            "{ kind = \"rest\", constraint = { kind = \"enum\", values = [] } }"
        )),
        "rule 0 argv[0] `enum` constraint has empty `values` list"
    );
}

// =========================================================
// [[permissions.command]]: where a value points
// =========================================================

#[test]
fn argv_literal_naming_a_writable_variable() {
    assert_eq!(
        rejected(&argv(
            "{ kind = \"literal\", value = \"${gadget-data}/x\" }"
        )),
        "Command rule 0: argument 0 \"${gadget-data}/x\" uses ${gadget-data}, an area the \
         gadget can write"
    );
}

#[test]
fn argv_literal_with_a_parent_segment() {
    assert_eq!(
        rejected(&argv("{ kind = \"literal\", value = \"/a/../b\" }")),
        "Command rule 0: argument 0 \"/a/../b\" contains a path with \"..\""
    );
}

#[test]
fn argv_enum_value_naming_a_writable_variable() {
    assert_eq!(
        rejected(&argv("{ kind = \"enum\", values = [\"${gadget-data}\"] }")),
        "Command rule 0: argument 0 \"${gadget-data}\" uses ${gadget-data}, an area the \
         gadget can write"
    );
}

#[test]
fn argv_path_under_root_that_is_not_absolute() {
    assert_eq!(
        rejected(&argv("{ kind = \"path-under\", root = \"rel\" }")),
        "Command rule 0: the path-under root of argument 0 \"rel\" is not absolute; start it \
         with / or a ${...} variable"
    );
}

#[test]
fn argv_path_under_root_with_a_parent_segment() {
    assert_eq!(
        rejected(&argv("{ kind = \"path-under\", root = \"/a/../b\" }")),
        "Command rule 0: the path-under root of argument 0 \"/a/../b\" contains \"..\""
    );
}

#[test]
fn argv_path_under_root_in_a_writable_area() {
    assert_eq!(
        rejected(&argv(
            "{ kind = \"path-under\", root = \"${gadget-data}\" }"
        )),
        "Command rule 0: the path-under root of argument 0 \"${gadget-data}\" uses \
         ${gadget-data}, an area the gadget can write"
    );
}

#[test]
fn a_later_argument_is_located_at_its_position() {
    assert_eq!(
        rejected(&argv(
            "{ kind = \"any-string\" }, { kind = \"literal\", value = \"/a/../b\" }"
        )),
        "Command rule 0: argument 1 \"/a/../b\" contains a path with \"..\""
    );
}

// =========================================================
// [[permissions.command]]: working directory
// =========================================================

fn cwd(root: &str) -> String {
    format!("[[permissions.command]]\nbinary = \"ls\"\ncwd = \"{root}\"")
}

#[test]
fn cwd_that_is_empty() {
    assert_eq!(
        rejected(&cwd("")),
        "Command rule 0: the working directory is empty"
    );
}

#[test]
fn cwd_that_is_not_absolute() {
    assert_eq!(
        rejected(&cwd("rel")),
        "Command rule 0: the working directory \"rel\" is not absolute; start it with / or a \
         ${...} variable"
    );
}

#[test]
fn cwd_with_a_parent_segment() {
    assert_eq!(
        rejected(&cwd("/a/../b")),
        "Command rule 0: the working directory \"/a/../b\" contains \"..\""
    );
}

#[test]
fn cwd_with_an_unknown_variable() {
    assert_eq!(
        rejected(&cwd("${nope}/x")),
        "rule 0 the working directory: unknown variable `${nope}` in `${nope}/x`"
    );
}

#[test]
fn cwd_in_a_writable_area() {
    assert_eq!(
        rejected(&cwd("${gadget-archive}/x")),
        "Command rule 0: the working directory \"${gadget-archive}/x\" uses \
         ${gadget-archive}, an area the gadget can write"
    );
}

// =========================================================
// [[permissions.command]]: environment
// =========================================================

fn env(entry: &str) -> String {
    format!("[[permissions.command]]\nbinary = \"ls\"\n[permissions.command.env]\n{entry}")
}

#[test]
fn env_name_that_is_empty() {
    assert_eq!(
        rejected(&env("\"\" = { kind = \"any-string\" }")),
        "Command rule 0: an environment variable has an empty name"
    );
}

#[test]
fn env_name_with_a_nul_byte() {
    assert_eq!(
        rejected(&env("\"A\\u0000B\" = { kind = \"any-string\" }")),
        "Command rule 0: the environment variable name \"A\0B\" contains a NUL byte"
    );
}

#[test]
fn env_name_with_an_equals_sign() {
    assert_eq!(
        rejected(&env("\"A=B\" = { kind = \"any-string\" }")),
        "Command rule 0: the environment variable name \"A=B\" contains \"=\""
    );
}

#[test]
fn env_names_that_load_other_code() {
    for key in ["PATH", "path", "DYLD_INSERT_LIBRARIES", "git_config_key_0"] {
        assert_eq!(
            rejected(&env(&format!("{key} = {{ kind = \"any-string\" }}"))),
            format!(
                "Command rule 0: the environment variable {key} cannot be declared, since it \
                 makes the program load or run other code"
            )
        );
    }
}

#[test]
fn env_value_constrained_by_rest() {
    assert_eq!(
        rejected(&env(
            "FOO = { kind = \"rest\", constraint = { kind = \"any-string\" } }"
        )),
        "Command rule 0: rest is not a value constraint, as used for FOO"
    );
}

#[test]
fn env_path_under_root_in_a_writable_area() {
    assert_eq!(
        rejected(&env(
            "FOO = { kind = \"path-under\", root = \"${gadget-data}\" }"
        )),
        "Command rule 0: the path-under root of FOO \"${gadget-data}\" uses ${gadget-data}, an \
         area the gadget can write"
    );
}

#[test]
fn env_literal_with_a_relative_path() {
    assert_eq!(
        rejected(&env("FOO = { kind = \"literal\", value = \"a/b\" }")),
        "Command rule 0: environment variable FOO: the value \"a/b\" contains the relative path \
         \"a/b\"; use an absolute path or a ${...} variable"
    );
}

#[test]
fn env_enum_with_a_relative_path() {
    assert_eq!(
        rejected(&env(
            "FOO = { kind = \"enum\", values = [\"/ok\", \"x=a/b\"] }"
        )),
        "Command rule 0: environment variable FOO: the value \"x=a/b\" contains the relative \
         path \"a/b\"; use an absolute path or a ${...} variable"
    );
}

#[test]
fn env_literal_in_a_writable_area() {
    assert_eq!(
        rejected(&env(
            "FOO = { kind = \"literal\", value = \"${gadget-data}\" }"
        )),
        "Command rule 0: the value of FOO \"${gadget-data}\" uses ${gadget-data}, an area the \
         gadget can write"
    );
}

#[test]
fn env_literal_with_a_parent_segment() {
    assert_eq!(
        rejected(&env("FOO = { kind = \"literal\", value = \"/a/../b\" }")),
        "Command rule 0: the value of FOO \"/a/../b\" contains a path with \"..\""
    );
}

#[test]
fn env_literal_with_an_unknown_variable() {
    assert_eq!(
        rejected(&env("FOO = { kind = \"literal\", value = \"${nope}\" }")),
        "Command rule 0: environment variable FOO.value: unknown variable `${nope}` in `${nope}`"
    );
}

#[test]
fn env_enum_without_values() {
    assert_eq!(
        rejected(&env("FOO = { kind = \"enum\", values = [] }")),
        "Command rule 0: environment variable FOO `enum` constraint has empty `values` list"
    );
}

#[test]
fn env_regex_that_does_not_compile() {
    assert_eq!(
        rejected(&env("FOO = { kind = \"regex\", pattern = \"(\" }")),
        "Command rule 0: environment variable FOO `regex` pattern `(` does not compile: regex \
         parse error:\n    ^(?:()$\n     ^\nerror: unclosed group"
    );
}

// =========================================================
// [permissions.filesystem]
// =========================================================

fn fs(read: &str) -> String {
    format!("[permissions.filesystem]\nread = [{read}]")
}

#[test]
fn filesystem_with_an_empty_read_list() {
    assert_eq!(
        rejected(&fs("")),
        "`[permissions.filesystem]` declared with an empty `read` list \u{2014} either add at \
         least one path pattern or remove the section"
    );
}

#[test]
fn filesystem_with_an_empty_pattern() {
    assert_eq!(
        rejected(&fs("\"/ok\", \"\"")),
        "`[permissions.filesystem]` read[1]: empty pattern; remove the entry or supply a real path"
    );
}

#[test]
fn filesystem_pattern_that_is_not_absolute() {
    assert_eq!(
        rejected(&fs("\"rel/x\"")),
        "`[permissions.filesystem]` read[0]: pattern `rel/x` is not absolute; start it with `/` \
         or a `${...}` variable"
    );
}

#[test]
fn filesystem_pattern_with_a_traversal_segment() {
    assert_eq!(
        rejected(&fs("\"/a/../b\"")),
        "`[permissions.filesystem]` read[0]: pattern `/a/../b` contains a `..` traversal \
         segment; declare absolute paths only"
    );
}

#[test]
fn filesystem_pattern_with_an_unknown_variable() {
    assert_eq!(
        rejected(&fs("\"/ok\", \"${nope}/x\"")),
        "permissions.filesystem.read[1]: unknown variable `${nope}` in `${nope}/x`"
    );
}

// =========================================================
// [permissions.http]
// =========================================================

#[test]
fn http_with_an_empty_origins_list() {
    assert_eq!(
        rejected("[permissions.http]\norigins = []"),
        "`[permissions.http]` declared with an empty `origins` list \u{2014} either add at least \
         one origin (or `\"*\"`) or remove the section"
    );
}

#[test]
fn http_origin_that_is_not_a_url() {
    assert_eq!(
        rejected("[permissions.http]\norigins = [\"not a url\"]"),
        "`[permissions.http]` origin `not a url` is not a valid URL: relative URL without a base"
    );
}

#[test]
fn http_origin_without_scheme_and_host() {
    assert_eq!(
        rejected("[permissions.http]\norigins = [\"data:text/plain,x\"]"),
        "`[permissions.http]` origin `data:text/plain,x` has no scheme and host; write an \
         origin such as `https://api.example.com`"
    );
}

#[test]
fn http_origin_with_a_path() {
    assert_eq!(
        rejected("[permissions.http]\norigins = [\"https://example.com/api\"]"),
        "`[permissions.http]` origin `https://example.com/api` has a path, query or fragment; \
         an origin grants its whole host, so write only scheme, host and port"
    );
}

// =========================================================
// [permissions.opener]
// =========================================================

#[test]
fn opener_that_grants_nothing() {
    assert_eq!(
        rejected("[permissions.opener]"),
        "`[permissions.opener]` declared without granting any capability \u{2014} add at least \
         one scheme or set `open-path` / `reveal-path` to `true`"
    );
}

#[test]
fn opener_scheme_outside_the_grammar() {
    assert_eq!(
        rejected("[permissions.opener]\nschemes = [\"https\", \"1http\"]"),
        "`[permissions.opener]` schemes[1]: `1http` is not a valid URL scheme; write the bare \
         name, such as `https`, or `*` for any scheme"
    );
}

// =========================================================
// What the Gadgets page shows
// =========================================================

#[test]
fn the_gadgets_page_shows_the_located_problem_with_its_cause() {
    assert_eq!(
        reason(&argv("{ kind = \"glob\", pattern = \"[\" }")),
        "rule 0 argv[0] `glob` pattern `[` does not compile: error parsing glob '['\
         : unclosed character class; missing ']'"
    );
}

#[test]
fn the_gadgets_page_cuts_a_multi_line_cause_after_its_first_line() {
    assert_eq!(
        reason(&argv("{ kind = \"regex\", pattern = \"(\" }")),
        "rule 0 argv[0] `regex` pattern `(` does not compile: regex parse error:"
    );
}

#[test]
fn the_gadgets_page_shows_a_variable_problem_with_its_rule() {
    assert_eq!(
        reason(&cwd("${nope}/x")),
        "rule 0 the working directory: unknown variable `${nope}` in `${nope}/x`"
    );
}

// =========================================================
// What the error carries
// =========================================================

mod typed {
    use super::*;
    use crate::error::find_source;
    use crate::paths::VariableError;
    use crate::wasm::manifest::{ConstraintSite, ManifestError, PermissionError, ValueSpot};

    /// The permission error at the root of a rejected manifest.
    fn permission(error: &anyhow::Error) -> &PermissionError {
        match find_source::<ManifestError>(&**error) {
            Some(ManifestError::Permission(permission)) => permission,
            other => panic!("expected a permission error, found {other:?}"),
        }
    }

    fn error_of(extra: &str) -> anyhow::Error {
        Manifest::parse(&minimal(extra)).expect_err(extra).into()
    }

    #[test]
    fn a_pattern_that_does_not_compile_holds_the_foreign_error_as_its_source() {
        let error = error_of(&argv("{ kind = \"glob\", pattern = \"[\" }"));

        let located = permission(&error);
        assert!(matches!(
            located,
            PermissionError::GlobDoesNotCompile {
                site: ConstraintSite::Argv { rule: 0, index: 0 },
                pattern,
                ..
            } if pattern == "["
        ));
        assert!(find_source::<globset::Error>(&*error).is_some());
        assert_eq!(
            located.to_string(),
            "rule 0 argv[0] `glob` pattern `[` does not compile",
            "the message leaves the cause to its source"
        );
    }

    #[test]
    fn a_bad_url_holds_the_parse_error_as_its_source() {
        let error = error_of("[permissions.http]\norigins = [\"not a url\"]");

        assert!(matches!(
            Some(permission(&error)),
            Some(PermissionError::OriginNotAUrl { origin, .. }) if origin == "not a url"
        ));
        assert!(find_source::<url::ParseError>(&*error).is_some());
    }

    #[test]
    fn an_unknown_variable_names_its_site_and_keeps_the_variable_error() {
        let error = error_of(&cwd("${nope}/x"));

        assert!(matches!(
            Some(permission(&error)),
            Some(PermissionError::UnknownVariableInRoot {
                rule: 0,
                spot: ValueSpot::WorkingDirectory,
                ..
            })
        ));
        assert_eq!(
            find_source::<VariableError>(&*error),
            Some(&VariableError::Unknown {
                name: "nope".into(),
                text: "${nope}/x".into(),
            })
        );
    }

    #[test]
    fn an_environment_problem_carries_its_rule_and_key() {
        let error = error_of(&env("PATH = { kind = \"any-string\" }"));

        assert!(matches!(
            Some(permission(&error)),
            Some(PermissionError::EnvKeyRejected { rule: 0, key }) if key == "PATH"
        ));
    }

    #[test]
    fn a_problem_without_a_foreign_cause_has_no_source() {
        let error = error_of(&fs(""));

        let located = permission(&error);
        assert!(matches!(located, PermissionError::EmptyReadList));
        assert!(std::error::Error::source(located).is_none());
    }
}

// =========================================================
// The manifest itself
// =========================================================

/// The text for a complete manifest, not one built from `minimal`.
fn rejected_manifest(source: &str) -> String {
    let error = Manifest::parse(source).expect_err(source);
    crate::error::Chain(&error).to_string()
}

#[test]
fn a_manifest_that_is_not_toml() {
    assert_eq!(
        rejected_manifest("[gadget"),
        "invalid manifest: TOML parse error at line 1, column 8\n  |\n1 | [gadget\n  |        ^\n\
         unclosed table, expected `]`\n"
    );
}

#[test]
fn a_gadget_api_that_is_no_major_minor() {
    assert_eq!(
        rejected("api = \"x\""),
        "invalid manifest: `api` must look like `0.3` (major.minor), found `x`"
    );
}

#[test]
fn a_gadget_id_with_an_invalid_character() {
    assert_eq!(
        rejected_manifest(&minimal("").replace("test-gadget", "Bad")),
        "invalid manifest: TOML parse error at line 3, column 14\n  |\n3 |         id = \"Bad\"\n  |              ^^^^^\n\
         gadget id `Bad` contains invalid character `B`: only lowercase letters, digits and \
         hyphens are allowed, use `bad`\n"
    );
}

#[test]
fn gadget_ids_that_break_a_rule() {
    use super::validate_gadget_id;
    for (id, text) in [
        ("", "gadget id must not be empty"),
        (
            "-a",
            "gadget id `-a` must not start or end with a hyphen, use `a`",
        ),
        (
            "a-",
            "gadget id `a-` must not start or end with a hyphen, use `a`",
        ),
        ("-", "gadget id `-` must not start or end with a hyphen"),
        (
            "aB",
            "gadget id `aB` contains invalid character `B`: only lowercase letters, digits and \
             hyphens are allowed, use `ab`",
        ),
    ] {
        assert_eq!(validate_gadget_id(id).unwrap_err().to_string(), text);
    }
}

#[test]
fn two_tasks_with_one_id() {
    assert_eq!(
        rejected(
            "[[tasks]]\nid = \"a\"\nschedule = \"* * * * *\"\n[[tasks]]\nid = \"a\"\nschedule = \"* * * * *\""
        ),
        "duplicate scheduled task id `a`"
    );
}

#[test]
fn a_schedule_with_the_wrong_number_of_fields() {
    assert_eq!(
        rejected("[[tasks]]\nid = \"a\"\nschedule = \"* * * *\""),
        "invalid schedule for task `a`: expected 5-field POSIX cron `minute hour day month \
         weekday`, got 4 field(s) \u{2014} sub-minute scheduling and 6/7-field Quartz syntax \
         are not supported"
    );
}

#[test]
fn a_schedule_the_cron_parser_rejects() {
    assert_eq!(
        rejected("[[tasks]]\nid = \"a\"\nschedule = \"99 * * * *\""),
        "invalid schedule for task `a`: 0 99 * * * * *\n  ^\nMinutes must be less than 59. ('99' \
         specified.)"
    );
}

#[test]
fn a_wasm_path_that_escapes_the_gadget() {
    assert_eq!(
        rejected_manifest(&minimal("").replace("test.wasm", "/abs.wasm")),
        "invalid `gadget.wasm`: gadget file path `/abs.wasm` must be relative (no leading `/`)"
    );
}

#[test]
fn an_icon_path_that_escapes_the_gadget() {
    assert_eq!(
        rejected_manifest(&minimal("").replace("heroicons:beaker", "../icon.webp")),
        "invalid `gadget.icon`: gadget file path `../icon.webp` escapes the gadget root"
    );
}

#[test]
fn a_migration_path_that_escapes_the_gadget() {
    assert_eq!(
        rejected("[permissions]\nsql-storage = true\n[storage.sql]\nmigrations = [\"../x.sql\"]"),
        "invalid `storage.sql.migrations` entry `../x.sql`: gadget file path `../x.sql` escapes \
         the gadget root"
    );
}

#[test]
fn sql_storage_permission_without_a_table() {
    assert_eq!(
        rejected("[permissions]\nsql-storage = true"),
        "manifest sets `permissions.sql-storage = true` but declares no `[storage.sql]` table; \
         add `[storage.sql]` with its migrations or remove the permission"
    );
}

#[test]
fn sql_table_without_the_permission() {
    assert_eq!(
        rejected("[storage.sql]\nmigrations = []"),
        "manifest declares a `[storage.sql]` table but does not set \
         `permissions.sql-storage = true`; add the permission or remove the table"
    );
}

#[test]
fn a_version_that_is_no_semantic_version() {
    let source = minimal("").replace("version = \"0.1.0\"", "version = \"latest\"");
    let error: anyhow::Error = Manifest::parse(&source).expect_err(&source).into();
    let text = "invalid `gadget.version`: `latest` is not a semantic version such as `1.2.0`: \
                unexpected character 'l' while parsing major version number";
    assert_eq!(format!("{error:#}"), text);
    assert_eq!(LoadFailure::new("test".into(), None, error).reason(), text);
}

/// The whole text names the key and the keys the table knows; the
/// Gadgets page shows the first line, which says where.
#[test]
fn an_unknown_key_in_the_permissions() {
    let extra = "[permissions]\nsql_storage = true";
    assert_eq!(
        rejected_manifest(&minimal(extra)),
        "invalid manifest: TOML parse error at line 10, column 1\n   |\n10 | sql_storage = true\n   \
         | ^^^^^^^^^^^\nunknown field `sql_storage`, expected one of `opener`, `http`, \
         `filesystem`, `command`, `website-metadata`, `settings`, `frecency`, `sql-storage`, \
         `clipboard`, `icon-cache`, `path-resolver`, `inline-view`\n"
    );
    assert_eq!(
        reason(extra),
        "invalid manifest: TOML parse error at line 10, column 1"
    );
}

/// The Gadgets page and a gadget's test (through the SDK) word a refused
/// manifest with one function, so they cannot drift apart.
#[test]
fn the_gadgets_page_reason_is_the_shared_refusal_line() {
    for extra in [
        "[[tasks]]\nid = \"a\"\nschedule = \"* * * *\"",
        "[permissions]\nsql_storage = true",
        "[[permissions.command]]\nbinary = \"\"",
        "[permissions.filesystem]\nread = []",
        "api = \"x\"",
        "[[settings-page.section]]\ntitle = \"Main\"\n[[settings-page.section.item]]\ntype = \"chart\"",
    ] {
        let error = Manifest::parse(&minimal(extra)).expect_err(extra);
        let line = torchsnap_gadget_manifest::chain::refusal_line(&error);
        assert_eq!(reason(extra), line, "{extra}");
    }
}

mod typed_manifest {
    use super::*;
    use crate::wasm::manifest::tasks::ScheduleError;
    use crate::wasm::manifest::{GadgetIdError, ManifestError, ManifestPath, validate_gadget_id};

    fn error_of(source: &str) -> ManifestError {
        Manifest::parse(source).expect_err(source)
    }

    #[test]
    fn a_schedule_problem_keeps_its_task_and_its_cause() {
        let error = error_of(&minimal("[[tasks]]\nid = \"a\"\nschedule = \"* * * *\""));

        assert!(matches!(
            &error,
            ManifestError::InvalidSchedule { id, source: ScheduleError::FieldCount { found: 4 } }
                if id == "a"
        ));
    }

    #[test]
    fn a_duplicate_task_names_the_id() {
        let error = error_of(&minimal(
            "[[tasks]]\nid = \"a\"\nschedule = \"* * * * *\"\n[[tasks]]\nid = \"a\"\nschedule = \"* * * * *\"",
        ));

        assert!(matches!(&error, ManifestError::DuplicateTaskId { id } if id == "a"));
    }

    #[test]
    fn a_path_problem_names_the_field_and_keeps_the_guard_message() {
        let error = error_of(&minimal("").replace("test.wasm", "/abs.wasm"));

        let ManifestError::InvalidPath { field, source } = &error else {
            panic!("expected a path error, found {error:?}");
        };
        assert_eq!(*field, ManifestPath::GadgetWasm);
        assert_eq!(
            source.to_string(),
            "gadget file path `/abs.wasm` must be relative (no leading `/`)"
        );
    }

    #[test]
    fn a_toml_error_is_the_source_of_a_manifest_that_does_not_parse() {
        let error = error_of("[gadget");

        assert!(matches!(&error, ManifestError::NotToml { .. }));
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn gadget_id_problems_carry_the_id() {
        assert_eq!(validate_gadget_id(""), Err(GadgetIdError::Empty));
        assert_eq!(
            validate_gadget_id("aB"),
            Err(GadgetIdError::InvalidCharacter {
                id: "aB".into(),
                character: 'B',
                suggestion: Some("ab".into()),
            })
        );
    }
}
