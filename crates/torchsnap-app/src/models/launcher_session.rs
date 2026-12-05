// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LauncherSession`: what outlives the launcher window, which exists only
//! while shown. It keeps the query of a hidden launcher, the mascot
//! prepared for the next show and the characters shown recently.
//!
//! The rules (section 5.2 of the architecture):
//! - Hiding the launcher keeps its query for the next show.
//! - Dismissing it clears the query.
//! - A query set while no window exists (control channel `query`) is kept
//!   the same way, and the next window starts with it.
//!
//! The mascot types come from the launcher parts in `shared/`, which own
//! placing the mascot; `windows/launcher/mascot_lifecycle.rs` decides what
//! this model holds.

use std::sync::Arc;

use gpui::{Context, RenderImage};

use torchsnap_core::mascot::selection::remember_shown;

use crate::shared::launcher_parts::mascot::{MascotInfo, MascotMode};

/// The mascot drawn for the next show, already decoded.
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

    pub fn mascot(&self) -> Option<&PreparedMascot> {
        self.mascot.as_ref()
    }

    /// Replaces the prepared mascot and returns the previous one, whose
    /// image the caller drops from the atlas.
    pub fn replace_mascot(
        &mut self,
        next: Option<PreparedMascot>,
        cx: &mut Context<Self>,
    ) -> Option<PreparedMascot> {
        cx.notify();
        std::mem::replace(&mut self.mascot, next)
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
    fn an_empty_query_keeps_nothing(cx: &mut TestAppContext) {
        let session = session(cx);
        session.update(cx, |session, cx| {
            session.keep_query("calc".into(), cx);
            session.keep_query(String::new(), cx);
        });
        assert_eq!(session.update(cx, |session, _| session.take_query()), None);
    }
}
