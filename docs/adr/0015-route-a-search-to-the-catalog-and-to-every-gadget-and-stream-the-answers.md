# 15. Route a search to the catalog and to every gadget, and stream the answers

Date: 2026-03-25

## Status

Accepted

## Context

What the launcher finds comes from gadgets, and they are of two kinds. Some
have a list that is known beforehand, such as the installed apps. The host,
the part of Torchsnap that runs the gadgets, can hold such a list and search
it at once. Others make their results from what the user typed. The
calculator is one of them: it can't list every result before there is a
formula.

How long a gadget of the second kind takes varies. If the launcher waited
for the slowest one, it would show nothing until then.

Sometimes the user also knows which gadget they want. They type a prefix for
it, such as `=` for the calculator. Then no other gadget should answer.

## Decision

The host searches the known lists itself and asks the gadgets for the rest.
It hands each answer to the launcher as soon as it is there. A gadget can
offer a list, its catalog, or answer queries, or do both.

**The host searches the catalogs.** It matches the title and the keywords of
each entry against the query and ranks what fits. The launcher gets these
rows first. Nobody has to wait for a gadget here, as the catalogs are with
the host already (ADR 120).

**A gadget ranks its own answer.** The host asks all gadgets at the same
time and does not filter their rows again. It only adds the frecency, which
lifts what the user picks often (ADR 13). An answer can also bring one view
for the space above the results (ADR 84). Each row carries the id of the
gadget it came from. The host sets it, so no gadget can pass off its rows as
those of another.

**The launcher gets the answers one by one.** It keeps the rows of each
source apart and sorts them all into one list by their score. So a new
answer of one gadget replaces only the rows of that gadget. When the user
types on, a new search begins, and nothing of the old one reaches the list
any more.

**A prefix belongs to one gadget.** When the query starts with a prefix,
only the gadget that owns it is asked. It gets the query without the prefix
and is told which prefix it was. The host searches no catalog. When several
prefixes fit, the longest wins. A prefix can also open a view of the gadget,
and then there is no search at all. ADR 121 says where prefixes come from and
who owns one that two gadgets want.

**Without a prefix, every gadget is asked**, also one that has prefixes. A
gadget that wants to be asked only behind its prefixes says so in its
manifest (ADR 121). A gadget that has nothing to add answers with no list,
and the host passes nothing on. An empty list is an answer too: it removes
the rows the gadget had.

## Consequences

- The entries of the catalogs show at once, however slow another gadget is.
- Rows that arrive later can move the ones that are on the screen already,
  as all are sorted into one list.
- The scores of all gadgets end up in one order. A gadget that gives its
  rows high scores puts them above those of the others.
