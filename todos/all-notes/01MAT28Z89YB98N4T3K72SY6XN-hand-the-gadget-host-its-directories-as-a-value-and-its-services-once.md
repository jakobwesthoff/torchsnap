---
title: "Hand the gadget host its directories as a value and its services once"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification, api-design]
---
# Hand the gadget host its directories as a value and its services once

From the cleanup review of 2026-12-26. Two reviewers found the directory part independently, one the services part. Read in the code at `24206be76`, not tried. `HostServices` hands the host seven directories through methods that cannot fail in the app, and the host takes the same `HostServices` again as a parameter of four calls although it already holds it. Both make the contract between app and host longer than what it carries.

## What is there now

Directories. `HostServices` in `crates/torchsnap-gadget-services/src/host_api/host.rs` declares `home_dir`, `config_dir`, `data_dir`, `app_data_dir`, `app_cache_dir`, `own_dirs` (each `Result<_, HostError>`) and `resource_dir`. The app's implementation, `GpuiHostServices` in `crates/torchsnap-app/src/adapters/host_services.rs`, answers each with `Ok(self.dirs.<field>.clone())` from the `AppDirs` it was built with (`torchsnap_base::app_dirs::AppDirs`, a plain struct every host crate may name). Consequences:

- `HostError::Directory` is built in one place, the test double (`RecordingHost` in `host_api/host_testing.rs`, field `directory_error`). No production code can produce it.
- The host wraps every call in `.context("resolve ... directory")?`: `build_provisioned_caps` in `crates/torchsnap-gadget-host/src/lib.rs` (home, config, data, app data, own dirs, app data again) and `gadget_loader.rs` (app cache).
- `HostServices::resource_dir` has no caller. The `resource_dir()` calls in `adapters/core.rs` go to the platform's `Resources`.
- `adapters/core.rs` holds `dirs`, builds `PlatformPaths` from its fields for the installer, and a few lines later asks `services.app_cache_dir()` for a path it has in a local variable. `build_provisioned_caps` builds the same `PlatformPaths` again per gadget from three service calls.
- The headless example (`crates/torchsnap-gadget-host/examples/headless.rs`) returns fixed paths too.

Services. `ProvisioningContext` (same `lib.rs`) carries `services: Arc<dyn HostServices>`. `GadgetHost::execute`, `execute_inline`, `trigger_shortcut` and `start_shortcut_reactor` still take the services as a parameter. `CoreLauncher` (`adapters/launcher.rs`) and `CoreShortcuts` (`adapters/shortcuts.rs`) each keep a `services` field only to pass it back. The signature allows an action to run with other services than the gadget was started with, which means nothing.

## Target

Step 1, the directories:

- `ProvisioningContext` gets `dirs: Arc<AppDirs>` (or the built `PlatformPaths`, the own dirs and the two app directories, if that reads better at the call sites).
- The seven methods and `HostError::Directory` go, in the trait, `GpuiHostServices`, `RecordingHost` and the headless example.
- `PlatformPaths` is built once in `adapters/core.rs` and shared by provisioning and the installer. The comment there already asks for the two to agree ("so a review refuses the rules loading would refuse").

Step 2, the services: the host keeps the `ProvisioningContext` (or its `services`) it is given, and the four methods lose the parameter. The two adapter fields go. The larger form, `GadgetHost::new(ctx, console)` instead of `new(store, frecency)`, `set_console` and `initialize_and_start(ctx)`, belongs to the split of `GadgetHost` and is not needed for this.

The steps are independent. Step 1 alone is worth doing.

## Watch out

- Three tests in `crates/torchsnap-gadget-host/src/gadget_loader_tests.rs` (`a_native_gadget_that_fails_to_register_is_reported_not_a_panic`, `a_failed_native_registration_writes_one_error_record_with_its_chain`, `a_failed_registration_names_the_gadget_and_the_provisioning_step`) use `directory_error` as their way to make a built-in gadget's registration fail. What they test, the report of a failed registration, stays. They need another failure, for example a factory that returns an error.
- `host_error_tests.rs` builds `HostError::Directory` for its message test and loses that case.
- Tests that point a gadget at a temporary directory set the field (`RecordingHost::rooted_at` already derives its paths from one root).
- Step 2: 9 `GadgetHost::new(` calls and 13 calls of the three methods in the host's tests change.

## Gain

`HostServices` drops from 22 methods to 15 and holds only calls to the system. An error that cannot occur leaves the type. Roughly 60 to 120 lines go over three implementations and the call sites for step 1, about 40 for step 2.

## Against it

A trait method would let a headless embedder compute a directory late. None does. For step 2: tests can vary the services per call today; they can build the host with the double instead.

## Done when

- `rg "fn (home_dir|config_dir|data_dir|app_data_dir|app_cache_dir|own_dirs|resource_dir)" crates/torchsnap-gadget-services/src/host_api` finds nothing, and `HostError::Directory` is gone.
- `PlatformPaths` is built in one place.
- No public method of `GadgetHost` takes `HostServices` (step 2).

Effort: medium.

## Relations

- Relates to: [Move the service traits the built-in gadgets and the platform crate share into a small trait crate](01M8MJN4F1P8QYT5VGHECMVA8G-move-the-service-traits-the-built-in-gadgets-and-the-platform-crate.md), which shrinks the same trait from the other side
- Relates to: [Split the gadget host's lib.rs into one file per responsibility](01KR3AKQVMTXDN037M7XJKQ820-split-the-gadget-hosts-lib-rs-into-one-file-per-responsibility.md), which decides how the host is constructed
