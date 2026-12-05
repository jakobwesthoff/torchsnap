// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drive a gadget the way the host does, against the fakes.
//!
//! The drivers call the same typed core the host's calls reach, so the
//! gadget's value is held, gated and answered the way it is in the
//! component. What the host would do with the answer afterwards is
//! checked here, because no host runs in a test: a test fails when the
//! gadget asks for an effect that the host drops at that entry point, and
//! when a message of the gadget does not survive the JSON the host carries
//! it in.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::{Serialize, de::DeserializeOwned};
use torchsnap_gadget_ui::{Cmd, SearchResponse};

use super::{Fakes, manifest};
use crate::runtime::{self, Dropped, Entry};
use crate::{CatalogEntry, Gadget, GadgetEvent, StatsReply, data};

/// A started gadget. The value itself stays in the SDK's cell, as it
/// does in the host; this is the handle a test passes to the drivers.
pub struct TestGadget<G: Gadget> {
    gadget: PhantomData<fn() -> G>,
}

// =========================================================
// Starting
// =========================================================

/// Start `G` on fresh fakes, seeded from the `manifest.toml` of the crate
/// under test (`CARGO_MANIFEST_DIR`, which cargo sets while it runs the
/// tests). A gadget that is held on this thread is stopped first.
pub fn start<G: Gadget>() -> Result<TestGadget<G>, String> {
    start_with::<G>(|_| {})
}

/// [`start`], with `setup` run on the fresh fakes before the gadget
/// starts. It sees the manifest's settings already, so it can override
/// them.
pub fn start_with<G: Gadget>(setup: impl FnOnce(&Fakes)) -> Result<TestGadget<G>, String> {
    start_from_with::<G>(&crate_dir()?, setup)
}

/// [`start`] with the manifest of `manifest_dir`.
pub fn start_from<G: Gadget>(manifest_dir: &Path) -> Result<TestGadget<G>, String> {
    start_from_with::<G>(manifest_dir, |_| {})
}

pub fn start_from_with<G: Gadget>(
    manifest_dir: &Path,
    setup: impl FnOnce(&Fakes),
) -> Result<TestGadget<G>, String> {
    runtime::stop();
    let fakes = super::fakes();
    fakes.load_manifest(manifest_dir)?;
    check_prefixes::<G>(manifest_dir)?;
    setup(&fakes);
    let dropped = runtime::start::<G>()?;
    fail_on_drops(&dropped);
    Ok(TestGadget {
        gadget: PhantomData,
    })
}

/// Stop the gadget and start a new value of it on the same fakes, as the
/// host does when the user switches the gadget off and on.
pub fn restart<G: Gadget>(_gadget: &mut TestGadget<G>) -> Result<(), String> {
    runtime::stop();
    let dropped = runtime::start::<G>()?;
    fail_on_drops(&dropped);
    Ok(())
}

fn crate_dir() -> Result<PathBuf, String> {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            "CARGO_MANIFEST_DIR is not set; start the gadget with `start_from`".to_owned()
        })
}

/// The prefixes a gadget declares in code are the ones its manifest
/// declares. A directory without a manifest has nothing to compare.
fn check_prefixes<G: Gadget>(manifest_dir: &Path) -> Result<(), String> {
    let Some(manifest) = manifest::read(manifest_dir)? else {
        return Ok(());
    };
    let declared = manifest.prefixes();
    if declared == G::PREFIXES {
        return Ok(());
    }
    Err(format!(
        "the gadget's PREFIXES {:?} differ from the manifest's prefixes {declared:?}",
        G::PREFIXES
    ))
}

// =========================================================
// Calling
// =========================================================

/// `Gadget::search` for a query without a prefix.
pub fn search<G: Gadget>(
    gadget: &TestGadget<G>,
    query: &str,
) -> (SearchResponse<G::Msg>, Cmd<G::Msg>) {
    search_for::<G>(gadget, None, query)
}

/// `Gadget::search` for a query behind `prefix`.
pub fn search_with_prefix<G: Gadget>(
    gadget: &TestGadget<G>,
    prefix: &str,
    query: &str,
) -> (SearchResponse<G::Msg>, Cmd<G::Msg>) {
    search_for::<G>(gadget, Some(prefix), query)
}

fn search_for<G: Gadget>(
    _gadget: &TestGadget<G>,
    prefix: Option<&str>,
    query: &str,
) -> (SearchResponse<G::Msg>, Cmd<G::Msg>) {
    let done = runtime::search::<G>(query, prefix)
        .unwrap_or_else(|why| panic!("the search did not reach the gadget: {why}"));
    fail_on_drops(&done.dropped);
    for row in done.value.rows() {
        for (slot, action) in row.item.actions().iter() {
            assert_survives(&action.command, || {
                format!("the {slot:?} action of the row `{}`", row.item.key())
            });
        }
    }
    (done.value, Cmd::none())
}

/// Deliver `event` and return what the host would act on.
pub fn update<G: Gadget>(_gadget: &mut TestGadget<G>, event: GadgetEvent<G::Msg>) -> Cmd<G::Msg> {
    let entry = match &event {
        GadgetEvent::Msg(message) => {
            assert_survives(message, || "the message of the action".to_owned());
            Entry::Result
        }
        GadgetEvent::Shortcut(_) => Entry::Shortcut,
        GadgetEvent::Setting { .. } => Entry::Setting,
        GadgetEvent::Scheduled(_) => Entry::Scheduled,
        GadgetEvent::SettingsAction(_) => panic!(
            "SettingsAction is delivered from the step that wires settings actions; until \
             then a settings message reaches the gadget through `testing::message`"
        ),
    };
    let done = runtime::dispatch::<G>(entry, event)
        .unwrap_or_else(|why| panic!("the event did not reach the gadget: {why}"));
    fail_on_drops(&done.dropped);
    if entry == Entry::Result {
        fail_on_a_message_beside_effects(done.value.effects());
    }
    for effect in done.value.effects() {
        assert!(
            runtime::honoured(entry, effect),
            "the host drops the {} effect of a {}",
            effect.name(),
            entry.name()
        );
    }
    done.value
}

pub fn stats<G: Gadget>(_gadget: &TestGadget<G>, item: &str) -> Result<StatsReply, String> {
    runtime::stats::<G>(item)
}

/// Look at, or change, the gadget's value.
pub fn with_gadget<G: Gadget, R>(_gadget: &mut TestGadget<G>, f: impl FnOnce(&mut G) -> R) -> R {
    runtime::with_gadget::<G, R>(f)
        .unwrap_or_else(|why| panic!("the gadget could not be reached: {why}"))
}

/// The catalog entries the gadget gives the host to match on its own.
#[doc(hidden)]
pub fn catalog<G: Gadget>(_gadget: &TestGadget<G>) -> Vec<CatalogEntry<G::Msg>> {
    let entries = runtime::catalog::<G>()
        .unwrap_or_else(|why| panic!("the catalog call did not reach the gadget: {why}"));
    for entry in &entries {
        for (slot, action) in entry.actions.iter() {
            assert_survives(&action.command, || {
                format!("the {slot:?} action of the catalog entry `{}`", entry.id)
            });
        }
    }
    entries
}

/// A message of the host's `messaging` export, for the gadgets that
/// still answer settings messages through it.
#[doc(hidden)]
pub fn message<G: Gadget>(
    _gadget: &mut TestGadget<G>,
    method: &str,
    payload: &str,
) -> Result<String, String> {
    runtime::message::<G>(method, payload)
}

// =========================================================
// What the host would object to
// =========================================================

fn fail_on_drops(dropped: &[Dropped]) {
    if let Some(Dropped { effect, entry }) = dropped.first() {
        panic!(
            "the gadget asked for the `{effect}` effect at the {} entry point, which has no \
             meaning there",
            entry.name()
        );
    }
}

/// The host shows the `show_message` of a result action as the action's
/// failure, and a failed action carries no other effect. A message next
/// to another effect loses that effect on the host, so the test fails
/// instead of passing on an effect the user never gets.
fn fail_on_a_message_beside_effects(effects: &[torchsnap_gadget_ui::Effect]) {
    use torchsnap_gadget_ui::Effect;
    let has_message = effects
        .iter()
        .any(|effect| matches!(effect, Effect::ShowMessage(_)));
    if !has_message {
        return;
    }
    let others: Vec<&str> = effects
        .iter()
        .filter(|effect| !matches!(effect, Effect::ShowMessage(_)))
        .map(Effect::name)
        .collect();
    assert!(
        others.is_empty(),
        "the action returned a show_message next to the {} effect: the host shows the message \
         as the action's failure and drops every other effect, so return the message alone",
        others.join(", ")
    );
}

/// The host carries a message as JSON from a row to the action that runs
/// it. One that does not encode, or does not decode again, fails there
/// and not in the test, so the driver checks it here.
fn assert_survives<M: Serialize + DeserializeOwned>(message: &M, what: impl FnOnce() -> String) {
    let survives = data::encode(message).and_then(|text| {
        let back: M = data::decode(&text)?;
        if data::encode(&back)? == text {
            Ok(())
        } else {
            Err("it decodes to another value".to_owned())
        }
    });
    if let Err(error) = survives {
        panic!("{} does not survive its JSON: {error}", what());
    }
}
