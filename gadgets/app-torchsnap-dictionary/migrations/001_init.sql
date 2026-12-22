-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Dictionary gadget: the imported word list.
--
-- Every row of `entry`, `term` and `word` belongs to a generation. An
-- import writes the next generation while the gadget keeps answering from
-- `meta.active_gen`, and one short transaction switches over. A reader
-- filters on the active generation and never sees a half-written import.

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

-- One line of the word list, as it is shown. The id is unique across
-- generations, so the other tables name an entry by it alone.
CREATE TABLE entry (
    id   INTEGER PRIMARY KEY,
    gen  INTEGER NOT NULL,
    line INTEGER NOT NULL,
    de   TEXT NOT NULL,
    en   TEXT NOT NULL
);

-- Removing a generation finds its entries through this index.
CREATE INDEX entry_gen ON entry (gen);

-- A searchable key of an entry. The primary key is the lookup: the exact
-- key and every key that starts with a query are one range of it, within
-- one kind of term. `kind` is 2 for a headword (the first part of the
-- line), 1 for a form or phrase (a later part) and 0 for a sentence, the
-- order in which the search wants them. `synonyms` is how many synonyms
-- the part has, which breaks ties between exact hits.
CREATE TABLE term (
    gen      INTEGER NOT NULL,
    kind     INTEGER NOT NULL,
    key      TEXT NOT NULL,
    part     INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    lang     INTEGER NOT NULL,
    synonym  INTEGER NOT NULL,
    synonyms INTEGER NOT NULL,
    flags    INTEGER NOT NULL,
    PRIMARY KEY (gen, kind, key, part, entry_id, lang)
) WITHOUT ROWID;

-- The words of a multi-word key after its first word, for a search that
-- types a word from the middle of a phrase. `kind` is the term's: 2 for a
-- headword (the first part of the line), 1 for a form or phrase (a later
-- part) and 0 for a sentence.
CREATE TABLE word (
    gen      INTEGER NOT NULL,
    kind     INTEGER NOT NULL,
    key      TEXT NOT NULL,
    part     INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    lang     INTEGER NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (gen, kind, key, part, entry_id, lang, position)
) WITHOUT ROWID;
