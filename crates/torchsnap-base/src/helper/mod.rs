// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helper processes: work the app hands to a child process of its own,
//! such as compiling a gadget component, so that the memory, the crashes
//! and the hangs of that work stay out of the app.
//!
//! Each kind of helper is a type that implements [`Helper`], with an
//! executable of its own, `torchsnap-helper-<NAME>`, whose `main` calls
//! [`serve()`]. The app starts it with [`Supervisor::start`], sends requests
//! with [`Supervisor::call`] and ends it with [`Supervisor::close`].
//!
//! The two sides talk over the child's stdio. The helper writes a magic
//! sequence, then a `Hello` frame with its protocol and identity, then one
//! answer frame per request. A frame is a `u32` length, little-endian, and
//! a postcard payload. Each request frame and each answer frame is
//! followed by a payload section of raw bytes: a `u64` length,
//! little-endian, and that many bytes, none for a message without payload.
//! Both sides stream payloads as [`Payload`] readers, so neither has to
//! hold a whole one; the app never does. Stderr carries the helper's
//! diagnostics. A helper ends when its stdin closes, which also happens
//! when the app dies.
//!
//! This module holds the mechanism. The deadlines, the frame limits, what
//! a failure means and the texts a user reads belong to the caller.

use std::fmt::Debug;
use std::io::{self, Read};

use serde::Serialize;
use serde::de::DeserializeOwned;

mod program;
mod serve;
mod supervisor;
mod wire;

pub use program::{Program, executable_name};
pub use serve::{Serve, serve};
#[cfg(any(test, feature = "test-support"))]
pub use serve::{serve_test_entry, without_core_dumps};
pub use supervisor::{
    CallError, Ended, HELLO_LIMIT, Killer, Limits, STDERR_TAIL, StartError, Supervisor,
};

/// One kind of helper: its name, its protocol and its messages.
pub trait Helper: 'static {
    /// The row of `packaging/helpers.toml` and the executable's suffix:
    /// `torchsnap-helper-<NAME>`.
    const NAME: &'static str;
    /// Bumped when the messages change. `Hello` carries it first and apart
    /// from [`Helper::Identity`], so an app reads the protocol of a helper
    /// of any version and reports another one as a mismatch, not as a
    /// frame it cannot decode.
    const PROTOCOL: u32;
    /// What app and helper must agree on beyond the protocol, such as the
    /// compiler's engine hash. The handshake compares it for equality.
    type Identity: Serialize + DeserializeOwned + PartialEq + Debug + Send;
    type Request: Serialize + DeserializeOwned + Send;
    type Answer: Serialize + DeserializeOwned + Send;
}

/// A request the helper could not serve. The helper lives on and takes
/// the next request.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[error("{text}")]
pub struct Failure {
    /// One value of the kind's own error enum.
    pub code: u16,
    /// The error's own message, without its causes.
    pub text: String,
    /// What caused it, for the log.
    #[source]
    pub cause: Option<FailureCause>,
}

/// The causes below a [`Failure`], joined to one text, as an error cannot
/// cross to the other process.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[error("{0}")]
pub struct FailureCause(pub String);

/// The raw bytes a request or an answer carries besides its message: a
/// reader that yields exactly `length` bytes. The wire states the length
/// before the bytes, so it is known up front; a reader that ends before it
/// fails the call.
pub struct Payload<'a> {
    pub reader: Box<dyn Read + 'a>,
    pub length: u64,
}

impl<'a> Payload<'a> {
    pub fn new(reader: impl Read + 'a, length: u64) -> Self {
        Self {
            reader: Box::new(reader),
            length,
        }
    }

    /// No bytes, for a message that carries none.
    pub fn empty() -> Self {
        Self::new(io::empty(), 0)
    }
}

impl Debug for Payload<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Payload")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}
