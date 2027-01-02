// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use super::super::FailureCause;
use super::*;

/// A kind with a text identity and text messages.
struct Text;

impl Helper for Text {
    const NAME: &'static str = "text";
    const PROTOCOL: u32 = 3;
    type Identity = String;
    type Request = String;
    type Answer = String;
}

/// [`Text`] one protocol later, whose identity changed its shape.
struct NumberedText;

impl Helper for NumberedText {
    const NAME: &'static str = "text";
    const PROTOCOL: u32 = 4;
    type Identity = (u64, u64);
    type Request = String;
    type Answer = String;
}

/// [`Text`] with the identity of [`NumberedText`] and the same protocol,
/// as a helper whose build broke the protocol rule would send.
struct MisnumberedText;

impl Helper for MisnumberedText {
    const NAME: &'static str = "text";
    const PROTOCOL: u32 = 3;
    type Identity = (u64, u64);
    type Request = String;
    type Answer = String;
}

fn framed(payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, payload).expect("a Vec takes every write");
    bytes
}

fn hello_of<H: Helper>(identity: &H::Identity) -> Vec<u8> {
    encode(&FrameRef::<H>::Hello {
        protocol: H::PROTOCOL,
        identity,
    })
    .expect("a hello encodes")
}

// ---- Frames ------------------------------------------------

#[test]
fn a_request_survives_the_round_trip_through_a_frame() {
    let request = "compile this".to_owned();
    let payload = encode(&FrameRef::<Text>::Request(&request)).expect("encodes");

    let read = read_frame(&mut Cursor::new(framed(&payload)), 1024).expect("one frame");

    match decode::<Text>(&read).expect("decodes") {
        Frame::Request(decoded) => assert_eq!(decoded, request),
        _ => panic!("not a request"),
    }
}

#[test]
fn an_answer_and_a_failure_survive_the_round_trip() {
    for answer in [
        Ok("done".to_owned()),
        Err(Failure {
            code: 7,
            text: "refused".to_owned(),
            cause: Some(FailureCause("not today".to_owned())),
        }),
    ] {
        let payload = encode(&FrameRef::<Text>::Answer(&answer)).expect("encodes");
        match decode::<Text>(&payload).expect("decodes") {
            Frame::Answer(decoded) => assert_eq!(decoded, answer),
            _ => panic!("not an answer"),
        }
    }
}

/// A reader that announces 4 GiB and has nothing behind it: reading the
/// payload would report a truncation, so `TooLarge` shows the length was
/// refused first.
#[test]
fn a_length_over_the_limit_is_refused_before_the_payload_is_read() {
    let announced = u32::MAX.to_le_bytes();

    let error = read_frame(&mut Cursor::new(announced), 1024).expect_err("over the limit");

    assert!(
        matches!(
            error,
            ReadError::TooLarge {
                length: u32::MAX,
                limit: 1024
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_frame_at_the_limit_is_read() {
    let payload = vec![7u8; 1024];

    let read = read_frame(&mut Cursor::new(framed(&payload)), 1024).expect("at the limit");

    assert_eq!(read, payload);
}

#[test]
fn a_stream_that_ends_between_frames_has_ended() {
    let error = read_frame(&mut Cursor::new(Vec::new()), 1024).expect_err("nothing to read");

    assert!(matches!(error, ReadError::Ended), "{error:?}");
}

#[test]
fn a_cut_length_or_a_cut_payload_is_a_truncated_frame() {
    let cut_payload = framed(b"four")[..6].to_vec();
    for bytes in [vec![4u8, 0], cut_payload] {
        let error = read_frame(&mut Cursor::new(bytes), 1024).expect_err("cut short");
        assert!(matches!(error, ReadError::Truncated), "{error:?}");
    }
}

#[test]
fn a_frame_of_zero_bytes_is_refused() {
    let error = read_frame(&mut Cursor::new(0u32.to_le_bytes()), 1024).expect_err("empty");

    assert!(matches!(error, ReadError::Empty), "{error:?}");
}

// ---- Payload sections ---------------------------------------

/// A frame holding `frame`, then a payload section holding `payload`.
fn with_payload(frame: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut bytes = framed(frame);
    write_payload(&mut bytes, &mut Cursor::new(payload), payload.len() as u64)
        .expect("a cursor and a Vec take every read and write");
    bytes
}

/// What `forward_frame_and_payload` hands on from `bytes`, or why it
/// stopped.
fn forwarded(bytes: Vec<u8>, max_payload: u64) -> Result<Vec<Incoming>, ReadError> {
    let mut items = Vec::new();
    forward_frame_and_payload(&mut Cursor::new(bytes), 1024, max_payload, &mut |item| {
        items.push(item);
        true
    })?;
    Ok(items)
}

#[test]
fn a_payload_of_several_pieces_survives_the_round_trip() {
    let payload: Vec<u8> = (0..PAYLOAD_PIECE * 2 + 5).map(|i| i as u8).collect();

    let items = forwarded(with_payload(b"request", &payload), u64::MAX).expect("whole");

    let [Incoming::Frame(frame, length), pieces @ ..] = items.as_slice() else {
        panic!("{items:?}");
    };
    assert_eq!(
        (frame.as_slice(), *length),
        (&b"request"[..], payload.len() as u64)
    );
    let pieces: Vec<&[u8]> = pieces
        .iter()
        .map(|item| match item {
            Incoming::Piece(piece) => piece.as_slice(),
            Incoming::Frame(..) => panic!("a frame among the pieces"),
        })
        .collect();
    assert_eq!(pieces.len(), 3);
    assert_eq!(pieces.concat(), payload);
}

#[test]
fn a_payload_length_over_the_limit_is_refused_before_the_payload_is_read() {
    let bytes = [framed(b"request"), u64::MAX.to_le_bytes().to_vec()].concat();

    let error = forwarded(bytes, 1024).expect_err("too long");

    assert!(
        matches!(
            error,
            ReadError::PayloadTooLarge {
                length: u64::MAX,
                limit: 1024
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_cut_payload_length_or_a_cut_payload_is_truncated() {
    let whole = with_payload(b"request", b"four");
    let cut_length = whole[..whole.len() - 4 - 6].to_vec();
    let cut_payload = whole[..whole.len() - 2].to_vec();

    for bytes in [cut_length, cut_payload] {
        let result = forwarded(bytes, 1024);
        assert!(matches!(result, Err(ReadError::Truncated)), "{result:?}");
    }
}

// ---- The magic ----------------------------------------------

fn after(text_before: &[u8], rest: &[u8]) -> Cursor<Vec<u8>> {
    Cursor::new([text_before, &MAGIC, rest].concat())
}

#[test]
fn up_to_four_kib_of_text_before_the_magic_is_skipped() {
    let libtest = b"\nrunning 1 test\n".repeat(MAX_TEXT_BEFORE_MAGIC / 16);
    assert_eq!(libtest.len(), MAX_TEXT_BEFORE_MAGIC);
    let mut stream = after(&libtest, &framed(b"first"));

    skip_to_magic(&mut stream).expect("the magic is found");

    assert_eq!(read_frame(&mut stream, 1024).expect("a frame"), b"first");
}

#[test]
fn more_than_four_kib_of_text_before_the_magic_fails() {
    let noise = vec![b'x'; MAX_TEXT_BEFORE_MAGIC + 1];

    let error = skip_to_magic(&mut after(&noise, b"")).expect_err("too much before it");

    assert!(matches!(error, ReadError::NoMagic), "{error:?}");
}

#[test]
fn a_stream_that_ends_before_the_magic_has_ended() {
    let error =
        skip_to_magic(&mut Cursor::new(b"running 1 test\n".to_vec())).expect_err("no magic");

    assert!(matches!(error, ReadError::Ended), "{error:?}");
}

/// Only output before the magic is skipped. Text after it is read as a
/// frame and fails.
#[test]
fn text_after_the_magic_is_no_frame() {
    let mut stream = after(b"", b"test helper ... ok\n");
    skip_to_magic(&mut stream).expect("the magic is found");

    assert!(read_frame(&mut stream, 1024).is_err());
}

// ---- The handshake ------------------------------------------

#[test]
fn hello_starts_with_variant_zero_and_the_protocol() {
    let hello = hello_of::<Text>(&"identity".to_owned());

    assert_eq!(hello[..2], [0, 3]);
}

#[test]
fn a_hello_with_the_expected_protocol_and_identity_passes() {
    let identity = "engine-1".to_owned();

    assert_eq!(
        check_hello::<Text>(&hello_of::<Text>(&identity), &identity),
        Ok(())
    );
}

#[test]
fn another_identity_is_a_mismatch_that_names_both() {
    let found = check_hello::<Text>(
        &hello_of::<Text>(&"engine-2".to_owned()),
        &"engine-1".to_owned(),
    );

    assert_eq!(
        found,
        Err(Mismatch {
            protocol: Some(3),
            identity: "\"engine-2\", this app expects \"engine-1\"".to_owned(),
        })
    );
}

/// The case an update makes: the bundle holds a newer helper whose
/// identity has another shape, and the old app still runs.
#[test]
fn another_protocol_is_a_mismatch_even_when_the_identity_cannot_be_read() {
    let found = check_hello::<Text>(&hello_of::<NumberedText>(&(1, 2)), &"engine-1".to_owned());

    assert_eq!(
        found.expect_err("protocol 4").protocol,
        Some(4),
        "the protocol is read"
    );
}

#[test]
fn an_undecodable_identity_of_the_same_protocol_is_a_mismatch() {
    let found = check_hello::<Text>(
        &hello_of::<MisnumberedText>(&(u64::MAX, 2)),
        &"engine-1".to_owned(),
    );

    let mismatch = found.expect_err("the identity is no string");
    assert_eq!(mismatch.protocol, Some(3));
    assert!(
        mismatch.identity.starts_with("unreadable identity"),
        "{mismatch:?}"
    );
}

#[test]
fn a_first_frame_that_is_no_hello_is_a_mismatch() {
    let request = encode(&FrameRef::<Text>::Request(&"early".to_owned())).expect("encodes");

    let mismatch = check_hello::<Text>(&request, &"engine-1".to_owned()).expect_err("a request");

    assert_eq!(mismatch.protocol, None);
}

#[test]
fn an_unreadable_hello_is_a_mismatch() {
    let mismatch =
        check_hello::<Text>(&[0xff], &"engine-1".to_owned()).expect_err("no varint pair");

    assert_eq!(mismatch.protocol, None);
    assert!(
        mismatch.identity.starts_with("unreadable handshake"),
        "{mismatch:?}"
    );
}
