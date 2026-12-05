// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rules about the live WIT alone, which no released copy decides.
//!
//! Every error variant of the host package ends in `other(string)`. A host
//! that learns a new way to fail then has a case to put it in, where
//! without one the new way would need a new case and break every gadget
//! that matches the variant exhaustively. This is a lint and no finding:
//! the accepted-breaks list cannot excuse it.

use wit_parser::{Resolve, Type, TypeDefKind};

/// The package whose error types the lint reads.
const HOST_PACKAGE: &str = "torchsnap:host";

/// The paths (`package/interface/type`) of the variants named `*-error`
/// that lack a case `other` carrying a `string`.
pub fn error_variants_without_other(resolve: &Resolve) -> Vec<String> {
    let mut missing = Vec::new();
    for (_, package) in &resolve.packages {
        let name = format!("{}:{}", package.name.namespace, package.name.name);
        if name != HOST_PACKAGE {
            continue;
        }
        for (interface_name, interface_id) in &package.interfaces {
            let interface = &resolve.interfaces[*interface_id];
            for (type_name, type_id) in &interface.types {
                let TypeDefKind::Variant(variant) = &resolve.types[*type_id].kind else {
                    continue;
                };
                if !type_name.ends_with("-error") {
                    continue;
                }
                let has_other = variant
                    .cases
                    .iter()
                    .any(|case| case.name == "other" && case.ty == Some(Type::String));
                if !has_other {
                    missing.push(format!("{name}/{interface_name}/{type_name}"));
                }
            }
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(body: &str) -> Resolve {
        let mut resolve = Resolve::default();
        resolve
            .push_source(
                "synthetic.wit",
                &format!("package torchsnap:host@0.10.0;\ninterface things {{ {body} }}"),
            )
            .expect("the synthetic WIT parses");
        resolve
    }

    #[test]
    fn an_error_variant_without_other_is_listed() {
        let resolve = host("variant foo-error { missing, broken(string) }");
        assert_eq!(
            error_variants_without_other(&resolve),
            ["torchsnap:host/things/foo-error"]
        );
    }

    #[test]
    fn an_error_variant_with_other_is_not_listed() {
        let resolve = host("variant foo-error { missing, other(string) }");
        assert_eq!(error_variants_without_other(&resolve), Vec::<String>::new());
    }

    #[test]
    fn an_other_case_that_carries_no_string_does_not_count() {
        let resolve = host("variant foo-error { other }\n variant bar-error { other(u32) }");
        assert_eq!(
            error_variants_without_other(&resolve),
            [
                "torchsnap:host/things/foo-error",
                "torchsnap:host/things/bar-error"
            ]
        );
    }

    #[test]
    fn a_variant_that_is_no_error_is_left_alone() {
        let resolve = host("variant outcome { done, failed }");
        assert_eq!(error_variants_without_other(&resolve), Vec::<String>::new());
    }

    #[test]
    fn another_package_is_left_alone() {
        let mut resolve = Resolve::default();
        resolve
            .push_source(
                "other.wit",
                "package torchsnap:gadget@0.10.0;\ninterface things { variant foo-error { missing } }",
            )
            .expect("the synthetic WIT parses");
        assert_eq!(error_variants_without_other(&resolve), Vec::<String>::new());
    }
}
