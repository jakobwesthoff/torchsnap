---
title: "Let the editor state treat a masked text as one word"
kind: refactor
component: ui
status: needs-discussion
impact: low
origin: review
tags: [cleanup, simplification]
---
# Let the editor state treat a masked text as one word

A masked text field must not show where words begin, so every word command treats the whole text as one word. The field decides this in eight places instead of once in the state that knows what a word is. This comes from the cleanup review of 2026-12-26. One reviewer found it. It was read in the code and not tried.

## What is there now

`on_actions` in `crates/torchsnap-ui/src/text/text_field.rs` branches on `this.masked` for seven actions: delete word backward and forward, delete to the previous whitespace, move by word left and right, and select by word left and right. The double click in `on_mouse_down` is the eighth. A new word command that forgets the branch would show where the words of a password end. The product masks the secret fields of settings pages.

## Target shape

`EditorState` gets a `masked` flag. Its functions that find a word's start and end return the start and the end of the text while it is set. The eight branches go.

## To decide

The two are not quite the same today. With a part of a masked text selected, Option+Backspace calls `delete_to_start`, which ignores the selection and deletes everything before the caret. In an unmasked field the same key deletes only the selection.

1. **Delete only the selection, as in an unmasked field.** This comes for free with the new shape. It is a small change of behaviour.
2. **Keep today's behaviour.** The deletion then needs its own branch in `EditorState`.

I recommend 1. A selection that a key ignores looks like a mistake. How the secure text field of macOS behaves was not checked. Look there before deciding.

## Tests and done

`a_masked_field_treats_its_whole_text_as_one_word` and the other masked tests in `text_field_tests.rs`, and the word tests in `editor_state_tests.rs`. A new test covers the selection. It is done when `on_actions` no longer mentions `masked`.

## Against it

The branches are easy to read and tested. The gain is that a new command is safe without anybody thinking of it.

Effort: small.
