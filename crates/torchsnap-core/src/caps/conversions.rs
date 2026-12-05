// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest's permission and storage tables as the capability
//! requests the host provisions. The tables come from the manifest rules
//! crate, the targets are the host's own types, so the conversions live
//! here.

use torchsnap_gadget_manifest::permissions::{
    CommandPermissionDef, FsPermissionsDef, HttpPermissionsDef, OpenerPermissionsDef,
};
use torchsnap_gadget_manifest::storage::SqlStorageDef;

impl From<OpenerPermissionsDef> for crate::caps::OpenerPermissions {
    fn from(def: OpenerPermissionsDef) -> Self {
        Self {
            schemes: def.schemes,
            open_path: def.open_path,
            reveal_path: def.reveal_path,
        }
    }
}

impl From<OpenerPermissionsDef> for crate::caps::CapRequest {
    fn from(def: OpenerPermissionsDef) -> Self {
        Self::Opener {
            permissions: def.into(),
        }
    }
}

impl From<HttpPermissionsDef> for crate::caps::HttpPermissions {
    fn from(def: HttpPermissionsDef) -> Self {
        Self {
            origins: def.origins,
            local_network: def.local_network.unwrap_or_default(),
        }
    }
}

impl From<HttpPermissionsDef> for crate::caps::CapRequest {
    fn from(def: HttpPermissionsDef) -> Self {
        Self::Http {
            permissions: def.into(),
        }
    }
}

impl From<FsPermissionsDef> for crate::caps::FilesystemPermissions {
    fn from(def: FsPermissionsDef) -> Self {
        Self {
            read_patterns: def.read,
        }
    }
}

impl From<FsPermissionsDef> for crate::caps::CapRequest {
    fn from(def: FsPermissionsDef) -> Self {
        Self::Filesystem {
            permissions: def.into(),
        }
    }
}

impl From<Vec<CommandPermissionDef>> for crate::caps::CommandPermissions {
    fn from(rules: Vec<CommandPermissionDef>) -> Self {
        Self { rules }
    }
}

impl From<Vec<CommandPermissionDef>> for crate::caps::CapRequest {
    fn from(rules: Vec<CommandPermissionDef>) -> Self {
        Self::Command {
            permissions: rules.into(),
        }
    }
}

impl From<SqlStorageDef> for crate::caps::SqlStorageConfig {
    fn from(def: SqlStorageDef) -> Self {
        Self {
            max_bytes: def.database_bytes(),
            migrations: def.migrations,
        }
    }
}

impl From<SqlStorageDef> for crate::caps::CapRequest {
    fn from(def: SqlStorageDef) -> Self {
        Self::SqlStorage { config: def.into() }
    }
}

#[cfg(test)]
#[path = "conversions_tests.rs"]
mod tests;
