// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Async view test gadget
//
// One view whose messages start tasks, which await requests. The README
// lists the messages.
// =========================================================

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::http_types::{HttpMethod, HttpRequest};
use torchsnap_gadget_sdk::prelude::*;

struct AsyncViews;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum GadgetMsg {}

impl Gadget for AsyncViews {
    type Msg = GadgetMsg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<GadgetMsg>), String> {
        Ok((AsyncViews, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<GadgetMsg>) -> Cmd<GadgetMsg> {
        Cmd::none()
    }
}

const HOUR: Duration = Duration::from_secs(3600);

/// Fetches `url` and says what came back.
async fn get(url: &str) -> String {
    let request = HttpRequest {
        url: url.to_owned(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_size: None,
        insecure_tls: false,
    };
    match http::fetch_async(request).await {
        Ok(response) => format!("http {}", response.status),
        Err(error) => format!("http error {error}"),
    }
}

struct Page {
    status: String,
    /// The title of the item `s1`.
    title: String,
    /// A selection the host reports starts a fetch of this URL.
    select_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum PageMsg {
    Fetch(String),
    Sleep(u64),
    Sleeps(u32),
    SleepDismiss(u64),
    FetchDismiss(String),
    FetchOpenSettings(String),
    FetchSelect(String, String),
    FetchSetQuery(String, String),
    FetchRetitle(String),
    FetchThenFetch(String),
    SelectFetches(String),
    Panic,
    /// What a task answers with.
    Status(String),
    Retitle(String),
    Dismiss,
    OpenSettings,
    Select(String),
    SetQuery(String),
    Second(String),
}

impl View for Page {
    const NAME: &'static str = "page";
    type Context = AsyncViews;
    type Msg = PageMsg;

    fn open(_: &AsyncViews, request: OpenRequest) -> Result<(Self, Cmd<PageMsg>), String> {
        let page = Page {
            status: "idle".into(),
            title: "Item s1".into(),
            select_url: None,
        };
        let cmd = match request.argument.as_deref().and_then(|a| a.split_once(':')) {
            Some(("fetch", url)) => {
                let url = url.to_owned();
                Cmd::task("fetch", async move { PageMsg::Status(get(&url).await) })
            }
            Some(("sleep", ms)) => {
                let ms: u64 = ms.parse().unwrap_or(0);
                Cmd::task("sleep", async move {
                    let _ = time::sleep(Duration::from_millis(ms)).await;
                    PageMsg::Status("slept".into())
                })
            }
            _ => Cmd::none(),
        };
        Ok((page, cmd))
    }

    fn update(&mut self, _: &AsyncViews, event: Event<PageMsg>) -> Cmd<PageMsg> {
        match event {
            Event::Selected { stop: Some(_) } => match self.select_url.clone() {
                Some(url) => Cmd::task("fetch", async move { PageMsg::Status(get(&url).await) }),
                None => Cmd::none(),
            },
            Event::Msg(message) => self.message(message),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<PageMsg> {
        let keys = ["s1".to_owned(), "s2".to_owned()];
        ui::vstack()
            .child(ui::status(&self.status))
            .child(ui::list("Items").items(
                &keys,
                |key| key.as_str(),
                |key| {
                    let title = if key == "s1" {
                        self.title.clone()
                    } else {
                        format!("Item {key}")
                    };
                    ui::item(key.as_str(), title)
                },
            ))
            .into()
    }
}

impl Page {
    fn message(&mut self, message: PageMsg) -> Cmd<PageMsg> {
        match message {
            PageMsg::Fetch(url) => {
                Cmd::task("fetch", async move { PageMsg::Status(get(&url).await) })
            }
            PageMsg::Sleep(ms) => Cmd::task("sleep", async move {
                let _ = time::sleep(Duration::from_millis(ms)).await;
                PageMsg::Status("slept".into())
            }),
            PageMsg::Sleeps(count) => Cmd::batch((0..count).map(|index| {
                Cmd::task(format!("sleep{index}"), async move {
                    match time::sleep(HOUR).await {
                        Err(RequestError::Rejected(_)) => {
                            PageMsg::Status(format!("sleep {index} rejected"))
                        }
                        _ => PageMsg::Status(format!("sleep {index} ended")),
                    }
                })
            })),
            PageMsg::SleepDismiss(ms) => Cmd::task("sleep", async move {
                let _ = time::sleep(Duration::from_millis(ms)).await;
                PageMsg::Dismiss
            }),
            PageMsg::FetchDismiss(url) => Cmd::task("fetch", async move {
                let _ = get(&url).await;
                PageMsg::Dismiss
            }),
            PageMsg::FetchOpenSettings(url) => Cmd::task("fetch", async move {
                let _ = get(&url).await;
                PageMsg::OpenSettings
            }),
            PageMsg::FetchSelect(url, key) => Cmd::task("fetch", async move {
                let _ = get(&url).await;
                PageMsg::Select(key)
            }),
            PageMsg::FetchSetQuery(url, text) => Cmd::task("fetch", async move {
                let _ = get(&url).await;
                PageMsg::SetQuery(text)
            }),
            PageMsg::FetchRetitle(url) => Cmd::task("fetch", async move {
                PageMsg::Retitle(get(&url).await)
            }),
            PageMsg::FetchThenFetch(url) => {
                let again = url.clone();
                Cmd::task("first", async move {
                    let _ = get(&url).await;
                    PageMsg::Second(again)
                })
            }
            PageMsg::Second(url) => {
                Cmd::task("second", async move { PageMsg::Status(get(&url).await) })
            }
            PageMsg::SelectFetches(url) => {
                self.select_url = Some(url);
                Cmd::none()
            }
            PageMsg::Panic => Cmd::task("panic", async {
                let panics = std::hint::black_box(true);
                if panics {
                    panic!("the page task panics");
                }
                PageMsg::Dismiss
            }),
            PageMsg::Status(text) => {
                self.status = text;
                Cmd::none()
            }
            PageMsg::Retitle(text) => {
                self.title = text;
                Cmd::none()
            }
            PageMsg::Dismiss => Cmd::dismiss(),
            PageMsg::OpenSettings => Cmd::open_settings(),
            PageMsg::Select(key) => Cmd::select(key),
            PageMsg::SetQuery(text) => Cmd::set_query(text),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(AsyncViews, views: [Page]);
