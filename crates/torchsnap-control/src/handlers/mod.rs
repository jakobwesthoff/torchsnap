// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

mod entry;
mod info;
mod key;
mod launcher;
mod query;
mod snapshot;
mod status;
mod view_trace;
mod window;
mod windows;

use super::handler::HandlerRegistry;

/// Register all built-in control API method handlers.
pub fn register_all(registry: &mut HandlerRegistry) {
    registry.register("show", launcher::ShowHandler);
    registry.register("hide", launcher::HideHandler);
    registry.register("toggle", launcher::ToggleHandler);
    registry.register("dismiss", launcher::DismissHandler);
    registry.register("query", query::QueryHandler);
    registry.register("key", key::KeyHandler);
    registry.register("select", entry::SelectHandler);
    registry.register("run", entry::RunHandler);
    registry.register("status", status::StatusHandler);
    registry.register("windows", windows::WindowsHandler);
    registry.register("info", info::InfoHandler);
    registry.register("snapshot", snapshot::SnapshotHandler);
    registry.register("view.trace", view_trace::ViewTraceHandler);
    registry.register("window.open", window::OpenHandler);
    registry.register("window.close", window::CloseHandler);
    registry.register("window.snapshot", window::SnapshotHandler);
    registry.register("window.screenshot", window::ScreenshotHandler);
}
