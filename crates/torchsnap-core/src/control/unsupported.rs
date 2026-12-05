// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The control server where there are no Unix domain sockets.
//!
//! The control channel is a JSON-RPC server on a Unix socket whose mode
//! and peer uid keep other users out. Windows has neither, and no other
//! transport is designed yet, so the server there refuses to start and
//! the reactor logs why. The module is compiled for tests on every host
//! so the refusal is tested where the suite runs.

use std::io;
use std::sync::Arc;

use super::ControlHost;
use super::handler::HandlerRegistry;

/// Stands in for the socket server of `super` on a platform without
/// Unix sockets.
pub(super) struct ControlServer;

impl ControlServer {
    pub(super) fn new(_registry: Arc<HandlerRegistry>) -> Self {
        Self
    }

    /// Always fails: there is no socket to bind.
    pub(super) fn start(&mut self, _host: &Arc<dyn ControlHost>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the control channel needs Unix domain sockets, which this platform lacks",
        ))
    }

    pub(super) fn stop(&mut self) {}
}

#[cfg(test)]
mod tests {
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
}
