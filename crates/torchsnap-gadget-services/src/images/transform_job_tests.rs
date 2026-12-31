// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::Ordering;
use std::sync::mpsc;

use image::{DynamicImage, ImageFormat as Codec};
use torchsnap_base::blob::MemoryBlob;
use torchsnap_base::runtime::block_on;

use super::super::image_pool::MAX_WAITING_PER_SOURCE;
use super::super::test_pictures::encoded;
use super::*;

/// A test waits for another thread no longer than this.
const WAIT: Duration = Duration::from_secs(10);

fn source() -> DecodeSource {
    DecodeSource::Gadget(torchsnap_gadget_manifest::test_support::gid("pictures"))
}

fn pool() -> &'static ImagePool {
    Box::leak(Box::new(ImagePool::new(1)))
}

fn other(why: &str) -> ImageError {
    ImageError::Other(why.to_owned())
}

#[test]
fn a_transformation_runs_on_the_pool() {
    let png = encoded(&DynamicImage::new_rgb8(8, 6), Codec::Png);
    let blob = Arc::new(MemoryBlob::new(png));
    let fit_within = Some(ImageSize {
        width: 4,
        height: 4,
    });

    let transformed = block_on(transform_on(
        pool(),
        source(),
        blob,
        OutputFormat::Png,
        fit_within,
    ));

    let size = transformed.expect("transforms").size;
    assert_eq!((size.width, size.height), (4, 3));
}

#[test]
fn a_panic_of_the_work_is_an_error() {
    let result = block_on(run_on(pool(), source(), |_| -> Result<(), _> {
        panic!("a broken picture")
    }));

    assert_eq!(result, Err(other("the decoder failed")));
}

type Work = Box<dyn FnOnce(&Arc<AtomicBool>) -> Result<(), ImageError> + Send>;

/// The test's side of [`waiting_work`].
struct Waiting {
    started: mpsc::Receiver<()>,
    release: mpsc::Sender<()>,
    /// Whether the work was told to end, sent once it is released.
    told_to_end: mpsc::Receiver<bool>,
}

/// Work that waits for the test.
fn waiting_work() -> (Work, Waiting) {
    let (started, has_started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (report, ended) = mpsc::channel();
    let work = move |abort: &Arc<AtomicBool>| {
        started.send(()).expect("the test listens");
        released.recv_timeout(WAIT).expect("the test releases");
        report
            .send(abort.load(Ordering::Relaxed))
            .expect("the test listens");
        Ok(())
    };
    let waiting = Waiting {
        started: has_started,
        release,
        told_to_end: ended,
    };
    (Box::new(work), waiting)
}

/// The paused clock of the runtime runs ahead to the deadline at once, as no
/// task of it has anything to do.
#[tokio::test(start_paused = true)]
async fn a_transformation_past_its_time_is_ended() {
    let (work, waiting) = waiting_work();
    let mut waited = Box::pin(run_on(pool(), source(), work));
    tokio::select! {
        biased;
        _ = &mut waited => panic!("the work waits"),
        () = std::future::ready(()) => {}
    }
    // Blocks the runtime, so its clock stands still until a thread has the
    // job.
    waiting
        .started
        .recv_timeout(WAIT)
        .expect("a thread takes it");

    let result = waited.await;

    assert_eq!(result, Err(other("the picture took too long")));
    waiting.release.send(()).expect("the work waits");
    assert_eq!(waiting.told_to_end.recv_timeout(WAIT), Ok(true));
}

#[test]
fn a_dropped_transformation_is_told_to_end() {
    let (work, waiting) = waiting_work();
    let pool = pool();
    let mut waited = Box::pin(run_on(pool, source(), work));
    block_on(async {
        tokio::select! {
            biased;
            _ = &mut waited => panic!("the work waits"),
            () = std::future::ready(()) => {}
        }
    });
    waiting
        .started
        .recv_timeout(WAIT)
        .expect("a thread takes it");

    drop(waited);

    waiting.release.send(()).expect("the work waits");
    assert_eq!(waiting.told_to_end.recv_timeout(WAIT), Ok(true));
}

#[test]
fn a_transformation_the_pool_refuses_says_that_too_many_wait() {
    let pool = pool();
    let (blocker, waiting) = waiting_work();
    let running = pool
        .spawn_for(source(), move || blocker(&Arc::default()))
        .expect("the pool takes it");
    waiting
        .started
        .recv_timeout(WAIT)
        .expect("a thread takes it");
    let queued: Vec<_> = (0..MAX_WAITING_PER_SOURCE)
        .map(|_| pool.spawn_for(source(), || ()).expect("the pool takes it"))
        .collect();

    let result = block_on(run_on(pool, source(), |_| -> Result<(), _> { Ok(()) }));

    assert_eq!(result, Err(other("too many pictures wait to be decoded")));
    waiting.release.send(()).expect("the work waits");
    block_on(running)
        .expect("the blocker ends")
        .expect("and succeeds");
    for job in queued {
        block_on(job).expect("a queued job runs");
    }
}

#[test]
fn a_dropped_transformation_that_waits_never_runs() {
    let pool = pool();
    let (blocker, waiting) = waiting_work();
    let running = pool
        .spawn_for(source(), move || blocker(&Arc::default()))
        .expect("the pool takes it");
    waiting
        .started
        .recv_timeout(WAIT)
        .expect("a thread takes it");
    let (ran, has_run) = mpsc::channel::<()>();
    let mut waited = Box::pin(run_on(pool, source(), move |_| -> Result<(), _> {
        ran.send(()).expect("the test listens");
        Ok(())
    }));
    block_on(async {
        tokio::select! {
            biased;
            _ = &mut waited => panic!("the only thread is taken"),
            () = std::future::ready(()) => {}
        }
    });

    drop(waited);

    assert_eq!(pool.pending(), 1);
    waiting.release.send(()).expect("the work waits");
    block_on(running)
        .expect("the blocker ends")
        .expect("and succeeds");
    assert_eq!(
        has_run.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}
