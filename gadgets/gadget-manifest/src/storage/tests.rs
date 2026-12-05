// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::storage::{DEFAULT_DATABASE_BYTES, MAX_DATABASE_BYTES};

use crate::test_helpers::minimal;
use crate::{Manifest, ManifestError};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// A manifest with SQL storage whose `[storage.sql]` table ends in
/// `max_size_line`.
fn with_max_size(max_size_line: &str) -> Result<Manifest, ManifestError> {
    Manifest::parse(&minimal(&format!(
        "\n[permissions]\nsql-storage = true\n[storage.sql]\nmigrations = []\n{max_size_line}"
    )))
}

fn bound(max_size_line: &str) -> u64 {
    with_max_size(max_size_line)
        .expect("the manifest parses")
        .storage
        .and_then(|storage| storage.sql)
        .expect("the manifest declares SQL storage")
        .database_bytes()
}

#[test]
fn without_max_size_the_database_gets_the_default() {
    assert_eq!(bound(""), DEFAULT_DATABASE_BYTES);
}

#[test]
fn max_size_names_the_bound_in_kib_mib_or_gib() {
    assert_eq!(bound(r#"max-size = "512 MiB""#), 512 * MIB);
    assert_eq!(bound(r#"max-size = "1 GiB""#), GIB);
    assert_eq!(bound(r#"max-size = "4GiB""#), 4 * GIB);
    assert_eq!(bound(r#"max-size = "2048 KiB""#), 2 * MIB);
    assert_eq!(bound(r#"max-size = "1 MiB""#), MIB);
}

/// Past the cap the bound is the cap, and the manifest says so; a number
/// too large for 64 bits is past the cap too.
#[test]
fn max_size_past_the_cap_is_held_to_it_with_a_warning() {
    for asked in ["8 GiB", "99999999999999999999 GiB", "18014398509481984 GiB"] {
        let line = format!(r#"max-size = "{asked}""#);
        assert_eq!(bound(&line), MAX_DATABASE_BYTES, "{line}");
        assert_eq!(
            with_max_size(&line)
                .expect("the manifest parses")
                .max_size_warning(),
            Some(format!(
                "manifest.toml asks for a database of up to {asked}, which this Torchsnap \
                 holds to 4 GiB"
            )),
        );
    }
}

#[test]
fn max_size_within_the_cap_gives_no_warning() {
    for line in ["", r#"max-size = "4 GiB""#, r#"max-size = "1 MiB""#] {
        assert_eq!(
            with_max_size(line)
                .expect("the manifest parses")
                .max_size_warning(),
            None,
            "{line}"
        );
    }
}

#[test]
fn max_size_below_one_mib_is_refused() {
    for line in [
        r#"max-size = "64 KiB""#,
        r#"max-size = "0 MiB""#,
        r#"max-size = "1023 KiB""#,
    ] {
        let refused = with_max_size(line).map(|_| ()).expect_err(line);
        assert!(
            refused
                .to_string()
                .contains("`storage.sql.max-size` must be at least 1 MiB"),
            "{line}: {refused}"
        );
    }
}

#[test]
fn max_size_in_another_form_is_refused() {
    for line in [
        r#"max-size = "12 MB""#,
        r#"max-size = "-1 MiB""#,
        r#"max-size = "1.5 GiB""#,
        r#"max-size = "512 mib""#,
        r#"max-size = "512  MiB""#,
        r#"max-size = " 512 MiB""#,
        r#"max-size = "MiB""#,
        r#"max-size = """#,
        "max-size = 536870912",
        "max-size = true",
    ] {
        let refused = with_max_size(line).map(|_| ()).expect_err(line);
        assert!(
            refused
                .to_string()
                .contains(r#"`storage.sql.max-size` takes a size such as "512 MiB""#),
            "{line}: {refused}"
        );
    }
}
