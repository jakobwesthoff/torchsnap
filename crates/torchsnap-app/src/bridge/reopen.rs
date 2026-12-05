// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A click on the app in Finder or the Dock while it runs shows the
//! launcher, the one window an Accessory app without a Dock icon offers.

use gpui::{App, Application};

use super::main_thread::MainThread;
use crate::shell::registry;

/// Registers the handler on the application builder (start step 5).
pub fn on_reopen(application: Application) -> Application {
    application.on_reopen(handle_reopen);
    application
}

/// Posts the show to the foreground queue rather than showing here, since
/// AppKit calls this from inside its own event handling. An event that
/// arrives before `MainThread` exists (start step 9) is dropped: the start
/// shows what it has to show by itself.
fn handle_reopen(cx: &mut App) {
    let Some(main_thread) = cx.try_global::<MainThread>() else {
        return;
    };
    main_thread.post(|cx| {
        if let Some(launcher) = registry::launcher_control(cx) {
            (launcher.show)(cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use gpui::{Global, TestAppContext};

    use super::*;

    #[derive(Default)]
    struct Shown(usize);

    impl Global for Shown {}

    fn register_counting_launcher(cx: &mut App) {
        registry::register_launcher_control(
            registry::LauncherControl {
                show: |cx| cx.default_global::<Shown>().0 += 1,
                hide: |_| {},
                toggle: |_| {},
                dismiss: |_| {},
                set_query: |_, _| {},
                status: |_| unreachable!("the reopen path reads no status"),
                snapshot: |_| unreachable!("the reopen path takes no snapshot"),
            },
            cx,
        );
    }

    #[gpui::test]
    fn a_reopen_shows_the_launcher_through_the_queue(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        cx.update(|cx| {
            register_counting_launcher(cx);
            cx.set_global(main_thread);
            handle_reopen(cx);
            assert_eq!(cx.default_global::<Shown>().0, 0, "nothing shows inline");
            assert_eq!(recorder.run_pending(cx), 1);
            assert_eq!(cx.default_global::<Shown>().0, 1);
        });
    }

    #[gpui::test]
    fn a_reopen_before_the_queue_exists_is_dropped(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register_counting_launcher(cx);
            handle_reopen(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(cx.default_global::<Shown>().0, 0));
    }
}
