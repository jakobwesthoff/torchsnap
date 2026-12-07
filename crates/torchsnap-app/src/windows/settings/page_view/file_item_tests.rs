// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of a page's `file` items: the row in each of its states, the file
//! panel through GPUI's simulated path prompt, and what a pick writes. The
//! page's source is a scripted one with values of its own.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{
    Context, Entity, Modifiers, Render, Subscription, TestAppContext, VisualTestContext,
    WindowHandle, div, px,
};
use serde_json::{Value, json};
use torchsnap_core::settings::page::{Item, Section, SettingsPage};

use super::super::*;

// =========================================================
// Rig
// =========================================================

/// The page's values and whether its gadget is on.
struct State {
    values: HashMap<String, Value>,
    enabled: bool,
}

/// What a call of the source answers.
enum Script<T> {
    Ready(Result<T, PortError>),
    /// Answers when the test sends the result.
    Held(oneshot::Receiver<Result<T, PortError>>),
}

#[derive(Default)]
struct Calls {
    stored: Vec<(String, PathBuf)>,
    removed: Vec<String>,
}

struct FileSource {
    state: Entity<State>,
    stores: Rc<RefCell<VecDeque<Script<PickedFile>>>>,
    removals: Rc<RefCell<VecDeque<Script<()>>>>,
    calls: Rc<RefCell<Calls>>,
}

fn answered<T: 'static>(
    script: Option<Script<T>>,
    fallback: T,
    cx: &mut App,
) -> Task<Result<T, PortError>> {
    cx.spawn(async move |_| match script {
        None => Ok(fallback),
        Some(Script::Ready(answer)) => answer,
        Some(Script::Held(receiver)) => receiver
            .await
            .unwrap_or_else(|_| Err(PortError::new("the sender went away"))),
    })
}

impl PageSource for FileSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.state.read(cx).values.get(key).cloned()
    }

    fn default_value(&self, _: &str, _: &App) -> Option<Value> {
        Some(json!(""))
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            state.values.insert(key.to_owned(), value);
            cx.notify();
        });
    }

    fn stats(&self, _: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        cx.spawn(async move |_| Err(PortError::new("no stats")))
    }

    fn run(&self, _: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        cx.spawn(async move |_| Ok(ActionOutcome::default()))
    }

    fn store_file(
        &self,
        key: &str,
        from: PathBuf,
        cx: &mut App,
    ) -> Task<Result<PickedFile, PortError>> {
        self.calls
            .borrow_mut()
            .stored
            .push((key.to_owned(), from.clone()));
        let named = PickedFile {
            name: from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: 100,
            picked_at: 1_000,
        };
        let script = self.stores.borrow_mut().pop_front();
        answered(script, named, cx)
    }

    fn remove_file(&self, key: &str, cx: &mut App) -> Task<Result<(), PortError>> {
        self.calls.borrow_mut().removed.push(key.to_owned());
        let script = self.removals.borrow_mut().pop_front();
        answered(script, (), cx)
    }

    fn enabled(&self, cx: &App) -> bool {
        self.state.read(cx).enabled
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        cx.observe(&self.state, move |_, cx| on_change(cx))
    }
}

struct Root {
    page: Option<Entity<PageView>>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(640.)).children(self.page.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    root: WindowHandle<Root>,
    state: Entity<State>,
    stores: Rc<RefCell<VecDeque<Script<PickedFile>>>>,
    removals: Rc<RefCell<VecDeque<Script<()>>>>,
    calls: Rc<RefCell<Calls>>,
}

const KEY: &str = "data-file";

fn file_item(button: Option<&str>) -> Item {
    Item::File {
        key: KEY.into(),
        label: "Dictionary file".into(),
        description: Some("The word list.".into()),
        button: button.map(str::to_owned),
        extensions: vec!["txt".into(), "gz".into()],
    }
}

fn rig(item: Item, stored: Option<Value>, cx: &mut TestAppContext) -> Rig {
    let state = cx.new(|_| State {
        values: stored
            .into_iter()
            .map(|value| (KEY.to_owned(), value))
            .collect(),
        enabled: true,
    });
    let stores = Rc::new(RefCell::new(VecDeque::new()));
    let removals = Rc::new(RefCell::new(VecDeque::new()));
    let calls = Rc::new(RefCell::new(Calls::default()));
    let source: Rc<dyn PageSource> = Rc::new(FileSource {
        state: state.clone(),
        stores: stores.clone(),
        removals: removals.clone(),
        calls: calls.clone(),
    });
    let root = cx.add_window(|_, _| Root { page: None });
    let mut visual = VisualTestContext::from_window(root.into(), cx);
    root.update(&mut visual, |root, window, cx| {
        let page = cx.new(|cx| {
            PageView::new(
                "dictionary",
                SettingsPage {
                    sections: vec![Section {
                        title: None,
                        items: vec![item],
                    }],
                },
                source,
                window,
                cx,
            )
        });
        root.page = Some(page);
        cx.notify();
    })
    .expect("the window is open");
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    Rig {
        cx: visual,
        root,
        state,
        stores,
        removals,
        calls,
    }
}

fn record(name: &str, picked_at: i64) -> Value {
    json!({ "name": name, "size": 100, "picked_at": picked_at })
}

impl Rig {
    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn has(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn page(&mut self) -> Entity<PageView> {
        self.root
            .read_with(&self.cx, |root, _| {
                root.page.clone().expect("the page is on")
            })
            .expect("the window is open")
    }

    fn text(&mut self) -> String {
        let page = self.page();
        self.cx.update(|_, cx| page.read(cx).file_text((0, 0), cx))
    }

    fn error(&mut self) -> Option<String> {
        let page = self.page();
        self.cx.update(|_, cx| page.read(cx).file_error((0, 0)))
    }

    fn copying(&mut self) -> bool {
        let page = self.page();
        self.cx.update(|_, cx| page.read(cx).is_copying((0, 0)))
    }

    fn stored_value(&mut self) -> Option<Value> {
        self.state
            .read_with(&self.cx, |state, _| state.values.get(KEY).cloned())
    }

    /// Clicks the pick button and answers the file panel with `paths`.
    fn pick(&mut self, paths: Option<Vec<&str>>) {
        self.click("file-pick-0-0");
        self.cx.simulate_path_prompt_response(move |_| {
            paths.map(|paths| paths.into_iter().map(PathBuf::from).collect())
        });
        self.cx.run_until_parked();
    }

    /// Whether a file panel is open: answers it with a cancel if so.
    fn a_panel_was_opened(&mut self) -> bool {
        let answered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.cx.simulate_path_prompt_response(|_| None);
        }));
        answered.is_ok()
    }

    fn stored_calls(&self) -> Vec<(String, PathBuf)> {
        self.calls.borrow().stored.clone()
    }

    fn leave_the_page(&mut self) {
        self.root
            .update(&mut self.cx, |root, _, cx| {
                root.page = None;
                cx.notify();
            })
            .expect("the window is open");
        self.cx.run_until_parked();
    }
}

// =========================================================
// The row
// =========================================================

#[gpui::test]
fn a_page_with_no_file_says_so_and_offers_only_the_pick(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);

    assert_eq!(rig.text(), "No file chosen");
    assert!(rig.has("file-pick-0-0"));
    assert!(!rig.has("file-remove-0-0"));
    assert!(rig.has("control-0-0"));
}

#[gpui::test]
fn the_empty_string_and_a_value_that_is_no_record_read_as_no_file(cx: &mut TestAppContext) {
    for stored in [
        json!(""),
        json!(7),
        json!("de-en.txt"),
        json!({ "size": 3 }),
    ] {
        let mut rig = rig(file_item(None), Some(stored.clone()), cx);

        assert_eq!(rig.text(), "No file chosen", "{stored}");
        assert!(!rig.has("file-remove-0-0"), "{stored}");
    }
}

#[gpui::test]
fn a_stored_record_shows_the_name_of_the_file_and_the_remove_button(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("de-en.txt", 5)), cx);

    assert_eq!(rig.text(), "de-en.txt");
    assert!(rig.has("file-pick-0-0"));
    assert!(rig.has("file-remove-0-0"));
}

// =========================================================
// Picking
// =========================================================

#[gpui::test]
fn the_pick_button_opens_a_panel_for_one_file_with_the_caption_of_the_item(
    cx: &mut TestAppContext,
) {
    for (button, caption) in [(None, "Choose File…"), (Some("Select list"), "Select list")] {
        let mut rig = rig(file_item(button), None, cx);
        rig.click("file-pick-0-0");

        let seen = Rc::new(RefCell::new(None));
        let sink = seen.clone();
        rig.cx.simulate_path_prompt_response(move |options| {
            *sink.borrow_mut() = Some((
                options.files,
                options.directories,
                options.multiple,
                options.prompt.as_ref().map(|prompt| prompt.to_string()),
            ));
            None
        });
        rig.cx.run_until_parked();

        assert_eq!(
            *seen.borrow(),
            Some((true, false, false, Some(caption.to_owned())))
        );
    }
}

#[gpui::test]
fn a_good_pick_is_copied_and_then_stored_as_a_record_of_its_name(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);

    rig.pick(Some(vec!["/d/de-en.txt"]));

    assert_eq!(
        rig.stored_calls(),
        [(KEY.to_owned(), PathBuf::from("/d/de-en.txt"))]
    );
    assert_eq!(
        rig.stored_value(),
        Some(json!({ "name": "de-en.txt", "size": 100, "picked_at": 1_000 }))
    );
    assert_eq!(rig.text(), "de-en.txt");
    assert_eq!(rig.error(), None);
    assert!(!rig.copying());
    assert!(rig.has("file-remove-0-0"));
}

#[gpui::test]
fn the_last_extension_counts_and_its_case_does_not(cx: &mut TestAppContext) {
    for name in ["de-en.txt.gz", "DE-EN.TXT", "list.Gz"] {
        let mut rig = rig(file_item(None), None, cx);

        rig.pick(Some(vec![&format!("/d/{name}")]));

        assert_eq!(rig.error(), None, "{name}");
        assert_eq!(rig.text(), name);
    }
}

#[gpui::test]
fn a_pick_with_another_extension_is_refused_under_the_row_and_changes_nothing(
    cx: &mut TestAppContext,
) {
    let mut rig = rig(file_item(None), Some(record("old.txt", 5)), cx);

    rig.pick(Some(vec!["/d/readme.md"]));

    assert!(rig.stored_calls().is_empty(), "nothing is copied");
    assert_eq!(rig.stored_value(), Some(record("old.txt", 5)));
    assert_eq!(rig.text(), "old.txt");
    assert_eq!(
        rig.error().as_deref(),
        Some("readme.md is not a .txt or .gz file.")
    );
    assert!(rig.has("file-error-0-0"), "the note shows");
}

#[gpui::test]
fn a_name_without_an_extension_is_refused_too(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);

    rig.pick(Some(vec!["/d/words"]));

    assert!(rig.stored_calls().is_empty());
    assert_eq!(
        rig.error().as_deref(),
        Some("words is not a .txt or .gz file.")
    );
}

#[gpui::test]
fn a_good_pick_after_a_refused_one_clears_the_message(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);
    rig.pick(Some(vec!["/d/readme.md"]));
    assert!(rig.error().is_some());

    rig.pick(Some(vec!["/d/de-en.txt"]));

    assert_eq!(rig.error(), None);
    assert!(!rig.has("file-error-0-0"));
}

#[gpui::test]
fn a_cancelled_panel_does_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("old.txt", 5)), cx);

    rig.pick(None);

    assert!(rig.stored_calls().is_empty());
    assert_eq!(rig.stored_value(), Some(record("old.txt", 5)));
    assert_eq!(rig.error(), None);
}

#[gpui::test]
fn an_empty_answer_of_the_panel_does_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);

    rig.pick(Some(vec![]));

    assert!(rig.stored_calls().is_empty());
    assert_eq!(rig.stored_value(), None);
}

#[gpui::test]
fn the_same_file_picked_again_changes_the_stored_value(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);
    rig.pick(Some(vec!["/d/de-en.txt"]));
    let first = rig.stored_value();

    rig.pick(Some(vec!["/d/de-en.txt"]));

    let second = rig.stored_value();
    assert_ne!(first, second);
    assert_eq!(second.expect("a record")["picked_at"], 1_001);
}

// =========================================================
// Copying
// =========================================================

#[gpui::test]
fn a_pick_shows_copying_until_the_copy_is_done_and_takes_no_second_pick(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("old.txt", 5)), cx);
    let (finish, held) = oneshot::channel();
    rig.stores.borrow_mut().push_back(Script::Held(held));

    rig.pick(Some(vec!["/d/de-en.txt"]));

    assert!(rig.copying());
    assert_eq!(rig.text(), "Copying…");
    assert_eq!(
        rig.stored_value(),
        Some(record("old.txt", 5)),
        "the old setting stays"
    );
    assert!(
        !rig.has("file-remove-0-0"),
        "no removal while the copy runs"
    );
    rig.click("file-pick-0-0");
    assert!(
        !rig.a_panel_was_opened(),
        "the button is off, so no second panel opened"
    );

    finish
        .send(Ok(PickedFile {
            name: "de-en.txt".into(),
            size: 28,
            picked_at: 2_000,
        }))
        .expect("the page waits");
    rig.cx.run_until_parked();

    assert!(!rig.copying());
    assert_eq!(
        rig.stored_value(),
        Some(json!({ "name": "de-en.txt", "size": 28, "picked_at": 2_000 }))
    );
    assert_eq!(rig.text(), "de-en.txt");
}

#[gpui::test]
fn a_copy_that_fails_keeps_the_old_file_and_says_why(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("old.txt", 5)), cx);
    rig.stores
        .borrow_mut()
        .push_back(Script::Ready(Err(PortError::new(
            "no space left on device",
        ))));

    rig.pick(Some(vec!["/d/de-en.txt"]));

    assert!(!rig.copying());
    assert_eq!(rig.stored_value(), Some(record("old.txt", 5)));
    assert_eq!(rig.text(), "old.txt");
    assert_eq!(
        rig.error().as_deref(),
        Some("The file could not be copied: no space left on device")
    );
    assert!(rig.has("file-pick-0-0"), "the user may try again");
}

#[gpui::test]
fn leaving_the_page_during_a_copy_writes_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), None, cx);
    let (finish, held) = oneshot::channel();
    rig.stores.borrow_mut().push_back(Script::Held(held));
    rig.pick(Some(vec!["/d/de-en.txt"]));
    assert!(rig.copying());

    rig.leave_the_page();
    drop(finish.send(Ok(PickedFile {
        name: "de-en.txt".into(),
        size: 1,
        picked_at: 1,
    })));
    rig.cx.run_until_parked();

    assert_eq!(rig.stored_value(), None);
}

// =========================================================
// Removing
// =========================================================

#[gpui::test]
fn remove_clears_the_setting_and_deletes_the_copy(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("de-en.txt", 5)), cx);

    rig.click("file-remove-0-0");

    assert_eq!(
        rig.stored_value(),
        Some(json!("")),
        "the default is written"
    );
    assert_eq!(rig.calls.borrow().removed, [KEY]);
    assert_eq!(rig.text(), "No file chosen");
    assert!(!rig.has("file-remove-0-0"));
    assert_eq!(rig.error(), None);
}

#[gpui::test]
fn a_copy_that_cannot_be_deleted_is_reported_but_the_setting_stays_cleared(
    cx: &mut TestAppContext,
) {
    let mut rig = rig(file_item(None), Some(record("de-en.txt", 5)), cx);
    rig.removals
        .borrow_mut()
        .push_back(Script::Ready(Err(PortError::new("permission denied"))));

    rig.click("file-remove-0-0");

    assert_eq!(rig.stored_value(), Some(json!("")));
    assert_eq!(
        rig.error().as_deref(),
        Some(
            "The file is removed from the settings, but its copy could not be deleted: permission denied"
        )
    );
}

#[gpui::test]
fn picking_again_after_a_removal_works_and_clears_an_old_message(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("de-en.txt", 5)), cx);
    rig.removals
        .borrow_mut()
        .push_back(Script::Ready(Err(PortError::new("permission denied"))));
    rig.click("file-remove-0-0");
    assert!(rig.error().is_some());

    rig.pick(Some(vec!["/d/other.gz"]));

    assert_eq!(rig.error(), None);
    assert_eq!(rig.text(), "other.gz");
}

// =========================================================
// A page that is off
// =========================================================

#[gpui::test]
fn the_buttons_of_a_page_that_is_off_do_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(file_item(None), Some(record("de-en.txt", 5)), cx);
    rig.state.update(&mut rig.cx, |state, cx| {
        state.enabled = false;
        cx.notify();
    });
    rig.cx.run_until_parked();

    rig.click("file-pick-0-0");
    assert!(!rig.a_panel_was_opened());
    rig.click("file-remove-0-0");

    assert_eq!(rig.stored_value(), Some(record("de-en.txt", 5)));
    assert!(rig.calls.borrow().removed.is_empty());
}
