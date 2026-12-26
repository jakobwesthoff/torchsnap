// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! View tests of the page renderer (architecture section 8.4), over a
//! `HostSource` on a real `SettingsModel` with a scripted store and
//! scripted stats and actions.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Focusable as _;
use gpui::{
    Context, Entity, FocusHandle, IntoElement, Modifiers, MouseButton, Render, TestAppContext,
    VisualTestContext, WeakEntity, Window, WindowHandle, div, point, px,
};
use serde_json::{Value, json};
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::page::{
    ActionStyle, ChoiceOption, Condition, Item, Link, Section, SettingsPage, Test, ValueFormat,
};

use super::*;
use crate::models::settings::SettingsModel;
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::windows::settings::sources::host::HostSource;
use crate::windows::settings::sources::host::fake::FakeHostCalls;
use torchsnap_ui::layout::section::Section as Frame;

// =========================================================
// Rig
// =========================================================

/// The root of the test window: the page view, which a test can take
/// away again to leave the page.
struct Harness {
    page: Option<Entity<PageView>>,
    /// Where focus goes when a test clicks away from a field.
    elsewhere: FocusHandle,
    /// The Escape keys that no field took and that reached the window.
    escapes: usize,
}

impl Harness {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            page: None,
            elsewhere: cx.focus_handle(),
            escapes: 0,
        }
    }
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(640.))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, _| {
                if event.keystroke.key == "escape" {
                    this.escapes += 1;
                }
            }))
            .children(self.page.clone())
            .child(div().track_focus(&self.elsewhere))
    }
}

struct Rig {
    cx: VisualTestContext,
    harness: WindowHandle<Harness>,
    view: WeakEntity<PageView>,
    settings: Entity<SettingsModel>,
    calls: Rc<FakeHostCalls>,
    links: Rc<RefCell<Vec<String>>>,
}

fn rig(sections: Vec<Section>, stored: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
    rig_scripted(|_| {}, sections, stored, cx)
}

/// A rig whose calls are scripted before the page appears and loads.
fn rig_scripted(
    script: impl FnOnce(&FakeHostCalls),
    sections: Vec<Section>,
    stored: &[(&'static str, Value)],
    cx: &mut TestAppContext,
) -> Rig {
    let store = FakeSettings::new(stored.iter().cloned());
    let settings = cx.update(|cx| {
        crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
        settings_model(store, cx)
    });
    let calls = FakeHostCalls::new();
    script(&calls);
    let links = Rc::new(RefCell::new(Vec::new()));
    let source: Rc<dyn PageSource> = Rc::new(HostSource::new(settings.clone(), calls.clone()));

    let harness = cx.add_window(|_, cx| Harness::new(cx));
    let mut visual = VisualTestContext::from_window(harness.into(), cx);
    let opened = links.clone();
    let view = harness
        .update(&mut visual, |harness, window, cx| {
            let view = cx.new(|cx| {
                PageView::new("page", SettingsPage { sections }, source, window, cx)
                    .with_link_opener(Rc::new(move |url, _| {
                        opened.borrow_mut().push(url.to_owned())
                    }))
            });
            harness.page = Some(view.clone());
            cx.notify();
            view
        })
        .expect("the window is open");
    // GPUI reports focus changes only for the active window.
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    Rig {
        cx: visual,
        harness,
        view: view.downgrade(),
        settings,
        calls,
        links,
    }
}

impl Rig {
    fn stored(&mut self, key: &str) -> Option<Value> {
        self.settings
            .read_with(&self.cx, |settings, _| settings.get_raw(key).cloned())
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn has(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    /// Reads something off the page that is still shown.
    fn shown<R>(&mut self, read: impl FnOnce(&PageView) -> R) -> R {
        self.view
            .read_with(&self.cx, |view, _| read(view))
            .expect("the page is shown")
    }

    fn field(&mut self, pos: Pos) -> Entity<TextField> {
        self.shown(|view| view.field(pos))
    }

    /// Types `text` into the field of `pos` as a person does: focus,
    /// replace the content, leave it uncommitted.
    fn type_into(&mut self, pos: Pos, text: &str) {
        let field = self.field(pos);
        self.cx.update(|window, cx| {
            let focus = field.focus_handle(cx);
            window.focus(&focus, cx);
            field.update(cx, |field, cx| field.set_text(text, window, cx));
        });
        self.redraw();
    }

    /// Draws a frame. Focus changes take effect, and blur listeners run,
    /// while a frame is drawn.
    fn redraw(&mut self) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// Moves focus away from every field, as clicking elsewhere does.
    fn blur(&mut self) {
        let elsewhere = self
            .harness
            .read_with(&self.cx, |harness, _| harness.elsewhere.clone())
            .expect("the window is open");
        self.cx.update(|window, cx| window.focus(&elsewhere, cx));
        self.redraw();
    }

    /// How many Escape keys reached the window.
    fn escapes(&mut self) -> usize {
        self.harness
            .read_with(&self.cx, |harness, _| harness.escapes)
            .expect("the window is open")
    }

    /// The border colour of the quad that covers the element `selector`
    /// names.
    fn border_of(&mut self, selector: &'static str) -> Option<gpui::Hsla> {
        let wanted = self.cx.debug_bounds(selector)?;
        self.cx.update(|window, _| {
            let scale = window.scale_factor();
            torchsnap_ui::test_support::quads::painted_quads(window)
                .iter()
                .rev()
                .find(|quad| {
                    let bounds = torchsnap_ui::test_support::ring::logical(quad.bounds, scale);
                    let near = |a: gpui::Pixels, b: gpui::Pixels| f32::from(a - b).abs() < 0.51;
                    quad.border_widths.top.0 > 0.0
                        && near(bounds.origin.x, wanted.origin.x)
                        && near(bounds.origin.y, wanted.origin.y)
                        && near(bounds.size.width, wanted.size.width)
                        && near(bounds.size.height, wanted.size.height)
                })
                .map(|quad| quad.border_color)
        })
    }

    fn problem(&mut self, pos: Pos) -> Option<String> {
        self.shown(|view| view.problem(pos))
    }

    fn text(&mut self, pos: Pos) -> String {
        let field = self.field(pos);
        field.read_with(&self.cx, |field, _| field.text().to_owned())
    }

    fn rows(&mut self, pos: Pos) -> Vec<(String, String)> {
        self.shown(|view| {
            view.stat_rows(pos)
                .into_iter()
                .map(|row| (row.label, row.value))
                .collect()
        })
    }

    fn stats_error(&mut self, pos: Pos) -> Option<String> {
        self.shown(|view| view.stats_error(pos))
    }

    fn action_error(&mut self, pos: Pos) -> Option<String> {
        self.shown(|view| view.action_error(pos))
    }

    fn action_message(&mut self, pos: Pos) -> Option<String> {
        self.shown(|view| view.action_message(pos))
    }

    fn leave_the_page(&mut self) {
        self.harness
            .update(&mut self.cx, |harness, _, cx| {
                harness.page = None;
                cx.notify();
            })
            .expect("the window is open");
        self.cx.run_until_parked();
    }
}

// =========================================================
// Item builders
// =========================================================

fn section(items: Vec<Item>) -> Section {
    Section { title: None, items }
}

fn is(key: &str, value: Value) -> Condition {
    Condition {
        key: key.to_owned(),
        test: Test::Is(value),
    }
}

fn is_not(key: &str, value: Value) -> Condition {
    Condition {
        key: key.to_owned(),
        test: Test::IsNot(value),
    }
}

fn toggle(key: &str, when: Vec<Condition>) -> Item {
    Item::Toggle {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        enabled_when: when,
    }
}

fn slider(key: &str, min: f64, max: f64, integer: bool) -> Item {
    Item::Slider {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        min,
        max,
        step: 1.0,
        integer,
        format: ValueFormat::default(),
        enabled_when: Vec::new(),
    }
}

fn number(key: &str, min: Option<f64>, max: Option<f64>, integer: bool) -> Item {
    Item::Number {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        min,
        max,
        integer,
        enabled_when: Vec::new(),
    }
}

fn text(key: &str) -> Item {
    Item::Text {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        placeholder: None,
        secret: false,
        enabled_when: Vec::new(),
    }
}

fn secret(key: &str) -> Item {
    Item::Text {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        placeholder: None,
        secret: true,
        enabled_when: Vec::new(),
    }
}

fn choice(key: &str, values: &[&str]) -> Item {
    Item::Choice {
        key: key.to_owned(),
        label: format!("{key} label"),
        description: None,
        options: values
            .iter()
            .map(|value| ChoiceOption {
                value: (*value).to_owned(),
                label: value.to_uppercase(),
            })
            .collect(),
        enabled_when: Vec::new(),
    }
}

fn stats(source: &str, refresh: bool) -> Item {
    Item::Stats {
        label: Some("Usage".to_owned()),
        source: source.to_owned(),
        refresh,
    }
}

fn action(name: &str, confirm: Option<&str>) -> Item {
    Item::Action {
        label: format!("{name} label"),
        description: None,
        action: name.to_owned(),
        style: ActionStyle::Normal,
        button: None,
        confirm: confirm.map(str::to_owned),
        enabled_when: Vec::new(),
    }
}

fn stat(label: &str, value: &str) -> StatLine {
    StatLine {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

// =========================================================
// Values
// =========================================================

#[gpui::test]
fn a_toggle_shows_its_stored_value_and_writes_a_change_at_once(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![toggle("on", vec![])])],
        &[("on", json!(false))],
        cx,
    );
    rig.click("control-0-0");
    assert_eq!(rig.stored("on"), Some(json!(true)));
    rig.click("control-0-0");
    assert_eq!(rig.stored("on"), Some(json!(false)));
}

#[gpui::test]
fn a_stored_value_of_the_wrong_type_reads_as_the_default(cx: &mut TestAppContext) {
    // A toggle holding a string reads as off, so the click turns it on.
    let mut rig = rig(
        vec![section(vec![toggle("on", vec![])])],
        &[("on", json!("yes"))],
        cx,
    );
    rig.click("control-0-0");
    assert_eq!(rig.stored("on"), Some(json!(true)));
}

#[gpui::test]
fn a_change_from_elsewhere_shows_without_a_click(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", None, None, true)])],
        &[("days", json!(5))],
        cx,
    );
    assert_eq!(rig.text((0, 0)), "5");
    rig.settings.update(&mut rig.cx, |settings, cx| {
        settings.set_raw("days", json!(9), cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.text((0, 0)), "9");
}

// =========================================================
// enabled-when
// =========================================================

#[gpui::test]
fn an_item_with_several_conditions_is_enabled_only_while_all_hold(cx: &mut TestAppContext) {
    let when = vec![is("mode", json!("full")), is_not("quiet", json!(true))];
    let mut rig = rig(
        vec![section(vec![toggle("dependent", when)])],
        &[("mode", json!("full")), ("quiet", json!(true))],
        cx,
    );
    rig.click("control-0-0");
    assert_eq!(rig.stored("dependent"), None, "one condition fails");

    rig.settings.update(&mut rig.cx, |settings, cx| {
        settings.set_raw("quiet", json!(false), cx);
    });
    rig.cx.run_until_parked();
    rig.click("control-0-0");
    assert_eq!(rig.stored("dependent"), Some(json!(true)), "all hold");

    rig.settings.update(&mut rig.cx, |settings, cx| {
        settings.set_raw("mode", json!("off"), cx);
    });
    rig.cx.run_until_parked();
    rig.click("control-0-0");
    assert_eq!(
        rig.stored("dependent"),
        Some(json!(true)),
        "the first condition fails again, so the click changes nothing"
    );
}

#[gpui::test]
fn an_action_with_a_failing_condition_does_not_run(cx: &mut TestAppContext) {
    let item = Item::Action {
        label: "Clear".to_owned(),
        description: None,
        action: "settings_clear".to_owned(),
        style: ActionStyle::Normal,
        button: None,
        confirm: None,
        enabled_when: vec![is("on", json!(true))],
    };
    let mut rig = rig(vec![section(vec![item])], &[("on", json!(false))], cx);
    rig.click("control-0-0");
    assert_eq!(rig.calls.calls(), Vec::<String>::new());
}

#[test]
fn an_action_button_says_run_unless_the_item_names_a_caption() {
    assert_eq!(action_caption(None), "Run");
    assert_eq!(action_caption(Some("Clear")), "Clear");
}

#[gpui::test]
fn an_action_with_its_own_caption_still_runs_on_a_click(cx: &mut TestAppContext) {
    let mut item = action("settings_clear", None);
    if let Item::Action { button, .. } = &mut item {
        *button = Some("Clear".to_owned());
    }
    let mut rig = rig(vec![section(vec![item])], &[], cx);
    rig.click("control-0-0");
    assert_eq!(rig.calls.calls(), ["run settings_clear"]);
}

// =========================================================
// Choice
// =========================================================

#[gpui::test]
fn up_to_four_options_are_segments_and_a_click_writes_the_value(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![choice("mode", &["off", "full", "sidekick"])])],
        &[("mode", json!("off"))],
        cx,
    );
    rig.click("segment-2");
    assert_eq!(rig.stored("mode"), Some(json!("sidekick")));
}

#[gpui::test]
fn more_than_four_options_are_a_select(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![choice("size", &["xs", "s", "m", "l", "xl"])])],
        &[("size", json!("m"))],
        cx,
    );
    assert!(!rig.has("segment-0"), "no segments");
    rig.click("select-trigger");
    rig.click("select-option-4");
    assert_eq!(rig.stored("size"), Some(json!("xl")));
}

// =========================================================
// Slider
// =========================================================

fn at(cx: &mut VisualTestContext, fraction: f32) -> gpui::Point<gpui::Pixels> {
    let track = cx
        .debug_bounds("slider-track")
        .expect("the track is laid out");
    let travel = f32::from(track.size.width) - torchsnap_ui::controls::slider::Slider::THUMB;
    point(
        track.origin.x
            + px(torchsnap_ui::controls::slider::Slider::THUMB / 2.0 + fraction * travel),
        track.center().y,
    )
}

#[gpui::test]
fn a_slider_writes_when_the_drag_ends_not_while_it_runs(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![slider("days", 0.0, 100.0, true)])],
        &[("days", json!(10))],
        cx,
    );
    let start = at(&mut rig.cx, 0.1);
    rig.cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let middle = at(&mut rig.cx, 0.5);
    rig.cx
        .simulate_mouse_move(middle, MouseButton::Left, Modifiers::none());
    assert_eq!(
        rig.stored("days"),
        Some(json!(10)),
        "nothing while dragging"
    );
    rig.cx
        .simulate_mouse_up(middle, MouseButton::Left, Modifiers::none());
    assert_eq!(rig.stored("days"), Some(json!(50)));
    assert!(
        rig.stored("days").is_some_and(|value| value.is_i64()),
        "an integer slider writes an integer"
    );
}

#[gpui::test]
fn a_slider_writes_each_key_step(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![slider("days", 0.0, 100.0, true)])],
        &[("days", json!(10))],
        cx,
    );
    let position = at(&mut rig.cx, 0.1);
    rig.cx.simulate_click(position, Modifiers::none());
    rig.cx.run_until_parked();
    assert_eq!(rig.stored("days"), Some(json!(10)), "a click on the thumb");
    rig.press("right");
    assert_eq!(rig.stored("days"), Some(json!(11)));
    rig.press("right");
    assert_eq!(rig.stored("days"), Some(json!(12)));
}

// =========================================================
// Text and number drafts
// =========================================================

#[gpui::test]
fn a_text_draft_is_written_on_enter(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    assert_eq!(rig.stored("name"), Some(json!("old")), "not while typing");
    rig.press("enter");
    assert_eq!(rig.stored("name"), Some(json!("new")));
    assert_eq!(rig.text((0, 0)), "new", "Enter is no typed character");
}

#[gpui::test]
fn a_secret_item_masks_its_field_and_a_plain_one_does_not(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![secret("token"), text("name")])],
        &[("token", json!("s3cret"))],
        cx,
    );
    let masked = |rig: &mut Rig, pos| {
        let field = rig.field(pos);
        field.read_with(&rig.cx, |field, _| field.is_masked())
    };
    assert!(masked(&mut rig, (0, 0)));
    assert!(!masked(&mut rig, (0, 1)));
    assert_eq!(rig.text((0, 0)), "s3cret", "the draft stays the real value");
    rig.type_into((0, 0), "new");
    rig.press("enter");
    assert_eq!(rig.stored("token"), Some(json!("new")));
}

#[gpui::test]
fn a_focused_text_field_draws_its_focus_ring_round_its_frame(cx: &mut TestAppContext) {
    use torchsnap_ui::focus_ring::REACH;
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_quad};

    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    keyboard_input(&mut rig.cx);
    rig.redraw();
    let (ring, radius) = ring_quad(&mut rig.cx).expect("a ring round the focused field");
    let frame = rig.cx.debug_bounds("field-frame").expect("laid out");
    let reach = px(REACH);
    assert_eq!(ring.origin, frame.origin - point(reach, reach));
    assert_eq!(ring.size, frame.size + gpui::size(reach * 2., reach * 2.));
    assert_eq!(
        radius,
        f32::from(torchsnap_ui::theme::Metrics::standard().radius_md) + REACH
    );
}

#[gpui::test]
fn a_focused_text_field_that_becomes_disabled_loses_its_ring(cx: &mut TestAppContext) {
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_quad};

    let mut item = text("name");
    if let Item::Text { enabled_when, .. } = &mut item {
        *enabled_when = vec![is("on", json!(true))];
    }
    let mut rig = rig(vec![section(vec![item])], &[("on", json!(true))], cx);
    rig.type_into((0, 0), "new");
    keyboard_input(&mut rig.cx);
    rig.redraw();
    assert!(
        ring_quad(&mut rig.cx).is_some(),
        "the enabled field has a ring"
    );

    rig.settings.update(&mut rig.cx, |settings, cx| {
        settings.set_raw("on", json!(false), cx);
    });
    rig.redraw();
    assert!(
        ring_quad(&mut rig.cx).is_none(),
        "a disabled field is not a place keys go, so it has no ring"
    );
}

#[gpui::test]
fn a_text_draft_is_written_when_the_field_loses_focus(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    rig.blur();
    assert_eq!(rig.stored("name"), Some(json!("new")));
}

#[gpui::test]
fn a_draft_is_written_when_the_page_is_left(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    rig.leave_the_page();
    assert_eq!(rig.stored("name"), Some(json!("new")));
}

#[gpui::test]
fn a_valid_number_draft_is_written_as_a_number(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "12");
    rig.press("enter");
    assert_eq!(rig.stored("days"), Some(json!(12)));
    assert_eq!(rig.problem((0, 0)), None);
}

#[gpui::test]
fn an_invalid_number_draft_shows_a_note_and_is_not_written(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "99");
    rig.press("enter");
    assert_eq!(rig.stored("days"), Some(json!(5)));
    assert_eq!(
        rig.problem((0, 0)),
        Some("Enter a number from 1 to 30.".to_owned())
    );
    assert!(rig.has("problem-0-0"), "the note is drawn under the field");

    rig.blur();
    assert_eq!(
        rig.stored("days"),
        Some(json!(5)),
        "blur does not write it either"
    );

    rig.leave_the_page();
    assert_eq!(rig.stored("days"), Some(json!(5)), "nor does leaving");
}

#[gpui::test]
fn escape_restores_the_stored_value_and_clears_the_note(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "99");
    rig.press("enter");
    assert!(rig.problem((0, 0)).is_some());
    rig.press("escape");
    assert_eq!(rig.text((0, 0)), "5");
    assert_eq!(rig.problem((0, 0)), None);
    rig.blur();
    assert_eq!(rig.stored("days"), Some(json!(5)));
}

#[gpui::test]
fn a_refused_draft_draws_the_danger_border_and_escape_clears_it(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    let palette = rig.cx.update(|_, cx| torchsnap_ui::theme::palette(cx));
    assert_eq!(rig.border_of("field-frame"), Some(palette.border_input));

    rig.type_into((0, 0), "99");
    rig.press("enter");
    assert_eq!(rig.border_of("field-frame"), Some(palette.danger));

    rig.press("escape");
    assert_eq!(rig.border_of("field-frame"), Some(palette.border_input));
}

#[gpui::test]
fn an_escape_with_nothing_to_restore_reaches_the_window(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    rig.press("escape");
    assert_eq!(rig.text((0, 0)), "old");
    assert_eq!(rig.escapes(), 0, "the draft took the key");

    rig.press("escape");
    assert_eq!(rig.escapes(), 1, "nothing left to restore");
}

#[gpui::test]
fn an_escape_with_a_modifier_keeps_the_typed_text(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![text("name")])],
        &[("name", json!("old"))],
        cx,
    );
    rig.type_into((0, 0), "new");
    for key in ["shift-escape", "cmd-escape", "ctrl-escape", "alt-escape"] {
        rig.press(key);
        assert_eq!(rig.text((0, 0)), "new", "{key}");
    }
    rig.press("escape");
    assert_eq!(rig.text((0, 0)), "old");
}

#[gpui::test]
fn a_disabled_field_takes_no_escape_either(cx: &mut TestAppContext) {
    let mut item = text("name");
    if let Item::Text { enabled_when, .. } = &mut item {
        *enabled_when = vec![is("on", json!(true))];
    }
    let mut rig = rig(
        vec![section(vec![item])],
        &[("on", json!(false)), ("name", json!("old"))],
        cx,
    );
    let field = rig.field((0, 0));
    rig.cx.update(|window, cx| {
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
    });
    rig.press("escape");
    assert_eq!(rig.escapes(), 1);
}

#[gpui::test]
fn a_settings_field_is_as_tall_as_a_small_button(cx: &mut TestAppContext) {
    let mut rig = rig(vec![section(vec![text("name")])], &[], cx);
    let frame = rig.cx.debug_bounds("field-frame").expect("laid out");
    assert_eq!(
        frame.size.height,
        torchsnap_ui::controls::Button::height(
            torchsnap_ui::prelude::ButtonSize::Small,
            &torchsnap_ui::theme::Metrics::standard()
        )
    );
    assert_eq!(f32::from(frame.size.width), super::CONTROL_WIDTH);
}

#[gpui::test]
fn typing_again_clears_the_note(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "99");
    rig.press("enter");
    rig.type_into((0, 0), "9");
    assert_eq!(rig.problem((0, 0)), None);
}

/// The table binds Cmd+Backspace in `TextField && !slot_delete`, and no
/// settings context carries `slot_delete`.
#[gpui::test]
fn cmd_backspace_deletes_to_the_start_of_a_settings_field(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "123");
    rig.press("cmd-backspace");
    assert_eq!(rig.text((0, 0)), "");
}

#[gpui::test]
fn every_text_field_binding_has_a_handler_in_a_settings_field(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![number("days", Some(1.0), Some(30.0), true)])],
        &[("days", json!(5))],
        cx,
    );
    rig.type_into((0, 0), "1");
    let field = rig.field((0, 0));
    rig.cx.update(|window, cx| {
        crate::shell::testing::assert_bindings_have_handlers(
            window,
            &field.focus_handle(cx),
            &crate::keymap::text_field_keys().bindings(gpui::OperatingSystem::Mac),
            cx,
        )
    });
}

// =========================================================
// Stats
// =========================================================

#[gpui::test]
fn stats_load_when_the_page_appears(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    let settings = cx.update(|cx| settings_model(store, cx));
    let calls = FakeHostCalls::new();
    calls.script_stats(Ok(vec![stat("Entries", "12"), stat("Oldest", "3 days")]));
    let source: Rc<dyn PageSource> = Rc::new(HostSource::new(settings, calls.clone()));
    let harness = cx.add_window(|_, cx| Harness::new(cx));
    let mut visual = VisualTestContext::from_window(harness.into(), cx);
    let view = harness
        .update(&mut visual, |harness, window, cx| {
            let page = SettingsPage {
                sections: vec![section(vec![stats("settings_stats", false)])],
            };
            let view = cx.new(|cx| PageView::new("page", page, source, window, cx));
            harness.page = Some(view.clone());
            view
        })
        .expect("the window is open");
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    assert_eq!(calls.calls(), ["stats settings_stats"]);
    let rows = view.read_with(&visual, |view, _| view.stat_rows((0, 0)));
    assert_eq!(rows, [stat("Entries", "12"), stat("Oldest", "3 days")]);
    assert!(
        visual.debug_bounds("stats-0-0").is_some(),
        "the stats tree is drawn"
    );
}

#[gpui::test]
fn refresh_loads_again_and_the_old_rows_stay_meanwhile(cx: &mut TestAppContext) {
    let mut rig = rig_scripted(
        |calls| calls.script_stats(Ok(vec![stat("Entries", "12")])),
        vec![section(vec![stats("settings_stats", true)])],
        &[],
        cx,
    );
    assert_eq!(rig.rows((0, 0)), [("Entries".to_owned(), "12".to_owned())]);
    let release = rig.calls.hold_stats();
    rig.click("refresh-0-0");
    assert!(rig.shown(|view| view.is_loading((0, 0))));
    assert_eq!(rig.rows((0, 0)), [("Entries".to_owned(), "12".to_owned())]);

    release
        .send(Ok(vec![stat("Entries", "13")]))
        .expect("the load still waits");
    rig.cx.run_until_parked();
    assert_eq!(rig.rows((0, 0)), [("Entries".to_owned(), "13".to_owned())]);
    assert_eq!(
        rig.calls.calls(),
        ["stats settings_stats", "stats settings_stats"]
    );
}

#[gpui::test]
fn a_failed_load_shows_inline_and_keeps_the_rows(cx: &mut TestAppContext) {
    let mut rig = rig_scripted(
        |calls| calls.script_stats(Ok(vec![stat("Entries", "12")])),
        vec![section(vec![stats("settings_stats", true)])],
        &[],
        cx,
    );
    rig.calls
        .script_stats(Err(PortError::new("The gadget did not answer")));
    rig.click("refresh-0-0");
    assert_eq!(
        rig.stats_error((0, 0)),
        Some("The gadget did not answer".to_owned())
    );
    assert!(rig.has("stats-error-0-0"));
    assert_eq!(rig.rows((0, 0)), [("Entries".to_owned(), "12".to_owned())]);
}

// =========================================================
// Actions
// =========================================================

#[gpui::test]
fn an_action_disables_its_button_while_it_runs(cx: &mut TestAppContext) {
    let mut rig = rig(vec![section(vec![action("settings_clear", None)])], &[], cx);
    let release = rig.calls.hold_run();
    rig.click("control-0-0");
    assert_eq!(rig.calls.calls(), ["run settings_clear"]);

    rig.click("control-0-0");
    assert_eq!(
        rig.calls.calls(),
        ["run settings_clear"],
        "a second press while it runs does nothing"
    );
    release.send(Ok(ActionOutcome::default())).expect("waiting");
    rig.cx.run_until_parked();
    rig.click("control-0-0");
    assert_eq!(rig.calls.calls().len(), 2, "enabled again once it finished");
}

#[gpui::test]
fn a_failed_action_shows_its_error_under_the_row(cx: &mut TestAppContext) {
    let mut rig = rig(vec![section(vec![action("settings_clear", None)])], &[], cx);
    rig.calls.script_run(Err(PortError::caused_by(
        "Could not clear",
        SharedError::msg("disk full"),
    )));
    rig.click("control-0-0");
    assert_eq!(
        rig.action_error((0, 0)),
        Some("Could not clear: disk full".to_owned())
    );
    assert!(rig.has("action-error-0-0"));

    // The next run starts clean.
    rig.click("control-0-0");
    assert_eq!(rig.action_error((0, 0)), None);
}

#[gpui::test]
fn a_returned_message_shows_and_fades_away(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![action("settings_refresh", None)])],
        &[],
        cx,
    );
    rig.calls.script_run(Ok(ActionOutcome {
        message: Some("Updated 42 entries".to_owned()),
    }));
    rig.click("control-0-0");
    assert_eq!(
        rig.action_message((0, 0)),
        Some("Updated 42 entries".to_owned())
    );
    assert!(rig.has("action-message-0-0"));

    rig.cx.executor().advance_clock(MESSAGE_SHOWN_DURATION);
    rig.cx.run_until_parked();
    assert!(
        rig.action_message((0, 0)).is_some(),
        "still there while it fades"
    );
    rig.cx.executor().advance_clock(MESSAGE_FADE_DURATION);
    rig.cx.run_until_parked();
    assert_eq!(rig.action_message((0, 0)), None);
}

#[gpui::test]
fn an_action_message_stands_in_the_sections_inset(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![action("settings_refresh", None)])],
        &[],
        cx,
    );
    rig.calls.script_run(Ok(ActionOutcome {
        message: Some("Updated 42 entries".to_owned()),
    }));
    rig.click("control-0-0");
    let note = rig
        .cx
        .debug_bounds("action-message-0-0")
        .expect("the message shows");
    let text = rig
        .cx
        .debug_bounds(RowNote::TEXT_SELECTOR)
        .expect("the note marks its text");
    let control = rig
        .cx
        .debug_bounds("control-0-0")
        .expect("the action's button shows");
    // The note carries no spacing, its frame does.
    assert_eq!(text.top(), note.top());
    assert_eq!(text.bottom(), note.bottom());
    assert_eq!(note.left(), px(Frame::BORDER + Frame::INSET_X));
    assert_eq!(
        text.top() - control.bottom(),
        px(Frame::INSET_Y + Frame::HAIRLINE + Frame::INSET_Y)
    );
}

#[gpui::test]
fn a_stats_tree_stands_in_the_rows_inset(cx: &mut TestAppContext) {
    let mut rig = rig_scripted(
        |calls| calls.script_stats(Ok(vec![stat("Entries", "12"), stat("Oldest", "3 days")])),
        vec![section(vec![stats("settings_stats", true)])],
        &[],
        cx,
    );
    let tree = rig.cx.debug_bounds("stats-0-0").expect("the tree is drawn");
    let refresh = rig
        .cx
        .debug_bounds("refresh-0-0")
        .expect("the header row has its button");
    assert_eq!(tree.left(), px(Frame::BORDER + Frame::INSET_X));
    assert_eq!(
        tree.right(),
        refresh.right(),
        "the facts end where the header row's control ends"
    );
    assert_eq!(
        tree.top() - refresh.bottom(),
        px(Frame::INSET_Y + Frame::HAIRLINE + Frame::INSET_Y),
        "the tree is a child of its own, below the header row"
    );
}

#[gpui::test]
fn with_reduce_motion_a_message_goes_without_fading(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![action("settings_refresh", None)])],
        &[],
        cx,
    );
    rig.cx
        .update(|_, cx| torchsnap_ui::theme::Theme::set_reduce_motion(true, cx));
    rig.calls.script_run(Ok(ActionOutcome {
        message: Some("Updated 42 entries".to_owned()),
    }));
    rig.click("control-0-0");
    rig.cx.executor().advance_clock(MESSAGE_SHOWN_DURATION);
    rig.cx.run_until_parked();
    assert_eq!(rig.action_message((0, 0)), None);
}

#[gpui::test]
fn stats_load_again_after_every_action(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![
            stats("settings_stats", false),
            action("settings_clear", None),
        ])],
        &[],
        cx,
    );
    assert_eq!(rig.calls.calls(), ["stats settings_stats"]);
    rig.click("control-0-1");
    assert_eq!(
        rig.calls.calls(),
        [
            "stats settings_stats",
            "run settings_clear",
            "stats settings_stats"
        ]
    );

    rig.calls.script_run(Err(PortError::new("It failed")));
    rig.click("control-0-1");
    assert_eq!(
        rig.calls.calls().len(),
        5,
        "a failed action reloads the stats as well"
    );
}

#[gpui::test]
fn a_confirm_action_runs_only_after_the_second_press(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![action("settings_clear", Some("Delete all?"))])],
        &[],
        cx,
    );
    rig.click("confirm-arm");
    assert_eq!(
        rig.calls.calls(),
        Vec::<String>::new(),
        "the first press asks"
    );
    rig.click("confirm-yes");
    assert_eq!(rig.calls.calls(), ["run settings_clear"]);
}

// =========================================================
// Shortcuts
// =========================================================

fn shortcut(key: &str) -> Item {
    Item::Shortcut {
        key: key.to_owned(),
        label: "Open history".to_owned(),
        description: None,
    }
}

#[gpui::test]
fn a_shortcut_item_is_drawn_by_the_renderer_the_page_was_given(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    let settings = cx.update(|cx| settings_model(store, cx));
    let source: Rc<dyn PageSource> = Rc::new(HostSource::new(settings, FakeHostCalls::new()));
    let drawn = Rc::new(RefCell::new(Vec::new()));
    let log = drawn.clone();
    let harness = cx.add_window(|_, cx| Harness::new(cx));
    let mut visual = VisualTestContext::from_window(harness.into(), cx);
    harness
        .update(&mut visual, |harness, window, cx| {
            let page = SettingsPage {
                sections: vec![section(vec![shortcut("shortcut.open-history")])],
            };
            harness.page = Some(cx.new(|cx| {
                PageView::new("page", page, source, window, cx).with_shortcut_renderer(Rc::new(
                    move |item, _, _| {
                        log.borrow_mut()
                            .push(item.key().unwrap_or_default().to_owned());
                        div()
                            .debug_selector(|| "recorder".into())
                            .into_any_element()
                    },
                ))
            }));
            cx.notify();
        })
        .expect("the window is open");
    visual.run_until_parked();
    assert_eq!(*drawn.borrow(), ["shortcut.open-history"]);
    assert!(visual.debug_bounds("recorder").is_some());
}

#[gpui::test]
fn without_a_renderer_a_shortcut_item_shows_its_stored_accelerator(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![shortcut("shortcut.open-history")])],
        &[("shortcut.open-history", json!("CmdOrCtrl+Shift+V"))],
        cx,
    );
    assert!(rig.has("control-0-0"), "the row is drawn with its control");
}

// =========================================================
// Notes
// =========================================================

#[gpui::test]
fn a_note_link_opens_its_url(cx: &mut TestAppContext) {
    let note = Item::Note {
        text: "Lists come from the project.".to_owned(),
        link: Some(Link {
            label: "Project page".to_owned(),
            url: "https://example.com/bangs".to_owned(),
        }),
    };
    let mut rig = rig(vec![section(vec![note])], &[], cx);
    rig.click("note-link-0-0");
    assert_eq!(*rig.links.borrow(), ["https://example.com/bangs"]);
}

// =========================================================
// Keyboard
// =========================================================

fn one_of_every_control() -> Vec<Section> {
    let note = Item::Note {
        text: "Lists come from the project.".to_owned(),
        link: Some(Link {
            label: "Project page".to_owned(),
            url: "https://example.com/bangs".to_owned(),
        }),
    };
    vec![section(vec![
        toggle("on", vec![]),
        slider("size", 0.0, 10.0, true),
        number("days", None, None, true),
        text("name"),
        secret("token"),
        choice("mode", &["a", "b"]),
        action("clean", None),
        action("wipe", Some("Really?")),
        note,
    ])]
}

#[gpui::test]
fn tab_reaches_every_control_of_a_page_once_and_walks_back_the_same_way(cx: &mut TestAppContext) {
    let mut rig = rig(one_of_every_control(), &[], cx);
    let forward = crate::shell::testing::tab_order(&mut rig.cx, true);
    // Toggle, slider, number, text, secret, the choice (one stop for the
    // whole group), both actions and the note's link.
    assert_eq!(forward.len(), 9);
    let mut backward = crate::shell::testing::tab_order(&mut rig.cx, false);
    backward.reverse();
    assert_eq!(forward, backward);
}

#[gpui::test]
fn a_control_whose_condition_fails_is_no_tab_stop(cx: &mut TestAppContext) {
    let mut rig = rig(
        vec![section(vec![
            toggle("on", vec![]),
            toggle("dependent", vec![is("mode", json!("full"))]),
            text("name"),
        ])],
        &[],
        cx,
    );
    assert_eq!(crate::shell::testing::tab_order(&mut rig.cx, true).len(), 2);
}

// =========================================================
// Leaving the page
// =========================================================

#[gpui::test]
fn leaving_the_page_cancels_a_load_that_is_still_running(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    let settings = cx.update(|cx| settings_model(store, cx));
    let calls = FakeHostCalls::new();
    let release = calls.hold_stats();
    let source: Rc<dyn PageSource> = Rc::new(HostSource::new(settings, calls));
    let harness = cx.add_window(|_, cx| Harness::new(cx));
    let mut visual = VisualTestContext::from_window(harness.into(), cx);
    harness
        .update(&mut visual, |harness, window, cx| {
            let page = SettingsPage {
                sections: vec![section(vec![stats("settings_stats", false)])],
            };
            harness.page = Some(cx.new(|cx| PageView::new("page", page, source, window, cx)));
        })
        .expect("the window is open");
    visual.run_until_parked();
    assert!(!release.is_canceled(), "the load waits");

    harness
        .update(&mut visual, |harness, _, cx| {
            harness.page = None;
            cx.notify();
        })
        .expect("the window is open");
    visual.run_until_parked();
    assert!(release.is_canceled(), "the load's task was dropped");
}

#[gpui::test]
fn the_view_is_released_when_the_page_is_left(cx: &mut TestAppContext) {
    let mut rig = rig(vec![section(vec![toggle("on", vec![])])], &[], cx);
    let weak = rig.view.clone();
    rig.leave_the_page();
    weak.assert_released();
}

// =========================================================
// The system's link opener
// =========================================================

/// Starts `open_in_system` over a platform whose opener is `opener`.
fn open_in_system_over(opener: Arc<dyn torchsnap_platform::Opener>, cx: &mut TestAppContext) {
    let mut platform = torchsnap_platform::fake::Fake::new().platform();
    platform.opener = opener;
    cx.update(|cx| {
        cx.set_global(AppState::new(platform));
        crate::test_support::app::on_core(cx);
        open_in_system("https://torchsnap.app/docs", cx);
    });
}

#[gpui::test]
async fn a_link_reaches_the_system_opener_off_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(false);

    open_in_system_over(probe, cx);
    let thread = seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert_ne!(thread, std::thread::current().id());
}

#[gpui::test]
async fn a_panicking_system_opener_does_not_reach_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(true);

    open_in_system_over(probe, cx);
    seen.next().await.expect("the opener ran");
    cx.run_until_parked();
}
