// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use globset::Glob;
use std::fs;
use tempfile::TempDir;

use std::sync::Arc;
use torchsnap_base::paths::{GadgetPaths, PlatformPaths};

fn ctx_with(gadget_archive: PathBuf, gadget_data: PathBuf) -> GadgetPaths {
    GadgetPaths {
        platform: Arc::new(PlatformPaths {
            home: PathBuf::from("/tmp"),
            xdg_config: PathBuf::from("/tmp"),
            xdg_data: PathBuf::from("/tmp"),
        }),
        gadget_data,
        gadget_archive,
    }
}

fn default_ctx() -> GadgetPaths {
    GadgetPaths {
        platform: Arc::new(PlatformPaths {
            home: PathBuf::from("/tmp/home"),
            xdg_config: PathBuf::from("/tmp/config"),
            xdg_data: PathBuf::from("/tmp/data"),
        }),
        gadget_data: PathBuf::from("/tmp/plug-data"),
        gadget_archive: PathBuf::from("/tmp/plug-archive"),
    }
}

fn rule(binary: &str, argv: Vec<ArgvConstraint>) -> CommandPermissionDef {
    CommandPermissionDef {
        binary: binary.to_string(),
        argv,
        cwd: None,
        timeout_ms_max: None,
        max_output_bytes: None,
        max_stdin_bytes: None,
        env: Default::default(),
    }
}

fn args(strs: &[&str]) -> Vec<String> {
    strs.iter().map(|s| s.to_string()).collect()
}

// ----- Compile -----

#[test]
fn compile_substitutes_variables_in_literal() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Literal {
            value: "${gadget-archive}/repos".to_string(),
        }],
    );
    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");
    match &compiled.argv[0] {
        CompiledArgvConstraint::Literal(v) => {
            assert_eq!(v, "/tmp/plug-archive/repos");
        }
        other => panic!("expected Literal, got {other:?}"),
    }
}

#[test]
fn compile_substitutes_variables_in_path_under() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::PathUnder {
            root: "${gadget-data}/repos".to_string(),
        }],
    );
    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");
    match &compiled.argv[0] {
        CompiledArgvConstraint::PathUnder(root) => {
            assert_eq!(root, &PathBuf::from("/tmp/plug-data/repos"));
        }
        other => panic!("expected PathUnder, got {other:?}"),
    }
}

#[test]
fn compile_resolves_rule_cwd_variables() {
    let mut raw = rule("git", vec![]);
    raw.cwd = Some("${home}/projects".to_string());

    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");

    assert_eq!(compiled.cwd, Some(PathBuf::from("/tmp/home/projects")));
}

#[test]
fn compile_carries_the_rules_ceilings() {
    let mut raw = rule("git", vec![]);
    raw.timeout_ms_max = Some(5_000);
    raw.max_output_bytes = Some(1_024);
    raw.max_stdin_bytes = Some(64);

    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");

    assert_eq!(
        compiled.bounds,
        RuleBounds {
            timeout_ms_max: Some(5_000),
            max_output_bytes: Some(1_024),
            max_stdin_bytes: Some(64),
        }
    );
}

#[test]
fn compile_keeps_an_absent_rule_cwd_absent() {
    let compiled = compile_rule(&rule("git", vec![]), 0, &default_ctx()).expect("compile");
    assert_eq!(compiled.cwd, None);
}

#[test]
fn compile_reports_an_unknown_variable_in_rule_cwd() {
    let mut raw = rule("git", vec![]);
    raw.cwd = Some("${nope}/projects".to_string());

    let err = compile_rule(&raw, 3, &default_ctx()).unwrap_err();

    assert!(err.to_string().contains("rule 3 cwd"), "{err}");
}

#[test]
fn compile_compiles_declared_env_in_key_order() {
    let mut raw = rule("git", vec![]);
    raw.env.insert(
        "LC_ALL".to_string(),
        ArgvConstraint::Literal {
            value: "C".to_string(),
        },
    );
    raw.env
        .insert("GIT_AUTHOR_NAME".to_string(), ArgvConstraint::AnyString);

    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");

    let keys: Vec<&str> = compiled.env.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, vec!["GIT_AUTHOR_NAME", "LC_ALL"]);
    assert!(value_matches(&compiled.env[1].1, "C"));
    assert!(!value_matches(&compiled.env[1].1, "POSIX"));
}

/// Each kind that resolves variables or compiles a pattern names the
/// position of a failure, for argv and env alike.
#[test]
fn compile_errors_name_the_failing_position() {
    let unknown = || "${nope}".to_string();
    let cases = [
        (
            ArgvConstraint::Literal { value: unknown() },
            "argv[0].value",
        ),
        (
            ArgvConstraint::Enum {
                values: vec![unknown()],
            },
            "argv[0].values",
        ),
        (
            ArgvConstraint::PathUnder { root: unknown() },
            "argv[0].root",
        ),
        (
            ArgvConstraint::Glob {
                pattern: "{a,b".to_string(),
            },
            "argv[0] glob",
        ),
        (
            ArgvConstraint::Regex {
                pattern: "[unclosed".to_string(),
            },
            "argv[0] regex",
        ),
    ];
    for (constraint, position) in cases {
        let err = compile_rule(&rule("git", vec![constraint]), 1, &default_ctx()).unwrap_err();
        assert!(
            err.to_string().contains(&format!("rule 1 {position}")),
            "{position}: {err}"
        );
    }
}

#[test]
fn compile_names_the_env_key_of_a_bad_pattern() {
    let mut raw = rule("git", vec![]);
    raw.env.insert(
        "FOO".to_string(),
        ArgvConstraint::Regex {
            pattern: "[unclosed".to_string(),
        },
    );

    let err = compile_rule(&raw, 2, &default_ctx()).unwrap_err();

    assert!(err.to_string().contains("rule 2 env `FOO` regex"), "{err}");
}

#[test]
fn compile_anchors_regex() {
    let raw = rule(
        "grep",
        vec![ArgvConstraint::Regex {
            pattern: "[a-z]+".to_string(),
        }],
    );
    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");
    match &compiled.argv[0] {
        CompiledArgvConstraint::Regex(re) => {
            assert!(re.is_match("hello"));
            // Anchored — cannot match a substring with non-letters.
            assert!(!re.is_match("hello123"));
        }
        other => panic!("expected Regex, got {other:?}"),
    }
}

#[test]
fn compile_compiles_glob() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Glob {
            pattern: "refs/heads/*".to_string(),
        }],
    );
    let compiled = compile_rule(&raw, 0, &default_ctx()).expect("compile");
    match &compiled.argv[0] {
        CompiledArgvConstraint::Glob(matcher) => {
            assert!(matcher.is_match("refs/heads/main"));
            assert!(!matcher.is_match("refs/tags/v1"));
        }
        other => panic!("expected Glob, got {other:?}"),
    }
}

// ----- Match: exact / no-rest cases -----

#[test]
fn matches_finds_literal_rule() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Literal {
            value: "rev-parse".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "git", &args(&["rev-parse"])).expect("should match");
    assert!(matches(&compiled, "git", &args(&["log"])).is_err());
    assert!(matches(&compiled, "other", &args(&["rev-parse"])).is_err());
}

#[test]
fn matches_rejects_wrong_argv_length_without_rest() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Literal {
            value: "log".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    // Too many args without rest — mismatch.
    assert!(matches(&compiled, "git", &args(&["log", "HEAD"])).is_err());
    // Too few args — mismatch.
    assert!(matches(&compiled, "git", &args(&[])).is_err());
}

#[test]
fn matches_enum() {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Enum {
            values: vec!["log".to_string(), "show".to_string()],
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "git", &args(&["log"])).expect("log accepted");
    matches(&compiled, "git", &args(&["show"])).expect("show accepted");
    assert!(matches(&compiled, "git", &args(&["push"])).is_err());
}

#[test]
fn matches_glob_and_regex() {
    let raw = rule(
        "git",
        vec![
            ArgvConstraint::Glob {
                pattern: "refs/heads/*".to_string(),
            },
            ArgvConstraint::Regex {
                pattern: "[0-9a-f]{7,40}".to_string(),
            },
        ],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "git", &args(&["refs/heads/main", "deadbeef"]))
        .expect("both positions match");
    assert!(matches(&compiled, "git", &args(&["refs/tags/v1", "deadbeef"])).is_err());
    assert!(matches(&compiled, "git", &args(&["refs/heads/main", "ghijklm"])).is_err());
}

#[test]
fn matches_any_string() {
    let raw = rule("echo", vec![ArgvConstraint::AnyString]);
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "echo", &args(&["literally anything"])).expect("any-string accepts all");
    matches(&compiled, "echo", &args(&[""])).expect("empty string is a string");
}

// ----- Match: Rest -----

#[test]
fn matches_rest_accepts_zero_extra_args() {
    let raw = rule(
        "git",
        vec![
            ArgvConstraint::Literal {
                value: "log".to_string(),
            },
            ArgvConstraint::Rest {
                constraint: Box::new(ArgvConstraint::AnyString),
            },
        ],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "git", &args(&["log"])).expect("rest may be empty");
    matches(&compiled, "git", &args(&["log", "HEAD"])).expect("rest of length 1");
    matches(
        &compiled,
        "git",
        &args(&["log", "HEAD", "main", "feature/x"]),
    )
    .expect("rest of length 3");
}

#[test]
fn matches_rest_rejects_when_inner_constraint_fails() {
    let raw = rule(
        "git",
        vec![
            ArgvConstraint::Literal {
                value: "log".to_string(),
            },
            ArgvConstraint::Rest {
                constraint: Box::new(ArgvConstraint::Enum {
                    values: vec!["HEAD".to_string(), "main".to_string()],
                }),
            },
        ],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    matches(&compiled, "git", &args(&["log", "HEAD", "main"]))
        .expect("all rest values are in enum");
    assert!(
        matches(&compiled, "git", &args(&["log", "HEAD", "feature/x"])).is_err(),
        "trailing value not in enum should fail"
    );
}

#[test]
fn matches_rest_rejects_when_prefix_too_short() {
    let raw = rule(
        "git",
        vec![
            ArgvConstraint::Literal {
                value: "log".to_string(),
            },
            ArgvConstraint::Literal {
                value: "HEAD".to_string(),
            },
            ArgvConstraint::Rest {
                constraint: Box::new(ArgvConstraint::AnyString),
            },
        ],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];

    // The rule requires a 2-element prefix before rest.
    // A call with only one arg cannot match.
    assert!(matches(&compiled, "git", &args(&["log"])).is_err());
}

// ----- Match: PathUnder -----

#[test]
fn matches_path_under_accepts_path_inside_root() {
    let root_dir = TempDir::new().unwrap();
    let inside = root_dir.path().join("subdir");
    fs::create_dir(&inside).unwrap();

    let ctx = ctx_with(PathBuf::from("/tmp/unused"), root_dir.path().to_path_buf());

    let raw = rule(
        "ls",
        vec![ArgvConstraint::PathUnder {
            root: "${gadget-data}".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &ctx).unwrap()];

    matches(&compiled, "ls", &args(&[inside.to_str().unwrap()]))
        .expect("path inside root should match");
}

#[test]
fn matches_path_under_rejects_path_outside_root() {
    let root_dir = TempDir::new().unwrap();
    let outside_dir = TempDir::new().unwrap();

    let ctx = ctx_with(PathBuf::from("/tmp/unused"), root_dir.path().to_path_buf());

    let raw = rule(
        "ls",
        vec![ArgvConstraint::PathUnder {
            root: "${gadget-data}".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &ctx).unwrap()];

    assert!(
        matches(
            &compiled,
            "ls",
            &args(&[outside_dir.path().to_str().unwrap()])
        )
        .is_err(),
        "path outside root should not match"
    );
}

#[test]
fn matches_path_under_rejects_relative_path() {
    let root_dir = TempDir::new().unwrap();
    let ctx = ctx_with(PathBuf::from("/tmp/unused"), root_dir.path().to_path_buf());

    let raw = rule(
        "ls",
        vec![ArgvConstraint::PathUnder {
            root: "${gadget-data}".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &ctx).unwrap()];

    assert!(
        matches(&compiled, "ls", &args(&["relative/subpath"])).is_err(),
        "relative paths are not absolute, must mismatch"
    );
}

#[cfg(unix)]
#[test]
fn matches_path_under_rejects_path_through_dangling_symlink() {
    let root_dir = TempDir::new().unwrap();
    let outside_dir = TempDir::new().unwrap();
    let link = root_dir.path().join("trapdoor");
    std::os::unix::fs::symlink(outside_dir.path().join("not-yet-there"), &link).unwrap();

    let ctx = ctx_with(PathBuf::from("/tmp/unused"), root_dir.path().to_path_buf());

    let raw = rule(
        "touch",
        vec![ArgvConstraint::PathUnder {
            root: "${gadget-data}".to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &ctx).unwrap()];

    assert!(
        matches(&compiled, "touch", &args(&[link.to_str().unwrap()])).is_err(),
        "a dangling symlink must not match path-under"
    );
}

// ----- Multi-rule -----

#[test]
fn matches_finds_correct_rule_among_many() {
    let r1 = compile_rule(
        &rule(
            "git",
            vec![ArgvConstraint::Literal {
                value: "log".to_string(),
            }],
        ),
        0,
        &default_ctx(),
    )
    .unwrap();
    let r2 = compile_rule(
        &rule(
            "git",
            vec![ArgvConstraint::Literal {
                value: "rev-parse".to_string(),
            }],
        ),
        1,
        &default_ctx(),
    )
    .unwrap();
    let r3 = compile_rule(
        &rule("mdfind", vec![ArgvConstraint::AnyString]),
        2,
        &default_ctx(),
    )
    .unwrap();
    let rules = vec![r1, r2, r3];

    let m = matches(&rules, "git", &args(&["rev-parse"])).expect("matches r2");
    assert_eq!(m.binary, "git");
    let m = matches(&rules, "mdfind", &args(&["query"])).expect("matches r3");
    assert_eq!(m.binary, "mdfind");
    assert!(matches(&rules, "git", &args(&["push"])).is_err());
}

#[test]
fn a_compile_error_keeps_its_cause_out_of_its_own_message() {
    // Built from a `String` so clippy's `invalid_regex` lint, which reads
    // literals only, does not reject the deliberately broken pattern.
    let unclosed = String::from("(");
    let regex_error = Regex::new(&unclosed).expect_err("an unclosed group");
    let error = CompileError::Regex {
        rule_index: 2,
        position: "argv[1]".into(),
        pattern: "(".into(),
        source: regex_error.clone(),
    };

    assert_eq!(
        error.to_string(),
        "rule 2 argv[1] regex `(` failed to compile"
    );
    assert_eq!(
        torchsnap_base::error::Chain(&error).to_string(),
        format!("rule 2 argv[1] regex `(` failed to compile: {regex_error}")
    );
}

#[test]
fn a_glob_compile_error_keeps_its_cause_out_of_its_own_message() {
    let glob_error = Glob::new("[").expect_err("an unclosed class");
    let error = CompileError::Glob {
        rule_index: 0,
        position: "env `X`".into(),
        pattern: "[".into(),
        source: glob_error.clone(),
    };

    assert_eq!(
        error.to_string(),
        "rule 0 env `X` glob `[` failed to compile"
    );
    assert_eq!(
        torchsnap_base::error::Chain(&error).to_string(),
        format!("rule 0 env `X` glob `[` failed to compile: {glob_error}")
    );
}

#[test]
fn an_unknown_variable_in_a_rule_keeps_the_resolve_error_as_its_source() {
    let error = CompileError::Resolve {
        rule_index: 1,
        field: "cwd".into(),
        source: ResolveError::UnknownVariable("nope".into()),
    };

    assert_eq!(error.to_string(), "rule 1 cwd");
    assert_eq!(
        torchsnap_base::error::Chain(&error).to_string(),
        "rule 1 cwd: unknown variable `${nope}`"
    );
}

fn glob_rule_accepts(pattern: &str, arg: &str) -> bool {
    let raw = rule(
        "git",
        vec![ArgvConstraint::Glob {
            pattern: pattern.to_string(),
        }],
    );
    let compiled = vec![compile_rule(&raw, 0, &default_ctx()).unwrap()];
    matches(&compiled, "git", &args(&[arg])).is_ok()
}

#[test]
fn a_star_in_a_glob_stays_within_one_path_segment() {
    assert!(glob_rule_accepts("refs/heads/*", "refs/heads/main"));
    assert!(!glob_rule_accepts("refs/heads/*", "refs/heads/a/b"));
    assert!(!glob_rule_accepts("refs/heads/*", "refs/heads/a/../../etc"));
    assert!(!glob_rule_accepts("*", "a/b"));
}

#[test]
fn a_question_mark_in_a_glob_does_not_match_a_separator() {
    assert!(glob_rule_accepts("a?b", "axb"));
    assert!(!glob_rule_accepts("a?b", "a/b"));
}

#[test]
fn a_double_star_in_a_glob_crosses_path_segments() {
    assert!(glob_rule_accepts("refs/**", "refs/heads/a/b"));
}
