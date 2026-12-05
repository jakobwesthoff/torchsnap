// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The elements of the update window: header, the content of each phase
//! and the buttons.

use gpui::{
    AnyElement, App, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, Styled, Window, div, px,
};
use torchsnap_core::updates::state::{Available, Phase};
use torchsnap_core::updates::{failure_detail, failure_sentence};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::{Button, ButtonVariant, CopyButton, ProgressBar};
use torchsnap_ui::markdown::view::MarkdownView;
use torchsnap_ui::scroll::scroll_view::ScrollView;
use torchsnap_ui::theme;

use super::words::{self, Choice};
use super::{UpdateWindow, open_url};

/// The title and its line as one status, so a reader says each phase as
/// it begins (checking, downloading, installing, up to date).
pub(super) fn header_accessible(phase: &Phase) -> Accessible {
    let label = match words::subtitle(phase) {
        Some(subtitle) => format!("{}. {subtitle}", words::title(phase).trim_end_matches('.')),
        None => words::title(phase),
    };
    Accessible::labelled(Role::Status, label)
}

pub fn header(phase: &Phase) -> impl IntoElement {
    header_accessible(phase)
        .apply(div().id("update-header"))
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(4.))
        .child(
            div()
                .debug_selector(|| "update-title".into())
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(words::title(phase))),
        )
        .children(words::subtitle(phase).map(|text| {
            div()
                .debug_selector(|| "update-subtitle".into())
                .text_size(px(13.))
                .child(SharedString::from(text))
        }))
}

/// A button of the footer. The wrapper carries the debug selector the
/// tests click.
pub fn button(
    choice: Choice,
    primary: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let variant = if primary {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Outline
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
                .variant(variant)
                .on_click(on_click),
        )
}

/// The figure beside the bar as its own node, since the text is a string
/// child no reader sees. It is no status: it changes every tick, and the
/// bar already reports the fraction.
pub(super) fn progress_accessible(downloaded: u64, total: Option<u64>) -> Accessible {
    Accessible::labelled(
        Role::Label,
        format!("Downloaded {}", words::download_progress(downloaded, total)),
    )
}

pub fn content(window: &UpdateWindow, phase: &Phase, cx: &mut Context<UpdateWindow>) -> AnyElement {
    let area = div().flex().flex_col().flex_1().min_h_0().gap(px(12.));
    match phase {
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
                    .text_size(px(12.))
                    .child(SharedString::from(words::download_progress(
                        *downloaded,
                        *total,
                    ))),
            )
        }
        Phase::Failed { error, .. } => area.child(failed_view(
            &failure_sentence(error),
            &failure_detail(error),
            cx,
        )),
        Phase::Idle | Phase::UpToDate { .. } | Phase::Unsupported { .. } => area,
    }
    .into_any_element()
}

/// The failure interrupts a screen reader and carries the reason as its
/// name, since the message is a string child it cannot see.
pub(super) fn failure_accessible(message: &str) -> Accessible {
    Accessible::labelled(Role::Alert, message.to_owned())
}

/// The reason of a failure and a button that copies the full detail, so
/// a user can send it along.
fn failed_view(message: &str, detail: &str, cx: &App) -> impl IntoElement {
    let palette = theme::palette(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            failure_accessible(message)
                .apply(div().id("update-failure"))
                .debug_selector(|| "update-failure".into())
                .p(px(12.))
                .rounded(px(6.))
                .bg(palette.surface_inset)
                .text_size(px(13.))
                .text_color(palette.text_secondary)
                .child(SharedString::from(message.to_owned())),
        )
        .child(div().flex().child(CopyButton::new(
            "update-copy-failure",
            detail.to_owned(),
            "Copy details",
            "Copied",
        )))
}

/// The heading above the notes of one release, below the window's title.
pub(super) fn release_heading(index: usize, text: &str) -> Stateful<Div> {
    a11y_text::heading(("update-release-heading", index), 2, text.to_owned())
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
}

fn available_view(
    window: &UpdateWindow,
    available: &Available,
    cx: &mut Context<UpdateWindow>,
) -> impl IntoElement {
    let palette = theme::palette(cx);
    let hint = available
        .location_problem
        .map(|problem| problem.message().to_owned())
        .or_else(|| words::gadget_hint(available));

    let sections = window.notes.iter().enumerate().map(|(index, section)| {
        let opener = window.opener.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                release_heading(index, &section.heading)
                    .debug_selector(move || format!("update-release-{index}")),
            )
            .child(
                MarkdownView::new(
                    ("update-notes", index),
                    section.document.clone(),
                    move |url, _, cx| open_url(&opener, url, cx),
                )
                .aria_label(section.heading.clone())
                .scroll(&window.notes_scroll),
            )
    });

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(8.))
        .children(hint.map(|text| {
            div()
                .debug_selector(|| "update-hint".into())
                .text_size(px(12.))
                .text_color(palette.text_secondary)
                .child(a11y_text::text(
                    &ElementId::from("update-hint"),
                    "text",
                    text,
                ))
        }))
        .child(
            div()
                .debug_selector(|| "update-notes".into())
                .flex_1()
                .min_h_0()
                .border_1()
                .border_color(palette.border)
                .rounded(px(6.))
                .child(
                    ScrollView::new("update-notes-scroll")
                        .aria_label("Release notes")
                        .track(&window.notes_scroll)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(16.))
                                .p(px(12.))
                                .children(sections),
                        ),
                ),
        )
        .child(div().flex().child(CopyButton::new(
            "update-copy-notes",
            window.notes_text.clone(),
            "Copy release notes",
            "Copied",
        )))
}
