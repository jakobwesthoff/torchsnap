// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest's permission and storage tables as the capability
//! requests the host provisions. The tables come from the manifest rules
//! crate, the targets are the host's own types, so the conversions live
//! here.

use super::permissions::{
    CommandPermissionDef, FsPermissionsDef, HttpPermissionsDef, OpenerPermissionsDef,
};
use super::storage::SqlStorageDef;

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
mod tests {
    use super::*;
    use crate::caps::{
        CapRequest, CommandPermissions, FilesystemPermissions, HttpPermissions, OpenerPermissions,
        SqlStorageConfig,
    };
    use crate::wasm::manifest::ArgvConstraint;

    #[test]
    fn into_opener_permissions_maps_all_fields() {
        let def = OpenerPermissionsDef {
            schemes: vec!["https".into(), "http".into()],
            open_path: true,
            reveal_path: false,
        };
        let perms: OpenerPermissions = def.into();
        assert_eq!(perms.schemes, vec!["https", "http"]);
        assert!(perms.open_path);
        assert!(!perms.reveal_path);
    }

    #[test]
    fn into_opener_permissions_empty_schemes() {
        let def = OpenerPermissionsDef {
            schemes: vec![],
            open_path: false,
            reveal_path: true,
        };
        let perms: OpenerPermissions = def.into();
        assert!(perms.schemes.is_empty());
        assert!(perms.reveal_path);
    }

    #[test]
    fn into_cap_request_produces_opener_variant() {
        let def = OpenerPermissionsDef {
            schemes: vec!["https".into()],
            open_path: true,
            reveal_path: false,
        };
        let req: CapRequest = def.into();
        match req {
            CapRequest::Opener { permissions } => {
                assert_eq!(permissions.schemes, vec!["https"]);
                assert!(permissions.open_path);
            }
            _ => panic!("expected Opener variant"),
        }
    }

    #[test]
    fn into_http_permissions_maps_origins() {
        let def = HttpPermissionsDef {
            origins: vec!["https://example.com".into(), "https://other.com".into()],
            local_network: None,
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(
            perms.origins,
            vec!["https://example.com", "https://other.com"]
        );
    }

    #[test]
    fn into_http_permissions_wildcard() {
        let def = HttpPermissionsDef {
            origins: vec!["*".into()],
            local_network: None,
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(perms.origins, vec!["*"]);
    }

    #[test]
    fn into_cap_request_produces_http_variant() {
        let def = HttpPermissionsDef {
            origins: vec!["https://api.example.com".into()],
            local_network: None,
        };
        let req: CapRequest = def.into();
        match req {
            CapRequest::Http { permissions } => {
                assert_eq!(permissions.origins, vec!["https://api.example.com"]);
            }
            _ => panic!("expected Http variant"),
        }
    }

    #[test]
    fn into_http_permissions_carries_local_network() {
        let def = HttpPermissionsDef {
            origins: vec!["http://nas.lan:8123".into()],
            local_network: Some(vec!["http://nas.lan:8123".into()]),
        };
        let perms: HttpPermissions = def.into();
        assert_eq!(perms.local_network, vec!["http://nas.lan:8123"]);
    }

    #[test]
    fn into_filesystem_permissions_maps_read_to_read_patterns() {
        let def = FsPermissionsDef {
            read: vec!["${xdg-config}/*.txt".into(), "/etc/hosts".into()],
        };
        let perms: FilesystemPermissions = def.into();
        assert_eq!(
            perms.read_patterns,
            vec!["${xdg-config}/*.txt", "/etc/hosts"]
        );
    }

    #[test]
    fn into_filesystem_permissions_empty() {
        let def = FsPermissionsDef { read: vec![] };
        let perms: FilesystemPermissions = def.into();
        assert!(perms.read_patterns.is_empty());
    }

    #[test]
    fn into_cap_request_produces_filesystem_variant() {
        let def = FsPermissionsDef {
            read: vec!["/tmp/*.log".into()],
        };
        let req: CapRequest = def.into();
        match req {
            CapRequest::Filesystem { permissions } => {
                assert_eq!(permissions.read_patterns, vec!["/tmp/*.log"]);
            }
            _ => panic!("expected Filesystem variant"),
        }
    }

    #[test]
    fn into_command_permissions_maps_rules() {
        let rules = vec![CommandPermissionDef {
            binary: "/usr/bin/echo".into(),
            argv: vec![],
            cwd: None,
            timeout_ms_max: None,
            max_output_bytes: None,
            max_stdin_bytes: None,
            env: Default::default(),
        }];
        let perms: CommandPermissions = rules.into();
        assert_eq!(perms.rules.len(), 1);
        assert_eq!(perms.rules[0].binary, "/usr/bin/echo");
    }

    #[test]
    fn into_command_permissions_empty_rules() {
        let rules: Vec<CommandPermissionDef> = vec![];
        let perms: CommandPermissions = rules.into();
        assert!(perms.rules.is_empty());
    }

    #[test]
    fn into_cap_request_produces_command_variant() {
        let rules = vec![CommandPermissionDef {
            binary: "ls".into(),
            argv: vec![ArgvConstraint::AnyString],
            cwd: Some("/tmp".into()),
            timeout_ms_max: Some(5000),
            max_output_bytes: Some(1024),
            max_stdin_bytes: None,
            env: Default::default(),
        }];
        let req: CapRequest = rules.into();
        match req {
            CapRequest::Command { permissions } => {
                assert_eq!(permissions.rules.len(), 1);
                assert_eq!(permissions.rules[0].binary, "ls");
                assert_eq!(permissions.rules[0].timeout_ms_max, Some(5000));
            }
            _ => panic!("expected Command variant"),
        }
    }

    #[test]
    fn into_sql_storage_config_maps_migrations() {
        let def = SqlStorageDef {
            migrations: vec!["001_init.sql".into(), "002_add_index.sql".into()],
            max_size: None,
        };
        let config: SqlStorageConfig = def.into();
        assert_eq!(config.migrations, vec!["001_init.sql", "002_add_index.sql"]);
    }

    #[test]
    fn into_sql_storage_config_empty_migrations() {
        let def = SqlStorageDef {
            migrations: vec![],
            max_size: None,
        };
        let config: SqlStorageConfig = def.into();
        assert!(config.migrations.is_empty());
    }

    #[test]
    fn into_cap_request_produces_sql_storage_variant() {
        let def = SqlStorageDef {
            migrations: vec!["001_init.sql".into()],
            max_size: Some(toml::Value::String("1 GiB".into())),
        };
        let req: CapRequest = def.into();
        match req {
            CapRequest::SqlStorage { config } => {
                assert_eq!(config.migrations, vec!["001_init.sql"]);
                assert_eq!(config.max_bytes, 1024 * 1024 * 1024);
            }
            _ => panic!("expected SqlStorage variant"),
        }
    }
}
