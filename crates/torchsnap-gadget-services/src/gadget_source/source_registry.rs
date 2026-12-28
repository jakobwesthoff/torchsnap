// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::sync::Arc;

use torchsnap_gadget_manifest::GadgetId;

use crate::gadget_source::source::GadgetSource;

// =========================================================
// Gadget sources
// =========================================================

/// The source of each loaded gadget, by id. Gadget loading fills it.
pub type GadgetSources = HashMap<GadgetId, Arc<dyn GadgetSource>>;

/// The finished [`GadgetSources`], which `CoreLauncher` and `CoreGadgets`
/// share and read. Nothing writes it after the start.
pub type GadgetSourceRegistry = Arc<GadgetSources>;
