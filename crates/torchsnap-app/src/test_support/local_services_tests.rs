// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// What a client reads back: the status and the body.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("the services answer UTF-8 text")
    }
}

/// One request to `port` on the loopback interface, with `headers`.
fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Answer {
    let mut connection =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("the service listens");
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    connection
        .write_all(request.as_bytes())
        .expect("the request is sent");
    let mut reply = Vec::new();
    connection
        .read_to_end(&mut reply)
        .expect("the service closes the connection after its answer");
    let split = reply
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("the answer has a head");
    let head = String::from_utf8_lossy(&reply[..split]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("the answer starts with a status");
    Answer {
        status,
        body: reply[split + 4..].to_vec(),
    }
}

// =========================================================
// The server
// =========================================================

#[test]
fn a_server_answers_each_request_with_what_its_handler_says() {
    let server = Server::on(0, |request| {
        Response::of(
            200,
            "text/plain",
            format!("{} {}", request.method, request.path),
        )
    })
    .expect("a free port is taken");

    let answer = get(server.port(), "/some/path", &[]);

    assert_eq!(
        (answer.status, answer.text()),
        (200, "GET /some/path".into())
    );
}

#[test]
fn a_request_header_is_found_in_any_case() {
    let server = Server::on(0, |request| {
        Response::of(
            200,
            "text/plain",
            request.header("x-zt1-auth").unwrap_or("none"),
        )
    })
    .expect("a free port is taken");

    let answer = get(server.port(), "/", &[("X-ZT1-Auth", "secret")]);

    assert_eq!(answer.text(), "secret");
}

#[test]
fn a_port_that_is_taken_is_named_in_the_error() {
    let first = Server::on(0, |_| Response::not_found()).expect("a free port is taken");

    let Err(error) = Server::on(first.port(), |_| Response::not_found()) else {
        panic!("a port in use cannot be taken twice");
    };

    let text = format!("{error:#}");
    assert!(
        text.contains(&format!("127.0.0.1:{}", first.port())) && text.contains("another program"),
        "{text}"
    );
}

#[test]
fn a_dropped_server_frees_its_port() {
    let server = Server::on(0, |_| Response::not_found()).expect("a free port is taken");
    let port = server.port();

    drop(server);

    Server::on(port, |_| Response::not_found())
        .expect("the port is free again once the server is gone");
}

// =========================================================
// The pages of websites
// =========================================================

fn site() -> Site {
    Site::serve(vec![Page {
        domain: "example.test",
        title: "An Example Title",
        favicon_png: b"png bytes",
    }])
    .expect("the site starts")
}

/// The port and path of `domain`'s `path` on the site, as the metadata
/// service requests it.
fn site_path(site: &Site, domain: &str, path: &str) -> (u16, String) {
    let url = site.url_for(domain, path);
    let rest = url
        .strip_prefix("http://127.0.0.1:")
        .expect("the url names the loopback interface");
    let (port, path) = rest.split_once('/').expect("the url has a path");
    (
        port.parse().expect("the url names the site's port"),
        format!("/{path}"),
    )
}

#[test]
fn a_page_tells_its_title_and_names_its_icon() {
    let site = site();
    let (port, path) = site_path(&site, "example.test", "/");

    let answer = get(port, &path, &[]);

    assert_eq!(answer.status, 200);
    let page = answer.text();
    assert!(page.contains("<title>An Example Title</title>"), "{page}");
    assert!(
        page.contains("href=\"/example.test/favicon.png\""),
        "{page}"
    );
}

#[test]
fn a_pages_icon_is_the_picture_it_was_given() {
    let site = site();
    let (port, path) = site_path(&site, "example.test", "/favicon.png");

    let answer = get(port, &path, &[]);

    assert_eq!((answer.status, answer.body), (200, b"png bytes".to_vec()));
}

#[test]
fn a_domain_without_a_page_is_not_found() {
    let site = site();
    let (port, path) = site_path(&site, "github.com", "/");

    assert_eq!(get(port, &path, &[]).status, 404);
}

#[test]
fn a_path_the_page_does_not_have_is_not_found() {
    let site = site();
    let (port, path) = site_path(&site, "example.test", "/favicon.ico");

    assert_eq!(get(port, &path, &[]).status, 404);
}

// =========================================================
// ZeroTier's local service
// =========================================================

fn daemon() -> ZeroTierService {
    ZeroTierService::start(vec![Network {
        id: "3f9a5c1e7b2d4086",
        name: "harbor-lab",
        address: "10.147.17.42/24",
    }])
    .expect("the service starts")
}

#[test]
fn the_daemon_refuses_a_request_without_its_token() {
    let service = daemon();

    let answer = get(service.port(), "/network", &[]);

    assert_eq!(answer.status, 401);
}

#[test]
fn the_daemon_refuses_a_request_with_an_empty_token() {
    let service = daemon();

    let answer = get(service.port(), "/network", &[("X-ZT1-Auth", "")]);

    assert_eq!(answer.status, 401);
}

#[test]
fn the_daemon_takes_any_token_the_gadget_found() {
    let service = daemon();

    let answer = get(
        service.port(),
        "/network",
        &[("X-ZT1-Auth", "a-token-of-the-machine")],
    );

    assert_eq!(answer.status, 200);
}

#[test]
fn the_daemon_lists_its_networks_to_a_request_with_the_token() {
    let service = daemon();

    let answer = get(
        service.port(),
        "/network",
        &[("X-ZT1-Auth", "made-up-token")],
    );

    assert_eq!(answer.status, 200);
    let networks: serde_json::Value =
        serde_json::from_slice(&answer.body).expect("the list is JSON");
    assert_eq!(networks[0]["id"], "3f9a5c1e7b2d4086");
    assert_eq!(networks[0]["name"], "harbor-lab");
    assert_eq!(networks[0]["status"], "OK");
    assert_eq!(networks[0]["assignedAddresses"][0], "10.147.17.42/24");
}

#[test]
fn the_daemon_answers_the_token_check() {
    let service = daemon();

    let answer = get(
        service.port(),
        "/status",
        &[("X-ZT1-Auth", "made-up-token")],
    );

    assert_eq!(answer.status, 200);
    let status: serde_json::Value = serde_json::from_slice(&answer.body).expect("status is JSON");
    assert_eq!(status["online"], true);
}

#[test]
fn the_daemon_knows_no_other_path() {
    let service = daemon();

    let answer = get(
        service.port(),
        "/controller",
        &[("X-ZT1-Auth", "made-up-token")],
    );

    assert_eq!(answer.status, 404);
}

#[test]
fn the_daemon_listens_on_a_free_port_and_never_on_the_one_zerotier_uses() {
    // Whether or not this machine runs ZeroTier, the service starts.
    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 9993));

    let service = daemon();

    assert_ne!(service.port(), 9993);
    drop(held);
}
