// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The libtest command line, for the test files that bring their own
//! `main` (`harness = false`).
//!
//! cargo-nextest lists a test executable's tests with `--list --format
//! terse`, and its ignored ones by adding `--ignored`. It then runs each
//! test in a process of its own as `<executable> --exact <name>`, adding
//! `--ignored` for an ignored one. `cargo test` passes name filters and
//! `--skip`.

/// What the command line asks of a harness-less test executable.
pub struct Args {
    /// List the tests instead of running them.
    pub list: bool,
    /// Filters and skips match whole names, not parts.
    exact: bool,
    /// Only the ignored tests.
    pub ignored_only: bool,
    /// The ignored tests as well as the others.
    pub include_ignored: bool,
    filters: Vec<String>,
    skips: Vec<String>,
}

impl Args {
    /// The arguments the process was started with.
    pub fn parse() -> Self {
        let mut parsed = Self {
            list: false,
            exact: false,
            ignored_only: false,
            include_ignored: false,
            filters: Vec::new(),
            skips: Vec::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--list" => parsed.list = true,
                "--exact" => parsed.exact = true,
                "--ignored" => parsed.ignored_only = true,
                "--include-ignored" => parsed.include_ignored = true,
                "--skip" => parsed.skips.extend(args.next()),
                // Flags with a separate value that cargo or nextest may
                // pass on; this runner has no use for them.
                "--test-threads" | "--format" | "--color" | "--logfile" | "-Z" => {
                    args.next();
                }
                flag if flag.starts_with('-') => {}
                filter => parsed.filters.push(filter.to_owned()),
            }
        }
        parsed
    }

    /// Whether the filters and skips select the test `name`.
    pub fn selects(&self, name: &str) -> bool {
        let matches = |pattern: &String| {
            if self.exact {
                name == pattern
            } else {
                name.contains(pattern.as_str())
            }
        };
        (self.filters.is_empty() || self.filters.iter().any(matches))
            && !self.skips.iter().any(matches)
    }

    /// Answers `--list` as libtest's terse format does: one `<name>: test`
    /// line per selected test, and under `--ignored` only the ignored ones.
    /// `tests` names each test and whether it is ignored.
    pub fn print_list<'a>(&self, tests: impl IntoIterator<Item = (&'a str, bool)>) {
        use std::io::Write;
        let mut stdout = std::io::stdout().lock();
        for (name, ignored) in tests {
            if self.selects(name) && (ignored || !self.ignored_only) {
                // The workspace bans `println!` (ADR 0033); the listing has to
                // reach stdout all the same.
                writeln!(stdout, "{name}: test").expect("stdout is open");
            }
        }
    }
}
