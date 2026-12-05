// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One module per host service, with the functions of the generated
//! import module answered from the state of this thread. The SDK
//! re-exports these in place of the generated imports while the
//! `testing` feature is on, so gadget code calls the same paths.
//!
//! Each module re-exports the generated types of its service and
//! defines the functions on top. A local definition shadows the glob
//! re-export, so the generated functions, which panic on a non-wasm
//! target, are never reachable through these modules.

use super::not_faked;
use super::state::{self, Opened};

pub mod logging {
    pub use crate::torchsnap::host::logging::*;

    use super::state::{self, LogRecord};

    pub fn enabled(level: Level) -> bool {
        state::with(|s| s.min_level.is_some_and(|min| level as u8 >= min as u8))
    }

    pub fn log(level: Level, message: &str, fields: &[Field], duration: Option<u64>) {
        state::with(|s| {
            s.logs.push(LogRecord {
                level,
                message: message.to_owned(),
                fields: fields.to_vec(),
                duration,
            });
        });
    }
}

pub mod clipboard {
    pub use crate::torchsnap::host::clipboard::*;

    use super::{not_faked, state};

    pub fn write_text(text: &str) -> Result<(), ClipboardError> {
        state::with(|s| {
            if s.clipboard_fails {
                return Err(ClipboardError::BackendFailure(not_faked(
                    "clipboard.write-text (the test switched it to fail)",
                )));
            }
            s.clipboard.push(text.to_owned());
            Ok(())
        })
    }
}

pub mod settings {

    use super::state;

    pub fn get(key: &str) -> Option<String> {
        state::with(|s| s.settings.get(key).cloned())
    }
}

pub mod frecency {
    pub use crate::torchsnap::host::frecency::*;

    use super::state;

    pub fn is_enabled() -> bool {
        state::with(|s| s.frecency_enabled)
    }

    pub fn top_items(limit: u32) -> Vec<FrecencyItem> {
        state::with(|s| {
            s.frecency_items
                .iter()
                .take(limit as usize)
                .cloned()
                .collect()
        })
    }
}

pub mod opener {
    pub use crate::torchsnap::host::opener::*;

    use super::{Opened, state};

    fn record(call: Opened) -> Result<(), OpenerError> {
        state::with(|s| {
            if s.opener_fails {
                return Err(OpenerError::BackendFailure(
                    "the test switched the opener to fail".to_owned(),
                ));
            }
            s.opened.push(call);
            Ok(())
        })
    }

    pub fn open_url(url: &str) -> Result<(), OpenerError> {
        record(Opened::Url(url.to_owned()))
    }

    pub fn open_path(path: &str) -> Result<(), OpenerError> {
        record(Opened::Path(path.to_owned()))
    }

    pub fn reveal_path(path: &str) -> Result<(), OpenerError> {
        record(Opened::Reveal(path.to_owned()))
    }
}

pub mod http {
    pub use crate::torchsnap::host::http_types::{HttpError, HttpRequest, HttpResponse};

    use super::{not_faked, state};

    /// Answers with the canned response registered for exactly this URL,
    /// else with the first one whose URL prefix matches, so `/network/{id}`
    /// is not answered with the body prepared for `/network`. A request
    /// nobody prepared an answer for is an `other` error.
    pub fn fetch(request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        state::with(|s| {
            s.http_requests.push(request.clone());
            let exact = s.http_responses.iter().find(|(url, _)| *url == request.url);
            let by_prefix = || {
                s.http_responses
                    .iter()
                    .find(|(prefix, _)| request.url.starts_with(prefix.as_str()))
            };
            exact
                .or_else(by_prefix)
                .map(|(_, response)| response.clone())
                .ok_or_else(|| HttpError::Other(not_faked(&format!("http.fetch {}", request.url))))
        })
    }
}

pub mod filesystem {
    pub use crate::torchsnap::host::filesystem::*;

    use super::state;

    pub fn read_file(path: &str) -> Result<Vec<u8>, FsError> {
        state::with(|s| s.files.get(path).cloned().ok_or(FsError::NotFound))
    }

    pub fn file_exists(path: &str) -> bool {
        state::with(|s| s.files.contains_key(path))
    }

    pub fn metadata(path: &str) -> Result<FileMetadata, FsError> {
        state::with(|s| {
            s.files
                .get(path)
                .map(|bytes| FileMetadata {
                    size: bytes.len() as u64,
                    modified_unix_ms: 0,
                    is_symlink: false,
                })
                .ok_or(FsError::NotFound)
        })
    }
}

pub mod assets {
    pub use crate::torchsnap::host::assets::*;

    use super::state;

    pub fn read(path: &str) -> Result<Vec<u8>, AssetsError> {
        state::with(|s| {
            s.assets_read.push(path.to_owned());
            s.assets.get(path).cloned().ok_or(AssetsError::NotFound)
        })
    }

    pub fn exists(path: &str) -> Result<bool, AssetsError> {
        state::with(|s| Ok(s.assets.contains_key(path)))
    }
}

pub mod command {
    pub use crate::torchsnap::host::command_types::{CommandError, CommandOptions, CommandResult};

    use super::not_faked;

    /// Running a program is never faked: what it prints depends on a
    /// machine the test does not have.
    pub fn run(binary: &str, _options: &CommandOptions) -> Result<CommandResult, CommandError> {
        Err(CommandError::SpawnFailed(not_faked(&format!(
            "command.run {binary}"
        ))))
    }
}

pub mod platform {
    pub use crate::torchsnap::host::platform::*;

    use super::state;

    pub fn current_os() -> Os {
        state::with(|s| s.os.clone())
    }

    pub fn current_arch() -> Arch {
        state::with(|s| s.arch.clone())
    }
}

pub mod path_resolver {
    pub use crate::torchsnap::host::path_resolver::*;

    use super::state;

    /// Replaces each `${name}` with the value the test set for it.
    pub fn resolve(template: &str) -> Result<String, ResolveError> {
        let mut resolved = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find("${") {
            resolved.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                return Err(ResolveError::Unterminated(template.to_owned()));
            };
            let name = &after[..end];
            let value = state::with(|s| s.path_variables.get(name).cloned())
                .ok_or_else(|| ResolveError::UnknownVariable(name.to_owned()))?;
            resolved.push_str(&value);
            rest = &after[end + 1..];
        }
        resolved.push_str(rest);
        Ok(resolved)
    }
}

pub mod website_metadata {
    pub use crate::torchsnap::host::website_metadata::*;

    use super::{not_faked, state};

    /// The result the test set for the domain. The error type has no
    /// free-form case, so a domain nobody set is `permission-denied`
    /// with the not-faked text.
    pub fn lookup(domain: &str, _mode: LookupMode) -> Result<LookupResult, WebsiteMetadataError> {
        state::with(|s| s.website.get(domain).cloned()).ok_or_else(|| {
            WebsiteMetadataError::PermissionDenied(not_faked(&format!(
                "website-metadata.lookup {domain}"
            )))
        })
    }
}

pub mod sql_storage {
    pub use crate::torchsnap::host::sql_storage::SqlValue;

    use std::rc::Rc;

    use rusqlite::types::{Value, ValueRef};

    use super::state;

    /// A handle on the in-memory database of this thread. Every handle
    /// reaches the same database, as every `connection()` of a gadget
    /// reaches the gadget's one database on the host.
    pub struct SqlHandle {
        connection: Rc<rusqlite::Connection>,
    }

    fn to_sqlite(value: &SqlValue) -> Value {
        match value {
            SqlValue::Null => Value::Null,
            SqlValue::Integer(n) => Value::Integer(*n),
            SqlValue::Real(f) => Value::Real(*f),
            SqlValue::Text(s) => Value::Text(s.clone()),
            SqlValue::Blob(b) => Value::Blob(b.clone()),
        }
    }

    fn from_sqlite(value: ValueRef<'_>) -> SqlValue {
        match value {
            ValueRef::Null => SqlValue::Null,
            ValueRef::Integer(n) => SqlValue::Integer(n),
            ValueRef::Real(f) => SqlValue::Real(f),
            ValueRef::Text(t) => SqlValue::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => SqlValue::Blob(b.to_vec()),
        }
    }

    impl SqlHandle {
        pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, String> {
            self.connection
                .execute(
                    sql,
                    rusqlite::params_from_iter(params.iter().map(to_sqlite)),
                )
                .map(|changed| changed as u64)
                .map_err(|e| e.to_string())
        }

        pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, String> {
            let mut statement = self.connection.prepare(sql).map_err(|e| e.to_string())?;
            let columns = statement.column_count();
            let mut rows = statement
                .query(rusqlite::params_from_iter(params.iter().map(to_sqlite)))
                .map_err(|e| e.to_string())?;
            let mut collected = Vec::new();
            while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                let mut values = Vec::with_capacity(columns);
                for index in 0..columns {
                    let value = row.get_ref(index).map_err(|e| e.to_string())?;
                    values.push(from_sqlite(value));
                }
                collected.push(values);
            }
            Ok(collected)
        }
    }

    pub fn connection() -> SqlHandle {
        SqlHandle {
            connection: shared_connection(),
        }
    }

    /// The database of this thread, opened on first use with foreign keys
    /// enforced as on the host.
    pub(in crate::testing) fn shared_connection() -> Rc<rusqlite::Connection> {
        state::with(|s| {
            s.sql
                .get_or_insert_with(|| {
                    let connection = rusqlite::Connection::open_in_memory()
                        .expect("an in-memory database always opens");
                    connection
                        .pragma_update(None, "foreign_keys", true)
                        .expect("foreign_keys is a plain pragma");
                    Rc::new(connection)
                })
                .clone()
        })
    }
}
