// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// What wit-bindgen generates for an error variant: one case without a
/// payload, one with a string, one with a number and one that carries two
/// values as a tuple.
mod wit {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Sample {
        Gone,
        Denied(String),
        TooLarge(u64),
        Captured((Vec<u8>, Vec<u8>)),
    }
}

wit_error! {
    mirrors wit::Sample;
    /// A mirror to test the macro with.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Sample {
        /// A case without fields.
        Gone => "it is gone",
        /// A case with a text that the display names.
        Denied(why: String) => "denied: {why}",
        /// A case with a number.
        TooLarge(limit: u64) => "over the {limit}-byte limit",
        /// A case of two fields that the WIT carries as one tuple, and
        /// that the display leaves out.
        Captured(stdout: Vec<u8>, stderr: Vec<u8>) as tuple => "captured output",
    }
}

fn pairs() -> Vec<(wit::Sample, Sample)> {
    vec![
        (wit::Sample::Gone, Sample::Gone),
        (
            wit::Sample::Denied("no".into()),
            Sample::Denied("no".into()),
        ),
        (wit::Sample::TooLarge(7), Sample::TooLarge(7)),
        (
            wit::Sample::Captured((vec![1], vec![2, 3])),
            Sample::Captured(vec![1], vec![2, 3]),
        ),
    ]
}

#[test]
fn every_case_of_the_generated_enum_arrives_as_its_own() {
    for (generated, mirrored) in pairs() {
        assert_eq!(Sample::from(generated), mirrored);
    }
}

#[test]
fn every_case_of_the_mirror_goes_back_as_its_own() {
    for (generated, mirrored) in pairs() {
        assert_eq!(wit::Sample::from(mirrored), generated);
    }
}

#[test]
fn the_display_names_the_fields_its_text_asks_for() {
    assert_eq!(Sample::Gone.to_string(), "it is gone");
    assert_eq!(Sample::Denied("no".into()).to_string(), "denied: no");
    assert_eq!(Sample::TooLarge(7).to_string(), "over the 7-byte limit");
}

#[test]
fn a_text_may_leave_the_fields_of_its_case_out() {
    assert_eq!(
        Sample::Captured(vec![1], vec![2]).to_string(),
        "captured output"
    );
}

#[test]
fn the_mirror_is_an_error_a_caller_can_box() {
    let boxed: Box<dyn std::error::Error> = Box::new(Sample::Gone);
    assert_eq!(boxed.to_string(), "it is gone");
}
