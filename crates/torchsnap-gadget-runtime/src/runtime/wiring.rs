// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What an instance is built with
//
// An instance gets everything it reaches and reports to when it is
// built, so its guest and the host code around it never meet a part
// that is not there yet, except the lane (see `LaneLink`).
// =========================================================

use std::sync::Arc;

use torchsnap_gadget_services::caps::ProvisionedCaps;
use torchsnap_gadget_services::gadget_source::source::GadgetSource;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink;
use torchsnap_gadget_services::host_api::gadget_status::HostNotes;
use torchsnap_storage::GuestDatabase;

use super::requests::RequestTable;
use super::state::Notify;
use crate::start_probe::StartProbe;

/// Everything an instance is built with besides its component.
pub(crate) struct InstanceWiring {
    // What the guest's imports reach.
    pub(crate) caps: Arc<ProvisionedCaps>,
    /// The gadget's package, which its asset imports read.
    pub(crate) source: Arc<dyn GadgetSource + Send + Sync>,
    /// The instance's own connection to the gadget's database, `None`
    /// for a gadget without one.
    pub(crate) database: Option<GuestDatabase>,
    pub(crate) requests: Arc<RequestTable>,
    /// Where `ui-host.notify` goes.
    pub(crate) notify: Notify,

    // What the host code around the instance reports to.
    /// The gadget's card, where a slow call shows.
    pub(crate) notes: HostNotes,
    /// Who hears that the published catalog reads differently.
    pub(crate) catalog_sink: Arc<dyn GadgetEffectSink>,
    /// Runs each time the last running call of the instance ends.
    pub(crate) on_idle: Box<dyn Fn() + Send + Sync>,
    pub(crate) probe: Arc<dyn StartProbe>,
}

#[cfg(test)]
impl InstanceWiring {
    /// For a test that builds an instance on its own: nobody listens, there
    /// is no database, and the package is the minimal fixture's.
    pub(crate) fn quiet(caps: Arc<ProvisionedCaps>) -> Self {
        use torchsnap_gadget_services::gadget_source::source::DirectorySource;
        use torchsnap_gadget_services::host_api::gadget_contract::HostLinks;

        let links = HostLinks::unheard(
            &torchsnap_gadget_manifest::test_support::gid("unheard"),
            torchsnap_base::console::testing::quiet_console(),
        );
        let source = DirectorySource::open(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal-gadget"),
        )
        .expect("open the minimal fixture");
        Self {
            caps,
            source: Arc::new(source),
            database: None,
            requests: Arc::new(RequestTable::new(
                Arc::default(),
                Arc::new(super::clock::SystemClock),
                |_completion| {},
            )),
            notify: Arc::new(|_session, _message| false),
            notes: links.notes,
            catalog_sink: links.effects,
            on_idle: Box::new(|| {}),
            probe: Arc::new(crate::start_probe::Unobserved),
        }
    }
}
