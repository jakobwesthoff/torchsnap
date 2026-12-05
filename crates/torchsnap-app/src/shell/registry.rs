// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows that exist, at most one per [`WindowId`], and the one place
//! that removes a window.
//!
//! Each window module registers itself in its `init` (`register::<W>`),
//! so the tray, the host adapter and the control channel open windows by
//! [`OpenRequest`] without knowing their types. Every window exists only
//! while shown: closing removes it, which frees its GPU resources.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{AnyWindowHandle, App, AppContext as _, Global, Window, WindowHandle};
use torchsnap_core::control::host::{StatusReport, WindowInfo};
use torchsnap_core::control::snapshot::LauncherSnapshot;

use super::spec::{OpenRequest, ShellError, WindowId, WindowSpec};

type Opener = Rc<dyn Fn(OpenRequest, &mut App) -> Result<(), ShellError>>;
type MayClose = Rc<dyn Fn(AnyWindowHandle, &mut App) -> bool>;

struct Registered {
    open: Opener,
    may_close: Option<MayClose>,
}

/// The launcher's controls for callers that cannot import the launcher
/// window: the control channel and the host. The launcher registers them
/// in its `init`.
#[derive(Clone, Copy)]
pub struct LauncherControl {
    pub show: fn(&mut App),
    pub hide: fn(&mut App),
    pub toggle: fn(&mut App),
    pub dismiss: fn(&mut App),
    pub set_query: fn(String, &mut App),
    pub status: fn(&mut App) -> StatusReport,
    pub snapshot: fn(&mut App) -> LauncherSnapshot,
}

#[derive(Default)]
struct Registry {
    windows: BTreeMap<WindowId, Registered>,
    open: BTreeMap<WindowId, AnyWindowHandle>,
    launcher: Option<LauncherControl>,
}

impl Global for Registry {}

fn registry(cx: &mut App) -> &mut Registry {
    cx.default_global::<Registry>()
}

// =========================================================
// Registration
// =========================================================

/// Registers `W` so [`open`] can open it.
pub fn register<W: WindowSpec>(cx: &mut App) {
    let open: Opener = Rc::new(|request, cx| {
        let params = W::params(request).ok_or(ShellError::WrongRequest(W::ID))?;
        open_spec::<W>(params, cx)
    });
    let may_close: MayClose = Rc::new(|handle, cx| {
        handle
            .downcast::<W>()
            .and_then(|handle| handle.read(cx).ok().map(|view| view.may_close(cx)))
            .unwrap_or(true)
    });
    registry(cx).windows.insert(
        W::ID,
        Registered {
            open,
            may_close: Some(may_close),
        },
    );
}

/// Registers a window that opens itself through `open` rather than as a
/// [`WindowSpec`]: the launcher, until it becomes one.
pub fn register_opener(
    id: WindowId,
    open: impl Fn(OpenRequest, &mut App) -> Result<(), ShellError> + 'static,
    cx: &mut App,
) {
    registry(cx).windows.insert(
        id,
        Registered {
            open: Rc::new(open),
            may_close: None,
        },
    );
}

pub fn register_launcher_control(control: LauncherControl, cx: &mut App) {
    registry(cx).launcher = Some(control);
}

pub fn launcher_control(cx: &App) -> Option<LauncherControl> {
    cx.try_global::<Registry>()
        .and_then(|registry| registry.launcher)
}

// =========================================================
// Opening
// =========================================================

/// Opens the window `request` names, or brings the open one forward with
/// the request's parameters.
pub fn open(request: OpenRequest, cx: &mut App) -> Result<(), ShellError> {
    let id = request.window_id();
    let open = registry(cx)
        .windows
        .get(&id)
        .map(|registered| registered.open.clone())
        .ok_or(ShellError::NotRegistered(id))?;
    let result = open(request, cx);
    if let Err(error) = &result {
        log::warn!("{error}");
    }
    result
}

fn open_spec<W: WindowSpec>(params: W::Params, cx: &mut App) -> Result<(), ShellError> {
    if let Some(message) = W::unavailable(cx) {
        return Err(ShellError::OpenFailed {
            window: W::ID,
            message,
        });
    }
    let existing = registry(cx)
        .open
        .get(&W::ID)
        .and_then(|handle| handle.downcast::<W>());
    if let Some(handle) = existing {
        // Reopening consumes the parameters, so a window that went away
        // without the registry noticing is reported, not opened anew.
        let reopened = handle.update(cx, |view, window, cx| {
            view.reopen(params, window, cx);
            window.activate_window();
        });
        if reopened.is_err() {
            registry(cx).open.remove(&W::ID);
            return Err(ShellError::OpenFailed {
                window: W::ID,
                message: "the window was gone; the next open creates it".into(),
            });
        }
        return Ok(());
    }

    let options = W::options(&params, cx);
    // TODO: centre on the display under the cursor, set the collection
    // behaviour through the platform and present by `W::PRESENTATION`
    // (F7).
    let handle: WindowHandle<W> = cx
        .open_window(options, |window, cx| {
            cx.new(|cx| W::build(params, window, cx))
        })
        .map_err(|error| ShellError::OpenFailed {
            window: W::ID,
            message: error.to_string(),
        })?;
    registry(cx).open.insert(W::ID, handle.into());
    Ok(())
}

// =========================================================
// Closing
// =========================================================

/// Closes the window `id` unless its `may_close` refuses. Returns whether
/// it is closed afterwards.
pub fn close(id: WindowId, cx: &mut App) -> bool {
    let Some(handle) = registry(cx).open.get(&id).copied() else {
        return true;
    };
    let may_close = registry(cx)
        .windows
        .get(&id)
        .and_then(|registered| registered.may_close.clone());
    if let Some(may_close) = may_close
        && !may_close(handle, cx)
    {
        return false;
    }
    force_close(id, cx);
    true
}

/// Closes the window `id` whatever its `may_close` says: quit, and a
/// window that finished its job.
pub fn force_close(id: WindowId, cx: &mut App) {
    if let Some(handle) = registry(cx).open.remove(&id) {
        handle.update(cx, |_, window, _| remove_window(window)).ok();
    }
}

/// Removes `window`. Every window leaves through here (the architecture
/// test allows `remove_window` nowhere else), so the registry's view of
/// what is open stays true.
pub fn remove_window(window: &mut Window) {
    window.remove_window();
}

/// Called from a window's should-close handler and after GPUI closed a
/// window by itself, so the entry does not outlive the window.
pub fn forget(id: WindowId, cx: &mut App) {
    registry(cx).open.remove(&id);
}

// =========================================================
// Listing
// =========================================================

/// The open windows other than the launcher, which the launcher reports
/// itself.
pub fn list(cx: &mut App) -> Vec<WindowInfo> {
    let open: Vec<(WindowId, AnyWindowHandle)> = registry(cx)
        .open
        .iter()
        .map(|(id, handle)| (*id, *handle))
        .collect();
    open.into_iter()
        .filter_map(|(id, handle)| {
            handle
                .update(cx, |_, window, _| WindowInfo {
                    label: id.label().to_owned(),
                    title: String::new(),
                    visible: true,
                    focused: window.is_window_active(),
                })
                .ok()
        })
        .collect()
}

pub fn is_open(id: WindowId, cx: &App) -> bool {
    cx.try_global::<Registry>()
        .is_some_and(|registry| registry.open.contains_key(&id))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{Context, IntoElement, Render, TestAppContext, WindowOptions, div};

    use super::*;
    use crate::shell::spec::Presentation;

    /// A settings-like window that counts its reopens and can refuse to
    /// close.
    struct Probe {
        section: Option<String>,
        reopened: usize,
        closable: Rc<Cell<bool>>,
    }

    thread_local! {
        static CLOSABLE: Rc<Cell<bool>> = Rc::new(Cell::new(true));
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

    #[gpui::test]
    fn an_unregistered_window_does_not_open(cx: &mut TestAppContext) {
        let result = cx.update(|cx| open(OpenRequest::Console, cx));
        assert_eq!(result, Err(ShellError::NotRegistered(WindowId::Console)));
    }

    #[gpui::test]
    fn a_second_open_reopens_the_same_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            open(settings("gadgets"), cx).expect("reopens");
        });
        assert_eq!(cx.windows().len(), 1);
        let handle = probe(cx);
        cx.update(|cx| {
            let view = handle.read(cx).expect("open");
            assert_eq!(view.reopened, 1);
            assert_eq!(view.section.as_deref(), Some("gadgets"));
        });
    }

    #[gpui::test]
    fn close_respects_may_close_and_force_close_does_not(cx: &mut TestAppContext) {
        CLOSABLE.with(|closable| closable.set(false));
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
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
    fn close_removes_the_window_and_the_entry(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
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
            assert_eq!(open(settings("x"), cx), Ok(()));
        });
    }
}
