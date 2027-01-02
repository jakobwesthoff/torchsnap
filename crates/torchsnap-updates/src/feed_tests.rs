// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::release_file::LinuxPackage;
use crate::target::Architecture;
use crate::testkit::REAL_FEED_0_16_0;

const MACOS_15: MacosVersion = (15, 0, 0);
const MAC_AARCH64: UpdateTarget = UpdateTarget::Mac {
    arch: Architecture::Aarch64,
};
const LINUX_X86_64: UpdateTarget = UpdateTarget::Linux {
    arch: Architecture::X86_64,
    package: LinuxPackage::Tarball,
};

fn feed(json: serde_json::Value) -> Result<Feed, FeedError> {
    parse(json.to_string().as_bytes())
}

fn static_feed(version: &str, keys: &[&str]) -> serde_json::Value {
    let platforms: serde_json::Map<String, serde_json::Value> = keys
        .iter()
        .map(|key| {
            (
                key.to_string(),
                serde_json::json!({
                    "url": format!("https://example.org/{key}/Torchsnap.app.tar.gz"),
                    "signature": format!("sig-{key}"),
                }),
            )
        })
        .collect();
    serde_json::json!({ "version": version, "platforms": platforms })
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

// =========================================================
// Parsing
// =========================================================

#[test]
fn parses_the_real_0_16_0_feed() {
    let feed = parse(REAL_FEED_0_16_0.as_bytes()).unwrap();
    assert_eq!(feed.version, v("0.16.0"));
    assert_eq!(feed.pub_date.as_deref(), Some("2026-11-06T13:59:33Z"));
    assert_eq!(feed.min_macos, None);
    assert!(feed.notes.is_some());
    let Decision::Available(target) = feed.decide(&v("0.15.0"), MACOS_15, MAC_AARCH64).unwrap()
    else {
        panic!("0.16.0 is an update for 0.15.0");
    };
    assert_eq!(
        target.url.as_str(),
        "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.16.0/Torchsnap.app.tar.gz"
    );
    assert!(
        feed.raw["releases"].is_array(),
        "releases stay for the notes"
    );
}

#[test]
fn trims_a_leading_v_from_the_version() {
    let feed = feed(static_feed("v0.17.0", &["darwin-aarch64"])).unwrap();
    assert_eq!(feed.version, v("0.17.0"));
}

#[test]
fn accepts_name_as_the_version_field() {
    let feed = feed(serde_json::json!({
        "name": "0.17.0",
        "url": "https://example.org/a.tar.gz",
        "signature": "sig",
    }))
    .unwrap();
    assert_eq!(feed.version, v("0.17.0"));
}

#[test]
fn rejects_a_feed_without_a_version() {
    assert!(feed(serde_json::json!({ "platforms": {} })).is_err());
}

#[test]
fn rejects_a_version_that_is_not_semver() {
    assert!(feed(static_feed("0.17", &["darwin-aarch64"])).is_err());
}

#[test]
fn rejects_a_pub_date_that_is_not_rfc3339() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    for date in [
        "6 November 2026",
        "",
        "2026-11-06",
        "2026-11-06T13:59:33",
        "2026-02-30T00:00:00Z",
        "2026-11-06T13:59:33Z and more",
    ] {
        json["pub_date"] = date.into();
        assert!(feed(json.clone()).is_err(), "{date:?}");
    }
}

#[test]
fn a_pub_date_in_any_form_of_rfc3339_is_kept_as_written() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    for date in [
        "2026-11-06T13:59:33Z",
        "2026-11-06T13:59:33.123Z",
        "2026-11-06T13:59:33.123456789Z",
        "2026-11-06T13:59:33+00:00",
        "2026-11-06T14:59:33+01:00",
        "2026-11-06T08:29:33-05:30",
    ] {
        json["pub_date"] = date.into();
        let feed = feed(json.clone()).expect("the feed parses");
        assert_eq!(feed.pub_date.as_deref(), Some(date));
    }
}

#[test]
fn rejects_a_body_that_is_not_json() {
    assert!(parse(b"<html>404</html>").is_err());
}

#[test]
fn dynamic_form_needs_url_and_signature() {
    assert!(
        feed(serde_json::json!({ "version": "0.17.0", "url": "https://example.org/a" })).is_err()
    );
    assert!(feed(serde_json::json!({ "version": "0.17.0", "signature": "sig" })).is_err());
}

#[test]
fn rejects_a_platform_url_that_is_not_a_url() {
    let json = serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": "not a url", "signature": "sig" } },
    });
    assert!(feed(json).is_err());
}

#[test]
fn ignores_unknown_fields() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["commit"] = "abc".into();
    json["dmg_sha256"] = "def".into();
    json["releases"] = serde_json::json!([{ "version": "0.17.0", "notes": "n" }]);
    assert!(feed(json).is_ok());
}

// =========================================================
// min_macos
// =========================================================

#[test]
fn macos_version_fills_missing_parts_with_zero() {
    assert_eq!(parse_macos_version("11").unwrap(), (11, 0, 0));
    assert_eq!(parse_macos_version("13.4").unwrap(), (13, 4, 0));
    assert_eq!(parse_macos_version("14.2.1").unwrap(), (14, 2, 1));
}

#[test]
fn macos_versions_compare_by_number_not_by_text() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["min_macos"] = "11.10".into();
    let feed = feed(json).unwrap();
    assert_eq!(
        feed.decide(&v("0.16.0"), (11, 9, 0), MAC_AARCH64).unwrap(),
        Decision::Unsupported { needs: (11, 10, 0) }
    );
    assert!(matches!(
        feed.decide(&v("0.16.0"), (11, 10, 0), MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
    assert_eq!(
        parse_macos_version("11").unwrap(),
        parse_macos_version("11.0.0").unwrap()
    );
}

#[test]
fn macos_version_rejects_anything_but_one_to_three_numbers() {
    for text in [
        "", "11.", ".11", "11..0", "11.0.0.1", "eleven", "11.x", " 11", "-11", "+11",
    ] {
        assert!(
            parse_macos_version(text).is_err(),
            "{text:?} must not parse"
        );
    }
}

#[test]
fn a_version_that_is_not_dotted_numbers_is_worded_with_the_text() {
    for text in ["Sequoia", "11.0.0.1", "99999999999"] {
        let error = parse_macos_version(text).expect_err(text);
        assert_eq!(
            error.to_string(),
            format!("min_macos {text:?} is not a dotted macOS version")
        );
    }
}

#[test]
fn unparsable_min_macos_is_a_feed_error() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["min_macos"] = "Sequoia".into();
    assert!(feed(json).is_err());
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["min_macos"] = 14.into();
    assert!(feed(json).is_err(), "only a string carries a version");
}

#[test]
fn absent_min_macos_is_no_constraint() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64"])).unwrap();
    assert!(matches!(
        feed.decide(&v("0.16.0"), (11, 0, 0), MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
}

#[test]
fn newer_release_above_the_running_macos_is_unsupported() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["min_macos"] = "15.1".into();
    let feed = feed(json).unwrap();
    assert_eq!(
        feed.decide(&v("0.16.0"), (15, 0, 9), MAC_AARCH64).unwrap(),
        Decision::Unsupported { needs: (15, 1, 0) }
    );
    assert!(matches!(
        feed.decide(&v("0.16.0"), (15, 1, 0), MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
    assert!(matches!(
        feed.decide(&v("0.16.0"), (26, 0, 0), MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
}

#[test]
fn a_release_that_is_not_newer_stays_up_to_date_whatever_its_min_macos() {
    let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
    json["min_macos"] = "99".into();
    let feed = feed(json).unwrap();
    assert_eq!(
        feed.decide(&v("0.17.0"), MACOS_15, MAC_AARCH64).unwrap(),
        Decision::UpToDate
    );
}

// =========================================================
// Version and platform decisions
// =========================================================

#[test]
fn newer_older_and_equal_versions() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64"])).unwrap();
    assert!(matches!(
        feed.decide(&v("0.16.0"), MACOS_15, MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
    assert_eq!(
        feed.decide(&v("0.17.0"), MACOS_15, MAC_AARCH64).unwrap(),
        Decision::UpToDate
    );
    assert_eq!(
        feed.decide(&v("0.18.0"), MACOS_15, MAC_AARCH64).unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn a_pre_release_sorts_below_its_release() {
    let feed = feed(static_feed("0.17.0-rc.1", &["darwin-aarch64"])).unwrap();
    assert_eq!(
        feed.decide(&v("0.17.0"), MACOS_15, MAC_AARCH64).unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn an_installed_pre_release_is_offered_its_stable_release() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64"])).unwrap();
    assert!(matches!(
        feed.decide(&v("0.17.0-beta.5"), MACOS_15, MAC_AARCH64),
        Ok(Decision::Available(_))
    ));
}

#[test]
fn an_installed_pre_release_is_not_offered_an_older_pre_release() {
    let feed = feed(static_feed("0.17.0-beta.4", &["darwin-aarch64"])).unwrap();
    assert_eq!(
        feed.decide(&v("0.17.0-beta.5"), MACOS_15, MAC_AARCH64)
            .unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn an_installed_pre_release_is_up_to_date_against_the_same_pre_release() {
    let feed = feed(static_feed("0.17.0-beta.5", &["darwin-aarch64"])).unwrap();
    assert_eq!(
        feed.decide(&v("0.17.0-beta.5"), MACOS_15, MAC_AARCH64)
            .unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn prefers_the_installer_specific_platform_key() {
    let feed = feed(static_feed(
        "0.17.0",
        &["darwin-aarch64", "darwin-aarch64-app"],
    ))
    .unwrap();
    let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, MAC_AARCH64) else {
        panic!("an update");
    };
    assert_eq!(target.signature, "sig-darwin-aarch64-app");
}

#[test]
fn falls_back_to_the_plain_platform_key() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64", "darwin-x86_64"])).unwrap();
    let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, MAC_AARCH64) else {
        panic!("an update");
    };
    assert_eq!(target.signature, "sig-darwin-aarch64");
}

#[test]
fn a_newer_release_without_this_platform_is_an_error() {
    let feed = feed(static_feed("0.17.0", &["darwin-x86_64"])).unwrap();
    let error = feed
        .decide(&v("0.16.0"), MACOS_15, MAC_AARCH64)
        .unwrap_err();
    assert!(error.to_string().contains("darwin-aarch64-app"), "{error}");
    assert!(error.to_string().contains("darwin-aarch64"), "{error}");
}

#[test]
fn a_release_that_is_not_newer_needs_no_platform_entry() {
    let feed = feed(static_feed("0.17.0", &[])).unwrap();
    assert_eq!(
        feed.decide(&v("0.17.0"), MACOS_15, MAC_AARCH64).unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn dynamic_form_serves_every_platform() {
    let feed = feed(serde_json::json!({
        "version": "0.17.0",
        "url": "https://example.org/a.tar.gz",
        "signature": "sig-dynamic",
    }))
    .unwrap();
    let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, MAC_AARCH64) else {
        panic!("an update");
    };
    assert_eq!(target.signature, "sig-dynamic");
}

// =========================================================
// Linux
// =========================================================

#[test]
fn linux_reads_its_own_key() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64", "linux-x86_64"])).unwrap();
    let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64) else {
        panic!("an update");
    };
    assert_eq!(target.signature, "sig-linux-x86_64");
}

#[test]
fn linux_without_its_key_in_a_static_feed_is_up_to_date() {
    let feed = feed(static_feed("0.17.0", &["darwin-aarch64"])).unwrap();
    assert_eq!(
        feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64).unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn linux_does_not_take_the_key_of_another_architecture() {
    let feed = feed(static_feed("0.17.0", &["linux-aarch64"])).unwrap();
    assert_eq!(
        feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64).unwrap(),
        Decision::UpToDate
    );
}

#[test]
fn a_dynamic_feed_serves_linux() {
    let feed = feed(serde_json::json!({
        "version": "0.17.0",
        "url": "https://example.org/Torchsnap.AppImage",
        "signature": "sig-dynamic",
    }))
    .unwrap();
    let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64) else {
        panic!("an update");
    };
    assert_eq!(target.signature, "sig-dynamic");
}

#[test]
fn linux_ignores_min_macos() {
    let mut json = static_feed("0.17.0", &["linux-x86_64"]);
    json["min_macos"] = "99.0".into();
    let feed = feed(json).unwrap();
    assert!(matches!(
        feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64),
        Ok(Decision::Available(_))
    ));
}

#[test]
fn linux_that_is_up_to_date_needs_no_entry() {
    let feed = feed(static_feed("0.16.0", &[])).unwrap();
    assert_eq!(
        feed.decide(&v("0.16.0"), (0, 0, 0), LINUX_X86_64).unwrap(),
        Decision::UpToDate
    );
}
