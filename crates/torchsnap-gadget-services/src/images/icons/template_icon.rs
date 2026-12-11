// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Template icons: one-colour SVG files the launcher fills with its text
//! colour, such as the `-symbolic` icons of GNOME's settings panes.
//!
//! A built-in gadget names one as an `AssetIcon` under the host's own
//! scheme, `torchsnap-template-icon://` followed by the absolute path of
//! the SVG file. The gadget runtime refuses every `AssetIcon` of a WASM
//! gadget that holds `://` and is no favicon URL the host handed out, so
//! only the host's own gadgets reach the scheme. The icon is never drawn
//! into the icon cache: GPUI reads the file and draws it as a mask.

use std::path::Path;

/// The scheme of a template icon's `AssetIcon`.
const TEMPLATE_ICON_SCHEME: &str = "torchsnap-template-icon://";

/// The `AssetIcon` text of the template icon in `svg`.
pub fn template_icon_url(svg: &Path) -> String {
    format!("{TEMPLATE_ICON_SCHEME}{}", svg.display())
}

/// The SVG file of a template icon's `AssetIcon` text, or `None` for any
/// other icon. Only an absolute path counts.
pub fn template_icon_file(asset: &str) -> Option<&Path> {
    asset
        .strip_prefix(TEMPLATE_ICON_SCHEME)
        .map(Path::new)
        .filter(|path| path.is_absolute())
}

#[cfg(test)]
#[path = "template_icon_tests.rs"]
mod tests;
