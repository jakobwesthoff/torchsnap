// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

async fn read_all(input: &[u8]) -> Vec<std::io::Result<RequestLine>> {
    let mut reader = tokio::io::BufReader::new(input);
    let mut lines = Vec::new();
    loop {
        let next = read_request_line(&mut reader).await;
        let done = !matches!(next, Ok(RequestLine::Line(_)));
        lines.push(next);
        if done {
            return lines;
        }
    }
}

#[tokio::test]
async fn reads_newline_delimited_requests_until_eof() {
    let lines = read_all(b"{\"a\":1}\n{\"b\":2}").await;
    let lines: Vec<RequestLine> = lines.into_iter().map(|l| l.expect("read")).collect();
    assert_eq!(
        lines,
        vec![
            RequestLine::Line("{\"a\":1}\n".into()),
            RequestLine::Line("{\"b\":2}".into()),
            RequestLine::Eof,
        ]
    );
}

#[tokio::test]
async fn accepts_a_request_of_exactly_the_limit() {
    let mut input = vec![b'x'; MAX_REQUEST_BYTES];
    input.push(b'\n');
    let lines = read_all(&input).await;
    assert!(matches!(&lines[0], Ok(RequestLine::Line(l)) if l.len() == MAX_REQUEST_BYTES + 1));
}

// A client that never sends a newline, or one huge line, must not
// grow the host's buffer without bound.
#[tokio::test]
async fn stops_at_an_oversized_request() {
    let input = vec![b'x'; MAX_REQUEST_BYTES + 2];
    let lines = read_all(&input).await;
    assert!(
        matches!(lines[0], Ok(RequestLine::TooLong { .. })),
        "{:?}",
        lines[0]
    );
    assert_eq!(lines.len(), 1);
}

// A client that streams bytes forever without a newline: the read
// must end after the limit instead of buffering the whole stream.
#[tokio::test]
async fn stops_reading_an_endless_line_at_the_limit() {
    let mut reader = tokio::io::BufReader::new(tokio::io::repeat(b'x'));
    let line = read_request_line(&mut reader).await.expect("read");
    assert!(matches!(line, RequestLine::TooLong { .. }));
}

#[tokio::test]
async fn stops_at_an_oversized_line_followed_by_more() {
    let mut input = vec![b'x'; MAX_REQUEST_BYTES + 1];
    input.extend_from_slice(b"\n{}\n");
    let lines = read_all(&input).await;
    assert!(
        matches!(lines[0], Ok(RequestLine::TooLong { .. })),
        "{:?}",
        lines[0]
    );
}

#[tokio::test]
async fn rejects_invalid_utf8() {
    let lines = read_all(b"\xff\xfe\n").await;
    assert!(lines[0].is_err());
}
