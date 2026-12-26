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
//!   `pub_date` must be RFC 3339 when present, where jiff also takes the
//!   shorter forms of ISO 8601; other fields are ignored.
//! - The static form lists `platforms.<key>.{url,signature}`; without
//!   `platforms`, the dynamic form's top-level `url` and `signature`
//!   serve every platform.
//! - Keys are tried as `darwin-<arch>-app`, then `darwin-<arch>` on a Mac
//!   and as `linux-<arch>` on Linux (see [`UpdateTarget`]).
//! - Only a newer release needs an entry for this platform.
//!
//! `min_macos` is Torchsnap's own field (ADR 0025): a newer release that
//! needs a newer macOS is reported, never offered. The plugin ignores
//! it.

use std::collections::HashMap;

use jiff::Timestamp;
use semver::Version;
use serde::Deserialize;
use url::Url;

use super::target::UpdateTarget;
use torchsnap_base::error::Cause;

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
        date.parse::<Timestamp>().map_err(|error| {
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
    /// What this feed means for the system `target` names, running
    /// `os_version` (read on a Mac only) with `installed`.
    ///
    /// On Linux the feed's `min_macos` does not apply, and a feed without
    /// a `linux-<arch>` entry means no Linux release exists yet, so a
    /// macOS-only release is no update there rather than an error.
    pub fn decide(
        &self,
        installed: &Version,
        os_version: MacosVersion,
        target: UpdateTarget,
    ) -> Result<Decision<'_>, FeedError> {
        if self.version <= *installed {
            return Ok(Decision::UpToDate);
        }
        if let UpdateTarget::Mac { .. } = target
            && let Some(needs) = self.min_macos
            && needs > os_version
        {
            return Ok(Decision::Unsupported { needs });
        }
        let keys = target.feed_keys();
        match (self.entry(&keys), target) {
            (Some(entry), _) => Ok(Decision::Available(entry)),
            (None, UpdateTarget::Linux { .. }) => Ok(Decision::UpToDate),
            (None, UpdateTarget::Mac { .. }) => Err(FeedError::new(format!(
                "the feed has no entry for {}",
                keys.join(" or ")
            ))),
        }
    }

    /// The first of `keys` the feed has an entry for. A dynamic feed has
    /// one entry for every key.
    fn entry(&self, keys: &[String]) -> Option<&Target> {
        match &self.targets {
            Targets::Dynamic(target) => Some(target),
            Targets::Static(platforms) => keys.iter().find_map(|key| platforms.get(key)),
        }
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
