// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Requests host import
//
// The WIT package declares the interface, so the linker needs an
// implementation for every gadget. Until the request table is wired
// in, no request starts and no outcome exists.
// =========================================================

use crate::wasm::bindings::torchsnap::host::command_types::{
    CommandError, CommandOptions, CommandResult,
};
use crate::wasm::bindings::torchsnap::host::http_types::{HttpError, HttpRequest, HttpResponse};
use crate::wasm::bindings::torchsnap::host::requests::{Host, RequestId};
use crate::wasm::bindings::torchsnap::host::website_metadata::{
    LookupResult, WebsiteMetadataError,
};

use super::super::GadgetState;

const NOT_WIRED: &str = "requests are not wired yet";

impl Host for GadgetState {
    fn start_http(&mut self, _request: HttpRequest) -> Result<RequestId, String> {
        Err(NOT_WIRED.to_owned())
    }

    fn start_command(
        &mut self,
        _binary: String,
        _options: CommandOptions,
    ) -> Result<RequestId, String> {
        Err(NOT_WIRED.to_owned())
    }

    fn start_metadata(&mut self, _domain: String) -> Result<RequestId, String> {
        Err(NOT_WIRED.to_owned())
    }

    fn start_sleep(&mut self, _milliseconds: u32) -> Result<RequestId, String> {
        Err(NOT_WIRED.to_owned())
    }

    fn cancel(&mut self, _request: RequestId) {}

    fn take_http(&mut self, _request: RequestId) -> Option<Result<HttpResponse, HttpError>> {
        None
    }

    fn take_command(&mut self, _request: RequestId) -> Option<Result<CommandResult, CommandError>> {
        None
    }

    fn take_metadata(
        &mut self,
        _request: RequestId,
    ) -> Option<Result<LookupResult, WebsiteMetadataError>> {
        None
    }
}
