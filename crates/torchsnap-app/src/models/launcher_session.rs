// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LauncherSession`: what outlives the launcher window, which exists only
//! while shown. It keeps the query of a hidden launcher, the mascot of the
//! open launcher and the characters shown recently.
//!
//! The rules (section 5.2 of the architecture):
//! - Hiding the launcher keeps its query for the next show.
//! - Dismissing it clears the query.
//! - A damaged `settings.json` that was moved aside at start is reported
//!   by the launcher's notice until the user dismisses it; the model
//!   keeps that across windows.
//! - The gadget problems the user dismissed the notice for stay dismissed
//!   in the windows that follow.
//! - A query set while no window exists (control channel `query`) is kept
//!   the same way, and the next window starts with it.
//!
//! The mascot types come from the launcher parts in `shared/`, which own
//! placing the mascot; `windows/launcher/mascot_lifecycle.rs` decides what
//! this model holds.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, RenderImage};

use torchsnap_core::mascot::selection::remember_shown;

use crate::shared::launcher_parts::mascot::{MascotInfo, MascotMode};

/// The mascot the open launcher shows, already decoded.
#[derive(Clone)]
pub struct PreparedMascot {
    pub mode: MascotMode,
    pub variant: String,
    pub info: Option<MascotInfo>,
    pub image: Arc<RenderImage>,
    /// The edge of the WebP file the image was decoded from.
    pub file_size: u32,
    /// Whether `randomMascots` was on when the variant was drawn. With it
    /// off the variant is `original`, which is not a draw to remember.
    pub random: bool,
}

#[derive(Default)]
pub struct LauncherSession {
    query: Option<String>,
    mascot: Option<PreparedMascot>,
    /// Characters shown lately, newest first.
    recent: Vec<String>,
    /// Where the damaged `settings.json` of this start was moved to, until
    /// the user dismisses the notice that says so.
    settings_recovery: Option<PathBuf>,
    /// The failed gadgets the user dismissed the launcher's notice for.
    /// A gadget that starts again leaves the set, so a later failure of it
    /// shows anew.
    dismissed_gadgets: Vec<String>,
    /// The user dismissed the notice for the settings that could not be
    /// saved. It stays dismissed until a save succeeds, so the next
    /// failure shows anew.
    save_failure_dismissed: bool,
    /// How many times a launcher was put on screen, new or brought back
    /// from its fade-out.
    shows: u64,
}

impl LauncherSession {
    /// The query the next launcher window starts with.
    pub fn kept_query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// Keeps `query` for the next window: the launcher was hidden, or a
    /// query arrived while no window exists. An empty query keeps nothing.
    pub fn keep_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = (!query.is_empty()).then_some(query);
        cx.notify();
    }

    /// The launcher was dismissed: the next show starts empty.
    pub fn clear_query(&mut self, cx: &mut Context<Self>) {
        if self.query.take().is_some() {
            cx.notify();
        }
    }

    /// Hands the kept query to a window that is being shown.
    pub fn take_query(&mut self) -> Option<String> {
        self.query.take()
    }

    /// A launcher is being shown. Returns the number of this show, which
    /// an action that started during it keeps to tell whether its result
    /// still belongs to what is on screen.
    pub fn begin_show(&mut self) -> u64 {
        self.shows += 1;
        self.shows
    }

    /// The number of the latest show.
    pub fn current_show(&self) -> u64 {
        self.shows
    }

    pub fn mascot(&self) -> Option<&PreparedMascot> {
        self.mascot.as_ref()
    }

    /// Replaces the held mascot and returns the previous one, whose
    /// image the caller drops from the atlas.
    pub fn replace_mascot(
        &mut self,
        next: Option<PreparedMascot>,
        cx: &mut Context<Self>,
    ) -> Option<PreparedMascot> {
        cx.notify();
        std::mem::replace(&mut self.mascot, next)
    }

    /// The file a damaged `settings.json` was moved to at start, while the
    /// notice for it has not been dismissed.
    pub fn settings_recovery(&self) -> Option<&Path> {
        self.settings_recovery.as_deref()
    }

    pub fn set_settings_recovery(&mut self, moved_to: PathBuf, cx: &mut Context<Self>) {
        self.settings_recovery = Some(moved_to);
        cx.notify();
    }

    pub fn dismiss_settings_recovery(&mut self, cx: &mut Context<Self>) {
        if self.settings_recovery.take().is_some() {
            cx.notify();
        }
    }

    pub fn dismissed_gadgets(&self) -> &[String] {
        &self.dismissed_gadgets
    }

    pub fn set_dismissed_gadgets(&mut self, keys: Vec<String>, cx: &mut Context<Self>) {
        if keys != self.dismissed_gadgets {
            self.dismissed_gadgets = keys;
            cx.notify();
        }
    }

    pub fn save_failure_dismissed(&self) -> bool {
        self.save_failure_dismissed
    }

    pub fn set_save_failure_dismissed(&mut self, dismissed: bool, cx: &mut Context<Self>) {
        if dismissed != self.save_failure_dismissed {
            self.save_failure_dismissed = dismissed;
            cx.notify();
        }
    }

    pub fn recent_characters(&self) -> &[String] {
        &self.recent
    }

    /// Records that `character` was on screen, so the next draws avoid it.
    pub fn remember_character(&mut self, character: &str) {
        self.recent = remember_shown(&self.recent, character);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Entity, TestAppContext};

    use super::*;

    fn session(cx: &mut TestAppContext) -> Entity<LauncherSession> {
        cx.update(|cx| cx.new(|_| LauncherSession::default()))
    }

    #[gpui::test]
    fn hiding_keeps_the_query_for_the_next_show(cx: &mut TestAppContext) {
        let session = session(cx);
        session.update(cx, |session, cx| session.keep_query("calc".into(), cx));
        assert_eq!(
            session.update(cx, |session, _| session.take_query()),
            Some("calc".to_owned())
        );
        assert_eq!(
            session.update(cx, |session, _| session.take_query()),
            None,
            "a show takes the query once"
        );
    }

    #[gpui::test]
    fn dismissing_clears_the_kept_query(cx: &mut TestAppContext) {
        let session = session(cx);
        session.update(cx, |session, cx| {
            session.keep_query("calc".into(), cx);
            session.clear_query(cx);
        });
        assert_eq!(
            session.read_with(cx, |session, _| session.kept_query().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn the_settings_recovery_stays_until_it_is_dismissed(cx: &mut TestAppContext) {
        let session = session(cx);
        let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
        let read = |cx: &mut TestAppContext| {
            session.read_with(cx, |session, _| {
                session.settings_recovery().map(Path::to_owned)
            })
        };
        assert_eq!(read(cx), None);

        session.update(cx, |session, cx| {
            session.set_settings_recovery(moved.clone(), cx)
        });
        assert_eq!(read(cx), Some(moved));
        session.update(cx, |session, cx| session.clear_query(cx));
        assert!(
            read(cx).is_some(),
            "a dismissed launcher keeps the recovery"
        );

        session.update(cx, |session, cx| session.dismiss_settings_recovery(cx));
        assert_eq!(read(cx), None);
    }

    #[gpui::test]
    fn dismissed_gadgets_are_kept(cx: &mut TestAppContext) {
        let session = session(cx);
        let keys = vec!["clipboard-manager".to_owned()];

        session.update(cx, |session, cx| {
            session.set_dismissed_gadgets(keys.clone(), cx)
        });

        assert_eq!(
            session.read_with(cx, |session, _| session.dismissed_gadgets().to_vec()),
            keys
        );
    }

    #[gpui::test]
    fn each_show_gets_the_next_number(cx: &mut TestAppContext) {
        let session = session(cx);
        let numbers = session.update(cx, |session, _| {
            assert_eq!(session.current_show(), 0, "nothing was shown yet");
            [session.begin_show(), session.begin_show()]
        });
        assert_eq!(numbers, [1, 2]);
        assert_eq!(
            session.read_with(cx, |session, _| session.current_show()),
            2
        );
    }

    #[gpui::test]
    fn an_empty_query_keeps_nothing(cx: &mut TestAppContext) {
        let session = session(cx);
        session.update(cx, |session, cx| {
            session.keep_query("calc".into(), cx);
            session.keep_query(String::new(), cx);
        });
        assert_eq!(session.update(cx, |session, _| session.take_query()), None);
    }
}
