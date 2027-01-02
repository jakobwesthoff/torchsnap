# 111. Bound a gadget's calls by one deadline and report slow ones

Date: 2026-11-20

## Status

Accepted

## Context

A gadget is a WebAssembly component that anyone can write and the user
installs. The host, the part of Torchsnap that runs the gadgets, calls its
functions, for example to get the results of a search. Such a call may never
come back: the gadget may hang in a loop, or wait for something that never
happens.

The host makes the calls of a gadget one at a time (ADR 107). So a call that
hangs stops everything the gadget does, and its thread is never free again.
The user only sees that nothing happens.

Wasmtime, the library that runs the gadgets, has two ways to stop a call.
With fuel, it counts the instructions of the gadget. With a deadline, it
checks at certain points of the gadget's code whether the time is up. Both
work only while the gadget's own code runs. A gadget can also wait inside a
function of the host, for example in a sleep, and there neither of them
stops it.

## Decision

**Every call into a gadget has a deadline, and the host stops a call that is
past it.** A search and the calls of a view get 60 seconds. All other calls,
such as the start, an action or a timer tick, get 120 seconds. Only the
calls while a gadget is being turned off have less time (ADR 109).

These times are much longer than any call should take. They are only there
for a call that has very likely hung. So passing the limit counts as a
crash, and the host starts the gadget again (ADR 186).

**The deadline is a point in time, and waiting counts.** For the user it
makes no difference whether a call computes or sleeps. So waits in the host
end at the same deadline too: a sleep, a SQL statement (ADR 114) and the
wait for the program that opens a link or a file. Only a `VACUUM` of the
gadget's database doesn't count, as its time depends on the size of the
database (ADR 189).

**The host uses the deadline of Wasmtime and not fuel.** In a measurement
with Winch, the one of Wasmtime's two compilers that Torchsnap does not use
(ADR 33), fuel made code that allocates a lot of memory 1.8 to 2.5 times
slower, while the deadline cost nothing that could be measured. Fuel also
counts an instruction that copies a large block of memory the same as a
small one.

**A slow call is reported long before its deadline.** The host reports a
search or a call of a view after 2 seconds, and any other call after 10. The
gadget's card in Settings then shows a note with the name of the call, and
the gadget's console gets a warning. The call goes on. When it ends, the
note disappears, and a second record says how long the call took.

**A stopped call says which limit it hit.** The time is one of several, as a
gadget is also stopped when it takes too much memory (ADR 112).

## Consequences

- A gadget must not do long work inside a call. Requests and commands run
  outside of it (ADR 108), and long computations run as a job (ADR 143).
- A new function of the host that can wait has to end at the deadline of the
  call. The deadline of Wasmtime does not reach it there.
- Stopping the program that opens a link does not always stop the link from
  opening, as the program may already have passed it on to the system.
- The limits are first values and were not measured with real gadgets. They
  are in `crates/torchsnap-gadget-runtime/src/runtime/limits.rs`.
