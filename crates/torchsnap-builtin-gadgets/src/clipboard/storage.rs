// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Storage
//
// Shared state holding the SQL database and file storage.
// Provides query, store, delete and retention methods used by the
// history view, the settings page and the watcher thread.
//
// All clipboard content is stored format-agnostically as raw
// bytes. Small content (<=INLINE_STORAGE_MAX_BYTES) is stored
// inline as a BLOB in the clipboard_content table. Large or
// always-binary formats are stored in FileStorage with a
// file_key reference in the table.
//
// The watcher, the retention thread and the history view change
// the history concurrently. Every change runs as one SQL
// transaction, and files follow one rule: a file is written only
// inside the transaction that inserts its row, and deleted only
// after the transaction that deleted its row has committed. A
// failure can then leave a file nothing references, but never a
// row whose file is gone. Unreferenced files are removed when the
// state is opened.
// =========================================================

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};

use torchsnap_storage::{FileStorage, SqlStorage, SqlTransaction, SqlValue, StorageKey};

use super::formats::CapturedFormat;
use super::schema::{
    BlankText, ClipboardHistoryEntry, ClipboardListEntry, ClipboardStats, FormatData,
    INLINE_STORAGE_MAX_BYTES, LIST_DISPLAY_MAX_CHARS, MIGRATION_001,
};
use super::search::build_fts_query;

// =========================================================
// SharedState
// =========================================================

pub struct SharedState {
    pub sql: SqlStorage,
    pub files: FileStorage,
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
                let placed_by_storage = self.files.resolve(&key, &ext).is_file();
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
    /// entries; the launcher shows an excerpt of the list.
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
                let line = list_text(&display_text);
                // Only a text whose row would show nothing is checked
                // whole for being blank.
                let blank = if line.is_empty() {
                    BlankText::of(&display_text)
                } else {
                    None
                };
                ClipboardListEntry {
                    id,
                    captured_at,
                    display_text: line,
                    primary_format: primary_format.to_owned(),
                    blank,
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

/// The text a row shows: one line from the first visible character, with
/// each run of whitespace, line breaks included, as one space, cut at
/// [`LIST_DISPLAY_MAX_CHARS`]. The host's cleaning of a title removes
/// control and invisible characters without a space, so the line is
/// built from the cleaned text, and joiners, which show nothing on their
/// own, do not start it. Empty for a text that shows nothing.
fn list_text(text: &str) -> String {
    let cleaned = torchsnap_ui_kit::text::clean_block_text(text);
    let shows_nothing =
        |c: char| c.is_whitespace() || matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}');
    let mut line = String::new();
    // One character past the cut is enough to know whether to cut.
    let mut chars = 0;
    for word in cleaned.split_whitespace() {
        let word = if line.is_empty() {
            word.trim_start_matches(shows_nothing)
        } else {
            word
        };
        if word.is_empty() {
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
            chars += 1;
        }
        line.push_str(word);
        chars += word.chars().count();
        if chars > LIST_DISPLAY_MAX_CHARS {
            break;
        }
    }
    truncate_chars(&line, LIST_DISPLAY_MAX_CHARS)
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
#[path = "storage_tests.rs"]
mod tests;
