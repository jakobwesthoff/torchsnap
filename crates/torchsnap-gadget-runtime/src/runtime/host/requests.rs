// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Requests host import
//
// A gadget starts a request, which the grant of its manifest is
// checked against before an id exists, and takes the outcome later.
// The work runs in the instance's request table. What a call may do
// with requests depends on the export it runs in (`RequestAccess`).
// =========================================================

use std::sync::Arc;
use std::time::Duration;

use crate::bindings::torchsnap::host::requests::{Host, RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, RequestOwner, RequestTable, StartRefusal, Stop, Work};

/// The shortest sleep: a timer below it would only add load.
const MIN_SLEEP_MS: u32 = 50;

/// How the table's refusal to take another request reaches the gadget.
pub(super) fn busy(refusal: StartRefusal) -> StartError {
    StartError::Busy(refusal.to_string())
}

impl GadgetState {
    /// The table and the owner of the request, when the running call may
    /// start one.
    pub(super) fn table_for_start(&self) -> Result<(Arc<RequestTable>, RequestOwner), StartError> {
        let (true, Some(owner)) = (self.request_access.start, self.current_owner) else {
            return Err(StartError::NotInCall);
        };
        let table = self.requests.clone().ok_or_else(|| {
            StartError::Other("requests are not available for this gadget".to_owned())
        })?;
        Ok((table, owner))
    }

    /// Starts `work` in `table` for the running call and notes the id it got,
    /// so the call's record can name the request.
    pub(super) fn start_request(
        &mut self,
        table: &RequestTable,
        work: Work,
        owner: RequestOwner,
    ) -> Result<RequestId, StartError> {
        let id = table.start(work, self.call_stamp, owner).map_err(busy)?;
        self.started_requests.push(id);
        Ok(id)
    }

    pub(super) fn table_for_take(&self) -> Option<&Arc<RequestTable>> {
        self.request_access
            .take
            .then_some(self.requests.as_ref())
            .flatten()
    }
}

impl Host for GadgetState {
    fn start_sleep(&mut self, duration_ms: u32) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let wait = Duration::from_millis(u64::from(duration_ms.max(MIN_SLEEP_MS)));
        let work = Work {
            kind: Kind::Sleep,
            future: Box::pin(async move {
                tokio::time::sleep(wait).await;
                Outcome::Slept
            }),
            stop: Stop::Drop,
        };
        self.start_request(&table, work, owner)
    }

    fn cancel(&mut self, request: RequestId) {
        if !self.request_access.cancel {
            return;
        }
        if let Some(table) = &self.requests {
            table.cancel(request);
        }
    }
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
