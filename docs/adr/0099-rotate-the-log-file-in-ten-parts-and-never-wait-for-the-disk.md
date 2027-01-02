# 99. Rotate the log file in ten parts and never wait for the disk

Date: 2026-11-18

## Status

Accepted

## Context

A release build writes its log records to the file `torchsnap.log` (ADR 98).
Records keep coming as long as Torchsnap is used, so the file needs a limit,
and old records have to go at some point.

Records are written by every thread, also by the main thread, which draws
the windows. A disk can take long to answer. If the thread that logs waited
for it, the windows would stand still.

## Decision

**Ten files stay, each of up to 5 MiB.** When a line would take
`torchsnap.log` past that size, the file is renamed to `torchsnap.log.1` and
a new one begins. The older files move up by one, and the oldest goes.
`torchsnap.log.1` stays plain text, and the ones from `torchsnap.log.2.gz`
to `torchsnap.log.9.gz` are compressed. A start of Torchsnap doesn't begin a
new file. It continues the one that is there.

**A thread that logs only hands over its line.** It puts the line into a
queue, and a thread of its own, the writer, does all the work on the disk.
The queue holds 256 lines. When it is full, the new line is dropped, so no
thread ever waits for the disk. Once there is room again, a line in the file
says how many were lost.

**Compressing waits until there is nothing to write.** Moving the files is
only a rename, which is done at once. Compressing 5 MiB takes longer. So the
writer does it when the queue is empty, in small pieces, and looks at the
queue after each. Neither the next line nor a crash, which waits for the
last lines, is held up by it. What a quit leaves over is done at the next
start.

**A failure of the disk never ends Torchsnap.** A line that can't be written
is lost, and the next one tries again. A release build has no place to
report such a failure.

## Consequences

- The log takes at most about 50 MiB, and less because eight of the files
  are compressed.
- A quit waits until the queue is written. A crash waits at most half a
  second, so that a slow disk can't hang it, and a process that is killed
  doesn't wait at all. Both can lose the last lines.
- A burst of more lines than the queue holds leaves a gap in the file, and a
  line with the number of lost lines.
