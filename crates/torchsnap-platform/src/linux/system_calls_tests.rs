// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which call each command gets from a made-up session. Nothing is run.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use super::system_actions::{Arguments, Bus, BusCall, Call, DarkModeWay, SystemCalls};
use super::{LinuxSession, LogindOffers, system_calls};
use crate::Features;

/// A session whose search path holds an executable of each of `tools` and
/// whose session bus holds `names`. The folder lives as long as the guard.
fn session(names: &[&str], tools: &[&str]) -> (tempfile::TempDir, LinuxSession) {
    let folder = tempfile::tempdir().expect("create a temp dir");
    for tool in tools {
        let program = folder.path().join(tool);
        fs::write(&program, "").expect("write the program");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("set the mode");
    }
    let session = LinuxSession {
        bus_names: names.iter().map(|name| (*name).to_owned()).collect(),
        program_folders: vec![folder.path().to_owned()],
        ..LinuxSession::default()
    };
    (folder, session)
}

const ALL_OF_LOGIND: LogindOffers = LogindOffers {
    suspend: true,
    reboot: true,
    power_off: true,
};

/// The destination, the method and the arguments of a D-Bus call.
fn bus_call(call: &Option<Call>) -> (Bus, &str, &str, &str, &str, Arguments) {
    let Some(Call::Bus(BusCall {
        bus,
        destination,
        path,
        interface,
        method,
        arguments,
    })) = call
    else {
        panic!("not a D-Bus call: {call:?}");
    };
    (*bus, destination, path, interface, method, *arguments)
}

const GNOME: [&str; 3] = [
    "org.gnome.SessionManager",
    "org.gnome.Shell",
    "org.gnome.ScreenSaver",
];

fn features(calls: &SystemCalls) -> Features {
    let mut features = Features::NONE;
    calls.turn_on(&mut features);
    features
}

#[test]
fn a_session_that_offers_nothing_has_no_command() {
    let calls = system_calls(&LinuxSession::default());
    assert_eq!(calls, SystemCalls::default());
    assert_eq!(features(&calls), Features::NONE);
}

#[test]
fn logind_locks_and_suspends_on_any_desktop() {
    let calls = system_calls(&LinuxSession {
        logind: Some(ALL_OF_LOGIND),
        ..LinuxSession::default()
    });
    let manager = (
        Bus::System,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    );
    let (bus, destination, path, interface) = manager;
    assert_eq!(
        bus_call(&calls.lock_screen),
        (
            bus,
            destination,
            path,
            interface,
            "LockSession",
            Arguments::Text("auto")
        )
    );
    assert_eq!(
        bus_call(&calls.sleep),
        (
            bus,
            destination,
            path,
            interface,
            "Suspend",
            Arguments::Flag(true)
        )
    );
}

#[test]
fn a_desktop_without_a_session_manager_restarts_and_logs_out_through_logind() {
    let calls = system_calls(&LinuxSession {
        logind: Some(ALL_OF_LOGIND),
        ..LinuxSession::default()
    });
    assert_eq!(bus_call(&calls.restart).4, "Reboot");
    assert_eq!(bus_call(&calls.shut_down).4, "PowerOff");
    let (.., method, arguments) = bus_call(&calls.log_out);
    assert_eq!(
        (method, arguments),
        ("TerminateSession", Arguments::Text("auto"))
    );
}

#[test]
fn a_command_logind_cannot_carry_out_is_left_out() {
    let calls = system_calls(&LinuxSession {
        logind: Some(LogindOffers::default()),
        ..LinuxSession::default()
    });
    assert!(calls.lock_screen.is_some());
    assert_eq!(
        (calls.sleep, calls.restart, calls.shut_down),
        (None, None, None)
    );
}

#[test]
fn gnomes_session_manager_comes_before_logind() {
    let (_folder, mut session) = session(&GNOME, &[]);
    session.logind = Some(ALL_OF_LOGIND);

    let calls = system_calls(&session);

    let name = "org.gnome.SessionManager";
    let path = "/org/gnome/SessionManager";
    assert_eq!(
        bus_call(&calls.restart),
        (Bus::Session, name, path, name, "Reboot", Arguments::None)
    );
    assert_eq!(
        bus_call(&calls.shut_down),
        (Bus::Session, name, path, name, "Shutdown", Arguments::None)
    );
    assert_eq!(
        bus_call(&calls.log_out),
        (
            Bus::Session,
            name,
            path,
            name,
            "Logout",
            Arguments::Number(0)
        )
    );
}

#[test]
fn gnome_starts_its_screen_saver_and_switches_its_colour_scheme() {
    let (folder, session) = session(&GNOME, &["gsettings"]);

    let calls = system_calls(&session);

    let name = "org.gnome.ScreenSaver";
    assert_eq!(
        bus_call(&calls.screen_saver),
        (
            Bus::Session,
            name,
            "/org/gnome/ScreenSaver",
            name,
            "SetActive",
            Arguments::Flag(true)
        )
    );
    let Some(DarkModeWay::Gnome(scheme)) = calls.dark_mode else {
        panic!("no colour scheme: {:?}", calls.dark_mode);
    };
    assert_eq!(scheme.gsettings(), folder.path().join("gsettings"));
}

#[test]
fn dark_mode_needs_gnomes_shell_as_the_setting_alone_switches_nothing() {
    let (_folder, session) = session(&["org.gnome.SessionManager"], &["gsettings"]);
    assert_eq!(system_calls(&session).dark_mode, None);
}

#[test]
fn gio_empties_the_trash() {
    let calls = system_calls(&LinuxSession {
        gio: Some(PathBuf::from("/usr/bin/gio")),
        ..LinuxSession::default()
    });
    assert_eq!(
        calls.empty_trash,
        Some(Call::Tool {
            program: PathBuf::from("/usr/bin/gio"),
            arguments: vec!["trash".to_owned(), "--empty".to_owned()],
        })
    );
}

#[test]
fn eject_is_offered_with_the_tool_and_without_asking_for_a_drive() {
    let (_folder, mut session) = session(&[], &["eject"]);
    assert!(matches!(
        system_calls(&session).eject_disc,
        Some(Call::Eject(_))
    ));

    session.program_folders.clear();
    assert_eq!(system_calls(&session).eject_disc, None, "without the tool");
}

const PLASMA: [&str; 2] = ["org.kde.ksmserver", "org.freedesktop.ScreenSaver"];

#[test]
fn plasma_restarts_shuts_down_and_logs_out_with_its_own_service() {
    let (_folder, mut session) = session(&PLASMA, &[]);
    session.logind = Some(ALL_OF_LOGIND);

    let calls = system_calls(&session);

    let expected = |method| {
        (
            Bus::Session,
            "org.kde.Shutdown",
            "/Shutdown",
            "org.kde.Shutdown",
            method,
            Arguments::None,
        )
    };
    assert_eq!(bus_call(&calls.restart), expected("logoutAndReboot"));
    assert_eq!(bus_call(&calls.shut_down), expected("logoutAndShutdown"));
    assert_eq!(bus_call(&calls.log_out), expected("logout"));
}

#[test]
fn plasma_switches_its_theme_and_starts_its_screen_saver() {
    let (_folder, session) = session(&PLASMA, &["kreadconfig6", "plasma-apply-lookandfeel"]);

    let calls = system_calls(&session);

    assert!(
        matches!(calls.dark_mode, Some(DarkModeWay::Plasma(_))),
        "{:?}",
        calls.dark_mode
    );
    let name = "org.freedesktop.ScreenSaver";
    assert_eq!(
        bus_call(&calls.screen_saver),
        (
            Bus::Session,
            name,
            "/org/freedesktop/ScreenSaver",
            name,
            "SetActive",
            Arguments::Flag(true)
        )
    );
}

#[test]
fn the_freedesktop_screen_saver_of_another_desktop_is_not_started() {
    let (_folder, session) = session(&["org.freedesktop.ScreenSaver"], &[]);
    assert_eq!(system_calls(&session).screen_saver, None);
}

#[test]
fn plasma_empties_the_trash_with_its_own_tool_also_where_gio_is_installed() {
    let (folder, mut session) = session(&PLASMA, &["ktrash6"]);
    session.gio = Some(PathBuf::from("/usr/bin/gio"));

    assert_eq!(
        system_calls(&session).empty_trash,
        Some(Call::Tool {
            program: folder.path().join("ktrash6"),
            arguments: vec!["--empty".to_owned()],
        })
    );
}

/// KDE's tools can be installed next to another desktop.
#[test]
fn without_a_running_plasma_its_tools_are_not_used() {
    let (_folder, session) = session(
        &[],
        &["ktrash6", "kreadconfig6", "plasma-apply-lookandfeel"],
    );
    assert_eq!(system_calls(&session), SystemCalls::default());
}

const XFCE: [&str; 1] = ["org.xfce.SessionManager"];

#[test]
fn xfce_restarts_shuts_down_and_logs_out_with_its_session_manager() {
    let (_folder, mut session) = session(&XFCE, &[]);
    session.logind = Some(ALL_OF_LOGIND);

    let calls = system_calls(&session);

    let expected = |method, arguments| {
        (
            Bus::Session,
            "org.xfce.SessionManager",
            "/org/xfce/SessionManager",
            "org.xfce.Session.Manager",
            method,
            arguments,
        )
    };
    assert_eq!(
        bus_call(&calls.restart),
        expected("Restart", Arguments::Flag(true))
    );
    assert_eq!(
        bus_call(&calls.shut_down),
        expected("Shutdown", Arguments::Flag(true))
    );
    assert_eq!(
        bus_call(&calls.log_out),
        expected("Logout", Arguments::Flags(false, true))
    );
}

#[test]
fn xfce_locks_with_xflock4_which_reports_a_missing_locker() {
    let (folder, mut session) = session(&XFCE, &["xflock4"]);
    session.logind = Some(ALL_OF_LOGIND);

    assert_eq!(
        system_calls(&session).lock_screen,
        Some(Call::Tool {
            program: folder.path().join("xflock4"),
            arguments: Vec::new(),
        })
    );
}

#[test]
fn another_desktop_with_xflock4_installed_locks_through_logind() {
    let (_folder, mut session) = session(&[], &["xflock4"]);
    session.logind = Some(ALL_OF_LOGIND);

    assert_eq!(
        bus_call(&system_calls(&session).lock_screen).4,
        "LockSession"
    );
}

#[test]
fn each_call_turns_on_its_feature() {
    let (_folder, mut session) = session(&GNOME, &["gsettings", "eject"]);
    session.logind = Some(ALL_OF_LOGIND);
    session.gio = Some(PathBuf::from("/usr/bin/gio"));

    let system_actions = Features {
        dock: false,
        login_item: false,
        global_shortcut: false,
        ..Features::ALL
    };
    assert_eq!(features(&system_calls(&session)), system_actions);
}

const MATE: [&str; 3] = [
    "org.gnome.SessionManager",
    "org.mate.SettingsDaemon",
    "org.mate.ScreenSaver",
];

/// MATE's session manager holds GNOME's name and has no `Reboot`.
#[test]
fn mate_restarts_and_shuts_down_with_the_methods_its_session_manager_has() {
    let (_folder, mut session) = session(&MATE, &[]);
    session.logind = Some(ALL_OF_LOGIND);

    let calls = system_calls(&session);

    let expected = |method, arguments| {
        let name = "org.gnome.SessionManager";
        let path = "/org/gnome/SessionManager";
        (Bus::Session, name, path, name, method, arguments)
    };
    assert_eq!(
        bus_call(&calls.restart),
        expected("RequestReboot", Arguments::None)
    );
    assert_eq!(
        bus_call(&calls.shut_down),
        expected("RequestShutdown", Arguments::None)
    );
    assert_eq!(
        bus_call(&calls.log_out),
        expected("Logout", Arguments::Number(0))
    );
}

#[test]
fn mate_and_cinnamon_start_their_own_screen_saver() {
    for (name, path) in [
        ("org.mate.ScreenSaver", "/org/mate/ScreenSaver"),
        ("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver"),
    ] {
        let (_folder, session) = session(&["org.gnome.SessionManager", name], &[]);
        assert_eq!(
            bus_call(&system_calls(&session).screen_saver),
            (
                Bus::Session,
                name,
                path,
                name,
                "SetActive",
                Arguments::Flag(true)
            )
        );
    }
}

/// Cinnamon's session manager holds GNOME's name and has its methods.
#[test]
fn cinnamon_restarts_like_gnome() {
    let names = ["org.gnome.SessionManager", "org.cinnamon.ScreenSaver"];
    let (_folder, session) = session(&names, &[]);
    assert_eq!(bus_call(&system_calls(&session).restart).4, "Reboot");
}
