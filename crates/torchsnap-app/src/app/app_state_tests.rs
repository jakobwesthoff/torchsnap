// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div,
};
use serde_json::json;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::bridge::call::BlockingPool;
use crate::bridge::main_thread::BridgeError;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::settings::SettingsPort;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};
use crate::test_support::gadgets::FakeGadgets;
use crate::test_support::settings::FakeSettings;

struct Rig {
    fake: Fake,
    settings: Arc<FakeSettings>,
    main_thread: MainThread,
    shutdowns: Rc<Cell<usize>>,
}

/// The app state with a fake platform and fake ports, the models
/// built, and `on_quit` standing in for core's shutdown: it takes as
/// long as a gadget whose `disable()` needs 300 ms.
fn rig(cx: &mut TestAppContext) -> Rig {
    let fake = Fake::new();
    let settings = FakeSettings::new([]);
    let settings_port: Arc<dyn SettingsPort> = settings.clone();
    let gadgets_port: Arc<dyn GadgetsPort> = FakeGadgets::new(Vec::new());
    let (main_thread, _recorder) = MainThread::recording();
    let shutdowns = Rc::new(Cell::new(0));
    let counter = shutdowns.clone();
    let platform = fake.clone();
    cx.update(|cx| {
        cx.set_global(main_thread.clone());
        let mut state = AppState::new(fake.platform());
        state.on_quit = Some(Box::new(move || {
            #[expect(
                clippy::disallowed_methods,
                reason = "stands in for a gadget whose disable blocks for 300 ms"
            )]
            std::thread::sleep(Duration::from_millis(300));
            counter.set(counter.get() + 1);
            // A gadget may still copy while it shuts down.
            assert!(!platform.calls().contains(&"Clipboard::hand_off".to_owned()));
        }));
        let settings =
            cx.new(|cx| SettingsModel::with_pool(settings_port, BlockingPool::TEST_EXECUTOR, cx));
        let gadgets = cx.new(|cx| {
            GadgetsModel::with_pool(
                gadgets_port,
                settings.clone(),
                BlockingPool::TEST_EXECUTOR,
                cx,
            )
        });
        let launcher_session = cx.new(|_| LauncherSession::default());
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        install_quit_hook(cx);
    });
    Rig {
        fake,
        settings,
        main_thread,
        shutdowns,
    }
}

#[gpui::test]
fn quit_waits_for_a_slow_gadget_flushes_settings_and_releases_the_endpoint(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx);
    cx.update(|cx| {
        models(cx).settings.update(cx, |settings, cx| {
            settings.set_raw("mascot_mode", json!("off"), cx);
        });
    });

    // GPUI's own quit: its observers get 200 ms, the disable 300 ms.
    cx.quit();

    assert_eq!(rig.shutdowns.get(), 1, "the disable finished");
    assert_eq!(rig.settings.stored("mascot_mode"), Some(json!("off")));
    assert!(
        rig.fake
            .calls()
            .contains(&"SingleInstance::release".to_owned())
    );
    assert!(rig.main_thread.is_closing());
    let late = std::thread::spawn(move || rig.main_thread.ask(|_| ()))
        .join()
        .expect("the asker did not panic");
    assert_eq!(late, Err(BridgeError::ShuttingDown));
}

#[gpui::test]
fn quit_saves_again_what_an_earlier_failed_save_left(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.settings.fail_saves();
    cx.update(|cx| {
        models(cx).settings.update(cx, |settings, cx| {
            settings.set_raw("mascot_mode", json!("off"), cx);
        });
    });
    // The save fails; the user changes nothing more.
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();
    assert_eq!(rig.settings.writes().len(), 1);
    rig.settings.heal_saves();

    cx.quit();

    assert_eq!(rig.settings.writes().len(), 2, "quit tries the save again");
}

#[gpui::test]
fn the_shutdown_hands_everything_over_once_however_often_quit_comes(cx: &mut TestAppContext) {
    let rig = rig(cx);
    cx.update(quit);
    cx.update(shutdown);
    cx.quit();
    assert_eq!(rig.shutdowns.get(), 1);
    let hand_over: Vec<String> = rig
        .fake
        .calls()
        .into_iter()
        .filter(|call| ["Clipboard::hand_off", "SingleInstance::release"].contains(&call.as_str()))
        .collect();
    assert_eq!(
        hand_over,
        ["Clipboard::hand_off", "SingleInstance::release"]
    );
}

#[gpui::test]
fn a_shutdown_before_the_state_exists_does_nothing(cx: &mut TestAppContext) {
    cx.update(shutdown);
}

// ---- the app leaves the screen before the wait -------------------

/// A window that opens like the settings window and closes however it is
/// asked to.
struct SomeWindow;

impl Render for SomeWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for SomeWindow {
    const ID: WindowId = WindowId::Settings;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Settings { section: None }).then_some(())
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }

    fn build(_: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }

    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    fn may_close(&self, _: &App) -> bool {
        false
    }

    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

/// What the app showed at the moment the gadgets were waited for.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    windows_still_shown: usize,
    tray_items_still_shown: usize,
}

#[gpui::test]
fn the_quit_hides_every_window_and_deactivates_the_tray_before_it_waits_for_the_gadgets(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx);
    let seen = Rc::new(RefCell::new(None));
    cx.update(|cx| {
        cx.set_global(crate::shell::surface::Surface::gpui());
        registry::register::<SomeWindow>(cx);
    });
    crate::shell::testing::open(OpenRequest::Settings { section: None }, cx)
        .expect("the window opens");
    cx.update(|cx| {
        crate::app::tray::install(rig.fake.main_thread().tray, cx);

        // The windows that are open count as shown until the quit closes
        // them; the observer keeps the count the wait finds.
        let windows_shown = Rc::new(Cell::new(cx.windows().len()));
        let counted = Rc::clone(&windows_shown);
        cx.on_window_closed(move |cx, _| counted.set(cx.windows().len()))
            .detach();
        let fake = rig.fake.clone();
        let found = Rc::clone(&seen);
        cx.global_mut::<AppState>().on_quit = Some(Box::new(move || {
            *found.borrow_mut() = Some(Seen {
                windows_still_shown: windows_shown.get(),
                tray_items_still_shown: 5 - fake.state().hidden_tray_items.len(),
            });
        }));
    });
    assert_eq!(cx.windows().len(), 1);

    cx.update(quit);

    assert_eq!(
        *seen.borrow(),
        Some(Seen {
            windows_still_shown: 0,
            tray_items_still_shown: 0,
        })
    );
}
