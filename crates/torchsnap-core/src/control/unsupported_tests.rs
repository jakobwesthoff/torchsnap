// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::host::testing::MockControlHost;
use super::*;

#[test]
fn starting_the_server_fails_as_unsupported() {
    let host: Arc<dyn ControlHost> = Arc::new(MockControlHost::default());
    let mut server = ControlServer::new(Arc::new(HandlerRegistry::new()));

    let error = server.start(&host).expect_err("no sockets to bind");

    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(error.to_string().contains("Unix domain sockets"));
}

#[test]
fn stopping_a_server_that_never_started_does_nothing() {
    let mut server = ControlServer::new(Arc::new(HandlerRegistry::new()));

    server.stop();
}
