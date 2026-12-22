// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The marks of a change on Linux: the own-write marker and KDE's
//! password hint, which KeePassXC sets. `transient`, `auto_generated`
//! and `source_app` have no Linux convention and stay unset.

use crate::linux::limits::ReadFailure;
use crate::marks::OWN_WRITE_TYPE;

pub(crate) const PASSWORD_HINT_TYPE: &str = "x-kde-passwordManagerHint";

/// The hint value that conceals: `secret`, as KeePassXC writes it.
pub(crate) const SECRET_HINT: &[u8] = b"secret";

pub(crate) fn offers_own_write_marker(offered: &[&str]) -> bool {
    offered.contains(&OWN_WRITE_TYPE)
}

pub(crate) fn offers_password_hint(offered: &[&str]) -> bool {
    offered.contains(&PASSWORD_HINT_TYPE)
}

pub(crate) fn hint_is_secret(value: &[u8]) -> bool {
    value == SECRET_HINT
}

/// The hint's read result as a mark. `secret` conceals, any other value
/// does not. A hint that is offered but cannot be read conceals too, so a
/// password is never recorded because its hint read failed. An empty
/// answer counts as unreadable: it is how a data-control source, or an X11
/// owner that writes nothing, fails to serve a type.
pub(crate) fn hint_conceals(read: &Result<Vec<u8>, ReadFailure>) -> bool {
    match read {
        Ok(value) if value.is_empty() => {
            log::warn!(
                "read the password hint: it came back empty; the change counts as concealed"
            );
            true
        }
        Ok(value) => hint_is_secret(value),
        Err(failure) => {
            log::warn!("read the password hint: {failure}; the change counts as concealed");
            true
        }
    }
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
