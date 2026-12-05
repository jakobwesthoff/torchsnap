// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parsing the update feed and deciding whether it offers an update.
//!
//! Parsing and the platform lookup follow `RemoteRelease` and
//! `Updater::get_urls` of `tauri-plugin-updater` 2.14.1, which installed
//! 0.16.x apps run against the same feed:
//!
//! - `version` (alias `name`, a leading `v` trimmed) must be semver;
//!   `pub_date` must be RFC 3339 when present; other fields are ignored.
//! - The static form lists `platforms.<key>.{url,signature}`; without
//!   `platforms`, the dynamic form's top-level `url` and `signature`
//!   serve every platform.
//! - Keys are tried as `darwin-<arch>-app`, then `darwin-<arch>`.
//! - Only a newer release needs an entry for this platform.
//!
//! `min_macos` is Torchsnap's own field (ADR 0079): a newer release that
//! needs a newer macOS is reported, never offered. The plugin ignores
//! it.

use std::collections::HashMap;

use semver::Version;
use serde::Deserialize;
use url::Url;

use crate::error::Cause;

/// A macOS version as (major, minor, patch).
pub type MacosVersion = (u32, u32, u32);

/// The feed is malformed or misses the entry this Mac needs.
///
/// `message` says what is wrong with the feed. A parser's own error, when
/// there is one, is the source.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct FeedError {
    message: String,
    #[source]
    source: Option<Cause>,
}

impl FeedError {
    /// A problem with no error behind it.
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    /// A `min_macos` that is not one to three decimal numbers.
    fn not_a_macos_version(text: &str) -> Self {
        Self::new(format!("min_macos {text:?} is not a dotted macOS version"))
    }

    /// A problem a parser reported.
    fn caused(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }
}

/// Where the archive for one platform is and its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub url: Url,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Targets {
    Static(HashMap<String, Target>),
    Dynamic(Target),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub version: Version,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub min_macos: Option<MacosVersion>,
    targets: Targets,
    /// The whole feed, for the release notes of the versions between.
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision<'a> {
    UpToDate,
    Unsupported { needs: MacosVersion },
    Available(&'a Target),
}

/// The fields as the feed spells them. `min_macos` stays a raw value so
/// that a number or another type is reported as a feed error rather
/// than ignored.
#[derive(Deserialize)]
struct RawFeed {
    #[serde(alias = "name")]
    version: String,
    notes: Option<String>,
    pub_date: Option<String>,
    min_macos: Option<serde_json::Value>,
    platforms: Option<HashMap<String, RawTarget>>,
    url: Option<String>,
    signature: Option<String>,
}

#[derive(Deserialize)]
struct RawTarget {
    url: String,
    signature: String,
}

impl RawTarget {
    fn into_target(self) -> Result<Target, FeedError> {
        let url = Url::parse(&self.url).map_err(|error| {
            FeedError::caused(format!("archive url {:?} is invalid", self.url), error)
        })?;
        Ok(Target {
            url,
            signature: self.signature,
        })
    }
}

pub fn parse(bytes: &[u8]) -> Result<Feed, FeedError> {
    let raw: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| FeedError::caused("the feed is not JSON", error))?;
    let fields = RawFeed::deserialize(&raw)
        .map_err(|error| FeedError::caused("the feed is malformed", error))?;

    let version = Version::parse(fields.version.trim_start_matches('v')).map_err(|error| {
        FeedError::caused(
            format!("the feed version {:?} is not semver", fields.version),
            error,
        )
    })?;

    if let Some(date) = &fields.pub_date {
        chrono::DateTime::parse_from_rfc3339(date).map_err(|error| {
            FeedError::caused(format!("pub_date {date:?} is not RFC 3339"), error)
        })?;
    }

    let min_macos = match fields.min_macos {
        None => None,
        Some(serde_json::Value::String(text)) => Some(parse_macos_version(&text)?),
        Some(other) => {
            return Err(FeedError::new(format!(
                "min_macos must be a string, found {other}"
            )));
        }
    };

    let targets = match fields.platforms {
        Some(platforms) => Targets::Static(
            platforms
                .into_iter()
                .map(|(key, target)| Ok((key, target.into_target()?)))
                .collect::<Result<_, FeedError>>()?,
        ),
        None => Targets::Dynamic(
            RawTarget {
                url: fields
                    .url
                    .ok_or_else(|| FeedError::new("the feed has neither `platforms` nor `url`"))?,
                signature: fields
                    .signature
                    .ok_or_else(|| FeedError::new("the feed has `url` but no `signature`"))?,
            }
            .into_target()?,
        ),
    };

    Ok(Feed {
        version,
        notes: fields.notes,
        pub_date: fields.pub_date,
        min_macos,
        targets,
        raw,
    })
}

/// Reads a dotted macOS version of one to three decimal numbers.
/// Missing parts count as 0, so `"11"` is 11.0.0.
pub fn parse_macos_version(text: &str) -> Result<MacosVersion, FeedError> {
    let mut parts = [0_u32; 3];
    for (index, part) in text.split('.').enumerate() {
        // `u32::from_str` accepts a leading `+`, so digits are checked
        // first.
        if index == parts.len() || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(FeedError::not_a_macos_version(text));
        }
        #[expect(
            clippy::map_err_ignore,
            reason = "only digits reach the parse, so it fails by overflow, which `invalid` words"
        )]
        {
            parts[index] = part
                .parse()
                .map_err(|_| FeedError::not_a_macos_version(text))?;
        }
    }
    Ok((parts[0], parts[1], parts[2]))
}

impl Feed {
    /// What this feed means for a Mac running `os_version` with
    /// `installed`, on CPU architecture `arch` (`aarch64`, `x86_64`).
    pub fn decide(
        &self,
        installed: &Version,
        os_version: MacosVersion,
        arch: &str,
    ) -> Result<Decision<'_>, FeedError> {
        if self.version <= *installed {
            return Ok(Decision::UpToDate);
        }
        if let Some(needs) = self.min_macos
            && needs > os_version
        {
            return Ok(Decision::Unsupported { needs });
        }
        self.target(arch).map(Decision::Available)
    }

    fn target(&self, arch: &str) -> Result<&Target, FeedError> {
        match &self.targets {
            Targets::Dynamic(target) => Ok(target),
            Targets::Static(platforms) => {
                let keys = [format!("darwin-{arch}-app"), format!("darwin-{arch}")];
                keys.iter()
                    .find_map(|key| platforms.get(key))
                    .ok_or_else(|| {
                        FeedError::new(format!(
                            "the feed has no entry for {} or {}",
                            keys[0], keys[1]
                        ))
                    })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::testkit::REAL_FEED_0_16_0;

    const MACOS_15: MacosVersion = (15, 0, 0);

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
        let Decision::Available(target) = feed.decide(&v("0.15.0"), MACOS_15, "aarch64").unwrap()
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
        json["pub_date"] = "6 November 2026".into();
        assert!(feed(json).is_err());
    }

    #[test]
    fn rejects_a_body_that_is_not_json() {
        assert!(parse(b"<html>404</html>").is_err());
    }

    #[test]
    fn dynamic_form_needs_url_and_signature() {
        assert!(
            feed(serde_json::json!({ "version": "0.17.0", "url": "https://example.org/a" }))
                .is_err()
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
            feed.decide(&v("0.16.0"), (11, 9, 0), "aarch64").unwrap(),
            Decision::Unsupported { needs: (11, 10, 0) }
        );
        assert!(matches!(
            feed.decide(&v("0.16.0"), (11, 10, 0), "aarch64"),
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
            feed.decide(&v("0.16.0"), (11, 0, 0), "aarch64"),
            Ok(Decision::Available(_))
        ));
    }

    #[test]
    fn newer_release_above_the_running_macos_is_unsupported() {
        let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
        json["min_macos"] = "15.1".into();
        let feed = feed(json).unwrap();
        assert_eq!(
            feed.decide(&v("0.16.0"), (15, 0, 9), "aarch64").unwrap(),
            Decision::Unsupported { needs: (15, 1, 0) }
        );
        assert!(matches!(
            feed.decide(&v("0.16.0"), (15, 1, 0), "aarch64"),
            Ok(Decision::Available(_))
        ));
        assert!(matches!(
            feed.decide(&v("0.16.0"), (26, 0, 0), "aarch64"),
            Ok(Decision::Available(_))
        ));
    }

    #[test]
    fn a_release_that_is_not_newer_stays_up_to_date_whatever_its_min_macos() {
        let mut json = static_feed("0.17.0", &["darwin-aarch64"]);
        json["min_macos"] = "99".into();
        let feed = feed(json).unwrap();
        assert_eq!(
            feed.decide(&v("0.17.0"), MACOS_15, "aarch64").unwrap(),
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
            feed.decide(&v("0.16.0"), MACOS_15, "aarch64"),
            Ok(Decision::Available(_))
        ));
        assert_eq!(
            feed.decide(&v("0.17.0"), MACOS_15, "aarch64").unwrap(),
            Decision::UpToDate
        );
        assert_eq!(
            feed.decide(&v("0.18.0"), MACOS_15, "aarch64").unwrap(),
            Decision::UpToDate
        );
    }

    #[test]
    fn a_pre_release_sorts_below_its_release() {
        let feed = feed(static_feed("0.17.0-rc.1", &["darwin-aarch64"])).unwrap();
        assert_eq!(
            feed.decide(&v("0.17.0"), MACOS_15, "aarch64").unwrap(),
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
        let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, "aarch64") else {
            panic!("an update");
        };
        assert_eq!(target.signature, "sig-darwin-aarch64-app");
    }

    #[test]
    fn falls_back_to_the_plain_platform_key() {
        let feed = feed(static_feed("0.17.0", &["darwin-aarch64", "darwin-x86_64"])).unwrap();
        let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, "aarch64") else {
            panic!("an update");
        };
        assert_eq!(target.signature, "sig-darwin-aarch64");
    }

    #[test]
    fn a_newer_release_without_this_platform_is_an_error() {
        let feed = feed(static_feed("0.17.0", &["darwin-x86_64"])).unwrap();
        let error = feed.decide(&v("0.16.0"), MACOS_15, "aarch64").unwrap_err();
        assert!(error.to_string().contains("darwin-aarch64-app"), "{error}");
        assert!(error.to_string().contains("darwin-aarch64"), "{error}");
    }

    #[test]
    fn a_release_that_is_not_newer_needs_no_platform_entry() {
        let feed = feed(static_feed("0.17.0", &[])).unwrap();
        assert_eq!(
            feed.decide(&v("0.17.0"), MACOS_15, "aarch64").unwrap(),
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
        let Ok(Decision::Available(target)) = feed.decide(&v("0.16.0"), MACOS_15, "aarch64") else {
            panic!("an update");
        };
        assert_eq!(target.signature, "sig-dynamic");
    }
}
