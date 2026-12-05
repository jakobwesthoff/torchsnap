// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LauncherJobs`: the launcher's port calls that run gadget code or read
//! and decode bytes a gadget supplied.
//!
//! Both run on a [`BlockingPool`], core's blocking pool in the app. A
//! panic in such a job comes back as a failed task instead of reaching
//! GPUI's background threads, where it would abort the process.
//!
//! The struct keeps no state a view observes, so it is not an entity. The
//! caller owns the returned tasks and decides when to drop them; a job
//! that already started runs to its end and its result is discarded.

use std::sync::Arc;

use gpui::{App, RenderImage, Task};
use torchsnap_core::error::{Chain, SharedError};

use crate::bridge::call::BlockingPool;
use crate::ports::launcher::{ActionSlot, EntryIcon, LauncherPort, PostAction};
use crate::shared::launcher_parts::icons;

#[derive(Clone)]
pub struct LauncherJobs {
    port: Arc<dyn LauncherPort>,
    pool: BlockingPool,
}

impl LauncherJobs {
    pub fn new(port: Arc<dyn LauncherPort>) -> Self {
        Self::with_pool(port, BlockingPool::Core)
    }

    pub fn with_pool(port: Arc<dyn LauncherPort>, pool: BlockingPool) -> Self {
        Self { port, pool }
    }

    /// The same jobs on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(self) -> Self {
        Self {
            pool: BlockingPool::TestExecutor,
            ..self
        }
    }

    /// Runs `slot` of the entry `source`/`entry_id`. A job that panicked or
    /// was lost answers with the failure the footer shows.
    pub fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
        cx: &App,
    ) -> Task<Result<PostAction, SharedError>> {
        let port = self.port.clone();
        let (source, entry_id) = (source.to_owned(), entry_id.to_owned());
        let job = self
            .pool
            .run(cx, move || port.execute(&source, &entry_id, slot));
        cx.background_executor().spawn(async move {
            match job.await {
                Ok(outcome) => outcome,
                Err(failure) => Err(SharedError::from(failure)),
            }
        })
    }

    /// The icon behind `request`, read and decoded to `pixel_size` square
    /// in one job. `None` when it cannot be read or decoded, and when the
    /// job panicked: the row then shows the fallback icon.
    pub fn icon(
        &self,
        request: EntryIcon,
        pixel_size: u32,
        cx: &App,
    ) -> Task<Option<Arc<RenderImage>>> {
        let port = self.port.clone();
        let job = self.pool.run(cx, move || {
            port.icon_bytes(&request)
                .and_then(|bytes| icons::decode_icon(&bytes, pixel_size))
                .map(Arc::new)
        });
        cx.background_executor().spawn(async move {
            job.await.unwrap_or_else(|failure| {
                log::warn!("loading an icon failed: {}", Chain(&failure));
                None
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::ports::launcher::{IconBytes, SearchHandle, SearchSink};

    /// A port whose calls would fail the test if they ran.
    struct Unreachable;

    impl LauncherPort for Unreachable {
        fn search(&self, _: String, _: SearchSink) -> SearchHandle {
            unreachable!("the jobs never search")
        }

        fn execute(&self, _: &str, _: &str, _: ActionSlot) -> Result<PostAction, SharedError> {
            unreachable!("a lost job never runs")
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            unreachable!("a lost job never runs")
        }

        fn setting(&self, _: &str) -> Option<serde_json::Value> {
            None
        }
    }

    fn lost_jobs() -> LauncherJobs {
        LauncherJobs::with_pool(Arc::new(Unreachable), BlockingPool::Failing)
    }

    #[gpui::test]
    async fn a_lost_action_answers_with_the_failure_the_footer_shows(cx: &mut TestAppContext) {
        let outcome = cx
            .update(|cx| lost_jobs().execute("source", "entry", ActionSlot::Primary, cx))
            .await;

        let error = outcome.expect_err("the job was lost");
        assert_eq!(error.to_string(), "a background task failed");
    }

    #[gpui::test]
    async fn a_lost_icon_job_answers_with_no_icon(cx: &mut TestAppContext) {
        let icon = EntryIcon::AssetIcon("app.png".into());

        let image = cx.update(|cx| lost_jobs().icon(icon, 32, cx)).await;

        assert!(image.is_none());
    }
}
