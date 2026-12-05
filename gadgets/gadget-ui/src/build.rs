// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The builders of the display tree: one function per node kind, each
//! returning a builder that turns into a [`Node`].

use crate::Icon;
use crate::node::{
    Align, Axis, BadgeNode, FactValue, FactsNode, Gap, GroupNode, IconNode, IconSize, Kind, Node,
    ProgressNode, StackNode, TextNode, TextStyle, TimeNode, TimeStyle, Tone,
};

// `key`, `when` and `when_some` are the same on every builder. `when`
// keeps a builder chain linear when a modifier depends on data.
macro_rules! common_methods {
    () => {
        /// The identity of the node within its tree.
        pub fn key(mut self, key: impl Into<String>) -> Self {
            self.key = Some(key.into());
            self
        }

        /// Apply `change` when `condition` holds.
        pub fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
            if condition { change(self) } else { self }
        }

        /// Apply `change` with the value when there is one.
        pub fn when_some<T>(self, value: Option<T>, change: impl FnOnce(Self, T) -> Self) -> Self {
            match value {
                Some(value) => change(self, value),
                None => self,
            }
        }
    };
}

macro_rules! tone_methods {
    () => {
        pub fn tone(mut self, tone: Tone) -> Self {
            self.tone = tone;
            self
        }

        pub fn muted(self) -> Self {
            self.tone(Tone::Muted)
        }

        pub fn accent(self) -> Self {
            self.tone(Tone::Accent)
        }

        pub fn success(self) -> Self {
            self.tone(Tone::Success)
        }

        pub fn warning(self) -> Self {
            self.tone(Tone::Warning)
        }

        pub fn danger(self) -> Self {
            self.tone(Tone::Danger)
        }
    };
}

/// A stack of children, see [`vstack`] and [`hstack`].
#[derive(Debug, Clone, PartialEq)]
pub struct Stack<M> {
    key: Option<String>,
    axis: Axis,
    gap: Gap,
    align: Align,
    children: Vec<Node<M>>,
}

/// Children one below the other.
pub fn vstack<M>() -> Stack<M> {
    Stack::new(Axis::Vertical)
}

/// Children side by side.
pub fn hstack<M>() -> Stack<M> {
    Stack::new(Axis::Horizontal)
}

impl<M> Stack<M> {
    fn new(axis: Axis) -> Self {
        Self {
            key: None,
            axis,
            gap: Gap::Small,
            align: Align::Start,
            children: Vec::new(),
        }
    }

    common_methods!();

    pub fn gap(mut self, gap: Gap) -> Self {
        self.gap = gap;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn child(mut self, child: impl Into<Node<M>>) -> Self {
        self.children.push(child.into());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl Into<Node<M>>>) -> Self {
        self.children.extend(children.into_iter().map(Into::into));
        self
    }
}

impl<M> From<Stack<M>> for Node<M> {
    fn from(stack: Stack<M>) -> Self {
        Node::new(
            stack.key,
            Kind::Stack(StackNode {
                axis: stack.axis,
                gap: stack.gap,
                align: stack.align,
                children: stack.children,
            }),
        )
    }
}

/// A titled group of display nodes, see [`group`].
#[derive(Debug, Clone, PartialEq)]
pub struct Group<M> {
    key: Option<String>,
    title: String,
    children: Vec<Node<M>>,
}

/// A titled, bordered group of display nodes. The title names the group
/// for a screen reader too, so it must not be blank. A group the
/// validator keeps no child of is dropped.
pub fn group<M>(title: impl Into<String>) -> Group<M> {
    Group {
        key: None,
        title: title.into(),
        children: Vec::new(),
    }
}

impl<M> Group<M> {
    common_methods!();

    pub fn child(mut self, child: impl Into<Node<M>>) -> Self {
        self.children.push(child.into());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl Into<Node<M>>>) -> Self {
        self.children.extend(children.into_iter().map(Into::into));
        self
    }
}

impl<M> From<Group<M>> for Node<M> {
    fn from(group: Group<M>) -> Self {
        Node::new(
            group.key,
            Kind::Group(GroupNode {
                title: group.title,
                children: group.children,
            }),
        )
    }
}

/// A horizontal rule, see [`divider`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Divider {
    key: Option<String>,
}

pub fn divider() -> Divider {
    Divider::default()
}

impl Divider {
    common_methods!();
}

impl<M> From<Divider> for Node<M> {
    fn from(divider: Divider) -> Self {
        Node::new(divider.key, Kind::Divider)
    }
}

/// Empty room that takes no height, see [`spacer`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spacer {
    key: Option<String>,
}

pub fn spacer() -> Spacer {
    Spacer::default()
}

impl Spacer {
    common_methods!();
}

impl<M> From<Spacer> for Node<M> {
    fn from(spacer: Spacer) -> Self {
        Node::new(spacer.key, Kind::Spacer)
    }
}

/// A run of text, see [`text`].
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    key: Option<String>,
    content: String,
    style: TextStyle,
    tone: Tone,
    highlights: Vec<u32>,
    max_lines: Option<u32>,
}

pub fn text(content: impl Into<String>) -> Text {
    Text {
        key: None,
        content: content.into(),
        style: TextStyle::Body,
        tone: Tone::Normal,
        highlights: Vec::new(),
        max_lines: None,
    }
}

impl Text {
    common_methods!();
    tone_methods!();

    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn body(self) -> Self {
        self.style(TextStyle::Body)
    }

    pub fn caption(self) -> Self {
        self.style(TextStyle::Caption)
    }

    pub fn title(self) -> Self {
        self.style(TextStyle::Title)
    }

    pub fn display(self) -> Self {
        self.style(TextStyle::Display)
    }

    pub fn mono(self) -> Self {
        self.style(TextStyle::Mono)
    }

    /// UTF-16 code unit offsets to highlight.
    pub fn highlights(mut self, offsets: Vec<u32>) -> Self {
        self.highlights = offsets;
        self
    }

    /// Stop after this many lines. Without it the text wraps as far as
    /// its frame allows.
    pub fn max_lines(mut self, lines: u32) -> Self {
        self.max_lines = Some(lines);
        self
    }
}

impl<M> From<Text> for Node<M> {
    fn from(text: Text) -> Self {
        Node::new(
            text.key,
            Kind::Text(TextNode {
                content: text.content,
                style: text.style,
                tone: text.tone,
                highlights: text.highlights,
                max_lines: text.max_lines,
            }),
        )
    }
}

/// An icon, see [`icon`].
#[derive(Debug, Clone, PartialEq)]
pub struct IconBuilder {
    key: Option<String>,
    icon: Icon,
    size: IconSize,
    tone: Tone,
    label: Option<String>,
}

/// An icon, decorative unless it gets a [`label`](IconBuilder::label).
pub fn icon(icon: Icon) -> IconBuilder {
    IconBuilder {
        key: None,
        icon,
        size: IconSize::Regular,
        tone: Tone::Normal,
        label: None,
    }
}

impl IconBuilder {
    common_methods!();
    tone_methods!();

    pub fn small(mut self) -> Self {
        self.size = IconSize::Small;
        self
    }

    /// What a screen reader says for the icon, for an icon that carries
    /// meaning of its own, such as a pin that marks an entry pinned.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl<M> From<IconBuilder> for Node<M> {
    fn from(icon: IconBuilder) -> Self {
        Node::new(
            icon.key,
            Kind::Icon(IconNode {
                icon: icon.icon,
                size: icon.size,
                tone: icon.tone,
                label: icon.label,
            }),
        )
    }
}

/// A short label in a coloured pill, see [`badge`].
#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    key: Option<String>,
    label: String,
    tone: Tone,
}

pub fn badge(label: impl Into<String>) -> Badge {
    Badge {
        key: None,
        label: label.into(),
        tone: Tone::Normal,
    }
}

impl Badge {
    common_methods!();
    tone_methods!();
}

impl<M> From<Badge> for Node<M> {
    fn from(badge: Badge) -> Self {
        Node::new(
            badge.key,
            Kind::Badge(BadgeNode {
                label: badge.label,
                tone: badge.tone,
            }),
        )
    }
}

/// Labelled values, one line each, see [`facts`].
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    key: Option<String>,
    facts: Vec<(String, FactValue)>,
}

pub fn facts(facts: impl IntoIterator<Item = (impl Into<String>, impl Into<FactValue>)>) -> Facts {
    Facts {
        key: None,
        facts: facts
            .into_iter()
            .map(|(label, value)| (label.into(), value.into()))
            .collect(),
    }
}

impl Facts {
    common_methods!();
}

impl<M> From<Facts> for Node<M> {
    fn from(facts: Facts) -> Self {
        Node::new(facts.key, Kind::Facts(FactsNode { facts: facts.facts }))
    }
}

/// A labelled bar, see [`progress`].
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    key: Option<String>,
    label: String,
    fraction: Option<f64>,
}

/// A bar with a label. Without [`Progress::fraction`] it is
/// indeterminate.
pub fn progress(label: impl Into<String>) -> Progress {
    Progress {
        key: None,
        label: label.into(),
        fraction: None,
    }
}

impl Progress {
    common_methods!();

    /// How full the bar is, from 0 to 1.
    pub fn fraction(mut self, fraction: f64) -> Self {
        self.fraction = Some(fraction);
        self
    }
}

impl<M> From<Progress> for Node<M> {
    fn from(progress: Progress) -> Self {
        Node::new(
            progress.key,
            Kind::Progress(ProgressNode {
                label: progress.label,
                fraction: progress.fraction,
            }),
        )
    }
}

/// A point in time the host writes out in the user's locale, see
/// [`time`].
#[derive(Debug, Clone, PartialEq)]
pub struct Time {
    key: Option<String>,
    unix_seconds: i64,
    style: TimeStyle,
}

pub fn time(unix_seconds: i64) -> Time {
    Time {
        key: None,
        unix_seconds,
        style: TimeStyle::Relative,
    }
}

impl Time {
    common_methods!();

    pub fn relative(mut self) -> Self {
        self.style = TimeStyle::Relative;
        self
    }

    pub fn date(mut self) -> Self {
        self.style = TimeStyle::Date;
        self
    }

    pub fn date_time(mut self) -> Self {
        self.style = TimeStyle::DateTime;
        self
    }
}

impl<M> From<Time> for Node<M> {
    fn from(time: Time) -> Self {
        Node::new(
            time.key,
            Kind::Time(TimeNode {
                unix_seconds: time.unix_seconds,
                style: time.style,
            }),
        )
    }
}

impl From<&str> for FactValue {
    fn from(text: &str) -> Self {
        FactValue::Text(text.to_owned())
    }
}

impl From<String> for FactValue {
    fn from(text: String) -> Self {
        FactValue::Text(text)
    }
}

impl From<Time> for FactValue {
    fn from(time: Time) -> Self {
        FactValue::Time {
            unix_seconds: time.unix_seconds,
            style: time.style,
        }
    }
}
