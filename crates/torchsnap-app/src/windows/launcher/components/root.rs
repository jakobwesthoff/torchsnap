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

use crate::components::LauncherMascot;
use crate::windows::launcher::snow::SnowLayers;
use crate::windows::launcher::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};

/// What the window holds. `root` is the window's root with its key
/// context, focus and action handlers. The card stands in the trap, which
/// the launcher's Tab handler steps, so Tab stays inside it. While
/// `behind_overlay`, an overlay is open, the host's confirmation or a
/// view's, and the screen reader cannot reach the card: the confirmation
/// stands beside it, and a view's overlay draws its dialog deferred, which
/// puts the dialog beside the card in the accessibility tree too.
#[derive(IntoElement)]
pub(in crate::windows::launcher) struct LauncherRoot {
    pub(in crate::windows::launcher) root: Stateful<Div>,
    pub(in crate::windows::launcher) behind_overlay: bool,
    pub(in crate::windows::launcher) trap: FocusTrap,
    pub(in crate::windows::launcher) card: Card,
    pub(in crate::windows::launcher) confirmation: Option<AnyElement>,
    pub(in crate::windows::launcher) announcement: Option<AnyElement>,
    pub(in crate::windows::launcher) mascot: Option<LauncherMascot>,
    pub(in crate::windows::launcher) snow: SnowLayers,
}

impl RenderOnce for LauncherRoot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let snow = self.snow;
        let card = self
            .trap
            .contain(div())
            .absolute()
            .top(px(CARD_TOP_OFFSET))
            .left(px(SHADOW_PADDING))
            .w(px(CARD_WIDTH))
            // A screen reader stays in the overlay's dialog while it
            // shows, as Tab does.
            .child(BehindModal::new("launcher-behind", self.behind_overlay).child(self.card))
            .children(snow.on_card)
            .children(self.confirmation)
            .children(self.announcement)
            .children(self.mascot)
            .children(snow.on_figure);
        let root = self
            .root
            .children(snow.behind)
            .child(card)
            .children(snow.in_front);
        motion::window_fade(root, window, cx)
    }
}
