// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rule a link target must pass before the host shows it or opens
//! it. The host shows [`ValidLink::host`] and nothing else of the target
//! ("Opens example.com"), so the rule has to make that text the host the
//! link goes to: userinfo is refused, the host is ASCII, and a name that
//! is not ASCII has to arrive as punycode.
//!
//! The Markdown parser (`torchsnap-markdown`, which core and the ui crate
//! use), the gadget model (`torchsnap-gadget-ui`) and the manifest rules
//! (`torchsnap-gadget-manifest`, for the links of a settings page) apply
//! this rule, so it lives in a crate of its own that depends on no other
//! crate: the model crate is compiled into every gadget for
//! `wasm32-wasip2`, and the Markdown crate may depend on no other
//! `torchsnap-*` crate.
//!
//! Written by hand: the crate is compiled into every gadget and a URL
//! or IDNA crate would come with it.

#[cfg(test)]
mod tests;

/// The longest link accepted, in bytes.
pub const MAX_LINK_BYTES: usize = 2048;

/// The longest host accepted, in bytes. A trailing dot counts.
pub const MAX_HOST_BYTES: usize = 253;

/// The longest label of a host name, in bytes.
pub const MAX_LABEL_BYTES: usize = 63;

/// The rule a link broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkError {
    TooLong {
        limit: usize,
    },
    /// Not `http` or `https` followed by `://`.
    Scheme,
    Backslash,
    Whitespace,
    Control,
    /// Text before an `@` in the authority.
    Userinfo,
    /// A host that is empty, malformed or over its length limits.
    Host,
    /// A host name with a byte outside ASCII.
    NonAscii,
    Port,
}

/// A link that passed the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidLink {
    url: String,
    host: String,
}

impl ValidLink {
    /// The link as given.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The host in lowercase, with the brackets of an IPv6 address: the
    /// only text of the target the host shows.
    pub fn host(&self) -> &str {
        &self.host
    }
}

fn strip_scheme(url: &str) -> Option<&str> {
    ["https://", "http://"].iter().find_map(|scheme| {
        let head = url.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &url[scheme.len()..])
    })
}

fn is_host_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_LABEL_BYTES
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !is_ascii_only_punycode(label)
}

/// A label that starts with `xn--` and is empty after it or ends in a
/// hyphen decodes to ASCII only, and an older UTS46 reads it as the text
/// before the hyphen: `xn--apple-.com` as `apple.com`, `xn--2130706433-`
/// as a number.
fn is_ascii_only_punycode(label: &str) -> bool {
    label
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xn--"))
        && (label.len() == 4 || label.ends_with('-'))
}

/// A label a URL parser takes for a number: decimal digits, or `0x` and
/// any number of hex digits (WHATWG's "ends in a number" test).
fn is_numeric_label(label: &str) -> bool {
    let decimal = !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit());
    let hex = label
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("0x"))
        && label[2..].bytes().all(|byte| byte.is_ascii_hexdigit());
    decimal || hex
}

/// Four decimal parts of 0 to 255 without a leading zero.
fn is_dotted_quad(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            part.len() <= 3
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (*part == "0" || !part.starts_with('0'))
                && part.parse::<u16>().is_ok_and(|octet| octet <= 255)
        })
}

fn is_host_name(host: &str) -> bool {
    if host.is_empty() || host.len() > MAX_HOST_BYTES {
        return false;
    }
    // One trailing dot names the root and is accepted; an empty label
    // anywhere else is not.
    let name = host.strip_suffix('.').unwrap_or(host);
    if !name.split('.').all(is_host_label) {
        return false;
    }
    // A name whose last label is a number is an IPv4 address to a URL
    // parser, which reads `127.1`, `0x7f.1` and `2130706433` as addresses
    // other than the text shows. Only the spelling every parser reads the
    // same way is accepted.
    let last = name.rsplit('.').next().unwrap_or(name);
    !is_numeric_label(last) || is_dotted_quad(name)
}

fn is_ipv6_literal(inside: &str) -> bool {
    inside.contains(':')
        && inside
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b':')
}

fn is_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|port| port <= 65_535)
}

/// Check `url` and name its host.
pub fn parse(url: &str) -> Result<ValidLink, LinkError> {
    if url.len() > MAX_LINK_BYTES {
        return Err(LinkError::TooLong {
            limit: MAX_LINK_BYTES,
        });
    }
    let rest = strip_scheme(url).ok_or(LinkError::Scheme)?;
    if url.contains('\\') {
        return Err(LinkError::Backslash);
    }
    if url.chars().any(char::is_whitespace) {
        return Err(LinkError::Whitespace);
    }
    if url.chars().any(char::is_control) {
        return Err(LinkError::Control);
    }

    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return Err(LinkError::Userinfo);
    }

    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (inside, after) = bracketed.split_once(']').ok_or(LinkError::Host)?;
        if !is_ipv6_literal(inside) {
            return Err(LinkError::Host);
        }
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':').ok_or(LinkError::Host)?),
        };
        (format!("[{}]", inside.to_ascii_lowercase()), port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if !host.is_ascii() {
            return Err(LinkError::NonAscii);
        }
        if !is_host_name(host) {
            return Err(LinkError::Host);
        }
        (host.to_ascii_lowercase(), port)
    };
    if port.is_some_and(|port| !is_port(port)) {
        return Err(LinkError::Port);
    }

    Ok(ValidLink {
        url: url.to_owned(),
        host,
    })
}
