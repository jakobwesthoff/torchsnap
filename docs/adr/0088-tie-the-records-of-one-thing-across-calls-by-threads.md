# 88. Tie the records of one thing across calls by threads

Date: 2026-11-15

## Status

Accepted

## Context

The developer console shows log records, one row for each thing that
happened. Every call into a gadget has a number, and the records of that
call carry it, so the console can show them together (ADR 87).

Many things take more than one call. A gadget that loads a web page, for
example, asks for it in one call and gets the answer in a later one. A view
that the user has open causes a call for each change. The number of a call
does not tie such records together.

## Decision

**A record can name the threads it belongs to.** A thread here is not a
thread of the operating system. It is the group of all records about one
thing, such as a request, an open view, an install or an update. The console
can show the records of one thread alone.

A thread is named by a kind and an id, written as `request:12`. The kinds
are a fixed list in the code, `ThreadKind`. So two parts of the program can
both count from 1, and `request:12` still differs from `session:12`.

**Threads and the number of a call are independent.** A record can have
both, and it can be in several threads. A call into an open view that starts
a request, for example, belongs to the view and to the request. There is no
limit on the number of threads, as only code of Torchsnap sets them. A
gadget can't put its own records into a thread.

**A thread is only a name on a record.** Nothing opens or closes a thread,
lists the open ones or links one to another.

Code that runs gadgets sets a thread on the handle it writes its records
through, with `with_thread`. Other code uses the `log` crate, which knows no
threads. It passes the thread as the key-value `thread`, such as
`log::warn!(thread = "install:abc"; "...")`, and the console turns it into a
thread of the record.

## Consequences

- A producer that needs a thread of a new kind adds a variant to
  `ThreadKind`.
- A key-value `thread` with a text such as `request:12` always becomes a
  thread, also when the code meant something else by it. Any other value
  stays an ordinary field.
- A thread does not hold everything that has to do with its subject. When a
  gadget crashes in a call, the records after the crash carry only the
  number of that call.
