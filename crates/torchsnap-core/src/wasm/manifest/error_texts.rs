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
    let error = Manifest::parse(&minimal(extra)).expect_err(extra);
    format!("{error:#}")
}

/// The text the Gadgets page shows for the same manifest.
fn reason(extra: &str) -> String {
    let error = Manifest::parse(&minimal(extra)).expect_err(extra);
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
    use crate::wasm::manifest::{ConstraintSite, PermissionError, ValueSpot};

    fn error_of(extra: &str) -> anyhow::Error {
        Manifest::parse(&minimal(extra)).expect_err(extra)
    }

    #[test]
    fn a_pattern_that_does_not_compile_holds_the_foreign_error_as_its_source() {
        let error = error_of(&argv("{ kind = \"glob\", pattern = \"[\" }"));

        let located = find_source::<PermissionError>(&*error).expect("a permission error");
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
            find_source::<PermissionError>(&*error),
            Some(PermissionError::OriginNotAUrl { origin, .. }) if origin == "not a url"
        ));
        assert!(find_source::<url::ParseError>(&*error).is_some());
    }

    #[test]
    fn an_unknown_variable_names_its_site_and_keeps_the_variable_error() {
        let error = error_of(&cwd("${nope}/x"));

        assert!(matches!(
            find_source::<PermissionError>(&*error),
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
            find_source::<PermissionError>(&*error),
            Some(PermissionError::EnvKeyRejected { rule: 0, key }) if key == "PATH"
        ));
    }

    #[test]
    fn a_problem_without_a_foreign_cause_has_no_source() {
        let error = error_of(&fs(""));

        let located = find_source::<PermissionError>(&*error).expect("a permission error");
        assert!(matches!(located, PermissionError::EmptyReadList));
        assert!(std::error::Error::source(located).is_none());
    }
}
