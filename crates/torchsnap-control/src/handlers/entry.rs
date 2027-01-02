// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `select` and `run`: act on one entry the launcher lists, named as
//! `snapshot` reports it.

use serde_json::Value;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};

use crate::handler::{ControlError, Handler};
use crate::host::{ControlHost, EntryTarget};

/// What the request names: a row by `source` and `id`, or the inline view
/// by `gadget_id` and `view`.
fn target(params: &Value) -> Result<EntryTarget, ControlError> {
    let text = |name: &str| params.get(name).and_then(Value::as_str);
    let gadget = |id: &str| {
        GadgetId::new(id).map_err(|error| ControlError::InvalidState {
            message: error.to_string(),
        })
    };
    match (text("source"), text("id"), text("gadget_id"), text("view")) {
        (Some(source), Some(id), None, None) => Ok(EntryTarget::Row(EntryRef::new(
            gadget(source)?,
            ItemId::new(id),
        ))),
        (None, None, Some(owner), Some(key)) => Ok(EntryTarget::Inline {
            owner: gadget(owner)?,
            key: key.to_owned(),
        }),
        _ => Err(ControlError::InvalidState {
            message: "name a row by 'source' and 'id', or the inline view by 'gadget_id' and \
                      'view', all of them strings"
                .to_string(),
        }),
    }
}

pub struct SelectHandler;

impl Handler for SelectHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let target = target(&params).map_err(|error| error.could_not("select the entry"))?;
        host.select(&target)?;
        Ok(serde_json::json!({ "ok": true }))
    }
}

pub struct RunHandler;

impl Handler for RunHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let named = target(&params).and_then(|target| {
            let slot = params.get("slot").and_then(Value::as_str).ok_or_else(|| {
                ControlError::InvalidState {
                    message: "the parameter 'slot' (string) is missing".to_string(),
                }
            })?;
            Ok((target, slot))
        });
        let (target, slot) = named.map_err(|error| error.could_not("run the entry"))?;
        let report = host.run(&target, slot)?;
        Ok(serde_json::to_value(report).expect("a run report serializes"))
    }
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
