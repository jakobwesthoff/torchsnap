// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// ----- LogLevel serde -----

#[test]
fn log_level_serializes_as_camel_case() {
    assert_eq!(
        serde_json::to_string(&LogLevel::Trace).unwrap(),
        "\"trace\""
    );
    assert_eq!(
        serde_json::to_string(&LogLevel::Debug).unwrap(),
        "\"debug\""
    );
    assert_eq!(serde_json::to_string(&LogLevel::Info).unwrap(), "\"info\"");
    assert_eq!(serde_json::to_string(&LogLevel::Warn).unwrap(), "\"warn\"");
    assert_eq!(
        serde_json::to_string(&LogLevel::Error).unwrap(),
        "\"error\""
    );
}

#[test]
fn log_level_deserializes_from_camel_case() {
    assert_eq!(
        serde_json::from_str::<LogLevel>("\"trace\"").unwrap(),
        LogLevel::Trace
    );
    assert_eq!(
        serde_json::from_str::<LogLevel>("\"debug\"").unwrap(),
        LogLevel::Debug
    );
    assert_eq!(
        serde_json::from_str::<LogLevel>("\"info\"").unwrap(),
        LogLevel::Info
    );
    assert_eq!(
        serde_json::from_str::<LogLevel>("\"warn\"").unwrap(),
        LogLevel::Warn
    );
    assert_eq!(
        serde_json::from_str::<LogLevel>("\"error\"").unwrap(),
        LogLevel::Error
    );
}

#[test]
fn log_level_rejects_invalid_value() {
    assert!(serde_json::from_str::<LogLevel>("\"fatal\"").is_err());
    assert!(serde_json::from_str::<LogLevel>("\"INFO\"").is_err());
    assert!(serde_json::from_str::<LogLevel>("42").is_err());
}

#[test]
fn log_level_roundtrip() {
    for level in [
        LogLevel::Trace,
        LogLevel::Debug,
        LogLevel::Info,
        LogLevel::Warn,
        LogLevel::Error,
    ] {
        let json = serde_json::to_string(&level).unwrap();
        let back: LogLevel = serde_json::from_str(&json).unwrap();
        assert_eq!(back, level);
    }
}

// ----- LogSource serde -----

#[test]
fn log_source_gadget_serialization() {
    let source = LogSource::Gadget("hello-world".into());
    let json = serde_json::to_value(&source).unwrap();
    assert_eq!(json["type"], "gadget");
    assert_eq!(json["value"], "hello-world");
}

#[test]
fn log_source_host_serialization() {
    let source = LogSource::Host;
    let json = serde_json::to_value(&source).unwrap();
    assert_eq!(json["type"], "host");
}

// ----- LogItemKind serde (JSON shape must match TypeScript types) -----

#[test]
fn message_kind_json_shape() {
    let kind = LogItemKind::Message {
        level: LogLevel::Info,
        message: "hello".into(),
        metadata: vec![("k".into(), "v".into())],
        span_id: Some(42),
    };
    let json = serde_json::to_value(&kind).unwrap();

    assert_eq!(json["type"], "message");
    assert_eq!(json["level"], "info");
    assert_eq!(json["message"], "hello");
    assert_eq!(json["spanId"], 42);
    assert_eq!(json["metadata"][0][0], "k");
    assert_eq!(json["metadata"][0][1], "v");
}

#[test]
fn message_kind_null_span_id() {
    let kind = LogItemKind::Message {
        level: LogLevel::Debug,
        message: "test".into(),
        metadata: vec![],
        span_id: None,
    };
    let json = serde_json::to_value(&kind).unwrap();
    assert!(json["spanId"].is_null());
}

#[test]
fn span_start_kind_json_shape() {
    let kind = LogItemKind::SpanStart {
        span_id: 1,
        name: "search".into(),
        parent_id: None,
        depth: 0,
        metadata: vec![("query".into(), "foo".into())],
    };
    let json = serde_json::to_value(&kind).unwrap();

    assert_eq!(json["type"], "spanStart");
    assert_eq!(json["spanId"], 1);
    assert_eq!(json["name"], "search");
    assert!(json["parentId"].is_null());
    assert_eq!(json["depth"], 0);
    assert_eq!(json["metadata"][0][0], "query");
}

#[test]
fn span_start_kind_with_parent() {
    let kind = LogItemKind::SpanStart {
        span_id: 5,
        name: "score".into(),
        parent_id: Some(1),
        depth: 1,
        metadata: vec![],
    };
    let json = serde_json::to_value(&kind).unwrap();

    assert_eq!(json["parentId"], 1);
    assert_eq!(json["depth"], 1);
}

#[test]
fn span_end_kind_json_shape() {
    let kind = LogItemKind::SpanEnd {
        span_id: 1,
        name: "search".into(),
        parent_id: None,
        depth: 0,
        duration_us: 12345,
        metadata: vec![("count".into(), "42".into())],
    };
    let json = serde_json::to_value(&kind).unwrap();

    assert_eq!(json["type"], "spanEnd");
    assert_eq!(json["spanId"], 1);
    assert_eq!(json["name"], "search");
    assert!(json["parentId"].is_null());
    assert_eq!(json["depth"], 0);
    assert_eq!(json["durationUs"], 12345);
    assert_eq!(json["metadata"][0][0], "count");
}

// ----- Full LogItem serde -----

#[test]
fn log_item_json_has_nested_kind() {
    let item = LogItem {
        seq: 7,
        timestamp: SystemTime::UNIX_EPOCH,
        source: LogSource::Gadget("test".into()),
        kind: LogItemKind::Message {
            level: LogLevel::Error,
            message: "fail".into(),
            metadata: vec![],
            span_id: None,
        },
    };
    let json = serde_json::to_value(&item).unwrap();

    // Envelope fields.
    assert_eq!(json["seq"], 7);
    assert_eq!(json["timestamp"], 0); // epoch = 0ms
    assert_eq!(json["source"]["type"], "gadget");
    assert_eq!(json["source"]["value"], "test");

    // Kind is a nested object with discriminator.
    assert_eq!(json["kind"]["type"], "message");
    assert_eq!(json["kind"]["level"], "error");
    assert_eq!(json["kind"]["message"], "fail");
}
