// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the view trait's constants and of the request and event
//! types a view sees.

use crate::view::{Event, OpenRequest, View, ViewInfo};
use crate::{Cmd, Subscription, ViewRequest, ui};

/// A gadget value as a view's context.
struct Calculator;

/// A view with every constant set.
struct CalcView;

impl View for CalcView {
    const NAME: &'static str = "calc";
    const TITLE: Option<&'static str> = Some("Calculator");
    const PREFIX: Option<&'static str> = Some("=");
    const RECORD_FRECENCY: bool = true;
    type Context = Calculator;
    type Msg = String;

    fn open(_context: &Calculator, _request: OpenRequest) -> Result<(Self, Cmd<String>), String> {
        Ok((CalcView, Cmd::none()))
    }

    fn update(&mut self, _context: &Calculator, _event: Event<String>) -> Cmd<String> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<String> {
        ui::status_line(ui::Line::sanitized("calc"))
    }
}

/// A view that keeps every default.
struct EntryView;

impl View for EntryView {
    const NAME: &'static str = "entry";
    type Context = Calculator;
    type Msg = String;

    fn open(_context: &Calculator, _request: OpenRequest) -> Result<(Self, Cmd<String>), String> {
        Ok((EntryView, Cmd::none()))
    }

    fn update(&mut self, _context: &Calculator, _event: Event<String>) -> Cmd<String> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<String> {
        ui::status_line(ui::Line::sanitized("entry"))
    }
}

#[test]
fn a_view_request_names_the_view_by_its_constant() {
    let request = ViewRequest::new::<CalcView>();
    assert_eq!(request.view, "calc");
    assert_eq!(request.argument, None);
    assert_eq!(request.query, None);

    let request = ViewRequest::new::<EntryView>().argument("12").query("2+2");
    assert_eq!(
        request,
        ViewRequest::named("entry").argument("12").query("2+2")
    );
}

#[test]
fn an_open_request_carries_argument_and_query() {
    let request = OpenRequest::new("6*7");
    assert_eq!(request.query, "6*7");
    assert_eq!(request.argument, None);

    let request = OpenRequest::new("").with_argument("12");
    assert_eq!(request.query, "");
    assert_eq!(request.argument.as_deref(), Some("12"));
}

#[test]
fn a_view_info_reports_the_constants_of_its_view() {
    assert_eq!(
        ViewInfo::of::<CalcView>(),
        ViewInfo::new("calc", Some("=".to_owned()), true).with_title(Some("Calculator".to_owned()))
    );
    let entry = ViewInfo::of::<EntryView>();
    assert_eq!(entry.name, "entry");
    assert_eq!(entry.title, None);
    assert_eq!(entry.prefix, None);
    assert!(!entry.record_frecency);
}

#[test]
fn a_view_is_shown_by_its_title_and_without_one_by_its_name() {
    assert_eq!(ViewInfo::of::<CalcView>().shown_name(), "Calculator");
    assert_eq!(ViewInfo::of::<EntryView>().shown_name(), "entry");
}

#[test]
fn a_view_without_subscriptions_listens_to_nothing_and_closes_quietly() {
    let (view, cmd) = EntryView::open(&Calculator, OpenRequest::new("")).expect("opens");
    assert_eq!(cmd, Cmd::none());
    assert_eq!(view.subscriptions(), Subscription::none());
    view.close(&Calculator);
}

#[test]
fn events_carry_what_the_host_reports() {
    let events: Vec<Event<String>> = vec![
        Event::Query("6*7".into()),
        Event::Selected {
            stop_key_path: Some("results".into()),
            key: Some("result".into()),
        },
        Event::Selected {
            stop_key_path: None,
            key: None,
        },
        Event::SettingChanged {
            key: "history_enabled".into(),
            value: serde_json::json!(false),
        },
        Event::Msg("copy".into()),
    ];
    let cloned = events.clone();
    assert_eq!(format!("{events:?}"), format!("{cloned:?}"));
    let Event::SettingChanged { value, .. } = &events[3] else {
        panic!("a setting change");
    };
    assert_eq!(value, &serde_json::Value::Bool(false));
}

#[test]
fn a_request_opens_for_the_launcher_unless_it_says_the_settings_page() {
    use crate::view::Surface;
    assert_eq!(OpenRequest::new("q").surface, Surface::Launcher);
    assert_eq!(Surface::default(), Surface::Launcher);
    let request = OpenRequest::new("").with_surface(Surface::Settings);
    assert_eq!(request.surface, Surface::Settings);
}
