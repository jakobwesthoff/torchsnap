// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use gpui::{App, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;
use torchsnap_base::settings::page::{ActionStyle, Item, Section as PageSection, SettingsPage};
use torchsnap_platform::Platform;

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::gadgets::GadgetDescription;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model, gadgets_model_on};
use crate::test_support::gate::Gate;
use crate::test_support::pools::PrivatePool;
use crate::test_support::settings::{FakeSettings, settings_model};

/// The app state over fakes, with `app-torchsnap-calculator` declaring a page of
/// one switch, a stats block and an action, and `app-torchsnap-bangs` declaring none.
fn app(cx: &mut TestAppContext) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
    app_with(gadgets_model, cx)
}

/// [`app`] with the gadgets model that `model` builds over the fake.
fn app_with(
    model: impl FnOnce(Arc<FakeGadgets>, Entity<SettingsModel>, &mut App) -> Entity<GadgetsModel>,
    cx: &mut TestAppContext,
) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
    let page = SettingsPage {
        sections: vec![PageSection {
            title: None,
            items: vec![
                Item::Toggle {
                    key: "scientific".to_owned(),
                    label: "Scientific mode".to_owned(),
                    description: None,
                    enabled_when: Vec::new(),
                },
                Item::Stats {
                    label: None,
                    source: "settings_stats".to_owned(),
                    refresh: false,
                },
                Item::Action {
                    label: "History".to_owned(),
                    description: None,
                    action: "settings_clear".to_owned(),
                    style: ActionStyle::Normal,
                    button: None,
                    confirm: None,
                    enabled_when: Vec::new(),
                },
            ],
        }],
    };
    let declaring = GadgetDescription {
        settings_page: Some(page),
        ..bundled("app-torchsnap-calculator", "Calculator")
    };
    let fake = FakeGadgets::new(vec![declaring, bundled("app-torchsnap-bangs", "Bangs")]);
    let store = FakeSettings::new([]);
    cx.update(|cx| {
        let settings = settings_model(store.clone(), cx);
        let gadgets = model(fake.clone(), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(Platform::unsupported());
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        crate::test_support::app::on_core(cx);
        crate::test_support::maintenance::install_stores(cx);
        super::super::init(cx);
    });
    (store, fake)
}

fn open_at(
    cx: &mut TestAppContext,
    section: &str,
) -> (gpui::WindowHandle<Settings>, VisualTestContext) {
    let request = OpenRequest::Settings {
        section: Some(section.to_owned()),
    };
    crate::shell::testing::open(request, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    (handle, visual)
}

#[gpui::test]
fn a_gadget_that_declares_a_page_shows_it(cx: &mut TestAppContext) {
    let (store, _) = app(cx);
    let (_, mut cx) = open_at(cx, "app-torchsnap-calculator");
    let bounds = cx
        .debug_bounds("control-0-0")
        .expect("the declared switch is drawn");
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
    // The settings model holds the value at once; the store gets it
    // after the quiet period.
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();
    assert_eq!(
        store.stored("gadgets.app-torchsnap-calculator.scientific"),
        Some(json!(true))
    );
}

#[gpui::test]
fn the_host_pages_show_their_declared_pages(cx: &mut TestAppContext) {
    app(cx);
    // The first control of each page that has one, and the refresh
    // button of the statistics block where there is one.
    for (section, selector) in [
        ("appearance", "segment-0"),
        ("frecency", "refresh-1-0"),
        ("website-metadata", "refresh-2-0"),
    ] {
        let (_, mut visual) = open_at(cx, section);
        assert!(
            visual.debug_bounds(selector).is_some(),
            "{section} shows {selector}"
        );
    }
}

#[gpui::test]
fn the_developer_page_opens_by_its_id(cx: &mut TestAppContext) {
    app(cx);
    let (_, mut visual) = open_at(cx, "developer");
    assert!(visual.debug_bounds("developer-log-level").is_some());
    assert!(visual.debug_bounds("developer-control-api").is_some());
}

#[gpui::test]
fn a_gadget_without_a_page_keeps_the_placeholder(cx: &mut TestAppContext) {
    app(cx);
    let (_, mut cx) = open_at(cx, "app-torchsnap-bangs");
    assert!(cx.debug_bounds("control-0-0").is_none());
}

/// The one thread of the pool is busy, so the load waits in the queue, and
/// what leaving the page cancels never reaches the gadget.
#[gpui::test]
fn leaving_the_page_cancels_what_it_started(cx: &mut TestAppContext) {
    let pool = PrivatePool::new(1);
    let (gate, arrivals) = Gate::new();
    let busy = gate.clone();
    let _held = pool.pool().spawn(move || busy.pass()).expect("room for it");
    arrivals.wait(1);
    let (_, gadgets) = app_with(
        |fake, settings, cx| gadgets_model_on(fake, settings, pool.blocking(), cx),
        cx,
    );
    let (handle, mut cx) = open_at(cx, "app-torchsnap-calculator");
    assert_eq!(pool.pool().pending(), 2, "the stats load waits");

    handle
        .update(&mut cx, |settings, _, cx| {
            settings.select(Destination::Frecency, cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
    // Window state that no frame used is dropped when the frame ends.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert_eq!(
        pool.pool().pending(),
        1,
        "the page's view went with the page"
    );
    gate.open();
    pool.wait_idle();
    let calls = gadgets.calls();
    assert!(
        !calls.iter().any(|call| call.starts_with("stats")),
        "{calls:?}"
    );
}

/// The pool's one thread is busy until the page is gone, so the action
/// still waits in the queue when its page closes.
#[gpui::test]
fn an_action_runs_although_its_page_closed_before_a_thread_took_it(cx: &mut TestAppContext) {
    // The answer comes from the pool's thread.
    cx.executor().allow_parking();
    let pool = PrivatePool::new(1);
    let (gate, arrivals) = Gate::new();
    let busy = gate.clone();
    let _held = pool.pool().spawn(move || busy.pass()).expect("room for it");
    arrivals.wait(1);
    let (_, gadgets) = app_with(
        |fake, settings, cx| gadgets_model_on(fake, settings, pool.blocking(), cx),
        cx,
    );
    let (handle, mut cx) = open_at(cx, "app-torchsnap-calculator");
    let button = cx
        .debug_bounds("control-0-2")
        .expect("the action has its button");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();

    cx.update(|_, cx| cx.defer(|cx| _ = registry::close(WindowId::Settings, cx)));
    cx.run_until_parked();
    assert!(
        handle.update(&mut cx, |_, _, _| ()).is_err(),
        "the window is closed"
    );
    gate.open();
    pool.wait_idle();

    let calls = gadgets.calls();
    assert!(
        calls.contains(&"settings_action app-torchsnap-calculator settings_clear".to_owned()),
        "{calls:?}"
    );
}
