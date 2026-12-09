// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

fn unreachable_compiler() -> Compiler {
    panic!("only the mode builds a compiler")
}

#[test]
fn a_start_without_the_flag_is_a_normal_start() {
    assert_eq!(run_with(&args(&[]), unreachable_compiler), None);
    assert_eq!(
        run_with(&args(&["--verify-update"]), unreachable_compiler),
        None
    );
}

#[test]
fn arguments_after_the_flag_are_a_usage_error() {
    assert_eq!(
        run_with(&args(&[FLAG, "extra"]), unreachable_compiler),
        Some(USAGE_EXIT)
    );
}

#[test]
fn a_compiler_whose_output_runs_passes() {
    assert_eq!(run_with(&args(&[FLAG]), || Compiler::InProcess), Some(0));
}

#[test]
fn an_installation_without_its_compile_helper_fails() {
    assert_eq!(run_with(&args(&[FLAG]), || Compiler::Helper(None)), Some(1));
}
