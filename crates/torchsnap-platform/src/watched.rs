// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Values a desktop service delivers when it is ready, such as a setting
//! read through the desktop portal.
//!
//! No start waits for a desktop service: the portal may still be starting
//! (7.5 s after login in the GNOME test VM) or not be there at all. A
//! value starts at its default in [`Delivery::Pending`]; a background
//! thread asks the service, sets its answer and then follows the
//! service's changes. A service that is not there leaves the default in
//! [`Delivery::Unavailable`].

use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// Where a value from a desktop service stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// No answer yet; the value is its default.
    Pending,
    /// The service answered; the value is its answer and follows changes.
    Ready,
    /// The service is not there; the value stays its default.
    Unavailable,
}

/// A value a desktop service delivers when it is ready: a default until
/// then, and every later change. Cloning gives another handle on the same
/// value.
pub struct Watched<T> {
    shared: Arc<Shared<T>>,
}

/// The handle that changes a [`Watched`] value, held by whoever talks to
/// the service.
pub struct WatchedSetter<T> {
    shared: Arc<Shared<T>>,
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

struct Shared<T> {
    state: RwLock<(T, Delivery)>,
    on_change: Mutex<Option<OnChange>>,
}

impl<T> Clone for Watched<T> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Watched<T> {
    /// A value that starts at `default` in [`Delivery::Pending`], and the
    /// handle that changes it.
    pub fn new(default: T) -> (Self, WatchedSetter<T>) {
        let shared = Arc::new(Shared {
            state: RwLock::new((default, Delivery::Pending)),
            on_change: Mutex::new(None),
        });
        (
            Self {
                shared: Arc::clone(&shared),
            },
            WatchedSetter { shared },
        )
    }

    /// The value now.
    pub fn get(&self) -> T {
        self.shared.read().0.clone()
    }

    pub fn delivery(&self) -> Delivery {
        self.shared.read().1
    }

    /// Calls `on_change` after each change of the value or the delivery,
    /// from the thread that made it. The callback carries no value: the
    /// receiver reads [`Watched::get`] when it runs. Replaces the callback
    /// an earlier call registered. Like a sink, the callback must be cheap
    /// and must not block.
    pub fn watch(&self, on_change: OnChange) {
        *self
            .shared
            .on_change
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(on_change);
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> WatchedSetter<T> {
    /// The service's answer, or a change it reported.
    pub fn deliver(&self, value: T) {
        self.shared.set(|state| {
            let changed = state.0 != value || state.1 != Delivery::Ready;
            *state = (value, Delivery::Ready);
            changed
        });
    }

    /// The service is not there; the value keeps what it has.
    pub fn unavailable(&self) {
        self.shared.set(|state| {
            let changed = state.1 != Delivery::Unavailable;
            state.1 = Delivery::Unavailable;
            changed
        });
    }
}

impl<T> Shared<T> {
    /// The state. A writer that panicked left a whole value behind, since
    /// every write replaces whole fields.
    fn read(&self) -> std::sync::RwLockReadGuard<'_, (T, Delivery)> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the state with `change`, which says whether anything
    /// changed, and then calls the callback outside the lock, so the
    /// callback may read the value.
    fn set(&self, change: impl FnOnce(&mut (T, Delivery)) -> bool) {
        let changed = change(&mut self.state.write().unwrap_or_else(PoisonError::into_inner));
        if !changed {
            return;
        }
        let on_change = self
            .on_change
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(on_change) = on_change {
            on_change();
        }
    }
}

#[cfg(test)]
#[path = "watched_tests.rs"]
mod tests;
