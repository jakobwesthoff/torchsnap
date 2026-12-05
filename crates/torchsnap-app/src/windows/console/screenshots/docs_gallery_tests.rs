// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_records_come_in_the_order_they_were_written_and_in_one_ring() {
    let records = docs_records();

    let sequence: Vec<u64> = records.iter().map(|record| record.seq).collect();
    assert!(
        sequence.windows(2).all(|pair| pair[0] < pair[1]),
        "{sequence:?}"
    );
    let times: Vec<_> = records.iter().map(|record| record.time).collect();
    assert!(times.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn the_records_show_every_level_but_trace() {
    let levels: std::collections::HashSet<_> =
        docs_records().iter().map(|record| record.level).collect();

    for level in [Level::Error, Level::Warn, Level::Info, Level::Debug] {
        assert!(levels.contains(&level), "no {level:?} record");
    }
    assert!(
        !levels.contains(&Level::Trace),
        "trace starts off in the window"
    );
}

#[test]
fn the_records_belong_to_the_gadgets_the_page_names_or_to_no_gadget() {
    let sources: std::collections::HashSet<_> = docs_records()
        .iter()
        .map(|record| record.gadget.clone())
        .collect();

    assert_eq!(
        sources,
        [
            None,
            Some("calculator".to_owned()),
            Some("bangs".to_owned()),
            Some("open-url".to_owned())
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn some_records_carry_a_thread_and_some_a_duration_and_an_operation() {
    let records = docs_records();

    assert!(records.iter().any(|record| !record.threads.is_empty()));
    assert!(records.iter().any(|record| record.duration.is_some()));
    assert!(records.iter().any(|record| record.op.is_some()));
}

#[test]
fn no_record_names_a_person_or_a_home_folder() {
    for record in docs_records() {
        let text = format!("{} {:?}", record.message, record.fields);
        for marker in ["/Users/", "/home/", "someone"] {
            assert!(!text.contains(marker), "{marker} in {text}");
        }
    }
}

#[test]
fn the_urls_in_the_records_are_ones_that_exist() {
    for record in docs_records() {
        for (_, value) in &record.fields {
            let text = format!("{value:?}");
            if let Some(start) = text.find("https://") {
                let url: String = text[start..]
                    .chars()
                    .take_while(|c| !matches!(c, '"' | ' ' | '\\' | ')'))
                    .collect();
                assert!(
                    ["https://torchsnap.app", "https://duckduckgo.com/bang.js"]
                        .iter()
                        .any(|known| url == *known || url.starts_with(&format!("{known}/"))),
                    "{url} is not a known address"
                );
            }
        }
    }
}

#[test]
fn the_gadgets_write_some_records_themselves_and_the_host_the_rest() {
    let records = docs_records();

    let own = records
        .iter()
        .filter(|record| record.origin == Origin::Guest)
        .count();
    assert!(own >= 2, "{own} records of the gadgets' own");
    assert!(own < records.len(), "the host writes the others");
}
