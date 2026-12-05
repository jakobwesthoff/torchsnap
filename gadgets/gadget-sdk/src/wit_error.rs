// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The author-facing mirror of an error enum of the WIT.
//!
//! wit-bindgen can add derives to the types it generates, but it cannot
//! give them a `Display` text of the SDK's choosing, and an author's code
//! should not name a generated type: it would change with every WIT
//! revision. The SDK therefore declares a `#[non_exhaustive]` enum of its
//! own for each error of a host service. `wit_error!` writes that enum,
//! its conversions to and from the generated one, its `Display` and its
//! `Error` impl from one list of cases, so the three cannot drift apart.

/// Builds the pattern or the expression for one case of the generated
/// enum. A case with several fields travels in the WIT as one tuple
/// payload; the `tuple` shape wraps the fields to match.
macro_rules! wit_case {
    ([] $module:ident $wit:ident $case:ident;) => {
        $module::$wit::$case
    };
    ([] $module:ident $wit:ident $case:ident; $($field:ident),+) => {
        $module::$wit::$case($($field),+)
    };
    ([tuple] $module:ident $wit:ident $case:ident; $($field:ident),+) => {
        $module::$wit::$case(($($field),+))
    };
}

/// Declares the SDK's mirror of the error enum `$module::$wit` of the
/// generated bindings.
///
/// The generated enum is named in the first line, apart from the public
/// enum, so no public item of the SDK names a generated type.
///
/// Each case lists its fields as `name: Type` and the `Display` text of
/// the case, which may name the fields in `{braces}`. A case whose fields
/// the WIT carries as one tuple says so with `as tuple`.
///
/// ```ignore
/// wit_error! {
///     mirrors wit::AssetsError;
///     /// Why an asset call failed.
///     #[non_exhaustive]
///     #[derive(Debug, Clone, PartialEq, Eq)]
///     pub enum AssetsError {
///         /// No such file in the gadget.
///         NotFound => "not found",
///         /// The path leaves the gadget root or is malformed.
///         InvalidPath(why: String) => "invalid path: {why}",
///     }
/// }
/// ```
macro_rules! wit_error {
    (
        mirrors $module:ident :: $wit:ident;
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$case_meta:meta])*
                $case:ident
                $( ( $($field:ident : $field_type:ty),+ ) $(as $shape:ident)? )?
                => $text:literal
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $(
                $(#[$case_meta])*
                $case $( ( $($field_type),+ ) )?
            ),+
        }

        impl ::std::convert::From<$module::$wit> for $name {
            fn from(error: $module::$wit) -> Self {
                match error {
                    $(
                        wit_case!([$($($shape)?)?] $module $wit $case; $($($field),+)?)
                            => Self::$case $( ( $($field),+ ) )?,
                    )+
                }
            }
        }

        impl ::std::convert::From<$name> for $module::$wit {
            fn from(error: $name) -> Self {
                match error {
                    $(
                        $name::$case $( ( $($field),+ ) )?
                            => wit_case!([$($($shape)?)?] $module $wit $case; $($($field),+)?),
                    )+
                }
            }
        }

        impl ::std::fmt::Display for $name {
            // A text that leaves a field out, such as the captured output
            // of a command, binds it only to match the case.
            #[allow(unused_variables)]
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                match self {
                    $(
                        Self::$case $( ( $($field),+ ) )? => ::std::write!(f, $text),
                    )+
                }
            }
        }

        impl ::std::error::Error for $name {}
    };
}

#[cfg(test)]
#[path = "wit_error_tests.rs"]
mod tests;
