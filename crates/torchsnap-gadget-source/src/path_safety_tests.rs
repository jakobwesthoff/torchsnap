// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::fs;
use tempfile::TempDir;

fn td() -> TempDir {
    TempDir::new().expect("tempdir")
}

#[test]
fn rejects_relative_candidate() {
    let root = td();
    let err = canonical_under_root(Path::new("foo/bar"), root.path()).unwrap_err();
    assert!(matches!(err, PathError::CandidateNotAbsolute(_)));
}

#[test]
fn rejects_relative_root() {
    let err = canonical_under_root(Path::new("/a/b"), Path::new("relative")).unwrap_err();
    assert!(matches!(err, PathError::RootNotAbsolute(_)));
}

#[test]
fn rejects_nonexistent_root() {
    let candidate = Path::new("/tmp/whatever");
    let err =
        canonical_under_root(candidate, Path::new("/this/does/not/exist/anywhere")).unwrap_err();
    assert!(matches!(err, PathError::RootCanonicalize { .. }));
}

#[test]
fn accepts_existing_file_inside_root() {
    let root = td();
    let file = root.path().join("inside.txt");
    fs::write(&file, b"hi").expect("write");

    let resolved = canonical_under_root(&file, root.path()).expect("inside root");
    assert!(resolved.starts_with(root.path().canonicalize().expect("canonical root")));
}

#[test]
fn accepts_nonexistent_file_with_existing_parent() {
    let root = td();
    let absent = root.path().join("not-yet-created.txt");

    let resolved = canonical_under_root(&absent, root.path()).expect("inside root");
    assert!(resolved.starts_with(root.path().canonicalize().expect("canonical root")));
    assert!(resolved.ends_with("not-yet-created.txt"));
}

#[test]
fn accepts_nonexistent_nested_path() {
    let root = td();
    let deep = root.path().join("a/b/c/d.txt");

    let resolved = canonical_under_root(&deep, root.path()).expect("inside root");
    assert!(resolved.starts_with(root.path().canonicalize().expect("canonical root")));
    assert!(resolved.ends_with("a/b/c/d.txt"));
}

#[test]
fn rejects_lexical_traversal_escape() {
    let root = td();
    // `<root>/sub/../../escape` lexically resolves to a
    // sibling of `<root>` — outside the root.
    let traversed = root.path().join("sub").join("..").join("..").join("escape");

    let err = canonical_under_root(&traversed, root.path()).unwrap_err();
    assert!(matches!(err, PathError::EscapesRoot { .. }));
}

#[test]
fn accepts_lexical_traversal_back_into_root() {
    let root = td();
    fs::create_dir(root.path().join("sub")).expect("mkdir");
    // `<root>/sub/../inside` resolves back to `<root>/inside`
    // — still under the root.
    let traversed = root.path().join("sub").join("..").join("inside");

    let resolved = canonical_under_root(&traversed, root.path()).expect("inside root");
    assert!(resolved.starts_with(root.path().canonicalize().expect("canonical root")));
    assert!(resolved.ends_with("inside"));
}

#[cfg(unix)]
#[test]
fn rejects_symlink_escape() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let outside_target = outside.path().join("secret.txt");
    fs::write(&outside_target, b"oops").expect("write");

    let root = td();
    let link = root.path().join("trapdoor");
    symlink(&outside_target, &link).expect("symlink");

    // The candidate resolves through a symlink chain that
    // points outside the root. Canonicalization follows
    // the symlink; the post-canonical comparison must
    // catch the escape.
    let err = canonical_under_root(&link, root.path()).unwrap_err();
    assert!(matches!(err, PathError::EscapesRoot { .. }));
}

#[cfg(unix)]
#[test]
fn accepts_symlink_inside_root() {
    use std::os::unix::fs::symlink;

    let root = td();
    let real = root.path().join("real.txt");
    fs::write(&real, b"hi").expect("write");

    let link = root.path().join("alias.txt");
    symlink(&real, &link).expect("symlink");

    let resolved = canonical_under_root(&link, root.path()).expect("inside root");
    assert!(resolved.starts_with(root.path().canonicalize().expect("canonical root")));
}

// A symlink whose target does not exist cannot be canonicalized,
// so its target is never checked against the root. Writing to the
// path would create the target wherever the link points.
#[cfg(unix)]
#[test]
fn rejects_dangling_symlink_pointing_outside_the_root() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    let link = root.path().join("trapdoor");
    symlink(outside.path().join("not-yet-there"), &link).expect("symlink");

    let err = canonical_under_root(&link, root.path()).unwrap_err();
    assert!(matches!(err, PathError::DanglingSymlink(ref p) if p == &link));
}

#[cfg(unix)]
#[test]
fn rejects_dangling_symlink_pointing_inside_the_root() {
    use std::os::unix::fs::symlink;

    let root = td();
    let link = root.path().join("alias");
    symlink(root.path().join("not-yet-there"), &link).expect("symlink");

    let err = canonical_under_root(&link, root.path()).unwrap_err();
    assert!(matches!(err, PathError::DanglingSymlink(_)));
}

#[cfg(unix)]
#[test]
fn rejects_a_path_below_a_dangling_symlinked_directory() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    let link = root.path().join("trapdoor");
    symlink(outside.path().join("missing-dir"), &link).expect("symlink");

    let below = link.join("sub").join("file.txt");
    let err = canonical_under_root(&below, root.path()).unwrap_err();
    assert!(matches!(err, PathError::DanglingSymlink(ref p) if p == &link));
}

#[cfg(unix)]
#[test]
fn rejects_a_symlink_chain_that_ends_dangling() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    let last = root.path().join("last");
    symlink(outside.path().join("not-yet-there"), &last).expect("symlink");
    let first = root.path().join("first");
    symlink(&last, &first).expect("symlink");

    let err = canonical_under_root(&first, root.path()).unwrap_err();
    assert!(matches!(err, PathError::DanglingSymlink(_)));
}

#[test]
fn root_equals_candidate_is_accepted() {
    let root = td();
    let resolved = canonical_under_root(root.path(), root.path()).expect("self");
    assert_eq!(
        resolved,
        root.path().canonicalize().expect("canonical root")
    );
}

// ─── lies_within ────────────────────────────────────────

#[test]
fn a_path_below_an_area_lies_within_it() {
    let area = td();
    fs::create_dir(area.path().join("sub")).expect("mkdir");

    assert_eq!(
        lies_within(&area.path().join("sub"), area.path()),
        Containment::Inside
    );
    assert_eq!(lies_within(area.path(), area.path()), Containment::Inside);
    assert_eq!(
        lies_within(&area.path().join("not/yet/there"), area.path()),
        Containment::Inside
    );
}

#[test]
fn a_sibling_or_parent_does_not_lie_within_an_area() {
    let parent = td();
    let area = parent.path().join("area");
    fs::create_dir(&area).expect("mkdir");

    assert_eq!(lies_within(parent.path(), &area), Containment::Outside);
    assert_eq!(
        lies_within(&parent.path().join("area-sibling"), &area),
        Containment::Outside
    );
}

#[test]
fn dotdot_is_resolved_before_comparing() {
    let area = td();
    let escape = area.path().join("a/../../elsewhere");
    let back_in = area.path().join("a/../b");

    assert_eq!(lies_within(&escape, area.path()), Containment::Outside);
    assert_eq!(lies_within(&back_in, area.path()), Containment::Inside);
}

#[cfg(unix)]
#[test]
fn a_symlink_into_an_area_lies_within_it() {
    use std::os::unix::fs::symlink;
    let area = td();
    let other = td();
    symlink(area.path(), other.path().join("link")).expect("symlink");

    assert_eq!(
        lies_within(&other.path().join("link/x"), area.path()),
        Containment::Inside
    );
}

#[cfg(unix)]
#[test]
fn a_dangling_symlink_is_undetermined() {
    use std::os::unix::fs::symlink;
    let area = td();
    let other = td();
    symlink(other.path().join("missing"), other.path().join("link")).expect("symlink");

    assert!(matches!(
        lies_within(&other.path().join("link/x"), area.path()),
        Containment::Undetermined(_)
    ));
}

#[test]
fn a_relative_path_is_undetermined() {
    let area = td();
    assert!(matches!(
        lies_within(Path::new("relative"), area.path()),
        Containment::Undetermined(_)
    ));
    assert!(matches!(
        lies_within(area.path(), Path::new("relative")),
        Containment::Undetermined(_)
    ));
}

#[test]
fn a_missing_tail_is_compared_ignoring_case() {
    let area = td();
    let area_tail = area.path().join("Gadget-Home/w");
    let candidate = area.path().join("gadget-home/W/x");

    assert_eq!(lies_within(&candidate, &area_tail), Containment::Inside);
}

#[cfg(unix)]
#[test]
/// Below a directory the user cannot search, nothing can be looked
/// up, so the walk stops above it and the rest is compared by name.
fn a_path_below_an_unreadable_directory_is_compared_by_name() {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::getuid() } == 0 {
        return;
    }
    let parent = td();
    let locked = parent.path().join("locked");
    fs::create_dir_all(locked.join("inner")).expect("mkdir");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");

    let result = lies_within(&locked.join("inner/x"), parent.path());

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("chmod back");
    assert_eq!(result, Containment::Inside);
}

// ─── existing_under_root ────────────────────────────────

#[test]
fn existing_file_inside_root_resolves() {
    let root = td();
    fs::write(root.path().join("data.json"), b"{}").expect("write");
    let resolved = existing_under_root(&root.path().join("data.json"), root.path())
        .expect("inside")
        .expect("exists");
    assert_eq!(
        resolved,
        root.path()
            .canonicalize()
            .expect("canonical root")
            .join("data.json")
    );
}

#[test]
fn missing_file_inside_root_is_none() {
    let root = td();
    let resolved = existing_under_root(&root.path().join("a/b.json"), root.path()).expect("inside");
    assert!(resolved.is_none());
}

#[test]
fn existing_relative_root_is_rejected() {
    let err = existing_under_root(Path::new("/a/b"), Path::new("relative")).unwrap_err();
    assert!(matches!(err, PathError::RootNotAbsolute(_)));
}

#[cfg(unix)]
#[test]
fn existing_dangling_symlink_is_none() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    let link = root.path().join("link");
    symlink(outside.path().join("not-yet-there"), &link).expect("symlink");

    assert!(
        existing_under_root(&link, root.path())
            .expect("not found")
            .is_none()
    );
}

#[cfg(unix)]
#[test]
fn existing_symlink_to_outside_file_escapes() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    fs::write(outside.path().join("secret"), b"x").expect("write");
    let link = root.path().join("link");
    symlink(outside.path().join("secret"), &link).expect("symlink");

    let err = existing_under_root(&link, root.path()).unwrap_err();
    assert!(matches!(err, PathError::EscapesRoot { .. }));
}

// A missing file below a directory link that leaves the root is
// outside the root, not merely absent.
#[cfg(unix)]
#[test]
fn existing_missing_file_below_escaping_dir_link_escapes() {
    use std::os::unix::fs::symlink;

    let outside = td();
    let root = td();
    let link = root.path().join("dir");
    symlink(outside.path(), &link).expect("symlink");

    let err = existing_under_root(&link.join("missing.json"), root.path()).unwrap_err();
    assert!(matches!(err, PathError::EscapesRoot { .. }));
}

#[test]
fn a_root_that_cannot_be_canonicalized_keeps_the_io_error_as_its_source() {
    let candidate = Path::new("/tmp/whatever");
    let missing = Path::new("/this/does/not/exist/anywhere");

    let error = canonical_under_root(candidate, missing).unwrap_err();

    assert_eq!(
        error.to_string(),
        "root path `/this/does/not/exist/anywhere` could not be canonicalized"
    );
    assert_eq!(
        torchsnap_base::error::Chain(&error).to_string(),
        "root path `/this/does/not/exist/anywhere` could not be canonicalized: \
             No such file or directory (os error 2)"
    );
}

#[test]
fn a_candidate_that_cannot_be_canonicalized_keeps_the_io_error_as_its_source() {
    let error = PathError::CandidateCanonicalize(std::io::Error::from_raw_os_error(13));

    assert_eq!(error.to_string(), "candidate path canonicalization failed");
    let source = torchsnap_base::error::find_source::<std::io::Error>(&error)
        .expect("the io error is a source of the path error");
    assert_eq!(source.raw_os_error(), Some(13));
}
