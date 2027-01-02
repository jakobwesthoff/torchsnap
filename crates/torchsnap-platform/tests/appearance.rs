// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SystemAppearance::watch_reduce_motion` on the real workspace
//! notification center.
//!
//! The checks post AppKit's accessibility notification themselves, since a
//! test cannot flip the system setting. They share the process's one
//! center, so a post reaches every observer still alive: the libtest
//! harness would run them in parallel and break the exact counts. This file
//! has its own `main` (`harness = false`) and runs them one after the
//! other, each dropping its `MacAppearance` before the next, as one test
//! of the listing nextest reads. Nothing is drawn and no run loop turns.

#[cfg(target_os = "macos")]
#[expect(
    dead_code,
    reason = "this file has no ignored test, so it never reads `include_ignored`"
)]
mod harness;

/// The one test this file lists.
#[cfg(target_os = "macos")]
const TEST: &str = "watch_reduce_motion_follows_the_workspace_notification";

#[cfg(target_os = "macos")]
fn main() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use torchsnap_platform::SystemAppearance;
    use torchsnap_platform::macos::appearance::MacAppearance;

    /// Posts what the system posts when an accessibility display option
    /// changes. A block registered without a queue runs inside this call.
    fn post_the_system_notification() {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: the name is AppKit's own constant, and a notification
        // posted without an object or user info is valid.
        unsafe {
            center.postNotificationName_object(
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                None,
            );
        }
    }

    fn counter() -> (Arc<AtomicUsize>, Arc<dyn Fn() + Send + Sync>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let watcher: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        (calls, watcher)
    }

    let args = harness::Args::parse();
    if args.list {
        args.print_list([(TEST, false)]);
        return;
    }
    if args.ignored_only || !args.selects(TEST) {
        return;
    }

    // A post reaches the watcher once.
    {
        let appearance = MacAppearance::new();
        let (calls, watcher) = counter();
        appearance.watch_reduce_motion(watcher);
        post_the_system_notification();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "a posted notification calls the watcher once"
        );
    }

    // A second registration takes the first one's place.
    {
        let appearance = MacAppearance::new();
        let (first, first_watcher) = counter();
        let (second, second_watcher) = counter();
        appearance.watch_reduce_motion(first_watcher);
        appearance.watch_reduce_motion(second_watcher);
        post_the_system_notification();
        assert_eq!(
            first.load(Ordering::SeqCst),
            0,
            "the replaced watcher stays silent"
        );
        assert_eq!(second.load(Ordering::SeqCst), 1);
    }

    // Dropping the service removes its observer.
    {
        let (calls, watcher) = counter();
        {
            let appearance = MacAppearance::new();
            appearance.watch_reduce_motion(watcher);
        }
        post_the_system_notification();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "a dropped service no longer observes"
        );
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
