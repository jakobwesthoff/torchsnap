// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Image handling of the host: the pool that decodes and resizes images off
//! the callers' threads (`image_pool`), the cache of icons on disk and the
//! application icons of bundle identifiers (`icons`). `info` tells what a
//! picture's file says, and `transform` turns a picture into another one.

pub mod icons;
pub mod image_pool;
pub mod info;
mod source;
#[cfg(test)]
mod test_pictures;
pub mod transform;
pub mod transform_job;
