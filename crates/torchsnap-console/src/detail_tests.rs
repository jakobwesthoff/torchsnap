// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_text_detail_returns_its_text_and_is_not_lazy() {
    let detail = Detail::text_named("request", "GET /\nHost: x");
    assert_eq!(detail.name(), "request");
    assert_eq!(&*detail.text(), "GET /\nHost: x");
    assert!(!detail.is_lazy());
}

#[test]
fn a_stack_detail_is_named_stack_and_lazy_and_resolves_on_text() {
    let _serial = torchsnap_test_support::stack_serial();
    let detail = Detail::stack(Stack::capture_unbudgeted());
    assert_eq!(detail.name(), Detail::STACK);
    assert!(detail.is_lazy());
    assert!(
        detail
            .text()
            .contains("a_stack_detail_is_named_stack_and_lazy_and_resolves_on_text")
    );
}

#[test]
fn a_long_name_and_a_long_text_are_cut() {
    let detail =
        Detail::text_named("n".repeat(100), "t".repeat(MAX_DETAIL_TEXT_BYTES * 2)).capped();
    assert!(
        detail.name().len() <= MAX_DETAIL_NAME_BYTES,
        "{}",
        detail.name()
    );
    assert!(detail.text().len() <= MAX_DETAIL_TEXT_BYTES);
    assert!(detail.text().contains("bytes left out"));
}

#[test]
fn a_stack_is_not_cut_on_the_way_in() {
    let stack = Stack::capture_unbudgeted();
    let capped = Detail::stack(stack.clone()).capped();
    assert_eq!(capped.body(), &DetailBody::Stack(stack));
}

#[test]
fn the_bytes_a_detail_counts_are_its_name_and_text() {
    assert_eq!(Detail::text_named("abc", "12345").payload_bytes(), 8);
    assert_eq!(
        Detail::stack(Stack::capture_unbudgeted()).payload_bytes(),
        Detail::STACK.len() + STACK_ALLOWANCE
    );
}
