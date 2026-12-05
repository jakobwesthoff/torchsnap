// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lifecycle of a gadget: start, stop, setting changes and
//! shortcut presses.
//!
//! The WIT splits these over three exports, `lifecycle` (required),
//! `setting-events` and `shortcuts` (both optional on the host side).
//! The world exports all three, so a gadget would have to answer a
//! setting change and a shortcut press even without any. Implement
//! [`Lifecycle`] instead and leave out what the gadget does not use:
//!
//! ```ignore
//! impl Lifecycle for Calculator {
//!     fn enable() -> Result<(), String> { Ok(()) }
//!     fn disable() {}
//!     fn on_setting_changed(key: String, value: String) { /* ... */ }
//! }
//! ```

use torchsnap_gadget_ui::{Cmd, Never};

use crate::wit_ui_types::Effect;
use crate::{LifecycleGuest, SettingEventsGuest, ShortcutsGuest};

/// Interim: this belongs to the API that `Gadget` replaces, and a later
/// step removes it. Write a `Gadget` and wire it with `define_gadget!`.
pub trait Lifecycle {
    /// Start the gadget. `Err` tells the host the start failed, and
    /// the host shows the text in Settings.
    fn enable() -> Result<(), String>;

    /// Stop the gadget.
    fn disable();

    /// A setting of this gadget changed. `key` is relative to the
    /// gadget's namespace and `value` is JSON, as in `settings::get`.
    /// A gadget without settings can leave this out.
    fn on_setting_changed(_key: String, _value: String) {}

    /// A shortcut of the manifest's `[shortcuts]` table was pressed.
    /// The host honours the effects that make sense without an open
    /// launcher. A gadget without shortcuts never receives this call,
    /// so the default answers with an error that names the id.
    fn shortcut_pressed(id: String) -> Result<Cmd<Never>, String> {
        Err(format!("gadget declares no shortcuts: {id}"))
    }
}

impl<T: Lifecycle> LifecycleGuest for T {
    fn enable() -> Result<(), String> {
        T::enable()
    }

    fn disable() {
        T::disable();
    }
}

impl<T: Lifecycle> SettingEventsGuest for T {
    fn on_setting_changed(key: String, value: String) {
        T::on_setting_changed(key, value);
    }
}

impl<T: Lifecycle> ShortcutsGuest for T {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        T::shortcut_pressed(id).map(crate::effects::encode_cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoShortcuts;

    impl Lifecycle for NoShortcuts {
        fn enable() -> Result<(), String> {
            Ok(())
        }
        fn disable() {}
    }

    struct OpensSettings;

    impl Lifecycle for OpensSettings {
        fn enable() -> Result<(), String> {
            Ok(())
        }
        fn disable() {}
        fn shortcut_pressed(id: String) -> Result<Cmd<Never>, String> {
            match id.as_str() {
                "open" => Ok(Cmd::open_settings()),
                other => Err(format!("unknown shortcut {other}")),
            }
        }
    }

    #[test]
    fn a_gadget_without_shortcuts_answers_a_press_with_an_error_naming_the_id() {
        let error = <NoShortcuts as ShortcutsGuest>::shortcut_pressed("open-history".into())
            .expect_err("the default refuses");
        assert_eq!(error, "gadget declares no shortcuts: open-history");
    }

    #[test]
    fn a_press_reaches_the_shortcut_handler_and_comes_back_as_effects() {
        let effects = <OpensSettings as ShortcutsGuest>::shortcut_pressed("open".into())
            .expect("the press is handled");
        assert!(matches!(effects.as_slice(), [Effect::OpenSettings]));
        assert_eq!(
            <OpensSettings as ShortcutsGuest>::shortcut_pressed("other".into()).err(),
            Some("unknown shortcut other".to_string())
        );
    }

    #[test]
    fn a_gadget_without_settings_takes_a_setting_change_without_effect() {
        <NoShortcuts as SettingEventsGuest>::on_setting_changed("k".into(), "1".into());
    }

    #[test]
    fn enable_and_disable_reach_the_gadget() {
        assert_eq!(<NoShortcuts as LifecycleGuest>::enable(), Ok(()));
        <NoShortcuts as LifecycleGuest>::disable();
    }
}
