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
// The bytes of each format (see `formats`) are stored inline as
// a BLOB in the clipboard_content table. An image, and content
// over MAX_INLINE_STORAGE_BYTES, goes to FileStorage with a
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

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};

use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipFormat};
use torchsnap_storage::{FileStorage, SqlRow, SqlStorage, SqlTransaction, SqlValue, StorageKey};

use super::formats::{Capture, content_from_stored, stored_bytes, stored_paths, stored_text};
use super::schema::{
    BlankText, ClipboardHistoryEntry, ClipboardListEntry, ClipboardStats, FormatData,
    MAX_INLINE_STORAGE_BYTES, MAX_LIST_DISPLAY_CHARS, MIGRATIONS, stored_format, stored_name,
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
/// the format and the raw FileStorage key.
type FileRow = (ClipFormat, String);

/// A row of `clipboard_content`: the format, then its bytes or the raw
/// FileStorage key of its file.
type ContentRow = (ClipFormat, Option<Vec<u8>>, Option<String>);

impl SharedState {
    /// Open the database and file storage under the gadget's data
    /// directory and remove files a failed operation left behind.
    pub fn open(data_dir: &Path) -> Result<Self> {
        let sql = SqlStorage::open(data_dir.join("sql").join("clipboard.sqlite3"), MIGRATIONS)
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
        // A search term only narrows the result set; it never reorders
        // it. Both branches sort by captured_at so the entry the user
        // wants, almost always the one copied most recently, stays at
        // the top whether or not they have typed anything. Ordering the
        // filtered branch by FTS5 relevance instead would scatter recent
        // entries among older ones that happen to score higher.
        match search.and_then(build_fts_query) {
            Some(fts_query) => self
                .sql
                .query_map(
                    "SELECT e.id, e.captured_at, e.display_text, e.primary_format
                 FROM clipboard_entries e
                 JOIN clipboard_fts f ON f.rowid = e.seq
                 WHERE clipboard_fts MATCH ?1
                 ORDER BY e.captured_at DESC",
                    &[SqlValue::from(fts_query)],
                    list_entry,
                )
                .context("select the history entries matching the search"),
            None => self
                .sql
                .query_map(
                    "SELECT id, captured_at, display_text, primary_format
                 FROM clipboard_entries
                 ORDER BY captured_at DESC",
                    &[],
                    list_entry,
                )
                .context("select the history entries"),
        }
    }

    /// Load the full detail for a single clipboard entry, including
    /// all format data.
    pub fn load_full_entry(&self, id: &str) -> Result<Option<ClipboardHistoryEntry>> {
        let entry = self
            .sql
            .query_map(
                "SELECT id, captured_at, display_text, primary_format
                 FROM clipboard_entries
                 WHERE id = ?1",
                &[SqlValue::from(id)],
                |row| {
                    Ok(ClipboardHistoryEntry {
                        id: row.get(0)?,
                        captured_at: row.get(1)?,
                        display_text: row.get(2)?,
                        primary_format: stored_format(&row.get::<String>(3)?)?,
                        formats: HashMap::new(),
                    })
                },
            )
            .context("load the clipboard entry")?
            .into_iter()
            .next();
        let Some(mut entry) = entry else {
            return Ok(None);
        };

        let content_rows = self.content_rows(id).unwrap_or_else(|error| {
            log::warn!("clipboard: load the formats of entry {id}: {error:#}");
            Vec::new()
        });
        for (format, inline_data, file_key) in content_rows {
            let data = if let Some(raw_key) = file_key {
                let key = StorageKey::from_raw(raw_key);
                FormatData::Asset(self.files.resolve(&key, file_extension(format)))
            } else {
                let bytes = inline_data.unwrap_or_default();
                match format {
                    ClipFormat::Files => FormatData::Files(stored_paths(&bytes)),
                    _ => FormatData::Text(stored_text(&bytes)),
                }
            };
            entry.formats.insert(format, data);
        }
        Ok(Some(entry))
    }

    /// Load the contents of an entry, for a paste. A format whose file is
    /// gone is left out.
    pub fn load_contents(&self, id: &str) -> Result<Vec<ClipContent>> {
        let rows = self
            .content_rows(id)
            .context("query clipboard content for paste")?;

        let mut contents = Vec::with_capacity(rows.len());
        for (format, inline_data, file_key) in rows {
            let bytes = if let Some(raw_key) = file_key {
                let key = StorageKey::from_raw(raw_key.clone());
                match self.files.load(&key, file_extension(format)) {
                    Ok(Some(bytes)) => bytes,
                    Ok(None) => {
                        log::warn!(
                            "clipboard: file missing for entry {id}, \
                             format {format:?}, key {raw_key}"
                        );
                        continue;
                    }
                    Err(e) => {
                        log::warn!(
                            "clipboard: load file for entry {id}, \
                             format {format:?}: {e:#}"
                        );
                        continue;
                    }
                }
            } else {
                inline_data.unwrap_or_default()
            };
            contents.push(content_from_stored(format, bytes));
        }
        Ok(contents)
    }

    fn content_rows(&self, id: &str) -> Result<Vec<ContentRow>> {
        self.sql.query_map(
            "SELECT format, data, file_key FROM clipboard_content
             WHERE entry_id = ?1",
            &[SqlValue::from(id)],
            |row| {
                Ok((
                    stored_format(&row.get::<String>(0)?)?,
                    row.get(1)?,
                    row.get(2)?,
                ))
            },
        )
    }

    /// Store `capture` as a new clipboard entry, or deduplicate if an
    /// identical entry already exists.
    ///
    /// Computes a blake3 hash over all format names and data (in
    /// sorted order for determinism). If an existing entry has the
    /// same hash, its `captured_at` timestamp is updated to now
    /// (moving it to the top of the history), its `source_app` to the
    /// app of this copy, and no new data is stored. Returns `true` if
    /// a new entry was created, `false` if an existing entry was bumped.
    ///
    /// Either the whole entry is stored or nothing is: a failed file
    /// write or statement rolls the rows back and deletes the files
    /// this call already wrote.
    pub fn store_entry(&self, id: &str, capture: &Capture) -> Result<bool> {
        let content_hash = compute_content_hash(&capture.contents);
        let source_app = SqlValue::from(capture.source_app.clone());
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
                tx.execute(
                    "UPDATE clipboard_entries
                     SET captured_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                         source_app = ?2
                     WHERE id = ?1",
                    &[SqlValue::from(existing_id), source_app],
                )
                .context("bump the timestamp of the existing entry")?;
                return Ok(false);
            }

            tx.execute(
                "INSERT INTO clipboard_entries
                     (id, content_hash, primary_format, display_text, source_app)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                &[
                    SqlValue::from(id),
                    SqlValue::from(content_hash.as_str()),
                    SqlValue::from(stored_name(capture.primary_format())),
                    SqlValue::from(capture.display_text.as_str()),
                    source_app,
                ],
            )
            .context("insert the entry")?;

            for content in &capture.contents {
                let format = content.format();
                let name = stored_name(format);
                let bytes = stored_bytes(content);
                let in_a_file =
                    format == ClipFormat::Image || bytes.len() > MAX_INLINE_STORAGE_BYTES;
                let (data, file_key) = if in_a_file {
                    // The key is derived from "{id}-{format}" so each
                    // format gets its own file.
                    let extension = file_extension(format);
                    let key = StorageKey::new(&format!("{id}-{name}"));
                    self.files
                        .store(&key, &bytes, extension)
                        .context("store file content")?;
                    written.push((key.clone(), extension));
                    (None, Some(key.to_string()))
                } else {
                    (Some(bytes.into_owned()), None)
                };
                tx.execute(
                    "INSERT INTO clipboard_content (entry_id, format, data, file_key)
                     VALUES (?1, ?2, ?3, ?4)",
                    &[
                        SqlValue::from(id),
                        SqlValue::from(name),
                        SqlValue::from(data),
                        SqlValue::from(file_key),
                    ],
                )
                .with_context(|| format!("insert the content of the {name} format"))?;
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
        let entries_by_format: HashMap<ClipFormat, u64> = self
            .sql
            .query_map(
                "SELECT primary_format, COUNT(*) FROM clipboard_entries
                 GROUP BY primary_format",
                &[],
                |row| {
                    Ok((
                        stored_format(&row.get::<String>(0)?)?,
                        row.get::<i64>(1)? as u64,
                    ))
                },
            )
            .context("count the entries per format")?
            .into_iter()
            .collect();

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
            total_entries: entries_by_format.values().sum(),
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
            if let Err(e) = self.files.delete(&key, file_extension(*format)) {
                log::warn!("clipboard: remove file of a deleted entry: {e:#}");
            }
        }
    }
}

/// Collect the `(format, file_key)` rows a query selects, before the
/// cascade of a delete removes them.
fn file_rows(tx: &SqlTransaction<'_>, sql: &str, params: &[SqlValue]) -> Result<Vec<FileRow>> {
    tx.query_map(sql, params, |row| {
        Ok((stored_format(&row.get::<String>(0)?)?, row.get(1)?))
    })
}

// =========================================================
// Helpers
// =========================================================

/// A row of `id, captured_at, display_text, primary_format` as the list
/// shows it.
fn list_entry(row: &SqlRow) -> Result<ClipboardListEntry> {
    let display_text: String = row.get(2)?;
    let line = list_text(&display_text);
    // Only a text whose row would show nothing is checked whole for being
    // blank.
    let blank = if line.is_empty() {
        BlankText::of(&display_text)
    } else {
        None
    };
    Ok(ClipboardListEntry {
        id: row.get(0)?,
        captured_at: row.get(1)?,
        display_text: line,
        primary_format: stored_format(&row.get::<String>(3)?)?,
        blank,
    })
}

/// Compute a deterministic blake3 hash over all contents.
///
/// Formats are sorted by name before hashing so the result is
/// independent of capture order. Each format contributes its name
/// (as UTF-8) followed by its stored bytes, with a length prefix
/// to prevent ambiguous concatenation.
fn compute_content_hash(contents: &[ClipContent]) -> String {
    let mut sorted: Vec<(&str, &ClipContent)> = contents
        .iter()
        .map(|content| (stored_name(content.format()), content))
        .collect();
    sorted.sort_by_key(|(name, _)| *name);

    let mut hasher = blake3::Hasher::new();
    for (name, content) in sorted {
        let bytes = stored_bytes(content);
        hasher.update(&(name.len() as u32).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }

    hasher.finalize().to_hex().to_string()
}

/// The extension of a format's file in FileStorage.
fn file_extension(format: ClipFormat) -> &'static str {
    match format {
        ClipFormat::Image => "png",
        _ => "bin",
    }
}

/// The text a row shows: one line from the first visible character, with
/// each run of whitespace, line breaks included, as one space, cut at
/// [`MAX_LIST_DISPLAY_CHARS`]. The host's cleaning of a title removes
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
        if chars > MAX_LIST_DISPLAY_CHARS {
            break;
        }
    }
    truncate_chars(&line, MAX_LIST_DISPLAY_CHARS)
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
