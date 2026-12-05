// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the `MarkdownView`. The sample notes are demo content, not
//! strings of the product.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Window};

use super::Story;
use crate::markdown::parse::parse;
use crate::markdown::view::MarkdownView;

pub const STORIES: &[Story] = &[
    Story {
        group: "MarkdownView",
        name: "release notes",
        render: release_notes,
    },
    Story {
        group: "MarkdownView",
        name: "nested lists",
        render: nested_lists,
    },
    Story {
        group: "MarkdownView",
        name: "code and inline styles",
        render: code_and_inline,
    },
    Story {
        group: "MarkdownView",
        name: "dropped content",
        render: dropped_content,
    },
];

/// A view whose links go nowhere: the gallery has no opener.
fn view(id: &'static str, markdown: &str) -> AnyElement {
    MarkdownView::new(id, Rc::new(parse(markdown)), |_, _, _| {}).into_any_element()
}

fn release_notes(_: &mut Window, _: &mut App) -> AnyElement {
    view(
        "story-markdown-notes",
        "## [0.17.0] - 2026-12-01\n\n### Added\n\n- The calculator accepts `0xff` literals.\n- Control API: `snapshot` reports the \
         [launcher state](https://torchsnap.app/docs).\n\n### Fixed\n\n- A **WASM** gadget's shortcuts register at start.\n",
    )
}

fn nested_lists(_: &mut Window, _: &mut App) -> AnyElement {
    view(
        "story-markdown-lists",
        "- First\n  - Inner one\n  - Inner two\n    - Third level\n- Second\n\n3. Three\n4. Four\n   - With a child\n",
    )
}

fn code_and_inline(_: &mut Window, _: &mut App) -> AnyElement {
    view(
        "story-markdown-code",
        "Plain, *emphasis*, **strong**, `inline code` and a [link](https://example.com).\n\n```\nlet total = items.len();\nprintln!(\"{total}\");\n```\n",
    )
}

/// What the parser drops: nothing of this may show as markup or link.
fn dropped_content(_: &mut Window, _: &mut App) -> AnyElement {
    view(
        "story-markdown-dropped",
        "Text before <b>raw html</b> and ![an image](https://example.com/a.png) after.\n\n\
         <script>alert(1)</script>\n\n[Script link](javascript:alert(1)) keeps its text.\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_names_are_unique() {
        assert_eq!(crate::gallery::first_duplicate(STORIES), None);
    }
}
