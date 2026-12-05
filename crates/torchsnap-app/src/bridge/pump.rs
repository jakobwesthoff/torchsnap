// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Feeding a core stream into a model on the foreground.
//!
//! The model stores the returned `Task`. Dropping the model drops the
//! task, which drops the stream and with it the receiver, so core sees
//! the subscriber go away.

use futures::{Stream, StreamExt as _};
use gpui::{App, Context, Task, WeakEntity};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::watch;

/// Feeds `rx` into `model` on the foreground until either side is gone.
pub fn pump<M: 'static, T: 'static>(
    rx: impl Stream<Item = T> + 'static,
    model: WeakEntity<M>,
    cx: &mut App,
    mut apply: impl FnMut(&mut M, T, &mut Context<M>) + 'static,
) -> Task<()> {
    cx.spawn(async move |cx| {
        let mut rx = std::pin::pin!(rx);
        while let Some(item) = rx.next().await {
            if model
                .update(cx, |model, cx| apply(model, item, cx))
                .is_err()
            {
                break;
            }
        }
    })
}

/// An item of a [`broadcast_stream`]: a value, or how many values the
/// receiver missed because it fell behind. A model resyncs from its port
/// on `Lagged` instead of trusting the values that follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Broadcast<T> {
    Item(T),
    Lagged(u64),
}

/// A tokio `broadcast` receiver as a stream for [`pump`]. Ends when every
/// sender is gone.
pub fn broadcast_stream<T: Clone + Send + 'static>(
    rx: broadcast::Receiver<T>,
) -> impl Stream<Item = Broadcast<T>> + Send + 'static {
    futures::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(value) => Some((Broadcast::Item(value), rx)),
            Err(RecvError::Lagged(missed)) => Some((Broadcast::Lagged(missed), rx)),
            Err(RecvError::Closed) => None,
        }
    })
}

/// A tokio `watch` receiver as a stream of its values, starting with the
/// current one. Values that change faster than the model reads them are
/// skipped; only the latest counts.
pub fn watch_stream<T: Clone + Send + Sync + 'static>(
    rx: watch::Receiver<T>,
) -> impl Stream<Item = T> + Send + 'static {
    let first = rx.borrow().clone();
    futures::stream::once(async move { first }).chain(futures::stream::unfold(
        rx,
        |mut rx| async move {
            rx.changed().await.ok()?;
            let value = rx.borrow_and_update().clone();
            Some((value, rx))
        },
    ))
}

#[cfg(test)]
#[path = "pump_tests.rs"]
mod tests;
