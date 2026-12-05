// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

use super::super::error::PermissionError;

/// `[permissions.http]` — declares which origins the gadget
/// is allowed to reach via `http::fetch`.
///
/// ```toml
/// [permissions.http]
/// origins = ["https://api.example.com"]
///
/// # or trust-all:
/// origins = ["*"]
/// ```
///
/// Origins must be valid `scheme + host` pairs
/// (e.g. `"https://api.example.com"`). They are normalized
/// to `ascii_serialization()` form at parse time. The
/// special value `"*"` opts the gadget into trust-all mode.
///
/// An empty `origins` list is a manifest authoring error.
///
/// A request never reaches a private address (loopback, the local
/// network, a tailnet) unless an origin names it as an IP literal or
/// `localhost`. `local-network` lists origins whose names may resolve to
/// such addresses, for a service on the local network found by name:
///
/// ```toml
/// [permissions.http]
/// origins = ["http://nas.lan:8123"]
/// local-network = ["http://nas.lan:8123"]
/// ```
///
/// Each entry must also be in `origins`; `"*"` is not allowed there.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HttpPermissionsDef {
    /// Stored as normalized `ascii_serialization()` origins,
    /// except for the literal `"*"` which is preserved as-is.
    pub origins: Vec<String>,
    /// Normalized like `origins`. `None` when the key is absent; an
    /// empty list is an authoring error.
    #[serde(
        default,
        rename = "local-network",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_network: Option<Vec<String>>,
}

// ─── Domain conversions ──────────────────────────────────

impl From<HttpPermissionsDef> for crate::caps::HttpPermissions {
    fn from(def: HttpPermissionsDef) -> Self {
        Self {
            origins: def.origins,
            local_network: def.local_network.unwrap_or_default(),
        }
    }
}

impl From<HttpPermissionsDef> for crate::caps::CapRequest {
    fn from(def: HttpPermissionsDef) -> Self {
        Self::Http {
            permissions: def.into(),
        }
    }
}

impl HttpPermissionsDef {
    /// Reject an empty origins list; normalize all other
    /// entries to `ascii_serialization()` form so runtime
    /// checks are plain string equality. `local-network` entries
    /// are normalized the same way and must be among the origins.
    pub(super) fn validate(mut self) -> Result<Self, PermissionError> {
        if self.origins.is_empty() {
            return Err(PermissionError::EmptyOrigins);
        }

        // Reject malformed entries immediately so authors discover
        // errors at gadget-load time rather than at the first fetch.
        let origins = self
            .origins
            .into_iter()
            .map(|origin| {
                if origin == "*" {
                    return Ok(origin);
                }
                normalize_origin(origin)
            })
            .collect::<Result<Vec<_>, PermissionError>>()?;

        if let Some(local_network) = self.local_network {
            if local_network.is_empty() {
                return Err(PermissionError::EmptyLocalNetwork);
            }
            let local_network = local_network
                .into_iter()
                .map(|origin| {
                    if origin == "*" {
                        return Err(PermissionError::LocalNetworkWildcard);
                    }
                    let origin = normalize_origin(origin)?;
                    if !origins.contains(&origin) {
                        return Err(PermissionError::LocalNetworkNotInOrigins { origin });
                    }
                    Ok(origin)
                })
                .collect::<Result<Vec<_>, PermissionError>>()?;
            self.local_network = Some(local_network);
        }

        self.origins = origins;
        Ok(self)
    }
}

/// `origin` in `ascii_serialization()` form, or why it is no origin.
fn normalize_origin(origin: String) -> Result<String, PermissionError> {
    let parsed = url::Url::parse(&origin).map_err(|source| PermissionError::OriginNotAUrl {
        origin: origin.clone(),
        source,
    })?;
    // An opaque origin (`file:`, `data:`, ...) serializes as `null`, and
    // a path would drop silently. Grants are per scheme, host and port
    // only.
    if !parsed.origin().is_tuple() {
        return Err(PermissionError::OriginWithoutHost { origin });
    }
    if parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(PermissionError::OriginWithPath { origin });
    }
    Ok(parsed.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caps::{CapRequest, HttpPermissions};
    use crate::wasm::manifest::Manifest;
    use crate::wasm::manifest::test_helpers::minimal;

    // ─── Domain conversions ─────────────────────────────────

    #[test]
    fn into_http_permissions_maps_origins() {
        let def = HttpPermissionsDef {
            origins: vec!["https://example.com".into(), "https://other.com".into()],
            local_network: None,
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(
            perms.origins,
            vec!["https://example.com", "https://other.com"]
        );
    }

    #[test]
    fn into_http_permissions_wildcard() {
        let def = HttpPermissionsDef {
            origins: vec!["*".into()],
            local_network: None,
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(perms.origins, vec!["*"]);
    }

    #[test]
    fn into_cap_request_produces_http_variant() {
        let def = HttpPermissionsDef {
            origins: vec!["https://api.example.com".into()],
            local_network: None,
        };
        let req: CapRequest = def.into();
        match req {
            CapRequest::Http { permissions } => {
                assert_eq!(permissions.origins, vec!["https://api.example.com"]);
            }
            _ => panic!("expected Http variant"),
        }
    }

    // =====================================================
    // Permissions: origin normalization
    // =====================================================

    #[test]
    fn normalize_trailing_slash_in_origin() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["https://example.com/"]"#,
        ))
        .expect("should parse");
        let origins = m.permissions.unwrap().http.unwrap().origins;
        assert_eq!(origins[0], "https://example.com");
    }

    #[test]
    fn normalize_uppercase_scheme_in_origin() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["HTTPS://example.com"]"#,
        ))
        .expect("should parse");
        let origins = m.permissions.unwrap().http.unwrap().origins;
        assert_eq!(origins[0], "https://example.com");
    }

    #[test]
    fn normalize_default_port_in_origin() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["https://example.com:443"]"#,
        ))
        .expect("should parse");
        let origins = m.permissions.unwrap().http.unwrap().origins;
        assert_eq!(origins[0], "https://example.com");
    }

    #[test]
    fn preserve_non_default_port_in_origin() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["https://example.com:8443"]"#,
        ))
        .expect("should parse");
        let origins = m.permissions.unwrap().http.unwrap().origins;
        assert_eq!(origins[0], "https://example.com:8443");
    }

    #[test]
    fn preserve_wildcard_as_is() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["*"]"#,
        ))
        .expect("should parse");
        let origins = m.permissions.unwrap().http.unwrap().origins;
        assert_eq!(origins[0], "*");
    }

    fn parse_origins(origins: &str) -> anyhow::Result<Vec<String>> {
        let m = Manifest::parse(&minimal(&format!(
            "[permissions.http]\norigins = {origins}"
        )))?;
        Ok(m.permissions.unwrap().http.unwrap().origins)
    }

    // A non-tuple scheme has an opaque origin, which serializes as
    // `null`. Storing that would keep a grant nobody wrote.
    #[test]
    fn reject_origin_without_host() {
        for origin in [
            "file:///etc",
            "data:text/plain,hi",
            "mailto:jane@example.com",
        ] {
            let err = parse_origins(&format!(r#"["https://example.com", "{origin}"]"#))
                .expect_err(origin);
            let msg = err.to_string();
            assert!(msg.contains(origin), "{origin}: {msg}");
            assert!(msg.contains("scheme and host"), "{origin}: {msg}");
        }
    }

    // Grants are per origin. A path would read as narrowing the grant
    // while the whole host is granted.
    #[test]
    fn reject_origin_with_path_query_or_fragment() {
        for origin in [
            "https://api.example.com/v1/only",
            "https://api.example.com/?key=1",
            "https://api.example.com/#top",
        ] {
            let err = parse_origins(&format!(r#"["{origin}"]"#)).expect_err(origin);
            let msg = err.to_string();
            assert!(msg.contains(origin), "{origin}: {msg}");
            assert!(msg.contains("path, query or fragment"), "{origin}: {msg}");
        }
    }

    #[test]
    fn accept_origin_with_port_and_loopback() {
        assert_eq!(
            parse_origins(r#"["http://127.0.0.1:9993", "https://example.com/"]"#).unwrap(),
            vec!["http://127.0.0.1:9993", "https://example.com"]
        );
    }

    #[test]
    fn reject_http_permission_with_empty_origins() {
        let err = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = []"#,
        ))
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("permissions.http") && msg.contains("origins"),
            "error should mention both fields: {msg}"
        );
    }

    // =====================================================
    // Permissions: local-network
    // =====================================================

    fn parse_local_network(origins: &str, local: &str) -> anyhow::Result<Vec<String>> {
        let m = Manifest::parse(&minimal(&format!(
            "[permissions.http]\norigins = {origins}\nlocal-network = {local}"
        )))?;
        Ok(m.permissions
            .unwrap()
            .http
            .unwrap()
            .local_network
            .unwrap_or_default())
    }

    #[test]
    fn local_network_is_normalized_like_origins() {
        assert_eq!(
            parse_local_network(
                r#"["http://nas.lan:8123", "https://api.example.com"]"#,
                r#"["HTTP://NAS.lan:8123/"]"#
            )
            .unwrap(),
            vec!["http://nas.lan:8123"]
        );
    }

    #[test]
    fn local_network_is_absent_without_the_key() {
        let m = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["http://nas.lan:8123"]"#,
        ))
        .expect("should parse");
        assert!(m.permissions.unwrap().http.unwrap().local_network.is_none());
    }

    #[test]
    fn reject_local_network_entry_not_in_origins() {
        let msg = parse_local_network(r#"["http://nas.lan:8123"]"#, r#"["http://nas.lan:9000"]"#)
            .expect_err("not in origins")
            .to_string();
        assert!(
            msg.contains("http://nas.lan:9000") && msg.contains("not in `origins`"),
            "{msg}"
        );
    }

    #[test]
    fn reject_local_network_wildcard() {
        let msg = parse_local_network(r#"["*"]"#, r#"["*"]"#)
            .expect_err("a wildcard")
            .to_string();
        assert!(
            msg.contains("local-network") && msg.contains("\"*\""),
            "{msg}"
        );
    }

    #[test]
    fn reject_local_network_entry_with_path() {
        let msg = parse_local_network(
            r#"["http://nas.lan:8123"]"#,
            r#"["http://nas.lan:8123/ui"]"#,
        )
        .expect_err("a path")
        .to_string();
        assert!(msg.contains("path, query or fragment"), "{msg}");
    }

    #[test]
    fn reject_empty_local_network() {
        let msg = parse_local_network(r#"["http://nas.lan:8123"]"#, "[]")
            .expect_err("an empty list")
            .to_string();
        assert!(msg.contains("empty `local-network`"), "{msg}");
    }

    #[test]
    fn into_http_permissions_carries_local_network() {
        let def = HttpPermissionsDef {
            origins: vec!["http://nas.lan:8123".into()],
            local_network: Some(vec!["http://nas.lan:8123".into()]),
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(perms.local_network, vec!["http://nas.lan:8123"]);
    }

    #[test]
    fn reject_malformed_origin() {
        let err = Manifest::parse(&minimal(
            r#"[permissions.http]
               origins = ["not-a-url"]"#,
        ))
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("not-a-url"),
            "error should mention the offending value: {msg}"
        );
    }
}
