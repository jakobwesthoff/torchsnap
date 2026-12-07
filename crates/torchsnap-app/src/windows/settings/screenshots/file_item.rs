// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The row of a `file` item in each of its states, and a note with a link,
//! on a settings page of their own: no file chosen, a file chosen, a pick
//! that is being copied and a pick with the wrong extension.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, HeadlessAppContext, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Subscription, Task, Window,
    WindowAppearance, WindowHandle, div, px, size,
};
use image::RgbaImage;
use serde_json::{Value, json};
use torchsnap_core::settings::page::{Item, Link, Section, SettingsPage};
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::{self, Theme};

use crate::ports::PortError;
use crate::ports::gadgets::PickedFile;
use crate::test_support::screenshots::check_both;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatsTree};

const WIDTH: f32 = 640.0;

/// The values of the page.
struct Values(Option<Value>);

/// A source with one value, the key `data-file`, whose copy never ends.
struct PendingCopies {
    values: Entity<Values>,
}

impl PageSource for PendingCopies {
    fn value(&self, _: &str, cx: &App) -> Option<Value> {
        self.values.read(cx).0.clone()
    }

    fn set_value(&self, _: &str, value: Value, cx: &mut App) {
        self.values.update(cx, |values, cx| {
            values.0 = Some(value);
            cx.notify();
        });
    }

    fn stats(&self, _: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        cx.spawn(async move |_| Err(PortError::new("no stats")))
    }

    fn run(&self, _: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        cx.spawn(async move |_| Ok(ActionOutcome::default()))
    }

    fn store_file(&self, _: &str, _: PathBuf, cx: &mut App) -> Task<Result<PickedFile, PortError>> {
        cx.spawn(async move |_| std::future::pending().await)
    }

    fn enabled(&self, _: &App) -> bool {
        true
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        cx.observe(&self.values, move |_, cx| on_change(cx))
    }
}

struct Root {
    page: Entity<PageView>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("file-scene")
            .w(px(WIDTH))
            .p(px(16.))
            .bg(theme::palette(cx).surface)
            .child(self.page.clone())
    }
}

fn page() -> SettingsPage {
    SettingsPage {
        sections: vec![Section {
            title: Some("Dictionary data".to_owned()),
            items: vec![
                Item::Note {
                    text: "Download the word list from the page of its maintainers, then \
                               choose the file here."
                        .to_owned(),
                    link: Some(Link {
                        label: "Download page (TU Chemnitz)".to_owned(),
                        url: "https://ftp.tu-chemnitz.de/pub/Local/urz/ding/de-en-devel/"
                            .to_owned(),
                    }),
                },
                Item::File {
                    key: "data-file".to_owned(),
                    label: "Dictionary file".to_owned(),
                    description: Some("The de-en.txt word list, or its .gz archive.".to_owned()),
                    button: None,
                    extensions: vec!["txt".to_owned(), "gz".to_owned()],
                },
            ],
        }],
    }
}

/// What happens to the page after it opened.
#[derive(Clone, Copy)]
enum State {
    NoFile,
    Chosen,
    Copying,
    WrongExtension,
}

fn file_item_image(appearance: WindowAppearance, state: State) -> RgbaImage {
    let stored = matches!(state, State::Chosen).then(
        || json!({ "name": "de-en.txt.gz", "size": 8_700_000, "picked_at": 1_700_000_000_000_i64 }),
    );
    capture(Scene::new(
        size(px(WIDTH), px(205.)),
        appearance,
        |cx: &mut App| Theme::set_reduce_motion(true, cx),
        move |window: &mut Window, cx: &mut App| {
            let values = cx.new(|_| Values(stored));
            let source: Rc<dyn PageSource> = Rc::new(PendingCopies { values });
            let page = cx.new(|cx| PageView::new("dictionary", page(), source, window, cx));
            cx.new(|_| Root { page })
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Root>| {
            let pick = match state {
                State::NoFile | State::Chosen => None,
                State::Copying => Some("/Users/example/Downloads/de-en.txt"),
                State::WrongExtension => Some("/Users/example/Downloads/readme.md"),
            };
            if let Some(path) = pick {
                handle
                    .update(cx, |root, _, cx| {
                        root.page.update(cx, |page, cx| {
                            page.file_picked((0, 1), PathBuf::from(path), cx);
                        });
                    })
                    .expect("the window is open");
            }
            cx.run_until_parked();
        },
    ))
}

#[test]
fn settings_file_item_no_file() {
    check_both("settings-file-item-no-file", |appearance| {
        file_item_image(appearance, State::NoFile)
    });
}

#[test]
fn settings_file_item_chosen() {
    check_both("settings-file-item-chosen", |appearance| {
        file_item_image(appearance, State::Chosen)
    });
}

#[test]
fn settings_file_item_copying() {
    check_both("settings-file-item-copying", |appearance| {
        file_item_image(appearance, State::Copying)
    });
}

#[test]
fn settings_file_item_wrong_extension() {
    check_both("settings-file-item-wrong-extension", |appearance| {
        file_item_image(appearance, State::WrongExtension)
    });
}
