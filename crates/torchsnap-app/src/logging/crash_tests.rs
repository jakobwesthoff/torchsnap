// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_crash_file_is_crash_log_in_the_directory() {
    assert_eq!(
        crash_file(Path::new("/home/ada/.local/state/app.torchsnap")),
        Path::new("/home/ada/.local/state/app.torchsnap/crash.log")
    );
}

#[cfg(unix)]
#[test]
fn a_link_at_the_crash_file_is_not_written_through() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let victim = dir.path().join("victim");
    std::fs::write(&victim, "keep me").expect("a victim");
    std::os::unix::fs::symlink(&victim, crash_file(dir.path())).expect("a link");
    let entry = PanicEntry {
        time: "2026-11-18T10:00:00+01:00".to_owned(),
        thread: "main".to_owned(),
        location: "src/x.rs:1:1".to_owned(),
        message: "boom".to_owned(),
        kind: Kind::Crash,
    };

    write_report(dir.path(), &entry, "frame 0", &[]);

    assert_eq!(std::fs::read_to_string(&victim).expect("victim"), "keep me");
}

#[test]
fn a_report_has_the_documented_keys_in_order() {
    let report = Report {
        version: "0.16.0",
        time: "2026-11-15T23:10:04+01:00",
        thread: "main",
        location: "src/app/start.rs:97:9",
        message: "first\nsecond",
        backtrace: "frame 0",
        earlier: &[],
    }
    .render();

    assert_eq!(
        report,
        "Torchsnap 0.16.0 crashed\n\
             time: 2026-11-15T23:10:04+01:00\n\
             thread: main\n\
             location: src/app/start.rs:97:9\n\
             message: first\nsecond\n\
             \n\
             backtrace:\n\
             frame 0\n"
    );
}

fn entry(message: &str, kind: Kind) -> PanicEntry {
    PanicEntry {
        time: "2026-11-17T21:00:00+01:00".into(),
        thread: "torchsnap-core".into(),
        location: "src/x.rs:1:1".into(),
        message: message.into(),
        kind,
    }
}

#[test]
fn earlier_panics_come_after_the_backtrace_with_their_kind_and_thread() {
    let earlier = [entry("root cause", Kind::Recovered)];
    let report = Report {
        version: "0.16.0",
        time: "t",
        thread: "main",
        location: "l",
        message: "final",
        backtrace: "frame 0",
        earlier: &earlier,
    }
    .render();

    assert!(
        report.ends_with(
            "backtrace:\nframe 0\n\npanics before this one:\n\
                 - 2026-11-17T21:00:00+01:00 recovered thread torchsnap-core at src/x.rs:1:1: root cause\n"
        ),
        "{report}"
    );
}

#[test]
fn an_earlier_message_is_one_line_without_control_codes_and_keeps_its_url() {
    let text = render_recovered(&[entry(
        "first\nsecond \u{1b}[31m https://h.invalid/?key=SECRET",
        Kind::Crash,
    )]);

    assert!(text.contains("crash thread"), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(text.contains("https://h.invalid/?key=SECRET"), "{text}");
    assert!(text.contains("first\\nsecond"), "{text}");
}

#[test]
fn the_ring_keeps_the_last_three_panics_and_hands_back_those_before() {
    let mut ring = Earlier::default();
    for name in ["a", "b", "c", "d"] {
        ring.push(entry(name, Kind::Recovered));
    }

    let before_e = ring.push(entry("e", Kind::Crash));

    let names: Vec<_> = before_e.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(names, ["b", "c", "d"]);
    let kept: Vec<_> = ring.0.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(kept, ["c", "d", "e"]);
}

#[test]
fn a_long_message_is_cut_to_two_kibibytes() {
    let mut ring = Earlier::default();
    ring.push(entry(&"x".repeat(10 * 1024), Kind::Recovered));

    let kept = &ring.0[0].message;
    assert!(kept.len() <= MAX_EARLIER_MESSAGE_BYTES, "{}", kept.len());
    assert!(kept.contains("bytes left out"), "{kept}");
}

#[test]
fn the_hooks_ring_still_stores_a_panic_after_its_lock_was_poisoned() {
    let poisoned = std::panic::catch_unwind(|| {
        let _held = EARLIER.lock().expect("not poisoned yet");
        panic!("poisons the hook's lock");
    });
    assert!(poisoned.is_err());

    remember(entry("after the poison", Kind::Recovered));

    let ring = EARLIER.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(
        ring.0.iter().any(|e| e.message == "after the poison"),
        "{:?}",
        ring.0
    );
}

#[test]
fn a_panic_outside_any_scope_on_an_unknown_thread_is_a_crash() {
    assert_eq!(classify(Some("main")), Kind::Crash);
    assert_eq!(classify(None), Kind::Crash);
}

#[test]
fn a_runtime_thread_is_recovered_and_a_scope_overrides_the_name() {
    assert_eq!(classify(Some("torchsnap-core")), Kind::Recovered);
    panics::recovering(|| {
        assert_eq!(classify(Some("main")), Kind::Recovered);
        assert_eq!(classify(Some("main")), Kind::Crash, "a second one unwinds");
    });
}
