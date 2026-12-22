// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Minimal JSON payload the daemon emits for a
/// successfully-connected network. Used as a baseline that
/// individual status-variant tests mutate.
fn ok_network_json() -> &'static str {
    r#"{
            "id": "abcdef0123456789",
            "name": "homenet",
            "status": "OK",
            "type": "PRIVATE",
            "mac": "fa:bc:de:01:23:45",
            "portDeviceName": "feth4824",
            "mtu": 2800,
            "allowManaged": true,
            "allowGlobal": false,
            "allowDefault": false,
            "allowDNS": true,
            "assignedAddresses": ["10.147.17.42/24"],
            "routes": [
                { "target": "10.147.17.0/24", "via": null, "flags": 0, "metric": 0 }
            ],
            "dns": { "domain": "homenet.zt", "servers": ["10.147.17.1"] }
        }"#
}

#[test]
fn parses_ok_status() {
    let net: Network = serde_json::from_str(ok_network_json()).expect("parse");
    assert_eq!(net.status, NetworkStatus::Ok);
    assert_eq!(net.id, "abcdef0123456789");
    assert_eq!(net.assigned_addresses, vec!["10.147.17.42/24".to_string()]);
    assert_eq!(net.routes.len(), 1);
    assert_eq!(net.dns.as_ref().unwrap().servers, vec!["10.147.17.1"]);
}

#[test]
fn parses_requesting_configuration() {
    let json = r#"{"id":"a","name":"","status":"REQUESTING_CONFIGURATION"}"#;
    let net: Network = serde_json::from_str(json).expect("parse");
    assert_eq!(net.status, NetworkStatus::RequestingConfiguration);
}

#[test]
fn parses_every_documented_status_variant() {
    for (raw, expected) in [
        ("OK", NetworkStatus::Ok),
        (
            "REQUESTING_CONFIGURATION",
            NetworkStatus::RequestingConfiguration,
        ),
        ("ACCESS_DENIED", NetworkStatus::AccessDenied),
        ("NOT_FOUND", NetworkStatus::NotFound),
        (
            "AUTHENTICATION_REQUIRED",
            NetworkStatus::AuthenticationRequired,
        ),
        ("PORT_ERROR", NetworkStatus::PortError),
    ] {
        let json = format!(r#"{{"id":"x","name":"","status":"{raw}"}}"#);
        let net: Network = serde_json::from_str(&json).expect("parse");
        assert_eq!(net.status, expected, "status `{raw}`");
    }
}

#[test]
fn unknown_status_falls_back_to_unknown_variant() {
    let json = r#"{"id":"x","name":"","status":"FUTURE_VARIANT"}"#;
    let net: Network = serde_json::from_str(json).expect("parse");
    assert_eq!(net.status, NetworkStatus::Unknown);
}

#[test]
fn missing_optional_fields_default_cleanly() {
    // Daemon may omit fields when the network is still
    // requesting configuration. Tolerate that.
    let json = r#"{"id":"x","name":"","status":"REQUESTING_CONFIGURATION"}"#;
    let net: Network = serde_json::from_str(json).expect("parse");
    assert_eq!(net.assigned_addresses.len(), 0);
    assert_eq!(net.routes.len(), 0);
    assert!(net.dns.is_none());
}

#[test]
fn parses_status_endpoint() {
    let json = r#"{"address":"deadbeef01","online":true,"version":"1.14.2"}"#;
    let s: Status = serde_json::from_str(json).expect("parse");
    assert_eq!(s.address, "deadbeef01");
    assert!(s.online);
    assert_eq!(s.version, "1.14.2");
}
