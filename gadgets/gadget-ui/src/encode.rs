// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the display tree and the inline view into the wire table.

use std::fmt;

use crate::geometry::{CollectionLayout, RowSize};
use crate::inline::{Inline, ScoredInline};
use crate::item::{Accessory, Item, Scored};
use crate::node::{CollectionNode, EmptyNode, FactValue, ImageNode, Kind, Node};
use crate::panes::{Alt, ImageFit, ImageRef};
use crate::wire::{WireNode, WireTree};
use crate::{Action, Icon, Never, Prop, Slot, Value};

/// A message of an inline's action that could not be turned into the
/// command string the host stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeError {
    pub slot: Slot,
    pub reason: String,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} action does not encode: {}",
            self.slot.wire_name(),
            self.reason
        )
    }
}

impl std::error::Error for EncodeError {}

fn text_prop(name: &str, value: impl Into<String>) -> Prop {
    Prop::new(name, Value::Text(value.into()))
}

/// What turns an action's message into the command string the host
/// stores.
type Messages<'a, M> = dyn FnMut(&M) -> Result<String, String> + 'a;

/// Append a node of `kind` with no properties yet and return its index.
/// A parent is always pushed before its children, so every reference in
/// the table points forward.
fn reserve(nodes: &mut Vec<WireNode>, kind: &str, key: Option<&str>) -> u32 {
    let index = nodes.len() as u32;
    nodes.push(WireNode {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props: Vec::new(),
        children: Vec::new(),
    });
    index
}

/// Append `node` and, after it, everything below it. Returns the index
/// the node got.
fn push<M>(
    nodes: &mut Vec<WireNode>,
    node: &Node<M>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    match node.kind() {
        Kind::Inline(inline) => return push_inline(nodes, inline, None, messages),
        Kind::Collection(collection) => {
            return push_collection(nodes, node.key(), collection, messages);
        }
        _ => {}
    }

    let index = reserve(nodes, "", node.key());
    let mut children = Vec::new();
    let (kind, props) = match node.kind() {
        Kind::Stack(stack) => {
            for child in &stack.children {
                children.push(push(nodes, child, messages)?);
            }
            (
                "ts.stack",
                vec![
                    text_prop("axis", stack.axis.wire_name()),
                    text_prop("gap", stack.gap.wire_name()),
                    text_prop("align", stack.align.wire_name()),
                ],
            )
        }
        Kind::Group(group) => {
            for child in &group.children {
                children.push(push(nodes, child, messages)?);
            }
            ("ts.group", vec![text_prop("title", &group.title)])
        }
        Kind::Divider => ("ts.divider", Vec::new()),
        Kind::Spacer => ("ts.spacer", Vec::new()),
        Kind::Text(text) => {
            let mut props = vec![
                text_prop("text", &text.content),
                text_prop("style", text.style.wire_name()),
                text_prop("tone", text.tone.wire_name()),
            ];
            if !text.highlights.is_empty() {
                let offsets = text.highlights.iter().map(|&offset| i64::from(offset));
                props.push(Prop::new("highlights", Value::Ints(offsets.collect())));
            }
            if let Some(lines) = text.max_lines {
                props.push(Prop::new("max-lines", Value::Int(i64::from(lines))));
            }
            ("ts.text", props)
        }
        Kind::Icon(icon) => {
            let mut props = icon_props(&icon.icon);
            props.push(text_prop("size", icon.size.wire_name()));
            props.push(text_prop("tone", icon.tone.wire_name()));
            if let Some(label) = &icon.label {
                props.push(text_prop("label", label));
            }
            ("ts.icon", props)
        }
        Kind::Badge(badge) => (
            "ts.badge",
            vec![
                text_prop("label", &badge.label),
                text_prop("tone", badge.tone.wire_name()),
            ],
        ),
        Kind::Facts(facts) => {
            let mut labels = Vec::new();
            let mut kinds = Vec::new();
            let mut values = Vec::new();
            for (label, value) in &facts.facts {
                labels.push(label.clone());
                match value {
                    FactValue::Text(text) => {
                        kinds.push("text".to_owned());
                        values.push(text.clone());
                    }
                    FactValue::Time {
                        unix_seconds,
                        style,
                    } => {
                        kinds.push(style.wire_name().to_owned());
                        values.push(unix_seconds.to_string());
                    }
                }
            }
            (
                "ts.facts",
                vec![
                    Prop::new("labels", Value::Texts(labels)),
                    Prop::new("kinds", Value::Texts(kinds)),
                    Prop::new("values", Value::Texts(values)),
                ],
            )
        }
        Kind::Progress(progress) => {
            let mut props = vec![text_prop("label", &progress.label)];
            if let Some(fraction) = progress.fraction {
                props.push(Prop::new("fraction", Value::Float(fraction)));
            }
            ("ts.progress", props)
        }
        Kind::Time(time) => (
            "ts.time",
            vec![
                Prop::new("unix-seconds", Value::Int(time.unix_seconds)),
                text_prop("style", time.style.wire_name()),
            ],
        ),
        Kind::Empty(empty) => ("ts.empty", empty_props(empty)),
        Kind::Status(status) => ("ts.status", vec![text_prop("text", &status.text)]),
        Kind::Split(split) => {
            children.push(push(nodes, &split.first, messages)?);
            children.push(push(nodes, &split.second, messages)?);
            (
                "ts.split",
                vec![text_prop("share", split.share.wire_name())],
            )
        }
        Kind::Detail(detail) => {
            if let Some(content) = &detail.content {
                children.push(push(nodes, content, messages)?);
            }
            let props = match &detail.for_key {
                Some(key) => vec![text_prop("for", key)],
                None => Vec::new(),
            };
            ("ts.detail", props)
        }
        Kind::Scroll(scroll) => {
            children.push(push(nodes, &scroll.child, messages)?);
            ("ts.scroll", Vec::new())
        }
        Kind::Code(code) => {
            let mut props = vec![text_prop("text", &code.text)];
            if code.wrap {
                props.push(Prop::new("wrap", Value::Flag(true)));
            }
            ("ts.code", props)
        }
        Kind::Markdown(markdown) => ("ts.markdown", vec![text_prop("source", &markdown.source)]),
        Kind::Image(image) => ("ts.image", image_props(image)),
        Kind::Inline(_) | Kind::Collection(_) => unreachable!("pushed above"),
    };

    let slot = &mut nodes[index as usize];
    slot.kind = kind.to_owned();
    slot.props = props;
    slot.children = children;
    Ok(index)
}

/// An image names its source; the bytes of a bytes source travel beside
/// the tree, under the same key.
fn image_props(image: &ImageNode) -> Vec<Prop> {
    let (kind, source) = match &image.source {
        ImageRef::Asset(path) => ("asset", path.as_str()),
        ImageRef::Bytes { key, .. } | ImageRef::Key(key) => ("key", key.as_str()),
    };
    let mut props = vec![text_prop("source-kind", kind), text_prop("source", source)];
    match &image.alt {
        Alt::Text(text) => props.push(text_prop("alt", text)),
        Alt::Decorative => props.push(Prop::new("decorative", Value::Flag(true))),
    }
    if image.fit != ImageFit::Contain {
        props.push(text_prop("fit", image.fit.wire_name()));
    }
    props
}

fn empty_props(empty: &EmptyNode) -> Vec<Prop> {
    let mut props = vec![text_prop("title", &empty.title)];
    if let Some(description) = &empty.description {
        props.push(text_prop("description", description));
    }
    if let Some(icon) = &empty.icon {
        props.extend(icon_props(icon));
    }
    props
}

/// A collection: its items as children in the gadget's order, its section
/// table and its empty state as properties.
fn push_collection<M>(
    nodes: &mut Vec<WireNode>,
    key: Option<&str>,
    collection: &CollectionNode<M>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let index = reserve(nodes, "ts.collection", key);
    let mut props = vec![
        text_prop("label", &collection.label),
        Prop::new("total", Value::Int(i64::from(collection.total))),
    ];
    match collection.layout {
        CollectionLayout::Rows(size) => {
            props.push(text_prop("layout", "rows"));
            if size != RowSize::Single {
                props.push(text_prop("row-size", size.wire_name()));
            }
        }
        CollectionLayout::Grid(size, aspect) => {
            props.push(text_prop("layout", "grid"));
            props.push(text_prop("cell-size", size.wire_name()));
            props.push(text_prop("aspect", aspect.wire_name()));
        }
    }
    if collection.offset > 0 {
        props.push(Prop::new(
            "offset",
            Value::Int(i64::from(collection.offset)),
        ));
    }
    for (name, index) in [
        ("selected-index", collection.selected_index),
        ("select-index", collection.select_index),
        ("initial-index", collection.initial_index),
    ] {
        if let Some(index) = index {
            props.push(Prop::new(name, Value::Int(i64::from(index))));
        }
    }
    if let Some(initial) = &collection.initial {
        props.push(text_prop("initial", initial));
    }
    if collection.matcher.is_some() {
        props.push(text_prop("filter", "matcher"));
    }
    for (name, set) in [
        ("matcher-applied", collection.matcher_applied),
        ("no-matches", collection.no_matches),
    ] {
        if set {
            props.push(Prop::new(name, Value::Flag(true)));
        }
    }
    if collection.loading {
        props.push(Prop::new("loading", Value::Flag(true)));
    }

    // The table rides on the collection and not among the children, so a
    // list sent in part still names all of its sections. Sections that
    // hold no item are written all the same; the host drops them.
    if !collection.sections.is_empty() {
        let titles = collection.sections.iter().map(|s| s.title.clone());
        let firsts = collection.sections.iter().map(|s| s.first as i64);
        props.push(Prop::new("section-titles", Value::Texts(titles.collect())));
        props.push(Prop::new("section-firsts", Value::Ints(firsts.collect())));
    }
    let mut children = Vec::new();
    for item in &collection.items {
        children.push(push_item(nodes, item, None, messages)?);
    }

    if let Some(empty) = &collection.empty {
        let at = reserve(nodes, "ts.empty", None);
        let mut empty_props = empty_props(empty);
        if let Some(action) = &collection.empty_action {
            empty_props.extend(slot_props(Slot::Primary, action, messages)?);
        }
        nodes[at as usize].props = empty_props;
        props.push(Prop::new("empty", Value::Nodes(vec![at])));
    }

    let slot = &mut nodes[index as usize];
    slot.props = props;
    slot.children = children;
    Ok(index)
}

/// A row: a `ts.item` node, then the leaf nodes of its accessories, which
/// its `accessories` property names.
fn push_item<M>(
    nodes: &mut Vec<WireNode>,
    item: &Item<M>,
    score: Option<u32>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let actions = action_props(item.actions(), &mut *messages)?;
    let mut props = vec![text_prop("title", item.title_text())];
    if let Some(score) = score {
        props.push(Prop::new("score", Value::Int(i64::from(score))));
    }
    if let Some(subtitle) = item.subtitle_text() {
        props.push(text_prop("subtitle", subtitle));
    }
    for (name, offsets) in [
        ("title-highlights", item.title_highlight_offsets()),
        ("subtitle-highlights", item.subtitle_highlight_offsets()),
    ] {
        if !offsets.is_empty() {
            let ints = offsets.iter().map(|&offset| i64::from(offset)).collect();
            props.push(Prop::new(name, Value::Ints(ints)));
        }
    }
    if !item.keyword_list().is_empty() {
        props.push(Prop::new(
            "keywords",
            Value::Texts(item.keyword_list().to_vec()),
        ));
    }
    if let Some(icon) = item.icon_ref() {
        props.extend(icon_props(icon));
    }
    props.extend(actions);

    let index = reserve(nodes, "ts.item", Some(item.key()));
    let accessories: Vec<u32> = item
        .accessory_list()
        .iter()
        .map(|accessory| push_accessory(nodes, accessory))
        .collect();
    if !accessories.is_empty() {
        props.push(Prop::new("accessories", Value::Nodes(accessories)));
    }
    if let Some(cell) = item.cell_ref() {
        let at = push(nodes, cell.content(), &mut |never| match *never {})?;
        props.push(Prop::new("cell", Value::Nodes(vec![at])));
    }
    nodes[index as usize].props = props;
    Ok(index)
}

/// An accessory as the leaf node of its kind, with the defaults the host
/// draws an accessory with.
fn push_accessory(nodes: &mut Vec<WireNode>, accessory: &Accessory) -> u32 {
    let (kind, props) = match accessory {
        Accessory::Text(text) => ("ts.text", vec![text_prop("text", text)]),
        Accessory::Time { unix_seconds } => (
            "ts.time",
            vec![Prop::new("unix-seconds", Value::Int(*unix_seconds))],
        ),
        Accessory::Badge { label, tone } => (
            "ts.badge",
            vec![
                text_prop("label", label),
                text_prop("tone", tone.wire_name()),
            ],
        ),
        Accessory::Icon { icon, label } => {
            let mut props = icon_props(icon);
            props.push(text_prop("size", "small"));
            if let Some(label) = label {
                props.push(text_prop("label", label));
            }
            ("ts.icon", props)
        }
    };
    let index = reserve(nodes, kind, None);
    nodes[index as usize].props = props;
    index
}

/// The properties that name an icon: its kind and its value.
pub(crate) fn icon_props(icon: &Icon) -> Vec<Prop> {
    let (kind, value) = match icon {
        Icon::HeroIcon(value) => ("hero-icon", value),
        Icon::DataUrl(value) => ("data-url", value),
        Icon::AssetIcon(value) => ("asset-icon", value),
        Icon::Emoji(value) => ("emoji", value),
        Icon::AppIcon(value) => ("app-icon", value),
    };
    vec![text_prop("icon-kind", kind), text_prop("icon", value)]
}

impl<M> Node<M> {
    /// The tree as the table the host receives. `messages` turns an
    /// action's message into the command string the host keeps; a
    /// message that does not encode fails the whole tree.
    pub fn encode_with(
        &self,
        mut messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        let mut nodes = Vec::new();
        push(&mut nodes, self, &mut messages)?;
        Ok(WireTree {
            root: 0,
            nodes,
            props: Vec::new(),
        })
    }
}

impl Node<Never> {
    /// The tree as the table the host receives. Content holds no action,
    /// so encoding cannot fail.
    pub fn encode(&self) -> WireTree {
        self.encode_with(|never| match *never {})
            .expect("content holds no message to encode")
    }
}

/// The properties of one filled slot. A default label has no property, and
/// neither has an action that is not destructive.
fn slot_props<M>(
    slot: Slot,
    action: &Action<M>,
    messages: &mut Messages<'_, M>,
) -> Result<Vec<Prop>, EncodeError> {
    let command = messages(&action.command).map_err(|reason| EncodeError { slot, reason })?;
    let name = slot.wire_name();
    let mut props = Vec::new();
    if let Some(label) = &action.label {
        props.push(text_prop(&format!("action.{name}.label"), label));
    }
    props.push(text_prop(&format!("action.{name}.command"), command));
    if action.destructive {
        props.push(Prop::new(
            format!("action.{name}.destructive"),
            Value::Flag(true),
        ));
    }
    Ok(props)
}

/// The action properties of every filled slot, in slot order.
pub(crate) fn action_props<M>(
    actions: &crate::Actions<M>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<Vec<Prop>, EncodeError> {
    let mut props = Vec::new();
    for (slot, action) in actions.iter() {
        props.extend(slot_props(slot, action, &mut messages)?);
    }
    Ok(props)
}

/// An inline: a `ts.inline` node with its title, score and actions as
/// properties, and its content as the one child.
fn push_inline<M>(
    nodes: &mut Vec<WireNode>,
    inline: &Inline<M>,
    score: Option<u32>,
    messages: &mut Messages<'_, M>,
) -> Result<u32, EncodeError> {
    let mut props = vec![text_prop("title", inline.title_text())];
    if let Some(score) = score {
        props.push(Prop::new("score", Value::Int(i64::from(score))));
    }
    props.extend(action_props(inline.actions(), &mut *messages)?);

    let index = reserve(nodes, "ts.inline", Some(inline.key()));
    let content = push(nodes, inline.content(), &mut |never| match *never {})?;
    let slot = &mut nodes[index as usize];
    slot.props = props;
    slot.children = vec![content];
    Ok(index)
}

fn encode_inline<M>(
    inline: &Inline<M>,
    score: Option<u32>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> Result<WireTree, EncodeError> {
    let mut nodes = Vec::new();
    push_inline(&mut nodes, inline, score, &mut messages)?;
    Ok(WireTree {
        root: 0,
        nodes,
        props: Vec::new(),
    })
}

impl<M> Inline<M> {
    /// The inline as a table, without a score. `messages` turns an
    /// action's message into the command string the host keeps.
    pub fn encode_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        encode_inline(self, None, messages)
    }
}

impl<M> ScoredInline<M> {
    /// The inline as a table, with its score.
    pub fn encode_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<WireTree, EncodeError> {
        encode_inline(&self.inline, Some(self.score), messages)
    }
}

/// A row that was left out of an encoded results tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRow {
    pub key: String,
    pub error: EncodeError,
}

/// The rows of a search response as a table, and the rows that could
/// not be encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedResults {
    pub tree: WireTree,
    pub dropped: Vec<DroppedRow>,
}

/// Write rows into a `ts.results` table. A row whose messages do not
/// encode is left out and named in `dropped`; the others stay.
pub fn encode_results<M>(
    rows: &[Scored<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(
        rows.iter().map(|row| (&row.item, Some(row.score))),
        messages,
    )
}

/// Write a gadget's catalog into a `ts.results` table: one `ts.item` per
/// entry, without a `score`, since the host scores catalog entries
/// itself. An entry whose messages do not encode is left out and named in
/// `dropped`; the others stay.
pub fn encode_catalog<M>(
    entries: &[Item<M>],
    messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    encode_items(entries.iter().map(|item| (item, None)), messages)
}

/// The `ts.results` table of `items`, each with its score if it has one.
fn encode_items<'a, M: 'a>(
    items: impl Iterator<Item = (&'a Item<M>, Option<u32>)>,
    mut messages: impl FnMut(&M) -> Result<String, String>,
) -> EncodedResults {
    let mut nodes = Vec::new();
    reserve(&mut nodes, "ts.results", None);
    let mut rows = Vec::new();
    let mut dropped = Vec::new();
    for (item, score) in items {
        // `push_item` fails before it appends anything, so a dropped row
        // leaves no node behind.
        match push_item(&mut nodes, item, score, &mut messages) {
            Ok(index) => rows.push(index),
            Err(error) => dropped.push(DroppedRow {
                key: item.key().to_owned(),
                error,
            }),
        }
    }
    nodes[0].children = rows;
    EncodedResults {
        tree: WireTree {
            root: 0,
            nodes,
            props: Vec::new(),
        },
        dropped,
    }
}

impl<M> ScoredInline<M> {
    /// Encode and validate with the host's caps, as the host does after
    /// the call: the outcome an author's test sees is the host's.
    pub fn validate_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<crate::Checked<crate::valid::ValidInline<Icon>>, crate::Refusal> {
        let wire = self.encode_with(messages).map_err(|error| crate::Refusal {
            kind: crate::RefusalKind::ActionNotEncodable,
            detail: error.to_string(),
        })?;
        crate::validate::validate_inline(&wire, &crate::Caps::HOST)
    }
}

/// An author's check: a warning for each code node, or markdown with
/// links, that has no key and follows a sibling without one. Its key path
/// counts it among such siblings, so one that a `.when(..)` adds before it
/// resets its scroll or its focused link.
fn warn_unkeyed_state(checked: &mut crate::Checked<crate::valid_view::ValidView<Icon>>) {
    use crate::valid::{ValidKind, ValidNode};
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
/// estimated taller than half the launcher's room. The list pane keeps one
/// row at least and the content above is clipped to the rest, so a tall
/// header leaves a list of few rows.
fn warn_tall_above_split(checked: &mut crate::Checked<crate::valid_view::ValidView<Icon>>) {
    use crate::layout::{
        CONTENT_ROOM, HOST, INLINE_MAX_HEIGHT, INLINE_MIN_HEIGHT, estimate_valid_height,
    };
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
    if height > CONTENT_ROOM / 2.0 {
        let path = split.path().to_owned();
        checked.diagnostics.push(crate::Diagnostic {
            kind: crate::DiagnosticKind::TallAboveSplit,
            path,
            detail: format!(
                "the content above the split is about {height} points tall, over half of the launcher's {CONTENT_ROOM}, so its list shows few rows"
            ),
        });
    }
}

/// An author's check: one warning for the accessory icons of a view's
/// list that have no label. An icon such as a pin says something the row
/// does not say in words, and a screen reader skips it without a label.
/// The host stays silent, since a decorative accessory icon is allowed.
fn warn_unlabelled_accessory_icons(
    checked: &mut crate::Checked<crate::valid_view::ValidView<Icon>>,
) {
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

impl<M> Node<M> {
    /// Encode and validate as a view's tree with the host's caps, as the
    /// host does after a view's call: the outcome an author's test sees is
    /// the host's.
    pub fn validate_view_with(
        &self,
        messages: impl FnMut(&M) -> Result<String, String>,
    ) -> Result<crate::Checked<crate::valid_view::ValidView<Icon>>, crate::Refusal> {
        let wire = self.encode_with(messages).map_err(|error| crate::Refusal {
            kind: crate::RefusalKind::ActionNotEncodable,
            detail: error.to_string(),
        })?;
        let mut checked = crate::validate::validate_view(&wire, &crate::Caps::HOST)?;
        warn_unlabelled_accessory_icons(&mut checked);
        warn_tall_above_split(&mut checked);
        warn_unkeyed_state(&mut checked);
        // The window keeps a collection's items within 1 000 nodes; the
        // rest of the tree beyond as many leaves the window less room than
        // it asks for, and the SDK shortens it.
        let other = wire.nodes.len() - wire.item_nodes();
        if other > crate::window::WINDOW_NODES as usize {
            checked.diagnostics.push(crate::Diagnostic {
                kind: crate::DiagnosticKind::CrowdedWindow,
                path: "/".to_owned(),
                detail: format!(
                    "the tree has {other} nodes besides the collection's items, over the {} a window may take, so a long list gets a shorter window",
                    crate::window::WINDOW_NODES
                ),
            });
        }
        Ok(checked)
    }
}

impl Node<Never> {
    /// Encode and validate as a content tree with the host's caps.
    pub fn validate(
        &self,
    ) -> Result<crate::Checked<crate::valid::ValidNode<Icon>>, crate::Refusal> {
        crate::validate::validate_content(&self.encode(), &crate::Caps::HOST)
    }
}
