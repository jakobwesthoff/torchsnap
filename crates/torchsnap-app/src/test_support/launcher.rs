// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeLauncher`: a `LauncherPort` for tests that need one and never look at
//! it. A search finds nothing, an action keeps the launcher open, no icon can
//! be read and every view is refused.

use torchsnap_base::error::SharedError;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

use crate::ports::launcher::{
    IconBytes, LauncherPort, OpenRefused, OpenView, PostAction, SearchHandle, SearchMessage,
    SearchSink, ViewHandle, ViewSink,
};

pub struct FakeLauncher;

impl LauncherPort for FakeLauncher {
    fn search(&self, _: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(&self, _: &EntryRef, _: Slot, _: UserStamp) -> Result<PostAction, SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: UserStamp,
    ) -> Result<PostAction, SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    fn open_view(
        &self,
        _: &GadgetId,
        _: OpenView,
        _: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        Err(OpenRefused::Closed)
    }
}
