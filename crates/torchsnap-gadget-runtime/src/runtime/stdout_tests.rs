// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A gadget's prints through a built fixture
//
// `stdout-gadget` prints in `enable` and floods stdout on the `flood`
// action. These tests read the records the prints become in the console.
// =========================================================

use crate::runtime::wiring::InstanceWiring;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::console::{Collector, Level, Origin};
use torchsnap_gadget_manifest::test_support::gid;

use super::WasmRuntime;
use super::instance::WasmGadgetInstance;
use super::lane::{Event, Queued};
use super::state::GadgetState;

const STDOUT: &[u8] = include_bytes!("../../tests/fixtures/stdout-gadget/stdout_gadget.wasm");

fn instance() -> (WasmGadgetInstance, Collector) {
    let runtime = WasmRuntime::new(crate::runtime::Compiler::InProcess)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(STDOUT);
    let (context, collector) = collecting_console();
    let caps = GadgetState::default_for_test().caps().clone();
    let instance = runtime
        .instantiate(
            &gid("fixture"),
            &component,
            &context,
            InstanceWiring::quiet(caps),
        )
        .expect("instantiate the fixture");
    (instance, collector)
}

fn texts(collector: &Collector, level: Level) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level == level && record.target == "gadget.log")
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn a_print_in_enable_is_a_debug_record_and_an_eprint_a_warn_record_of_the_gadget() {
    let (instance, collector) = instance();

    instance.enable().expect("the fixture enables");

    let held = collector.records();
    let out = held
        .iter()
        .find(|record| record.message == "hello from stdout")
        .expect("the stdout line is a record");
    assert_eq!(
        (out.level, out.origin, out.gadget.as_deref()),
        (Level::Debug, Origin::Guest, Some("fixture"))
    );
    assert!(out.op.is_some(), "the record belongs to the enable call");
    let err = held
        .iter()
        .find(|record| record.message == "hello from stderr")
        .expect("the stderr line is a record");
    assert_eq!(
        (err.level, err.origin, err.gadget.as_deref()),
        (Level::Warn, Origin::Guest, Some("fixture"))
    );
    assert_eq!(err.op, out.op);
}

#[test]
fn blank_lines_are_skipped_a_carriage_return_is_cut_and_a_flushed_tail_ends_with_the_call() {
    let (instance, collector) = instance();

    instance.enable().expect("the fixture enables");

    assert_eq!(
        texts(&collector, Level::Debug),
        ["hello from stdout", "windows line", "tail without newline"]
    );
}

#[test]
fn a_flood_is_cut_to_the_per_call_caps_and_the_cut_is_noted_once() {
    let (instance, collector) = instance();
    instance.enable().expect("the fixture enables");
    let before = texts(&collector, Level::Debug).len();

    instance
        .update(&[Queued {
            event: Event::Action("flood".into()),
            stamp: None,
        }])
        .expect("the call does not trap")
        .expect("the gadget answers");

    let debug = texts(&collector, Level::Debug);
    let kept = debug.len() - before;
    assert!(
        (1..=256).contains(&kept),
        "kept {kept} lines of ten thousand"
    );
    assert!(debug[before].starts_with("flood line 0"));
    let notes: Vec<_> = texts(&collector, Level::Warn)
        .into_iter()
        .filter(|text| text.contains("dropped"))
        .collect();
    assert_eq!(notes.len(), 1, "one note for the call: {notes:?}");
}
