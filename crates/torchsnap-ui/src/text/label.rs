// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The type scale in use: [`TextStep`] names one of the `Metrics.text_*`
//! tokens, [`Label`] draws a string at a step in a tone, and
//! [`StepStyled`] sets a step on a container whose children are not a
//! single string.
//!
//! A size, line height and colour typed in by hand drift apart from the
//! tokens, so the architecture test refuses a `text_size(px(<number>))`
//! in the app. Headings stay with [`crate::a11y_text::heading`].

use gpui::{
    App, ElementId, FontWeight, Hsla, IntoElement, ParentElement, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Text, Window, div,
};

use crate::theme::{Metrics, Palette, TextSize, Theme};

/// A step of the type scale, each one a `Metrics.text_*` token. The
/// steps are the text sizes the layout primitives name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStep {
    /// 10 px.
    TwoXs,
    /// 11 px.
    Xs,
    /// 12 px.
    Sm,
    /// 13 px, the text of controls and form fields.
    Md,
    /// 14 px, a list title and running text.
    Base,
    /// 16 px.
    Lg,
    /// 18 px.
    Xl,
    /// 20 px, the title of a page or a welcome screen.
    TwoXl,
    /// 28 px, the large figure of an inline view.
    ThreeXl,
}

impl TextStep {
    /// The size and line height of the step.
    pub fn of(self, metrics: &Metrics) -> TextSize {
        match self {
            TextStep::TwoXs => metrics.text_2xs,
            TextStep::Xs => metrics.text_xs,
            TextStep::Sm => metrics.text_sm,
            TextStep::Md => metrics.text_md,
            TextStep::Base => metrics.text_base,
            TextStep::Lg => metrics.text_lg,
            TextStep::Xl => metrics.text_xl,
            TextStep::TwoXl => metrics.text_2xl,
            TextStep::ThreeXl => metrics.text_3xl,
        }
    }
}

/// The colour a [`Label`] is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelTone {
    #[default]
    Primary,
    Secondary,
    Tertiary,
    Muted,
    Accent,
    Error,
}

impl LabelTone {
    pub fn colour(self, palette: &Palette) -> Hsla {
        match self {
            LabelTone::Primary => palette.text_primary,
            LabelTone::Secondary => palette.text_secondary,
            LabelTone::Tertiary => palette.text_tertiary,
            LabelTone::Muted => palette.text_muted,
            LabelTone::Accent => palette.accent,
            LabelTone::Error => palette.error,
        }
    }
}

/// Sets a step of the type scale on a container, for text that is not one
/// string, such as a row that holds several children.
pub trait StepStyled: Styled + Sized {
    /// The step's size and line height.
    #[must_use]
    fn text_step(self, step: TextStep, metrics: &Metrics) -> Self {
        let size = step.of(metrics);
        self.text_size(size.size).line_height(size.line_height)
    }

    /// The step's size alone, where the line height comes from elsewhere.
    #[must_use]
    fn text_step_size(self, step: TextStep, metrics: &Metrics) -> Self {
        self.text_size(step.of(metrics).size)
    }
}

impl<T: Styled + Sized> StepStyled for T {}

/// One string at a step of the type scale, as a text node of its own.
/// Layout (width, truncation, padding) comes from the caller's `Styled`
/// calls.
#[derive(IntoElement)]
pub struct Label {
    id: ElementId,
    text: SharedString,
    step: TextStep,
    tone: LabelTone,
    weight: Option<FontWeight>,
    style: StyleRefinement,
}

impl Label {
    /// A label whose text node is the `text` part of `id`, the way a
    /// badge or a note names its text.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::node((id.into(), "text").into(), text)
    }

    fn node(id: ElementId, text: impl Into<SharedString>) -> Self {
        Self {
            id,
            text: text.into(),
            step: TextStep::Base,
            tone: LabelTone::default(),
            weight: None,
            style: StyleRefinement::default(),
        }
    }

    /// A label whose text node is the `part` of `owner`, as
    /// [`crate::a11y_text::text`] names it.
    pub fn part(
        owner: &ElementId,
        part: impl Into<SharedString>,
        text: impl Into<SharedString>,
    ) -> Self {
        Self::node((owner.clone(), part.into()).into(), text)
    }

    #[must_use]
    pub fn step(mut self, step: TextStep) -> Self {
        self.step = step;
        self
    }

    #[must_use]
    pub fn tone(mut self, tone: LabelTone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn medium(mut self) -> Self {
        self.weight = Some(FontWeight::MEDIUM);
        self
    }

    #[must_use]
    pub fn semibold(mut self) -> Self {
        self.weight = Some(FontWeight::SEMIBOLD);
        self
    }
}

impl Styled for Label {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Label {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let mut label = div()
            .text_step(self.step, &theme.metrics)
            .text_color(self.tone.colour(&theme.colors));
        if let Some(weight) = self.weight {
            label = label.font_weight(weight);
        }
        label.style().refine(&self.style);
        label.child(Text::new(self.id, self.text))
    }
}

#[cfg(test)]
#[path = "label_tests.rs"]
mod tests;
