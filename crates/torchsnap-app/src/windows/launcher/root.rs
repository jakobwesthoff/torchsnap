// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's window: the card at the top of a transparent window,
//! the confirmation over it, the live announcements and the mascot.

use gpui::{
    AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Stateful, Styled, Window, div, px,
};
use torchsnap_ui::layout::Card;
use torchsnap_ui::motion;
use torchsnap_ui::overlay::focus_trap::FocusTrap;
use torchsnap_ui::overlay::modal::BehindModal;

use super::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};
use crate::shared::launcher_parts::LauncherMascot;

/// What the window holds. `root` is the window's root with its key
/// context, focus and action handlers. The card stands in the trap, which
/// keeps Tab inside it, and a waiting `confirmation` takes the screen
/// reader's place from the card.
#[derive(IntoElement)]
pub(super) struct LauncherRoot {
    pub(super) root: Stateful<Div>,
    pub(super) trap: FocusTrap,
    pub(super) card: Card,
    pub(super) confirmation: Option<AnyElement>,
    pub(super) announcement: Option<AnyElement>,
    pub(super) view_speech: Option<AnyElement>,
    pub(super) mascot: Option<LauncherMascot>,
}

impl RenderOnce for LauncherRoot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let confirming = self.confirmation.is_some();
        let root = self.root.child(
            self.trap
                .attach(div())
                .absolute()
                .top(px(CARD_TOP_OFFSET))
                .left(px(SHADOW_PADDING))
                .w(px(CARD_WIDTH))
                // A screen reader stays in the confirmation's dialog while
                // it waits, as Tab does.
                .child(BehindModal::new("launcher-behind", confirming).child(self.card))
                .children(self.confirmation)
                .children(self.announcement)
                .children(self.view_speech)
                .children(self.mascot),
        );
        motion::window_fade(root, window, cx)
    }
}
