// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn a_written_text_is_on_the_clipboard_once_the_foreground_ran(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let clipboard = GpuiClipboard::new(main_thread);

    clipboard.write_text("grüße 🔥").expect("queued");

    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("grüße 🔥".to_owned())
    );
}

/// A gadget's call runs on a thread of core's.
#[gpui::test]
fn another_thread_writes_without_waiting_for_the_foreground(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let clipboard = GpuiClipboard::new(main_thread);

    std::thread::spawn(move || clipboard.write_text("from a gadget"))
        .join()
        .expect("the thread ran")
        .expect("queued");

    cx.update(|cx| recorder.run_pending(cx));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("from a gadget".to_owned())
    );
}

/// While the app quits, nothing reaches the foreground any more, so the
/// gadget learns that its text went nowhere.
#[test]
fn a_write_while_the_app_quits_fails() {
    let (main_thread, _recorder) = MainThread::recording();
    main_thread.begin_closing();

    let error = GpuiClipboard::new(main_thread)
        .write_text("late")
        .expect_err("nothing runs the write");

    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "Clipboard::write_text",
            ..
        }
    ));
}
