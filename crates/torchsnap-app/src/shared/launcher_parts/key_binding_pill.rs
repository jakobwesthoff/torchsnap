// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A key combination as key caps side by side (`KeyBindingPill.tsx`,
//! `KeyCap.tsx`).

use gpui::{App, BoxShadow, Div, SharedString, Window, div, prelude::*, px};

use crate::shared::launcher_parts::slots::KeyCombo;
use torchsnap_ui::theme::{self, Palette};

#[derive(IntoElement)]
pub struct KeyBindingPill {
    caps: Vec<&'static str>,
}

impl KeyBindingPill {
    /// The key caps' `h-5`.
    pub const HEIGHT: f32 = 20.0;

    /// One cap per modifier in menu order, then the key, as macOS glyphs.
    pub fn new(combo: &KeyCombo) -> Self {
        Self { caps: combo.caps() }
    }
}

impl RenderOnce for KeyBindingPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .children(self.caps.into_iter().map(|cap| key_cap(cap, &palette)))
    }
}

/// `h-5 min-w-5 px-1 rounded border bg-surface-inset font-mono text-[11px]`.
fn key_cap(cap: &'static str, palette: &Palette) -> Div {
    div()
        .h(px(KeyBindingPill::HEIGHT))
        .min_w(px(20.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(palette.border)
        .bg(palette.surface_inset)
        .shadow(vec![BoxShadow::new(px(0.), px(1.), palette.border)])
        .font_family(torchsnap_ui::assets::MONO_FONT_FAMILY)
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(palette.text_muted)
        .child(SharedString::from(cap))
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::shared::launcher_parts::slots::Modifier;
    use torchsnap_ui::test_support::laid_out_height;

    #[gpui::test]
    fn the_pill_is_as_high_as_its_caps(cx: &mut TestAppContext) {
        let combo = KeyCombo {
            modifiers: vec![Modifier::Command, Modifier::Shift],
            key: "r",
        };
        let height = laid_out_height(cx, move || KeyBindingPill::new(&combo).into_any_element());
        assert_eq!(height, KeyBindingPill::HEIGHT);
    }

    #[test]
    fn caps_follow_the_combination() {
        let escape = KeyCombo {
            modifiers: Vec::new(),
            key: "Escape",
        };
        assert_eq!(KeyBindingPill::new(&escape).caps, ["Esc"]);
    }
}
