// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Throwaway measurement for the app check of 2026-11-23, kept on the
//! `rw-appcheck` branch only. Times the first frame of 128k characters of
//! markdown and of code in a 400 x 448 pane, drawn by a headless GPUI
//! window that uses the real macOS text system (`AppleTextSystem`), so
//! glyphs are shaped for real. Run with
//! `cargo test -p torchsnap-app --lib appcheck -- --ignored --nocapture`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Context, HeadlessAppContext, IntoElement, Render, Window, WindowAppearance,
    div, prelude::*, px, size,
};
use torchsnap_gadget_ui::ui::{self, ValidView};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_ui::controls::time_label::SystemClock;

use super::{Documents, ViewSurface};

const TARGET_CHARS: usize = 128_000;

/// What the first frame of one run cost.
struct Run {
    /// `Window::draw`: layout, prepaint and paint of the first frame.
    first_draw: Duration,
    /// A second draw of the same, unchanged window, for scale.
    second_draw: Duration,
}

struct Pane {
    view: Arc<ValidView<String>>,
    documents: Documents,
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = ViewSurface::new(
            Arc::clone(&self.view),
            HashMap::new(),
            Arc::new(SystemClock),
            448.0,
        )
        .session(1)
        .markdown(Arc::clone(&self.documents));
        torchsnap_ui::theme::window_root(cx)
            .w(px(400.))
            .h(px(448.))
            .overflow_hidden()
            .child(div().debug_selector(|| "content".into()).w_full().child(surface))
    }
}

fn view_of(node: ui::Node<String>) -> ValidView<String> {
    window::scope(
        WindowRequest {
            count: 50,
            ..WindowRequest::default()
        },
        || {
            node.validate_view_with(|message| Ok(message.clone()))
                .expect("a valid view")
                .value
                .map_icons(&mut |icon| match icon {
                    torchsnap_gadget_ui::Icon::HeroIcon(name) => Some(name),
                    _ => None,
                })
        },
    )
}

/// Prose with the constructs a clipboard preview or a README has: headings,
/// emphasis, inline code, links, lists, a table-free mix, and a fenced block.
fn markdown_source() -> String {
    let section = "\
## Section heading with `code` in it

A paragraph of ordinary prose that is long enough to wrap over several lines in a four hundred point wide pane, with *emphasis*, **strong text**, `inline code` and a [link to the docs](https://example.com/docs) in the middle of it. It goes on a little further so the line breaker has real work to do.

- first list item with some words in it
- second list item with `code` and **bold**
- third list item that is long enough to wrap onto a second line in the pane

> A quotation that also wraps over more than one line when the pane is narrow.

```rust
fn main() {
    println!(\"hello from a fenced block\");
}
```

";
    let mut text = String::new();
    while text.chars().count() < TARGET_CHARS {
        text.push_str(section);
    }
    text.chars().take(TARGET_CHARS).collect()
}

/// Many short-ish code lines, each long enough to wrap in the pane.
fn code_lines() -> String {
    let line = "let value = compute_something(first_argument, second_argument, third_argument) + another_function_call(x, y, z);";
    let mut text = String::new();
    while text.chars().count() < TARGET_CHARS {
        text.push_str(line);
        text.push('\n');
    }
    text.chars().take(TARGET_CHARS).collect()
}

/// One single line of the full size, the worst case for a wrapping line.
fn code_one_line() -> String {
    "fn_name(argument_one, argument_two) + "
        .repeat(TARGET_CHARS / 38 + 1)
        .chars()
        .take(TARGET_CHARS)
        .collect()
}

fn run_once(label: &str, node: ui::Node<String>, documents: &[(&str, &str)]) -> Run {
    // A fresh text system per run, so no shaped line of an earlier run is
    // cached in it.
    let text_system = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(torchsnap_ui::assets::HeroIconAssets::new()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        torchsnap_ui::assets::load_fonts(cx).expect("the crate ships its fonts");
        torchsnap_ui::theme::init(cx);
    });
    let documents: Documents = Arc::new(
        documents
            .iter()
            .map(|(path, text)| {
                (
                    (*path).to_owned(),
                    Arc::new(torchsnap_markdown::parse(text)),
                )
            })
            .collect(),
    );
    let view = Arc::new(view_of(node));
    let handle = cx
        .open_window(size(px(400.), px(448.)), move |_, cx| {
            cx.new(|_| Pane { view, documents })
        })
        .expect("the window options are valid");
    cx.update(|cx| torchsnap_ui::theme::set_appearance(WindowAppearance::Light, cx));
    cx.run_until_parked();
    let first = Instant::now();
    cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window is open");
    let first_draw = first.elapsed();
    cx.run_until_parked();
    let second = Instant::now();
    cx.update_window(handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    })
    .expect("the window is open");
    let second_draw = second.elapsed();
    if let Some(dir) = std::env::var_os("APPCHECK_SHOTS") {
        let image = cx
            .capture_screenshot(handle.into())
            .expect("the headless renderer draws the scene");
        let name = label.replace([' ', ','], "-");
        image
            .save(std::path::Path::new(&dir).join(format!("layout-{name}.png")))
            .expect("the shot is written");
    }
    Run {
        first_draw,
        second_draw,
    }
}

fn report(label: &str, chars: usize, runs: &mut Vec<Run>) {
    runs.sort_by_key(|run| run.first_draw);
    let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
    let firsts: Vec<f64> = runs.iter().map(|run| ms(run.first_draw)).collect();
    let median = firsts[firsts.len() / 2];
    println!(
        "APPCHECK {label}: {chars} chars, {} runs, first draw median {median:.2} ms, min {:.2}, max {:.2}, all {:?}, second draw (warm) median {:.2} ms",
        firsts.len(),
        firsts[0],
        firsts[firsts.len() - 1],
        firsts.iter().map(|v| (v * 100.0).round() / 100.0).collect::<Vec<_>>(),
        ms(runs[runs.len() / 2].second_draw),
    );
}

#[test]
#[ignore = "measurement for the app check, run by hand"]
fn measure_first_layout_with_the_real_text_system() {
    let runs = std::env::var("APPCHECK_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(9);
    let markdown = markdown_source();
    let chars = markdown.chars().count();
    // The first run of the process also pays for CoreText's own cold start.
    let mut all = Vec::new();
    for _ in 0..runs {
        all.push(run_once(
            "markdown",
            ui::vstack().child(ui::markdown(&markdown).key("notes")).into(),
            &[("/notes", &markdown)],
        ));
    }
    println!("APPCHECK markdown first run of the process: {:.2} ms", all[0].first_draw.as_secs_f64() * 1000.0);
    report("markdown", chars, &mut all);

    for (label, text) in [("code wrapped, many lines", code_lines()), ("code wrapped, one line", code_one_line())] {
        let chars = text.chars().count();
        let mut all = Vec::new();
        for _ in 0..runs {
            all.push(run_once(
                label,
                ui::vstack().child(ui::code(&text).wrap(true).key("code")).into(),
                &[],
            ));
        }
        report(label, chars, &mut all);
    }
}
