// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lifecycle of a gadget: start, stop, setting changes and
//! shortcut presses.
//!
//! The WIT export has no default methods, so a gadget that implemented
//! the generated [`LifecycleGuest`](crate::LifecycleGuest) itself would
//! have to answer `shortcut-pressed` even without a `[shortcuts]`
//! table. Implement [`Lifecycle`] instead and leave out what the gadget
//! does not use:
//!
//! ```ignore
//! impl Lifecycle for Calculator {
//!     fn enable() -> Result<(), String> { Ok(()) }
//!     fn disable() {}
//!     fn on_setting_changed(key: String, value: String) { /* ... */ }
//! }
//! ```

use crate::{LifecycleGuest, PostAction};

pub trait Lifecycle {
    /// Start the gadget. `Err` tells the host the start failed, and
    /// the host shows the text in Settings.
    fn enable() -> Result<(), String>;

    /// Stop the gadget.
    fn disable();

    /// A setting of this gadget changed. `key` is relative to the
    /// gadget's namespace and `value` is JSON, as in `settings::get`.
    fn on_setting_changed(key: String, value: String);

    /// A shortcut of the manifest's `[shortcuts]` table was pressed.
    /// The host carries out the returned [`PostAction`]. A gadget
    /// without shortcuts never receives this call, so the default
    /// answers with an error that names the id.
    fn shortcut_pressed(id: String) -> Result<PostAction, String> {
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

    fn on_setting_changed(key: String, value: String) {
        T::on_setting_changed(key, value);
    }

    fn shortcut_pressed(id: String) -> Result<PostAction, String> {
        T::shortcut_pressed(id)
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
        fn on_setting_changed(_key: String, _value: String) {}
    }

    struct OpensSettings;

    impl Lifecycle for OpensSettings {
        fn enable() -> Result<(), String> {
            Ok(())
        }
        fn disable() {}
        fn on_setting_changed(_key: String, _value: String) {}
        fn shortcut_pressed(id: String) -> Result<PostAction, String> {
            match id.as_str() {
                "open" => Ok(PostAction::OpenSettings),
                other => Err(format!("unknown shortcut {other}")),
            }
        }
    }

    #[test]
    fn a_gadget_without_shortcuts_answers_a_press_with_an_error_naming_the_id() {
        let error = <NoShortcuts as LifecycleGuest>::shortcut_pressed("open-history".into())
            .expect_err("the default refuses");
        assert_eq!(error, "gadget declares no shortcuts: open-history");
    }

    #[test]
    fn a_press_reaches_the_shortcut_handler_of_the_gadget() {
        assert!(matches!(
            <OpensSettings as LifecycleGuest>::shortcut_pressed("open".into()),
            Ok(PostAction::OpenSettings)
        ));
        assert_eq!(
            <OpensSettings as LifecycleGuest>::shortcut_pressed("other".into()),
            Err("unknown shortcut other".to_string())
        );
    }
}
