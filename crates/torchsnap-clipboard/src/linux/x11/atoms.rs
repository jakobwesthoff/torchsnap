// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The atoms of one connection. Each X server has its own atom table, so
//! a reconnect interns them again; they are never kept across
//! connections.

use crate::linux::formats::{
    FILES_READ_TYPES, HTML_READ_TYPES, IMAGE_READ_TYPES, RTF_READ_TYPES, TEXT_READ_TYPES,
};
use crate::linux::marks::PASSWORD_HINT_TYPE;
use crate::marks::OWN_WRITE_TYPE;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::{Atom, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

// The atoms of the selection protocol. `TORCHSNAP_SELECTION` is the
// property each conversion asks the owner to write its answer to, and
// the property of the owner window whose change gives a claim its time.
x11rb::atom_manager! {
    pub(crate) ProtocolAtoms: ProtocolAtomsCookie {
        CLIPBOARD,
        CLIPBOARD_MANAGER,
        TARGETS,
        INCR,
        TIMESTAMP,
        MULTIPLE,
        SAVE_TARGETS,
        NULL,
        TORCHSNAP_SELECTION,
    }
}

/// The type names the crate reads and writes, the marks among them.
const TYPE_NAMES: &[&[&str]] = &[
    TEXT_READ_TYPES,
    HTML_READ_TYPES,
    RTF_READ_TYPES,
    FILES_READ_TYPES,
    IMAGE_READ_TYPES,
    &[OWN_WRITE_TYPE, PASSWORD_HINT_TYPE],
];

/// The interned atoms of [`TYPE_NAMES`]. An offered target that is not
/// among them is never named, so no `GetAtomName` is sent for it.
pub(crate) struct TypeAtoms {
    named: Vec<(Atom, &'static str)>,
}

impl TypeAtoms {
    pub(crate) fn intern(connection: &RustConnection) -> Result<Self, ReplyError> {
        let names = TYPE_NAMES.iter().flat_map(|row| row.iter().copied());
        let cookies = names
            .map(|name| Ok((connection.intern_atom(false, name.as_bytes())?, name)))
            .collect::<Result<Vec<_>, ReplyError>>()?;
        let named = cookies
            .into_iter()
            .map(|(cookie, name)| Ok((cookie.reply()?.atom, name)))
            .collect::<Result<_, ReplyError>>()?;
        Ok(TypeAtoms { named })
    }

    pub(crate) fn name_of(&self, atom: Atom) -> Option<&'static str> {
        self.named
            .iter()
            .find(|(known, _)| *known == atom)
            .map(|&(_, name)| name)
    }

    pub(crate) fn atom_of(&self, name: &str) -> Option<Atom> {
        self.named
            .iter()
            .find(|(_, known)| *known == name)
            .map(|&(atom, _)| atom)
    }
}
