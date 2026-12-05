// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drive one of a gadget's views the way the host does.
//!
//! [`open`] opens a session of a view on a started gadget and returns
//! the handle that sends it events. Every call checks what the host would
//! check: the tree passes the validator with the host's caps without a
//! repair (unless the test allows repairs), and every effect is one the
//! host honours for the event that caused it. A test fails when either
//! does not hold, with the reason.

use std::marker::PhantomData;

use serde_json::Value as Json;
use torchsnap_gadget_ui::ui::{
    self, Caps, ValidCollection, ValidItem, ValidPane, ValidSlot, ValidView,
};
use torchsnap_gadget_ui::window::DEFAULT_COUNT;
use torchsnap_gadget_ui::{Cmd, Effect, Icon, OpenRequest, Slot, Sub, View};

use super::driver::{
    TestGadget, check_repairs, drive_until_idle, fail_on_drops, fail_on_unknown_views,
};
use super::state;
use crate::Gadget;
use crate::runtime::{self, Entry};
use crate::torchsnap::gadget::ui_types as wit;
use crate::views::{self, Answer};

/// What caused a view call, which decides the effects the host honours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// The user opened the view.
    Open,
    /// The user typed.
    Query,
    /// The user ran an action.
    Action,
    /// The user moved the selection.
    Select,
    /// A timer, a `notify` or a setting change: no user event.
    Background,
}

impl Cause {
    fn name(self) -> &'static str {
        match self {
            Cause::Open => "user open",
            Cause::Query => "query change",
            Cause::Action => "user action",
            Cause::Select => "selection change",
            Cause::Background => "timer, notify or setting change",
        }
    }
}

/// Whether the host honours `effect` in a view call caused by `cause`.
/// Opening Settings needs an answer to what the user typed or ran; a call
/// without a user event can only show a message or go back.
fn honoured(cause: Cause, effect: &Effect) -> bool {
    if matches!(
        effect,
        Effect::RefreshSearch | Effect::ReportProblem(_) | Effect::ClearProblem
    ) {
        return true;
    }
    match cause {
        Cause::Open | Cause::Query | Cause::Action => true,
        Cause::Select => !matches!(effect, Effect::OpenSettings),
        Cause::Background => matches!(effect, Effect::ShowMessage(_) | Effect::Close),
    }
}

/// An open session of the view `V`. It holds what the host holds: the
/// last tree, the window of the collection it asks for and the key it has
/// selected.
pub struct TestSession<V: View> {
    id: u64,
    tree: ValidView<Icon>,
    /// What the host acts on from the open.
    opened: Vec<Effect>,
    /// The first item and the number of items the host asks for.
    window: (u32, u32),
    selected: Option<String>,
    /// The image keys and byte counts the last call sent.
    images: Vec<(String, usize)>,
    view: PhantomData<fn() -> V>,
}

/// Open the view `V` on the started gadget, as the user would by typing
/// its prefix or running an action that opens it. `Err` is the text the
/// view's `open` refused with. The fakes stay as they are.
pub fn open<V>(
    _gadget: &TestGadget<V::Context>,
    request: OpenRequest,
) -> Result<TestSession<V>, String>
where
    V: View,
    V::Context: Gadget,
{
    let listed = state::with(|s| s.views.iter().any(|name| name == V::NAME));
    assert!(
        listed,
        "the view {} is not one of the gadget's views: list it in define_gadget!(.., views: [..])",
        V::NAME
    );
    let id = state::with(|s| {
        s.next_session += 1;
        s.next_session
    });
    let answer = views::open::<V::Context, V>(id, request, None)?;
    let mut session = TestSession {
        id,
        tree: placeholder(),
        opened: Vec::new(),
        window: (0, DEFAULT_COUNT),
        selected: None,
        images: Vec::new(),
        view: PhantomData,
    };
    let opened_without_tree = answer.tree.is_none();
    session.opened = session.check(Cause::Open, answer).into_effects();
    assert!(
        !opened_without_tree,
        "the view {} opened without a tree",
        V::NAME
    );
    Ok(session)
}

/// The tree of a session before its first one arrived.
fn placeholder() -> ValidView<Icon> {
    let node: ui::Node<torchsnap_gadget_ui::Never> = ui::vstack().into();
    node.validate_view_with(|never| match *never {})
        .expect("an empty stack is a view")
        .value
}

impl<V> TestSession<V>
where
    V: View,
    V::Context: Gadget,
{
    /// The effects of the view's `open` that the host acts on.
    pub fn open_effects(&self) -> &[Effect] {
        &self.opened
    }

    /// The id the host would know the session by.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Type `text` after the view's prefix: a `query-changed` event.
    pub fn query(&mut self, text: &str) -> Cmd<V::Msg> {
        self.call(Cause::Query, wit::Event::QueryChanged(text.to_owned()))
    }

    /// Run the action in `slot` of the stop `key` (the inline or an item)
    /// as the user would.
    pub fn run_slot(&mut self, key: &str, slot: Slot) -> Cmd<V::Msg> {
        let actions = if let Some(inline) = self.tree.inline().filter(|inline| inline.key() == key)
        {
            inline.actions().clone()
        } else if let Some(item) = self.items().iter().find(|item| item.key() == key) {
            item.actions().clone()
        } else {
            panic!("the view shows no stop with the key {key:?}");
        };
        let Some((_, action)) = actions.iter().find(|(filled, _)| *filled == slot) else {
            panic!("the stop {key:?} has no {slot:?} action");
        };
        let command = action.command.clone();
        self.call(Cause::Action, wit::Event::Action(command))
    }

    /// Deliver `message` as an action the user ran, without a stop: for
    /// a message the view's own tree does not carry.
    pub fn send(&mut self, message: V::Msg) -> Cmd<V::Msg> {
        let command = crate::data::encode(&message).expect("the message encodes");
        self.call(Cause::Action, wit::Event::Action(command))
    }

    /// Run the primary action of the list's empty state.
    pub fn run_empty(&mut self) -> Cmd<V::Msg> {
        let command = self
            .tree
            .collection()
            .and_then(|collection| collection.empty())
            .and_then(|empty| empty.action())
            .map(|action| action.command.clone())
            .unwrap_or_else(|| panic!("the view's empty state has no action"));
        self.call(Cause::Action, wit::Event::Action(command))
    }

    /// The selection came to rest on `key`, or on nothing. Later calls
    /// carry the key as the host's selection.
    pub fn select(&mut self, key: Option<&str>) -> Cmd<V::Msg> {
        self.selected = key.map(str::to_owned);
        self.call(
            Cause::Select,
            wit::Event::SelectionChanged(key.map(str::to_owned)),
        )
    }

    /// Scroll the collection: the host asks for `count` items from
    /// `start` in a call without events, as it does when the user scrolls
    /// near the edge of what it holds.
    pub fn scroll_to(&mut self, start: u32, count: u32) -> Cmd<V::Msg> {
        self.window = (start, count);
        self.call_with(Cause::Background, Vec::new())
    }

    /// Fire the view's timer `key`.
    pub fn tick(&mut self, key: &str) -> Cmd<V::Msg> {
        self.call(Cause::Background, wit::Event::Tick(key.to_owned()))
    }

    /// Deliver `message` as a `notify` of this view would.
    pub fn notify(&mut self, message: &V::Msg) -> Cmd<V::Msg> {
        let envelope = serde_json::json!({
            "view": V::NAME,
            "message": serde_json::to_value(message).expect("the message encodes"),
        });
        self.call(Cause::Background, wit::Event::Message(envelope.to_string()))
    }

    /// The gadget's setting `key` changed to `value`.
    pub fn setting(&mut self, key: &str, value: Json) -> Cmd<V::Msg> {
        self.call(
            Cause::Background,
            wit::Event::SettingChanged(wit::SettingChange {
                key: key.to_owned(),
                value: value.to_string(),
            }),
        )
    }

    /// End the session, as Escape or a dismiss does.
    pub fn close(self) {
        views::close::<V::Context, V>(self.id);
    }

    /// The last tree the view sent, as the host validated it.
    pub fn tree(&self) -> &ValidView<Icon> {
        &self.tree
    }

    /// The view's collection in the last tree: its total, the window it
    /// carries and the indices it answers.
    pub fn collection(&self) -> Option<&ValidCollection<Icon>> {
        self.tree.collection()
    }

    /// The keys and byte counts of the images the last call sent, in the
    /// order sent.
    pub fn images(&self) -> &[(String, usize)] {
        &self.images
    }

    /// The key of the item the detail pane shows, `None` without a split
    /// or while the pane shows the host's placeholder.
    pub fn detail(&self) -> Option<&str> {
        match self.tree.split()?.second() {
            ValidPane::Detail(detail) => detail.for_key(),
            _ => None,
        }
    }

    /// Every place of the view's list in the gadget's order, an inert slot
    /// where the host could not use the gadget's item.
    pub fn slots(&self) -> &[ValidSlot<Icon>] {
        self.tree
            .collection()
            .map(|collection| collection.items())
            .unwrap_or_default()
    }

    /// The items of the view's list the host can show, in the gadget's
    /// order, without the inert slots.
    pub fn items(&self) -> Vec<&ValidItem<Icon>> {
        self.slots().iter().filter_map(ValidSlot::item).collect()
    }

    pub fn item_keys(&self) -> Vec<&str> {
        self.items().into_iter().map(ValidItem::key).collect()
    }

    pub fn item_titles(&self) -> Vec<&str> {
        self.items().into_iter().map(ValidItem::title).collect()
    }

    /// The selection stops as a screen reader meets them, one line each:
    /// the inline first, then the list's items, or its empty state.
    pub fn outline(&self) -> Vec<String> {
        let mut stops = Vec::new();
        if let Some(inline) = self.tree.inline() {
            stops.push(inline.title().to_owned());
        }
        for slot in self.slots() {
            stops.push(match slot.item() {
                Some(item) => match item.subtitle() {
                    Some(subtitle) => format!("{}, {subtitle}", item.title()),
                    None => item.title().to_owned(),
                },
                None => "Item not shown".to_owned(),
            });
        }
        if self.slots().is_empty()
            && let Some(empty) = self.tree.collection().and_then(|c| c.empty())
        {
            stops.push(match empty.description() {
                Some(description) => format!("{}, {description}", empty.title()),
                None => empty.title().to_owned(),
            });
        }
        let total = stops.len();
        stops
            .into_iter()
            .enumerate()
            .map(|(position, name)| format!("option \"{name}\" {} of {total}", position + 1))
            .collect()
    }

    /// What the view listens to now.
    pub fn subscriptions(&self) -> Sub<V::Msg> {
        views::subscriptions_of::<V>(self.id)
            .unwrap_or_else(|| panic!("the session {} is not open", self.id))
    }

    fn call(&mut self, cause: Cause, event: wit::Event) -> Cmd<V::Msg> {
        self.call_with(cause, vec![event])
    }

    fn call_with(&mut self, cause: Cause, events: Vec<wit::Event>) -> Cmd<V::Msg> {
        let state = wit::HostState {
            resend: false,
            collection: Some(wit::CollectionState {
                start: self.window.0,
                count: self.window.1,
                selected: self.selected.clone(),
                props: Vec::new(),
            }),
            props: Vec::new(),
        };
        let answer = views::update::<V::Context, V>(self.id, events, &state)
            .unwrap_or_else(|why| panic!("the call did not reach the view: {why}"));
        self.check(cause, answer)
    }

    /// What the host checks of an answer, and the effects it acts on. A
    /// `to_gadget` asks for a gadget-scope call next, which runs the tasks
    /// it started; their effects follow.
    fn check(&mut self, cause: Cause, answer: Answer) -> Cmd<V::Msg> {
        self.images = answer
            .images
            .iter()
            .map(|(key, bytes)| (key.clone(), bytes.len()))
            .collect();
        assert!(
            !answer.unscoped,
            "the view {} built a long list outside its view, so it never gets the launcher's \
             window: turn the list into a node inside view()",
            V::NAME
        );
        assert!(
            answer.dropped_tasks.is_empty(),
            "the view {} asked for the tasks {:?}, which a view cannot run: start them in the \
             gadget through to_gadget",
            V::NAME,
            answer.dropped_tasks
        );
        if let Some(wire) = &answer.tree {
            match ui::validate_view(wire, &Caps::HOST) {
                Ok(checked) => {
                    check_repairs(
                        &format!("the tree of the view {}", V::NAME),
                        &checked.diagnostics,
                        checked.omitted,
                    );
                    let inert = checked.value.collection().map_or(0, |collection| {
                        collection
                            .items()
                            .iter()
                            .filter(|slot| slot.item().is_none())
                            .count()
                    });
                    assert!(
                        inert == 0 || state::with(|s| s.allow_inert),
                        "the tree of the view {} holds an inert slot ({inert} in all); a test \
                         about one allows it with Fakes::current().allow_inert_slots(true)",
                        V::NAME
                    );
                    self.tree = checked.value;
                }
                Err(refusal) => panic!(
                    "the host refuses the tree of the view {} ({:?}): {refusal}",
                    V::NAME,
                    refusal.kind
                ),
            }
        }
        for effect in &answer.effects {
            assert!(
                honoured(cause, effect),
                "the host drops the {} effect of the view {} after a {}",
                effect.name(),
                V::NAME,
                cause.name()
            );
        }
        let mut effects = answer.effects;
        if answer.wake_gadget {
            let driven = drive_until_idle::<V::Context>(Entry::Unstamped);
            fail_on_drops(&driven.dropped);
            runtime::end_of_call::<V::Context>();
            effects.extend(driven.effects);
        }
        fail_on_unknown_views(&effects);
        Cmd::from_effects(effects)
    }
}
