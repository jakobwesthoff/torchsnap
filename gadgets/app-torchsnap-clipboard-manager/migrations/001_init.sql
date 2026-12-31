-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- `seq` follows the time: the newest entry always has the highest number.
-- An entry that is copied again or brought to the front gets a new
-- `copied_at` and the highest `seq`, which it keeps if it has it already.
-- The list relies on this order.
-- Both indexes use `seq` as their rowid and return hits in rowid order, so
-- the newest hits come first without sorting.
CREATE TABLE clipboard_entries (
  seq INTEGER PRIMARY KEY,
  -- Part of the blake3 hash of the contents in hex: equal copies have equal
  -- ids.
  id TEXT NOT NULL UNIQUE,
  copied_at INTEGER NOT NULL,            -- Unix seconds
  primary_format TEXT NOT NULL
    CHECK (primary_format IN ('text', 'html', 'rtf', 'files', 'image')),
  title TEXT NOT NULL,
  source_app TEXT,
  -- Last, as it is long and reading a column behind it would read all of it.
  index_text TEXT NOT NULL
);
CREATE INDEX clipboard_entries_copied_at ON clipboard_entries (copied_at);
-- Listing every entry and counting the formats read this index and not the
-- texts in the table.
CREATE INDEX clipboard_entries_seq ON clipboard_entries (seq, primary_format);

-- The content of a format is the blob `<entry_id>/<format>`.
CREATE TABLE clipboard_content (
  entry_id TEXT NOT NULL REFERENCES clipboard_entries (id) ON DELETE CASCADE,
  format TEXT NOT NULL CHECK (format IN ('text', 'html', 'rtf', 'files', 'image')),
  -- The format of a picture's bytes, as `picture_name` writes it.
  image_format TEXT CHECK ((format = 'image') = (image_format IS NOT NULL)),
  size_bytes INTEGER NOT NULL,
  PRIMARY KEY (entry_id, format)
) WITHOUT ROWID;

-- Neither index keeps the number of words of each row, which only ranking
-- needs.

-- Whole words and their beginnings, for terms of one or two characters. Such a
-- term is a single word, so the index keeps no positions. A term of two words
-- would fail on it.
CREATE VIRTUAL TABLE clipboard_words USING fts5 (
  index_text, content = 'clipboard_entries', content_rowid = 'seq', prefix = '1 2',
  detail = none, columnsize = 0);
-- Any three characters in a row, for longer terms.
CREATE VIRTUAL TABLE clipboard_fragments USING fts5 (
  index_text, content = 'clipboard_entries', content_rowid = 'seq',
  tokenize = 'trigram remove_diacritics 1', columnsize = 0);

-- "Clear history" was asked for and is not done yet: every entry copied before
-- this time goes. The row stays until the text of all of them has left the
-- file.
CREATE TABLE clipboard_clear (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  before INTEGER NOT NULL                -- Unix seconds
);

-- The indexes read their text from the table, but FTS5 does not notice when
-- the table changes. These triggers tell it.
CREATE TRIGGER clipboard_entries_insert AFTER INSERT ON clipboard_entries BEGIN
  INSERT INTO clipboard_words (rowid, index_text) VALUES (new.seq, new.index_text);
  INSERT INTO clipboard_fragments (rowid, index_text) VALUES (new.seq, new.index_text);
END;
-- Taking a text out of the indexes is most of the work of a delete. An entry
-- that "Clear history" deletes leaves its text there, as both indexes are
-- rebuilt at the end.
CREATE TRIGGER clipboard_entries_delete AFTER DELETE ON clipboard_entries
WHEN NOT EXISTS (SELECT 1 FROM clipboard_clear WHERE old.copied_at < before) BEGIN
  INSERT INTO clipboard_words (clipboard_words, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_fragments (clipboard_fragments, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
END;
CREATE TRIGGER clipboard_entries_renumber AFTER UPDATE OF seq ON clipboard_entries BEGIN
  INSERT INTO clipboard_words (clipboard_words, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_fragments (clipboard_fragments, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_words (rowid, index_text) VALUES (new.seq, new.index_text);
  INSERT INTO clipboard_fragments (rowid, index_text) VALUES (new.seq, new.index_text);
END;
