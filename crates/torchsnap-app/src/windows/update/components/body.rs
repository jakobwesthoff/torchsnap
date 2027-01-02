// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The elements of the update window: header, the content of each phase
//! and the buttons.

use gpui::{
    AnyElement, App, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Window, div, px,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::{Button, CopyButton, ErrorDetails, ProgressBar};
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::layout::selectable;
use torchsnap_ui::markdown::view::MarkdownView;
use torchsnap_ui::scroll::scroll_view::ScrollView;
use torchsnap_ui::text::label::{Label, ScaleStyled};
use torchsnap_ui::theme::{self, Metrics};
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;
use torchsnap_ui_kit::tokens::{Color, TextSize};
use torchsnap_updates::state::{Available, Phase};
use torchsnap_updates::{failure_detail, failure_sentence};

use crate::windows::update::UpdateWindow;
use crate::windows::update::view::open_url;
use crate::windows::update::words::{self, Choice};

/// The title and its line as one status, so a reader says each phase as
/// it begins (checking, downloading, installing, up to date).
pub(in crate::windows::update) fn header_accessible(phase: &Phase) -> Accessible {
    let label = match words::subtitle(phase) {
        Some(subtitle) => format!("{}. {subtitle}", words::title(phase).trim_end_matches('.')),
        None => words::title(phase),
    };
    Accessible::labelled(Role::Status, label)
}

pub fn header(phase: &Phase) -> impl IntoElement {
    let header_id = ElementId::from("update-header");
    header_accessible(phase)
        .apply(div().id("update-header"))
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(4.))
        .child(selectable(
            "update-title",
            Label::part(&header_id, "title", words::title(phase))
                .size(TextSize::Xl)
                .semibold(),
        ))
        .children(words::subtitle(phase).map(|text| {
            selectable(
                "update-subtitle",
                Label::part(&header_id, "subtitle", text).size(TextSize::Md),
            )
        }))
}

/// A button of the footer. The wrapper carries the debug selector the
/// tests click.
pub fn button(
    choice: Choice,
    primary: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    // The download keeps the accent where another button is the primary
    // one, in a quieter form.
    let variant = match choice {
        _ if primary => ButtonKind::Filled(Scale::Accent),
        Choice::Download => ButtonKind::Tinted(Scale::Accent),
        _ => ButtonKind::Outline,
    };
    let selector = format!("update-choice-{}", choice.slug());
    div()
        .flex_none()
        .debug_selector({
            let selector = selector.clone();
            move || selector
        })
        .child(
            Button::new(SharedString::from(selector), choice.label())
                .kind(variant)
                .on_click(on_click),
        )
}

/// The figure beside the bar as its own node, since the text is a string
/// child no reader sees. It is no status: it changes every tick, and the
/// bar already reports the fraction.
pub(in crate::windows::update) fn progress_accessible(
    downloaded: u64,
    total: Option<u64>,
) -> Accessible {
    Accessible::labelled(
        Role::Label,
        format!("Downloaded {}", words::download_progress(downloaded, total)),
    )
}

pub fn content(window: &UpdateWindow, phase: &Phase, cx: &mut Context<UpdateWindow>) -> AnyElement {
    let area = v_flex().flex_1().min_h_0().gap(px(12.));
    let area = match phase {
        Phase::Available(available) => area.child(available_view(window, available, cx)),
        Phase::Checking => {
            area.child(ProgressBar::new("update-checking", "Checking for updates").pulsing())
        }
        Phase::Installing { version } => area.child(
            ProgressBar::new(
                "update-installing",
                format!("Installing Torchsnap {version}"),
            )
            .pulsing(),
        ),
        Phase::Downloading {
            version,
            downloaded,
            total,
        } => {
            let label = format!("Downloading Torchsnap {version}");
            let bar = ProgressBar::new("update-download", label);
            let bar = match words::download_fraction(*downloaded, *total) {
                Some(fraction) => bar.fraction(fraction),
                None => bar.pulsing(),
            };
            area.child(bar).child(
                progress_accessible(*downloaded, *total)
                    .apply(div().id("update-progress-text"))
                    .debug_selector(|| "update-progress".into())
                    .child(
                        Label::part(
                            &ElementId::from("update-progress-text"),
                            "text",
                            words::download_progress(*downloaded, *total),
                        )
                        .size(TextSize::Sm),
                    ),
            )
        }
        Phase::Failed { error, .. } => area.child(failed_view(
            &failure_sentence(error),
            &failure_detail(error),
        )),
        Phase::Idle | Phase::UpToDate { .. } | Phase::Unsupported { .. } => area,
    };

    // The notes stay on screen while the offer installs or fails, so the
    // window keeps its content from one phase to the next. Without notes
    // (a feed that carries none, or a failure of the check) the phase
    // shows nothing more than its own content.
    let keeps_notes = matches!(
        phase,
        Phase::Downloading { .. } | Phase::Installing { .. } | Phase::Failed { .. }
    );
    let has_notes = !window.model.read(cx).notes().is_empty();
    area.children((keeps_notes && has_notes).then(|| notes_view(window, cx)))
        .into_any_element()
}

/// The reason of a failure and a button that copies the full detail, so
/// a user can send it along.
fn failed_view(message: &str, detail: &str) -> impl IntoElement {
    ErrorDetails::new(
        "update-failure",
        message.to_owned(),
        detail.to_owned(),
        "Copy details",
        "Copied",
    )
}

/// The heading above the notes of one release, below the window's title.
pub(in crate::windows::update) fn release_heading(
    index: usize,
    text: &str,
    metrics: &Metrics,
) -> Stateful<Div> {
    a11y_text::heading(("update-release-heading", index), 2, text.to_owned())
        .text_scale_size(TextSize::Base, metrics)
        .font_weight(FontWeight::SEMIBOLD)
}

fn available_view(
    window: &UpdateWindow,
    available: &Available,
    cx: &mut Context<UpdateWindow>,
) -> impl IntoElement {
    let hint = available
        .location_problem
        .map(|problem| problem.message().to_owned())
        .or_else(|| words::gadget_hint(available));

    v_flex()
        .flex_1()
        .min_h_0()
        .gap(px(8.))
        .children(hint.map(|text| {
            selectable(
                "update-hint",
                Label::part(&ElementId::from("update-hint"), "text", text)
                    .size(TextSize::Sm)
                    .color(Color::TextSecondary),
            )
        }))
        .child(notes_view(window, cx))
}

/// The release notes of the offer in a scroll view of their own, with the
/// button that copies them. It takes the room the phase's other content
/// leaves.
fn notes_view(window: &UpdateWindow, cx: &mut Context<UpdateWindow>) -> impl IntoElement {
    let palette = theme::palette(cx);
    let model = window.model.read(cx);
    let sections = model.notes().iter().enumerate().map(|(index, section)| {
        let opener = window.opener.clone();
        v_flex()
            .gap(px(6.))
            .child(
                release_heading(index, &section.heading, &torchsnap_ui::theme::metrics(cx))
                    .debug_selector(move || format!("update-release-{index}")),
            )
            .child(
                MarkdownView::new(
                    ("update-notes", index),
                    section.document.clone(),
                    move |_, url, _, cx| open_url(&opener, url, cx),
                )
                .aria_label(section.heading.clone())
                .scroll(&window.notes_scroll),
            )
    });

    v_flex()
        .flex_1()
        .min_h_0()
        .gap(px(8.))
        .child(
            div()
                .debug_selector(|| "update-notes".into())
                .flex_1()
                .min_h_0()
                .border_1()
                .border_color(palette.border)
                .rounded(torchsnap_ui::theme::metrics(cx).radius_md)
                .child(
                    ScrollView::new("update-notes-scroll")
                        .aria_label("Release notes")
                        .track(&window.notes_scroll)
                        .size_full()
                        .child(v_flex().gap(px(16.)).p(px(12.)).children(sections)),
                ),
        )
        .child(h_flex().child(CopyButton::new(
            "update-copy-notes",
            model.notes_text().to_owned(),
            "Copy release notes",
            "Copied",
        )))
}
