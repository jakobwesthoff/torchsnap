// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Schema & Types
//
// Database migration SQL, the entry types the history view
// shows, and gadget-level constants.
// =========================================================

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use anyhow::{Context as _, Result};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::clipboard::ClipFormat;

// =========================================================
// Constants
// =========================================================

pub const PLUGIN_ID: &str = "app-torchsnap-clipboard-manager";

/// The id of the gadget, built once from a literal that follows the id rule.
pub static ID: LazyLock<GadgetId> =
    LazyLock::new(|| GadgetId::new(PLUGIN_ID).expect("a literal that follows the id rule"));

// =========================================================
// Database Migration
// =========================================================

/// The migrations of the clipboard database, in the order they run.
pub const MIGRATIONS: &[&str] = &[MIGRATION_001, MIGRATION_002];

/// The first schema. A fresh profile runs it too, before
/// [`MIGRATION_002`] replaces its tables.
const MIGRATION_001: &str = "
CREATE TABLE clipboard_entries (
    id           TEXT PRIMARY KEY,
    captured_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    content_hash TEXT NOT NULL
);

CREATE INDEX idx_entries_captured_at ON clipboard_entries(captured_at DESC);
CREATE UNIQUE INDEX idx_entries_content_hash ON clipboard_entries(content_hash);

-- Raw clipboard content per format (text, html, rtf, files, image).
-- Small content (<=256KB) stored inline as data BLOB. Large content
-- or always-binary formats stored in FileStorage with a file_key ref.
CREATE TABLE clipboard_content (
    entry_id  TEXT NOT NULL REFERENCES clipboard_entries(id) ON DELETE CASCADE,
    format    TEXT NOT NULL,
    data      BLOB,
    file_key  TEXT,
    PRIMARY KEY (entry_id, format)
);

-- Derived human-readable display text, capped at MAX_DISPLAY_TEXT_CHARS.
CREATE TABLE clipboard_display (
    entry_id     TEXT PRIMARY KEY REFERENCES clipboard_entries(id) ON DELETE CASCADE,
    display_text TEXT NOT NULL DEFAULT ''
);

CREATE VIRTUAL TABLE clipboard_fts USING fts5(
    display_text,
    content='clipboard_display',
    content_rowid='rowid'
);

CREATE TRIGGER clipboard_fts_insert AFTER INSERT ON clipboard_display BEGIN
    INSERT INTO clipboard_fts(rowid, display_text)
        VALUES (new.rowid, new.display_text);
END;

CREATE TRIGGER clipboard_fts_delete AFTER DELETE ON clipboard_display BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, display_text)
        VALUES ('delete', old.rowid, old.display_text);
END;
";

/// The tables of the history: an entry with what its row shows, its
/// content per format, and the full-text index over the display text.
const MIGRATION_002: &str = "
-- Drops the history's tables and creates nearly the same ones, so the
-- history starts empty once. File lists change their encoding from JSON
-- to NUL-separated bytes, and old entries are not converted. The
-- full-text index moves to the key seq, which VACUUM cannot renumber as
-- it can a rowid without a column of its own. primary_format,
-- display_text and source_app are columns of the entry. The files of the
-- old entries go with the sweep that follows when the history opens.
DROP TABLE clipboard_fts;
DROP TABLE clipboard_display;
DROP TABLE clipboard_content;
DROP TABLE clipboard_entries;

CREATE TABLE clipboard_entries (
    seq            INTEGER PRIMARY KEY,
    id             TEXT NOT NULL UNIQUE,
    captured_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    content_hash   TEXT NOT NULL UNIQUE,
    primary_format TEXT NOT NULL
        CHECK (primary_format IN ('text', 'html', 'rtf', 'files', 'image')),
    -- What the entry shows as text, capped at MAX_DISPLAY_TEXT_CHARS.
    display_text   TEXT NOT NULL DEFAULT '',
    -- The app the content was copied from, where the system names it.
    source_app     TEXT
);

CREATE INDEX idx_entries_captured_at ON clipboard_entries(captured_at DESC);

-- The bytes of one format: inline in data, or in FileStorage under
-- file_key for an image and for content over MAX_INLINE_STORAGE_BYTES.
CREATE TABLE clipboard_content (
    entry_id TEXT NOT NULL REFERENCES clipboard_entries(id) ON DELETE CASCADE,
    format   TEXT NOT NULL
        CHECK (format IN ('text', 'html', 'rtf', 'files', 'image')),
    data     BLOB,
    file_key TEXT,
    CHECK ((data IS NULL) <> (file_key IS NULL)),
    PRIMARY KEY (entry_id, format)
);

CREATE VIRTUAL TABLE clipboard_fts USING fts5(
    display_text, content='clipboard_entries', content_rowid='seq'
);

-- An entry's display_text never changes, so the index follows inserts and
-- deletes only.
CREATE TRIGGER clipboard_fts_insert AFTER INSERT ON clipboard_entries BEGIN
    INSERT INTO clipboard_fts(rowid, display_text)
        VALUES (new.seq, new.display_text);
END;

CREATE TRIGGER clipboard_fts_delete AFTER DELETE ON clipboard_entries BEGIN
    INSERT INTO clipboard_fts(clipboard_fts, rowid, display_text)
        VALUES ('delete', old.seq, old.display_text);
END;
";

/// The name the database stores `format` under.
pub fn stored_name(format: ClipFormat) -> &'static str {
    match format {
        ClipFormat::Text => "text",
        ClipFormat::Html => "html",
        ClipFormat::Rtf => "rtf",
        ClipFormat::Files => "files",
        ClipFormat::Image => "image",
    }
}

/// The format the database stores under `name`.
pub fn stored_format(name: &str) -> Result<ClipFormat> {
    [
        ClipFormat::Text,
        ClipFormat::Html,
        ClipFormat::Rtf,
        ClipFormat::Files,
        ClipFormat::Image,
    ]
    .into_iter()
    .find(|format| stored_name(*format) == name)
    .with_context(|| format!("look up the clipboard format {name:?}"))
}

// =========================================================
// Entry Types
// =========================================================

/// Maximum length of the `display_text` stored in the database and
/// indexed by FTS. Capping at this bound keeps the DB and search
/// index at a reasonable size even for very large clipboard entries.
pub const MAX_DISPLAY_TEXT_CHARS: usize = 128_000;

/// Maximum display text length transmitted for list entries.
pub const MAX_LIST_DISPLAY_CHARS: usize = 40;

/// Content larger than this goes to FileStorage instead of inline BLOB.
pub const MAX_INLINE_STORAGE_BYTES: usize = 256 * 1024;

/// Lightweight entry for a row of the history. The detail is loaded
/// with `load_full_entry` once the selection rests on the row.
#[derive(Debug, Clone)]
pub struct ClipboardListEntry {
    pub id: String,
    pub captured_at: String,
    /// Display text truncated to [`MAX_LIST_DISPLAY_CHARS`] characters.
    pub display_text: String,
    /// The format that decides the row's icon.
    pub primary_format: ClipFormat,
    /// What the entry's text holds when it shows nothing; `None` for a
    /// text that shows something and for an entry without text.
    pub blank: Option<BlankText>,
}

/// A text that shows nothing, by what it holds, so its row gets a title
/// that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlankText {
    /// Only line breaks; `\r\n` counts once.
    LineBreaks(usize),
    Spaces(usize),
    Tabs(usize),
    /// Any other mix of whitespace and invisible characters, by its
    /// character count.
    Other(usize),
}

impl BlankText {
    /// `None` for an empty text and for one that shows something.
    pub fn of(text: &str) -> Option<Self> {
        if text.is_empty() || !torchsnap_ui_kit::text::is_blank(text) {
            return None;
        }
        if text.chars().all(|c| matches!(c, '\n' | '\r')) {
            let breaks = text.replace("\r\n", "\n").chars().count();
            return Some(Self::LineBreaks(breaks));
        }
        let count = text.chars().count();
        if text.chars().all(|c| c == ' ') {
            return Some(Self::Spaces(count));
        }
        if text.chars().all(|c| c == '\t') {
            return Some(Self::Tabs(count));
        }
        Some(Self::Other(count))
    }

    pub fn title(self) -> String {
        let counted =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        match self {
            Self::LineBreaks(n) => counted(n, "line break", "line breaks"),
            Self::Spaces(n) => counted(n, "space", "spaces"),
            Self::Tabs(n) => counted(n, "tab", "tabs"),
            Self::Other(n) => format!("Blank text ({})", counted(n, "character", "characters")),
        }
    }
}

/// A format's content for the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatData {
    /// Text or markup, stored inline.
    Text(String),
    /// The copied files' paths, stored inline.
    Files(Vec<PathBuf>),
    /// An image or large content, by the path of its stored file.
    Asset(PathBuf),
}

/// Full entry returned by `load_full_entry` when the user selects an
/// entry in the list.
#[derive(Debug, Clone)]
pub struct ClipboardHistoryEntry {
    pub id: String,
    pub captured_at: String,
    /// Full display text (up to [`MAX_DISPLAY_TEXT_CHARS`]).
    pub display_text: String,
    /// The format that decides what the detail shows.
    pub primary_format: ClipFormat,
    pub formats: HashMap<ClipFormat, FormatData>,
}

/// Statistics about the clipboard history, for the settings page.
#[derive(Debug, Clone)]
pub struct ClipboardStats {
    /// Total number of entries in the history.
    pub total_entries: u64,
    /// Number of entries per primary format.
    pub entries_by_format: HashMap<ClipFormat, u64>,
    /// Total storage size in bytes (inline blobs + file storage).
    pub total_size_bytes: u64,
}

#[cfg(test)]
#[path = "schema_tests.rs"]
mod tests;
