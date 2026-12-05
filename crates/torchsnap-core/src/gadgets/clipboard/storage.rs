// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Storage
//
// Shared state holding the SQL database, file storage, and the
// active search query. Provides query, store, delete, retention,
// and update-push methods used by both the gadget message handler
// and the watcher thread.
//
// All clipboard content is stored format-agnostically as raw
// bytes. Small content (<=INLINE_STORAGE_MAX_BYTES) is stored
// inline as a BLOB in the clipboard_content table. Large or
// always-binary formats are stored in FileStorage with a
// file_key reference in the table.
//
// The watcher, the retention thread and the message handler
// change the history concurrently. Every change runs as one SQL
// transaction, and files follow one rule: a file is written only
// inside the transaction that inserts its row, and deleted only
// after the transaction that deleted its row has committed. A
// failure can then leave a file nothing references, but never a
// row whose file is gone. Unreferenced files are removed when the
// state is opened.
// =========================================================

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};

use crate::sinks::MessageSink;
use crate::storage::{FileStorage, SqlStorage, SqlTransaction, SqlValue, StorageKey};

use super::formats::CapturedFormat;
use super::schema::{
    ClipboardHistoryEntry, ClipboardListEntry, ClipboardStats, FormatData,
    INLINE_STORAGE_MAX_BYTES, LIST_DISPLAY_MAX_CHARS, MIGRATION_001,
};
use super::search::build_fts_query;

// =========================================================
// ActiveQuery
// =========================================================

/// Tracks the currently active search: the channel to push
/// updates through and the query to filter results by. When
/// the frontend issues a new search, the previous `ActiveQuery`
/// is replaced (dropping the old channel). When the underlying
/// data changes (new entry, delete, clear), the stored query is
/// re-executed and filtered results are pushed through the
/// channel.
pub struct ActiveQuery {
    pub channel: Arc<dyn MessageSink>,
    pub query: Option<String>,
}

// =========================================================
// SharedState
// =========================================================

pub struct SharedState {
    pub sql: SqlStorage,
    pub files: FileStorage,
    pub active_query: Mutex<Option<ActiveQuery>>,
}

/// A file-stored format of an entry, as `clipboard_content` lists it:
/// the format name and the raw FileStorage key.
type FileRow = (String, String);

impl SharedState {
    /// Open the database and file storage under the gadget's data
    /// directory and remove files a failed operation left behind.
    pub fn open(data_dir: &Path) -> Result<Self> {
        let sql = SqlStorage::open(
            data_dir.join("sql").join("clipboard.sqlite3"),
            &[MIGRATION_001],
        )
        .context("open clipboard database")?;
        let state = Self {
            sql,
            files: FileStorage::new(data_dir.join("files")),
            active_query: Mutex::new(None),
        };

        // Leftover files only cost disk space, so a failed sweep does
        // not keep the clipboard from starting.
        if let Err(e) = state.remove_orphan_files() {
            log::warn!("clipboard: removing leftover files failed: {e:#}");
        }
        Ok(state)
    }

    /// Delete FileStorage files that no `clipboard_content` row
    /// references, and return how many were deleted.
    ///
    /// Runs inside a transaction, so it holds the database write lock:
    /// a store that writes files does so inside its own transaction,
    /// and its files and rows are either both visible here or not
    /// written yet. Only files FileStorage itself places are considered,
    /// a 64-character lowercase hex key in the shard directory of its
    /// first two characters; anything else in the directory was not
    /// written by this gadget and is left alone.
    pub fn remove_orphan_files(&self) -> Result<usize> {
        self.sql.transaction(|tx| {
            let referenced: HashSet<String> = tx
                .query_map(
                    "SELECT file_key FROM clipboard_content WHERE file_key IS NOT NULL",
                    &[],
                    |row| row.get(0),
                )
                .context("list the file keys the database references")?
                .into_iter()
                .collect();

            let mut removed = 0;
            for (key, ext, _) in self.files.entries() {
                // `entries()` reports a file wherever it lies, while
                // `delete` resolves the path from the key, so a file
                // outside its key's shard would never go.
                let placed_by_storage =
                    is_storage_key(&key) && self.files.resolve(&key, &ext).is_file();
                if !placed_by_storage || referenced.contains(&*key) {
                    continue;
                }
                self.files
                    .delete(&key, &ext)
                    .context("delete an unreferenced file")?;
                removed += 1;
            }
            Ok(removed)
        })
    }

    /// Query clipboard history as lightweight list entries, optionally
    /// filtering with FTS5. Results are ordered most recently captured
    /// first, with or without a search term. Returns all matching
    /// entries — the frontend handles windowed rendering.
    ///
    /// A search term that contains no alphanumeric characters filters
    /// nothing and yields the full history; see [`build_fts_query`].
    pub fn search_history(&self, search: Option<&str>) -> Result<Vec<ClipboardListEntry>> {
        // Each entry needs its primary_format derived from clipboard_content.
        // We use GROUP_CONCAT in SQL to collect format names per entry, then
        // pick the highest-priority format in Rust. This keeps the SQL simple
        // and avoids duplicating priority logic in CASE expressions.
        //
        // Display text comes from clipboard_display (1:1 PK join) and is
        // truncated to LIST_DISPLAY_MAX_CHARS for the list view.
        //
        // Performance note: if this join becomes a bottleneck with very
        // large histories, we could denormalize primary_format into a
        // column on clipboard_entries and set it at capture time.
        //
        // A search term only narrows the result set; it never reorders
        // it. Both branches sort by captured_at so the entry the user
        // wants — almost always the one copied most recently — stays at
        // the top whether or not they have typed anything. Ordering the
        // filtered branch by FTS5 relevance instead would scatter recent
        // entries among older ones that happen to score higher.
        let entries: Vec<(String, String, String, Option<String>)> =
            match search.and_then(build_fts_query) {
                Some(fts_query) => self
                    .sql
                    .query_map(
                        "SELECT e.id, e.captured_at,
                        COALESCE(d.display_text, ''),
                        GROUP_CONCAT(c.format)
                 FROM clipboard_entries e
                 JOIN clipboard_display d ON d.entry_id = e.id
                 JOIN clipboard_fts f ON f.rowid = d.rowid
                 LEFT JOIN clipboard_content c ON c.entry_id = e.id
                 WHERE clipboard_fts MATCH ?1
                 GROUP BY e.id
                 ORDER BY e.captured_at DESC",
                        &[SqlValue::from(fts_query)],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .context("select the history entries matching the search")?,
                None => self
                    .sql
                    .query_map(
                        "SELECT e.id, e.captured_at,
                        COALESCE(d.display_text, ''),
                        GROUP_CONCAT(c.format)
                 FROM clipboard_entries e
                 LEFT JOIN clipboard_display d ON d.entry_id = e.id
                 LEFT JOIN clipboard_content c ON c.entry_id = e.id
                 GROUP BY e.id
                 ORDER BY e.captured_at DESC",
                        &[],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .context("select the history entries")?,
            };

        let result = entries
            .into_iter()
            .map(|(id, captured_at, display_text, formats_csv)| {
                let primary_format = primary_format_from_csv(formats_csv.as_deref());
                let truncated = truncate_chars(&display_text, LIST_DISPLAY_MAX_CHARS);
                ClipboardListEntry {
                    id,
                    captured_at,
                    display_text: truncated,
                    primary_format: primary_format.to_owned(),
                }
            })
            .collect();

        Ok(result)
    }

    /// Load the full detail for a single clipboard entry, including
    /// all format data and the derived primary format.
    pub fn load_full_entry(&self, id: &str) -> Result<Option<ClipboardHistoryEntry>> {
        let entry: Option<(String, String, String)> = self
            .sql
            .query_map(
                "SELECT e.id, e.captured_at,
                        COALESCE(d.display_text, '')
                 FROM clipboard_entries e
                 LEFT JOIN clipboard_display d ON d.entry_id = e.id
                 WHERE e.id = ?1",
                &[SqlValue::from(id)],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .context("load the clipboard entry")?
            .into_iter()
            .next();

        let Some((id, captured_at, display_text)) = entry else {
            return Ok(None);
        };

        // Load all content rows: format name, inline data, file_key.
        let content_rows: Vec<(String, Option<Vec<u8>>, Option<String>)> = self
            .sql
            .query_map(
                "SELECT format, data, file_key FROM clipboard_content
                 WHERE entry_id = ?1",
                &[SqlValue::from(id.as_str())],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap_or_else(|error| {
                log::warn!("clipboard: load the formats of entry {id}: {error:#}");
                Vec::new()
            });

        // Build the format name list for primary_format derivation.
        let format_names_csv: String = content_rows
            .iter()
            .map(|(f, _, _)| f.as_str())
            .collect::<Vec<_>>()
            .join(",");

        let primary_format = primary_format_from_csv(Some(&format_names_csv)).to_owned();

        // Build the formats map with typed FormatData for each entry.
        let mut formats = std::collections::HashMap::new();
        for (format, inline_data, file_key) in &content_rows {
            let format_data = if let Some(raw_key) = file_key {
                // Content stored in FileStorage → asset reference.
                let key = StorageKey::from_raw(raw_key.clone());
                let ext = file_ext_for_format(format);
                let path = self.files.resolve(&key, ext);
                FormatData::Asset {
                    path: path.to_string_lossy().into_owned(),
                }
            } else if let Some(blob) = inline_data {
                // Inline content — choose string vs json based on format.
                inline_blob_to_format_data(format, blob)
            } else {
                continue;
            };

            formats.insert(format.clone(), format_data);
        }

        Ok(Some(ClipboardHistoryEntry {
            id,
            captured_at,
            display_text,
            primary_format,
            formats,
        }))
    }

    /// Load all raw format data for a single entry, ready for
    /// paste-back via `ClipboardContent::Other`.
    pub fn load_captured_formats(&self, id: &str) -> Result<Vec<CapturedFormat>> {
        let rows: Vec<(String, Option<Vec<u8>>, Option<String>)> = self
            .sql
            .query_map(
                "SELECT format, data, file_key FROM clipboard_content
                 WHERE entry_id = ?1",
                &[SqlValue::from(id)],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .context("query clipboard content for paste")?;

        let mut formats = Vec::with_capacity(rows.len());

        for (format, inline_data, file_key) in rows {
            let data = if let Some(blob) = inline_data {
                blob
            } else if let Some(ref raw_key) = file_key {
                let key = StorageKey::from_raw(raw_key.clone());
                match self.files.load(&key, file_ext_for_format(&format)) {
                    Ok(Some(bytes)) => bytes,
                    Ok(None) => {
                        log::warn!(
                            "clipboard: file missing for entry {id}, \
                             format {format}, key {raw_key}"
                        );
                        continue;
                    }
                    Err(e) => {
                        log::warn!(
                            "clipboard: load file for entry {id}, \
                             format {format}: {e:#}"
                        );
                        continue;
                    }
                }
            } else {
                // Row has neither inline data nor file_key — skip.
                continue;
            };

            formats.push(CapturedFormat { format, data });
        }

        Ok(formats)
    }

    /// Store a new clipboard entry with its captured formats, or
    /// deduplicate if an identical entry already exists.
    ///
    /// Computes a blake3 hash over all format names and data (in
    /// sorted order for determinism). If an existing entry has the
    /// same hash, its `captured_at` timestamp is updated to now
    /// (moving it to the top of the history) and no new data is
    /// stored. Returns `true` if a new entry was created, `false`
    /// if an existing entry was bumped.
    ///
    /// Either the whole entry is stored or nothing is: a failed file
    /// write or statement rolls the rows back and deletes the files
    /// this call already wrote.
    pub fn store_entry(
        &self,
        id: &str,
        display_text: &str,
        formats: &[CapturedFormat],
    ) -> Result<bool> {
        let content_hash = compute_content_hash(formats);
        let mut written: Vec<(StorageKey, &'static str)> = Vec::new();

        let stored = self.sql.transaction(|tx| {
            // Check for an existing entry with the same content.
            let existing: Option<String> = tx
                .query_map(
                    "SELECT id FROM clipboard_entries WHERE content_hash = ?1",
                    &[SqlValue::from(content_hash.as_str())],
                    |row| row.get(0),
                )
                .context("look up an entry with the same content")?
                .into_iter()
                .next();

            if let Some(existing_id) = existing {
                // Bump the existing entry's timestamp to now.
                tx.execute(
                    "UPDATE clipboard_entries
                     SET captured_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                     WHERE id = ?1",
                    &[SqlValue::from(existing_id.as_str())],
                )
                .context("bump the timestamp of the existing entry")?;
                return Ok(false);
            }

            tx.execute(
                "INSERT INTO clipboard_entries (id, content_hash) VALUES (?1, ?2)",
                &[SqlValue::from(id), SqlValue::from(content_hash.as_str())],
            )
            .context("insert the entry")?;

            tx.execute(
                "INSERT INTO clipboard_display (entry_id, display_text) VALUES (?1, ?2)",
                &[SqlValue::from(id), SqlValue::from(display_text)],
            )
            .context("insert the display text")?;

            for fmt in formats {
                let use_file_storage =
                    fmt.format == "image" || fmt.data.len() > INLINE_STORAGE_MAX_BYTES;

                if use_file_storage {
                    // Store in FileStorage. The key is derived from
                    // "{id}-{format}" so each format gets its own file.
                    let ext = file_ext_for_format(&fmt.format);
                    let key = StorageKey::new(&format!("{id}-{}", fmt.format));
                    self.files
                        .store(&key, &fmt.data, ext)
                        .context("store file content")?;
                    written.push((key.clone(), ext));

                    tx.execute(
                        "INSERT INTO clipboard_content (entry_id, format, data, file_key)
                         VALUES (?1, ?2, NULL, ?3)",
                        &[
                            SqlValue::from(id),
                            SqlValue::from(fmt.format.as_str()),
                            SqlValue::from(key.to_string()),
                        ],
                    )
                    .with_context(|| format!("insert the content of the {} format", fmt.format))?;
                } else {
                    tx.execute(
                        "INSERT INTO clipboard_content (entry_id, format, data, file_key)
                         VALUES (?1, ?2, ?3, NULL)",
                        &[
                            SqlValue::from(id),
                            SqlValue::from(fmt.format.as_str()),
                            SqlValue::from(fmt.data.clone()),
                        ],
                    )
                    .with_context(|| format!("insert the content of the {} format", fmt.format))?;
                }
            }

            Ok(true)
        });

        // A failed commit also lands here, so the files go whenever
        // the rows did not make it.
        if stored.is_err() {
            for (key, ext) in &written {
                if let Err(e) = self.files.delete(key, ext) {
                    log::warn!("clipboard: remove file of a failed store: {e:#}");
                }
            }
        }
        stored
    }

    /// Delete an entry and its associated FileStorage files.
    pub fn delete_entry(&self, id: &str) -> Result<()> {
        let files = self
            .sql
            .transaction(|tx| {
                let files = file_rows(
                    tx,
                    "SELECT format, file_key FROM clipboard_content
                 WHERE entry_id = ?1 AND file_key IS NOT NULL",
                    &[SqlValue::from(id)],
                )
                .context("collect the files of the entry")?;
                // CASCADE deletes clipboard_content rows and FTS triggers
                // handle the index cleanup.
                tx.execute(
                    "DELETE FROM clipboard_entries WHERE id = ?1",
                    &[SqlValue::from(id)],
                )
                .context("delete the entry row")?;
                Ok(files)
            })
            .context("delete the clipboard entry")?;

        self.delete_files(&files);
        Ok(())
    }

    /// Delete entries older than the given retention period (in days).
    /// A period below one day counts as one day: a cutoff of "now"
    /// would delete the whole history.
    pub fn delete_expired_entries(&self, retention_days: u32) -> Result<()> {
        let period = format!("-{} days", retention_days.max(1));

        let files = self
            .sql
            .transaction(|tx| {
                // One cutoff for both statements: an entry that crosses
                // it in between would otherwise lose its row without its
                // files being collected.
                let cutoff: String = tx
                    .query_map(
                        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1)",
                        &[SqlValue::from(period.as_str())],
                        |row| row.get(0),
                    )
                    .context("query the retention cutoff")?
                    .into_iter()
                    .next()
                    .context("compute the retention cutoff")?;

                let files = file_rows(
                    tx,
                    "SELECT c.format, c.file_key FROM clipboard_content c
                 JOIN clipboard_entries e ON e.id = c.entry_id
                 WHERE e.captured_at < ?1 AND c.file_key IS NOT NULL",
                    &[SqlValue::from(cutoff.as_str())],
                )
                .context("collect the files of the expired entries")?;
                tx.execute(
                    "DELETE FROM clipboard_entries WHERE captured_at < ?1",
                    &[SqlValue::from(cutoff)],
                )
                .context("delete the expired entry rows")?;
                Ok(files)
            })
            .context("delete the expired entries")?;

        self.delete_files(&files);

        Ok(())
    }

    /// Compute statistics about the clipboard history.
    ///
    /// Returns total entry count, per-format counts, and total
    /// storage size (inline blobs + file storage on disk).
    pub fn stats(&self) -> Result<ClipboardStats> {
        // Total entries.
        let total_entries: i64 = self
            .sql
            .query_map("SELECT COUNT(*) FROM clipboard_entries", &[], |row| {
                row.get(0)
            })
            .context("count the entries")?
            .into_iter()
            .next()
            .unwrap_or(0);

        // Count per primary format. We use the same format-priority
        // logic as the list view: GROUP_CONCAT formats per entry,
        // then pick the primary one in Rust.
        let rows: Vec<Option<String>> = self
            .sql
            .query_map(
                "SELECT GROUP_CONCAT(c.format)
             FROM clipboard_entries e
             LEFT JOIN clipboard_content c ON c.entry_id = e.id
             GROUP BY e.id",
                &[],
                |row| row.get(0),
            )
            .context("count the entries per format")?;

        let mut entries_by_format = std::collections::HashMap::new();
        for formats_csv in &rows {
            let fmt = primary_format_from_csv(formats_csv.as_deref());
            *entries_by_format.entry(fmt.to_owned()).or_insert(0u64) += 1;
        }

        // Total inline blob size.
        let inline_size: i64 = self
            .sql
            .query_map(
                "SELECT COALESCE(SUM(LENGTH(data)), 0) FROM clipboard_content WHERE data IS NOT NULL",
                &[],
                |row| row.get(0),
            )
            .context("sum the size of the inline content")?
            .into_iter()
            .next()
            .unwrap_or(0);

        // Total file storage size on disk.
        let file_size: u64 = self.files.entries().map(|(_, _, meta)| meta.size).sum();

        Ok(ClipboardStats {
            total_entries: total_entries as u64,
            entries_by_format,
            total_size_bytes: inline_size as u64 + file_size,
        })
    }

    /// Delete all clipboard history entries and their associated
    /// files on disk. Used by the "clear history" button in settings.
    pub fn clear_all(&self) -> Result<()> {
        let files = self
            .sql
            .transaction(|tx| {
                let files = file_rows(
                    tx,
                    "SELECT format, file_key FROM clipboard_content
                 WHERE file_key IS NOT NULL",
                    &[],
                )
                .context("collect the files of all entries")?;
                tx.execute("DELETE FROM clipboard_entries", &[])
                    .context("delete all entry rows")?;
                Ok(files)
            })
            .context("clear the clipboard history")?;

        self.delete_files(&files);
        Ok(())
    }

    /// Bump an entry's `captured_at` timestamp to now, moving it to
    /// the top of the chronological history. Used when restoring an
    /// entry from history to the clipboard.
    pub fn touch_entry(&self, id: &str) -> Result<()> {
        self.sql
            .execute(
                "UPDATE clipboard_entries
             SET captured_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1",
                &[SqlValue::from(id)],
            )
            .context("bump the timestamp of the entry")?;
        Ok(())
    }

    /// Re-execute the active query and push filtered results through
    /// the stored channel. If the channel has been closed by the
    /// frontend (send returns an error), the active query is cleared.
    pub fn refresh_active_query(&self) {
        let mut active = self.active_query.lock().expect("active_query not poisoned");
        let Some(aq) = active.as_ref() else { return };

        let history = match self.search_history(aq.query.as_deref()) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("clipboard: refresh query failed: {e:#}");
                return;
            }
        };

        let payload = match serde_json::to_value(&history) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("clipboard: refresh serialize failed: {e:#}");
                return;
            }
        };

        if aq.channel.send(payload).is_err() {
            *active = None;
        }
    }

    // -------------------------------------------------------
    // Internal helpers
    // -------------------------------------------------------

    /// Delete the files of rows a committed transaction removed. A
    /// file that cannot be deleted is only a leftover, which the
    /// sweep in [`SharedState::open`] removes later.
    fn delete_files(&self, files: &[FileRow]) {
        for (format, raw_key) in files {
            let key = StorageKey::from_raw(raw_key.clone());
            if let Err(e) = self.files.delete(&key, file_ext_for_format(format)) {
                log::warn!("clipboard: remove file of a deleted entry: {e:#}");
            }
        }
    }
}

/// Collect the `(format, file_key)` rows a query selects, before the
/// cascade of a delete removes them.
fn file_rows(tx: &SqlTransaction<'_>, sql: &str, params: &[SqlValue]) -> Result<Vec<FileRow>> {
    tx.query_map(sql, params, |row| Ok((row.get(0)?, row.get(1)?)))
}

/// Whether a FileStorage file name is a storage key, a 64-character
/// lowercase hex blake3 hash.
fn is_storage_key(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// =========================================================
// Helpers
// =========================================================

/// Compute a deterministic blake3 hash over all captured format data.
///
/// Formats are sorted by name before hashing so the result is
/// independent of capture order. Each format contributes its name
/// (as UTF-8) followed by its raw data bytes, with a length prefix
/// to prevent ambiguous concatenation.
fn compute_content_hash(formats: &[CapturedFormat]) -> String {
    let mut sorted: Vec<&CapturedFormat> = formats.iter().collect();
    sorted.sort_by(|a, b| a.format.cmp(&b.format));

    let mut hasher = blake3::Hasher::new();
    for fmt in &sorted {
        let name_bytes = fmt.format.as_bytes();
        hasher.update(&(name_bytes.len() as u32).to_le_bytes());
        hasher.update(name_bytes);
        hasher.update(&(fmt.data.len() as u64).to_le_bytes());
        hasher.update(&fmt.data);
    }

    hasher.finalize().to_hex().to_string()
}

/// Convert inline BLOB data to the appropriate `FormatData` variant.
///
/// "files" is stored as JSON-encoded paths → `Json` with parsed value.
/// All other inline formats are UTF-8 text → `String`.
fn inline_blob_to_format_data(format: &str, blob: &[u8]) -> FormatData {
    if format == "files"
        && let Ok(text) = std::str::from_utf8(blob)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
    {
        return FormatData::Json { document: value };
    }

    // All other inline formats are UTF-8 text.
    let data = String::from_utf8_lossy(blob).into_owned();
    FormatData::String { data }
}

/// File extension used for FileStorage. Images are stored as
/// PNG so Tauri's asset protocol can serve them with the correct
/// content type. Everything else uses a generic extension.
fn file_ext_for_format(format: &str) -> &'static str {
    match format {
        "image" => "png",
        _ => "bin",
    }
}

/// Pick the highest-priority format from a comma-separated list
/// returned by SQLite's `GROUP_CONCAT(format)`.
/// Priority: image > files > text. Returns "text" as default.
fn primary_format_from_csv(csv: Option<&str>) -> &'static str {
    const PRIORITY: &[&str] = &["files", "image", "html", "rtf", "text"];

    let Some(csv) = csv else { return "text" };
    for &fmt in PRIORITY {
        if csv.split(',').any(|f| f == fmt) {
            return fmt;
        }
    }
    "text"
}

/// Truncate a string to at most `max_chars` Unicode characters, appending
/// an ellipsis when the string is longer.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadgets::clipboard::schema::MIGRATION_001;

    /// Build a `SharedState` backed by a temp directory. The
    /// TempDir is returned so the caller keeps it alive for the
    /// duration of the test.
    fn test_state() -> (SharedState, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("create temp dir");
        let sql = SqlStorage::open(dir.path().join("clipboard.sqlite3"), &[MIGRATION_001])
            .expect("open test db");
        let files = FileStorage::new(dir.path().join("files"));
        let state = SharedState {
            sql,
            files,
            active_query: Mutex::new(None),
        };
        (state, dir)
    }

    /// Store a text entry and pin its `captured_at` so ordering
    /// assertions do not depend on insertion timing, which has only
    /// millisecond resolution and would otherwise tie.
    fn store_text(state: &SharedState, id: &str, text: &str, captured_at: &str) {
        let formats = vec![CapturedFormat {
            format: "text".to_owned(),
            data: text.as_bytes().to_vec(),
        }];
        state
            .store_entry(id, text, &formats)
            .expect("store test entry");
        state
            .sql
            .execute(
                "UPDATE clipboard_entries SET captured_at = ?2 WHERE id = ?1",
                &[SqlValue::from(id), SqlValue::from(captured_at)],
            )
            .expect("pin captured_at");
    }

    /// Store the six `claude --resume` entries from a real history,
    /// oldest first, so both ordering and matching can be asserted.
    fn store_resume_history(state: &SharedState) {
        let entries = [
            (
                "e1",
                "claude --resume c764a17e-1fc7-4737-b98a-c9a4aa3eddd0",
                "2026-08-17T16:10:07.754Z",
            ),
            (
                "e2",
                "claude --resume 0ba724c1-569c-453b-8a23-83309bfdcb4f",
                "2026-08-19T11:58:52.990Z",
            ),
            (
                "e3",
                "claude --resume ba3edf90-f34c-4097-be05-45a96255bd36",
                "2026-09-01T11:21:37.250Z",
            ),
            (
                "e4",
                "claude --resume 979713a6-1365-4f40-92fd-ba04599f175f",
                "2026-09-03T09:39:32.556Z",
            ),
            (
                "e5",
                "claude --resume 84f2311c-502b-4957-ab88-cee40d5be444",
                "2026-09-03T09:40:35.523Z",
            ),
            (
                "e6",
                "claude --resume 90c805ea-38cb-4a1b-893a-5fc7880de861",
                "2026-09-03T09:41:27.710Z",
            ),
        ];
        for (id, text, captured_at) in entries {
            store_text(state, id, text, captured_at);
        }
    }

    fn ids(entries: &[ClipboardListEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.id.as_str()).collect()
    }

    // -----------------------------------------------------
    // Retention
    // -----------------------------------------------------

    fn store_now(state: &SharedState, id: &str, text: &str) {
        let formats = vec![CapturedFormat {
            format: "text".to_owned(),
            data: text.as_bytes().to_vec(),
        }];
        state
            .store_entry(id, text, &formats)
            .expect("store test entry");
    }

    #[test]
    fn retention_deletes_entries_older_than_the_period_only() {
        let (state, _dir) = test_state();
        store_text(&state, "old", "from long ago", "2020-01-01T00:00:00.000Z");
        store_now(&state, "new", "from just now");

        state.delete_expired_entries(30).expect("cleanup runs");

        let remaining = state.search_history(None).expect("history loads");
        assert_eq!(ids(&remaining), vec!["new"]);
    }

    #[test]
    fn retention_of_zero_days_keeps_todays_entries() {
        let (state, _dir) = test_state();
        store_now(&state, "new", "from just now");

        state.delete_expired_entries(0).expect("cleanup runs");

        let remaining = state.search_history(None).expect("history loads");
        assert_eq!(ids(&remaining), vec!["new"]);
    }

    // -----------------------------------------------------
    // Rows and files stay consistent when an operation fails
    // -----------------------------------------------------

    fn image(data: &[u8]) -> CapturedFormat {
        CapturedFormat {
            format: "image".to_owned(),
            data: data.to_vec(),
        }
    }

    fn store_image(state: &SharedState, id: &str, data: &[u8]) {
        state
            .store_entry(id, "Image (1×1)", &[image(data)])
            .expect("store image entry");
    }

    fn stored_files(state: &SharedState) -> usize {
        state.files.entries().count()
    }

    fn pasted_formats(state: &SharedState, id: &str) -> Vec<(String, Vec<u8>)> {
        state
            .load_captured_formats(id)
            .expect("formats load")
            .into_iter()
            .map(|f| (f.format, f.data))
            .collect()
    }

    /// Make every delete of an entry fail, as a full disk or a locked
    /// database would.
    fn block_entry_deletes(state: &SharedState) {
        state
            .sql
            .execute(
                "CREATE TRIGGER block_delete BEFORE DELETE ON clipboard_entries
                 BEGIN SELECT RAISE(ABORT, 'blocked'); END",
                &[],
            )
            .expect("create blocking trigger");
    }

    #[test]
    fn a_failed_file_write_stores_no_entry() {
        let (state, dir) = test_state();
        std::fs::write(
            dir.path().join("files"),
            b"a file where the directory belongs",
        )
        .expect("block the file storage");

        let result = state.store_entry("e1", "Image (1×1)", &[image(b"png")]);

        assert!(result.is_err());
        assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
    }

    #[test]
    fn a_failed_file_write_removes_the_files_already_written() {
        let (state, dir) = test_state();
        let image_shard = StorageKey::new("e1-image")[..2].to_owned();
        let text_shard = StorageKey::new("e1-text")[..2].to_owned();
        assert_ne!(image_shard, text_shard, "the test needs separate shards");
        std::fs::create_dir_all(dir.path().join("files")).expect("create file storage");
        std::fs::write(dir.path().join("files").join(&text_shard), b"blocker")
            .expect("block the text shard");
        let large_text = CapturedFormat {
            format: "text".to_owned(),
            data: vec![b'x'; INLINE_STORAGE_MAX_BYTES + 1],
        };

        let result = state.store_entry("e1", "xxx", &[image(b"png"), large_text]);

        assert!(result.is_err());
        assert_eq!(stored_files(&state), 0);
    }

    #[test]
    fn a_failed_delete_keeps_the_entry_pastable() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");
        block_entry_deletes(&state);

        assert!(state.delete_entry("e1").is_err());

        assert_eq!(
            pasted_formats(&state, "e1"),
            [("image".to_owned(), b"png".to_vec())]
        );
    }

    #[test]
    fn a_failed_clear_keeps_the_entries_pastable() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");
        block_entry_deletes(&state);

        assert!(state.clear_all().is_err());

        assert_eq!(
            pasted_formats(&state, "e1"),
            [("image".to_owned(), b"png".to_vec())]
        );
    }

    #[test]
    fn a_failed_retention_cleanup_keeps_the_entries_pastable() {
        let (state, _dir) = test_state();
        store_image(&state, "old", b"png");
        state
            .sql
            .execute(
                "UPDATE clipboard_entries SET captured_at = '2020-01-01T00:00:00.000Z'",
                &[],
            )
            .expect("age the entry");
        block_entry_deletes(&state);

        assert!(state.delete_expired_entries(30).is_err());

        assert_eq!(
            pasted_formats(&state, "old"),
            [("image".to_owned(), b"png".to_vec())]
        );
    }

    #[test]
    fn orphan_files_are_removed_and_other_files_kept() {
        let (state, dir) = test_state();
        store_image(&state, "kept", b"png");
        let orphan_png = StorageKey::new("gone-image");
        let orphan_bin = StorageKey::new("gone-text");
        state
            .files
            .store(&orphan_png, b"png", "png")
            .expect("store orphan");
        state
            .files
            .store(&orphan_bin, b"bin", "bin")
            .expect("store orphan");
        // Files the clipboard never writes: a name that is no storage
        // key, and a key in a shard directory it does not belong to.
        let files_dir = dir.path().join("files");
        let stray_shard = files_dir.join("zz");
        std::fs::create_dir_all(&stray_shard).expect("create stray shard");
        std::fs::write(stray_shard.join("x.tmp"), b"stray").expect("write stray file");
        let misplaced = StorageKey::new("misplaced");
        std::fs::write(
            stray_shard.join(format!("{}.png", &*misplaced)),
            b"misplaced",
        )
        .expect("write misplaced file");

        let removed = state.remove_orphan_files().expect("sweep runs");

        assert_eq!(removed, 2);
        assert!(
            state
                .files
                .load(&orphan_png, "png")
                .expect("loads")
                .is_none()
        );
        assert!(
            state
                .files
                .load(&orphan_bin, "bin")
                .expect("loads")
                .is_none()
        );
        assert_eq!(
            pasted_formats(&state, "kept"),
            [("image".to_owned(), b"png".to_vec())]
        );
        assert!(stray_shard.join("x.tmp").exists());
        assert!(stray_shard.join(format!("{}.png", &*misplaced)).exists());
    }

    #[test]
    fn opening_the_state_removes_orphan_files() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let orphan = StorageKey::new("gone-image");
        FileStorage::new(dir.path().join("files"))
            .store(&orphan, b"png", "png")
            .expect("store orphan");

        let state = SharedState::open(dir.path()).expect("state opens");

        assert!(state.files.load(&orphan, "png").expect("loads").is_none());
        assert!(dir.path().join("sql").join("clipboard.sqlite3").exists());
    }

    #[cfg(unix)]
    use crate::test_support::ReadOnlyDir;

    #[cfg(unix)]
    #[test]
    fn opening_the_state_survives_a_sweep_that_fails() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let files = FileStorage::new(dir.path().join("files"));
        let orphan = StorageKey::new("gone-image");
        files.store(&orphan, b"png", "png").expect("store orphan");
        let shard = files
            .resolve(&orphan, "png")
            .parent()
            .expect("shard")
            .to_owned();
        let _read_only = ReadOnlyDir::new(shard);

        let state = SharedState::open(dir.path()).expect("state opens despite the sweep");

        assert!(state.files.load(&orphan, "png").expect("loads").is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_deleted_does_not_keep_its_entry() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");
        let key = StorageKey::new("e1-image");
        let shard = state
            .files
            .resolve(&key, "png")
            .parent()
            .expect("shard")
            .to_owned();
        let _read_only = ReadOnlyDir::new(shard);

        state.delete_entry("e1").expect("delete runs");

        assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
        assert!(state.files.load(&key, "png").expect("loads").is_some());
    }

    #[test]
    fn opening_the_state_reports_a_database_that_cannot_be_opened() {
        let dir = tempfile::tempdir().expect("create temp dir");
        std::fs::write(
            dir.path().join("sql"),
            b"a file where the directory belongs",
        )
        .expect("block the database directory");

        assert!(SharedState::open(dir.path()).is_err());
    }

    // -----------------------------------------------------
    // Files follow their entries
    // -----------------------------------------------------

    #[test]
    fn retention_deletes_the_files_of_expired_entries_only() {
        let (state, _dir) = test_state();
        store_image(&state, "old", b"old png");
        store_image(&state, "new", b"new png");
        state
            .sql
            .execute(
                "UPDATE clipboard_entries SET captured_at = '2020-01-01T00:00:00.000Z'
                 WHERE id = 'old'",
                &[],
            )
            .expect("age the entry");

        state.delete_expired_entries(30).expect("cleanup runs");

        assert_eq!(stored_files(&state), 1);
        assert_eq!(
            pasted_formats(&state, "new"),
            [("image".to_owned(), b"new png".to_vec())]
        );
    }

    #[test]
    fn deleting_an_entry_deletes_its_files() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");
        store_image(&state, "e2", b"other png");

        state.delete_entry("e1").expect("delete runs");

        assert_eq!(stored_files(&state), 1);
        assert_eq!(
            ids(&state.search_history(None).expect("history loads")),
            ["e2"]
        );
    }

    #[test]
    fn clearing_deletes_all_files() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");
        store_image(&state, "e2", b"other png");

        state.clear_all().expect("clear runs");

        assert_eq!(stored_files(&state), 0);
        assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
    }

    #[test]
    fn a_duplicate_bumps_the_existing_entry_without_writing_files() {
        let (state, _dir) = test_state();
        store_image(&state, "e1", b"png");

        let created = state
            .store_entry("e2", "Image (1×1)", &[image(b"png")])
            .expect("store duplicate");

        assert!(!created);
        assert_eq!(stored_files(&state), 1);
        assert_eq!(
            ids(&state.search_history(None).expect("history loads")),
            ["e1"]
        );
    }

    // -----------------------------------------------------
    // Queries that previously failed with an FTS5 syntax error
    // -----------------------------------------------------

    #[test]
    fn search_with_hyphenated_flag_matches() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        let results = state
            .search_history(Some("claude --resume"))
            .expect("hyphenated query must not be an FTS5 syntax error");
        assert_eq!(results.len(), 6);
    }

    #[test]
    fn search_while_typing_a_flag_keeps_matching() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        // Each of these is a keystroke on the way to "claude --resume".
        // None of them may error or drop to zero results.
        for prefix in [
            "c",
            "claude",
            "claude ",
            "claude -",
            "claude --",
            "claude --res",
        ] {
            let results = state
                .search_history(Some(prefix))
                .unwrap_or_else(|e| panic!("query {prefix:?} failed: {e}"));
            assert_eq!(results.len(), 6, "query {prefix:?} lost results");
        }
    }

    #[test]
    fn search_by_uuid_fragment_matches() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        let results = state
            .search_history(Some("979713a6-1365"))
            .expect("uuid fragment must not be an FTS5 syntax error");
        assert_eq!(ids(&results), vec!["e4"]);
    }

    #[test]
    fn search_with_url_punctuation_matches() {
        let (state, _dir) = test_state();
        store_text(
            &state,
            "u1",
            "https://example.com/foo/bar",
            "2026-09-01T10:00:00.000Z",
        );

        for query in ["https://example.com", "example.com", "example.com/foo"] {
            let results = state
                .search_history(Some(query))
                .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
            assert_eq!(ids(&results), vec!["u1"], "query {query:?}");
        }
    }

    #[test]
    fn search_with_code_punctuation_matches() {
        let (state, _dir) = test_state();
        store_text(
            &state,
            "c1",
            "fn main() { let x = 1; }",
            "2026-09-01T10:00:00.000Z",
        );

        for query in ["fn main()", "main() {", "x = 1"] {
            let results = state
                .search_history(Some(query))
                .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
            assert_eq!(ids(&results), vec!["c1"], "query {query:?}");
        }
    }

    #[test]
    fn search_with_unbalanced_quote_matches() {
        let (state, _dir) = test_state();
        store_text(&state, "q1", "quoted text", "2026-09-01T10:00:00.000Z");

        let results = state
            .search_history(Some("\"quoted"))
            .expect("unbalanced quote must not be an FTS5 syntax error");
        assert_eq!(ids(&results), vec!["q1"]);
    }

    #[test]
    fn search_for_an_fts_keyword_matches_the_literal_word() {
        let (state, _dir) = test_state();
        store_text(&state, "k1", "this AND that", "2026-09-01T10:00:00.000Z");
        store_text(&state, "k2", "unrelated entry", "2026-09-01T11:00:00.000Z");

        let results = state
            .search_history(Some("AND"))
            .expect("keyword must not be an FTS5 syntax error");
        assert_eq!(ids(&results), vec!["k1"]);
    }

    // -----------------------------------------------------
    // Result ordering: most recent first, never relevance
    // -----------------------------------------------------

    #[test]
    fn search_results_are_ordered_most_recent_first() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        let results = state.search_history(Some("resume")).expect("search");
        assert_eq!(ids(&results), vec!["e6", "e5", "e4", "e3", "e2", "e1"]);
    }

    #[test]
    fn unfiltered_results_are_ordered_most_recent_first() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        let results = state.search_history(None).expect("search");
        assert_eq!(ids(&results), vec!["e6", "e5", "e4", "e3", "e2", "e1"]);
    }

    #[test]
    fn recency_beats_relevance() {
        let (state, _dir) = test_state();
        // The short entry is the stronger bm25 match (higher term
        // density, shorter document) but the older one, so ordering
        // by relevance would put it first.
        store_text(&state, "short", "resume", "2026-08-01T10:00:00.000Z");
        store_text(
            &state,
            "long",
            "a much longer entry that also mentions resume somewhere inside it",
            "2026-09-01T10:00:00.000Z",
        );

        let results = state.search_history(Some("resume")).expect("search");
        assert_eq!(ids(&results), vec!["long", "short"]);
    }

    #[test]
    fn bumping_a_duplicate_moves_it_to_the_top_of_search_results() {
        let (state, _dir) = test_state();
        store_text(&state, "old", "resume one", "2026-08-01T10:00:00.000Z");
        store_text(&state, "new", "resume two", "2026-09-01T10:00:00.000Z");

        // Re-copying "resume one" bumps the existing entry rather than
        // inserting a new one, which must reorder search results too.
        let formats = vec![CapturedFormat {
            format: "text".to_owned(),
            data: b"resume one".to_vec(),
        }];
        let created = state
            .store_entry("ignored", "resume one", &formats)
            .expect("bump existing entry");
        assert!(!created, "identical content must bump, not insert");

        let results = state.search_history(Some("resume")).expect("search");
        assert_eq!(ids(&results), vec!["old", "new"]);
    }

    // -----------------------------------------------------
    // Empty and separator-only queries
    // -----------------------------------------------------

    #[test]
    fn empty_query_returns_the_full_history() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        assert_eq!(state.search_history(Some("")).expect("search").len(), 6);
    }

    #[test]
    fn separator_only_query_returns_the_full_history() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        for query in ["-", "---", "://", "   "] {
            let results = state
                .search_history(Some(query))
                .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
            assert_eq!(results.len(), 6, "query {query:?}");
        }
    }

    // -----------------------------------------------------
    // Matching semantics
    // -----------------------------------------------------

    #[test]
    fn search_is_case_insensitive() {
        let (state, _dir) = test_state();
        store_text(&state, "m1", "ClipboardManager", "2026-09-01T10:00:00.000Z");

        for query in ["clipboardmanager", "CLIPBOARDMANAGER", "ClipboardManager"] {
            let results = state
                .search_history(Some(query))
                .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
            assert_eq!(ids(&results), vec!["m1"], "query {query:?}");
        }
    }

    #[test]
    fn search_matches_token_prefixes_but_not_infixes() {
        let (state, _dir) = test_state();
        store_text(&state, "m1", "ClipboardManager", "2026-09-01T10:00:00.000Z");

        assert_eq!(
            ids(&state.search_history(Some("clip")).expect("search")),
            vec!["m1"]
        );
        // Documents the standing limitation: FTS5 indexes whole tokens,
        // so a fragment from the middle of a word does not match.
        assert!(
            state
                .search_history(Some("board"))
                .expect("search")
                .is_empty()
        );
    }

    #[test]
    fn multiple_terms_are_anded() {
        let (state, _dir) = test_state();
        store_text(&state, "a1", "alpha beta", "2026-09-01T10:00:00.000Z");
        store_text(&state, "a2", "alpha gamma", "2026-09-01T11:00:00.000Z");

        assert_eq!(
            ids(&state.search_history(Some("alpha beta")).expect("search")),
            vec!["a1"]
        );
        assert!(
            state
                .search_history(Some("alpha delta"))
                .expect("search")
                .is_empty()
        );
    }

    #[test]
    fn search_matches_diacritics_case_and_accent_insensitively() {
        let (state, _dir) = test_state();
        store_text(
            &state,
            "d1",
            "Grüße aus München",
            "2026-09-01T10:00:00.000Z",
        );

        for query in ["München", "munchen", "MÜNCHEN"] {
            let results = state
                .search_history(Some(query))
                .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
            assert_eq!(ids(&results), vec!["d1"], "query {query:?}");
        }
    }

    #[test]
    fn search_with_no_match_returns_empty() {
        let (state, _dir) = test_state();
        store_resume_history(&state);

        assert!(
            state
                .search_history(Some("nonexistentterm"))
                .expect("search")
                .is_empty()
        );
    }

    // ---- failing database --------------------------------

    fn text_format(text: &str) -> CapturedFormat {
        CapturedFormat {
            format: "text".to_owned(),
            data: text.as_bytes().to_vec(),
        }
    }

    /// A state whose `table` is gone, so every statement that reads or
    /// writes it fails.
    fn state_without(table: &str) -> (SharedState, tempfile::TempDir) {
        let (state, dir) = test_state();
        state
            .sql
            .execute(&format!("DROP TABLE {table}"), &[])
            .expect("drop the table");
        (state, dir)
    }

    /// Asserts that `error` names `operation` first and carries the
    /// database's own complaint about the missing table.
    fn assert_failed_at(operation: &str, error: anyhow::Error) {
        let chain = format!("{error:#}");
        assert!(
            chain.starts_with(&format!("{operation}: ")),
            "expected the chain to start with `{operation}`: {chain}"
        );
        assert!(chain.contains("no such table"), "{chain}");
    }

    #[test]
    fn a_failing_history_search_names_the_search() {
        let (state, _dir) = state_without("clipboard_content");

        assert_failed_at(
            "select the history entries",
            state.search_history(None).expect_err("the table is gone"),
        );
        assert_failed_at(
            "select the history entries matching the search",
            state
                .search_history(Some("abc"))
                .expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_failing_entry_lookup_names_the_entry_load() {
        let (state, _dir) = state_without("clipboard_entries");

        assert_failed_at(
            "load the clipboard entry",
            state.load_full_entry("e1").expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_failing_store_names_the_statement_that_failed() {
        let (state, _dir) = state_without("clipboard_entries");
        assert_failed_at(
            "look up an entry with the same content",
            state
                .store_entry("e1", "text", &[text_format("hello")])
                .expect_err("the table is gone"),
        );

        let (state, _dir) = state_without("clipboard_display");
        assert_failed_at(
            "insert the display text",
            state
                .store_entry("e1", "text", &[text_format("hello")])
                .expect_err("the table is gone"),
        );

        let (state, _dir) = state_without("clipboard_content");
        assert_failed_at(
            "insert the content of the text format",
            state
                .store_entry("e1", "text", &[text_format("hello")])
                .expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_failing_delete_names_what_it_was_deleting() {
        let (state, _dir) = state_without("clipboard_content");

        assert_failed_at(
            "delete the clipboard entry",
            state.delete_entry("e1").expect_err("the table is gone"),
        );
        assert_failed_at(
            "delete the expired entries",
            state
                .delete_expired_entries(30)
                .expect_err("the table is gone"),
        );
        assert_failed_at(
            "clear the clipboard history",
            state.clear_all().expect_err("the table is gone"),
        );
        assert_failed_at(
            "list the file keys the database references",
            state.remove_orphan_files().expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_failing_statistics_query_names_the_figure_it_computes() {
        let (state, _dir) = state_without("clipboard_entries");
        assert_failed_at(
            "count the entries",
            state.stats().expect_err("the table is gone"),
        );

        let (state, _dir) = state_without("clipboard_content");
        assert_failed_at(
            "count the entries per format",
            state.stats().expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_failing_touch_names_the_timestamp_bump() {
        let (state, _dir) = state_without("clipboard_entries");

        assert_failed_at(
            "bump the timestamp of the entry",
            state.touch_entry("e1").expect_err("the table is gone"),
        );
    }

    #[test]
    fn a_content_query_that_fails_logs_the_cause_and_loads_the_entry_without_formats() {
        let (state, _dir) = test_state();
        store_text(&state, "e1", "hello", "2024-01-01T00:00:00.000Z");
        // The lookup of the entry itself must still work, so only the
        // content table goes.
        state
            .sql
            .execute("DROP TABLE clipboard_content", &[])
            .expect("drop the table");

        let mut entry = None;
        let records = crate::log_capture::capture(|| {
            entry = state.load_full_entry("e1").expect("the entry loads");
        });

        let entry = entry.expect("the entry exists");
        assert!(entry.formats.is_empty());
        let warnings: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(warnings.len(), 1, "{records:?}");
        assert!(
            warnings[0].starts_with(
                "clipboard: load the formats of entry e1: prepare SQL query: no such table"
            ),
            "{}",
            warnings[0]
        );
    }
}
