// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use super::*;
use crate::handler::{ControlError, Handler};
use crate::host::testing::MockControlHost;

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

/// Answers once the test says so, as `run` does when its action ends.
struct HeldHandler {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Handler for HeldHandler {
    fn handle(&self, _params: Value, _host: &dyn ControlHost) -> Result<Value, ControlError> {
        self.started.send(()).expect("the test waits");
        self.release
            .lock()
            .expect("not poisoned")
            .recv_timeout(Duration::from_secs(5))
            .expect("the test releases the handler");
        Ok(Value::Null)
    }
}

#[tokio::test]
async fn a_client_that_hangs_up_during_a_request_leaves_nothing_behind() {
    let (started, has_started) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let mut registry = HandlerRegistry::new();
    registry.register(
        "held",
        HeldHandler {
            started,
            release: std::sync::Mutex::new(released),
        },
    );
    let host = Arc::new(MockControlHost::default());
    let (mut client, server_end) = tokio::net::UnixStream::pair().expect("a pair of sockets");
    let (_shutdown, stays_up) = tokio_watch::channel(false);
    let connection = tokio::spawn(handle_connection(
        server_end,
        Arc::new(registry),
        host.clone(),
        stays_up,
    ));
    client
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"held\"}\n")
        .await
        .expect("request is sent");
    torchsnap_base::runtime::spawn_blocking(move || {
        has_started.recv_timeout(Duration::from_secs(5))
    })
    .await
    .expect("the wait does not panic")
    .expect("the handler runs");

    drop(client);
    release.send(()).expect("the handler waits");

    tokio::time::timeout(Duration::from_secs(5), connection)
        .await
        .expect("the connection ends")
        .expect("it does not panic");
    assert_eq!(Arc::strong_count(&host), 1, "nobody holds the host");
}
