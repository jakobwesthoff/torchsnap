// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use futures::channel::mpsc;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;

/// A model that keeps what its pump applied.
struct Collector {
    items: Vec<i32>,
    _pump: Task<()>,
}

fn collector(cx: &mut TestAppContext) -> (Entity<Collector>, mpsc::UnboundedSender<i32>) {
    let (tx, rx) = mpsc::unbounded::<i32>();
    let entity = cx.update(|cx| {
        cx.new(|cx: &mut Context<Collector>| {
            let weak = cx.weak_entity();
            let task = pump(rx, weak, cx, |model: &mut Collector, item, _| {
                model.items.push(item);
            });
            Collector {
                items: Vec::new(),
                _pump: task,
            }
        })
    });
    (entity, tx)
}

#[gpui::test]
fn pump_applies_each_item_in_order(cx: &mut TestAppContext) {
    let (model, tx) = collector(cx);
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
    let (model, tx) = collector(cx);
    cx.run_until_parked();
    assert!(!tx.is_closed());
    drop(model);
    // GPUI releases a dropped entity when it next flushes its effects.
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(tx.is_closed(), "the receiver went with the model");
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
