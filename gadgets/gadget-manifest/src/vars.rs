// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Path Variables
//
// The `${...}` tokens of permission patterns: the
// `PathResolver` trait with its variable recognition,
// validation and template substitution, and the resolver the
// manifest checks use before any real directory is known.
// The host implements the trait for its own directories.
// The tokenizer is a private implementation detail of the
// default trait methods.
// =========================================================

use std::path::Path;

use thiserror::Error;

// =========================================================
// PathResolver Trait
// =========================================================

/// Unified interface for `${...}` variable resolution.
///
/// Implementors provide `is_recognized` and `resolve`. The
/// default methods `validate_variable_references` and
/// `substitute_variables` build on those two primitives.
pub trait PathResolver {
    /// Whether this resolver handles the given variable name.
    fn is_recognized(&self, name: &str) -> bool;

    /// Resolve a single variable name to a path. Returns
    /// `None` for unrecognized names.
    fn resolve(&self, name: &str) -> Option<&Path>;

    /// Parse-time check: every `${name}` token in `s` must
    /// use a name recognized by this resolver.
    fn validate_variable_references(&self, s: &str) -> Result<(), VariableError> {
        for token in iter_variable_tokens(s) {
            match token {
                Ok(Token::Variable(name)) => {
                    if !self.is_recognized(name) {
                        return Err(VariableError::Unknown {
                            name: name.to_string(),
                            text: s.to_string(),
                        });
                    }
                }
                Ok(Token::Literal(_)) => {}
                Err(TokenizeError::Unterminated(rest)) => {
                    return Err(VariableError::Unterminated {
                        rest,
                        text: s.to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Runtime substitution: replace every `${name}` token
    /// in `template` with the corresponding resolved path.
    fn substitute_variables(&self, template: &str) -> Result<String, ResolveError> {
        let mut result = String::with_capacity(template.len());
        for token in iter_variable_tokens(template) {
            match token.map_err(|e| match e {
                TokenizeError::Unterminated(rest) => ResolveError::Unterminated(rest),
            })? {
                Token::Literal(s) => result.push_str(s),
                Token::Variable(name) => {
                    let Some(path) = self.resolve(name) else {
                        return Err(ResolveError::UnknownVariable(name.to_string()));
                    };
                    let path_str = path.to_string_lossy();
                    result.push_str(&path_str);
                }
            }
        }
        Ok(result)
    }
}

// =========================================================
// ResolveError
// =========================================================

#[derive(Debug, Error)]
pub enum ResolveError {
    #[error("unknown variable `${{{0}}}`")]
    UnknownVariable(String),

    #[error("unterminated `${{...}}` reference at `{0}`")]
    Unterminated(String),
}

/// A `${...}` reference a manifest value cannot use, found while
/// parsing. `text` is the whole value, so the message shows the
/// reference in its place.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VariableError {
    #[error("unknown variable `${{{name}}}` in `{text}`")]
    Unknown { name: String, text: String },

    #[error("unterminated `${{...}}` reference at `{rest}` in `{text}`")]
    Unterminated { rest: String, text: String },
}

// =========================================================
// Windows drive paths
// =========================================================

/// Whether `pattern` starts with a Windows drive letter (`C:\` or `C:/`).
/// A manifest may list such a path next to Unix ones.
pub fn is_windows_drive_path(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

// =========================================================
// ParseTimeResolver
// =========================================================

/// Parse-time-only resolver that recognizes all valid
/// variable names but cannot resolve them to paths. Used by
/// manifest validators that need to check variable name
/// validity before a `GadgetPaths` is available.
pub struct ParseTimeResolver;

impl PathResolver for ParseTimeResolver {
    fn is_recognized(&self, name: &str) -> bool {
        matches!(
            name,
            "home" | "xdg-config" | "xdg-data" | "gadget-data" | "gadget-archive"
        )
    }

    fn resolve(&self, _name: &str) -> Option<&Path> {
        None
    }
}

// =========================================================
// Tokenizer (private)
//
// Single tokenization pass shared by the default
// `validate_variable_references` and `substitute_variables`
// trait methods.
//
// Handles only `${name}` tokens; `$` followed by anything
// other than `{` is a plain literal. There is no escape
// syntax.
// =========================================================

#[derive(Debug)]
enum Token<'a> {
    Literal(&'a str),
    Variable(&'a str),
}

#[derive(Debug, Error)]
enum TokenizeError {
    #[error("unterminated `${{...}}` reference at `{0}`")]
    Unterminated(String),
}

fn iter_variable_tokens(s: &str) -> impl Iterator<Item = Result<Token<'_>, TokenizeError>> + '_ {
    let bytes = s.as_bytes();
    let mut cursor = 0;

    std::iter::from_fn(move || {
        if cursor >= bytes.len() {
            return None;
        }

        let mut scan = cursor;
        while scan < bytes.len() {
            if bytes[scan] == b'$' && scan + 1 < bytes.len() && bytes[scan + 1] == b'{' {
                if scan > cursor {
                    let literal = &s[cursor..scan];
                    cursor = scan;
                    return Some(Ok(Token::Literal(literal)));
                }
                let name_start = scan + 2;
                let Some(end_offset) = bytes[name_start..].iter().position(|&b| b == b'}') else {
                    let rest = s[scan..].to_string();
                    cursor = bytes.len();
                    return Some(Err(TokenizeError::Unterminated(rest)));
                };
                let name_end = name_start + end_offset;
                let name = &s[name_start..name_end];
                cursor = name_end + 1;
                return Some(Ok(Token::Variable(name)));
            }
            scan += 1;
        }

        let literal = &s[cursor..];
        cursor = bytes.len();
        Some(Ok(Token::Literal(literal)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unterminated_reference_reads_the_same_as_its_resolve_error() {
        let tokenized = iter_variable_tokens("a ${home")
            .find_map(Result::err)
            .expect("the reference is never closed");

        assert_eq!(
            tokenized.to_string(),
            "unterminated `${...}` reference at `${home`"
        );
    }

    #[test]
    fn a_drive_letter_with_either_separator_is_a_windows_drive_path() {
        for path in ["C:\\Users\\x", "d:/data", "Z:\\"] {
            assert!(is_windows_drive_path(path), "{path}");
        }
        for path in ["C:", "C:x", "/C:/x", "1:/x", "${home}/x", "", "CC:/x"] {
            assert!(!is_windows_drive_path(path), "{path}");
        }
    }
}
