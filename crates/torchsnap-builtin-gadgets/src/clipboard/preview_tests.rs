// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the bounded preview decode and of its run on the image pool.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use image::error::{ImageError, LimitErrorKind};
use image::{DynamicImage, RgbImage};

use super::*;
use torchsnap_base::runtime::IMAGE_DECODE_THREAD;

/// Long enough for any job of these tests; only reached when one hangs.
const JOB_TIMEOUT: Duration = Duration::from_secs(10);

fn save_png(dir: &Path, name: &str, image: &DynamicImage) -> PathBuf {
    let path = dir.join(name);
    image
        .save_with_format(&path, ImageFormat::Png)
        .expect("save a test PNG");
    path
}

/// A smooth gradient, which PNG compresses well.
fn gradient(width: u32, height: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    }))
}

/// Pixels from a fixed pseudo-random sequence, which PNG cannot compress.
fn noise(width: u32, height: u32) -> DynamicImage {
    let mut state: u32 = 0x2545_f491;
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |_, _| {
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 24) as u8
        };
        image::Rgb([next(), next(), next()])
    }))
}

/// A 1 x 1 PNG whose header claims `width` x `height`, with a matching
/// checksum, so a decoder trusts the header until it reads the pixels.
fn claiming(dir: &Path, width: u32, height: u32) -> PathBuf {
    let mut png = Vec::new();
    gradient(1, 1)
        .write_to(Cursor::new(&mut png), ImageFormat::Png)
        .expect("encode");
    // Signature (8), IHDR length (4) and type (4), then width and height.
    png[16..20].copy_from_slice(&width.to_be_bytes());
    png[20..24].copy_from_slice(&height.to_be_bytes());
    let mut crc = flate2::Crc::new();
    crc.update(&png[12..29]);
    png[29..33].copy_from_slice(&crc.sum().to_be_bytes());
    let path = dir.join(format!("claims-{width}x{height}.png"));
    std::fs::write(&path, &png).expect("write the crafted PNG");
    path
}

fn decoded_size(png: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png).expect("a PNG");
    (image.width(), image.height())
}

// ----- the size ---------------------------------------------------------------

#[test]
fn a_preview_keeps_the_aspect_with_the_long_side_at_most_the_limit() {
    assert_eq!(preview_size(6016, 3384, 2048), (2048, 1152));
    assert_eq!(preview_size(3384, 6016, 2048), (1152, 2048));
    assert_eq!(preview_size(10_000, 1, 2048), (2048, 1));
    assert_eq!(preview_size(1000, 800, 2048), (1000, 800));
    assert_eq!(preview_size(2048, 2048, 2048), (2048, 2048));
    assert_eq!(preview_size(4000, 3000, 1024), (1024, 768));
}

// ----- the decode -------------------------------------------------------------

#[test]
fn a_large_image_is_scaled_to_2048_on_its_long_side() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = save_png(dir.path(), "wide.png", &gradient(2400, 1350));

    let preview = read_preview(&path).expect("a preview");

    assert_eq!((preview.width, preview.height), (2400, 1350));
    assert_eq!(decoded_size(&preview.png), (2048, 1152));
    assert!(preview.png.len() as u64 <= MAX_IMAGE_BYTES);
}

#[test]
fn a_header_claiming_a_huge_image_is_refused_before_its_pixels_are_read() {
    let dir = tempfile::tempdir().expect("tempdir");
    for (width, height) in [(30_000, 30_000), (17_000, 100)] {
        let error = read_preview(&claiming(dir.path(), width, height))
            .err()
            .expect("refused");

        let refusal = error.downcast_ref::<ImageError>();
        assert!(
            matches!(refusal, Some(ImageError::Limits(limit)) if limit.kind() == LimitErrorKind::DimensionError),
            "{width} x {height}: {error:#}"
        );
    }
}

#[test]
fn a_preview_over_the_cap_steps_down_to_1448_then_1024() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Longer than the 1448 step, so every step encodes a size of its own.
    // The steps go by the long side alone, so a flat strip takes the same
    // path as a square at a fraction of the pixels to encode. A preview is
    // never scaled up, so the 2048 step keeps the 1600 pixels;
    // `a_large_image_is_scaled_to_2048_on_its_long_side` covers the scale
    // to 2048. Noise does not compress, so each smaller step is a smaller
    // file.
    let image = noise(1600, 200);
    let path = save_png(dir.path(), "noise.png", &image);
    let size_at = |side| {
        let (width, height) = preview_size(1600, 200, side);
        encode_preview(&image, width, height)
            .expect("encodes")
            .len() as u64
    };
    let (at_2048, at_1448, at_1024) = (size_at(2048), size_at(1448), size_at(1024));
    assert!(
        at_2048 > at_1448 && at_1448 > at_1024,
        "noise shrinks with its size"
    );

    let between = read_preview_within(&path, at_1448).expect("a preview");
    assert_eq!(decoded_size(&between.png), (1448, 181));
    let smallest = read_preview_within(&path, at_1024).expect("a preview");
    assert_eq!(decoded_size(&smallest.png), (1024, 128));
    let error = read_preview_within(&path, at_1024 - 1)
        .err()
        .expect("too large at every size");
    assert!(
        format!("{error:#}").contains("even at 1024 pixels"),
        "{error:#}"
    );
}

#[test]
fn a_small_stored_png_goes_out_as_it_is() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = save_png(dir.path(), "small.png", &gradient(300, 200));

    let preview = read_preview(&path).expect("a preview");

    assert_eq!(&preview.png[..], &std::fs::read(&path).expect("reads")[..]);
    assert_eq!((preview.width, preview.height), (300, 200));
}

#[test]
fn a_missing_file_and_a_file_that_is_no_png_have_no_preview() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(read_preview(&dir.path().join("gone.png")).is_err());

    let text = dir.path().join("text.png");
    std::fs::write(&text, b"plain text, not a picture").expect("write");
    assert!(read_preview(&text).is_err());
}

// ----- the pool ---------------------------------------------------------------

/// A pool of one thread of the test's own, so a held or hung job cannot
/// reach another test.
fn pool() -> &'static ImagePool {
    Box::leak(Box::new(ImagePool::new(1)))
}

fn never() -> Deadline {
    Arc::new(|| Box::pin(std::future::pending()))
}

/// A deadline the test fires.
fn fired_by_hand() -> (tokio::sync::watch::Sender<bool>, Deadline) {
    let (fire, armed) = tokio::sync::watch::channel(false);
    let deadline: Deadline = Arc::new(move || {
        let mut armed = armed.clone();
        Box::pin(async move {
            torchsnap_base::best_effort::discard(
                armed.wait_for(|fired| *fired).await,
                "a dropped sender never fires",
            );
        })
    });
    (fire, deadline)
}

fn small_preview() -> Preview {
    Preview {
        png: Arc::from(&b"png"[..]),
        width: 3,
        height: 2,
    }
}

/// Starts a preview whose outcome arrives on the returned channel.
fn start(previews: &Previews) -> (Option<PreviewJob>, mpsc::Receiver<Option<Preview>>) {
    let (sender, outcomes) = mpsc::channel();
    let job = previews.start(PathBuf::from("/stored.png"), move |preview| {
        sender.send(preview).expect("the test waits");
    });
    (job, outcomes)
}

#[test]
fn a_preview_is_decoded_on_the_pool_and_handed_over() {
    let thread = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&thread);
    let previews = Previews::new(
        pool(),
        Arc::new(move |path| {
            assert_eq!(path, Path::new("/stored.png"));
            *seen.lock().unwrap() = std::thread::current().name().map(str::to_owned);
            Ok(small_preview())
        }),
        never(),
    );

    let (job, outcomes) = start(&previews);

    let preview = outcomes
        .recv_timeout(JOB_TIMEOUT)
        .expect("an outcome")
        .expect("a preview");
    assert_eq!(&preview.png[..], b"png");
    assert_eq!(thread.lock().unwrap().as_deref(), Some(IMAGE_DECODE_THREAD));
    drop(job);
}

#[test]
fn a_decode_that_fails_or_panics_hands_over_no_preview() {
    let failing = Previews::new(
        pool(),
        Arc::new(|_| anyhow::bail!("not a picture")),
        never(),
    );
    let (_job, outcomes) = start(&failing);
    assert!(
        outcomes
            .recv_timeout(JOB_TIMEOUT)
            .expect("an outcome")
            .is_none()
    );

    let panicking = Previews::new(
        pool(),
        Arc::new(|_| panic!("the decoder panics on purpose")),
        never(),
    );
    let (_job, outcomes) = start(&panicking);
    assert!(
        outcomes
            .recv_timeout(JOB_TIMEOUT)
            .expect("an outcome")
            .is_none()
    );
}

#[test]
fn a_decode_past_the_deadline_hands_over_no_preview() {
    let (release, held) = mpsc::channel::<()>();
    let held = Arc::new(std::sync::Mutex::new(held));
    let (fire, deadline) = fired_by_hand();
    let previews = Previews::new(
        pool(),
        Arc::new(move |_| {
            torchsnap_base::best_effort::discard(
                held.lock().unwrap().recv(),
                "the test ends the hold",
            );
            Ok(small_preview())
        }),
        deadline,
    );
    let (_job, outcomes) = start(&previews);

    fire.send(true).expect("the waiter listens");

    assert!(
        outcomes
            .recv_timeout(JOB_TIMEOUT)
            .expect("an outcome")
            .is_none()
    );
    drop(release);
}

#[test]
fn a_dropped_job_that_waited_for_its_turn_never_runs_and_reports_nothing() {
    let pool = pool();
    let (release, blocked) = mpsc::channel::<()>();
    let blocker = pool
        .spawn_for(DecodeSource::Website("blocker.example".into()), move || {
            torchsnap_base::best_effort::discard(blocked.recv(), "the test ends the hold");
        })
        .expect("the pool takes the blocker");
    let decoded = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&decoded);
    let previews = Previews::new(
        pool,
        Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(small_preview())
        }),
        never(),
    );
    let (job, outcomes) = start(&previews);

    drop(job.expect("queued behind the blocker"));
    drop(release);
    // A later job of the clipboard's share runs after the dropped one would
    // have.
    pool.run_blocking(DecodeSource::Gadget(ID.clone()), || (), JOB_TIMEOUT)
        .expect("the share runs on");

    assert_eq!(decoded.load(Ordering::SeqCst), 0);
    assert!(
        outcomes.try_recv().is_err(),
        "nobody hears of a dropped job"
    );
    drop(blocker);
}

#[test]
fn a_job_dropped_while_its_waiter_looks_for_an_answer_reports_nothing() {
    let (release, held) = mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    // The waiter asks for the deadline last, after it looked for a stop and
    // for an answer. Dropping the job there and ending the deadline at once
    // is the drop that a waiter in the middle of its look sees.
    let (hand_over, handed) = mpsc::channel::<PreviewJob>();
    let handed = Arc::new(std::sync::Mutex::new(handed));
    let deadline: Deadline = Arc::new(move || {
        let handed = Arc::clone(&handed);
        Box::pin(async move {
            drop(
                handed
                    .lock()
                    .unwrap()
                    .recv()
                    .expect("the test hands it over"),
            );
        })
    });
    let previews = Previews::new(
        pool(),
        Arc::new(move |_| {
            torchsnap_base::best_effort::discard(
                held.lock().unwrap().recv(),
                "the test ends the hold",
            );
            Ok(small_preview())
        }),
        deadline,
    );
    let (job, outcomes) = start(&previews);

    hand_over
        .send(job.expect("the pool takes the job"))
        .expect("the deadline waits for it");

    assert_eq!(
        outcomes.recv_timeout(JOB_TIMEOUT).err(),
        Some(mpsc::RecvTimeoutError::Disconnected),
        "nobody hears of a dropped job"
    );
    drop(release);
}
