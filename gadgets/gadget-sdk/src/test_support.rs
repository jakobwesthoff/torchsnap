// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers shared by the SDK's own tests.

use crate::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::exports::torchsnap::gadget::query as wit_query;

/// A host request as the tests of the SDK build it.
pub(crate) fn wire_request(query: &str, prefix: Option<&str>) -> wit_query::QueryRequest {
    wit_query::QueryRequest {
        query: query.to_owned(),
        matched_prefix: prefix.map(str::to_owned),
        props: Vec::new(),
    }
}

/// An update request as the tests of the SDK build it.
pub(crate) fn wire_update(events: Vec<wit_events::GadgetEvent>) -> wit_events::UpdateRequest {
    wit_events::UpdateRequest {
        events,
        props: Vec::new(),
    }
}

/// A stats request as the tests of the SDK build it.
pub(crate) fn wire_stats(item: impl Into<String>) -> wit_events::StatsRequest {
    wit_events::StatsRequest {
        item: item.into(),
        props: Vec::new(),
    }
}

/// `GadgetViews` without views, for the gadgets the SDK's own tests start
/// without a wiring.
macro_rules! without_views {
    ($($gadget:ty),* $(,)?) => {
        $(
            impl $crate::GadgetViews for $gadget {
                fn views() -> Vec<$crate::ViewInfo> {
                    Vec::new()
                }
            }
        )*
    };
}
pub(crate) use without_views;
