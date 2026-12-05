// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

type Received = Arc<Mutex<Vec<Vec<PathBuf>>>>;

fn recording_sink() -> (Received, impl Fn(Vec<PathBuf>) + Send + Sync + 'static) {
    let received = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let received = received.clone();
        move |paths| received.lock().expect("no panics while held").push(paths)
    };
    (received, sink)
}

#[test]
fn a_url_that_is_not_a_file_is_logged_by_its_scheme_only() {
    let records = crate::test_support::log_capture::logged_during(|| {
        let paths = paths_from_urls(&["https://example.org/?q=SECRET".to_owned()]);
        assert!(paths.is_empty());
    });

    let ours: Vec<_> = records
        .iter()
        .filter(|record| record.message.contains("not a file"))
        .collect();
    assert_eq!(ours.len(), 1, "{records:?}");
    assert!(ours[0].message.contains("https"), "{}", ours[0].message);
    assert!(!ours[0].message.contains("SECRET"), "{}", ours[0].message);
}

#[test]
fn paths_before_the_attach_are_buffered_and_handed_over_in_order() {
    let intake = OpenIntake::default();
    intake.push(vec![PathBuf::from("/a.torchsnap")]);
    intake.push(vec![PathBuf::from("/b.torchsnap")]);
    let (received, sink) = recording_sink();

    intake.attach(sink);

    assert_eq!(
        *received.lock().expect("no panics while held"),
        [vec![
            PathBuf::from("/a.torchsnap"),
            PathBuf::from("/b.torchsnap")
        ]]
    );
}

#[test]
fn paths_after_the_attach_go_to_the_sink_at_once() {
    let intake = OpenIntake::default();
    let (received, sink) = recording_sink();
    intake.attach(sink);

    intake.push(vec![PathBuf::from("/c.torchsnap")]);

    assert_eq!(
        *received.lock().expect("no panics while held"),
        [vec![PathBuf::from("/c.torchsnap")]]
    );
}

#[test]
fn an_attach_with_nothing_buffered_and_an_empty_push_deliver_nothing() {
    let intake = OpenIntake::default();
    let (received, sink) = recording_sink();
    intake.attach(sink);
    intake.push(Vec::new());
    assert!(received.lock().expect("no panics while held").is_empty());
}

#[test]
fn file_urls_become_decoded_paths_and_other_urls_are_dropped() {
    let urls = [
        "file:///Users/jane/Downloads/My%20Gadget.torchsnap".to_owned(),
        "https://torchsnap.app/".to_owned(),
        "file:///broken%2".to_owned(),
    ];
    assert_eq!(
        paths_from_urls(&urls),
        [PathBuf::from("/Users/jane/Downloads/My Gadget.torchsnap")]
    );
}
