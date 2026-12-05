// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's SQL may use, shared by the host (`torchsnap-core`) and
//! the SQL fake of the gadget SDK's `testing` feature: the confinement of
//! every connection, the pragma and function allowlists of a gadget's
//! connection, the replacements of the functions it may not call, the
//! limits of its statements and the size bound of its database. Both sides
//! call these functions on their own connection, so a gadget's tests meet
//! the rules the host keeps.

pub mod confine;
pub mod limits;
pub mod overrides;
pub mod policy;
pub mod size;
