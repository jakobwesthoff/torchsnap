// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pool the app's models and windows run their blocking calls on.
//!
//! The `platform` step of the start installs core's pool. A model or a window
//! that builds its own helpers reads the pool from here, so a test installs
//! the pool it wants and nothing in the production path asks whether it runs
//! in a test.

use gpui::{App, Global};

use crate::bridge::call::BlockingPool;

pub struct AppPool(pub BlockingPool);

impl Global for AppPool {}

impl AppPool {
    /// Core's blocking pool, the pool of the running app.
    pub fn core() -> Self {
        Self(BlockingPool::Core)
    }

    /// The pool the app was started with. Panics before the platform start
    /// step installed it, when no window can exist yet.
    pub fn of(cx: &App) -> BlockingPool {
        cx.global::<Self>().0
    }
}

#[cfg(test)]
#[path = "app_pool_tests.rs"]
mod tests;
