// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use std::sync::Arc;

use crate::host_api::host::testing::{PickBehaviour, RecordingHost};
use tempfile::TempDir;

use super::*;
use crate::caps::MAX_OPEN_READERS;

/// A cap that may pick and read nothing else, on a host that answers the
/// panel as `script` says.
fn picking(
    tmp: &TempDir,
    script: impl IntoIterator<Item = PickBehaviour>,
) -> (Arc<FilesystemCap>, Arc<RecordingHost>) {
    let host = Arc::new(RecordingHost::rooted_at(tmp.path()));
    host.pick_script
        .lock()
        .expect("not poisoned")
        .extend(script);
    let resolver = torchsnap_base::paths::GadgetPaths {
        platform: Arc::new(torchsnap_base::paths::PlatformPaths {
            home: tmp.path().join("home"),
            xdg_config: tmp.path().join("xdg-config"),
            xdg_data: tmp.path().join("xdg-data"),
        }),
        gadget_data: tmp.path().join("gadget-data"),
        gadget_archive: tmp.path().join("gadget-archive"),
    };
    let cap = FilesystemCap::new(&[], &resolver)
        .expect("an empty pattern list compiles")
        .with_file_picker(host.clone());
    (Arc::new(cap), host)
}

fn file_named(tmp: &TempDir, name: &str, content: &[u8]) -> PathBuf {
    let path = tmp.path().join(name);
    std::fs::write(&path, content).expect("write");
    path
}

fn exts(listed: &[&str]) -> Vec<String> {
    listed
        .iter()
        .map(|extension| (*extension).to_owned())
        .collect()
}

async fn picked(
    cap: &Arc<FilesystemCap>,
    extensions: &[&str],
) -> Result<Option<PickedFile>, PickCapError> {
    cap.start_pick(exts(extensions))
        .expect("the panel is not open")
        .await
        .expect("the cap's task delivers")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_good_pick_opens_exactly_that_file() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "words.txt", b"hello");
    let (cap, host) = picking(&tmp, [PickBehaviour::Choose(path)]);

    let picked = picked(&cap, &["txt", "gz"])
        .await
        .expect("a good pick")
        .expect("a file");

    assert_eq!(picked.name, "words.txt");
    assert_eq!(picked.file.size(), 5);
    assert_eq!(picked.file.read_at(0, 16).expect("read"), b"hello");
    assert_eq!(host.calls(), ["pick_file Choose"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_extension_counts_whatever_its_case() {
    let tmp = TempDir::new().expect("tempdir");
    let archive = file_named(&tmp, "de-en.txt.gz", b"x");
    let shouted = file_named(&tmp, "DE-EN.TXT", b"x");
    let (cap, _) = picking(
        &tmp,
        [
            PickBehaviour::Choose(archive),
            PickBehaviour::Choose(shouted),
        ],
    );

    let first = picked(&cap, &["gz"]).await.expect("gz is listed");
    let second = picked(&cap, &["txt"])
        .await
        .expect("txt is listed in any case");

    assert_eq!(first.expect("a file").name, "de-en.txt.gz");
    assert_eq!(second.expect("a file").name, "DE-EN.TXT");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_inner_extension_does_not_count() {
    let tmp = TempDir::new().expect("tempdir");
    let archive = file_named(&tmp, "de-en.txt.gz", b"x");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(archive)]);

    let refused = picked(&cap, &["txt"]).await.expect_err("gz is the last");

    assert!(
        matches!(refused, PickCapError::WrongExtension { .. }),
        "{refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_extension_names_the_file_and_what_was_asked_for() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "notes.pdf", b"x");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(path)]);

    let refused = picked(&cap, &["txt", "gz"]).await.expect_err("a pdf");

    assert_eq!(
        refused.guest_message(),
        "notes.pdf is not a .txt or .gz file"
    );
}

#[test]
fn the_wanted_extensions_read_as_a_phrase() {
    assert_eq!(describe_wanted(&exts(&["txt"])), "a .txt file");
    assert_eq!(describe_wanted(&exts(&["txt", "gz"])), "a .txt or .gz file");
    assert_eq!(
        describe_wanted(&exts(&["txt", "gz", "zip"])),
        "a .txt, .gz or .zip file"
    );
    assert_eq!(describe_wanted(&[]), "a file");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_without_an_extension_is_wrong_unless_any_file_is_asked_for() {
    let tmp = TempDir::new().expect("tempdir");
    let bare = file_named(&tmp, "README", b"x");
    let (cap, _) = picking(
        &tmp,
        [
            PickBehaviour::Choose(bare.clone()),
            PickBehaviour::Choose(bare),
        ],
    );

    let refused = picked(&cap, &["txt"]).await.expect_err("no extension");
    let any = picked(&cap, &[])
        .await
        .expect("an empty list takes any file");

    assert!(matches!(refused, PickCapError::WrongExtension { .. }));
    assert_eq!(any.expect("a file").name, "README");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_extension_may_carry_a_dot() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "a.txt", b"x");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(path)]);

    picked(&cap, &[".txt"])
        .await
        .expect("a dotted entry matches");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_panel_gives_no_file() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, _) = picking(&tmp, [PickBehaviour::Cancel]);

    assert!(picked(&cap, &["txt"]).await.expect("no error").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panel_that_cannot_be_shown_says_why() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, _) = picking(&tmp, [PickBehaviour::Fail("no display".into())]);

    let failed = picked(&cap, &["txt"]).await.expect_err("no panel");

    assert!(matches!(failed, PickCapError::Panel(_)), "{failed:?}");
    assert_eq!(failed.guest_message(), "the file panel failed: no display");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_directory_is_not_a_file() {
    let tmp = TempDir::new().expect("tempdir");
    let dir = tmp.path().join("folder.txt");
    std::fs::create_dir(&dir).expect("mkdir");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(dir)]);

    let refused = picked(&cap, &["txt"]).await.expect_err("a directory");

    assert!(
        matches!(refused, PickCapError::File(FilesystemCapError::NotAFile)),
        "{refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_gone_before_the_open_is_not_found() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(tmp.path().join("gone.txt"))]);

    let refused = picked(&cap, &["txt"]).await.expect_err("missing");

    assert!(
        matches!(refused, PickCapError::File(FilesystemCapError::NotFound)),
        "{refused:?}"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pick_through_a_symlink_opens_the_target() {
    let tmp = TempDir::new().expect("tempdir");
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");
    file_named(&tmp, "real/words.txt", b"abc");
    let linked = tmp.path().join("linked");
    std::os::unix::fs::symlink(&real, &linked).expect("symlink");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(linked.join("words.txt"))]);

    let picked = picked(&cap, &["txt"])
        .await
        .expect("opens")
        .expect("a file");

    assert_eq!(picked.file.size(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_stays_on_the_file_when_another_one_takes_its_path() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "words.txt", b"old");
    let (cap, _) = picking(&tmp, [PickBehaviour::Choose(path.clone())]);
    let picked = picked(&cap, &["txt"])
        .await
        .expect("opens")
        .expect("a file");

    let replacement = file_named(&tmp, "replacement.txt", b"new!");
    std::fs::rename(&replacement, &path).expect("rename over the path");

    assert_eq!(picked.file.read_at(0, 16).expect("read"), b"old");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picked_file_takes_one_of_the_eight_places_until_it_closes() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "words.txt", b"x");
    let script = (0..MAX_OPEN_READERS + 1).map(|_| PickBehaviour::Choose(path.clone()));
    let (cap, _) = picking(&tmp, script);

    let mut held = Vec::new();
    for _ in 0..MAX_OPEN_READERS {
        held.push(picked(&cap, &["txt"]).await.expect("a place is free"));
    }
    let ninth = picked(&cap, &["txt"])
        .await
        .expect_err("all places are taken");
    assert!(
        matches!(
            ninth,
            PickCapError::File(FilesystemCapError::TooManyOpen { .. })
        ),
        "{ninth:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cap_without_pick_refuses_to_ask() {
    let tmp = TempDir::new().expect("tempdir");
    let resolver = torchsnap_base::paths::GadgetPaths {
        platform: Arc::new(torchsnap_base::paths::PlatformPaths {
            home: tmp.path().join("home"),
            xdg_config: tmp.path().join("xdg-config"),
            xdg_data: tmp.path().join("xdg-data"),
        }),
        gadget_data: tmp.path().join("gadget-data"),
        gadget_archive: tmp.path().join("gadget-archive"),
    };
    let cap = Arc::new(FilesystemCap::new(&[], &resolver).expect("compiles"));

    let refused = cap.start_pick(exts(&["txt"])).expect_err("no pick grant");

    assert!(matches!(refused, PickCapError::Denied), "{refused:?}");
}

// =====================================================
// One panel at a time
// =====================================================

#[tokio::test(flavor = "multi_thread")]
async fn a_second_pick_is_refused_while_the_panel_is_open() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, host) = picking(&tmp, [PickBehaviour::Hold]);
    let _waiting = cap.start_pick(exts(&["txt"])).expect("the first opens");

    let refused = cap.start_pick(exts(&["txt"])).expect_err("a panel is open");

    assert!(matches!(refused, PickCapError::PanelOpen), "{refused:?}");
    assert_eq!(
        host.calls(),
        ["pick_file Choose"],
        "no second panel was shown"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_panel_counts_as_open_until_the_user_answers_even_when_nobody_waits() {
    let tmp = TempDir::new().expect("tempdir");
    let path = file_named(&tmp, "words.txt", b"x");
    let (cap, host) = picking(&tmp, [PickBehaviour::Hold, PickBehaviour::Choose(path)]);
    drop(cap.start_pick(exts(&["txt"])).expect("the first opens"));

    let refused = cap
        .start_pick(exts(&["txt"]))
        .expect_err("the panel is still up");
    assert!(matches!(refused, PickCapError::PanelOpen), "{refused:?}");

    // The user closes the stale panel: its answer goes nowhere, and the
    // gadget may ask again.
    let stale = host.held_panels.lock().expect("not poisoned").remove(0);
    stale.send(Ok(None)).expect("the cap still listens");
    let next = loop {
        match cap.start_pick(exts(&["txt"])) {
            Ok(next) => break next,
            Err(PickCapError::PanelOpen) => tokio::task::yield_now().await,
            Err(other) => panic!("{other:?}"),
        }
    };
    let outcome = next.await.expect("delivered").expect("a good pick");
    assert!(outcome.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_panel_is_free_again_after_an_answer() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, _) = picking(&tmp, [PickBehaviour::Cancel, PickBehaviour::Cancel]);

    picked(&cap, &["txt"]).await.expect("first");
    picked(&cap, &["txt"]).await.expect("second");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panel_dropped_without_an_answer_is_free_and_reports_the_loss() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, host) = picking(&tmp, [PickBehaviour::Hold]);
    let waiting = cap.start_pick(exts(&["txt"])).expect("opens");

    drop(host.held_panels.lock().expect("not poisoned").remove(0));
    let lost = waiting
        .await
        .expect("delivered")
        .expect_err("no answer came");

    assert!(matches!(lost, PickCapError::PanelLost), "{lost:?}");
}
