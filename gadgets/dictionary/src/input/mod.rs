// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The word list as text and as rows: where its bytes come from, how a
//! line is split and parsed, how a key is folded and which rows a line
//! yields.

pub mod file_source;
pub mod fold;
pub mod parser;
pub mod rows;
pub mod source;
