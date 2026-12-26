---
title: "Say how an accepted ADR is kept true and what belongs in one"
kind: docs
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification]
---
# Say how an accepted ADR is kept true and what belongs in one

From the cleanup review of 2026-12-26. One reviewer read more than 50 of the 78 ADRs in full against the code. The decisions hold up well. Their form costs: the rule for keeping them is not the practice, sentences that a later ADR changed carry no mark, and many ADRs hold a full specification that also stands in the docs. Checked in the ADRs and in git.

## Changes a decision

ADR 0071 (Consolidate and renumber accepted ADRs only by exception and by explicit decision) and ADR 0001 (Record architecture decisions).

- **What they say.** ADR 0071, Context: "An accepted ADR stays as it is, and a changed decision becomes a new ADR that amends or supersedes the old one." Decision: "The way of ADR 1 stays the rule".
- **What they wanted.** An end to the repeated rewriting of all ADRs. That part stays.
- **What it costs today.**
  - The practice is different and better. `d1d96004b` (a renamed crate, ADR 0033 and 0050), `212aafe43` (`diskutil` for `hdiutil`, ADR 0024), `098bc7314` and `91842cf6d` (moved docs, ADR 0048 and 0032) all corrected the text in place. Nothing says that this is allowed or where it ends.
  - A new ADR puts "Amended by" into the status of the old one, but not which sentence it changes. The list below shows the sentences that mislead today.
  - An ADR that fixes unmeasured numbers and step by step behaviour turns a refactoring into a change of a decision. ADR 0044 and 0045 say "All values are first values." and then fix them, so tuning one needs a new ADR. ADR 0039 describes the picture pool with its 64 jobs, 8 waiting ones and 6 replacement threads, and two open todos replace that part and the settings writer beside it.
- **What would be lost.** The old text as a dated record in the file. Git keeps it.
- **The new ADR would say:**

  > An ADR describes what holds today. A name, a path, a tool or a number that changes without changing the decision is corrected in the ADR, in the same commit.
  >
  > A changed decision gets a new ADR, linked both ways. The same commit marks each sentence of the older ADR that no longer holds with `(changed by ADR n)`, at the sentence.
  >
  > An ADR records the decision, the reason, what was rejected and what follows. It names the crates, modules and the one type or constant a reader needs to find the code. A number chosen without a measurement is not part of the decision: the ADR names the constant that holds it. Behaviour in detail belongs in `docs/gadget-host.md`, `docs/development.md` or the module's documentation, and the ADR links there. Existing ADRs are cut down to this only when their subject changes anyway.
  >
  > Among the ADRs 1 to 70 no ADR overrides another. The consolidation of 2026-12-15 made their texts agree, so "Amends" between two of them means that they are related.

- **AGENTS.md, "ADRs", gets two bullets:**

      - Correct a name, a path, a tool or a number in place when the
        decision stays the same. When a new ADR changes a sentence of an
        older one, mark it `(changed by ADR n)` in the same commit.
      - Keep behaviour in detail and unmeasured numbers out of an ADR.
        They belong in `docs/` or in the code.

The last paragraph of the new ADR stands in for an edit of all 70 status blocks. Among ADRs 1 to 70 the links go in circles (5 amends 35, 35 amends 15, 15 amends 5), and 16 links point from a lower number to a higher one. One sentence tells a reader not to follow them for the newest text.

## The sentences to mark or correct with it

- ADR 0044, "Stamps": "A settings action carries none, so the requests it starts have no stamp." Changed by ADR 0077.
- ADR 0069: "A built-in gadget names its list at its registration" and "Clipboard names `GadgetPlatform::Macos`", and in Consequences "Clipboard is not registered on Linux". Changed by ADR 0075.
- ADR 0066, "The launch": "one of three outcomes". ADR 0075 adds a fourth.
- ADR 0026: "both at `0.16.0`", `HOST_GADGET_API` "`0.16`" and the log texts with 0.16. The API is at 0.17 (ADR 0075). Better without a number.
- ADR 0055: the CI job selects the profile "until the runner question is settled, then the variable goes". ADR 0073 settled it by keeping the profile on macOS.
- ADR 0033: the platform crate has "a macOS implementation, a recording fake and an implementation that refuses every call" (Linux is missing), `Icons::file_icon_png` (now `Icons::file_icon`), the trait `ClipboardOrigin` (replaced by ADR 0075), and "the one shipped target" (ADR 0070).

## To decide

1. The first two paragraphs, correct in place and mark. I recommend them. They describe what happens already and make an ADR readable alone.
2. The third, what belongs in an ADR. I recommend it as a rule for new ADRs and for old ones on touch. A rewrite of the long ones (14 have more than 200 lines) is not worth a project of its own. The risk is that a number somebody argued for gets lost, so measured and argued numbers stay.
3. The fourth. A cheap note. Without it nothing breaks.

Best argument against it: the detailed ADRs are accurate, and an agent working on gadget calls gets the whole truth from ADR 0044 in one read.

## Done when

The new ADR is accepted and linked, AGENTS.md has the two bullets, and the sentences above are marked or corrected.

Effort: small.

## Relations

- Relates to: [Refuse a source's pictures after a hung decode instead of shares, replacement threads and hung counting in the image pool](01M8MK065NNE451WA3YFWHGP0E-refuse-a-sources-pictures-after-a-hung-decode-instead-of-shares.md), whose part of ADR 0039 would be cut down when the work is done
- Relates to: [Set settings in the store's memory at once and save the file in the background, instead of drains that may be lost](01M8MK5XS64X526MX5TWK6DW3D-set-settings-in-the-stores-memory-at-once-and-save-the-file-in-the.md), the same for another part of ADR 0039
