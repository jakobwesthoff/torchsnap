// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Coalescing Dispatcher
//
// Serializes and deduplicates settings change dispatch for a
// single gadget. The host enqueues `(key, value)` pairs as
// settings change events arrive; the dispatcher ensures:
//
// 1. Only one drain runs at a time. A `dispatch()` that finds
//    a drain running returns at once and leaves its changes to
//    that drain.
// 2. Rapid changes to the same key are coalesced: only the
//    latest value is dispatched (dedup via retain + push).
// 3. Changes to different keys preserve chronological order.
// 4. Changes that arrive while a callback is running are
//    picked up in the next loop iteration.
//
// The queue and the `draining` flag live under one mutex, and a
// drain clears `draining` only in the critical section that
// finds the queue empty; nothing after that point touches the
// flag. A change is therefore either in the queue when the drain
// looks, or enqueued after the drain stopped, in which case the
// enqueuing caller's own `dispatch()` starts a new drain. No
// change is left in the queue with no drain to take it.
//
// Threading model:
//
// - Both `enqueue()` and `dispatch()` run on the thread of the
//   caller: the `settings-changed` listener (a tokio worker) or
//   a Retry (a `spawn_blocking` thread). Whichever caller drains
//   runs every queued change on its own thread.
// - The queue lock is never held while a callback runs, so a
//   callback may enqueue.
// =========================================================

use std::sync::Mutex;

use serde_json::Value;

pub struct CoalescingDispatcher<K> {
    queue: Mutex<Queue<K>>,

    #[cfg(test)]
    drained: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

struct Queue<K> {
    /// Queued `(key, value)` pairs awaiting dispatch. When a key
    /// is enqueued that already exists, the old entry is removed
    /// and the new one is appended to the back, preserving
    /// chronological order while deduplicating same-key changes.
    items: Vec<(K, Value)>,

    /// Whether a `dispatch()` is draining the queue.
    draining: bool,
}

impl<K: PartialEq> Default for CoalescingDispatcher<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: PartialEq> CoalescingDispatcher<K> {
    pub fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                items: Vec::new(),
                draining: false,
            }),
            #[cfg(test)]
            drained: Mutex::new(None),
        }
    }

    /// The queue lock is held only for bookkeeping, never while a
    /// callback runs, so a panicking callback cannot poison it.
    fn lock_queue(&self) -> std::sync::MutexGuard<'_, Queue<K>> {
        self.queue
            .lock()
            .expect("queue lock is not held while callbacks run")
    }

    /// Run `hook` once, on the draining thread, right after the drain
    /// loop released the queue in the iteration that found it empty.
    /// Tests use it to enqueue at the moment a drain ends.
    #[cfg(test)]
    fn on_drained(&self, hook: impl FnOnce() + Send + 'static) {
        *self.drained.lock().expect("hook not poisoned") = Some(Box::new(hook));
    }

    #[cfg(test)]
    fn run_drained_hook(&self) {
        let hook = self.drained.lock().expect("hook not poisoned").take();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// Add a settings change to the pending queue. If an entry
    /// for the same key already exists, it is replaced and moved
    /// to the back of the queue (reflecting chronological order).
    ///
    /// This method is cheap and does not wait for a running
    /// callback; it only briefly locks the queue.
    pub fn enqueue(&self, key: K, value: Value) {
        let mut queue = self.lock_queue();
        queue.items.retain(|(k, _)| k != &key);
        queue.items.push((key, value));
    }

    /// The value queued under `key`, or `None` when nothing is queued for
    /// it. A change a drain already took out of the queue is not pending.
    pub fn pending(&self, key: &K) -> Option<Value> {
        self.lock_queue()
            .items
            .iter()
            .find(|(queued, _)| queued == key)
            .map(|(_, value)| value.clone())
    }

    /// Process all pending changes by calling `callback` for each
    /// `(key, value)` pair. If another `dispatch()` call is already
    /// draining, this returns immediately and that drain processes
    /// the queued changes with its own callback. Every caller of one
    /// dispatcher must therefore pass a callback that handles every
    /// key the queue can hold.
    ///
    /// The dispatch loop drains the queue, processes each entry,
    /// then checks again for items that arrived during processing.
    /// This repeats until the queue is empty.
    ///
    /// A panicking callback is not caught here: `draining` stays set
    /// and every later dispatch returns at once. A callback that runs
    /// foreign code catches its own panics, as `GadgetSlot::submit`
    /// does.
    pub fn dispatch(&self, callback: impl Fn(&K, &Value)) {
        {
            let mut queue = self.lock_queue();
            if queue.draining {
                return;
            }
            queue.draining = true;
        }

        loop {
            let batch = {
                let mut queue = self.lock_queue();
                if queue.items.is_empty() {
                    // Stopping is decided under the same lock that
                    // `enqueue()` takes, so no change can slip in
                    // between the empty check and the flag.
                    queue.draining = false;
                    None
                } else {
                    Some(std::mem::take(&mut queue.items))
                }
            };

            let Some(batch) = batch else {
                #[cfg(test)]
                self.run_drained_hook();
                return;
            };

            for (key, value) in &batch {
                callback(key, value);
            }
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "coalescing_dispatcher_tests.rs"]
mod tests;
