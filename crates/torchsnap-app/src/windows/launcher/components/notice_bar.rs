// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notice rows of the card: which notices there are, which of them get
//! a row and what each row offers.

use std::path::{Path, PathBuf};

use gpui::{App, Context, InteractiveElement, IntoElement, ParentElement, RenderOnce, Window, div};

use crate::models::gadgets::{
    GadgetsModel, clipboard_watch_key, crash_key, crash_notice_text, load_failure_key,
    load_failure_text, start_failure_key,
};
use crate::models::settings::{RETRYING_SAVE, SaveState};
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::windows::launcher::components::LauncherNotice;
use crate::windows::launcher::keys::CONTENT_FOCUS;
use crate::windows::launcher::view::reveal_in_finder;
use crate::windows::launcher::{Launcher, lifecycle};

/// The most rows the notices take. Every row costs the results 40 points,
/// and the number of gadgets has no bound.
const MAX_NOTICE_ROWS: usize = 3;

/// One thing the card has to tell above the results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::windows::launcher) enum Notice {
    /// A damaged settings file was moved to this path.
    Recovery(PathBuf),
    /// The settings could not be written.
    SaveFailure(SaveState),
    Gadget(GadgetProblem),
}

/// Something wrong with one gadget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::windows::launcher) struct GadgetProblem {
    /// What dismissing the notice remembers the problem by.
    pub(in crate::windows::launcher) key: String,
    /// The gadget's name.
    pub(in crate::windows::launcher) name: String,
    pub(in crate::windows::launcher) line: String,
    /// The gadget crashed.
    pub(in crate::windows::launcher) crashed: bool,
}

/// One row of the notices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::windows::launcher) enum NoticeRow<'a> {
    One(&'a Notice),
    /// How many notices have no row of their own.
    More(usize),
}

/// The notices there are now, the most urgent first: crashes, a damaged
/// settings file, settings that are not saved, the other gadget problems.
/// A crash comes first because it closes the gadget's view, and the notice
/// is what names it then.
///
/// `save` is the state of a failed save the user has not dismissed.
/// `dismissed` holds the keys of the gadget problems the user has.
pub(in crate::windows::launcher) fn notices(
    recovery: Option<PathBuf>,
    save: Option<SaveState>,
    problems: Vec<GadgetProblem>,
    dismissed: &[String],
) -> Vec<Notice> {
    let (crashes, others): (Vec<_>, Vec<_>) = problems
        .into_iter()
        .filter(|problem| !dismissed.contains(&problem.key))
        .partition(|problem| problem.crashed);
    crashes
        .into_iter()
        .map(Notice::Gadget)
        .chain(recovery.map(Notice::Recovery))
        .chain(save.map(Notice::SaveFailure))
        .chain(others.into_iter().map(Notice::Gadget))
        .collect()
}

/// The rows of `notices`: one each while they fit [`MAX_NOTICE_ROWS`], else
/// the first ones and a row that counts the rest.
pub(in crate::windows::launcher) fn notice_rows(notices: &[Notice]) -> Vec<NoticeRow<'_>> {
    let shown = if notices.len() > MAX_NOTICE_ROWS {
        MAX_NOTICE_ROWS - 1
    } else {
        notices.len()
    };
    let mut rows: Vec<_> = notices[..shown].iter().map(NoticeRow::One).collect();
    if shown < notices.len() {
        rows.push(NoticeRow::More(notices.len() - shown));
    }
    rows
}

/// The line of the row that stands for `count` further notices.
pub(in crate::windows::launcher) fn more_text(count: usize) -> String {
    format!("and {count} more")
}

/// The gadgets that failed to start, those that crashed, those the loader
/// skipped and those the host cannot watch the clipboard for. The last
/// still run.
fn gadget_problems(model: &GadgetsModel) -> Vec<GadgetProblem> {
    let failed_to_start = model
        .failed_gadgets()
        .into_iter()
        .map(|(id, name)| GadgetProblem {
            key: start_failure_key(&id),
            line: format!("{name} failed to start"),
            name,
            crashed: false,
        });
    let crashed = model
        .crashed_gadgets()
        .into_iter()
        .map(|(id, name)| GadgetProblem {
            key: crash_key(&id),
            line: crash_notice_text(&name),
            name,
            crashed: true,
        });
    let not_loaded = model.load_failures().iter().map(|failure| GadgetProblem {
        key: load_failure_key(failure),
        line: load_failure_text(failure),
        name: failure.name.clone(),
        crashed: false,
    });
    let unwatched = model
        .gadgets_without_clipboard_watch()
        .into_iter()
        .map(|(id, name)| GadgetProblem {
            key: clipboard_watch_key(&id),
            line: format!("{name} cannot watch the clipboard"),
            name,
            crashed: false,
        });
    failed_to_start
        .chain(crashed)
        .chain(not_loaded)
        .chain(unwatched)
        .collect()
}

/// One notice in the card. Focus on its buttons takes the arrows and Return
/// from the launcher's bindings, through the dispatch path.
#[derive(IntoElement)]
pub(in crate::windows::launcher) struct NoticeBar {
    notice: LauncherNotice,
}

impl NoticeBar {
    pub(in crate::windows::launcher) fn new(notice: LauncherNotice) -> Self {
        Self { notice }
    }
}

impl RenderOnce for NoticeBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().key_context(CONTENT_FOCUS).child(self.notice)
    }
}

/// Opens Settings on the Gadgets page and hides the launcher.
fn open_gadget_settings(_: &mut Window, cx: &mut App) {
    let request = OpenRequest::Settings {
        section: Some("gadgets".to_owned()),
    };
    if let Err(error) = registry::open(request, cx) {
        log::warn!(reason:% = error; "Could not open the Gadgets settings: {error}");
    }
    // A Settings window that is already key does not take the key from the
    // launcher, so nothing else hides it.
    cx.defer(lifecycle::dismiss);
}

impl Launcher {
    /// Computes the notices again from the models. The window is only
    /// notified when they changed, as the models notify on every switch and
    /// setting.
    pub(in crate::windows::launcher) fn refresh_notices(&mut self, cx: &mut Context<Self>) {
        let services = lifecycle::services(cx);
        let session = self.session.read(cx);
        let save = services.settings.read(cx).save_state();
        let save = (save.failure.is_some() && !session.save_failure_dismissed()).then_some(save);
        let notices = notices(
            session.settings_recovery().map(Path::to_owned),
            save,
            gadget_problems(self.gadgets.read(cx)),
            session.dismissed_gadgets(),
        );
        if notices != self.notices {
            self.notices = notices;
            cx.notify();
        }
    }

    /// The height the notice rows take from the card.
    pub(in crate::windows::launcher) fn notice_height(&self) -> f32 {
        notice_rows(&self.notices).len() as f32 * LauncherNotice::height()
    }

    /// The card's notice rows, top to bottom.
    pub(in crate::windows::launcher) fn notice_bars(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<NoticeBar> {
        notice_rows(&self.notices)
            .into_iter()
            .map(|row| {
                NoticeBar::new(match row {
                    NoticeRow::One(Notice::Recovery(moved_to)) => {
                        self.render_recovery_notice(moved_to.clone())
                    }
                    NoticeRow::One(Notice::SaveFailure(save)) => {
                        self.render_save_failure_notice(save, cx)
                    }
                    NoticeRow::One(Notice::Gadget(problem)) => {
                        self.render_gadget_notice(problem, cx)
                    }
                    // The Gadgets page shows every problem, so the row has
                    // the way there and nothing to dismiss.
                    NoticeRow::More(count) => LauncherNotice::new(more_text(count))
                        .ids("notice-more")
                        .quiet()
                        .on_open(open_gadget_settings),
                })
            })
            .collect()
    }

    fn render_gadget_notice(
        &self,
        problem: &GadgetProblem,
        cx: &mut Context<Self>,
    ) -> LauncherNotice {
        let launcher = cx.entity();
        let key = problem.key.clone();
        LauncherNotice::new(problem.line.clone())
            .ids(format!("gadget-notice-{}", problem.key))
            .on_open(open_gadget_settings)
            .dismiss_label(format!("Dismiss {}", problem.name))
            .on_dismiss(move |_, cx| {
                launcher.update(cx, |this, cx| this.dismiss_problem(key.clone(), cx));
            })
    }

    fn dismiss_problem(&mut self, key: String, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            let mut keys = session.dismissed_gadgets().to_vec();
            keys.push(key);
            session.set_dismissed_gadgets(keys, cx);
        });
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
                session.update(cx, |session, cx| session.dismiss_settings_recovery(cx));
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
    ) -> LauncherNotice {
        let session = self.session.clone();
        let notice = match &save.failure {
            Some(error) if !save.retrying => {
                let settings = lifecycle::services(cx).settings.clone();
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
            }
            _ => LauncherNotice::new(RETRYING_SAVE).busy(),
        };
        notice
            .ids("save-failure-notice")
            .open_label("Retry")
            .on_dismiss(move |_, cx| {
                session.update(cx, |session, cx| {
                    session.set_save_failure_dismissed(true, cx);
                });
            })
    }
}

#[cfg(test)]
#[path = "notice_bar_tests.rs"]
mod tests;
