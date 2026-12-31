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

use Answer::{Content, Deleted, Done, Fails, Missing};
use Step::{
    Append, AppendZeros, Commit, CopyBlob, Create, Delete, DropWriter, Fill, Finish, Open, Put,
    PutZeros, Rollback,
};

/// The size bound of the database of a case.
pub const DATABASE_BYTES: u64 = 4 * 1024 * 1024;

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
    Commit,
    Rollback,
}

/// What a call answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// What `delete-blob` says.
    Deleted(bool),
    Missing,
    Content(Cow<'static, [u8]>),
    /// The call fails with the `sql-error` case of this name.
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
            (AppendZeros(8 * 1024 * 1024), Fails("full")),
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
            (Fill(3_300_000), Done),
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
            (PutZeros("big", 8 * 1024 * 1024), Fails("full")),
            (Delete("small"), Deleted(true)),
            (Put("small", b"y"), Done),
            (Commit, Done),
            (Open("small"), Content(Cow::Borrowed(b"y"))),
        ],
    },
];
