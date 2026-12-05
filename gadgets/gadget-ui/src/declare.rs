// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The properties of each node kind, declared once.
//!
//! A struct here is the property list of one kind of the wire table: its
//! field names are the property names, in the order the encoder writes
//! them, and its field types are the value kinds. [`crate::props::to_props`]
//! writes one into a node, and the host's validator reads one back with
//! [`crate::props::from_props`], so the kind is described in one place and
//! not once by the encoder and once by the decoder.
//!
//! The structs are the wire's shape, not the author's: a field that the
//! host repairs by range (`highlights`, `max-lines`, `fraction`,
//! `unix-seconds`, `score`, `total`, `offset`, the indices, the section
//! starts) keeps the wire's `i64` or `f64`, and the pieces of a value that
//! the validator judges together (an icon's kind and value, the three
//! lists of the facts, an image's alt and decorative flag) are separate
//! optional fields. The validator reads them raw and keeps its repairs.
//!
//! An absent closed-set field is the default of the set, which is what the
//! vocabulary lists as the property's default. A field the encoder writes
//! only when it differs from the default is skipped when it does not.

use serde::{Deserialize, Serialize};

use crate::Icon;
use crate::geometry::{Aspect, CellSize, CollectionLayout, RowSize};
use crate::node::{
    Align, Axis, BadgeNode, CodeNode, CollectionNode, DetailNode, EmptyNode, FactValue, FactsNode,
    Gap, GroupNode, IconNode, IconSize, ImageNode, MarkdownNode, ProgressNode, SplitNode,
    StackNode, StatusNode, TextNode, TextStyle, TimeNode, TimeStyle, Tone,
};
use crate::panes::{Alt, ImageFit, ImageRef, Share};

fn is_empty<T>(list: &[T]) -> bool {
    list.is_empty()
}

fn not_set(flag: &bool) -> bool {
    !*flag
}

fn is_zero(value: &Option<i64>) -> bool {
    matches!(value, None | Some(0))
}

fn is_contain(fit: &ImageFit) -> bool {
    *fit == ImageFit::Contain
}

/// The two properties that name an icon, as the wire writes them.
pub fn icon_parts(icon: &Icon) -> (&'static str, &str) {
    match icon {
        Icon::HeroIcon(value) => ("hero-icon", value),
        Icon::DataUrl(value) => ("data-url", value),
        Icon::AssetIcon(value) => ("asset-icon", value),
        Icon::Emoji(value) => ("emoji", value),
        Icon::AppIcon(value) => ("app-icon", value),
    }
}

/// `ts.stack`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StackProps {
    pub axis: Option<Axis>,
    pub gap: Option<Gap>,
    pub align: Option<Align>,
}

impl<M> From<&StackNode<M>> for StackProps {
    fn from(stack: &StackNode<M>) -> Self {
        Self {
            axis: Some(stack.axis),
            gap: Some(stack.gap),
            align: Some(stack.align),
        }
    }
}

/// `ts.group`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupProps {
    pub title: String,
}

impl<M> From<&GroupNode<M>> for GroupProps {
    fn from(group: &GroupNode<M>) -> Self {
        Self {
            title: group.title.clone(),
        }
    }
}

/// `ts.text`. An accessory's text writes only `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextProps {
    pub text: String,
    pub style: Option<TextStyle>,
    pub tone: Option<Tone>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub highlights: Vec<i64>,
    #[serde(rename = "max-lines")]
    pub max_lines: Option<i64>,
}

impl From<&TextNode> for TextProps {
    fn from(text: &TextNode) -> Self {
        Self {
            text: text.content.clone(),
            style: Some(text.style),
            tone: Some(text.tone),
            highlights: text
                .highlights
                .iter()
                .map(|&offset| offset.into())
                .collect(),
            max_lines: text.max_lines.map(i64::from),
        }
    }
}

impl TextProps {
    /// The text of an accessory: the host draws it with the defaults.
    pub fn accessory(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            style: None,
            tone: None,
            highlights: Vec::new(),
            max_lines: None,
        }
    }
}

/// `ts.icon`, and the icon of an accessory, which has no tone and is small.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IconProps {
    #[serde(rename = "icon-kind")]
    pub icon_kind: String,
    pub icon: String,
    pub size: Option<IconSize>,
    pub tone: Option<Tone>,
    pub label: Option<String>,
}

impl From<&IconNode> for IconProps {
    fn from(node: &IconNode) -> Self {
        let (kind, value) = icon_parts(&node.icon);
        Self {
            icon_kind: kind.to_owned(),
            icon: value.to_owned(),
            size: Some(node.size),
            tone: Some(node.tone),
            label: node.label.clone(),
        }
    }
}

impl IconProps {
    pub fn accessory(icon: &Icon, label: Option<&String>) -> Self {
        let (kind, value) = icon_parts(icon);
        Self {
            icon_kind: kind.to_owned(),
            icon: value.to_owned(),
            size: Some(IconSize::Small),
            tone: None,
            label: label.cloned(),
        }
    }
}

/// `ts.badge`. An accessory's badge has the same two properties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BadgeProps {
    pub label: String,
    pub tone: Option<Tone>,
}

impl From<&BadgeNode> for BadgeProps {
    fn from(badge: &BadgeNode) -> Self {
        Self {
            label: badge.label.clone(),
            tone: Some(badge.tone),
        }
    }
}

/// `ts.facts`: the labels, the kind of each value and the values as three
/// lists of the same length. The kind of a text is `text`, the kind of a
/// time is its style, and its value the seconds as text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactsProps {
    pub labels: Vec<String>,
    #[serde(default)]
    pub kinds: Vec<String>,
    pub values: Vec<String>,
}

impl From<&FactsNode> for FactsProps {
    fn from(facts: &FactsNode) -> Self {
        let mut props = FactsProps {
            labels: Vec::new(),
            kinds: Vec::new(),
            values: Vec::new(),
        };
        for (label, value) in &facts.facts {
            props.labels.push(label.clone());
            match value {
                FactValue::Text(text) => {
                    props.kinds.push("text".to_owned());
                    props.values.push(text.clone());
                }
                FactValue::Time {
                    unix_seconds,
                    style,
                } => {
                    props.kinds.push(style.wire_name().to_owned());
                    props.values.push(unix_seconds.to_string());
                }
            }
        }
        props
    }
}

/// `ts.progress`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressProps {
    pub label: String,
    pub fraction: Option<f64>,
}

impl From<&ProgressNode> for ProgressProps {
    fn from(progress: &ProgressNode) -> Self {
        Self {
            label: progress.label.clone(),
            fraction: progress.fraction,
        }
    }
}

/// `ts.time`. An accessory's time writes no style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeProps {
    #[serde(rename = "unix-seconds")]
    pub unix_seconds: i64,
    pub style: Option<TimeStyle>,
}

impl From<&TimeNode> for TimeProps {
    fn from(time: &TimeNode) -> Self {
        Self {
            unix_seconds: time.unix_seconds,
            style: Some(time.style),
        }
    }
}

/// `ts.empty`. A missing title reads as an empty one, which the validator
/// drops the state for. The icon is two optional parts, since the validator drops
/// an icon whose kind or value is missing and reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmptyProps {
    #[serde(default)]
    pub title: String,
    pub description: Option<String>,
    #[serde(rename = "icon-kind")]
    pub icon_kind: Option<String>,
    pub icon: Option<String>,
}

impl From<&EmptyNode> for EmptyProps {
    fn from(empty: &EmptyNode) -> Self {
        let icon = empty.icon.as_ref().map(icon_parts);
        Self {
            title: empty.title.clone(),
            description: empty.description.clone(),
            icon_kind: icon.map(|(kind, _)| kind.to_owned()),
            icon: icon.map(|(_, value)| value.to_owned()),
        }
    }
}

/// `ts.status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusProps {
    pub text: String,
}

impl From<&StatusNode> for StatusProps {
    fn from(status: &StatusNode) -> Self {
        Self {
            text: status.text.clone(),
        }
    }
}

/// `ts.split`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitProps {
    pub share: Option<Share>,
}

impl<M> From<&SplitNode<M>> for SplitProps {
    fn from(split: &SplitNode<M>) -> Self {
        Self {
            share: Some(split.share),
        }
    }
}

/// `ts.detail`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailProps {
    #[serde(rename = "for")]
    pub for_key: Option<String>,
}

impl<M> From<&DetailNode<M>> for DetailProps {
    fn from(detail: &DetailNode<M>) -> Self {
        Self {
            for_key: detail.for_key.clone(),
        }
    }
}

/// `ts.code`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeProps {
    pub text: String,
    #[serde(default, skip_serializing_if = "not_set")]
    pub wrap: bool,
}

impl From<&CodeNode> for CodeProps {
    fn from(code: &CodeNode) -> Self {
        Self {
            text: code.text.clone(),
            wrap: code.wrap,
        }
    }
}

/// `ts.markdown`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkdownProps {
    pub source: String,
}

impl From<&MarkdownNode> for MarkdownProps {
    fn from(markdown: &MarkdownNode) -> Self {
        Self {
            source: markdown.source.clone(),
        }
    }
}

/// `ts.image`. The bytes of a bytes source travel beside the tree, so the
/// table names the key for both of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageProps {
    #[serde(rename = "source-kind")]
    pub source_kind: String,
    pub source: String,
    pub alt: Option<String>,
    #[serde(default, skip_serializing_if = "not_set")]
    pub decorative: bool,
    #[serde(default, skip_serializing_if = "is_contain")]
    pub fit: ImageFit,
}

impl From<&ImageNode> for ImageProps {
    fn from(image: &ImageNode) -> Self {
        let (kind, source) = match &image.source {
            ImageRef::Asset(path) => ("asset", path.as_str()),
            ImageRef::Bytes { key, .. } | ImageRef::Key(key) => ("key", key.as_str()),
        };
        let (alt, decorative) = match &image.alt {
            Alt::Text(text) => (Some(text.clone()), false),
            Alt::Decorative => (None, true),
        };
        Self {
            source_kind: kind.to_owned(),
            source: source.to_owned(),
            alt,
            decorative,
            fit: image.fit,
        }
    }
}

/// The two layouts of a collection, as `layout` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    Rows,
    Grid,
}

/// How a collection is filtered by the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Filter {
    Gadget,
    Matcher,
}

/// `ts.collection`: everything of the node but its items, its empty state
/// and its section table, which are children and lists of their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionProps {
    #[serde(default)]
    pub label: String,
    pub total: Option<i64>,
    pub layout: Option<Layout>,
    #[serde(rename = "row-size")]
    pub row_size: Option<RowSize>,
    #[serde(rename = "cell-size")]
    pub cell_size: Option<CellSize>,
    pub aspect: Option<Aspect>,
    #[serde(skip_serializing_if = "is_zero")]
    pub offset: Option<i64>,
    #[serde(rename = "selected-index")]
    pub selected_index: Option<i64>,
    #[serde(rename = "select-index")]
    pub select_index: Option<i64>,
    #[serde(rename = "initial-index")]
    pub initial_index: Option<i64>,
    pub initial: Option<String>,
    pub filter: Option<Filter>,
    #[serde(default, rename = "matcher-applied", skip_serializing_if = "not_set")]
    pub matcher_applied: bool,
    #[serde(default, rename = "no-matches", skip_serializing_if = "not_set")]
    pub no_matches: bool,
    #[serde(default, skip_serializing_if = "not_set")]
    pub loading: bool,
    #[serde(rename = "section-titles")]
    pub section_titles: Option<Vec<String>>,
    #[serde(rename = "section-firsts")]
    pub section_firsts: Option<Vec<i64>>,
}

impl<M> From<&CollectionNode<M>> for CollectionProps {
    fn from(collection: &CollectionNode<M>) -> Self {
        let (layout, row_size, cell_size, aspect) = match collection.layout {
            CollectionLayout::Rows(size) => (
                Layout::Rows,
                (size != RowSize::Single).then_some(size),
                None,
                None,
            ),
            CollectionLayout::Grid(size, aspect) => (Layout::Grid, None, Some(size), Some(aspect)),
        };
        let has_sections = !collection.sections.is_empty();
        Self {
            label: collection.label.clone(),
            total: Some(collection.total.into()),
            layout: Some(layout),
            row_size,
            cell_size,
            aspect,
            offset: Some(collection.offset.into()),
            selected_index: collection.selected_index.map(i64::from),
            select_index: collection.select_index.map(i64::from),
            initial_index: collection.initial_index.map(i64::from),
            initial: collection.initial.clone(),
            filter: collection.matcher.is_some().then_some(Filter::Matcher),
            matcher_applied: collection.matcher_applied,
            no_matches: collection.no_matches,
            loading: collection.loading,
            section_titles: has_sections.then(|| {
                collection
                    .sections
                    .iter()
                    .map(|s| s.title.clone())
                    .collect()
            }),
            section_firsts: has_sections
                .then(|| collection.sections.iter().map(|s| s.first as i64).collect()),
        }
    }
}

/// `ts.item`: everything of a row but its actions, accessories and cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemProps {
    #[serde(default)]
    pub title: String,
    pub score: Option<i64>,
    pub subtitle: Option<String>,
    #[serde(default, rename = "title-highlights", skip_serializing_if = "is_empty")]
    pub title_highlights: Vec<i64>,
    #[serde(
        default,
        rename = "subtitle-highlights",
        skip_serializing_if = "is_empty"
    )]
    pub subtitle_highlights: Vec<i64>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub keywords: Vec<String>,
    #[serde(rename = "icon-kind")]
    pub icon_kind: Option<String>,
    pub icon: Option<String>,
}

/// `ts.inline`: its title and score. The actions are properties of the
/// slots, which the encoder writes after these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InlineProps {
    #[serde(default)]
    pub title: String,
    pub score: Option<i64>,
}
