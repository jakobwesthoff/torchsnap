// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Assets host import
//
// Per-gadget asset reads, validated by the same
// `validate_gadget_path` guard that governs every other
// gadget-file read on the host side. No permission section
// in the manifest — the guarantee is spatial: paths are
// confined to the gadget root.
// =========================================================

use crate::wasm::bindings;
use crate::wasm::source;

use super::super::GadgetState;

pub(crate) fn into_assets_io_error(
    e: anyhow::Error,
) -> bindings::torchsnap::gadget::assets::AssetsError {
    bindings::torchsnap::gadget::assets::AssetsError::IoError(format!("{e:#}"))
}

const TARGET: &str = "gadget.cap.assets";

impl GadgetState {
    /// The error the gadget gets for a failed asset call, after the host
    /// recorded it with its whole chain.
    fn io_failure(
        &self,
        call: &str,
        error: anyhow::Error,
    ) -> bindings::torchsnap::gadget::assets::AssetsError {
        self.log_cap_error(TARGET, call, &format_args!("{error:#}"));
        into_assets_io_error(error)
    }

    fn invalid_path(
        &self,
        call: &str,
        error: anyhow::Error,
    ) -> bindings::torchsnap::gadget::assets::AssetsError {
        self.log_cap_error(TARGET, call, &format_args!("{error:#}"));
        bindings::torchsnap::gadget::assets::AssetsError::InvalidPath(format!("{error:#}"))
    }

    fn no_source(&self, call: &str) -> bindings::torchsnap::gadget::assets::AssetsError {
        self.log_cap_error(TARGET, call, &NO_SOURCE);
        bindings::torchsnap::gadget::assets::AssetsError::IoError(NO_SOURCE.into())
    }
}

/// What the gadget and the record say when no source is attached.
const NO_SOURCE: &str = "gadget source not set";

impl bindings::torchsnap::gadget::assets::Host for GadgetState {
    fn read(
        &mut self,
        path: String,
    ) -> Result<Vec<u8>, bindings::torchsnap::gadget::assets::AssetsError> {
        use bindings::torchsnap::gadget::assets::AssetsError;

        if let Err(e) = source::validate_gadget_path(&path) {
            return Err(self.invalid_path("read", e));
        }

        let Some(gadget_source) = self.gadget_source.as_ref() else {
            return Err(self.no_source("read"));
        };

        match gadget_source.file_exists(&path) {
            Ok(true) => {}
            Ok(false) => {
                self.log_cap_error(TARGET, "read", &"not found");
                return Err(AssetsError::NotFound);
            }
            Err(e) => return Err(self.io_failure("read", e)),
        }

        gadget_source
            .read_file(&path)
            .map_err(|e| self.io_failure("read", e))
    }

    fn exists(
        &mut self,
        path: String,
    ) -> Result<bool, bindings::torchsnap::gadget::assets::AssetsError> {
        if let Err(e) = source::validate_gadget_path(&path) {
            return Err(self.invalid_path("exists", e));
        }

        let Some(gadget_source) = self.gadget_source.as_ref() else {
            return Err(self.no_source("exists"));
        };

        gadget_source
            .file_exists(&path)
            .map_err(|e| self.io_failure("exists", e))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use bindings::torchsnap::gadget::assets::{AssetsError as Wit, Host};

    use super::super::test_support::{OP, failures, state_with_console};
    use super::*;
    use crate::console::Collector;
    use crate::wasm::manifest::Manifest;
    use crate::wasm::source::{DirectorySource, GadgetSource};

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

    fn state_with_source(
        collector: &Collector,
        source: impl GadgetSource + 'static,
    ) -> GadgetState {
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
        assert_eq!(the_record(&collector), format!("read failed: {why}"));
    }

    #[test]
    fn a_state_without_a_source_answers_io_error_as_before_and_records_it() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        let error = state.read("a.txt".into()).expect_err("no source");

        assert!(
            matches!(&error, Wit::IoError(why) if why == "gadget source not set"),
            "{error:?}"
        );
        assert_eq!(the_record(&collector), "read failed: gadget source not set");
    }

    #[test]
    fn a_missing_asset_is_not_found_as_before_and_recorded() {
        let collector = Collector::new(true);
        let mut state = state_with_source(&collector, fixture());

        let error = state.read("missing.bin".into()).expect_err("no such asset");

        assert!(matches!(error, Wit::NotFound), "{error:?}");
        assert_eq!(the_record(&collector), "read failed: not found");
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
            matches!(&error, Wit::IoError(why) if why == "the index is gone"),
            "{error:?}"
        );
        assert_eq!(the_record(&collector), "read failed: the index is gone");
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
            matches!(&error, Wit::IoError(why) if why == "the disk is gone"),
            "{error:?}"
        );
        assert_eq!(the_record(&collector), "read failed: the disk is gone");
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
        assert_eq!(records[0].message, "exists failed: the index is gone");
        assert!(
            records[1].message.starts_with("exists failed: "),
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
            matches!(&error, Wit::IoError(why) if why == "gadget source not set"),
            "{error:?}"
        );
        assert_eq!(
            the_record(&collector),
            "exists failed: gadget source not set"
        );
    }
}
