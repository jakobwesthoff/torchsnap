// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Collection of log records for the dev console, held only while the
//! console setting is on (ADR 0084).

mod collector;
mod detail;
mod file_limit;
mod file_text;
mod log;
mod log_crate;
mod record;
mod stack;
mod start;
mod view;

pub use collector::{
    Batch, Closed, Collector, FileRecord, Limits, RingLimits, STUCK_AFTER, Subscription,
};
pub use detail::{Detail, DetailBody, MAX_DETAIL_NAME_BYTES, MAX_DETAIL_TEXT_BYTES, MAX_DETAILS};
pub use file_limit::{FILE_BYTES_PER_WINDOW, FILE_LINES_PER_WINDOW, FILE_WINDOW};
pub use file_text::{FILE_PRECUT_BYTES, file_text};
pub use log::{Log, Operation};
pub use log_crate::GADGET_KEY;
pub use record::{
    LOGGED_FIELDS, Level, MAX_FIELDS, MAX_KEY_BYTES, MAX_MESSAGE_BYTES, MAX_TEXT_VALUE_BYTES, OpId,
    Origin, Record, ToValue, Value, cut_middle, format_duration,
};
pub use stack::{
    CaptureBudget, ERROR_CAPTURES_PER_SECOND, SecondWindow, Stack, WARN_CAPTURES_PER_SECOND,
};
pub use start::{SETTING_KEY, start};
pub use view::{Applied, MAX_ROWS, Row, Source, View};
