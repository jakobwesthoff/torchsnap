// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, OpenRequest, Sub, View, ui};

use super::*;
use crate::clipboard::ClipFormat;
use crate::images::ImageFormat;
use crate::test_support::without_views;
use crate::testing::{self, ClipboardCopy, TestGadget};
use crate::{Gadget, GadgetEvent, StartContext, effects, time};

/// The signature alone, which is what the clipboard reads of a PNG here.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// What the gadget does when it hears of a copy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Mode {
    #[default]
    Take,
    /// Take nothing.
    Ignore,
    /// Start a task that asks for the copies a second later.
    AskLater,
    /// Take the copy and leave the reading to a task.
    Own,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Behave(Mode),
    Say(String),
}

#[derive(Default)]
struct Listener {
    mode: Mode,
}

/// A change in one line: each format with its content, then the marks.
fn describe(change: ClipboardChange) -> String {
    let mut text = String::new();
    for item in &change.contents {
        let content = match item.format() {
            ClipFormat::Files => item.read_paths().expect("paths").join(","),
            ClipFormat::Image(_) => format!("{} bytes", item.content().size_bytes()),
            _ => item.read_text(100).expect("text"),
        };
        text.push_str(&format!("{:?}={content};", item.format()));
    }
    format!(
        "{text}{}{}{}",
        if change.transient { "transient;" } else { "" },
        if change.auto_generated { "auto;" } else { "" },
        change.source_app.unwrap_or_default(),
    )
}

fn taken() -> String {
    waiting_changes()
        .map(describe)
        .collect::<Vec<_>>()
        .join("|")
}

impl Gadget for Listener {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Listener::default(), Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Behave(mode)) => {
                self.mode = mode;
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Say(text)) => Cmd::report_problem(text),
            GadgetEvent::ClipboardChanged => match self.mode {
                Mode::Take => Cmd::report_problem(taken()),
                Mode::Ignore => Cmd::none(),
                Mode::AskLater => Cmd::task("ask", async {
                    let _ = time::sleep(Duration::from_secs(1)).await;
                    Msg::Say(format!("late: {}", taken()))
                }),
                Mode::Own => {
                    let change = waiting_changes().next().expect("a copy waits");
                    Cmd::task("read", async move {
                        let _ = time::sleep(Duration::from_secs(1)).await;
                        Msg::Say(describe(change))
                    })
                }
            },
            _ => Cmd::none(),
        }
    }

    fn subscriptions(&self) -> Vec<Sub<Msg>> {
        vec![Sub::clipboard()]
    }
}

without_views!(Listener);

without_views!(Deaf);

/// A gadget that does not subscribe.
struct Deaf;

impl Gadget for Deaf {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Deaf, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::report_problem("called")
    }
}

/// A view that subscribes to what only the gadget hears.
struct Peeking;

impl View for Peeking {
    const NAME: &'static str = "peeking";
    type Context = Viewed;
    type Msg = ();

    fn open(_context: &Viewed, _request: OpenRequest) -> Result<(Self, Cmd<()>), String> {
        Ok((Peeking, Cmd::none()))
    }

    fn update(&mut self, _context: &Viewed, _event: torchsnap_gadget_ui::Event<()>) -> Cmd<()> {
        Cmd::none()
    }

    fn view(&self) -> torchsnap_gadget_ui::ui::Primitive<()> {
        ui::status_line(ui::Line::sanitized("peeking"))
    }

    fn subscriptions(&self) -> Vec<Sub<()>> {
        vec![Sub::clipboard()]
    }
}

struct Viewed;

impl Gadget for Viewed {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((Viewed, Cmd::none()))
    }
}

crate::wire_gadget!(PeekingWiring for Viewed, views: [Peeking]);

fn listener() -> TestGadget<Listener> {
    testing::fakes();
    testing::start_with::<Listener>(|_| {}).expect("starts")
}

fn text(text: &str) -> ClipboardCopy {
    ClipboardCopy {
        text: Some(text.to_owned()),
        ..ClipboardCopy::default()
    }
}

fn said(cmd: &Cmd<Msg>) -> Vec<String> {
    cmd.effects()
        .iter()
        .filter_map(|effect| match effect {
            Effect::ReportProblem(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn behave(gadget: &mut TestGadget<Listener>, mode: Mode) {
    let _ = testing::update(gadget, GadgetEvent::Msg(Msg::Behave(mode)));
}

#[test]
fn a_subscription_to_the_clipboard_reaches_the_host() {
    assert!(matches!(
        effects::encode_subscriptions(vec![Sub::<()>::clipboard()])[..],
        [crate::torchsnap::gadget::ui_types::Subscription::Clipboard]
    ));
}

#[test]
fn a_copy_reaches_update_with_its_formats_and_marks() {
    let mut gadget = listener();

    let answer = testing::copy(
        &mut gadget,
        ClipboardCopy {
            text: Some("t".to_owned()),
            html: Some("<b>t</b>".to_owned()),
            rtf: Some("{t}".to_owned()),
            files: vec!["/a".to_owned(), "/b c".to_owned()],
            image: Some((ImageFormat::Png, PNG.to_vec())),
            transient: true,
            auto_generated: true,
            source_app: Some("app".to_owned()),
            ..ClipboardCopy::default()
        },
    );

    assert_eq!(
        said(&answer),
        [format!(
            "Text=t;Files=/a,/b c;Html=<b>t</b>;Rtf={{t}};Image(Png)={} bytes;transient;auto;app",
            PNG.len()
        )]
    );
}

#[test]
fn copies_made_while_the_gadget_is_busy_all_wait_for_the_first_event() {
    let mut gadget = listener();

    let answer = testing::copies(&mut gadget, vec![text("a"), text("b")]);

    assert_eq!(said(&answer), ["Text=a;|Text=b;", ""]);
}

#[test]
fn a_copy_the_update_leaves_is_gone_when_it_returns() {
    let mut gadget = listener();
    behave(&mut gadget, Mode::Ignore);
    let _ = testing::copy(&mut gadget, text("left"));
    behave(&mut gadget, Mode::Take);

    let answer = testing::copy(&mut gadget, text("next"));

    assert_eq!(said(&answer), ["Text=next;"]);
}

#[test]
fn a_task_that_asks_later_finds_nothing_and_one_that_owns_a_change_reads_it() {
    let mut gadget = listener();
    behave(&mut gadget, Mode::AskLater);
    let _ = testing::copy(&mut gadget, text("asked"));
    let late = testing::elapse(&mut gadget, Duration::from_secs(1));

    behave(&mut gadget, Mode::Own);
    let _ = testing::copy(&mut gadget, text("owned"));
    let owned = testing::elapse(&mut gadget, Duration::from_secs(1));

    assert_eq!(said(&late), ["late: "]);
    assert_eq!(said(&owned), ["Text=owned;"]);
}

#[test]
fn what_the_host_keeps_from_a_gadget_never_arrives() {
    let mut gadget = listener();
    let own = ClipboardCopy {
        own_write: true,
        ..text("own")
    };
    let secret = ClipboardCopy {
        concealed: true,
        ..text("secret")
    };

    let answer = testing::copies(&mut gadget, vec![own, secret, ClipboardCopy::default()]);

    assert!(answer.effects().is_empty());
}

#[test]
fn a_list_of_files_past_the_bound_is_left_out_of_its_copy() {
    let mut gadget = listener();
    // The host's bound is 8 MiB. The rule is the same at any size.
    testing::Fakes::current().set_file_list_bound(4);
    let both = ClipboardCopy {
        files: vec!["/long/path".to_owned()],
        ..text("t")
    };
    let only_files = ClipboardCopy {
        files: vec!["/long/path".to_owned()],
        ..ClipboardCopy::default()
    };

    let answer = testing::copies(&mut gadget, vec![both, only_files]);

    assert_eq!(said(&answer), ["Text=t;"]);
}

#[test]
fn a_gadget_that_does_not_subscribe_is_not_called() {
    testing::fakes();
    let mut gadget = testing::start_with::<Deaf>(|_| {}).expect("starts");

    let answer = testing::copy(&mut gadget, text("unheard"));

    assert!(answer.effects().is_empty());
}

#[test]
fn a_watch_that_cannot_start_leaves_the_gadget_running_without_copies() {
    let mut gadget = listener();
    testing::Fakes::current().fail_clipboard_watch(true);

    let answer = testing::copy(&mut gadget, text("lost"));

    assert!(answer.effects().is_empty());
}

/// What `run` panicked with.
fn failure(run: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("the test fails");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .expect("a text")
}

#[test]
fn a_gadget_without_the_permission_neither_subscribes_nor_takes_a_copy() {
    testing::fakes();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grants-none");

    let subscribed = failure(|| {
        let _ = testing::start_from::<Listener>(&manifest);
    });
    let taken = failure(|| {
        let _ = waiting_changes().next();
    });

    assert!(
        subscribed.contains("the manifest lacks `clipboard-watch = true`"),
        "{subscribed}"
    );
    assert!(
        taken.contains("the host refuses this gadget at load"),
        "{taken}"
    );
}

#[test]
fn a_view_that_subscribes_to_the_clipboard_fails_the_test() {
    testing::fakes();
    let gadget = testing::start::<Viewed>().expect("starts");

    let why = failure(|| {
        let _ = testing::open::<Peeking>(&gadget, OpenRequest::new(""));
    });

    assert!(why.contains("a view hears of no copies"), "{why}");
}
