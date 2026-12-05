// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The FTS5 rebuild of a gadget's database
//
// `INSERT INTO t(t) VALUES('rebuild')` rebuilds the full-text index of
// an FTS5 table from its content, in time that grows with the size of
// the gadget's database. The host gives such a statement a time of its
// own, so it must be sure the statement is nothing else. It is, when the
// text is exactly that statement and the name is an FTS5 table whose
// content is rows of the gadget's own database:
//
// - a plain table or a view of that name, with a column of the same name,
//   can carry a trigger that runs any SQL for the same text, and SQLite
//   allows no trigger on a virtual table;
// - an FTS5 table with `content='x'` reads `x` for every row, so a view or
//   a virtual table `x` runs its own SQL, and a plain table's VIRTUAL
//   generated column is computed on every read;
// - the rebuild empties the table's shadow tables, and a foreign key of
//   another table that names one of them cascades into that table, whose
//   triggers run any SQL, with `PRAGMA foreign_keys` on;
// - an index or a trigger of the schema on a shadow table runs with every
//   row the rebuild writes there, and an expression index there makes an
//   FTS5 rebuild recurse without end.
//
// Everything this module cannot read with certainty answers "no", and the
// statement then runs under the limits of any other.
// =========================================================

use rusqlite::{Connection, OptionalExtension as _};

/// The table a statement rebuilds, when `sql` is exactly
/// `INSERT INTO <name>(<name>) VALUES('rebuild')`, optionally with a
/// trailing `;`, whitespace and comments between the tokens, and the
/// keywords and the command in any case. The table and the column name
/// are the same name, as FTS5's special commands write it. The name comes
/// back as the identifier it spells, without its quotes.
pub fn fts5_rebuild_target(sql: &str) -> Option<String> {
    let mut reader = Reader::new(sql);
    reader.keyword("INSERT")?;
    reader.keyword("INTO")?;
    let table = reader.identifier()?;
    reader.punctuation(b'(')?;
    let column = reader.identifier()?;
    reader.punctuation(b')')?;
    reader.keyword("VALUES")?;
    reader.punctuation(b'(')?;
    // SQLite compares an FTS5 command case-insensitively.
    let command = reader.string_literal()?;
    reader.punctuation(b')')?;
    // The one optional semicolon: a second statement, even an empty one,
    // is not this statement.
    reader.punctuation(b';');
    reader.end()?;
    (command.eq_ignore_ascii_case("rebuild") && table.eq_ignore_ascii_case(&column))
        .then_some(table)
}

/// Whether the rebuild of `name` runs only work that grows with `conn`'s
/// database: `name` is an FTS5 table, found as SQLite finds a name
/// without a schema (the temp schema, then main), and its content is its
/// own, or none, or a plain table of the same schema without a VIRTUAL
/// generated column.
pub fn bounded_by_size(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    let Some(found) = resolve(conn, name)? else {
        return Ok(false);
    };
    let Some(sql) = found.sql else {
        return Ok(false);
    };
    let Some(content) = fts5_content(&sql) else {
        return Ok(false);
    };
    if something_else_attaches_to_a_shadow_table(conn, name)?
        || a_foreign_key_names_a_shadow_table(conn, found.schema, name)?
    {
        return Ok(false);
    }
    let Some(content) = content else {
        return Ok(true);
    };
    content_is_a_plain_table(conn, found.schema, &content)
}

/// The tables FTS5 keeps its data in, named after the table.
const SHADOW_SUFFIXES: [&str; 5] = ["data", "idx", "docsize", "content", "config"];

/// Whether the schema holds an object other than FTS5's own on a shadow
/// table of the FTS5 table `name`: an index or a trigger that runs with
/// every row the rebuild writes there. The shadow tables themselves and
/// their automatic indexes, which have no text of their own, are FTS5's.
fn something_else_attaches_to_a_shadow_table(
    conn: &Connection,
    name: &str,
) -> rusqlite::Result<bool> {
    let shadows: Vec<String> = SHADOW_SUFFIXES
        .iter()
        .map(|suffix| format!("{name}_{suffix}"))
        .collect();
    // A temporary trigger or index can sit on a table of main, so both
    // schemas are read whichever one has the table.
    for master in [Schema::Main.master(), Schema::Temp.master()] {
        let mut statement = conn.prepare(&format!(
            "SELECT type, name, sql FROM {master} WHERE tbl_name COLLATE NOCASE IN (?1, ?2, ?3, ?4, ?5)"
        ))?;
        let rows = statement.query_map(rusqlite::params_from_iter(&shadows), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (kind, object, sql) = row?;
            let is_a_shadow_table = kind == "table"
                && shadows
                    .iter()
                    .any(|shadow| shadow.eq_ignore_ascii_case(&object));
            if !is_a_shadow_table && sql.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether a table of `schema` has a foreign key that names a shadow table
/// of the FTS5 table `name`. The foreign key's actions run when the rebuild
/// deletes from the shadow table, whatever `PRAGMA foreign_keys` says now,
/// since a gadget can turn it on before the rebuild.
fn a_foreign_key_names_a_shadow_table(
    conn: &Connection,
    schema: Schema,
    name: &str,
) -> rusqlite::Result<bool> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.\"table\" FROM {} AS m, pragma_foreign_key_list(m.name, ?1) AS f \
         WHERE m.type = 'table'",
        schema.master()
    ))?;
    let targets = statement.query_map([schema.name()], |row| row.get::<_, String>(0))?;
    for target in targets {
        let target = target?;
        let target = target.as_bytes();
        let named_like_a_shadow = SHADOW_SUFFIXES.iter().any(|suffix| {
            target.len() == name.len() + 1 + suffix.len()
                && target[..name.len()].eq_ignore_ascii_case(name.as_bytes())
                && target[name.len()] == b'_'
                && target[name.len() + 1..].eq_ignore_ascii_case(suffix.as_bytes())
        });
        if named_like_a_shadow {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where SQLite's own name lookup of an unqualified name ends up.
struct Found {
    schema: Schema,
    sql: Option<String>,
}

#[derive(Clone, Copy)]
enum Schema {
    Temp,
    Main,
}

impl Schema {
    fn master(self) -> &'static str {
        match self {
            Self::Temp => "temp.sqlite_master",
            Self::Main => "main.sqlite_master",
        }
    }

    /// The schema argument of the table-valued pragmas.
    fn name(self) -> &'static str {
        match self {
            Self::Temp => "temp",
            Self::Main => "main",
        }
    }
}

/// The table or view `name` stands for: the temp schema first, then main.
/// A view is found too, so that it shadows a table of the same name in
/// the other schema; its text is no `CREATE VIRTUAL TABLE`, so the
/// reader of that text turns it down.
fn resolve(conn: &Connection, name: &str) -> rusqlite::Result<Option<Found>> {
    for schema in [Schema::Temp, Schema::Main] {
        let found = conn
            .query_row(
                &format!(
                    "SELECT sql FROM {} \
                     WHERE name = ?1 COLLATE NOCASE AND type IN ('table', 'view') LIMIT 1",
                    schema.master()
                ),
                [name],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        if let Some(sql) = found {
            return Ok(Some(Found { schema, sql }));
        }
    }
    Ok(None)
}

/// A plain table of `schema` named `content`, none of whose columns is a
/// VIRTUAL generated column (`hidden` 2 in `table_xinfo`; a STORED one,
/// 3, is computed when the row is written).
fn content_is_a_plain_table(
    conn: &Connection,
    schema: Schema,
    content: &str,
) -> rusqlite::Result<bool> {
    let table = conn
        .query_row(
            &format!(
                "SELECT sql FROM {} WHERE name = ?1 COLLATE NOCASE AND type = 'table'",
                schema.master()
            ),
            [content],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?;
    let Some(Some(sql)) = table else {
        return Ok(false);
    };
    if starts_with_ignore_case(&sql, "CREATE VIRTUAL TABLE") {
        return Ok(false);
    }
    let virtual_columns: i64 = conn.query_row(
        "SELECT count(*) FROM pragma_table_xinfo(?1, ?2) WHERE hidden = 2",
        [content, schema.name()],
        |row| row.get(0),
    )?;
    Ok(virtual_columns == 0)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// The `content` option of the FTS5 table that the stored `CREATE VIRTUAL
/// TABLE` text `sql` made. `None` when the text is not an FTS5 table or
/// cannot be read; `Some(None)` for a table with its own content or with
/// `content=''`; `Some(Some(name))` for the table `name`.
fn fts5_content(sql: &str) -> Option<Option<String>> {
    let mut reader = Reader::new(sql);
    reader.keyword("CREATE")?;
    reader.keyword("VIRTUAL")?;
    reader.keyword("TABLE")?;
    reader.identifier()?;
    reader.keyword("USING")?;
    if !reader.identifier()?.eq_ignore_ascii_case("fts5") {
        return None;
    }
    reader.punctuation(b'(')?;
    let mut content: Option<String> = None;
    let mut seen = false;
    loop {
        reader.skip_blank();
        // A quoted word is a column name, even before an `=`.
        if matches!(reader.peek(), Some(b'"' | b'`' | b'[' | b'\'')) {
            reader.skip_argument()?;
        } else {
            let key = reader.bare_word()?;
            if reader.punctuation(b'=').is_some() {
                let value = reader.word()?;
                if names_content(&key) {
                    // FTS5 refuses a second one when it creates the table.
                    if seen {
                        return None;
                    }
                    seen = true;
                    content = (!value.is_empty()).then_some(value);
                }
            } else {
                reader.skip_argument()?;
            }
        }
        if reader.punctuation(b',').is_some() {
            continue;
        }
        reader.punctuation(b')')?;
        return Some(content);
    }
}

/// Whether FTS5 reads the option name `key` as `content`: it takes any
/// non-empty prefix of an option's name for the option, in any case, and
/// asks for `prefix` and `tokenize` first, which no prefix of `content`
/// matches. `content_rowid` and the other longer names are no prefix of it.
fn names_content(key: &str) -> bool {
    "content"
        .as_bytes()
        .get(..key.len())
        .is_some_and(|start| !key.is_empty() && start.eq_ignore_ascii_case(key.as_bytes()))
}

/// SQLite's identifier characters: ASCII letters and digits, `_`, `$` and
/// every byte of a character past ASCII (`IdChar` in its tokenizer).
fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// A cursor over SQL text. Every method that reads a token skips blanks
/// and comments first and leaves the cursor where it was when it fails
/// with `None`, so a caller can try another reading.
struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Moves past whitespace, `-- line` comments and `/* block */`
    /// comments. A block comment that is not closed runs to the end, as
    /// in SQLite.
    fn skip_blank(&mut self) {
        let bytes = self.text.as_bytes();
        loop {
            match bytes.get(self.at) {
                Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0c) => self.at += 1,
                Some(b'-') if bytes.get(self.at + 1) == Some(&b'-') => {
                    self.at = self.text[self.at..]
                        .find('\n')
                        .map_or(bytes.len(), |end| self.at + end + 1);
                }
                Some(b'/') if bytes.get(self.at + 1) == Some(&b'*') => {
                    self.at = self.text[self.at + 2..]
                        .find("*/")
                        .map_or(bytes.len(), |end| self.at + 2 + end + 2);
                }
                _ => return,
            }
        }
    }

    /// The end of the text, nothing but blanks left.
    fn end(&mut self) -> Option<()> {
        self.skip_blank();
        (self.at == self.text.len()).then_some(())
    }

    /// `word`, in any case, as a whole word.
    fn keyword(&mut self, word: &str) -> Option<()> {
        let saved = self.at;
        self.skip_blank();
        let end = self.at + word.len();
        let bytes = self.text.as_bytes();
        let matches = bytes
            .get(self.at..end)
            .is_some_and(|found| found.eq_ignore_ascii_case(word.as_bytes()))
            && !bytes.get(end).copied().is_some_and(is_identifier_byte);
        if matches {
            self.at = end;
            Some(())
        } else {
            self.at = saved;
            None
        }
    }

    fn punctuation(&mut self, mark: u8) -> Option<()> {
        let saved = self.at;
        self.skip_blank();
        if self.peek() == Some(mark) {
            self.at += 1;
            Some(())
        } else {
            self.at = saved;
            None
        }
    }

    /// A word of identifier characters.
    fn bare_word(&mut self) -> Option<String> {
        let saved = self.at;
        self.skip_blank();
        let start = self.at;
        while self.peek().is_some_and(is_identifier_byte) {
            self.at += 1;
        }
        if self.at == start {
            self.at = saved;
            return None;
        }
        Some(self.text[start..self.at].to_owned())
    }

    /// An identifier: bare, or quoted with `"`, `` ` `` or `[`.
    fn identifier(&mut self) -> Option<String> {
        let saved = self.at;
        self.skip_blank();
        let word = match self.peek() {
            Some(b'"' | b'`' | b'[') => self.quoted(),
            _ => self.bare_word(),
        };
        if word.is_none() {
            self.at = saved;
        }
        word
    }

    /// A `'` string literal.
    fn string_literal(&mut self) -> Option<String> {
        let saved = self.at;
        self.skip_blank();
        let word = (self.peek() == Some(b'\''))
            .then(|| self.quoted())
            .flatten();
        if word.is_none() {
            self.at = saved;
        }
        word
    }

    /// The value of an FTS5 option: a bare word or a quoted one.
    fn word(&mut self) -> Option<String> {
        let saved = self.at;
        self.skip_blank();
        let word = match self.peek() {
            Some(b'"' | b'`' | b'[' | b'\'') => self.quoted(),
            _ => self.bare_word(),
        };
        if word.is_none() {
            self.at = saved;
        }
        word
    }

    /// The quoted word the cursor stands on, without its quotes. A quote
    /// character doubled inside stands for itself; `[` ends at `]` and
    /// has no escape.
    fn quoted(&mut self) -> Option<String> {
        let open = self.peek()?;
        let close = if open == b'[' { b']' } else { open };
        let mut word = String::new();
        let mut from = self.at + 1;
        loop {
            let end = from + self.text[from..].find(close as char)?;
            word.push_str(&self.text[from..end]);
            if open != b'[' && self.text.as_bytes().get(end + 1) == Some(&close) {
                word.push(close as char);
                from = end + 2;
            } else {
                self.at = end + 1;
                return Some(word);
            }
        }
    }

    /// Moves to the `,` or `)` that ends the argument the cursor is in,
    /// past quoted words, comments and nested parentheses. `None` when the
    /// text ends first.
    fn skip_argument(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            self.skip_blank();
            match self.peek()? {
                b'"' | b'`' | b'[' | b'\'' => {
                    self.quoted()?;
                }
                b'(' => {
                    depth += 1;
                    self.at += 1;
                }
                b')' if depth > 0 => {
                    depth -= 1;
                    self.at += 1;
                }
                b',' | b')' => return Some(()),
                _ => self.at += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests;
