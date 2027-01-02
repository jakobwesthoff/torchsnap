# 140. Name the version at each start and record what happened without what may be secret

Date: 2027-01-01

## Status

Accepted

Amends [40. Write records at the chosen level to a log file in release builds](0040-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

A log file is read to learn what Torchsnap did: what was searched and run,
whether a clipboard copy arrived, what a request came back with. Those
records name what a user typed and what they worked with, and a user attaches
the file to a bug report. A reader of the file also needs to know which
version wrote it, at whatever level the user chose.

## Decision

- The app writes `Started Torchsnap <version>` at Info when it starts. The log
  file takes this record at every level but `off`. With `off` Torchsnap writes
  nothing.
- The records of a search, of an entry that was run, of a clipboard copy, of
  what a gadget did with it, of a clean-up and of an HTTP request are at Debug.
- The record of a search holds the typed text.
- No record holds clipboard contents. An item of a gadget's view is recorded
  by the view's name alone, as its title can be a clipboard copy.
- A URL in the typed text, in an entry's id or title and in an HTTP request is
  recorded without its query, its fragment and the user and password before its
  host. The reason of a failed request is the kind of the error and its root
  cause, as the whole chain of the HTTP client names the full URL.

## Consequences

- The log file of a release build is created at every start unless the level
  is `off`, also when nothing went wrong.
- A user who switches the file on while Torchsnap runs has no version line in
  it until the next start.
- A gadget's own records and other host records write URLs as they are, as
  ADR 40 says.
