// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The fixtures that answer through `gadget-events`
//
// The hand-written fixtures implement the interfaces of the shared world
// one by one. Their `update` runs the code of the interface that matches
// each case, so a case answers as the old call did. These tests drive
// `update` directly with the cases the host's lane sends.
// =========================================================

use crate::runtime::wiring::InstanceWiring;
use std::sync::Arc;
use torchsnap_gadget_manifest::test_support::gid;

use crate::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate;
use crate::bindings::torchsnap::gadget::ui_types::Effect;
use torchsnap_base::console::testing::quiet_console;

use super::WasmRuntime;
use super::instance::{WasmGadgetInstance, is_guest_call_failure};
use super::lane::{Event, Queued};
use super::state::GadgetState;

const MINIMAL: &[u8] = include_bytes!("../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");
const SHORTCUT: &[u8] = include_bytes!("../../tests/fixtures/shortcut-gadget/shortcut_gadget.wasm");
const TRAPPING_EXECUTE: &[u8] =
    include_bytes!("../../tests/fixtures/trapping-execute-gadget/trapping_execute_gadget.wasm");

fn enabled(wasm: &[u8]) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    let runtime = WasmRuntime::new(crate::runtime::Compiler::InProcess)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(wasm);
    let state = GadgetState::default_for_test();
    let instance = runtime
        .instantiate(
            &gid("fixture"),
            &component,
            &quiet_console(),
            InstanceWiring::quiet(state.caps().clone()),
        )
        .expect("instantiate the fixture");
    instance.enable().expect("the fixture enables");
    (runtime, instance)
}

fn event(event: Event) -> Queued {
    Queued { event, stamp: None }
}

fn effects_of(update: GadgetUpdate) -> Vec<Effect> {
    update.effects
}

#[test]
fn an_action_a_tick_and_a_setting_change_are_taken_in_one_update() {
    let (_runtime, instance) = enabled(MINIMAL);

    let update = instance
        .update(&[
            event(Event::Action("go".into())),
            event(Event::Tick("cleanup".into())),
            event(Event::Setting {
                key: "k".into(),
                value: "1".into(),
            }),
        ])
        .expect("the call does not trap")
        .expect("the gadget answers");

    assert!(effects_of(update).is_empty());
}

#[test]
fn a_shortcut_press_answers_its_effects_through_update() {
    let (_runtime, instance) = enabled(SHORTCUT);

    let update = instance
        .update(&[event(Event::Shortcut("open-history".into()))])
        .expect("the call does not trap")
        .expect("the gadget answers");

    let effects = effects_of(update);
    assert!(matches!(effects.as_slice(), [Effect::OpenSettings]));
}

#[test]
fn a_gadget_error_on_a_press_comes_back_as_the_gadgets_answer() {
    let (_runtime, instance) = enabled(SHORTCUT);

    let answer = instance
        .update(&[event(Event::Shortcut("refuse".into()))])
        .expect("the call does not trap");

    assert_eq!(answer.err(), Some("refused".to_owned()));
}

#[test]
fn a_trapping_action_fails_the_call() {
    let (_runtime, instance) = enabled(TRAPPING_EXECUTE);

    let error = instance
        .update(&[event(Event::Action("go".into()))])
        .expect_err("the guest traps");

    assert!(is_guest_call_failure(&error), "{error:#}");
}
