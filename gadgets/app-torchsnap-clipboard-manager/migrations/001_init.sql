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
  -- blake3 of the contents in hex: equal copies have equal ids.
  id TEXT NOT NULL UNIQUE,
  copied_at INTEGER NOT NULL,            -- Unix seconds
  primary_format TEXT NOT NULL
    CHECK (primary_format IN ('text', 'html', 'rtf', 'files', 'image')),
  title TEXT NOT NULL,
  index_text TEXT NOT NULL,
  source_app TEXT
);
CREATE INDEX clipboard_entries_copied_at ON clipboard_entries (copied_at);
-- Listing every entry reads this index and not the texts in the table.
CREATE INDEX clipboard_entries_seq ON clipboard_entries (seq);

-- The content of a format is the blob `<entry_id>/<format>`.
CREATE TABLE clipboard_content (
  entry_id TEXT NOT NULL REFERENCES clipboard_entries (id) ON DELETE CASCADE,
  format TEXT NOT NULL CHECK (format IN ('text', 'html', 'rtf', 'files', 'image')),
  size_bytes INTEGER NOT NULL,
  PRIMARY KEY (entry_id, format)
) WITHOUT ROWID;

-- Whole words and their beginnings, for terms of one or two characters.
CREATE VIRTUAL TABLE clipboard_words USING fts5 (
  index_text, content = 'clipboard_entries', content_rowid = 'seq', prefix = '1 2');
-- Any three characters in a row, for longer terms.
CREATE VIRTUAL TABLE clipboard_fragments USING fts5 (
  index_text, content = 'clipboard_entries', content_rowid = 'seq',
  tokenize = 'trigram remove_diacritics 1');

-- The indexes read their text from the table, but FTS5 does not notice when
-- the table changes. These triggers tell it.
CREATE TRIGGER clipboard_entries_insert AFTER INSERT ON clipboard_entries BEGIN
  INSERT INTO clipboard_words (rowid, index_text) VALUES (new.seq, new.index_text);
  INSERT INTO clipboard_fragments (rowid, index_text) VALUES (new.seq, new.index_text);
END;
CREATE TRIGGER clipboard_entries_delete AFTER DELETE ON clipboard_entries BEGIN
  INSERT INTO clipboard_words (clipboard_words, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_fragments (clipboard_fragments, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
END;
CREATE TRIGGER clipboard_entries_renumber AFTER UPDATE OF seq ON clipboard_entries
WHEN new.seq <> old.seq BEGIN
  INSERT INTO clipboard_words (clipboard_words, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_fragments (clipboard_fragments, rowid, index_text)
    VALUES ('delete', old.seq, old.index_text);
  INSERT INTO clipboard_words (rowid, index_text) VALUES (new.seq, new.index_text);
  INSERT INTO clipboard_fragments (rowid, index_text) VALUES (new.seq, new.index_text);
END;
