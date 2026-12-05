// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use httpmock::Method::GET;
use httpmock::MockServer;

use super::*;

type ProgressCall = (u64, Option<u64>);

/// Feeds `reader` through a [`CappedBody`] in 64 KiB chunks, as the
/// network delivers it.
fn read_capped(
    reader: &mut dyn std::io::Read,
    content_length: Option<u64>,
    limit: u64,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, DownloadError> {
    let mut body = CappedBody::new(content_length, limit)?;
    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut chunk).unwrap();
        if read == 0 {
            return body.finish();
        }
        body.push(&chunk[..read], Duration::ZERO, progress)?;
    }
}

fn get(
    downloader: &HttpDownloader,
    url: &str,
    accept: &str,
    limit: u64,
) -> (Result<Response, DownloadError>, Vec<ProgressCall>) {
    let mut seen = Vec::new();
    let result = downloader.get(
        &Url::parse(url).unwrap(),
        accept,
        limit,
        &mut |done, total| seen.push((done, total)),
    );
    (result, seen)
}

// =========================================================
// The capped read
// =========================================================

#[test]
fn reads_a_body_within_the_limit_and_reports_progress() {
    let data = vec![7_u8; 100_000];
    let mut seen = Vec::new();
    let body = read_capped(
        &mut data.as_slice(),
        Some(100_000),
        200_000,
        &mut |done, total| seen.push((done, total)),
    )
    .unwrap();
    assert_eq!(body, data);
    assert_eq!(seen.last(), Some(&(100_000, Some(100_000))));
    assert!(seen.windows(2).all(|pair| pair[0].0 < pair[1].0));
}

#[test]
fn a_body_of_exactly_the_limit_passes() {
    let data = vec![1_u8; 4096];
    let body = read_capped(&mut data.as_slice(), None, 4096, &mut |_, _| {}).unwrap();
    assert_eq!(body.len(), 4096);
}

#[test]
fn a_streamed_body_beyond_the_limit_fails() {
    let data = vec![1_u8; 4097];
    assert!(matches!(
        read_capped(&mut data.as_slice(), None, 4096, &mut |_, _| {}),
        Err(DownloadError::TooLarge { limit: 4096 })
    ));
}

#[test]
fn an_announced_length_beyond_the_limit_fails_before_reading() {
    let mut never_read = std::io::Read::take(std::io::repeat(0), u64::MAX);
    assert!(matches!(
        read_capped(&mut never_read, Some(5000), 4096, &mut |_, _| {
            panic!("nothing is read")
        }),
        Err(DownloadError::TooLarge { limit: 4096 })
    ));
}

#[test]
fn a_download_below_the_minimum_throughput_fails_after_the_grace_period() {
    let mut body = CappedBody::new(None, 1024 * 1024).unwrap();
    let chunk = [0_u8; 1024];
    body.push(&chunk, THROUGHPUT_GRACE, &mut |_, _| {})
        .expect("slow, but within the grace period");
    let late = THROUGHPUT_GRACE + Duration::from_secs(1);
    assert!(
        matches!(
            body.push(&chunk, late, &mut |_, _| {}),
            Err(DownloadError::Transport(_))
        ),
        "2 KiB in over two minutes is below the floor"
    );
}

#[test]
fn a_download_at_the_minimum_throughput_goes_on() {
    let seconds = THROUGHPUT_GRACE.as_secs() * 2;
    let mut body = CappedBody::new(None, u64::MAX).unwrap();
    let chunk = vec![0_u8; (MIN_THROUGHPUT * seconds) as usize];
    body.push(&chunk, Duration::from_secs(seconds), &mut |_, _| {})
        .expect("a download at the floor goes on");
}

#[test]
fn a_body_shorter_than_announced_fails() {
    let data = vec![1_u8; 10];
    assert!(matches!(
        read_capped(&mut data.as_slice(), Some(20), 4096, &mut |_, _| {}),
        Err(DownloadError::Transport(_))
    ));
}

// =========================================================
// HTTP against a local server
// =========================================================

#[test]
fn fetches_a_body_with_the_accept_header() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/feed")
            .header("accept", "application/json");
        then.status(200).body("{\"version\":\"0.17.0\"}");
    });
    let (result, seen) = get(
        &HttpDownloader::new(true),
        &server.url("/feed"),
        "application/json",
        1024,
    );
    mock.assert();
    let response = result.unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"{\"version\":\"0.17.0\"}");
    assert_eq!(seen.last().map(|(done, _)| *done), Some(20));
}

#[test]
fn no_content_is_a_response_not_an_error() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(204);
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/feed"),
        "*/*",
        1024,
    );
    assert_eq!(
        result.expect("a 204 is a success"),
        Response {
            status: 204,
            body: Vec::new()
        }
    );
}

#[test]
fn an_error_status_is_an_error() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(404).body("not here");
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/feed"),
        "*/*",
        1024,
    );
    assert!(
        matches!(result, Err(DownloadError::Status(404))),
        "{result:?}"
    );
}

#[test]
fn follows_redirects() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/download");
        then.status(302)
            .header("location", server.url("/cdn/archive"));
    });
    server.mock(|when, then| {
        when.method(GET).path("/cdn/archive");
        then.status(200).body("archive");
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/download"),
        "application/octet-stream",
        1024,
    );
    assert_eq!(result.unwrap().body, b"archive");
}

/// With local http allowed, a local feed may still not send the
/// client on to plain http anywhere else.
#[test]
fn a_redirect_from_local_http_to_another_http_host_is_refused() {
    let server = MockServer::start();
    let elsewhere = server.url("/cdn/archive").replace("127.0.0.1", "localhost");
    server.mock(|when, then| {
        when.method(GET).path("/download");
        then.status(302).header("location", &elsewhere);
    });
    let cdn = server.mock(|when, then| {
        when.method(GET).path("/cdn/archive");
        then.status(200).body("archive");
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/download"),
        "application/octet-stream",
        1024,
    );
    assert!(
        matches!(result, Err(DownloadError::Transport(_))),
        "{result:?}"
    );
    cdn.assert_calls(0);
}

#[test]
fn a_response_beyond_the_limit_fails() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/archive");
        then.status(200).body(vec![0_u8; 2048]);
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/archive"),
        "*/*",
        1024,
    );
    assert!(
        matches!(result, Err(DownloadError::TooLarge { limit: 1024 })),
        "{result:?}"
    );
}

#[test]
fn a_refused_connection_keeps_the_transport_error_as_its_source() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("an ephemeral port is free")
        .local_addr()
        .expect("a bound socket has an address")
        .port();
    let (result, _) = get(
        &HttpDownloader::new(true),
        &format!("http://127.0.0.1:{port}/feed"),
        "*/*",
        1024,
    );
    let error = result.expect_err("nothing listens on the port any more");
    assert!(
        torchsnap_core::error::find_source::<reqwest::Error>(&error).is_some(),
        "{}",
        torchsnap_core::error::Chain(&error)
    );
}

#[test]
fn https_only_refuses_a_plain_http_url() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200).body("{}");
    });
    let (result, _) = get(
        &HttpDownloader::new(false),
        &server.url("/feed"),
        "*/*",
        1024,
    );
    assert!(
        matches!(result, Err(DownloadError::Transport(_))),
        "{result:?}"
    );
    mock.assert_calls(0);
}

#[test]
fn local_http_allows_only_127_0_0_1() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200).body("{}");
    });
    let (result, _) = get(
        &HttpDownloader::new(true),
        &server.url("/feed").replace("127.0.0.1", "localhost"),
        "*/*",
        1024,
    );
    assert!(
        matches!(result, Err(DownloadError::Transport(_))),
        "{result:?}"
    );
    mock.assert_calls(0);
}
