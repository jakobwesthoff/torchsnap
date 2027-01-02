// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Payload {
    url: String,
    count: u32,
}

#[test]
fn round_trip_struct() {
    let original = Payload {
        url: "https://example.com".to_string(),
        count: 42,
    };
    let encoded = encode(&original).expect("encode");
    let decoded: Payload = decode(&encoded).expect("decode");
    assert_eq!(decoded, original);
}

#[test]
fn round_trip_string() {
    let original = "hello world".to_string();
    let encoded = encode(&original).expect("encode");
    let decoded: String = decode(&encoded).expect("decode");
    assert_eq!(decoded, original);
}

#[test]
fn round_trip_option() {
    let original: Option<String> = Some("present".to_string());
    let encoded = encode(&original).expect("encode");
    let decoded: Option<String> = decode(&encoded).expect("decode");
    assert_eq!(decoded, original);
}

#[test]
fn decode_malformed_json_returns_error() {
    let result = decode::<Payload>("not json at all");
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("read the value from JSON: "));
}

#[test]
fn decode_type_mismatch_returns_error() {
    let encoded = encode(&42u32).expect("encode int");
    let result = decode::<Payload>(&encoded);
    assert!(result.is_err());
}
