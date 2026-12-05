// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `PermissionList`: what an extension may do, grouped, with one line
//! per grant and the conditions of a grant under it. A review shows it
//! with icons, notes and change markers, a settings page without.

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Text, Window, div, px, svg,
};

use crate::a11y::{Accessible, Role};
use crate::controls::disclosure::Disclosure;
use crate::controls::{Badge, badge};
use crate::flex::{h_flex, v_flex};
use crate::text::label::ScaleStyled;
use crate::theme::{self, Theme};
use torchsnap_ui_kit::tokens::{Scale, TextSize};

/// A small label next to a grant, such as "Any arguments" or "New".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionTag {
    pub label: SharedString,
    pub scale: Scale,
}

impl PermissionTag {
    pub fn new(label: impl Into<SharedString>, scale: Scale) -> Self {
        Self {
            label: label.into(),
            scale,
        }
    }
}

/// A condition of a grant, shown on a line of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionLine {
    pub text: SharedString,
    pub tags: Vec<PermissionTag>,
}

impl PermissionLine {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            tags: Vec::new(),
        }
    }
}

/// One grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionEntry {
    pub text: SharedString,
    /// Draws the text struck through, for a grant a new version drops.
    pub removed: bool,
    pub tags: Vec<PermissionTag>,
    pub lines: Vec<PermissionLine>,
}

impl PermissionEntry {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            removed: false,
            tags: Vec::new(),
            lines: Vec::new(),
        }
    }
}

/// Grants that apply on another operating system, tucked into a
/// disclosure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherSystems {
    /// The disclosure's label.
    pub label: SharedString,
    pub entries: Vec<PermissionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionGroup {
    pub title: SharedString,
    /// The asset path of the group's icon.
    pub icon: Option<SharedString>,
    /// One sentence about every grant of the group.
    pub note: Option<SharedString>,
    /// A tag next to the title, such as "Broad access".
    pub tag: Option<PermissionTag>,
    pub entries: Vec<PermissionEntry>,
    pub other_systems: Option<OtherSystems>,
}

impl PermissionGroup {
    pub fn new(title: impl Into<SharedString>, entries: Vec<PermissionEntry>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            note: None,
            tag: None,
            entries,
            other_systems: None,
        }
    }
}

/// What a text node or a tag of the list is, for naming it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Node {
    Text,
    Tag,
}

type Namer = Box<dyn Fn(Node, &str) -> ElementId>;

#[derive(IntoElement)]
pub struct PermissionList {
    id: ElementId,
    groups: Vec<PermissionGroup>,
    gap: f32,
    namer: Option<Namer>,
    line_selector: Option<String>,
}

impl PermissionList {
    /// The list of `groups`. `id` must differ from the id of every other
    /// list in the window.
    pub fn new(id: impl Into<ElementId>, groups: Vec<PermissionGroup>) -> Self {
        Self {
            id: id.into(),
            groups,
            gap: 8.0,
            namer: None,
            line_selector: None,
        }
    }

    /// The space between two groups.
    #[must_use]
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Names the text nodes and tags. `namer` gets what a node is and its
    /// part (`group-0`, `group-0-entry-1`, `group-0-entry-1-line-0`, and
    /// so on). Without it a node is the part of the list's id.
    #[must_use]
    pub fn node_ids(mut self, namer: impl Fn(Node, &str) -> ElementId + 'static) -> Self {
        self.namer = Some(Box::new(namer));
        self
    }

    /// Gives the line of a grant the debug selector
    /// `<prefix>-<group>-<entry>-<line>`, for tests.
    #[must_use]
    pub fn line_selector(mut self, prefix: impl Into<String>) -> Self {
        self.line_selector = Some(prefix.into());
        self
    }
}

/// What the rendering of the list shares.
struct Draw {
    id: ElementId,
    namer: Option<Namer>,
    line_selector: Option<String>,
    theme: Theme,
    metrics: theme::Metrics,
}

impl Draw {
    fn node_id(&self, node: Node, part: &str) -> ElementId {
        match &self.namer {
            Some(namer) => namer(node, part),
            None => (self.id.clone(), SharedString::from(part.to_owned())).into(),
        }
    }

    fn text(&self, part: &str, string: SharedString) -> Text {
        Text::new(self.node_id(Node::Text, part), string)
    }

    fn tag(&self, part: &str, tag: &PermissionTag) -> AnyElement {
        let colour = badge::colours(tag.scale, &self.theme).0;
        Badge::filled(self.node_id(Node::Tag, part), tag.label.clone(), colour).into_any_element()
    }

    /// The line of text of a grant or condition, followed by its tags.
    fn line(
        &self,
        part: &str,
        text: &SharedString,
        removed: bool,
        tags: &[PermissionTag],
    ) -> gpui::Div {
        let mut row = h_flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_scale(TextSize::Sm, &self.metrics)
            .text_color(self.theme.colors.text_muted)
            .child(if removed {
                div().line_through().child(self.text(part, text.clone()))
            } else {
                div().child(self.text(part, text.clone()))
            });
        for (index, tag) in tags.iter().enumerate() {
            row = row.child(self.tag(&format!("{part}-tag-{index}"), tag));
        }
        row
    }

    fn entry(
        &self,
        part: &str,
        entry: &PermissionEntry,
        selector: &dyn Fn(usize) -> String,
    ) -> AnyElement {
        let mut block = v_flex().child(self.line(part, &entry.text, entry.removed, &entry.tags));
        for (index, line) in entry.lines.iter().enumerate() {
            let line_part = format!("{part}-line-{index}");
            let mut wrapper = div()
                .pl(px(12.))
                .child(self.line(&line_part, &line.text, false, &line.tags));
            if self.line_selector.is_some() {
                let selector = selector(index);
                wrapper = wrapper.debug_selector(move || selector.clone());
            }
            block = block.child(wrapper);
        }
        block.into_any_element()
    }

    fn group(&self, index: usize, group: &PermissionGroup) -> AnyElement {
        let part = format!("group-{index}");
        let mut heading = h_flex().items_center().gap(px(6.)).child(
            div()
                .text_scale(TextSize::Sm, &self.metrics)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(self.theme.colors.text_secondary)
                .child(self.text(&part, group.title.clone())),
        );
        if let Some(tag) = &group.tag {
            heading = heading.child(self.tag(&format!("{part}-tag"), tag));
        }
        let mut lines = v_flex().gap(px(2.)).min_w_0().child(heading);
        if let Some(note) = &group.note {
            lines = lines.child(
                div()
                    .text_scale(TextSize::Sm, &self.metrics)
                    .text_color(self.theme.colors.text_muted)
                    .child(self.text(&format!("{part}-note"), note.clone())),
            );
        }
        let prefix = self.line_selector.clone().unwrap_or_default();
        for (entry_index, entry) in group.entries.iter().enumerate() {
            let selector = |line: usize| format!("{prefix}-{index}-{entry_index}-{line}");
            lines =
                lines.child(self.entry(&format!("{part}-entry-{entry_index}"), entry, &selector));
        }
        if let Some(other) = &group.other_systems {
            // Grants for paths that exist on another system only stay out
            // of the way, but a reviewer can still read them.
            let mut disclosure = Disclosure::new(
                (
                    self.id.clone(),
                    SharedString::from(format!("{part}-other-systems")),
                ),
                other.label.clone(),
            );
            for (entry_index, entry) in other.entries.iter().enumerate() {
                let selector = |line: usize| format!("{prefix}-{index}-other-{entry_index}-{line}");
                disclosure = disclosure.child(self.entry(
                    &format!("{part}-other-{entry_index}"),
                    entry,
                    &selector,
                ));
            }
            lines = lines.child(disclosure);
        }
        let mut row = div()
            .id((self.id.clone(), SharedString::from(part)))
            .flex()
            .gap(px(8.));
        if let Some(path) = &group.icon {
            row = row.child(
                svg()
                    .path(path.clone())
                    .size(px(14.))
                    .mt(px(1.))
                    .flex_none()
                    .text_color(self.theme.colors.text_muted),
            );
        }
        Accessible::labelled(Role::Group, group.title.clone())
            .apply(row.child(lines))
            .into_any_element()
    }
}

impl RenderOnce for PermissionList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let draw = Draw {
            id: self.id,
            namer: self.namer,
            line_selector: self.line_selector,
            theme: Theme::of(cx),
            metrics: theme::metrics(cx),
        };
        v_flex().gap(px(self.gap)).children(
            self.groups
                .iter()
                .enumerate()
                .map(|(index, group)| draw.group(index, group)),
        )
    }
}

#[cfg(test)]
#[path = "permission_list_tests.rs"]
mod tests;
