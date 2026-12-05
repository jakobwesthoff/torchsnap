// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rule a gadget's display name must pass. Settings, the install
//! review and the launcher show the name as the gadget's identity, so a
//! name that reads as "Torchsnap", as a bundled gadget or as another
//! installed gadget would let a gadget pass for one it is not.

use unicode_normalization::char::is_combining_mark;
use unicode_security::confusable_detection::skeleton;
use unicode_segmentation::UnicodeSegmentation;

use torchsnap_gadget_manifest::GadgetId;
use torchsnap_ui_kit::text::{clean_text, is_blank};

/// The most graphemes a display name may have.
const MAX_NAME_GRAPHEMES: usize = 40;

/// A name a gadget may not take: Torchsnap's own, a native or bundled
/// gadget's, or an installed gadget's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedName {
    /// The gadget that owns the name. A gadget does not collide with its
    /// own entry, so a bundled gadget passes its own check.
    owner: Option<GadgetId>,
    name: String,
}

impl ProtectedName {
    pub fn new(owner: Option<&GadgetId>, name: &str) -> Self {
        Self {
            owner: owner.cloned(),
            name: name.to_owned(),
        }
    }
}

/// The rule a name broke.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DisplayNameError {
    #[error("the name is empty")]
    Blank,
    #[error("the name has control, direction or invisible characters")]
    Unclean,
    #[error("the name is longer than {limit} characters")]
    TooLong { limit: usize },
    #[error("the name looks like {with:?}")]
    Collides { with: String },
}

/// The labels of the native gadgets: the ones Settings lists, and the
/// commands gadgets it does not. A WASM gadget may not take one as its
/// display name.
///
/// The list lives here, not with the gadgets, so that the name check and
/// everything that installs gadgets need no knowledge of the native ones.
/// A test in `gadget_loader` compares it with the labels the gadgets report.
pub const NATIVE_GADGET_LABELS: [&str; 5] = [
    "App Launcher",
    "Clipboard",
    "System Settings",
    "Commands",
    "System Commands",
];

/// The names no gadget may take before any gadget has loaded: the app's
/// and the native gadgets'.
pub fn fixed_protected_names() -> Vec<ProtectedName> {
    std::iter::once("Torchsnap")
        .chain(NATIVE_GADGET_LABELS)
        .map(|name| ProtectedName::new(None, name))
        .collect()
}

/// What two names look like to a reader: confusable characters mapped to
/// one prototype (UTS #39 skeleton), case folded, spaces and combining
/// marks removed, so `Tоrch snap` with a Cyrillic `о` equals `torchsnap`.
///
/// The skeleton runs before the folding and again after it. Its table maps
/// some capitals that folding would turn into another letter first: a
/// capital `I` reads as a lowercase `l` in the system font and maps to
/// it, where its lowercase `i` would not. The second pass maps what only
/// the folded name holds. The skeleton's output is decomposed, so a mark
/// such as a dot below is a character of its own and is dropped.
fn look(name: &str) -> String {
    let folded = skeleton(name).collect::<String>().to_lowercase();
    skeleton(&folded)
        .collect::<String>()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !is_combining_mark(*c))
        .collect()
}

/// Check the display name of gadget `own_id` against `protected`.
///
/// The name has to survive text cleaning unchanged, show something, fit
/// in 40 graphemes and not look like any protected name that another
/// gadget owns.
pub fn check_display_name(
    name: &str,
    own_id: &GadgetId,
    protected: &[ProtectedName],
) -> Result<(), DisplayNameError> {
    if is_blank(name) {
        return Err(DisplayNameError::Blank);
    }
    if clean_text(name) != name {
        return Err(DisplayNameError::Unclean);
    }
    if name.graphemes(true).count() > MAX_NAME_GRAPHEMES {
        return Err(DisplayNameError::TooLong {
            limit: MAX_NAME_GRAPHEMES,
        });
    }

    let looks = look(name);
    for other in protected {
        if other.owner.as_ref() == Some(own_id) {
            continue;
        }
        if look(&other.name) == looks {
            return Err(DisplayNameError::Collides {
                with: other.name.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "gadget_name_tests.rs"]
mod tests;
