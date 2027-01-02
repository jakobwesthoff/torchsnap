// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Collection of log records for the dev console, held only while the
//! console setting is on (ADR 0037).

mod collector;
mod detail;
mod file_fields;
mod file_limit;
mod file_text;
mod log;
mod log_crate;
mod record;
mod redact;
mod stack;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod thread;
mod view;

pub use collector::{Batch, Closed, Collector, FileRecord, Limits, STUCK_THRESHOLD, Subscription};
pub use detail::{Detail, DetailBody, MAX_DETAIL_NAME_BYTES, MAX_DETAIL_TEXT_BYTES, MAX_DETAILS};
pub use file_fields::{
    MAX_FILE_FIELD_BYTES, MAX_TRAP_FIELD_BYTES, file_duration, file_fields, file_key, file_threads,
};
pub use file_limit::{
    FILE_LINES_PER_WINDOW, FILE_RETAINED_BYTES, FILE_WINDOW, LINE_OVERHEAD,
    MAX_FILE_BYTES_PER_WINDOW, line_cost,
};
pub use file_text::{MAX_FILE_PRECUT_BYTES, file_text};
pub use log::{LOG_STACK_ANCHOR, Log, Operation};
pub use log_crate::{GADGET_KEY, KeyValues, THREAD_KEY, record_key_values};
pub use record::{
    FIELDS_LEFT_OUT_KEY, Level, MAX_KEY_BYTES, MAX_MESSAGE_BYTES, MAX_TEXT_VALUE_BYTES, OpId,
    Origin, Record, ToValue, Value, cut_middle, format_duration,
};
pub use redact::urls_without_secrets;
pub use stack::{
    CaptureBudget, MAX_ERROR_CAPTURES_PER_SECOND, MAX_WARN_CAPTURES_PER_SECOND, SecondWindow, Stack,
};
pub use thread::{MAX_THREAD_ID_BYTES, ThreadKey, ThreadKind};
pub use view::{Applied, MAX_ROWS, Row, Source, View};
