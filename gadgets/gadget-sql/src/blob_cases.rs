// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cases of a gadget's blob calls. The host and the SDK's fake both run
//! them, so that a gadget's test meets what the host does.
//!
//! Every case starts on an empty database of [`DATABASE_BYTES`] with a
//! transaction open. A commit or a rollback that succeeds begins the next
//! one.

use std::borrow::Cow;

use Answer::{Content, Deleted, Done, Fails, Keys, Missing};
use Step::{
    Append, AppendZeros, Commit, CopyBlob, Create, Delete, DropWriter, Fill, Finish, Hold,
    ListKeys, Open, Put, PutZeros, ReadHeld, Rollback, RolledBackBySqlite,
};

/// The size bound of the database of a case.
pub const DATABASE_BYTES: u64 = 3 * 512 * 1024;

/// One call of a gadget.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    /// `put-blob` of these bytes under the key.
    Put(&'static str, &'static [u8]),
    /// `put-blob` of this many zeros under the key.
    PutZeros(&'static str, usize),
    Create(&'static str),
    /// `append` to the writer of the last `Create`.
    Append(&'static [u8]),
    Finish,
    /// `append` of this many zeros.
    AppendZeros(usize),
    /// Drops the writer.
    DropWriter,
    /// `open-blob` of the first key, then `put-blob` of it under the second.
    CopyBlob(&'static str, &'static str),
    /// A row of this many bytes in a table of the gadget's own.
    Fill(usize),
    Delete(&'static str),
    /// `open-blob`, then a read of the whole content.
    Open(&'static str),
    /// `open-blob` of a stored blob, which the gadget keeps.
    Hold(&'static str),
    /// A read of the whole content of the blob of the last `Hold`.
    ReadHeld,
    Commit,
    Rollback,
    /// An `INSERT OR ROLLBACK` that breaks a constraint, after which SQLite
    /// has undone the transaction and the gadget has not ended it yet.
    RolledBackBySqlite,
    /// `blob-keys` after this key.
    ListKeys(Option<&'static str>),
}

/// What a call answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// What `delete-blob` says.
    Deleted(bool),
    Missing,
    Content(Cow<'static, [u8]>),
    /// What `blob-keys` lists, the keys joined with a space.
    Keys(Cow<'static, str>),
    /// The call fails with the `sql-error` case of this name, or a read of
    /// a blob with the `blob-error` case.
    Fails(&'static str),
}

pub struct Case {
    pub name: &'static str,
    pub steps: &'static [(Step, Answer)],
}

const LONG_KEY: &str = match std::str::from_utf8(&[b'k'; 129]) {
    Ok(key) => key,
    Err(_) => unreachable!(),
};

pub const CASES: &[Case] = &[
    Case {
        name: "the keys of the stored blobs are listed in byte order",
        steps: &[
            (ListKeys(None), Keys(Cow::Borrowed(""))),
            (Put("b", b"x"), Done),
            (Put("a9", b"x"), Done),
            (Put("B", b"x"), Done),
            (Put("a10", b"x"), Done),
            (ListKeys(None), Keys(Cow::Borrowed("B a10 a9 b"))),
            (ListKeys(Some("a10")), Keys(Cow::Borrowed("a9 b"))),
            // `after` needs no blob of its own.
            (ListKeys(Some("a")), Keys(Cow::Borrowed("a10 a9 b"))),
            (ListKeys(Some("b")), Keys(Cow::Borrowed(""))),
        ],
    },
    Case {
        name: "an unfinished or deleted blob has no key",
        steps: &[
            (Put("a", b"x"), Done),
            (Create("b"), Done),
            (ListKeys(None), Keys(Cow::Borrowed("a"))),
            (Finish, Done),
            (ListKeys(None), Keys(Cow::Borrowed("a b"))),
            (Delete("a"), Deleted(true)),
            (ListKeys(None), Keys(Cow::Borrowed("b"))),
        ],
    },
    Case {
        name: "a blob that was put is read back, before the commit and after it",
        steps: &[
            (Put("a", b"hello"), Done),
            (Open("a"), Content(Cow::Borrowed(b"hello"))),
            (Commit, Done),
            (Open("a"), Content(Cow::Borrowed(b"hello"))),
        ],
    },
    Case {
        name: "a blob written in pieces opens once it is finished",
        steps: &[
            (Create("a"), Done),
            (Append(b"hel"), Done),
            (Append(b"lo"), Done),
            (Open("a"), Missing),
            (Finish, Done),
            (Open("a"), Content(Cow::Borrowed(b"hello"))),
            (Append(b"more"), Fails("invalid-statement")),
        ],
    },
    Case {
        name: "a key holds one blob",
        steps: &[
            (Put("a", b"first"), Done),
            (Put("a", b"second"), Fails("constraint")),
            (Create("a"), Fails("constraint")),
            (Open("a"), Content(Cow::Borrowed(b"first"))),
        ],
    },
    Case {
        name: "a key has 1 to 128 bytes",
        steps: &[
            (Put("", b"x"), Fails("invalid-statement")),
            (Put(LONG_KEY, b"x"), Fails("invalid-statement")),
            (Create(""), Fails("invalid-statement")),
        ],
    },
    Case {
        name: "one writer is open at a time",
        steps: &[
            (Create("a"), Done),
            (Create("b"), Fails("invalid-statement")),
            (Put("c", b"put beside it"), Done),
            (Finish, Done),
            (Create("b"), Done),
            (Finish, Done),
        ],
    },
    Case {
        name: "a commit waits for the writer",
        steps: &[
            (Create("a"), Done),
            (Commit, Fails("invalid-statement")),
            (Append(b"still open"), Done),
            (Finish, Done),
            (Commit, Done),
            (Open("a"), Content(Cow::Borrowed(b"still open"))),
        ],
    },
    Case {
        name: "a rollback takes the open writer along",
        steps: &[
            (Create("a"), Done),
            (Append(b"gone"), Done),
            (Rollback, Done),
            (Create("a"), Done),
            (Finish, Done),
        ],
    },
    Case {
        name: "no stored blob opens or reads until a transaction SQLite rolled back is ended",
        steps: &[
            (Put("a", b"hello"), Done),
            (Commit, Done),
            (Hold("a"), Done),
            (ReadHeld, Content(Cow::Borrowed(b"hello"))),
            (RolledBackBySqlite, Fails("constraint")),
            (Open("a"), Fails("invalid-statement")),
            (ReadHeld, Fails("other")),
            (ListKeys(None), Fails("invalid-statement")),
            (Rollback, Done),
            (ReadHeld, Content(Cow::Borrowed(b"hello"))),
            (Open("a"), Content(Cow::Borrowed(b"hello"))),
        ],
    },
    Case {
        name: "a writer of a rolled back transaction is closed",
        steps: &[
            (Create("a"), Done),
            (Rollback, Done),
            (Append(b"more"), Fails("invalid-statement")),
        ],
    },
    Case {
        name: "a failed append removes the blob and frees its key",
        steps: &[
            (Create("a"), Done),
            (AppendZeros(1024 * 1024), Fails("full")),
            (Create("a"), Done),
            (Finish, Done),
            (Commit, Done),
        ],
    },
    Case {
        name: "a stored blob is copied under a second key",
        steps: &[
            (Put("a", b"hello"), Done),
            (CopyBlob("a", "b"), Done),
            (Open("b"), Content(Cow::Borrowed(b"hello"))),
        ],
    },
    Case {
        name: "a database that rows filled into the reserve takes no blob",
        steps: &[
            (Fill(600_000), Done),
            (Create("a"), Fails("full")),
            (Put("a", b""), Fails("full")),
        ],
    },
    Case {
        name: "a dropped writer frees its key",
        steps: &[
            (Create("a"), Done),
            (Append(b"gone"), Done),
            (DropWriter, Done),
            (Open("a"), Missing),
            (Create("a"), Done),
            (Finish, Done),
            (Commit, Done),
        ],
    },
    Case {
        name: "a delete tells whether there was a blob",
        steps: &[
            (Delete("a"), Deleted(false)),
            (Put("a", b"x"), Done),
            (Delete("a"), Deleted(true)),
            (Open("a"), Missing),
        ],
    },
    Case {
        name: "a database without room leaves the transaction to make some",
        steps: &[
            (Put("small", b"x"), Done),
            (PutZeros("big", 1024 * 1024), Fails("full")),
            (Delete("small"), Deleted(true)),
            (Put("small", b"y"), Done),
            (Commit, Done),
            (Open("small"), Content(Cow::Borrowed(b"y"))),
        ],
    },
];
