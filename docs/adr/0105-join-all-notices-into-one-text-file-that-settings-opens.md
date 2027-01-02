# 105. Join all notices into one text file that Settings opens

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap ships the licence texts of what others made: the Rust crates
(ADR 104), the fonts and the icons, and some data and code in the repository.
Each text is a file of its own in the install. Whoever wants to read them
all has to look through a folder.

## Decision

Each bundle build joins all notices and licence texts into one text file,
`ACKNOWLEDGEMENTS.txt`. Settings has an "Acknowledgements" row in its About
section, and its button opens the file in the program that the system uses
for text files. So a reader finds everything in one place.

`tools/compose-acknowledgements` puts the file together, with a titled
section for each source. The texts themselves stay as they are. The file is
the same on macOS and Linux apart from the Rust crates, so it also has the
licence of the emoji font that ships only on Linux (ADR 150).

We rejected two other ways: a button that opens the folder with the licence
files, and a page inside the app.

## Consequences

- Every licence text ships twice, as the files of their own stay in the
  install. This makes an install about 0.5 MB larger.
- Whoever adds a font, an icon set or another part with a licence of its own
  adds its text to `tools/compose-acknowledgements`, or to
  `THIRD-PARTY-NOTICES`, which the tool takes in.
- A debug build that runs from the checkout has no joined file. The button
  opens `THIRD-PARTY-NOTICES` there.
