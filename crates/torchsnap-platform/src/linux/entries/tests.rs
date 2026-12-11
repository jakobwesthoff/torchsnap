// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use crate::fake::Fake;
use crate::{AppDiscovery, OpenLimit, SystemSettings};

use super::apps::DesktopApps;
use super::fixture::{Folders, app, as_lines, is_below};
use super::panes::DesktopPanes;

/// The IDs of what a scan of `entries` finds, sorted.
fn scanned_ids(entries: &super::DesktopEntries) -> Vec<String> {
    let mut ids: Vec<String> = entries.scan().into_iter().map(|entry| entry.id).collect();
    ids.sort();
    ids
}

fn app_names(entries: super::DesktopEntries) -> Vec<String> {
    let mut names: Vec<String> = DesktopApps::new(entries)
        .applications()
        .expect("the folders hold an app")
        .into_iter()
        .map(|app| app.name)
        .collect();
    names.sort();
    names
}

// =========================================================
// The scan
// =========================================================

#[test]
fn an_entry_of_an_earlier_folder_hides_the_entry_of_the_same_id() {
    let folders = Folders::new();
    folders.write(
        "system",
        "org.example.Editor.desktop",
        &as_lines(&app("System copy")),
    );
    folders.write(
        "user",
        "org.example.Editor.desktop",
        &as_lines(&app("User copy")),
    );

    let entries = folders.entries(&["user", "system"], &["GNOME"], &[]);
    let scanned = entries.scan();

    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].id, "org.example.Editor.desktop");
    assert!(is_below(
        &scanned[0].file.path,
        &folders.applications("user")
    ));
}

#[test]
fn a_file_in_a_subfolder_has_the_subfolder_in_its_id() {
    let folders = Folders::new();
    folders.write("system", "kde/foo.desktop", &as_lines(&app("Foo")));

    let entries = folders.entries(&["system"], &["GNOME"], &[]);

    assert_eq!(scanned_ids(&entries), ["kde-foo.desktop"]);
}

#[test]
fn a_hidden_entry_is_left_out_and_hides_the_entry_it_replaces() {
    let folders = Folders::new();
    folders.write("system", "deleted.desktop", &as_lines(&app("Deleted")));
    let mut hidden = app("Deleted");
    hidden.push("Hidden=true".to_owned());
    folders.write("user", "deleted.desktop", &as_lines(&hidden));
    folders.write("system", "kept.desktop", &as_lines(&app("Kept")));

    let entries = folders.entries(&["user", "system"], &["GNOME"], &[]);

    assert_eq!(scanned_ids(&entries), ["kept.desktop"]);
}

#[test]
fn only_show_in_and_not_show_in_are_matched_against_the_sessions_desktops() {
    let folders = Folders::new();
    let with = |name: &str, line: &str| {
        let mut lines = app(name);
        lines.push(line.to_owned());
        folders.write("system", &format!("{name}.desktop"), &as_lines(&lines));
    };
    with("gnome-only", "OnlyShowIn=GNOME;Unity;");
    with("not-in-gnome", "NotShowIn=GNOME;");
    with("xfce-only", "OnlyShowIn=XFCE;");
    folders.write("system", "anywhere.desktop", &as_lines(&app("anywhere")));

    let gnome = folders.entries(&["system"], &["ubuntu", "GNOME"], &[]);
    assert_eq!(
        scanned_ids(&gnome),
        ["anywhere.desktop", "gnome-only.desktop"]
    );

    let xfce = folders.entries(&["system"], &["XFCE"], &[]);
    assert_eq!(
        scanned_ids(&xfce),
        [
            "anywhere.desktop",
            "not-in-gnome.desktop",
            "xfce-only.desktop"
        ]
    );

    let no_desktop = folders.entries(&["system"], &[], &[]);
    assert_eq!(
        scanned_ids(&no_desktop),
        ["anywhere.desktop", "not-in-gnome.desktop"]
    );
}

#[test]
fn an_entry_whose_try_exec_program_is_missing_is_left_out() {
    let folders = Folders::new();
    let installed = folders.program("installed-tool");
    let with = |name: &str, program: &str| {
        let mut lines = app(name);
        lines.push(format!("TryExec={program}"));
        folders.write("system", &format!("{name}.desktop"), &as_lines(&lines));
    };
    with("by-name", "installed-tool");
    with("by-path", installed.to_str().expect("utf-8 path"));
    with("missing-by-name", "torchsnap-no-such-tool");
    with("missing-by-path", "/nonexistent/torchsnap-no-such-tool");

    let entries = folders.entries(&["system"], &["GNOME"], &[]);

    assert_eq!(
        scanned_ids(&entries),
        ["by-name.desktop", "by-path.desktop"]
    );
}

#[test]
fn a_file_that_does_not_parse_is_skipped() {
    let folders = Folders::new();
    folders.write("system", "good.desktop", &as_lines(&app("Good")));
    let broken = folders.applications("system").join("broken.desktop");
    std::fs::write(&broken, b"[Desktop Entry]\nName=\xff\xfe\n").expect("write the file");

    let entries = folders.entries(&["system"], &["GNOME"], &[]);

    assert_eq!(scanned_ids(&entries), ["good.desktop"]);
}

// =========================================================
// Apps
// =========================================================

#[test]
fn an_app_is_listed_with_its_id_path_and_name() {
    let folders = Folders::new();
    let path = folders.write(
        "system",
        "org.gnome.Nautilus.desktop",
        &as_lines(&app("Files")),
    );

    let apps = DesktopApps::new(folders.entries(&["system"], &["GNOME"], &[]))
        .applications()
        .expect("one app");

    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].id, "org.gnome.Nautilus.desktop");
    assert_eq!(apps[0].name, "Files");
    assert_eq!(
        apps[0].path.canonicalize().expect("the file exists"),
        path.canonicalize().expect("the file exists")
    );
    assert_eq!(apps[0].bundle_id, None);
}

#[test]
fn entries_that_are_no_shown_application_are_no_apps() {
    let folders = Folders::new();
    folders.write("system", "shown.desktop", &as_lines(&app("Shown")));
    let mut no_display = app("Not in menus");
    no_display.push("NoDisplay=true".to_owned());
    folders.write("system", "no-display.desktop", &as_lines(&no_display));
    folders.write(
        "system",
        "link.desktop",
        &["Type=Link", "Name=A link", "URL=https://example.org"],
    );

    assert_eq!(
        app_names(folders.entries(&["system"], &["GNOME"], &[])),
        ["Shown"]
    );
}

#[test]
fn the_name_is_in_the_sessions_language() {
    let folders = Folders::new();
    let mut lines = app("Files");
    lines.push("Name[de]=Dateien".to_owned());
    folders.write("system", "files.desktop", &as_lines(&lines));

    assert_eq!(
        app_names(folders.entries(&["system"], &["GNOME"], &["de_DE"])),
        ["Dateien"]
    );
    assert_eq!(
        app_names(folders.entries(&["system"], &["GNOME"], &["fr_FR"])),
        ["Files"]
    );
}

#[test]
fn folders_without_an_app_are_an_error() {
    let folders = Folders::new();
    folders.write(
        "system",
        "link.desktop",
        &["Type=Link", "Name=A link", "URL=https://example.org"],
    );

    let error = DesktopApps::new(folders.entries(&["system", "missing"], &["GNOME"], &[]))
        .applications()
        .expect_err("no app");

    assert_eq!(
        error.into_cause().to_string(),
        "the applications folders hold no app"
    );
}

// =========================================================
// Keywords
// =========================================================

fn keywords_of(lines: &[&str], languages: &[&str]) -> Vec<String> {
    let folders = Folders::new();
    let mut all = vec!["Type=Application", "Exec=true"];
    all.extend_from_slice(lines);
    folders.write("system", "entry.desktop", &all);
    let apps = DesktopApps::new(folders.entries(&["system"], &["GNOME"], languages))
        .applications()
        .expect("one app");
    apps.into_iter().next().expect("one app").keywords
}

#[test]
fn the_english_name_is_a_keyword_only_where_it_differs_from_the_shown_one() {
    let lines = ["Name=Displays", "Name[de]=Bildschirme"];
    assert_eq!(keywords_of(&lines, &["de_DE"]), ["Displays"]);
    assert!(keywords_of(&lines, &["en_US"]).is_empty());
}

#[test]
fn generic_names_and_keywords_count_in_both_languages() {
    let lines = [
        "Name=Displays",
        "Name[de]=Bildschirme",
        "GenericName=Screen settings",
        "GenericName[de]=Bildschirmeinstellungen",
        "Keywords=Monitor;Projector;Night Light;",
        "Keywords[de]=Monitor;Beamer;Nachtlicht;",
        "Comment=Choose how to use connected monitors and projectors",
    ];

    assert_eq!(
        keywords_of(&lines, &["de_DE"]),
        [
            "Displays",
            "Bildschirmeinstellungen",
            "Screen settings",
            "Monitor",
            "Beamer",
            "Nachtlicht",
            "Projector",
            "Night Light",
        ]
    );
}

#[test]
fn a_keyword_equal_to_the_shown_name_or_empty_is_left_out() {
    let lines = [
        "Name=Terminal",
        "GenericName=Terminal",
        "Keywords=;Terminal;shell;",
    ];
    assert_eq!(keywords_of(&lines, &[]), ["shell"]);
}

// =========================================================
// Settings panes
// =========================================================

/// The lines of a GNOME settings pane named `name`, as GNOME ships them:
/// hidden from menus and only for GNOME sessions.
fn pane(name: &str) -> Vec<String> {
    vec![
        "Type=Application".to_owned(),
        format!("Name={name}"),
        "Exec=gnome-control-center display".to_owned(),
        "NoDisplay=true".to_owned(),
        "OnlyShowIn=GNOME;".to_owned(),
        "Categories=GTK;GNOME;Settings;X-GNOME-Settings-Panel;HardwareSettings;".to_owned(),
    ]
}

fn panes_of(folders: &Folders, desktops: &[&str], languages: &[&str], fake: &Fake) -> DesktopPanes {
    DesktopPanes::new(
        folders.entries(&["system"], desktops, languages),
        Arc::new(fake.clone()),
    )
}

#[test]
fn a_settings_pane_is_listed_although_menus_do_not_show_it() {
    let folders = Folders::new();
    let mut display = pane("Displays");
    display.push("Name[de]=Bildschirme".to_owned());
    display.push("Keywords=Monitor;Resolution;".to_owned());
    display.push("Keywords[de]=Bildschirm;Auflösung;".to_owned());
    let path = folders.write("system", "gnome-display-panel.desktop", &as_lines(&display));
    folders.write("system", "files.desktop", &as_lines(&app("Files")));

    let panes = panes_of(&folders, &["GNOME"], &["de_DE"], &Fake::new())
        .panes()
        .expect("listed");

    assert_eq!(panes.len(), 1);
    assert_eq!(panes[0].id, "gnome-display-panel.desktop");
    assert_eq!(panes[0].name, "Bildschirme");
    assert_eq!(
        panes[0].keywords,
        [
            "Displays",
            "Bildschirm",
            "Auflösung",
            "Monitor",
            "Resolution"
        ]
    );
    assert_eq!(
        panes[0]
            .icon_source
            .canonicalize()
            .expect("the file exists"),
        path.canonicalize().expect("the file exists")
    );
}

#[test]
fn a_gnome_pane_is_no_pane_of_another_desktops_session() {
    let folders = Folders::new();
    folders.write(
        "system",
        "gnome-display-panel.desktop",
        &as_lines(&pane("Displays")),
    );

    let panes = panes_of(&folders, &["XFCE"], &[], &Fake::new())
        .panes()
        .expect("an empty list is no error");

    assert!(panes.is_empty(), "{panes:?}");
}

#[test]
fn a_listed_pane_opens_by_launching_its_file() {
    let folders = Folders::new();
    folders.write(
        "system",
        "gnome-display-panel.desktop",
        &as_lines(&pane("Displays")),
    );
    let fake = Fake::new();
    let panes = panes_of(&folders, &["GNOME"], &[], &fake);
    let listed = panes.panes().expect("listed");

    panes
        .open("gnome-display-panel.desktop", &OpenLimit::none())
        .expect("launched");

    assert_eq!(
        fake.calls(),
        [format!(
            "AppLauncher::launch {}",
            listed[0].icon_source.display()
        )]
    );
}

#[test]
fn a_pane_the_last_listing_did_not_have_does_not_open() {
    let folders = Folders::new();
    let fake = Fake::new();
    let panes = panes_of(&folders, &["GNOME"], &[], &fake);
    panes.panes().expect("an empty list");

    let error = panes
        .open("gnome-display-panel.desktop", &OpenLimit::none())
        .expect_err("not listed");

    assert_eq!(
        error.into_cause().to_string(),
        "no settings pane `gnome-display-panel.desktop` was listed"
    );
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
}
