// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP downloads with a size cap.
//!
//! The engine fetches the feed and the archive through [`Downloader`],
//! so its tests run on a fake without a network. [`HttpDownloader`] is
//! the real one: blocking `ureq` with rustls and the macOS certificate
//! store, redirects followed (GitHub release downloads redirect to a
//! CDN).
//!
//! A body is read into memory, as the Tauri updater does, and the read
//! stops at a caller-given limit: an announced `Content-Length` above it
//! fails before anything is read, a longer stream fails once it passes
//! it.

use std::fmt;
use std::io::{self, Read};
use std::time::Duration;

use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);
const CHUNK_BYTES: usize = 64 * 1024;

/// A successful (2xx) response. 204 arrives here with an empty body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// No response: DNS, connection, TLS, a refused plain-http URL, a
    /// body cut short.
    Transport(String),
    /// A response with a status outside 2xx.
    Status(u16),
    TooLarge {
        limit: u64,
    },
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(detail) => f.write_str(detail),
            Self::Status(status) => write!(f, "the server answered with status {status}"),
            Self::TooLarge { limit } => write!(f, "the response is larger than {limit} bytes"),
        }
    }
}

impl std::error::Error for DownloadError {}

pub trait Downloader: Send + Sync {
    /// GETs `url` with `Accept: <accept>` and returns at most `limit`
    /// body bytes. `progress` receives the bytes read so far and the
    /// announced length.
    fn get(
        &self,
        url: &Url,
        accept: &str,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Response, DownloadError>;
}

pub struct HttpDownloader {
    agent: ureq::Agent,
}

impl HttpDownloader {
    /// With `https_only`, every request and every redirect target must
    /// be https.
    pub fn new(https_only: bool) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .http_status_as_error(false)
            .tls_config(tls)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(RESPONSE_TIMEOUT))
            .user_agent("Torchsnap updater")
            .build()
            .new_agent();
        Self { agent }
    }
}

impl Downloader for HttpDownloader {
    fn get(
        &self,
        url: &Url,
        accept: &str,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Response, DownloadError> {
        let response = self
            .agent
            .get(url.as_str())
            .header("Accept", accept)
            .call()
            .map_err(|error| DownloadError::Transport(error.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(DownloadError::Status(status));
        }
        let body = response.into_body();
        let content_length = body.content_length();
        let body = read_capped(&mut body.into_reader(), content_length, limit, progress)?;
        Ok(Response { status, body })
    }
}

fn read_capped(
    reader: &mut dyn Read,
    content_length: Option<u64>,
    limit: u64,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, DownloadError> {
    if content_length.is_some_and(|length| length > limit) {
        return Err(DownloadError::TooLarge { limit });
    }
    let mut body = Vec::new();
    let mut chunk = vec![0_u8; CHUNK_BYTES];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(DownloadError::Transport(error.to_string())),
        };
        if body.len() as u64 + read as u64 > limit {
            return Err(DownloadError::TooLarge { limit });
        }
        body.extend_from_slice(&chunk[..read]);
        progress(body.len() as u64, content_length);
    }
    // `ureq` reports a connection closed early when it knows the
    // length; this covers readers that do not.
    if content_length.is_some_and(|length| length != body.len() as u64) {
        return Err(DownloadError::Transport(format!(
            "the body ended after {} of {} bytes",
            body.len(),
            content_length.unwrap_or_default()
        )));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use httpmock::Method::GET;
    use httpmock::MockServer;

    use super::*;

    type ProgressCall = (u64, Option<u64>);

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
        assert_eq!(
            read_capped(&mut data.as_slice(), None, 4096, &mut |_, _| {}),
            Err(DownloadError::TooLarge { limit: 4096 })
        );
    }

    #[test]
    fn an_announced_length_beyond_the_limit_fails_before_reading() {
        let mut never_read = std::io::repeat(0).take(u64::MAX);
        assert_eq!(
            read_capped(&mut never_read, Some(5000), 4096, &mut |_, _| {
                panic!("nothing is read")
            }),
            Err(DownloadError::TooLarge { limit: 4096 })
        );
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
            &HttpDownloader::new(false),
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
            &HttpDownloader::new(false),
            &server.url("/feed"),
            "*/*",
            1024,
        );
        assert_eq!(
            result,
            Ok(Response {
                status: 204,
                body: Vec::new()
            })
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
            &HttpDownloader::new(false),
            &server.url("/feed"),
            "*/*",
            1024,
        );
        assert_eq!(result, Err(DownloadError::Status(404)));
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
            &HttpDownloader::new(false),
            &server.url("/download"),
            "application/octet-stream",
            1024,
        );
        assert_eq!(result.unwrap().body, b"archive");
    }

    #[test]
    fn a_response_beyond_the_limit_fails() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/archive");
            then.status(200).body(vec![0_u8; 2048]);
        });
        let (result, _) = get(
            &HttpDownloader::new(false),
            &server.url("/archive"),
            "*/*",
            1024,
        );
        assert_eq!(result, Err(DownloadError::TooLarge { limit: 1024 }));
    }

    #[test]
    fn https_only_refuses_a_plain_http_url() {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(GET).path("/feed");
            then.status(200).body("{}");
        });
        let (result, _) = get(
            &HttpDownloader::new(true),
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
}
