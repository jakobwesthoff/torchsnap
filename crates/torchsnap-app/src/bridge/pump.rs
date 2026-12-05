// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Feeding a core stream into a model on the foreground.
//!
//! The model stores the returned `Task`. Dropping the model drops the
//! task, which drops the stream and with it the receiver, so core sees
//! the subscriber go away.

use futures::{FutureExt as _, Stream, StreamExt as _};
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

/// Like [`pump`], but hands over every item that is ready at once as one
/// batch, so a burst (log records, a reload of all settings) costs one
/// update and one notify instead of one per item.
pub fn pump_batched<M: 'static, T: 'static>(
    rx: impl Stream<Item = T> + 'static,
    model: WeakEntity<M>,
    cx: &mut App,
    mut apply: impl FnMut(&mut M, Vec<T>, &mut Context<M>) + 'static,
) -> Task<()> {
    cx.spawn(async move |cx| {
        let mut rx = std::pin::pin!(rx);
        while let Some(first) = rx.next().await {
            let mut batch = vec![first];
            let mut ended = false;
            loop {
                match rx.next().now_or_never() {
                    Some(Some(item)) => batch.push(item),
                    Some(None) => {
                        ended = true;
                        break;
                    }
                    None => break,
                }
            }
            let gone = model
                .update(cx, |model, cx| apply(model, batch, cx))
                .is_err();
            if gone || ended {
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
mod tests {
    use futures::channel::mpsc;
    use gpui::{AppContext as _, Entity, TestAppContext};

    use super::*;

    /// A model that keeps what its pump applied.
    struct Collector {
        items: Vec<i32>,
        batches: Vec<Vec<i32>>,
        _pump: Task<()>,
    }

    fn collector(
        cx: &mut TestAppContext,
        batched: bool,
    ) -> (Entity<Collector>, mpsc::UnboundedSender<i32>) {
        let (tx, rx) = mpsc::unbounded::<i32>();
        let entity = cx.update(|cx| {
            cx.new(|cx: &mut Context<Collector>| {
                let weak = cx.weak_entity();
                let task = if batched {
                    pump_batched(rx, weak, cx, |model: &mut Collector, batch, _| {
                        model.batches.push(batch);
                    })
                } else {
                    pump(rx, weak, cx, |model: &mut Collector, item, _| {
                        model.items.push(item);
                    })
                };
                Collector {
                    items: Vec::new(),
                    batches: Vec::new(),
                    _pump: task,
                }
            })
        });
        (entity, tx)
    }

    #[gpui::test]
    fn pump_applies_each_item_in_order(cx: &mut TestAppContext) {
        let (model, tx) = collector(cx, false);
        for item in [1, 2, 3] {
            tx.unbounded_send(item).expect("the pump listens");
        }
        cx.run_until_parked();
        assert_eq!(
            model.read_with(cx, |model, _| model.items.clone()),
            [1, 2, 3]
        );
    }

    #[gpui::test]
    fn pump_ends_when_the_model_drops(cx: &mut TestAppContext) {
        let (model, tx) = collector(cx, false);
        cx.run_until_parked();
        assert!(!tx.is_closed());
        drop(model);
        // GPUI releases a dropped entity when it next flushes its effects.
        cx.update(|_| {});
        cx.run_until_parked();
        assert!(tx.is_closed(), "the receiver went with the model");
    }

    #[gpui::test]
    fn pump_batched_hands_over_a_burst_as_one_batch(cx: &mut TestAppContext) {
        let (model, tx) = collector(cx, true);
        for item in [1, 2, 3] {
            tx.unbounded_send(item).expect("the pump listens");
        }
        cx.run_until_parked();
        tx.unbounded_send(4).expect("the pump listens");
        cx.run_until_parked();
        assert_eq!(
            model.read_with(cx, |model, _| model.batches.clone()),
            [vec![1, 2, 3], vec![4]]
        );
    }

    #[gpui::test]
    async fn a_broadcast_stream_reports_a_lag_and_goes_on(_cx: &mut TestAppContext) {
        let (tx, rx) = broadcast::channel::<u32>(2);
        for value in 0..5 {
            tx.send(value).expect("a receiver exists");
        }
        drop(tx);
        let items = broadcast_stream(rx).collect::<Vec<_>>().await;
        assert_eq!(
            items,
            [Broadcast::Lagged(3), Broadcast::Item(3), Broadcast::Item(4)]
        );
    }

    #[gpui::test]
    async fn a_watch_stream_starts_with_the_current_value(_cx: &mut TestAppContext) {
        let (tx, rx) = watch::channel(1u32);
        let mut stream = std::pin::pin!(watch_stream(rx));
        assert_eq!(stream.next().await, Some(1));
        tx.send(2).expect("a receiver exists");
        assert_eq!(stream.next().await, Some(2));
        drop(tx);
        assert_eq!(stream.next().await, None);
    }
}
