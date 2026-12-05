// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The author's way to validate a tree as the host does. The model crate
//! cannot hold these methods, as it has no validator; they are traits on
//! its types, which the SDK's test harness re-exports.

use torchsnap_gadget_ui::ui::Node;
use torchsnap_gadget_ui::{Never, ScoredInline};
use torchsnap_ui_kit::Icon;

use crate::valid::{ValidInline, ValidNode};
use crate::valid_view::ValidView;
use crate::validate::{Resolve, resolve_content, resolve_inline, resolve_view};
use crate::{Caps, Checked, Refusal, RefusalKind};

/// Validates the inline view of a row.
pub trait ValidateInline<M> {
    /// Encode and validate with the host's caps, as the host does after
    /// the call: the outcome an author's test sees is the host's.
    fn validate_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<Checked<ValidInline<Icon>>, Refusal>;

    /// [`validate_with`](Self::validate_with), then the resolver over what
    /// the inline keeps.
    fn validate_resolving<R: Resolve>(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
        resolve: &mut R,
    ) -> Result<Checked<ValidInline<R::Icon>>, Refusal> {
        Ok(resolve_inline(self.validate_with(messages)?, resolve))
    }
}

impl<M> ValidateInline<M> for ScoredInline<M> {
    fn validate_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<Checked<ValidInline<Icon>>, Refusal> {
        let wire = self.encode_with(messages).map_err(|error| Refusal {
            kind: RefusalKind::ActionNotEncodable,
            detail: error.to_string(),
        })?;
        crate::validate::validate_inline(&wire, &Caps::HOST)
    }
}

/// An author's check: a warning for each code node, or markdown with
/// links, that has no key and follows a sibling without one. Its key path
/// counts it among such siblings, so one that a `.when(..)` adds before it
/// resets its scroll or its focused link.
fn warn_unkeyed_state(checked: &mut Checked<ValidView<Icon>>) {
    use crate::valid::ValidKind;
    fn walk(node: &ValidNode<Icon>, found: &mut Vec<String>) {
        let at_risk = match node.kind() {
            ValidKind::Code { .. } => true,
            // A cheap test for a link, as the model crate parses no
            // markdown; a false alarm costs a key.
            ValidKind::Markdown { source } => source.contains("]("),
            _ => false,
        };
        let after_unkeyed = node
            .key_path()
            .rsplit_once("/#")
            .is_some_and(|(_, count)| count != "0");
        if at_risk && node.key().is_none() && after_unkeyed {
            found.push(node.path().to_owned());
        }
        match node.kind() {
            ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
                children.iter().for_each(|child| walk(child, found));
            }
            ValidKind::Scroll { child } => walk(child, found),
            _ => {}
        }
    }
    let view = &checked.value;
    let mut found = Vec::new();
    for node in view
        .header()
        .iter()
        .chain(view.between())
        .chain(view.footer())
    {
        walk(node, &mut found);
    }
    if let Some(split) = view.split() {
        match split.second() {
            crate::valid_view::ValidPane::Detail(detail) => {
                if let Some(content) = detail.content() {
                    walk(content, &mut found);
                }
            }
            crate::valid_view::ValidPane::Content(node) => walk(node, &mut found),
        }
    }
    for path in found {
        checked.diagnostics.push(crate::Diagnostic {
            kind: crate::DiagnosticKind::UnkeyedState,
            path,
            detail: "this node has no key and follows a sibling without one, so its scroll or focused link resets when such a sibling comes or goes; give it a key".to_owned(),
        });
    }
}

/// An author's check: a warning when what stands above a view's split is
/// estimated taller than half the view's area. The list pane keeps one
/// row at least and the content above is clipped to the rest, so a tall
/// header leaves a list of few rows.
fn warn_tall_above_split(checked: &mut Checked<ValidView<Icon>>) {
    use crate::height::estimate_valid_height;
    use torchsnap_gadget_ui::layout::{AREA_ESTIMATE, HOST, INLINE_MAX_HEIGHT, INLINE_MIN_HEIGHT};
    let view = &checked.value;
    let Some(split) = view.split() else {
        return;
    };
    let above = split.above();
    let nodes = view.header()[..above.header]
        .iter()
        .chain(&view.between()[..above.between]);
    let mut height: f32 = nodes.map(|node| estimate_valid_height(node, &HOST)).sum();
    if let Some(inline) = view.inline().filter(|_| above.inline) {
        height += (estimate_valid_height(inline.content(), &HOST) + 2.0 * HOST.frame_padding_y)
            .clamp(INLINE_MIN_HEIGHT, INLINE_MAX_HEIGHT);
    }
    if height > AREA_ESTIMATE / 2.0 {
        let path = split.path().to_owned();
        checked.diagnostics.push(crate::Diagnostic {
            kind: crate::DiagnosticKind::TallAboveSplit,
            path,
            detail: format!(
                "the content above the split is about {height} points tall, over half of the view's area of about {AREA_ESTIMATE}, so its list shows few rows"
            ),
        });
    }
}

/// An author's check: one warning for the accessory icons of a view's
/// list that have no label. An icon such as a pin says something the row
/// does not say in words, and a screen reader skips it without a label.
/// The host stays silent, since a decorative accessory icon is allowed.
fn warn_unlabelled_accessory_icons(checked: &mut Checked<ValidView<Icon>>) {
    let Some(collection) = checked.value.collection() else {
        return;
    };
    let mut first = None;
    let mut count = 0;
    for item in collection.items().iter().filter_map(|slot| slot.item()) {
        for accessory in item.accessories() {
            if matches!(
                accessory,
                crate::valid::ValidAccessory::Icon { label: None, .. }
            ) {
                first.get_or_insert_with(|| item.path().to_owned());
                count += 1;
            }
        }
    }
    if let Some(path) = first {
        checked.diagnostics.push(crate::Diagnostic {
            kind: crate::DiagnosticKind::UnlabelledIcon,
            path,
            detail: format!(
                "{count} accessory icons have no label, so a screen reader says nothing for them; give each one with Accessory::labelled_icon"
            ),
        });
    }
}

/// Validates a view's tree.
pub trait ValidateView<M> {
    /// Encode and validate as a view's tree with the host's caps, as the
    /// host does after a view's call: the outcome an author's test sees is
    /// the host's.
    fn validate_view_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<Checked<ValidView<Icon>>, Refusal>;

    /// [`validate_view_with`](Self::validate_view_with), then the resolver
    /// over what the view keeps.
    fn validate_view_resolving<R: Resolve>(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
        resolve: &mut R,
    ) -> Result<Checked<ValidView<R::Icon>>, Refusal> {
        Ok(resolve_view(self.validate_view_with(messages)?, resolve))
    }
}

impl<M> ValidateView<M> for Node<M> {
    fn validate_view_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<Checked<ValidView<Icon>>, Refusal> {
        let wire = self.encode_with(messages).map_err(|error| Refusal {
            kind: RefusalKind::ActionNotEncodable,
            detail: error.to_string(),
        })?;
        let mut checked = crate::validate::validate_view(&wire, &Caps::HOST)?;
        warn_unlabelled_accessory_icons(&mut checked);
        warn_tall_above_split(&mut checked);
        warn_unkeyed_state(&mut checked);
        // The window keeps a collection's items within 1 000 nodes; the
        // rest of the tree beyond as many leaves the window less room than
        // it asks for, and the SDK shortens it.
        let other = self.wire_nodes() - self.item_wire_nodes();
        if other > torchsnap_gadget_ui::window::WINDOW_NODES as usize {
            checked.diagnostics.push(crate::Diagnostic {
                kind: crate::DiagnosticKind::CrowdedWindow,
                path: "/".to_owned(),
                detail: format!(
                    "the tree has {other} nodes besides the collection's items, over the {} a window may take, so a long list gets a shorter window",
                    torchsnap_gadget_ui::window::WINDOW_NODES
                ),
            });
        }
        Ok(checked)
    }
}

/// Validates a content tree.
pub trait ValidateContent {
    /// Encode and validate as a content tree with the host's caps.
    fn validate(&self) -> Result<Checked<ValidNode<Icon>>, Refusal>;

    /// [`validate`](Self::validate), then the resolver over what the tree
    /// keeps.
    fn validate_resolving<R: Resolve>(
        &self,
        resolve: &mut R,
    ) -> Result<Checked<ValidNode<R::Icon>>, Refusal> {
        Ok(resolve_content(self.validate()?, resolve))
    }
}

impl ValidateContent for Node<Never> {
    fn validate(&self) -> Result<Checked<ValidNode<Icon>>, Refusal> {
        crate::validate::validate_content(&self.encode(), &Caps::HOST)
    }
}
