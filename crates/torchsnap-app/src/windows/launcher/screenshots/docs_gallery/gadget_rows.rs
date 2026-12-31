// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a picture of a WASM gadget's result row runs over.
//!
//! Each function builds the [`Setup`] of one picture: the gadget as built,
//! and the few things around it that stand in for the outside world. The
//! gadget's row, with its title, subtitle and icon, is what the gadget and
//! the host make of the query.

use std::sync::Arc;

use serde_json::json;

use crate::ports::launcher::{SearchMessage, SourcedEntry};
use crate::test_support::clipboard_history::CLIPBOARD;
use crate::test_support::gadget_launcher::Setup;
use crate::test_support::local_services::{
    Network, Page, Site, TORCHSNAP_FAVICON, ZeroTierService,
};
use crate::test_support::wasm_gadgets::{Edge, WasmGadget};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;

/// The title torchsnap.app gives itself, as the site served it on
/// 2026-12-03.
pub(super) const TORCHSNAP_TITLE: &str = "Torchsnap \u{2014} Strike a key, light the way.";

/// The network of the made-up ZeroTier daemon.
const HARBOR_LAB: Network = Network {
    id: "3f9a5c1e7b2d4086",
    name: "harbor-lab",
    address: "10.147.17.42/24",
};

/// The port ZeroTier's daemon listens on, which the gadget's manifest grants.
/// The made-up daemon listens elsewhere, and the gadget's requests for this
/// port go there.
const ZEROTIER_DAEMON_PORT: u16 = 9993;

/// A token for the gadget to send. The made-up daemon takes any.
const ZEROTIER_TOKEN: &str = "made-up-token-for-the-docs";

/// Awake, with Amphetamine running and no session.
pub(super) fn awake() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled(
            "app-torchsnap-awake",
            Edge::Amphetamine,
        )?],
        ..Setup::default()
    })
}

/// The Torchsnap Commands gadget, which reaches nothing while it only answers.
pub(super) fn commands() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled(
            "app-torchsnap-builtin-commands",
            Edge::Host,
        )?],
        ..Setup::default()
    })
}

/// The System Commands gadget, which only lists what the made-up system
/// offers.
pub(super) fn system_commands() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled(
            "app-torchsnap-system-commands",
            Edge::Host,
        )?],
        ..Setup::default()
    })
}

/// App Launcher, which lists the apps of the scene's made-up system.
pub(super) fn app_launcher() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled("app-torchsnap-launcher", Edge::Host)?],
        ..Setup::default()
    })
}

/// App Launcher and System Settings, so the apps and the panes of the scene's
/// made-up system stand in one list, and the clipboard gadget, whose catalog
/// row a user finds among them.
pub(super) fn apps_and_panes() -> Result<Setup, String> {
    let mut setup = app_launcher()?;
    setup.wasm.extend(system_preferences()?.wasm);
    setup.wasm.push(WasmGadget::bundled(CLIPBOARD, Edge::Host)?);
    Ok(setup)
}

/// System Settings, which lists the panes of the scene's made-up system.
pub(super) fn system_preferences() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled(
            "app-torchsnap-system-preferences",
            Edge::Host,
        )?],
        ..Setup::default()
    })
}

/// Bangs, which finds no website to take a favicon from, so its rows keep
/// the gadget's own icon, and which may download nothing.
pub(super) fn bangs() -> Result<Setup, String> {
    Ok(Setup {
        wasm: vec![WasmGadget::bundled("app-torchsnap-bangs", Edge::NoNetwork)?],
        site: Some(Arc::new(
            Site::serve(Vec::new()).map_err(|error| format!("{error:#}"))?,
        )),
        ..Setup::default()
    })
}

/// Bangs and System Settings, so the panes of the scene's made-up system
/// stand below the bang.
pub(super) fn bangs_and_system_preferences() -> Result<Setup, String> {
    let mut setup = bangs()?;
    setup.wasm.extend(system_preferences()?.wasm);
    Ok(setup)
}

/// Open URL, over a website that is torchsnap.app with its title and icon.
pub(super) fn open_url() -> Result<Setup, String> {
    let site = Site::serve(vec![Page {
        domain: "torchsnap.app",
        title: TORCHSNAP_TITLE,
        favicon_png: TORCHSNAP_FAVICON,
    }])
    .map_err(|error| format!("{error:#}"))?;
    Ok(Setup {
        wasm: vec![WasmGadget::bundled("app-torchsnap-open-url", Edge::Host)?],
        site: Some(Arc::new(site)),
        ..Setup::default()
    })
}

/// ZeroTier, over a daemon that is joined to one made-up network.
pub(super) fn zerotier() -> Result<Setup, String> {
    let daemon = ZeroTierService::start(vec![HARBOR_LAB]).map_err(|error| format!("{error:#}"))?;
    let edge = Edge::LocalService {
        granted_port: ZEROTIER_DAEMON_PORT,
        port: daemon.port(),
    };
    Ok(Setup {
        wasm: vec![WasmGadget::packed("app-torchsnap-zerotier", edge)?],
        settings: vec![(
            "gadgets.app-torchsnap-zerotier.manual_token",
            json!(ZEROTIER_TOKEN),
        )],
        services: vec![Box::new(daemon)],
        ..Setup::default()
    })
}

// =========================================================
// When a row is done
//
// A gadget that looks something up answers with less until the lookup is
// in, and asks the launcher to search again when it is. The picture is
// taken of the answer that holds what the lookup found.
// =========================================================

/// Awake answers once its probe of Amphetamine is in.
pub(super) fn awake_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter().any(|row| {
        row.source.as_str() == "app-torchsnap-awake" && row.title == "Keep Mac awake for 4 hours"
    })
}

/// The Torchsnap Commands gadget's rows are there once it started.
pub(super) fn commands_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter()
        .any(|row| row.source.as_str() == "app-torchsnap-builtin-commands")
}

/// The System Commands gadget's rows are there once it started.
pub(super) fn system_commands_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter()
        .any(|row| row.source.as_str() == "app-torchsnap-system-commands")
}

/// Whether `source` has rows and each shows its picture. A gadget that
/// lists apps or panes has none before the list is in, and a row shows a
/// glyph until its picture is drawn.
fn has_drawn_rows(rows: &[SourcedEntry], source: &str) -> bool {
    let mut own = rows
        .iter()
        .filter(|row| row.source.as_str() == source)
        .peekable();
    own.peek().is_some() && own.all(|row| !matches!(row.icon, Some(EntryIcon::Hero(_))))
}

/// The System Settings gadget listed the panes and their pictures are drawn.
pub(super) fn system_preferences_is_done(rows: &[SourcedEntry]) -> bool {
    has_drawn_rows(rows, "app-torchsnap-system-preferences")
}

/// The App Launcher gadget listed the apps and their pictures are drawn.
pub(super) fn apps_are_done(rows: &[SourcedEntry]) -> bool {
    has_drawn_rows(rows, "app-torchsnap-launcher")
}

/// The app search for "app" finds apps, settings panes and the clipboard
/// gadget's catalog row, which three gadgets list at their own pace.
pub(super) fn apps_and_panes_are_done(rows: &[SourcedEntry]) -> bool {
    apps_are_done(rows)
        && system_preferences_is_done(rows)
        && rows.iter().any(|row| row.source.as_str() == CLIPBOARD)
}

pub(super) fn bangs_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter()
        .any(|row| row.source.as_str() == "app-torchsnap-bangs")
}

/// The bang's row and the panes' rows come from two gadgets, which answer at
/// their own pace.
pub(super) fn bangs_and_panes_are_done(rows: &[SourcedEntry]) -> bool {
    bangs_is_done(rows) && system_preferences_is_done(rows)
}

/// The calculator answers a query it evaluates with an inline view titled
/// with the result.
pub(super) fn calculator_is_done(answer: &[SearchMessage]) -> bool {
    answer.iter().any(|message| match message {
        SearchMessage::Inline(Some(inline)) => inline.owner.as_str() == "app-torchsnap-calculator",
        _ => false,
    })
}

/// Open URL shows the page's title once the metadata service has it.
pub(super) fn open_url_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter()
        .any(|row| row.source.as_str() == "app-torchsnap-open-url" && row.title == TORCHSNAP_TITLE)
}

/// ZeroTier lists the network as connected once the daemon answered.
pub(super) fn zerotier_is_done(rows: &[SourcedEntry]) -> bool {
    rows.iter().any(|row| {
        row.source.as_str() == "app-torchsnap-zerotier"
            && row
                .subtitle
                .as_deref()
                .is_some_and(|subtitle| subtitle.starts_with("Connected"))
    })
}
