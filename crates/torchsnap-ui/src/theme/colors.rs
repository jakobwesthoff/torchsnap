// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The semantic colour tokens, light and dark.
//!
//! The first group mirrors `packages/gadget-sdk/theme.css` token for
//! token (Tailwind's oklch palette converted to sRGB), which stays the
//! reference while the React UI exists. The tests at the bottom compare
//! each token with that file. The rest has no CSS token: the React code
//! spells these as Tailwind utilities at the use site, or the native UI
//! needs them for the first time.

use gpui::{Hsla, WindowAppearance, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    // Text
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_muted: Hsla,
    /// Labels of form rows.
    pub text_label: Hsla,
    /// The search field's placeholder. Dark mode overrides it in
    /// `theme.css` with a fixed grey, light mode takes the muted text.
    pub placeholder: Hsla,

    // Surfaces
    /// The card's background.
    pub surface: Hsla,
    /// Key cap background.
    pub surface_inset: Hsla,
    pub surface_sidebar: Hsla,
    pub surface_group: Hsla,
    pub surface_hover: Hsla,
    pub surface_active: Hsla,

    /// The sidebar's two drop shadows, near (`0 2px 8px`) and far
    /// (`0 1px 2px`).
    pub sidebar_shadow_near: Hsla,
    pub sidebar_shadow_far: Hsla,

    // Borders
    pub border: Hsla,
    pub border_input: Hsla,
    pub border_divider: Hsla,
    pub border_hover: Hsla,

    // Accent
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// Text and thumb colour on an accent or error fill.
    pub on_accent: Hsla,
    pub accent_muted: Hsla,
    /// Background of the selected row.
    pub selection: Hsla,

    // Status and interaction, without a token in `theme.css`
    pub error: Hsla,
    pub warning: Hsla,
    /// Background of selected text in the search field. The React
    /// launcher leaves it to the browser; this is accent at 25 % in
    /// light and 35 % in dark.
    pub text_selection: Hsla,
    /// The ring around a control focused from the keyboard.
    pub focus_ring: Hsla,
    /// Dims the window behind a modal.
    pub modal_scrim: Hsla,

    // The console's log levels: the text colours of `LogItemRow.tsx`
    // (`text-red-400`, `text-amber-400`, `text-blue-400`). Debug and
    // trace have no colour in React; they take grey steps.
    pub log_error: Hsla,
    pub log_warn: Hsla,
    pub log_info: Hsla,
    pub log_debug: Hsla,
    pub log_trace: Hsla,

    // The launcher card
    /// The card's inset top highlight.
    pub card_highlight: Hsla,
    /// The card's two drop shadows, near and far.
    pub card_shadow_near: Hsla,
    pub card_shadow_far: Hsla,
}

impl Colors {
    pub fn light() -> Self {
        let gray_400 = rgb(0x99a1af).into();
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0x1e2939).into(),
            text_secondary: rgb(0x4a5565).into(),
            text_tertiary: rgb(0x6a7282).into(),
            text_muted: gray_400,
            text_label: rgb(0x364153).into(),
            placeholder: gray_400,

            surface: rgb(0xffffff).into(),
            surface_inset: rgb(0xf9fafb).into(),
            surface_sidebar: rgb(0xf8f5ef).into(),
            surface_group: rgb(0xfaf8f3).into(),
            surface_hover: rgb(0xf9fafb).into(),
            surface_active: rgb(0xf3f4f6).into(),

            sidebar_shadow_near: rgba(0x0000000f).into(),
            sidebar_shadow_far: rgba(0x0000000a).into(),

            border: rgb(0xe5e7eb).into(),
            border_input: rgb(0xd1d5dc).into(),
            border_divider: rgb(0xf3f4f6).into(),
            border_hover: rgb(0xd1d5dc).into(),

            accent: orange_500,
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
            accent_muted: rgb(0xff8904).into(),
            selection: rgba(0xff69001a).into(),

            error: rgb(0xfb2c36).into(),
            warning: rgb(0xfe9a00).into(),
            text_selection: rgba(0xff690040).into(),
            focus_ring: orange_500,
            modal_scrim: rgba(0x00000066).into(),

            log_error: rgb(0xff6467).into(),
            log_warn: rgb(0xffb900).into(),
            log_info: rgb(0x51a2ff).into(),
            log_debug: gray_400,
            log_trace: rgb(0x6a7282).into(),

            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
        }
    }

    pub fn dark() -> Self {
        let orange_500 = rgb(0xff6900).into();
        Self {
            text_primary: rgb(0xffffff).into(),
            text_secondary: rgba(0xffffffb3).into(),
            text_tertiary: rgba(0xffffff80).into(),
            text_muted: rgba(0xffffff66).into(),
            text_label: rgba(0xffffffcc).into(),
            placeholder: rgb(0x6a6c75).into(),

            surface: rgb(0x1c1c1e).into(),
            surface_inset: rgb(0x2c2c2e).into(),
            surface_sidebar: rgb(0x222224).into(),
            surface_group: rgb(0x1f1f21).into(),
            surface_hover: rgb(0x2a2a2c).into(),
            surface_active: rgb(0x3a3a3c).into(),

            sidebar_shadow_near: rgba(0x00000066).into(),
            sidebar_shadow_far: rgba(0x00000040).into(),

            border: rgb(0x3a3a3c).into(),
            border_input: rgb(0x48484a).into(),
            border_divider: rgb(0x2c2c2e).into(),
            border_hover: rgb(0x545456).into(),

            accent: orange_500,
            accent_hover: rgb(0xf54a00).into(),
            on_accent: rgb(0xffffff).into(),
            accent_muted: rgb(0xff8904).into(),
            selection: rgb(0x2a2a2c).into(),

            error: rgb(0xfb2c36).into(),
            warning: rgb(0xfe9a00).into(),
            text_selection: rgba(0xff690059).into(),
            focus_ring: orange_500,
            modal_scrim: rgba(0x00000099).into(),

            log_error: rgb(0xff6467).into(),
            log_warn: rgb(0xffb900).into(),
            log_info: rgb(0x51a2ff).into(),
            log_debug: rgba(0xffffff66).into(),
            log_trace: rgba(0xffffff40).into(),

            card_highlight: rgba(0xffffff0f).into(),
            card_shadow_near: rgba(0x0000001f).into(),
            card_shadow_far: rgba(0x00000029).into(),
        }
    }

    /// The vibrant variants are macOS's translucent chrome flavours of
    /// the same two looks.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use gpui::Rgba;

    use super::*;

    // =========================================================
    // A reader for theme.css, just big enough for its constructs
    // =========================================================

    /// Tailwind v4's palette as sRGB hex, for the steps `theme.css`
    /// names with `var(--color-<name>-<step>)`. The CSS file cannot
    /// resolve them itself: Tailwind defines them at build time.
    const TAILWIND: &[(&str, u32)] = &[
        ("white", 0xffffff),
        ("gray-50", 0xf9fafb),
        ("gray-100", 0xf3f4f6),
        ("gray-200", 0xe5e7eb),
        ("gray-300", 0xd1d5dc),
        ("gray-400", 0x99a1af),
        ("gray-500", 0x6a7282),
        ("gray-600", 0x4a5565),
        ("gray-700", 0x364153),
        ("gray-800", 0x1e2939),
        ("orange-400", 0xff8904),
        ("orange-500", 0xff6900),
        ("orange-600", 0xf54a00),
    ];

    /// The text of the block that follows `header`, without its braces.
    /// Nested blocks stay inside.
    fn block<'a>(css: &'a str, header: &str) -> &'a str {
        let start = css
            .find(header)
            .unwrap_or_else(|| panic!("theme.css has no `{header}` block"))
            + header.len();
        let mut depth = 1;
        for (offset, ch) in css[start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &css[start..start + offset];
                    }
                }
                _ => {}
            }
        }
        panic!("`{header}` block of theme.css is not closed");
    }

    fn strip_comments(css: &str) -> String {
        let mut out = String::new();
        let mut rest = css;
        while let Some(open) = rest.find("/*") {
            out.push_str(&rest[..open]);
            let close = rest[open..].find("*/").expect("comments are closed") + open + 2;
            rest = &rest[close..];
        }
        out.push_str(rest);
        out
    }

    /// The `--name: value;` declarations of a block, nested blocks
    /// skipped.
    fn declarations(block: &str) -> HashMap<String, String> {
        let mut flat = String::new();
        let mut depth = 0;
        for ch in block.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ if depth == 0 => flat.push(ch),
                _ => {}
            }
        }
        flat.split(';')
            .filter_map(|declaration| {
                let (name, value) = declaration.split_once(':')?;
                let name = name.trim().strip_prefix("--")?;
                let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                Some((name.to_string(), value))
            })
            .collect()
    }

    /// One colour as RGBA: channels 0 to 255, alpha 0 to 1.
    type Colour = [f32; 4];

    struct Sheet {
        values: HashMap<String, String>,
        /// The dark block's `::placeholder` colour.
        dark_placeholder: String,
    }

    impl Sheet {
        fn read(dark: bool) -> Self {
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../packages/gadget-sdk/theme.css"
            );
            let css = strip_comments(&std::fs::read_to_string(path).expect("theme.css exists"));
            let mut values = declarations(block(&css, "@theme {"));
            let dark_block = block(&css, "[data-theme=\"dark\"] {");
            if dark {
                // Dark mode overrides some tokens and inherits the rest.
                values.extend(declarations(dark_block));
            }
            let dark_placeholder = dark_block
                .split("::placeholder")
                .nth(1)
                .and_then(|rest| rest.split("color:").nth(1))
                .and_then(|rest| rest.split(';').next())
                .expect("the dark block fixes the placeholder colour")
                .trim()
                .to_string();
            Self {
                values,
                dark_placeholder,
            }
        }

        fn colour(&self, token: &str) -> Colour {
            let value = self
                .values
                .get(token)
                .unwrap_or_else(|| panic!("theme.css has no `--{token}`"));
            self.parse(value)
        }

        fn parse(&self, value: &str) -> Colour {
            if let Some(hex) = value.strip_prefix('#') {
                return from_hex(u32::from_str_radix(hex, 16).expect("hex colour"));
            }
            if let Some(name) = value
                .strip_prefix("var(--color-")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                if let Some((_, bits)) = TAILWIND.iter().find(|(known, _)| *known == name) {
                    return from_hex(*bits);
                }
                return self.colour(&format!("color-{name}"));
            }
            if let Some(args) = value.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
                let numbers: Vec<f32> = args
                    .split(|c: char| c.is_whitespace() || c == '/' || c == ',')
                    .filter(|part| !part.is_empty())
                    .map(|part| part.parse().expect("rgb number"))
                    .collect();
                let alpha = numbers.get(3).copied().unwrap_or(1.0);
                return [numbers[0], numbers[1], numbers[2], alpha];
            }
            // `color-mix(in srgb, <colour> <n>%, transparent)` is the colour
            // at n % of its alpha.
            if let Some(args) = value
                .strip_prefix("color-mix(in srgb, ")
                .and_then(|r| r.strip_suffix(", transparent)"))
            {
                let (colour, percent) = args.rsplit_once(' ').expect("colour and percentage");
                let mut mixed = self.parse(colour);
                let percent: f32 = percent.trim_end_matches('%').parse().expect("percentage");
                mixed[3] *= percent / 100.0;
                return mixed;
            }
            panic!("theme.css value `{value}` is not understood by this test");
        }

        /// The alpha of each layer in `--sidebar-shadow`.
        fn shadow_alphas(&self) -> Vec<f32> {
            self.values["sidebar-shadow"]
                .split("rgba(")
                .skip(1)
                .map(|layer| {
                    let args = layer.split(')').next().expect("closed rgba");
                    let alpha = args.rsplit(',').next().expect("alpha argument");
                    alpha.trim().parse().expect("shadow alpha")
                })
                .collect()
        }
    }

    fn from_hex(bits: u32) -> Colour {
        [
            ((bits >> 16) & 0xff) as f32,
            ((bits >> 8) & 0xff) as f32,
            (bits & 0xff) as f32,
            1.0,
        ]
    }

    fn actual(colour: Hsla) -> Colour {
        let rgba = Rgba::from(colour);
        [rgba.r * 255.0, rgba.g * 255.0, rgba.b * 255.0, rgba.a]
    }

    fn assert_close(token: &str, appearance: &str, got: Colour, want: Colour) {
        let channels_close = got[..3]
            .iter()
            .zip(&want[..3])
            .all(|(a, b)| (a - b).abs() < 1.0);
        assert!(
            channels_close && (got[3] - want[3]).abs() < 0.005,
            "{token} in {appearance}: theme.css says {want:?}, Colors says {got:?}"
        );
    }

    /// Every colour token of `theme.css` and the field that carries it.
    fn token_fields(colors: &Colors) -> Vec<(&'static str, Hsla)> {
        vec![
            ("color-text-primary", colors.text_primary),
            ("color-text-secondary", colors.text_secondary),
            ("color-text-tertiary", colors.text_tertiary),
            ("color-text-muted", colors.text_muted),
            ("color-text-label", colors.text_label),
            ("color-surface", colors.surface),
            ("color-surface-inset", colors.surface_inset),
            ("color-surface-sidebar", colors.surface_sidebar),
            ("color-surface-group", colors.surface_group),
            ("color-surface-hover", colors.surface_hover),
            ("color-surface-active", colors.surface_active),
            ("color-border", colors.border),
            ("color-border-input", colors.border_input),
            ("color-border-divider", colors.border_divider),
            ("color-border-hover", colors.border_hover),
            ("color-accent", colors.accent),
            ("color-accent-hover", colors.accent_hover),
            ("color-accent-muted", colors.accent_muted),
            ("color-selection", colors.selection),
        ]
    }

    fn check(dark: bool) {
        let (appearance, colors) = if dark {
            ("dark", Colors::dark())
        } else {
            ("light", Colors::light())
        };
        let sheet = Sheet::read(dark);
        for (token, field) in token_fields(&colors) {
            assert_close(token, appearance, actual(field), sheet.colour(token));
        }

        let alphas = sheet.shadow_alphas();
        assert_eq!(alphas.len(), 2, "the sidebar shadow has two layers");
        let black = |alpha| [0.0, 0.0, 0.0, alpha];
        assert_close(
            "sidebar-shadow near",
            appearance,
            actual(colors.sidebar_shadow_near),
            black(alphas[0]),
        );
        assert_close(
            "sidebar-shadow far",
            appearance,
            actual(colors.sidebar_shadow_far),
            black(alphas[1]),
        );

        // Light mode has no placeholder rule and the browser shows the
        // muted text colour; dark mode fixes it.
        let placeholder = if dark {
            sheet.parse(&sheet.dark_placeholder)
        } else {
            sheet.colour("color-text-muted")
        };
        assert_close(
            "placeholder",
            appearance,
            actual(colors.placeholder),
            placeholder,
        );
    }

    #[test]
    fn light_tokens_match_theme_css() {
        check(false);
    }

    #[test]
    fn dark_tokens_match_theme_css() {
        check(true);
    }

    #[test]
    fn every_css_token_is_covered() {
        // A token added to `theme.css` fails here until `Colors` carries
        // it.
        let covered: Vec<&str> = token_fields(&Colors::light()).iter().map(|t| t.0).collect();
        for dark in [false, true] {
            let sheet = Sheet::read(dark);
            for name in sheet.values.keys().filter(|n| n.starts_with("color-")) {
                assert!(
                    covered.contains(&name.as_str()),
                    "theme.css declares --{name}, which Colors does not carry"
                );
            }
        }
    }

    #[test]
    fn vibrant_appearances_use_their_plain_palette() {
        assert_eq!(
            Colors::for_appearance(WindowAppearance::VibrantDark),
            Colors::dark()
        );
        assert_eq!(
            Colors::for_appearance(WindowAppearance::VibrantLight),
            Colors::light()
        );
    }

    #[test]
    fn extra_tokens_are_visible_in_both_appearances() {
        // These tokens have no CSS to compare with, so the test pins that
        // none stayed fully transparent by accident.
        for colors in [Colors::light(), Colors::dark()] {
            for colour in [
                colors.error,
                colors.warning,
                colors.focus_ring,
                colors.modal_scrim,
                colors.text_selection,
                colors.log_error,
                colors.log_warn,
                colors.log_info,
                colors.log_debug,
                colors.log_trace,
            ] {
                assert!(colour.a > 0.0);
            }
        }
    }
}
