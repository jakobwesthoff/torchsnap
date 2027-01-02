// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;
use std::sync::Arc;

use bindings::torchsnap::host::assets::{AssetsError as Wit, Host};

use super::super::test_support::{OP, failures, state_with_console};
use super::*;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_services::gadget_source::source::{DirectorySource, GadgetSource};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

/// The minimal fixture with a disk that fails the calls it is told to.
struct Failing {
    inner: DirectorySource,
    exists_fails: bool,
}

impl GadgetSource for Failing {
    fn manifest(&self) -> &Manifest {
        self.inner.manifest()
    }

    fn read_file(&self, _path: &str) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("the disk is gone")
    }

    fn file_exists(&self, _path: &str) -> anyhow::Result<bool> {
        if self.exists_fails {
            anyhow::bail!("the index is gone");
        }
        Ok(true)
    }

    fn root_path(&self) -> &Path {
        self.inner.root_path()
    }
}

fn fixture() -> DirectorySource {
    DirectorySource::open(Path::new(FIXTURES).join("minimal-gadget")).expect("open fixture")
}

fn state_with_source(collector: &Collector, source: impl GadgetSource + 'static) -> GadgetState {
    let mut state = state_with_console(collector);
    state.gadget_source = Some(Arc::new(source));
    state
}

fn the_record(collector: &Collector) -> String {
    let records = failures(collector, "gadget.cap.assets");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
    records[0].message.clone()
}

#[test]
fn a_path_that_leaves_the_gadget_is_refused_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_source(&collector, fixture());

    let error = state.read("../x".into()).expect_err("the path escapes");

    let Wit::InvalidPath(why) = error else {
        panic!("expected InvalidPath, got {error:?}");
    };
    assert_eq!(
        the_record(&collector),
        format!("Could not complete assets read: {why}")
    );
}

#[test]
fn a_state_without_a_source_answers_io_error_as_before_and_records_it() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state.read("a.txt".into()).expect_err("no source");

    assert!(
        matches!(&error, Wit::Other(why) if why == "gadget source not set"),
        "{error:?}"
    );
    assert_eq!(
        the_record(&collector),
        "Could not complete assets read: gadget source not set"
    );
}

#[test]
fn a_missing_asset_is_not_found_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_source(&collector, fixture());

    let error = state.read("missing.bin".into()).expect_err("no such asset");

    assert!(matches!(error, Wit::NotFound), "{error:?}");
    assert_eq!(
        the_record(&collector),
        "Could not complete assets read: not found"
    );
}

#[test]
fn a_failing_existence_check_keeps_its_chain_in_the_record() {
    let collector = Collector::new(true);
    let source = Failing {
        inner: fixture(),
        exists_fails: true,
    };
    let mut state = state_with_source(&collector, source);

    let error = state.read("a.bin".into()).expect_err("the check fails");

    assert!(
        matches!(&error, Wit::Io(why) if why == "the index is gone"),
        "{error:?}"
    );
    assert_eq!(
        the_record(&collector),
        "Could not complete assets read: the index is gone"
    );
}

#[test]
fn a_failing_read_is_recorded_under_the_read_call() {
    let collector = Collector::new(true);
    let source = Failing {
        inner: fixture(),
        exists_fails: false,
    };
    let mut state = state_with_source(&collector, source);

    let error = state.read("a.bin".into()).expect_err("the read fails");

    assert!(
        matches!(&error, Wit::Io(why) if why == "the disk is gone"),
        "{error:?}"
    );
    assert_eq!(
        the_record(&collector),
        "Could not complete assets read: the disk is gone"
    );
}

#[test]
fn an_exists_call_records_a_failing_check_and_a_refused_path() {
    let collector = Collector::new(true);
    let source = Failing {
        inner: fixture(),
        exists_fails: true,
    };
    let mut state = state_with_source(&collector, source);

    state.exists("a.bin".into()).expect_err("the check fails");
    state.exists("../x".into()).expect_err("the path escapes");

    let records = failures(&collector, "gadget.cap.assets");
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].message,
        "Could not complete assets exists: the index is gone"
    );
    assert!(
        records[1]
            .message
            .starts_with("Could not complete assets exists: "),
        "{}",
        records[1].message
    );
}

#[test]
fn a_read_that_works_leaves_no_failure_record() {
    let collector = Collector::new(true);
    let mut state = state_with_source(&collector, fixture());

    state
        .read("manifest.toml".into())
        .expect("the manifest is an asset");

    assert!(failures(&collector, "gadget.cap.assets").is_empty());
}

#[test]
fn an_exists_call_without_a_source_answers_io_error_and_records_it() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state.exists("a.txt".into()).expect_err("no source");

    assert!(
        matches!(&error, Wit::Other(why) if why == "gadget source not set"),
        "{error:?}"
    );
    assert_eq!(
        the_record(&collector),
        "Could not complete assets exists: gadget source not set"
    );
}
