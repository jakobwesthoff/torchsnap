// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{
    Context, IntoElement, Pixels, Render, Size, Styled as _, TestAppContext, WindowOptions, div,
    px, size,
};

use torchsnap_platform::fake::Fake;
use torchsnap_platform::{
    MainThreadPlatform, OverlayCreation, OverlayWindow, Placed, RawWindowHandle, Rect, Screen,
};

use super::*;
use crate::shell::spec::Presentation;
use crate::shell::surface::Surface;
use crate::shell::testing;
use crate::test_support::surface::Recorder;

/// A settings-like window that counts its reopens and can refuse to
/// close.
struct Probe {
    section: Option<String>,
    reopened: usize,
    closable: Rc<Cell<bool>>,
}

thread_local! {
    static CLOSABLE: Rc<Cell<bool>> = Rc::new(Cell::new(true));
    /// How many probe windows were built on this test's thread.
    static PROBE_BUILDS: Cell<usize> = const { Cell::new(0) };
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for Probe {
    const ID: WindowId = WindowId::Settings;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = Option<String>;

    fn params(request: OpenRequest) -> Option<Self::Params> {
        match request {
            OpenRequest::Settings { section } => Some(section),
            _ => None,
        }
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }

    fn build(section: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
        PROBE_BUILDS.with(|builds| builds.set(builds.get() + 1));
        Self {
            section,
            reopened: 0,
            closable: CLOSABLE.with(Rc::clone),
        }
    }

    fn reopen(&mut self, section: Self::Params, _: &mut Window, _: &mut Context<Self>) {
        self.section = section;
        self.reopened += 1;
    }

    fn may_close(&self, _: &App) -> bool {
        self.closable.get()
    }

    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::json!({ "section": self.section })
    }
}

#[gpui::test]
fn a_window_that_fails_to_open_logs_the_cause_of_the_failure(cx: &mut TestAppContext) {
    cx.update(|cx| {
        register_opener(
            WindowId::Settings,
            |_, _| {
                Err(ShellError::OpenFailed {
                    window: WindowId::Settings,
                    source: "the display is asleep".into(),
                })
            },
            cx,
        );
    });

    let records = crate::test_support::log_capture::logged_during(|| {
        cx.update(|cx| open(OpenRequest::Settings { section: None }, cx))
            .expect_err("the opener refuses");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Could not open the window: the Settings window did not open: the display is asleep"
    );
}

#[test]
fn every_window_gets_the_app_identifier_as_its_app_id_on_linux() {
    let options = with_app_id(WindowOptions::default());
    let expected = cfg!(target_os = "linux").then(|| "app.torchsnap".to_owned());
    assert_eq!(options.app_id, expected);
}

fn settings(section: &str) -> OpenRequest {
    OpenRequest::Settings {
        section: Some(section.into()),
    }
}

fn probe(cx: &mut TestAppContext) -> WindowHandle<Probe> {
    cx.update(|cx| {
        registry(cx)
            .open
            .get(&WindowId::Settings)
            .and_then(|handle| handle.downcast::<Probe>())
            .expect("the probe window is open")
    })
}

/// A panel like the launcher: never activates, placed by `place`.
struct PanelProbe;

impl Render for PanelProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for PanelProbe {
    const ID: WindowId = WindowId::Launcher;
    const PRESENTATION: Presentation = Presentation::Panel;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Launcher).then_some(())
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }

    fn place(&mut self, work_area: Rect) -> Option<Rect> {
        Some(Rect::new(work_area.x, work_area.y, 100.0, 50.0))
    }

    fn build(_: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        note_panel_window(window, cx);
        Self
    }

    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

thread_local! {
    static BEFORE_OPENS: Cell<usize> = const { Cell::new(0) };
}

const FADE_OUT_DURATION: Duration = Duration::from_millis(100);

/// A panel that fades, like the launcher.
struct FadePanel;

/// How long a `FadePanel` still shows something before it fades out.
#[derive(Default)]
struct ShowsFirst(Duration);

impl gpui::Global for ShowsFirst {}

impl Render for FadePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        torchsnap_ui::motion::window_fade(div().size_full(), window, cx)
    }
}

impl WindowSpec for FadePanel {
    const ID: WindowId = WindowId::Launcher;
    const PRESENTATION: Presentation = Presentation::Panel;
    const FADE: Option<FadeSpec> = Some(FadeSpec {
        fade_in: Duration::from_millis(80),
        fade_out: FADE_OUT_DURATION,
    });
    type Params = ();

    fn before_fade_out(&mut self, cx: &mut Context<Self>) -> Duration {
        cx.default_global::<ShowsFirst>().0
    }

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Launcher).then_some(())
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }

    fn place(&mut self, work_area: Rect) -> Option<Rect> {
        Some(Rect::new(work_area.x, work_area.y, 100.0, 50.0))
    }

    fn build(_: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        note_panel_window(window, cx);
        Self
    }

    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    fn before_open(_: &mut App) {
        BEFORE_OPENS.with(|count| count.set(count.get() + 1));
    }

    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

/// Opens a fading panel.
fn open_fading(cx: &mut TestAppContext) -> Fake {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
    });
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    fake
}

fn close_faded(cx: &mut TestAppContext) {
    cx.update(|cx| fade::close_faded(WindowId::Launcher, cx));
}

fn show_count(fake: &Fake) -> usize {
    fake.calls()
        .iter()
        .filter(|call| *call == "OverlayWindow::show")
        .count()
}

#[gpui::test]
fn a_faded_close_removes_the_window_when_the_fade_ends(cx: &mut TestAppContext) {
    open_fading(cx);
    close_faded(cx);
    cx.update(|cx| {
        assert!(
            !is_open(WindowId::Launcher, cx),
            "a closing window is not open"
        );
        assert!(is_closing(WindowId::Launcher, cx));
    });
    assert_eq!(
        cx.windows().len(),
        1,
        "the window is still drawn while it fades"
    );

    cx.executor()
        .advance_clock(FADE_OUT_DURATION - Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "removed before the fade ended");

    cx.executor().advance_clock(Duration::from_millis(2));
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
}

#[gpui::test]
fn a_window_that_still_shows_something_goes_after_that_and_the_fade(cx: &mut TestAppContext) {
    open_fading(cx);
    let wait = Duration::from_millis(600);
    cx.update(|cx| cx.set_global(ShowsFirst(wait)));
    close_faded(cx);
    cx.update(|cx| assert!(!is_open(WindowId::Launcher, cx), "closing from the start"));

    cx.executor()
        .advance_clock(wait + FADE_OUT_DURATION - Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);

    cx.executor().advance_clock(Duration::from_millis(2));
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_forced_close_does_not_wait_for_what_a_window_still_shows(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.update(|cx| {
        cx.set_global(ShowsFirst(Duration::from_secs(1)));
        fade::close_faded(WindowId::Launcher, cx);
        force_close(WindowId::Launcher, cx);
    });
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn under_reduce_motion_a_window_shows_nothing_before_it_goes(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(true, cx);
        cx.set_global(ShowsFirst(Duration::from_secs(1)));
        fade::close_faded(WindowId::Launcher, cx);
    });
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn the_list_has_every_kind_and_the_launcher_is_open_only_until_it_fades(cx: &mut TestAppContext) {
    open_fading(cx);
    let launcher = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let windows = list(cx);
            assert_eq!(windows.len(), WindowId::ALL.len(), "{windows:?}");
            windows
                .into_iter()
                .find(|w| w.label == "main")
                .expect("the launcher is listed")
        })
    };
    assert!(launcher(cx).open);

    close_faded(cx);

    let faded = launcher(cx);
    assert!(!faded.open, "a fading launcher is not open");
    assert!(!faded.focused);
    assert_eq!(faded.title, "Torchsnap");
}

#[gpui::test]
fn opening_a_closing_window_replaces_it_with_a_new_window(cx: &mut TestAppContext) {
    let fake = open_fading(cx);
    let faded = cx.windows()[0];
    close_faded(cx);
    let shown = show_count(&fake);

    testing::open(OpenRequest::Launcher, cx).expect("opens again");
    cx.update(|cx| {
        assert!(is_open(WindowId::Launcher, cx));
        assert!(!is_closing(WindowId::Launcher, cx));
        assert_eq!(created_count(WindowId::Launcher, cx), 2, "a second window");
    });
    assert_eq!(cx.windows().len(), 1, "the fading window was removed");
    assert_ne!(cx.windows()[0], faded, "the open window is the new one");
    assert_eq!(show_count(&fake), shown + 1, "the new panel is presented");

    cx.executor().advance_clock(FADE_OUT_DURATION * 3);
    cx.run_until_parked();
    assert_eq!(
        cx.windows().len(),
        1,
        "the timer of the removed window closed the new one"
    );
    cx.update(|cx| assert!(is_open(WindowId::Launcher, cx)));
}

#[gpui::test]
fn a_show_that_replaces_a_fading_panel_counts_as_a_show(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.update(|cx| assert_eq!(shown_count(WindowId::Launcher, cx), 1));
    close_faded(cx);

    testing::open(OpenRequest::Launcher, cx).expect("opens again");

    cx.update(|cx| {
        assert_eq!(shown_count(WindowId::Launcher, cx), 2);
        assert_eq!(created_count(WindowId::Launcher, cx), 2);
    });
}

#[gpui::test]
fn an_open_close_open_inside_one_turn_shows_only_the_last_window(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
        fade::close_faded(WindowId::Launcher, cx);
        open(OpenRequest::Launcher, cx).expect("opens again");
    });
    cx.run_until_parked();

    assert_eq!(show_count(&fake), 1, "the removed window was ordered front");
    assert_eq!(cx.windows().len(), 1);
    cx.update(|cx| {
        assert_eq!(shown_count(WindowId::Launcher, cx), 1);
        assert_eq!(created_count(WindowId::Launcher, cx), 1);
    });
}

#[gpui::test]
fn every_request_to_open_a_window_runs_its_before_open(cx: &mut TestAppContext) {
    BEFORE_OPENS.with(|count| count.set(0));
    open_fading(cx);
    let runs = || BEFORE_OPENS.with(Cell::get);
    assert_eq!(runs(), 1, "a new window");
    close_faded(cx);
    testing::open(OpenRequest::Launcher, cx).expect("replaces");
    assert_eq!(runs(), 2, "a window that replaces a fading one");
    testing::open(OpenRequest::Launcher, cx).expect("reopens");
    assert_eq!(runs(), 3, "a window that is open");
}

#[gpui::test]
fn reopening_a_window_that_is_not_closing_keeps_it(cx: &mut TestAppContext) {
    open_fading(cx);
    let window = cx.windows()[0];
    testing::open(OpenRequest::Launcher, cx).expect("reopens");
    assert_eq!(cx.windows(), [window]);
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
}

#[gpui::test]
fn a_second_faded_close_does_not_restart_the_fade_out(cx: &mut TestAppContext) {
    open_fading(cx);
    close_faded(cx);
    cx.executor().advance_clock(FADE_OUT_DURATION / 2);
    close_faded(cx);

    cx.executor()
        .advance_clock(FADE_OUT_DURATION / 2 + Duration::from_millis(1));
    cx.run_until_parked();

    assert!(
        cx.windows().is_empty(),
        "the window outlived the first fade-out"
    );
}

#[gpui::test]
fn a_forced_close_during_the_fade_removes_the_window(cx: &mut TestAppContext) {
    open_fading(cx);
    close_faded(cx);
    cx.update(|cx| force_close(WindowId::Launcher, cx));
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    cx.executor().advance_clock(FADE_OUT_DURATION * 3);
    cx.run_until_parked();
}

#[gpui::test]
fn a_window_gpui_closes_during_the_fade_leaves_no_stale_timer(cx: &mut TestAppContext) {
    open_fading(cx);
    close_faded(cx);
    let handle = cx.windows()[0];
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the test closes the window the way GPUI does, past the registry"
                )]
                window.remove_window();
            })
            .ok()
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!is_open(WindowId::Launcher, cx));
        assert!(!is_closing(WindowId::Launcher, cx));
    });

    // The next show creates a new window, which the old timer must not close.
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    cx.executor().advance_clock(FADE_OUT_DURATION * 3);
    cx.run_until_parked();
    assert_eq!(
        cx.windows().len(),
        1,
        "the stale timer closed the new window"
    );
    cx.update(|cx| assert!(is_open(WindowId::Launcher, cx)));
}

#[gpui::test]
fn reduce_motion_closes_at_once(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.update(|cx| torchsnap_ui::theme::Theme::set_reduce_motion(true, cx));
    close_faded(cx);
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
}

#[gpui::test]
fn a_window_without_a_fade_closes_at_once(cx: &mut TestAppContext) {
    fake_platform(cx);
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    close_faded(cx);
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_faded_close_of_a_window_that_is_not_open_does_nothing(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.update(|cx| force_close(WindowId::Launcher, cx));
    close_faded(cx);
    cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
}

// =========================================================
// Native calls that re-enter GPUI, as AppKit's callbacks do
// =========================================================

thread_local! {
    /// The window of the panel probe built last, which the fake's
    /// native calls cannot name: they get a stand-in raw handle.
    static PANEL_WINDOW: Cell<Option<AnyWindowHandle>> = const { Cell::new(None) };
    /// How often the bounds observers of the panel probes ran.
    static BOUNDS_RUNS: Cell<usize> = const { Cell::new(0) };
}

fn note_panel_window<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    PANEL_WINDOW.with(|slot| slot.set(Some(window.window_handle())));
    cx.observe_window_bounds(window, |_, _, _| {
        BOUNDS_RUNS.with(|runs| runs.set(runs.get() + 1));
    })
    .detach();
}

/// A fake whose `place` and `show` first run `hook`, the way AppKit runs
/// GPUI's callbacks synchronously from inside those calls.
struct Reentrant {
    fake: Fake,
    hook: Box<dyn Fn()>,
}

impl OverlayWindow for Reentrant {
    fn creation(&self) -> OverlayCreation {
        OverlayWindow::creation(&self.fake)
    }
    fn work_area(&self, display: Option<Rect>) -> Option<Rect> {
        OverlayWindow::work_area(&self.fake, display)
    }
    fn prepare(&self, window: RawWindowHandle) -> torchsnap_platform::PlatformResult<()> {
        OverlayWindow::prepare(&self.fake, window)
    }
    fn place(
        &self,
        window: RawWindowHandle,
        frame: Rect,
    ) -> torchsnap_platform::PlatformResult<Placed> {
        (self.hook)();
        OverlayWindow::place(&self.fake, window, frame)
    }
    fn show(&self, window: RawWindowHandle) -> torchsnap_platform::PlatformResult<()> {
        (self.hook)();
        OverlayWindow::show(&self.fake, window)
    }
    fn handle_of(
        &self,
        window: &dyn raw_window_handle::HasWindowHandle,
    ) -> Option<RawWindowHandle> {
        OverlayWindow::handle_of(&self.fake, window)
    }
}

/// Installs a recording fake whose window calls run `hook` first.
fn reentrant_platform(hook: impl Fn() + 'static) -> Fake {
    let fake = Fake::new();
    MainThreadPlatform {
        overlay: Rc::new(Reentrant {
            fake: fake.clone(),
            hook: Box::new(hook),
        }),
        ..fake.main_thread()
    }
    .install();
    BOUNDS_RUNS.with(|runs| runs.set(0));
    fake
}

/// What GPUI's own callbacks do when AppKit calls them: update the
/// window through the async context, which fails while the app is
/// borrowed.
fn bounds_callback(
    cx: &TestAppContext,
    results: &Rc<RefCell<Vec<Result<(), String>>>>,
) -> impl Fn() + 'static {
    let async_cx = cx.to_async();
    let results = results.clone();
    move || {
        let handle = PANEL_WINDOW
            .with(Cell::get)
            .expect("the panel is built before it is placed");
        let result = handle
            .update(&mut async_cx.clone(), |_, window, cx| {
                window.bounds_changed(cx)
            })
            .map_err(|error| error.to_string());
        results.borrow_mut().push(result);
    }
}

#[gpui::test]
fn the_native_show_runs_with_no_app_borrow(cx: &mut TestAppContext) {
    let results = Rc::new(RefCell::new(Vec::new()));
    reentrant_platform(bounds_callback(cx, &results));
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");

    assert_eq!(
        *results.borrow(),
        [Ok(()), Ok(())],
        "place and show each re-enter GPUI"
    );
    assert_eq!(BOUNDS_RUNS.with(Cell::get), 2);
}

#[gpui::test]
fn the_placement_resize_reaches_the_window(cx: &mut TestAppContext) {
    let resizing = cx.clone();
    reentrant_platform(move || {
        let handle = PANEL_WINDOW
            .with(Cell::get)
            .expect("the panel is built before it is placed");
        resizing.simulate_window_resize(handle, size(px(100.), px(50.)));
    });
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");

    let handle = PANEL_WINDOW.with(Cell::get).expect("the panel is built");
    let viewport = cx
        .update(|cx| handle.update(cx, |_, window, _| window.viewport_size()))
        .expect("the window exists");
    assert_eq!(viewport, size(px(100.), px(50.)));
}

#[gpui::test]
fn a_replacement_panel_is_shown_with_no_app_borrow(cx: &mut TestAppContext) {
    let results = Rc::new(RefCell::new(Vec::new()));
    reentrant_platform(bounds_callback(cx, &results));
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
    });
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    close_faded(cx);
    testing::open(OpenRequest::Launcher, cx).expect("opens again");

    assert_eq!(*results.borrow(), [Ok(()), Ok(()), Ok(()), Ok(())]);
}

#[gpui::test]
fn a_panel_shows_and_counts_only_after_the_next_turn(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        register::<PanelProbe>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
        assert_eq!(created_count(WindowId::Launcher, cx), 0);
    });
    assert_eq!(show_count(&fake), 0, "the panel is not ordered front yet");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(calls[1].starts_with("OverlayWindow::place"), "{calls:?}");
    assert_eq!(calls[2], "OverlayWindow::show");
}

#[gpui::test]
fn a_panel_removed_before_its_show_task_runs_is_not_shown(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        register::<PanelProbe>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
        force_close(WindowId::Launcher, cx);
    });
    cx.run_until_parked();
    assert_eq!(show_count(&fake), 0);
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 0));
}

#[gpui::test]
fn a_panel_that_starts_closing_before_its_show_task_runs_is_not_shown(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
    });
    run_until_created(WindowId::Launcher, cx);
    close_faded(cx);
    cx.run_until_parked();
    assert_eq!(show_count(&fake), 0);
    cx.update(|cx| {
        assert_eq!(created_count(WindowId::Launcher, cx), 0);
        assert!(is_closing(WindowId::Launcher, cx));
    });
}

#[gpui::test]
fn a_panel_removed_while_it_is_placed_is_not_ordered_front(cx: &mut TestAppContext) {
    let async_cx = cx.to_async();
    let fake = reentrant_platform(move || {
        // AppKit's callbacks of the placing could end in a close.
        async_cx
            .clone()
            .update(|cx| force_close(WindowId::Launcher, cx));
    });
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    assert_eq!(show_count(&fake), 0);
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 0));
}

#[gpui::test]
fn a_refused_show_leaves_a_window_that_a_newer_show_wants(cx: &mut TestAppContext) {
    let async_cx = cx.to_async();
    let calls = Rc::new(Cell::new(0));
    let fake = reentrant_platform({
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            // The first show's order-front call (its second native
            // call): AppKit's callbacks could end in a hide and a show.
            if calls.get() == 2 {
                async_cx.clone().update(|cx| {
                    fade::close_faded(WindowId::Launcher, cx);
                    open(OpenRequest::Launcher, cx).expect("opens again");
                });
            }
        }
    });
    fake.fail("OverlayWindow::show");
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
    });

    testing::open(OpenRequest::Launcher, cx).expect("opens");

    assert_eq!(
        show_count(&fake),
        2,
        "the refusal of the first show removed the window the second wanted"
    );
}

#[gpui::test]
fn a_panel_opened_again_before_its_show_task_runs_is_shown_once(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        register::<PanelProbe>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
        force_close(WindowId::Launcher, cx);
        open(OpenRequest::Launcher, cx).expect("opens again");
    });
    cx.run_until_parked();
    assert_eq!(show_count(&fake), 1, "the first window's task showed it");
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
}

#[gpui::test]
fn a_panel_opened_again_after_its_first_show_task_was_skipped_is_shown_and_counted(
    cx: &mut TestAppContext,
) {
    let fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
        open(OpenRequest::Launcher, cx).expect("opens");
        fade::close_faded(WindowId::Launcher, cx);
    });
    cx.run_until_parked();
    cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens again"));
    cx.run_until_parked();
    assert_eq!(show_count(&fake), 1);
    cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
}

/// Installs a fresh recording fake as the main-thread platform, over
/// GPUI's own surface.
fn fake_platform(cx: &mut TestAppContext) -> Fake {
    let fake = Fake::new();
    fake.main_thread().install();
    cx.update(|cx| cx.set_global(Surface::gpui()));
    fake
}

#[gpui::test]
fn an_auxiliary_window_gets_its_collection_behaviour_and_activates_the_app(
    cx: &mut TestAppContext,
) {
    let fake = fake_platform(cx);
    let recorder = cx.update(Recorder::install);
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    assert_eq!(
        fake.calls(),
        [
            "AuxiliaryWindow::set_collection_behavior",
            "AuxiliaryWindow::set_close_enabled true"
        ]
    );
    assert_eq!(recorder.activations(), 1);
}

#[gpui::test]
fn the_panel_is_prepared_placed_and_shown_without_activating_the_app(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    let recorder = cx.update(Recorder::install);
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[0], "OverlayWindow::prepare");
    assert!(calls[1].starts_with("OverlayWindow::place"), "{calls:?}");
    assert_eq!(calls[2], "OverlayWindow::show");
    assert_eq!(recorder.activations(), 0, "a panel never activates");
}

#[gpui::test]
fn a_panel_goes_to_the_work_area_of_the_cursor_screen(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    {
        let mut state = fake.state();
        let frame = Rect::new(1440.0, 0.0, 1920.0, 1080.0);
        state.screens.push(Screen {
            frame,
            work_area: Rect::new(1440.0, 70.0, 1920.0, 1000.0),
            scale: 1.0,
            display_id: 2,
        });
        state.cursor = (2000.0, 500.0);
    }
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    let frame = fake
        .calls()
        .into_iter()
        .find(|call| call.starts_with("OverlayWindow::place"))
        .expect("the panel was placed");
    assert!(frame.contains("x: 1440.0, y: 70.0"), "{frame}");
}

#[gpui::test]
fn a_failed_show_removes_the_panel(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    fake.fail("OverlayWindow::show");
    cx.update(|cx| {
        register::<PanelProbe>(cx);
        open(OpenRequest::Launcher, cx).expect("the open is scheduled");
    });
    run_until_created(WindowId::Launcher, cx);
    assert!(
        cx.update(|cx| is_open(WindowId::Launcher, cx)),
        "removed once the show fails"
    );
    cx.run_until_parked();
    cx.update(|cx| assert!(!is_open(WindowId::Launcher, cx)));
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn an_auxiliary_window_opens_centred_on_the_cursor_display(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    let screen = fake.state().screens[0];
    cx.update(|cx| {
        let mut options = WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(gpui::px(0.), gpui::px(0.)),
                gpui::size(gpui::px(720.), gpui::px(520.)),
            ))),
            ..Default::default()
        };
        present::centre_on(&mut options, Some(screen), cx);
        assert!(options.display_id == Some(gpui::DisplayId::new(1)));
        let Some(gpui::WindowBounds::Windowed(bounds)) = options.window_bounds else {
            panic!("windowed bounds expected");
        };
        // The test display is 1920x1080 and has no menu bar or Dock.
        assert_eq!(
            (bounds.origin.x, bounds.origin.y),
            (gpui::px(600.), gpui::px(280.))
        );
    });
}

#[gpui::test]
fn a_window_whose_may_close_is_false_opens_with_a_disabled_close_button(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    CLOSABLE.with(|closable| closable.set(false));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    assert!(
        fake.calls()
            .contains(&"AuxiliaryWindow::set_close_enabled false".to_owned())
    );
    CLOSABLE.with(|closable| closable.set(true));
    cx.update(|cx| sync_close_button(WindowId::Settings, cx));
    assert_eq!(
        fake.calls().last().map(String::as_str),
        Some("AuxiliaryWindow::set_close_enabled true")
    );
}

#[gpui::test]
fn an_unregistered_window_does_not_open(cx: &mut TestAppContext) {
    let result = cx.update(|cx| open(OpenRequest::Console, cx));
    assert!(matches!(
        result,
        Err(ShellError::NotRegistered(WindowId::Console))
    ));
}

#[gpui::test]
fn a_second_open_reopens_the_same_window(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    testing::open(settings("gadgets"), cx).expect("reopens");
    assert_eq!(cx.windows().len(), 1);
    let handle = probe(cx);
    cx.update(|cx| {
        let view = handle.read(cx).expect("open");
        assert_eq!(view.reopened, 1);
        assert_eq!(view.section.as_deref(), Some("gadgets"));
    });
}

#[gpui::test]
fn an_opened_window_installs_the_theme_of_its_own_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    use torchsnap_ui::theme::{Appearance, Theme};

    // The test window reports Light, so a theme left at Dark shows that
    // the open did not read the new window's appearance.
    cx.update(|cx| {
        Theme::sync(gpui::WindowAppearance::Dark, cx);
        register::<Probe>(cx);
    });
    testing::open(settings("general"), cx).expect("opens");
    assert_eq!(cx.update(|cx| Theme::of(cx).appearance), Appearance::Light);
}

#[gpui::test]
fn close_respects_may_close_and_force_close_does_not(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    CLOSABLE.with(|closable| closable.set(false));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    cx.update(|cx| {
        assert!(!close(WindowId::Settings, cx));
        assert!(is_open(WindowId::Settings, cx));
        force_close(WindowId::Settings, cx);
        assert!(!is_open(WindowId::Settings, cx));
    });
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    CLOSABLE.with(|closable| closable.set(true));
}

#[gpui::test]
fn force_close_all_removes_every_window_whatever_it_says_and_a_fading_one(cx: &mut TestAppContext) {
    CLOSABLE.with(|closable| closable.set(false));
    open_fading(cx);
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    cx.update(|cx| {
        fade::close_faded(WindowId::Launcher, cx);
        assert!(is_open(WindowId::Settings, cx));
        assert!(is_closing(WindowId::Launcher, cx));
        assert_eq!(cx.windows().len(), 2);
    });

    cx.update(force_close_all);

    cx.run_until_parked();
    assert!(cx.windows().is_empty(), "no window is left to see");
    cx.update(|cx| {
        assert!(!is_open(WindowId::Settings, cx));
        assert!(!is_closing(WindowId::Launcher, cx));
    });
    CLOSABLE.with(|closable| closable.set(true));
}

#[gpui::test]
fn force_close_all_without_a_window_does_nothing(cx: &mut TestAppContext) {
    cx.update(force_close_all);
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_window_closed_by_gpui_leaves_the_registry(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    let handle = probe(cx);
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the test closes the window the way GPUI does, past the registry"
                )]
                window.remove_window();
            })
            .expect("open");
    });
    cx.run_until_parked();
    assert!(!cx.update(|cx| is_open(WindowId::Settings, cx)));
}

#[gpui::test]
fn close_removes_the_window_and_the_entry(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    cx.update(|cx| {
        assert!(close(WindowId::Settings, cx));
        assert!(!is_open(WindowId::Settings, cx));
    });
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_request_for_another_window_is_refused_by_the_opener(cx: &mut TestAppContext) {
    cx.update(|cx| {
        register_opener(
            WindowId::Settings,
            |request, _| {
                Probe::params(request)
                    .map(|_| ())
                    .ok_or(ShellError::WrongRequest(WindowId::Settings))
            },
            cx,
        );
        open(settings("x"), cx).expect("opens");
    });
}

#[gpui::test]
fn a_snapshot_is_the_state_of_the_open_window(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("gadgets"), cx).expect("opens");
    cx.update(|cx| {
        assert_eq!(
            snapshot(WindowId::Settings, cx).expect("a snapshot"),
            serde_json::json!({"section": "gadgets"})
        );
    });
}

#[gpui::test]
fn a_snapshot_follows_a_reopen(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    testing::open(settings("gadgets"), cx).expect("reopens");
    cx.update(|cx| {
        assert_eq!(
            snapshot(WindowId::Settings, cx).expect("a snapshot"),
            serde_json::json!({"section": "gadgets"})
        );
    });
}

#[gpui::test]
fn a_snapshot_of_a_closed_or_unknown_window_is_an_error(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(matches!(
            snapshot(WindowId::Settings, cx),
            Err(ShellError::NotRegistered(WindowId::Settings))
        ));
        register::<Probe>(cx);
        assert!(matches!(
            snapshot(WindowId::Settings, cx),
            Err(ShellError::NotOpen(WindowId::Settings))
        ));
    });
}

#[gpui::test]
fn a_window_without_a_spec_has_no_snapshot(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    cx.update(|cx| {
        register_opener(WindowId::Settings, |_, _| Ok(()), cx);
        assert!(matches!(
            snapshot(WindowId::Settings, cx),
            Err(ShellError::NotOpen(WindowId::Settings))
        ));
    });
}

#[gpui::test]
fn creating_a_window_counts_and_reopening_it_does_not(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(|cx| {
        register::<Probe>(cx);
        assert_eq!(created_count(WindowId::Settings, cx), 0);
    });
    testing::open(settings("general"), cx).expect("opens");
    testing::open(settings("gadgets"), cx).expect("reopens");
    cx.update(|cx| {
        assert_eq!(created_count(WindowId::Settings, cx), 1);
        assert_eq!(shown_count(WindowId::Settings, cx), 1);
        assert!(close(WindowId::Settings, cx));
    });
    testing::open(settings("general"), cx).expect("opens again");
    cx.update(|cx| {
        assert_eq!(created_count(WindowId::Settings, cx), 2);
        assert_eq!(shown_count(WindowId::Settings, cx), 2);
    });
}

#[gpui::test]
fn a_panel_that_could_not_be_shown_is_not_counted(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    fake.fail("OverlayWindow::show");
    cx.update(register::<PanelProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("the open is scheduled");
    cx.update(|cx| {
        assert_eq!(created_count(WindowId::Launcher, cx), 0);
        assert_eq!(shown_count(WindowId::Launcher, cx), 0);
    });
}

#[gpui::test]
fn opening_a_shown_panel_again_is_not_another_show(cx: &mut TestAppContext) {
    open_fading(cx);
    testing::open(OpenRequest::Launcher, cx).expect("reopens");
    cx.update(|cx| assert_eq!(shown_count(WindowId::Launcher, cx), 1));
}

#[cfg(not(feature = "window-screenshot"))]
#[gpui::test]
fn a_build_without_the_renderer_says_so(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    cx.update(|cx| {
        assert!(matches!(
            screenshot(WindowId::Settings, std::path::Path::new("/tmp/x.png"), cx),
            Err(ShellError::NoRenderer)
        ));
    });
}

#[gpui::test]
fn a_screenshot_of_a_window_that_is_not_open_is_an_error(cx: &mut TestAppContext) {
    cx.update(|cx| {
        register::<Probe>(cx);
        assert!(matches!(
            screenshot(WindowId::Settings, std::path::Path::new("/tmp/x.png"), cx),
            Err(ShellError::NotOpen(WindowId::Settings))
        ));
    });
}

// =========================================================
// Answering once the open is decided
// =========================================================

/// What an `open_then` callback heard, in the order it heard it.
type Heard = Rc<RefCell<Vec<Result<(), String>>>>;

/// A callback for `open_then` that writes its outcome into `heard`.
fn hear(heard: &Heard) -> impl FnOnce(&Result<(), ShellError>, &mut App) + 'static {
    let heard = heard.clone();
    move |outcome, _| {
        heard
            .borrow_mut()
            .push(outcome.as_ref().map(|_| ()).map_err(ToString::to_string));
    }
}

/// A window that cannot open, as the console while collection is off.
struct Refusing;

impl Render for Refusing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for Refusing {
    const ID: WindowId = WindowId::Console;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Console).then_some(())
    }
    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn unavailable(_: &App) -> Option<String> {
        Some("collection is off".into())
    }
    fn build(_: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[gpui::test]
fn open_then_answers_an_unregistered_window_at_once_with_the_error(cx: &mut TestAppContext) {
    let heard = Heard::default();
    cx.update(|cx| {
        open_then(OpenRequest::Console, hear(&heard), cx);
        assert_eq!(
            *heard.borrow(),
            [Err("no window is registered as Console".to_owned())]
        );
    });
}

#[gpui::test]
fn open_then_answers_an_unavailable_window_at_once_with_the_error(cx: &mut TestAppContext) {
    let heard = Heard::default();
    cx.update(|cx| {
        register::<Refusing>(cx);
        open_then(OpenRequest::Console, hear(&heard), cx);
        assert_eq!(
            *heard.borrow(),
            [Err(
                "the Console window did not open: collection is off".to_owned()
            )]
        );
    });
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn open_then_on_an_open_window_answers_ok_after_its_reopen(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    let heard = Heard::default();
    let section_heard = Rc::new(RefCell::new(None));
    cx.update(|cx| {
        let hear = hear(&heard);
        let section_heard = section_heard.clone();
        open_then(
            settings("gadgets"),
            move |outcome, cx| {
                let view = registry(cx)
                    .open
                    .get(&WindowId::Settings)
                    .and_then(|handle| handle.downcast::<Probe>())
                    .and_then(|handle| handle.read(cx).ok())
                    .map(|view| view.section.clone());
                *section_heard.borrow_mut() = view;
                hear(outcome, cx);
            },
            cx,
        );
        assert_eq!(*heard.borrow(), [Ok(())]);
    });
    assert_eq!(
        *section_heard.borrow(),
        Some(Some("gadgets".to_owned())),
        "the answer came before the reopen"
    );
    assert_eq!(cx.windows().len(), 1);
}

// =========================================================
// Windows created on a later turn
// =========================================================

/// Runs the executor one task at a time until the window `id` is
/// created. The creation runs before the continuation queued behind it,
/// so the window exists here and is not shown yet.
fn run_until_created(id: WindowId, cx: &mut TestAppContext) {
    while !cx.update(|cx| is_open(id, cx)) {
        assert!(
            cx.executor().tick(),
            "the scheduler ran dry before {id:?} was created"
        );
    }
}

/// Registers the probe over GPUI's own surface and resets its build count.
fn register_probe(cx: &mut TestAppContext) {
    PROBE_BUILDS.with(|builds| builds.set(0));
    cx.update(|cx| {
        cx.set_global(Surface::gpui());
        register::<Probe>(cx);
    });
}

const NOT_OPEN: &str = "the Settings window is not open";

#[gpui::test]
fn a_window_is_created_on_a_later_turn_and_is_not_open_until_then(cx: &mut TestAppContext) {
    register_probe(cx);
    cx.update(|cx| {
        open(settings("general"), cx).expect("the open is taken");
        assert!(!is_open(WindowId::Settings, cx));
    });
    assert!(cx.windows().is_empty());

    cx.run_until_parked();

    assert_eq!(cx.windows().len(), 1);
    cx.update(|cx| {
        assert!(is_open(WindowId::Settings, cx));
        assert_eq!(shown_count(WindowId::Settings, cx), 1);
    });
}

#[gpui::test]
fn a_second_open_while_opening_creates_one_window_and_applies_the_latest_request(
    cx: &mut TestAppContext,
) {
    register_probe(cx);
    cx.update(|cx| {
        open(settings("a"), cx).expect("opens");
        open(settings("b"), cx).expect("joins the pending open");
    });
    cx.run_until_parked();

    assert_eq!(cx.windows().len(), 1);
    assert_eq!(PROBE_BUILDS.with(Cell::get), 1);
    cx.update(|cx| assert_eq!(created_count(WindowId::Settings, cx), 1));
    let handle = probe(cx);
    cx.update(|cx| {
        let view = handle.read(cx).expect("open");
        assert_eq!(view.section.as_deref(), Some("b"));
    });
}

#[gpui::test]
fn a_close_while_opening_builds_no_window(cx: &mut TestAppContext) {
    register_probe(cx);
    cx.update(|cx| {
        open(settings("general"), cx).expect("opens");
        assert!(close(WindowId::Settings, cx));
    });
    cx.run_until_parked();

    assert!(cx.windows().is_empty());
    assert_eq!(PROBE_BUILDS.with(Cell::get), 0);
    cx.update(|cx| {
        assert!(!is_open(WindowId::Settings, cx));
        assert_eq!(created_count(WindowId::Settings, cx), 0);
    });
}

#[gpui::test]
fn force_close_all_drops_a_pending_open(cx: &mut TestAppContext) {
    register_probe(cx);
    cx.update(|cx| {
        open(settings("general"), cx).expect("opens");
        force_close_all(cx);
    });
    cx.run_until_parked();

    assert!(cx.windows().is_empty());
    assert_eq!(PROBE_BUILDS.with(Cell::get), 0);
}

#[gpui::test]
fn a_close_between_creation_and_presentation_closes_the_window_and_drops_the_earlier_request(
    cx: &mut TestAppContext,
) {
    register_probe(cx);
    let heard = Heard::default();
    cx.update(|cx| {
        open_then(settings("a"), hear(&heard), cx);
        open(settings("b"), cx).expect("joins the pending open");
    });
    run_until_created(WindowId::Settings, cx);

    assert!(cx.update(|cx| close(WindowId::Settings, cx)));
    cx.run_until_parked();

    assert!(cx.windows().is_empty(), "b was opened after the close");
    assert_eq!(*heard.borrow(), [Err(NOT_OPEN.to_owned())]);
    cx.update(|cx| {
        assert_eq!(shown_count(WindowId::Settings, cx), 0);
        assert_eq!(created_count(WindowId::Settings, cx), 0);
    });

    testing::open(settings("c"), cx).expect("opens after the close");
    cx.update(|cx| assert_eq!(shown_count(WindowId::Settings, cx), 1));
    let handle = probe(cx);
    cx.update(|cx| {
        let view = handle.read(cx).expect("open");
        assert_eq!(view.section.as_deref(), Some("c"));
    });
}

#[gpui::test]
fn a_failed_creation_is_logged_and_its_waiters_hear_open_failed(cx: &mut TestAppContext) {
    register_probe(cx);
    let heard = Heard::default();
    cx.update(|cx| {
        let waiter: Waiter = Box::new(hear(&heard));
        registry(cx).opening.insert(
            WindowId::Settings,
            Opening {
                task: Task::ready(()),
                cancel: Box::new(|| {}),
                latest: None,
                waiters: vec![waiter],
            },
        );
    });

    let mut async_cx = cx.to_async();
    let records = crate::test_support::log_capture::logged_during(|| {
        finish_open::<Probe>(
            Err(anyhow::anyhow!("the display is asleep")),
            None,
            &mut async_cx,
        );
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Could not open the window: the Settings window did not open: the display is asleep"
    );
    assert_eq!(
        *heard.borrow(),
        [Err("the Settings window did not open".to_owned())]
    );
    cx.update(|cx| assert!(registry(cx).opening.is_empty()));
}

#[gpui::test]
fn open_then_answers_after_the_window_is_shown_not_before(cx: &mut TestAppContext) {
    register_probe(cx);
    let heard = Heard::default();
    cx.update(|cx| open_then(settings("general"), hear(&heard), cx));
    run_until_created(WindowId::Settings, cx);
    assert!(
        heard.borrow().is_empty(),
        "answered before the window was shown"
    );

    cx.run_until_parked();

    assert_eq!(*heard.borrow(), [Ok(())]);
    cx.update(|cx| assert_eq!(shown_count(WindowId::Settings, cx), 1));
}

#[gpui::test]
fn open_then_waiting_on_an_open_that_is_closed_hears_not_open(cx: &mut TestAppContext) {
    register_probe(cx);
    let heard = Heard::default();
    cx.update(|cx| {
        open_then(settings("general"), hear(&heard), cx);
        assert!(close(WindowId::Settings, cx));
        assert_eq!(*heard.borrow(), [Err(NOT_OPEN.to_owned())]);
    });
    cx.run_until_parked();
    assert_eq!(heard.borrow().len(), 1, "answered once");
}

#[gpui::test]
fn every_waiter_of_a_pending_open_hears_the_outcome(cx: &mut TestAppContext) {
    register_probe(cx);
    let heard = Heard::default();
    cx.update(|cx| {
        open_then(settings("a"), hear(&heard), cx);
        open_then(settings("b"), hear(&heard), cx);
        open_then(settings("c"), hear(&heard), cx);
    });
    cx.run_until_parked();

    assert_eq!(*heard.borrow(), [Ok(()), Ok(()), Ok(())]);
    assert_eq!(cx.windows().len(), 1);
}

/// A window whose build closes the settings window, as a window that
/// takes over from another could.
struct Replacing;

impl Render for Replacing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for Replacing {
    const ID: WindowId = WindowId::Update;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Update).then_some(())
    }
    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn build(_: Self::Params, _: &mut Window, cx: &mut Context<Self>) -> Self {
        force_close(WindowId::Settings, cx);
        Self
    }
    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[gpui::test]
fn a_window_closed_while_another_is_built_leaves_the_new_one_registered(cx: &mut TestAppContext) {
    register_probe(cx);
    cx.update(register::<Replacing>);
    testing::open(settings("general"), cx).expect("opens");

    testing::open(OpenRequest::Update, cx).expect("opens");

    assert_eq!(cx.windows().len(), 1);
    cx.update(|cx| {
        assert!(!is_open(WindowId::Settings, cx));
        assert!(is_open(WindowId::Update, cx));
        assert_eq!(shown_count(WindowId::Update, cx), 1);
    });
}

// =========================================================
// Screenshots wait for a fade-in
// =========================================================

/// Asks for a screenshot of the window `id` and counts the answers in
/// `answered`. Which outcome it is depends on the build's renderer, so the
/// tests only look at when it comes.
fn ask_screenshot(id: WindowId, answered: &Rc<Cell<usize>>, cx: &mut TestAppContext) {
    let answered = answered.clone();
    cx.update(|cx| {
        screenshot_then(
            id,
            std::env::temp_dir().join("torchsnap-registry-test.png"),
            move |_, _| answered.set(answered.get() + 1),
            cx,
        );
    });
}

#[gpui::test]
fn a_screenshot_during_the_fade_in_waits_until_it_has_ended(cx: &mut TestAppContext) {
    open_fading(cx);
    let answered = Rc::new(Cell::new(0));

    ask_screenshot(WindowId::Launcher, &answered, cx);
    cx.run_until_parked();
    assert_eq!(answered.get(), 0, "rendered at the start of the fade-in");

    cx.executor().advance_clock(Duration::from_millis(79));
    cx.run_until_parked();
    assert_eq!(answered.get(), 0, "rendered before the fade-in ended");

    cx.executor().advance_clock(Duration::from_millis(2));
    cx.run_until_parked();
    assert_eq!(answered.get(), 1);
}

#[gpui::test]
fn a_screenshot_after_the_fade_in_renders_at_once(cx: &mut TestAppContext) {
    open_fading(cx);
    cx.executor().advance_clock(Duration::from_millis(81));
    cx.run_until_parked();
    let answered = Rc::new(Cell::new(0));

    ask_screenshot(WindowId::Launcher, &answered, cx);

    assert_eq!(answered.get(), 1);
}

#[gpui::test]
fn a_screenshot_under_reduce_motion_renders_at_once(cx: &mut TestAppContext) {
    let _fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(true, cx);
        register::<FadePanel>(cx);
    });
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    let answered = Rc::new(Cell::new(0));

    ask_screenshot(WindowId::Launcher, &answered, cx);

    assert_eq!(answered.get(), 1);
}

#[gpui::test]
fn a_screenshot_of_a_window_without_a_fade_renders_at_once(cx: &mut TestAppContext) {
    register_probe(cx);
    testing::open(settings("general"), cx).expect("opens");
    let answered = Rc::new(Cell::new(0));

    ask_screenshot(WindowId::Settings, &answered, cx);

    assert_eq!(answered.get(), 1);
}

#[gpui::test]
fn every_screenshot_asked_during_the_fade_in_is_answered_once(cx: &mut TestAppContext) {
    open_fading(cx);
    let answered = Rc::new(Cell::new(0));
    ask_screenshot(WindowId::Launcher, &answered, cx);
    ask_screenshot(WindowId::Launcher, &answered, cx);

    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();

    assert_eq!(answered.get(), 2);
}

#[gpui::test]
fn a_screenshot_of_a_panel_that_is_created_but_not_shown_waits_for_its_fade_in(
    cx: &mut TestAppContext,
) {
    let _fake = fake_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FadePanel>(cx);
        open(OpenRequest::Launcher, cx).expect("takes the request");
    });
    run_until_created(WindowId::Launcher, cx);
    let answered = Rc::new(Cell::new(0));
    ask_screenshot(WindowId::Launcher, &answered, cx);

    cx.run_until_parked();
    assert_eq!(answered.get(), 0, "rendered while the fade-in ran");

    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(answered.get(), 1);
}

// =========================================================
// The system's close
// =========================================================

/// Asks the window of the probe to close as the system does: its close
/// button, or a close the desktop sends. Returns whether GPUI may close
/// the window at once.
fn system_close(cx: &mut TestAppContext) -> bool {
    let handle = probe(cx);
    let mut visual = gpui::VisualTestContext::from_window(handle.into(), cx);
    let closes_at_once = visual.simulate_close();
    visual.run_until_parked();
    closes_at_once
}

#[gpui::test]
fn the_systems_close_goes_through_close(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    assert!(!system_close(cx), "the registry closes the window itself");
    assert!(!cx.update(|cx| is_open(WindowId::Settings, cx)));
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_window_whose_may_close_is_false_stays_open_on_the_systems_close(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    CLOSABLE.with(|closable| closable.set(false));
    cx.update(register::<Probe>);
    testing::open(settings("general"), cx).expect("opens");
    assert!(!system_close(cx));
    assert!(cx.update(|cx| is_open(WindowId::Settings, cx)));
    CLOSABLE.with(|closable| closable.set(true));
}

// =========================================================
// The overlay's kinds: a pop-up the platform places, a dialog GPUI sizes
// =========================================================

/// A panel whose height is half the work area's, so a smaller work area
/// gives a smaller window.
struct FitProbe;

impl Render for FitProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for FitProbe {
    const ID: WindowId = WindowId::Launcher;
    const PRESENTATION: Presentation = Presentation::Panel;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Launcher).then_some(())
    }

    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }

    fn place(&mut self, work_area: Rect) -> Option<Rect> {
        Some(Rect::new(
            work_area.x,
            work_area.y,
            100.0,
            work_area.height / 2.0,
        ))
    }

    fn build(_: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }

    fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

fn dialog_platform(cx: &mut TestAppContext) -> Fake {
    let fake = fake_platform(cx);
    fake.state().overlay_creation = OverlayCreation::Dialog;
    fake
}

/// The size of the open [`FitProbe`] window. GPUI's test window takes a
/// resize into its bounds and leaves the viewport as it was.
fn fit_probe_size(cx: &mut TestAppContext) -> Size<Pixels> {
    cx.update(|cx| {
        window_handle::<FitProbe>(cx)
            .expect("the panel is open")
            .update(cx, |_, window, _| window.bounds().size)
            .expect("the window exists")
    })
}

#[gpui::test]
fn a_dialog_panel_is_sized_through_gpui_to_the_frame_on_its_display(cx: &mut TestAppContext) {
    let fake = dialog_platform(cx);
    cx.update(register::<FitProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");

    // GPUI's test display is 1920 by 1080, so the frame is half of 1080.
    assert_eq!(fit_probe_size(cx), size(px(100.), px(540.)));
    assert_eq!(
        fake.calls(),
        [
            "OverlayWindow::prepare",
            "OverlayWindow::place Rect { x: 0.0, y: 0.0, width: 100.0, height: 540.0 }",
            "OverlayWindow::show",
        ]
    );
}

#[gpui::test]
fn a_popup_panel_is_left_at_the_size_the_platform_set(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    cx.update(register::<FitProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");

    // The fake's `place` stands in for AppKit's, which sizes the window
    // itself; GPUI is not asked to. The fake's screen has a work area
    // 875 high, so the frame is 100 by 437.5.
    let placed = fake
        .calls()
        .into_iter()
        .find(|call| call.starts_with("OverlayWindow::place"))
        .expect("the panel was placed");
    assert!(placed.contains("width: 100.0, height: 437.5"), "{placed}");
    assert_ne!(fit_probe_size(cx), size(px(100.), px(437.5)));
}

#[gpui::test]
fn a_refused_place_removes_the_panel(cx: &mut TestAppContext) {
    let fake = fake_platform(cx);
    fake.fail("OverlayWindow::place");
    cx.update(register::<FitProbe>);
    let outcome = Rc::new(RefCell::new(None));
    cx.update(|cx| {
        let outcome = outcome.clone();
        open_then(
            OpenRequest::Launcher,
            move |result, _| {
                *outcome.borrow_mut() = Some(matches!(result, Err(ShellError::NotShown { .. })));
            },
            cx,
        );
    });
    cx.run_until_parked();

    assert_eq!(*outcome.borrow(), Some(true), "the show reports NotShown");
    assert!(!cx.update(|cx| is_open(WindowId::Launcher, cx)));
    assert_eq!(show_count(&fake), 0);
}

#[gpui::test]
fn a_refit_on_a_smaller_display_shrinks_the_dialog(cx: &mut TestAppContext) {
    let fake = dialog_platform(cx);
    cx.update(register::<FitProbe>);
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    assert_eq!(fit_probe_size(cx), size(px(100.), px(540.)));

    fake.state().dialog_work_area = Some(Rect::new(0.0, 0.0, 1280.0, 600.0));
    let handle = cx.update(|cx| window_handle::<FitProbe>(cx)).expect("open");
    let platform = fake.main_thread();
    refit_panel(handle, &platform, &mut cx.to_async());
    cx.run_until_parked();

    assert_eq!(fit_probe_size(cx), size(px(100.), px(300.)));
    assert!(cx.update(|cx| is_open(WindowId::Launcher, cx)));
}

#[gpui::test]
fn a_refit_leaves_a_panel_that_is_no_longer_open_alone(cx: &mut TestAppContext) {
    let fake = dialog_platform(cx);
    cx.update(|cx| {
        torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
        register::<FitProbe>(cx);
    });
    testing::open(OpenRequest::Launcher, cx).expect("opens");
    let handle = cx.update(|cx| window_handle::<FitProbe>(cx)).expect("open");
    cx.update(|cx| force_close(WindowId::Launcher, cx));
    let calls_before = fake.calls().len();

    refit_panel(handle, &fake.main_thread(), &mut cx.to_async());

    assert_eq!(fake.calls().len(), calls_before, "nothing was placed");
}
