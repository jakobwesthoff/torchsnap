// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notice row of the card, and the notices the launcher shows in it.

use std::path::PathBuf;

use gpui::{App, Context, InteractiveElement, IntoElement, ParentElement, RenderOnce, Window, div};

use super::actions::CONTENT_FOCUS;
use super::{Launcher, reveal_in_finder, session};
use crate::models::settings::{RETRYING_SAVE, SaveState};
use crate::shared::launcher_parts::LauncherNotice;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

/// One notice in the card's notice row. Focus on its buttons takes the
/// arrows and Return from the launcher's bindings, through the dispatch
/// path.
#[derive(IntoElement)]
pub(super) struct NoticeBar {
    notice: LauncherNotice,
}

impl NoticeBar {
    pub(super) fn new(notice: LauncherNotice) -> Self {
        Self { notice }
    }
}

impl RenderOnce for NoticeBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().key_context(CONTENT_FOCUS).child(self.notice)
    }
}

impl Launcher {
    /// The notice the card shows, if any: a damaged settings file first,
    /// then a settings save that failed, then the message of a gadget.
    pub(super) fn notice_bar(&self, cx: &mut Context<Self>) -> Option<NoticeBar> {
        self.notice_row(cx).map(NoticeBar::new)
    }

    fn notice_row(&self, cx: &mut Context<Self>) -> Option<LauncherNotice> {
        if let Some(moved_to) = &self.recovery {
            return Some(self.render_recovery_notice(moved_to.clone()));
        }
        if let Some(save) = &self.save_failure {
            return self.render_save_failure_notice(save, cx);
        }
        let message = self.notice.clone()?;
        let launcher = cx.entity();
        Some(
            LauncherNotice::new(message)
                .on_open(|_, cx| {
                    let request = OpenRequest::Settings {
                        section: Some("gadgets".to_owned()),
                    };
                    if let Err(error) = registry::open(request, cx) {
                        log::warn!("failed to open the Gadgets settings: {error}");
                    }
                    // A Settings window that is already key does not take
                    // the key from the launcher, so nothing else hides it.
                    cx.defer(session::dismiss);
                })
                .on_dismiss(move |_, cx| {
                    launcher.update(cx, |this, cx| this.dismiss_notice(cx));
                }),
        )
    }

    /// The notice for a damaged `settings.json`. The visible line is short
    /// because the row is cut to one line, so the file's place is one
    /// button away and in the text assistive technology reads.
    fn render_recovery_notice(&self, moved_to: PathBuf) -> LauncherNotice {
        let session = self.session.clone();
        let description = format!(
            "Settings were damaged and reset to the defaults. The old file is kept as {}.",
            moved_to.display()
        );
        LauncherNotice::new("Settings were damaged and reset")
            .ids("settings-notice")
            .open_label("Show file")
            .description(description)
            .on_open(move |_, cx| reveal_in_finder(&moved_to, cx))
            .on_dismiss(move |_, cx| {
                if let Some(session) = &session {
                    session.update(cx, |session, cx| session.dismiss_settings_recovery(cx));
                }
            })
    }

    /// The notice for settings that could not be written. The visible line
    /// is short because the row is cut to one line; the cause and what the
    /// app does next are in the text assistive technology reads. While a
    /// Retry runs, the notice says so and its Retry is disabled.
    fn render_save_failure_notice(
        &self,
        save: &SaveState,
        cx: &mut Context<Self>,
    ) -> Option<LauncherNotice> {
        let error = save.failure.as_ref()?;
        let session = self.session.clone();
        let notice = if save.retrying {
            LauncherNotice::new(RETRYING_SAVE).busy()
        } else {
            let settings = session::session(cx).settings.clone();
            let description = format!(
                "{error}. Torchsnap tries again with the next change and when it quits. \
                 Changes that still cannot be saved are lost when it quits."
            );
            LauncherNotice::new("Settings could not be saved")
                .description(description)
                .announcement(save.alerts)
                .on_open(move |_, cx| {
                    settings.update(cx, |settings, cx| settings.retry_save(cx));
                })
        };
        Some(
            notice
                .ids("save-failure-notice")
                .open_label("Retry")
                .on_dismiss(move |_, cx| {
                    if let Some(session) = &session {
                        session.update(cx, |session, cx| {
                            session.set_save_failure_dismissed(true, cx);
                        });
                    }
                }),
        )
    }
}
