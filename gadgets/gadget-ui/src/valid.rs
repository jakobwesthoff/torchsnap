// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the validator hands out: nodes that passed every rule.

use crate::Actions;
use crate::node::{Align, Axis, FactValue, Gap, IconSize, TextStyle, TimeStyle, Tone};

/// A node that passed the validator, with its path from the root. `I`
/// is the icon type: the validator produces [`crate::Icon`], core swaps
/// it for its resolved icon with [`ValidNode::map_icons`].
#[derive(Debug, Clone, PartialEq)]
pub struct ValidNode<I> {
    pub key: Option<String>,
    /// The parent's path plus this node's key, with `%`, `/` and `#`
    /// escaped, or `#` and its child position: `/card/#0`. The root's
    /// path is `/`. No two nodes of one tree share a path.
    pub path: String,
    pub kind: ValidKind<I>,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ValidKind<I> {
    Stack {
        axis: Axis,
        gap: Gap,
        align: Align,
        children: Vec<ValidNode<I>>,
    },
    Divider,
    Spacer,
    Text {
        content: String,
        style: TextStyle,
        tone: Tone,
        highlights: Vec<u32>,
        max_lines: Option<u32>,
    },
    Icon {
        /// `None` once an icon failed the host's gate: the node stays
        /// and draws nothing.
        icon: Option<I>,
        size: IconSize,
        tone: Tone,
    },
    Badge {
        label: String,
        tone: Tone,
    },
    Facts {
        facts: Vec<(String, FactValue)>,
    },
    Progress {
        label: String,
        fraction: Option<f64>,
    },
    Time {
        unix_seconds: i64,
        style: TimeStyle,
    },
}

impl<I> ValidNode<I> {
    /// The same tree with every icon passed through `resolve`. An icon
    /// `resolve` returns `None` for is dropped; its node stays.
    pub fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidNode<J> {
        let kind = match self.kind {
            ValidKind::Stack {
                axis,
                gap,
                align,
                children,
            } => ValidKind::Stack {
                axis,
                gap,
                align,
                children: children
                    .into_iter()
                    .map(|child| child.map_icons(resolve))
                    .collect(),
            },
            ValidKind::Divider => ValidKind::Divider,
            ValidKind::Spacer => ValidKind::Spacer,
            ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
            } => ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
            },
            ValidKind::Icon { icon, size, tone } => ValidKind::Icon {
                icon: icon.and_then(&mut *resolve),
                size,
                tone,
            },
            ValidKind::Badge { label, tone } => ValidKind::Badge { label, tone },
            ValidKind::Facts { facts } => ValidKind::Facts { facts },
            ValidKind::Progress { label, fraction } => ValidKind::Progress { label, fraction },
            ValidKind::Time {
                unix_seconds,
                style,
            } => ValidKind::Time {
                unix_seconds,
                style,
            },
        };
        ValidNode {
            key: self.key,
            path: self.path,
            kind,
        }
    }
}

/// An inline view that passed the validator.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidInline<I> {
    pub key: String,
    pub title: String,
    /// 0 to 1 000.
    pub score: u32,
    /// The commands are the strings the gadget encoded its messages to.
    pub actions: Actions<String>,
    pub content: ValidNode<I>,
}

impl<I> ValidInline<I> {
    /// The same inline with every icon of its content passed through
    /// `resolve`.
    pub fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidInline<J> {
        ValidInline {
            key: self.key,
            title: self.title,
            score: self.score,
            actions: self.actions,
            content: self.content.map_icons(resolve),
        }
    }
}

/// One row of a results tree that passed the validator.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidItem<I> {
    pub key: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub score: u32,
    pub title_highlights: Vec<u32>,
    pub subtitle_highlights: Vec<u32>,
    pub keywords: Vec<String>,
    pub icon: Option<I>,
    pub actions: Actions<String>,
}

/// A results tree that passed the validator.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidResults<I> {
    pub items: Vec<ValidItem<I>>,
}

impl<I> ValidResults<I> {
    /// The same rows with every icon passed through `resolve`. A row
    /// whose icon `resolve` refuses stays and has no icon.
    pub fn map_icons<J>(self, resolve: &mut impl FnMut(I) -> Option<J>) -> ValidResults<J> {
        ValidResults {
            items: self
                .items
                .into_iter()
                .map(|item| ValidItem {
                    key: item.key,
                    title: item.title,
                    subtitle: item.subtitle,
                    score: item.score,
                    title_highlights: item.title_highlights,
                    subtitle_highlights: item.subtitle_highlights,
                    keywords: item.keywords,
                    icon: item.icon.and_then(&mut *resolve),
                    actions: item.actions,
                })
                .collect(),
        }
    }
}
