# 115. Allow a gadget only the pragmas, functions and triggers that keep to its bounds

Date: 2026-11-20

## Status

Accepted

## Context

A gadget writes its own SQL, and the host, the part of Torchsnap that runs
the gadgets, runs it with SQLite (ADR 19). The host sets limits for that
SQL, such as a deadline (ADR 114) and a size for the database (ADR 116).

SQL itself has ways around such limits. A pragma, which is a setting of
SQLite, can change how much memory the connection takes. SQLite also has
functions that load native code into the process or show its internal data.
And each new version of SQLite can add more of both.

## Decision

**The host lists what a gadget may use and refuses everything else.** A
pragma or function that a later SQLite adds is therefore refused until
somebody has looked at it. The lists are in
`gadgets/gadget-sql/src/policy.rs`. In short:

- A gadget may change pragmas that affect only its own database or
  connection and cost neither time nor memory, such as `foreign_keys`. It
  may read the schema and the settings that the host chose, and check its
  database with `quick_check` and `integrity_check`.
- It may call SQLite's usual functions: text, numbers, dates, JSON,
  aggregates, window functions and full-text search.
- It may not read the table `dbstat`, which goes through the whole database
  in a single step that no deadline can stop.

**Some allowed functions can still be slow.** The time of `like`, `replace`,
`trim` and a few others grows with the product of the lengths of their
arguments, and nothing stops a single call. They stay allowed all the same.
A statement that hangs in one is given up (ADR 114), which costs only the
gadget that sent it.

We don't put functions of our own in place of `like` and `glob`, because
SQLite uses an index for a pattern only with its own. The pragma
`case_sensitive_like` is refused: when it fails halfway, it can change
`like` for every connection of the process.

**A function that is not allowed is also replaced.** SQLite asks the host
for permission when it reads a statement. But it does not ask about a
function that stands in the schema of an existing database, for example in
a `CHECK` constraint. So when the host opens the database, it puts a
function of the same name in place of each refused one, and that function
only returns an error.

A gadget may use `ALTER TABLE`. SQLite runs nine internal functions for it,
and there it prefers its own over our replacements. One of them trusts an
argument it does not check. So a gadget's SQL may not contain the names of
these functions at all, and a database whose schema contains one does not
open.

**Triggers may set each other off 16 levels deep.** Each level keeps memory
until the next one returns, and has an instruction limit of its own. The
actions of foreign keys count as levels too. A trigger may also set itself
off, within the same depth.

## Consequences

- A statement with anything that is not listed fails with an error. The
  fake of the database in the gadget SDK uses the same rules, so a gadget's
  own tests show it.
- Whoever updates SQLite has to decide on each new function. A test fails
  until the function is in the list of allowed or in the list of refused
  ones. There is no such test for pragmas, which are simply refused.
- The names of the nine functions are refused in a string or a comment as
  well, as the host only searches the text.
