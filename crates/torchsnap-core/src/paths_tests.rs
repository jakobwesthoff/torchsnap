// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn platform() -> PlatformPaths {
    PlatformPaths {
        home: PathBuf::from("/home/jake"),
        xdg_config: PathBuf::from("/home/jake/.config"),
        xdg_data: PathBuf::from("/home/jake/.local/share"),
    }
}

fn gadget_paths() -> GadgetPaths {
    GadgetPaths {
        platform: Arc::new(platform()),
        gadget_data: PathBuf::from("/data/plug"),
        gadget_archive: PathBuf::from("/archive/plug"),
    }
}

// ----- PlatformPaths -----

#[test]
fn platform_recognizes_own_variables() {
    let p = platform();
    assert!(p.is_recognized("home"));
    assert!(p.is_recognized("xdg-config"));
    assert!(p.is_recognized("xdg-data"));
}

#[test]
fn platform_does_not_recognize_gadget_variables() {
    let p = platform();
    assert!(!p.is_recognized("gadget-data"));
    assert!(!p.is_recognized("gadget-archive"));
}

#[test]
fn platform_resolves_known_variables() {
    let p = platform();
    assert_eq!(p.resolve("home"), Some(Path::new("/home/jake")));
    assert_eq!(
        p.resolve("xdg-config"),
        Some(Path::new("/home/jake/.config"))
    );
    assert_eq!(
        p.resolve("xdg-data"),
        Some(Path::new("/home/jake/.local/share"))
    );
}

#[test]
fn platform_resolve_returns_none_for_unknown() {
    assert_eq!(platform().resolve("gadget-data"), None);
}

// ----- GadgetPaths -----

#[test]
fn gadget_recognizes_all_variables() {
    let g = gadget_paths();
    assert!(g.is_recognized("home"));
    assert!(g.is_recognized("xdg-config"));
    assert!(g.is_recognized("xdg-data"));
    assert!(g.is_recognized("gadget-data"));
    assert!(g.is_recognized("gadget-archive"));
}

#[test]
fn gadget_does_not_recognize_unknown() {
    assert!(!gadget_paths().is_recognized("unknown-var"));
}

#[test]
fn gadget_resolves_own_variables() {
    let g = gadget_paths();
    assert_eq!(g.resolve("gadget-data"), Some(Path::new("/data/plug")));
    assert_eq!(
        g.resolve("gadget-archive"),
        Some(Path::new("/archive/plug"))
    );
}

#[test]
fn gadget_delegates_platform_resolution() {
    let g = gadget_paths();
    assert_eq!(g.resolve("home"), Some(Path::new("/home/jake")));
    assert_eq!(
        g.resolve("xdg-config"),
        Some(Path::new("/home/jake/.config"))
    );
}

// ----- validate_variable_references (via trait) -----

#[test]
fn validate_accepts_recognized_names() {
    let g = gadget_paths();
    for name in [
        "gadget-data",
        "gadget-archive",
        "home",
        "xdg-config",
        "xdg-data",
    ] {
        let s = format!("prefix-${{{name}}}-suffix");
        g.validate_variable_references(&s)
            .unwrap_or_else(|e| panic!("`{name}` should be accepted: {e}"));
    }
}

#[test]
fn validate_accepts_no_variables() {
    gadget_paths()
        .validate_variable_references("plain string with no template")
        .expect("plain text is fine");
}

#[test]
fn validate_accepts_dollar_without_brace() {
    let g = gadget_paths();
    g.validate_variable_references("price $5 USD")
        .expect("plain text");
    g.validate_variable_references("ENV=$NAME")
        .expect("plain text");
}

#[test]
fn validate_rejects_unknown_variable() {
    let err = gadget_paths()
        .validate_variable_references("${gadget-typo}/foo")
        .unwrap_err();
    assert!(err.to_string().contains("gadget-typo"));
}

#[test]
fn validate_rejects_first_unknown_in_chain() {
    let err = gadget_paths()
        .validate_variable_references("${gadget-data}/${unknown}/${home}")
        .unwrap_err();
    assert!(err.to_string().contains("unknown"));
}

#[test]
fn platform_validate_rejects_gadget_variables() {
    let err = platform()
        .validate_variable_references("${gadget-data}/foo")
        .unwrap_err();
    assert!(err.to_string().contains("gadget-data"));
}

// ----- substitute_variables (via trait) -----

#[test]
fn substitute_replaces_single_variable() {
    let resolved = gadget_paths()
        .substitute_variables("${gadget-data}")
        .expect("should substitute");
    assert_eq!(resolved, "/data/plug");
}

#[test]
fn substitute_preserves_literal_segments() {
    let resolved = gadget_paths()
        .substitute_variables("${gadget-data}/repos/local")
        .expect("should substitute");
    assert_eq!(resolved, "/data/plug/repos/local");
}

#[test]
fn substitute_handles_multiple_variables() {
    let resolved = gadget_paths()
        .substitute_variables("PRE_${gadget-data}_MID_${home}_END")
        .expect("should substitute");
    assert_eq!(resolved, "PRE_/data/plug_MID_/home/jake_END");
}

#[test]
fn substitute_passes_through_plain_text() {
    let resolved = gadget_paths()
        .substitute_variables("plain string no templates")
        .expect("plain text");
    assert_eq!(resolved, "plain string no templates");
}

#[test]
fn substitute_passes_through_dollar_without_brace() {
    let resolved = gadget_paths()
        .substitute_variables("price $5 USD")
        .expect("plain text");
    assert_eq!(resolved, "price $5 USD");
}

#[test]
fn substitute_returns_unknown_variable_error() {
    let err = gadget_paths()
        .substitute_variables("${gadget-typo}")
        .unwrap_err();
    match err {
        ResolveError::UnknownVariable(name) => assert_eq!(name, "gadget-typo"),
        other => panic!("expected UnknownVariable, got {other:?}"),
    }
}

#[test]
fn substitute_returns_unterminated_error() {
    let err = gadget_paths()
        .substitute_variables("${gadget-data")
        .unwrap_err();
    match err {
        ResolveError::Unterminated(rest) => assert!(rest.starts_with("${gadget-data")),
        other => panic!("expected Unterminated, got {other:?}"),
    }
}

#[test]
fn substitute_handles_empty_template() {
    let resolved = gadget_paths().substitute_variables("").expect("empty");
    assert_eq!(resolved, "");
}

#[test]
fn substitute_resolves_all_gadget_variables() {
    let g = gadget_paths();
    for name in [
        "gadget-data",
        "gadget-archive",
        "home",
        "xdg-config",
        "xdg-data",
    ] {
        let template = format!("${{{name}}}");
        let resolved = g
            .substitute_variables(&template)
            .unwrap_or_else(|e| panic!("`{name}` should resolve: {e}"));
        assert!(!resolved.is_empty(), "`{name}` resolved to empty string");
    }
}

#[test]
fn platform_substitute_rejects_gadget_variables() {
    let err = platform()
        .substitute_variables("${gadget-data}")
        .unwrap_err();
    match err {
        ResolveError::UnknownVariable(name) => assert_eq!(name, "gadget-data"),
        other => panic!("expected UnknownVariable, got {other:?}"),
    }
}
