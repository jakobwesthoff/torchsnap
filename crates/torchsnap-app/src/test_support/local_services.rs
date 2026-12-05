// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The network services the docs pictures' gadgets talk to, answered from
//! the loopback interface.
//!
//! A gadget's HTTP and website lookups go through the host's real clients,
//! so the picture of a gadget that reads the network needs a server to read
//! from, and no connection to a real one. There are two: the pages the
//! website metadata service fetches ([`Site`]), and the local API of
//! ZeroTier's daemon ([`ZeroTierService`]).

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context as _;

/// How long a connection may stay silent before the server drops it.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// A request as far as the services here read it.
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    /// The value of the header `name`, which HTTP spells in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    fn of(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            content_type,
            body: body.into(),
        }
    }

    fn not_found() -> Self {
        Self::of(404, "text/plain", "not found")
    }
}

/// A server on the loopback interface that answers every request with what
/// its handler says. It stops when it is dropped.
pub struct Server {
    port: u16,
    stopping: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Serves on `port`, or on a free one for port 0. An error says that
    /// the port is taken, which is the one thing a caller can do something
    /// about.
    pub fn on(
        port: u16,
        handler: impl Fn(&Request) -> Response + Send + 'static,
    ) -> anyhow::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .with_context(|| {
                format!("listen on 127.0.0.1:{port}, which another program may be using")
            })?;
        let port = listener
            .local_addr()
            .context("read the port the server listens on")?
            .port();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stopping);
        let thread = std::thread::spawn(move || {
            for connection in listener.incoming() {
                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }
                // A connection that breaks affects that one request.
                if let Ok(connection) = connection {
                    serve(connection, &handler);
                }
            }
        });
        Ok(Self {
            port,
            stopping,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // The accept loop wakes for a connection and sees the flag. If the
        // thread is gone the connect fails, which is the same end. Joining
        // the thread waits for the listener to close, so the port is free
        // when the drop returns.
        drop(TcpStream::connect(SocketAddr::from((
            Ipv4Addr::LOCALHOST,
            self.port,
        ))));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Reads one request from `connection`, writes the handler's answer and
/// closes the connection.
fn serve(connection: TcpStream, handler: &impl Fn(&Request) -> Response) {
    drop(connection.set_read_timeout(Some(READ_TIMEOUT)));
    let Ok(mut writer) = connection.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(connection);
    let Some(request) = read_request(&mut reader) else {
        return;
    };
    let response = handler(&request);
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len(),
    );
    // A client that left before the answer is not an error of the server.
    drop(writer.write_all(head.as_bytes()));
    drop(writer.write_all(&response.body));
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        401 => "Unauthorized",
        _ => "Not Found",
    }
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    let mut content_length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse().unwrap_or(0);
        }
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    // The body is read so the client's write completes. The gadgets here
    // send small ones, and nothing of it is used.
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
    })
}

// =========================================================
// The pages of websites
// =========================================================

/// The icon of torchsnap.app. A copy of `web/public/favicon-32.png` of the
/// torchsnap-web repository, the project's own artwork, taken on 2026-12-04.
pub const TORCHSNAP_FAVICON: &[u8] = include_bytes!("fixtures/torchsnap-favicon-32.png");

/// One website: the page the metadata service reads its title from and the
/// icon the page names.
pub struct Page {
    pub domain: &'static str,
    pub title: &'static str,
    pub favicon_png: &'static [u8],
}

/// The pages of the websites a picture's gadgets look up. A domain that is
/// not here is not found, which the service reads as a site without a title
/// and without an icon.
pub struct Site {
    server: Server,
}

impl Site {
    pub fn serve(pages: Vec<Page>) -> anyhow::Result<Self> {
        let server = Server::on(0, move |request| answer(&pages, request))?;
        Ok(Self { server })
    }

    /// The address the metadata service fetches `path` of `domain` from, in
    /// place of `https://<domain><path>`.
    pub fn url_for(&self, domain: &str, path: &str) -> String {
        format!("http://127.0.0.1:{}/{domain}{path}", self.server.port())
    }
}

/// The path of the icon a page names.
const FAVICON_PATH: &str = "/favicon.png";

fn answer(pages: &[Page], request: &Request) -> Response {
    let Some((domain, path)) = request
        .path
        .strip_prefix('/')
        .and_then(|rest| rest.split_once('/'))
    else {
        return Response::not_found();
    };
    let Some(page) = pages.iter().find(|page| page.domain == domain) else {
        return Response::not_found();
    };
    match format!("/{path}").as_str() {
        "/" => Response::of(
            200,
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><html><head><title>{}</title>\
                 <link rel=\"icon\" type=\"image/png\" href=\"/{domain}{FAVICON_PATH}\">\
                 </head><body></body></html>",
                page.title
            ),
        ),
        FAVICON_PATH => Response::of(200, "image/png", page.favicon_png),
        _ => Response::not_found(),
    }
}

// =========================================================
// ZeroTier's local service
// =========================================================

/// A network the made-up daemon is joined to.
pub struct Network {
    pub id: &'static str,
    pub name: &'static str,
    pub address: &'static str,
}

/// The local API of a ZeroTier daemon that is joined to made-up networks.
/// It answers the token check and the list of networks, as the daemon
/// does, to a request that carries a token. Any token will do: the gadget
/// reads the one of the machine it runs on when there is one, and that is
/// not a token of this daemon.
pub struct ZeroTierService {
    server: Server,
}

impl ZeroTierService {
    /// Listens on a free port, never the daemon's own: a machine that runs
    /// ZeroTier has that one taken. The gadget reaches the service because
    /// its HTTP capability sends the port its manifest names here
    /// (`Edge::LocalService`).
    pub fn start(networks: Vec<Network>) -> anyhow::Result<Self> {
        let server = Server::on(0, move |request| {
            if request.header("X-ZT1-Auth").is_none_or(str::is_empty) {
                return Response::of(401, "text/plain", "unauthorized");
            }
            match (request.method.as_str(), request.path.as_str()) {
                ("GET", "/status") => Response::of(
                    200,
                    "application/json",
                    r#"{"address":"7b3e9d2a41","online":true,"version":"1.14.2"}"#,
                ),
                ("GET", "/network") => {
                    Response::of(200, "application/json", networks_json(&networks))
                }
                _ => Response::not_found(),
            }
        })?;
        Ok(Self { server })
    }

    pub fn port(&self) -> u16 {
        self.server.port()
    }
}

/// The list of joined networks as the daemon writes it: each one connected
/// with an address of its own.
fn networks_json(networks: &[Network]) -> String {
    let entries: Vec<String> = networks
        .iter()
        .map(|network| {
            format!(
                r#"{{"id":"{}","name":"{}","status":"OK","type":"PRIVATE","mac":"b2:6f:3a:1c:90:de","portDeviceName":"feth1234","mtu":2800,"allowManaged":true,"allowGlobal":false,"allowDefault":false,"allowDNS":false,"assignedAddresses":["{}"],"routes":[]}}"#,
                network.id, network.name, network.address
            )
        })
        .collect();
    format!("[{}]", entries.join(","))
}

#[cfg(test)]
#[path = "local_services_tests.rs"]
mod tests;
