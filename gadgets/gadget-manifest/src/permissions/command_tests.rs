// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::permissions::argv_glob;
use crate::test_helpers::minimal;

// =====================================================
// Permissions: command rules
// =====================================================

#[test]
fn accept_minimal_command_rule() {
    let m = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "mdfind""#,
    ))
    .expect("should parse");
    let command = m.permissions.unwrap().command;
    assert_eq!(command.len(), 1);
    assert_eq!(command[0].binary, "mdfind");
    assert!(command[0].argv.is_empty());
}

#[test]
fn accept_command_rule_with_full_argv_vocabulary() {
    let m = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "enum", values = ["HEAD", "main"] },
                   { kind = "glob", pattern = "refs/heads/*" },
                   { kind = "regex", pattern = "[0-9a-f]{40}" },
                   { kind = "path-under", root = "${home}/repos" },
                   { kind = "any-string" },
                   { kind = "rest", constraint = { kind = "any-string" } },
               ]"#,
    ))
    .expect("should parse");
    let command = m.permissions.unwrap().command;
    assert_eq!(command[0].argv.len(), 7);
}

#[test]
fn reject_command_rule_with_empty_binary() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = """#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("empty `binary`"));
}

#[test]
fn reject_command_rule_with_nul_binary() {
    let err = Manifest::parse(&minimal(
        "[[permissions.command]]\nbinary = \"foo\\u0000bar\"\n",
    ))
    .unwrap_err();
    assert!(err.to_string().contains("NUL byte"));
}

#[test]
fn reject_relative_binary_with_separator() {
    for binary in [
        "bin/tool",
        "./run",
        "node_modules/.bin/eslint",
        "..",
        ".",
        "bin\\\\tool",
    ] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"{binary}\""
        )))
        .expect_err(binary);
        assert!(
            err.to_string()
                .contains("absolute path or a bare program name"),
            "{binary}: {err}"
        );
    }
}

#[test]
fn accept_absolute_and_bare_binaries() {
    for binary in ["/usr/bin/git", "git", "osascript", "zerotier-cli"] {
        Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"{binary}\""
        )))
        .unwrap_or_else(|e| panic!("{binary}: {e}"));
    }
}

/// An opener hands its argument to whatever application is registered
/// for it, so a rule for one grants far more than its argv shows.
#[test]
fn reject_opener_class_binaries() {
    for binary in [
        "open",
        "xdg-open",
        "start",
        "/usr/bin/open",
        "/usr/local/bin/xdg-open",
        "/opt/tools/start",
        "OPEN",
        "/usr/bin/Open",
    ] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"{binary}\""
        )))
        .expect_err(binary);
        let message = err.to_string();
        assert!(message.contains("opener"), "{binary}: {message}");
        assert!(message.contains("open-path"), "{binary}: {message}");
    }
}

#[test]
fn reject_the_openers_of_the_linux_desktops() {
    for binary in [
        "kde-open",
        "kde-open5",
        "gnome-open",
        "exo-open",
        "gtk-launch",
        "mimeopen",
        "handlr",
        "/usr/bin/kde-open5",
        "GTK-LAUNCH",
    ] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"{binary}\""
        )))
        .expect_err(binary);
        assert!(err.to_string().contains("opener"), "{binary}: {err}");
    }
}

#[test]
fn accept_binaries_that_only_contain_an_opener_name() {
    for binary in [
        "opener-tool",
        "openssl",
        "/usr/bin/openssl",
        "startx",
        "/opt/open/bin/git",
        "/Applications/start/run",
    ] {
        Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"{binary}\""
        )))
        .unwrap_or_else(|e| panic!("{binary}: {e}"));
    }
}

#[test]
fn reject_empty_rule_cwd() {
    let err = Manifest::parse(&minimal(
        "[[permissions.command]]\nbinary = \"git\"\ncwd = \"\"",
    ))
    .unwrap_err();
    assert!(
        err.to_string().contains("the working directory is empty"),
        "{err}"
    );
}

#[test]
fn reject_relative_rule_cwd() {
    for cwd in ["projects", "./projects", "home/${home}"] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"git\"\ncwd = \"{cwd}\""
        )))
        .expect_err(cwd);
        assert!(err.to_string().contains("is not absolute"), "{cwd}: {err}");
    }
}

#[test]
fn reject_rule_cwd_with_dotdot() {
    for cwd in ["${home}/projects/..", "/Users/me/../other", "${home}/../x"] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"git\"\ncwd = \"{cwd}\""
        )))
        .expect_err(cwd);
        assert!(err.to_string().contains("contains \"..\""), "{cwd}: {err}");
    }
}

#[test]
fn accept_anchored_rule_cwd() {
    for cwd in ["${home}/projects", "/Volumes/Work", "${xdg-data}/notes"] {
        Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"git\"\ncwd = \"{cwd}\""
        )))
        .unwrap_or_else(|e| panic!("{cwd}: {e}"));
    }
}

// ─── declared environment ───────────────────────────────

fn parse_env(declaration: &str) -> anyhow::Result<Manifest> {
    Ok(Manifest::parse(&minimal(&format!(
        "[[permissions.command]]\nbinary = \"git\"\n[permissions.command.env]\n{declaration}\n"
    )))?)
}

/// Every key of `keys` that the parser accepts as a declaration.
fn accepted_keys<'a>(keys: &[&'a str]) -> Vec<&'a str> {
    keys.iter()
        .copied()
        .filter(|key| parse_env(&format!("\"{key}\" = {{ kind = \"any-string\" }}")).is_ok())
        .collect()
}

#[test]
fn accept_declared_env() {
    let m = parse_env(
        r#"GIT_AUTHOR_NAME = { kind = "regex", pattern = "[A-Za-z ]{1,64}" }
               LC_ALL = { kind = "enum", values = ["C", "en_US.UTF-8"] }"#,
    )
    .expect("should parse");
    let env = &m.permissions.unwrap().command[0].env;
    assert_eq!(
        env.keys().collect::<Vec<_>>(),
        vec!["GIT_AUTHOR_NAME", "LC_ALL"]
    );
}

#[test]
fn reject_env_key_with_loader_prefix() {
    let keys = [
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "LD_AUDIT",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "ld_preload",
        "Dyld_Insert_Libraries",
    ];
    assert_eq!(accepted_keys(&keys), Vec::<&str>::new());
}

#[test]
fn reject_env_keys_that_make_a_program_load_modules() {
    let keys = [
        "GTK_MODULES",
        "GTK3_MODULES",
        "GTK_PATH",
        "GIO_EXTRA_MODULES",
        "GIO_MODULE_DIR",
        "QT_PLUGIN_PATH",
        "QT_QPA_PLATFORM_PLUGIN_PATH",
        "GST_PLUGIN_PATH",
        "GST_PLUGIN_SYSTEM_PATH",
        "GCONV_PATH",
        "OPENSSL_CONF",
        "OPENSSL_ENGINES",
        "OPENSSL_MODULES",
        "gtk_modules",
    ];
    assert_eq!(accepted_keys(&keys), Vec::<&str>::new());
}

/// The session keys are the host's to pass on, so no rule sets them.
#[test]
fn reject_the_keys_of_the_desktop_session() {
    let keys = [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
        "display",
    ];
    assert_eq!(accepted_keys(&keys), Vec::<&str>::new());
}

#[test]
fn reject_env_key_path_home_and_tmpdir() {
    let keys = ["PATH", "Path", "HOME", "home", "TMPDIR"];
    assert_eq!(accepted_keys(&keys), Vec::<&str>::new());
}

#[test]
fn reject_interpreter_and_tool_hijack_keys() {
    let keys = [
        "NODE_OPTIONS",
        "PYTHONPATH",
        "PYTHONSTARTUP",
        "PERL5LIB",
        "PERL5OPT",
        "RUBYOPT",
        "RUBYLIB",
        "BASH_ENV",
        "ENV",
        "IFS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_EXTERNAL_DIFF",
        "GIT_PAGER",
        "PAGER",
        "LESSOPEN",
        "EDITOR",
        "VISUAL",
        "BROWSER",
        "SHELL",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_KEY_0",
        "GIT_CONFIG_VALUE_12",
        "GIT_CONFIG_PARAMETERS",
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_EDITOR",
        "GIT_SEQUENCE_EDITOR",
        "GIT_PROXY_COMMAND",
        "GIT_EXEC_PATH",
        "PYTHONHOME",
        "NODE_PATH",
        "JAVA_TOOL_OPTIONS",
        "ZDOTDIR",
        "PROMPT_COMMAND",
        "npm_config_script_shell",
        "NPM_CONFIG_NODE_OPTIONS",
    ];
    assert_eq!(accepted_keys(&keys), Vec::<&str>::new());
}

#[test]
fn reject_empty_env_key() {
    let err = parse_env(r#""" = { kind = "any-string" }"#).unwrap_err();
    assert!(err.to_string().contains("has an empty name"), "{err}");
}

#[test]
fn reject_env_key_with_equals() {
    let err = parse_env(r#""A=B" = { kind = "any-string" }"#).unwrap_err();
    assert!(err.to_string().contains("contains \"=\""), "{err}");
}

#[test]
fn reject_env_key_with_nul() {
    let err = parse_env("\"A\\u0000B\" = { kind = \"any-string\" }").unwrap_err();
    assert!(err.to_string().contains("NUL"), "{err}");
}

#[test]
fn reject_rest_env_constraint() {
    let err =
        parse_env(r#"FOO = { kind = "rest", constraint = { kind = "any-string" } }"#).unwrap_err();
    assert!(
        err.to_string().contains("rest is not a value constraint"),
        "{err}"
    );
}

#[test]
fn reject_env_constraint_with_bad_regex() {
    let err = parse_env(r#"FOO = { kind = "regex", pattern = "[unclosed" }"#).unwrap_err();
    assert!(err.to_string().contains("does not compile"), "{err}");
}

#[test]
fn reject_relative_literal_env_path() {
    for declaration in [
        r#"FOO = { kind = "literal", value = "conf/app.toml" }"#,
        r#"FOO = { kind = "enum", values = ["/etc/app.toml", "conf/app.toml"] }"#,
        r#"FOO = { kind = "literal", value = "/etc/a.toml:conf/b.toml" }"#,
        r#"FOO = { kind = "literal", value = "--config=conf/app.toml" }"#,
        r#"FOO = { kind = "literal", value = "file://conf/app.toml" }"#,
    ] {
        let err = parse_env(declaration).expect_err(declaration);
        assert!(
            err.to_string().contains("relative path"),
            "{declaration}: {err}"
        );
    }
}

/// A space belongs to the path it stands in, as in the folders of macOS.
#[test]
fn a_fixed_env_path_with_a_space_is_absolute() {
    for value in [
        "/Library/Application Support/X/y.conf",
        "--config=/Library/Application Support/X/y.conf",
        "${home}/Library/Application Support/X/y.conf",
    ] {
        let declaration = format!("FOO = {{ kind = \"literal\", value = \"{value}\" }}");
        if let Err(error) = parse_env(&declaration) {
            panic!("{value}: {error}");
        }
    }
}

#[test]
fn a_relative_path_before_an_absolute_one_is_still_refused() {
    let err = parse_env(r#"FOO = { kind = "literal", value = "conf/a.toml /etc/b.toml" }"#)
        .expect_err("the first path is relative");
    assert!(err.to_string().contains("relative path"), "{err}");
}

#[test]
fn reject_env_path_under_with_a_relative_root() {
    let err = parse_env(r#"FOO = { kind = "path-under", root = "projects" }"#).unwrap_err();
    assert!(err.to_string().contains("not absolute"), "{err}");
}

#[test]
fn accept_absolute_literal_env_paths_and_plain_values() {
    parse_env(
        r#"A = { kind = "literal", value = "/etc/app.toml" }
               B = { kind = "literal", value = "${home}/app.toml" }
               C = { kind = "literal", value = "https://proxy.example.com:8080/" }
               E = { kind = "literal", value = "file:///etc/app.toml" }
               D = { kind = "enum", values = ["C", "en_US.UTF-8"] }"#,
    )
    .expect("should parse");
}

// ─── nothing in the gadget's writable areas ─────────────

fn parse_rule(body: &str) -> anyhow::Result<Manifest> {
    Ok(Manifest::parse(&minimal(&format!(
        "[[permissions.command]]\nbinary = \"git\"\n{body}\n"
    )))?)
}

/// Every rule body of `bodies` that the parser accepts.
fn accepted_rules<'a>(bodies: &[&'a str]) -> Vec<&'a str> {
    bodies
        .iter()
        .copied()
        .filter(|body| parse_rule(body).is_ok())
        .collect()
}

#[test]
fn reject_rule_cwd_in_gadget_data_or_package() {
    let bodies = [
        r#"cwd = "${gadget-data}""#,
        r#"cwd = "${gadget-data}/repos""#,
        r#"cwd = "${gadget-archive}""#,
        r#"cwd = "${gadget-archive}/scripts""#,
    ];
    assert_eq!(accepted_rules(&bodies), Vec::<&str>::new());
}

#[test]
fn reject_path_under_root_in_gadget_data() {
    let bodies = [
        r#"argv = [{ kind = "path-under", root = "${gadget-data}" }]"#,
        r#"argv = [{ kind = "rest", constraint = { kind = "path-under", root = "${gadget-data}/x" } }]"#,
        "[permissions.command.env]\nGIT_DIR = { kind = \"path-under\", root = \"${gadget-data}\" }",
        "[permissions.command.env]\nGIT_DIR = { kind = \"path-under\", root = \"${gadget-archive}\" }",
    ];
    assert_eq!(accepted_rules(&bodies), Vec::<&str>::new());
}

#[test]
fn reject_argv_path_under_root_that_is_relative_or_has_dotdot() {
    let bodies = [
        r#"argv = [{ kind = "path-under", root = "repos" }]"#,
        r#"argv = [{ kind = "path-under", root = "${home}/repos/.." }]"#,
        r#"argv = [{ kind = "rest", constraint = { kind = "path-under", root = "/a/../b" } }]"#,
    ];
    assert_eq!(accepted_rules(&bodies), Vec::<&str>::new());
}

#[test]
fn reject_literal_values_in_gadget_data() {
    let bodies = [
        r#"argv = [{ kind = "literal", value = "${gadget-data}/Makefile" }]"#,
        r#"argv = [{ kind = "literal", value = "--file=${gadget-data}/x" }]"#,
        r#"argv = [{ kind = "enum", values = ["-C", "${gadget-data}"] }]"#,
        r#"argv = [{ kind = "rest", constraint = { kind = "literal", value = "${gadget-data}" } }]"#,
        "[permissions.command.env]\nGIT_CONFIG_GLOBAL = { kind = \"literal\", value = \"${gadget-data}/gitconfig\" }",
        "[permissions.command.env]\nGIT_CONFIG_GLOBAL = { kind = \"literal\", value = \"${gadget-archive}/gitconfig\" }",
        "[permissions.command.env]\nX = { kind = \"enum\", values = [\"a\", \"/etc:${gadget-data}\"] }",
    ];
    assert_eq!(accepted_rules(&bodies), Vec::<&str>::new());
}

#[test]
fn reject_literal_values_with_a_dotdot_path() {
    let bodies = [
        r#"argv = [{ kind = "literal", value = "/etc/../Users/x" }]"#,
        r#"argv = [{ kind = "literal", value = "--file=${home}/a/../b" }]"#,
        "[permissions.command.env]\nX = { kind = \"literal\", value = \"/usr/share/../lib\" }",
    ];
    assert_eq!(accepted_rules(&bodies), Vec::<&str>::new());
}

/// The package may hold scripts a granted interpreter runs, and the
/// review shows such an argument as it is written.
#[test]
fn accept_argv_values_in_the_gadget_package() {
    let bodies = [
        r#"argv = [{ kind = "literal", value = "${gadget-archive}/scripts/run.py" }]"#,
        r#"argv = [{ kind = "path-under", root = "${gadget-archive}" }]"#,
    ];
    assert_eq!(accepted_rules(&bodies), bodies.to_vec());
}

/// Anchored as text alone, `log)|(?:x` would become `^(?:log)|(?:x)$` and
/// accept every argument that starts with `log` or ends in `x`.
#[test]
fn reject_a_regex_that_closes_the_group_of_its_anchors() {
    let error = Manifest::parse(&minimal(
        r#"
        [[permissions.command]]
        binary = "git"
        argv = [{ kind = "regex", pattern = "log)|(?:x" }]
        "#,
    ))
    .expect_err("the pattern does not compile alone");
    assert!(error.to_string().contains("does not compile"), "{error}");
}

#[test]
fn reject_command_rule_with_bad_regex() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "grep"
               argv = [{ kind = "regex", pattern = "[unclosed" }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("does not compile"));
}

#[test]
fn reject_command_rule_with_empty_enum() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = [] }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("empty `values`"));
}

#[test]
fn reject_command_rule_with_empty_glob() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "glob", pattern = "" }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("empty `pattern`"));
}

#[test]
fn reject_command_rule_with_bad_glob() {
    for argv in [
        r#"[{ kind = "glob", pattern = "[unclosed" }]"#,
        r#"[{ kind = "rest", constraint = { kind = "glob", pattern = "{a,b" } }]"#,
    ] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"git\"\nargv = {argv}"
        )))
        .expect_err(argv);
        let message = err.to_string();
        assert!(message.contains("rule 0 argv[0]"), "{argv}: {message}");
        assert!(message.contains("does not compile"), "{argv}: {message}");
    }
}

#[test]
fn accept_command_rule_with_valid_glob() {
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "glob", pattern = "refs/heads/*" }]"#,
    ))
    .expect("should parse");
}

#[test]
fn reject_command_rule_with_zero_ceiling() {
    for field in ["timeout-ms-max", "max-output-bytes", "max-stdin-bytes"] {
        let err = Manifest::parse(&minimal(&format!(
            "[[permissions.command]]\nbinary = \"git\"\n{field} = 0"
        )))
        .expect_err(field);
        let message = err.to_string();
        assert!(message.contains("rule 0"), "{field}: {message}");
        assert!(
            message.contains(&format!("`{field}` is 0")),
            "{field}: {message}"
        );
    }
}

#[test]
fn accept_command_rule_with_minimal_ceilings() {
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               timeout-ms-max = 1
               max-output-bytes = 1
               max-stdin-bytes = 1"#,
    ))
    .expect("should parse");
}

#[test]
fn reject_command_rule_with_empty_path_under_root() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "path-under", root = "" }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("empty `root`"));
}

#[test]
fn reject_command_rule_with_unknown_variable() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "${gadget-typo}" }]"#,
    ))
    .unwrap_err();
    assert!(
        crate::chain::Chain(&err)
            .to_string()
            .contains("unknown variable")
    );
}

#[test]
fn reject_command_rule_with_argv_after_rest() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "rest", constraint = { kind = "any-string" } },
                   { kind = "literal", value = "trailing" },
               ]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("after a `rest` constraint"));
}

#[test]
fn reject_command_rule_with_nested_rest() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "rest", constraint = { kind = "rest", constraint = { kind = "any-string" } } },
               ]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("nested inside another `rest`"));
}

/// `${gadget-data}` is rejected in values; see
/// `reject_literal_values_in_gadget_data`.
#[test]
fn accept_recognized_variables_in_literal() {
    for var in &["gadget-archive", "home", "xdg-config", "xdg-data"] {
        let toml_text = format!(
            r#"[[permissions.command]]
                   binary = "echo"
                   argv = [{{ kind = "literal", value = "${{{var}}}/foo" }}]"#
        );
        Manifest::parse(&minimal(&toml_text))
            .unwrap_or_else(|e| panic!("variable `{var}` should be accepted: {e}"));
    }
}

#[test]
fn accept_multiple_command_rules() {
    let m = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "mdfind"

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "rev-parse" }]"#,
    ))
    .expect("should parse");
    let command = m.permissions.unwrap().command;
    assert_eq!(command.len(), 2);
    assert_eq!(command[0].binary, "mdfind");
    assert_eq!(command[1].binary, "git");
}

#[test]
fn manifest_without_command_section_has_empty_command_vec() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.http]
               origins = ["*"]"#,
    ))
    .expect("should parse");
    assert!(m.permissions.unwrap().command.is_empty());
}

// =====================================================
// Permissions: command rule overlap
// =====================================================

#[test]
fn accept_rules_with_different_binaries() {
    // Even though argv shapes are identical, distinct
    // binaries means the rules cannot match the same call.
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "mdfind"

               [[permissions.command]]
               binary = "git""#,
    ))
    .expect("different binaries do not overlap");
}

#[test]
fn accept_rules_distinguished_by_literal_position() {
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "rev-parse" }]"#,
    ))
    .expect("different first-position literals do not overlap");
}

#[test]
fn reject_identical_rules() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("potentially-overlapping"));
}

#[test]
fn reject_literal_subsumed_by_enum() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = ["log", "show"] }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("potentially-overlapping"));
}

#[test]
fn reject_enums_with_intersection() {
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = ["log", "show"] }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = ["show", "diff"] }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("potentially-overlapping"));
}

#[test]
fn accept_enums_without_intersection() {
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = ["log", "show"] }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "enum", values = ["push", "pull"] }]"#,
    ))
    .expect("disjoint enums do not overlap");
}

#[test]
fn accept_rules_of_different_length_without_rest() {
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]

               [[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "literal", value = "HEAD" },
               ]"#,
    ))
    .expect("different fixed lengths cannot match the same argv");
}

#[test]
fn reject_pattern_constraint_against_literal_at_same_length() {
    // `glob` / `regex` / `path-under` are conservatively
    // treated as overlapping with anything at the same
    // position — authors must differentiate elsewhere.
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "regex", pattern = "[a-z]+" }]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("potentially-overlapping"));
}

#[test]
fn reject_rest_swallowing_fixed_rule() {
    // Rule 1 accepts ["log", X*]; rule 2 accepts ["log", "HEAD"].
    // Rule 1's rest-of-any-string trivially overlaps rule 2.
    let err = Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "rest", constraint = { kind = "any-string" } },
               ]

               [[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "literal", value = "HEAD" },
               ]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("potentially-overlapping"));
}

#[test]
fn accept_rest_with_disjoint_prefix() {
    // Rule 1's prefix is `log`; rule 2 starts with `show`.
    // The prefixes don't overlap, so no argv tuple matches both.
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "rest", constraint = { kind = "any-string" } },
               ]

               [[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "show" },
                   { kind = "rest", constraint = { kind = "any-string" } },
               ]"#,
    ))
    .expect("disjoint prefixes do not overlap even with rest on both");
}

#[test]
fn accept_fixed_rule_shorter_than_rest_prefix() {
    // Rule 1 needs 2 fixed args + rest; rule 2 has only 1 fixed arg.
    // Rule 2's call cannot satisfy rule 1's required-prefix length,
    // so they do not overlap.
    Manifest::parse(&minimal(
        r#"[[permissions.command]]
               binary = "git"
               argv = [
                   { kind = "literal", value = "log" },
                   { kind = "literal", value = "HEAD" },
                   { kind = "rest", constraint = { kind = "any-string" } },
               ]

               [[permissions.command]]
               binary = "git"
               argv = [{ kind = "literal", value = "log" }]"#,
    ))
    .expect("fixed rule shorter than rest-rule prefix does not overlap");
}

#[test]
fn the_argv_glob_keeps_a_star_within_one_segment() {
    let glob = argv_glob("refs/heads/*")
        .expect("compiles")
        .compile_matcher();

    assert!(glob.is_match("refs/heads/main"));
    assert!(!glob.is_match("refs/heads/a/b"));
}
