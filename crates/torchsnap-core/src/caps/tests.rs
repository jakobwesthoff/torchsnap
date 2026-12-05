// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn no_caps() -> ProvisionedCaps {
    ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    }
}

/// The message of the panic `call` raises.
fn panic_message(call: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let payload = std::panic::catch_unwind(call).expect_err("the accessor panics");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(ToString::to_string))
        .expect("the panic carries a text")
}

#[test]
fn an_accessor_for_a_missing_capability_says_why_the_capability_should_be_there() {
    let caps = no_caps();

    let message = panic_message(std::panic::AssertUnwindSafe(|| {
        caps.opener();
    }));

    assert_eq!(
        message,
        "the host provisions every capability a gadget requests and a gadget calls only \
             the accessors of its own requests, so OpenerCap is present"
    );
}

#[test]
fn cap_request_opener_variant() {
    let req = CapRequest::Opener {
        permissions: OpenerPermissions {
            schemes: vec!["https".into()],
            open_path: false,
            reveal_path: true,
        },
    };
    match req {
        CapRequest::Opener { permissions } => {
            assert_eq!(permissions.schemes, vec!["https"]);
            assert!(!permissions.open_path);
            assert!(permissions.reveal_path);
        }
        _ => panic!("wrong variant"),
    }
}

#[test]
fn cap_request_http_variant() {
    let req = CapRequest::Http {
        permissions: HttpPermissions {
            origins: vec!["https://example.com".into()],
            local_network: vec![],
        },
    };
    match req {
        CapRequest::Http { permissions } => {
            assert_eq!(permissions.origins, vec!["https://example.com"]);
        }
        _ => panic!("wrong variant"),
    }
}

#[test]
fn cap_request_filesystem_variant() {
    let req = CapRequest::Filesystem {
        permissions: FilesystemPermissions {
            read_patterns: vec!["${home}/*.txt".into()],
        },
    };
    match req {
        CapRequest::Filesystem { permissions } => {
            assert_eq!(permissions.read_patterns.len(), 1);
        }
        _ => panic!("wrong variant"),
    }
}

#[test]
fn cap_request_command_variant() {
    let req = CapRequest::Command {
        permissions: CommandPermissions { rules: vec![] },
    };
    match req {
        CapRequest::Command { permissions } => {
            assert!(permissions.rules.is_empty());
        }
        _ => panic!("wrong variant"),
    }
}

#[test]
fn cap_request_sql_storage_variant() {
    let req = CapRequest::SqlStorage {
        config: SqlStorageConfig {
            migrations: vec!["CREATE TABLE t (id INT);".into()],
            max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
        },
    };
    match req {
        CapRequest::SqlStorage { config } => {
            assert_eq!(config.migrations.len(), 1);
            assert_eq!(config.migrations[0], "CREATE TABLE t (id INT);");
        }
        _ => panic!("wrong variant"),
    }
}

#[test]
fn cap_request_unit_variants() {
    let variants: Vec<CapRequest> = vec![
        CapRequest::Clipboard,
        CapRequest::WebsiteMetadata,
        CapRequest::IconCache,
        CapRequest::Settings,
        CapRequest::Frecency,
        CapRequest::PathResolver,
    ];
    assert_eq!(variants.len(), 6);
}

#[test]
fn cap_request_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<CapRequest>();
}
