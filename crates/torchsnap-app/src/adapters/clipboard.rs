// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard in core's types, over the service of
//! `torchsnap-platform`, which has types of its own.

use std::sync::Arc;

use torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipboardChange, ContentOrigin, OnChange, WatchHandle, WriteMarks,
};
use torchsnap_platform as platform;

/// The system clipboard of the clipboard gadget.
pub struct PlatformClipboard(pub Arc<dyn platform::Clipboard>);

impl SystemClipboard for PlatformClipboard {
    fn watch(&self, on_change: OnChange) -> anyhow::Result<WatchHandle> {
        Ok(watch(self.0.as_ref(), on_change)?)
    }

    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> anyhow::Result<()> {
        Ok(write(self.0.as_ref(), contents, marks)?)
    }
}

/// Watches the platform's clipboard and calls `on_change` with each change
/// in core's types.
pub(super) fn watch(
    clipboard: &dyn platform::Clipboard,
    mut on_change: OnChange,
) -> platform::PlatformResult<WatchHandle> {
    let watch = clipboard.watch(Box::new(move |change| on_change(core_change(change))))?;
    Ok(WatchHandle::new(move || drop(watch)))
}

/// Puts core's `contents` on the platform's clipboard as one copy, with
/// `marks` beside them.
pub(super) fn write(
    clipboard: &dyn platform::Clipboard,
    contents: Vec<ClipContent>,
    marks: &WriteMarks,
) -> platform::PlatformResult<()> {
    let contents = contents.into_iter().map(platform_content).collect();
    let marks = platform::WriteMarks {
        own_write: marks.own_write,
        concealed: marks.concealed,
    };
    clipboard.write(contents, &marks)
}

fn core_change(change: platform::ClipboardChange) -> ClipboardChange {
    let platform::ClipboardChange { contents, origin } = change;
    ClipboardChange {
        contents: contents.into_iter().map(core_content).collect(),
        origin: ContentOrigin {
            own_write: origin.own_write,
            concealed: origin.concealed,
            transient: origin.transient,
            auto_generated: origin.auto_generated,
            source_app: origin.source_app,
        },
    }
}

fn core_content(content: platform::ClipContent) -> ClipContent {
    match content {
        platform::ClipContent::Text(text) => ClipContent::Text(text),
        platform::ClipContent::Html(html) => ClipContent::Html(html),
        platform::ClipContent::Rtf(rtf) => ClipContent::Rtf(rtf),
        platform::ClipContent::Files(paths) => ClipContent::Files(paths),
        platform::ClipContent::Image(png) => ClipContent::Image(png),
    }
}

fn platform_content(content: ClipContent) -> platform::ClipContent {
    match content {
        ClipContent::Text(text) => platform::ClipContent::Text(text),
        ClipContent::Html(html) => platform::ClipContent::Html(html),
        ClipContent::Rtf(rtf) => platform::ClipContent::Rtf(rtf),
        ClipContent::Files(paths) => platform::ClipContent::Files(paths),
        ClipContent::Image(png) => platform::ClipContent::Image(png),
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
