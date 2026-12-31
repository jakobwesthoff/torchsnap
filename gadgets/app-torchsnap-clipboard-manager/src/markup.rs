// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTML and RTF to plain text, for the search index of a copy that has no
//! plain text of its own. It is not a parser: whatever it gets wrong costs
//! a search hit and nothing else. It does not tell the groups of RTF apart,
//! so the names of fonts or the lines of a style sheet can be found too, and
//! a `\uc` holds past the end of its group.

/// The entities that are decoded. Any other one stays as written.
const ENTITIES: [(&str, char); 5] = [
    ("&amp;", '&'),
    ("&lt;", '<'),
    ("&gt;", '>'),
    ("&quot;", '"'),
    ("&apos;", '\''),
];

/// The text of `html`, with a space for each tag, so that the words of two
/// paragraphs stay apart. A `<` that no `>` follows is text.
pub fn html_to_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, from_tag)) = rest.split_once('<') {
        let Some((_, after)) = from_tag.split_once('>') else {
            break;
        };
        push_decoded(&mut text, before);
        text.push(' ');
        rest = after;
    }
    push_decoded(&mut text, rest);
    text
}

// Decoding the runs between tags, after the tags are found, keeps an
// escaped `&lt;b&gt;` as the text `<b>`.
fn push_decoded(text: &mut String, mut run: &str) {
    while let Some(at) = run.find('&') {
        text.push_str(&run[..at]);
        run = &run[at..];
        let (decoded, length) = ENTITIES
            .iter()
            .find(|(entity, _)| run.starts_with(entity))
            .map_or(('&', 1), |(entity, decoded)| (*decoded, entity.len()));
        text.push(decoded);
        run = &run[length..];
    }
    text.push_str(run);
}

/// The text of `rtf`: braces and control words go, with a space for each
/// control word, and characters written as `\'xx` or `\u` are decoded.
pub fn rtf_to_text(rtf: &str) -> String {
    let mut text = RtfText::default();
    let mut chars = rtf.chars().peekable();
    // How many characters after a `\uN` stand in for it in readers without
    // Unicode, as the last `\ucN` said.
    let mut stand_in_length = 1;

    while let Some(c) = chars.next() {
        match c {
            // Braces group, and RTF breaks its lines anywhere, also inside a
            // word.
            '{' | '}' | '\r' | '\n' => {}
            '\\' => match chars.next() {
                Some('\'') => {
                    let hex: String = chars.by_ref().take(2).collect();
                    // The byte is read as Latin-1, which is Windows-1252 but
                    // for 0x80 to 0x9F. Those become a space: quotes and
                    // dashes there separate words anyway, while letters such
                    // as Š and œ are lost, as are those of other code pages.
                    let decoded = u8::from_str_radix(&hex, 16)
                        .ok()
                        .filter(|byte| hex.len() == 2 && !(0x80..0xA0).contains(byte))
                        .map_or(' ', char::from);
                    text.push(decoded);
                }
                Some(first) if first.is_ascii_alphabetic() => {
                    let mut word = String::from(first);
                    while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
                        word.push(c);
                    }
                    let mut number = String::new();
                    number.extend(chars.next_if_eq(&'-'));
                    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                        number.push(digit);
                    }
                    // A space after a control word belongs to it.
                    chars.next_if_eq(&' ');

                    match word.as_str() {
                        "u" => {
                            // The number is a signed 16 bit integer.
                            let decoded = number
                                .parse::<i32>()
                                .ok()
                                .map(|n| if n < 0 { n + 0x1_0000 } else { n })
                                .and_then(|n| u32::try_from(n).ok())
                                .and_then(char::from_u32);
                            text.push(decoded.unwrap_or(' '));
                            text.to_skip = stand_in_length;
                        }
                        "uc" => stand_in_length = number.parse().unwrap_or(1),
                        _ => text.push(' '),
                    }
                }
                Some(symbol @ ('\\' | '{' | '}')) => text.push(symbol),
                // A non-breaking space, a non-breaking hyphen, and a line break
                // written as a backslash before the end of a line.
                Some('~' | '_' | '\r' | '\n') => text.push(' '),
                _ => {}
            },
            c => text.push(c),
        }
    }
    text.out
}

#[derive(Default)]
struct RtfText {
    out: String,
    /// The stand-in characters of a `\uN` that are still to come.
    to_skip: usize,
}

impl RtfText {
    fn push(&mut self, c: char) {
        if self.to_skip > 0 {
            self.to_skip -= 1;
        } else {
            self.out.push(c);
        }
    }
}

#[cfg(test)]
#[path = "markup_tests.rs"]
mod tests;
