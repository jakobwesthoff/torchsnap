// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::BlankText;

#[test]
fn a_blank_text_is_named_by_what_it_holds_in_its_number() {
    let titles: Vec<Option<String>> = [
        "\n",
        "\r\n\r\n",
        " ",
        "\t\t",
        "\u{00A0}",
        "\u{00A0}\u{00A0}",
        "",
        "x",
        " x ",
    ]
    .into_iter()
    .map(|text| BlankText::of(text).map(BlankText::title))
    .collect();

    assert_eq!(
        titles,
        [
            Some("1 line break".to_owned()),
            Some("2 line breaks".into()),
            Some("1 space".into()),
            Some("2 tabs".into()),
            Some("Blank text (1 character)".into()),
            Some("Blank text (2 characters)".into()),
            None,
            None,
            None,
        ]
    );
}
