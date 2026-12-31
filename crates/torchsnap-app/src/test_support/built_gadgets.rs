// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built gadgets, loaded into a real gadget host.
//!
//! The docs gallery shows rows and views of the bundled gadgets (Calculator,
//! Emoji Picker, Bangs, Open URL, Awake) and of ZeroTier. They are the built
//! components, registered on the host as the app's loader registers them:
//! the host provisions each gadget's capabilities from its manifest and
//! the gadget runs in the bridge the runtime builds for it. Only the
//! capabilities that reach out of the process are replaced, as a gadget's
//! [`Edge`] says: the network and the programs and files of a Mac.

#![expect(
    clippy::disallowed_types,
    reason = "registers gadgets on a core host, which only adapters and test support may name"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use torchsnap_base::console::Log;
use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::runtime::{CachedComponent, WasmRuntime};
use torchsnap_gadget_services::caps::{
    CapRequest, CommandCap, CommandProfile, FilesystemCap, HttpCap, ProvisionedCaps,
};
use torchsnap_gadget_services::gadget_source::source::{
    ArchiveSource, DirectorySource, GadgetSource, GadgetSourceKind,
};
use torchsnap_gadget_services::gadget_source::source_registry::GadgetSources;

/// What stands in for the capabilities of a gadget that reach out of the
/// process. Everything else is what the host provisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The gadget's capabilities are what the host provisions. For a
    /// gadget whose only way out is the website metadata service or the
    /// local network, which the caller points at the services of
    /// `local_services`.
    Host,
    /// The gadget's HTTP capability permits no origin, so a request it
    /// makes fails at once and nothing reaches the network.
    NoNetwork,
    /// Awake: Amphetamine's bundle exists below a made-up root of the
    /// filesystem, and the one program the gadget runs, `osascript`, is a
    /// script that says Amphetamine is running without a session.
    Amphetamine,
    /// ZeroTier: the gadget's HTTP capability keeps its manifest's origins
    /// and sends the requests for `granted_port` of the origin the manifest
    /// names to `port`, where a made-up service listens. The real service
    /// of a Mac that runs ZeroTier holds the granted port, so the made-up
    /// one cannot.
    LocalService { granted_port: u16, port: u16 },
}

/// A gadget's build and how its edges are replaced.
pub struct BuiltGadget {
    pub id: &'static str,
    /// The gadget's archive, or the folder of a fixture.
    path: PathBuf,
    edge: Edge,
    /// The command that builds it again.
    pub build: String,
}

/// The repository's root, where the staged gadgets lie.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

impl BuiltGadget {
    /// A gadget of `gadgets/bundled.toml` as `just stage-bundled-gadgets`
    /// stages it. A gadget without a build is an error that says what to
    /// run: the pictures of a gadget must come from its build, and one
    /// made from nothing would show an older gadget than the source.
    pub fn bundled(id: &'static str, edge: Edge) -> Result<Self, String> {
        Self::at(
            id,
            repository_root()
                .join("target/bundled-gadgets")
                .join(format!("{id}.torchsnap")),
            edge,
            "just build-gadgets stage-bundled-gadgets",
        )
    }

    /// A gadget of the `gadgets/` folder that does not ship, as
    /// `just bundle-gadget <id>` packs it.
    pub fn packed(id: &'static str, edge: Edge) -> Result<Self, String> {
        Self::at(
            id,
            repository_root()
                .join("gadgets")
                .join(format!("{id}.torchsnap")),
            edge,
            &format!("just bundle-gadget {id}"),
        )
    }

    /// The database the gadget keeps under `workspace`, opened the way the
    /// gadget opens it, for a picture that needs the gadget's history to hold
    /// more than the gadget's own writes put into it, such as how long ago
    /// each was made.
    pub fn database(&self, workspace: &Path) -> anyhow::Result<torchsnap_storage::SqlStorage> {
        let source =
            open_source(&self.path).with_context(|| format!("open the build of {}", self.id))?;
        let requests =
            WasmGadgetBridge::cap_requests_from_manifest(source.manifest(), source.as_ref())
                .with_context(|| format!("read the capability requests of {}", self.id))?;
        let migrations = requests
            .into_iter()
            .find_map(|request| match request {
                CapRequest::SqlStorage { config } => Some(config.migrations),
                _ => None,
            })
            .with_context(|| format!("{} keeps no database", self.id))?;
        let migrations: Vec<&str> = migrations.iter().map(String::as_str).collect();
        torchsnap_storage::SqlStorage::open(
            workspace
                .join("gadget-home")
                .join(self.id)
                .join("sql")
                .join("storage.sqlite3"),
            &migrations,
        )
        .with_context(|| format!("open the database of {}", self.id))
    }

    /// A test component of the runtime's fixture folder `id`, as
    /// `just build-test-fixtures` builds it.
    pub fn fixture(id: &'static str) -> Result<Self, String> {
        let folder = repository_root()
            .join("crates/torchsnap-gadget-runtime/tests/fixtures")
            .join(id);
        Self::opened(id, folder, Edge::Host, "just build-test-fixtures")
    }

    pub(super) fn at(
        id: &'static str,
        archive: PathBuf,
        edge: Edge,
        build: &str,
    ) -> Result<Self, String> {
        if !archive.is_file() {
            return Err(format!(
                "{id} has no build: {} does not exist. Run `{build}`; `just docs-gallery` does",
                archive.display()
            ));
        }
        Self::opened(id, archive, edge, build)
    }

    /// The gadget whose build lies at `path`, once that build opens and
    /// names the host's gadget API.
    fn opened(id: &'static str, path: PathBuf, edge: Edge, build: &str) -> Result<Self, String> {
        // A build for another gadget API would only fail when the gadget
        // starts, as a test that waits for an answer until it times out. Its
        // manifest names the API, so it is judged here.
        let source = open_source(&path).map_err(|error| {
            format!(
                "the build of {id} at {} does not open: {error:#}. Run `{build}`",
                path.display()
            )
        })?;
        source.manifest().check_gadget_api().map_err(|mismatch| {
            format!(
                "the build of {id} at {} is stale, {mismatch}. Run `{build}`",
                path.display()
            )
        })?;
        Ok(Self {
            id,
            path,
            edge,
            build: build.to_owned(),
        })
    }
}

/// A gadget's build as the host reads it: the folder of a fixture or the
/// archive of any other gadget.
fn open_source(path: &Path) -> anyhow::Result<Arc<dyn GadgetSource + Send + Sync>> {
    Ok(if path.is_dir() {
        Arc::new(DirectorySource::open(path)?)
    } else {
        Arc::new(ArchiveSource::open(path)?)
    })
}

/// The build of a bundled gadget for a test that runs it. A checkout that
/// never built the gadgets skips the test with a note in the log, as
/// `cargo test` of the gadget runtime does. `just test` builds and stages
/// the gadgets first and sets `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which
/// makes a missing build fail the test, so a build step that left nothing
/// behind cannot pass as a run that loaded no gadget.
pub fn build_for_test(id: &'static str, edge: Edge) -> Option<BuiltGadget> {
    let required = std::env::var("TORCHSNAP_REQUIRE_GADGET_BUILDS").as_deref() == Ok("1");
    build_or_skip(BuiltGadget::bundled(id, edge), required)
}

fn build_or_skip(build: Result<BuiltGadget, String>, required: bool) -> Option<BuiltGadget> {
    match build {
        Ok(gadget) => Some(gadget),
        Err(why) if required => panic!("{why}"),
        Err(why) => {
            log::warn!("skipping a test that runs a gadget: {why}");
            None
        }
    }
}

/// The compile cache a gadget's component shares between the runs of
/// this build, so a scene does not compile the same component again.
fn shared_compile_cache(
    runtime: &Arc<WasmRuntime>,
    source: &Arc<dyn GadgetSource + Send + Sync>,
    console: &Log,
) -> PathBuf {
    let wasm = source.read_wasm().unwrap_or_default();
    torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = CachedComponent::new(
            Arc::clone(runtime),
            console.clone(),
            Arc::clone(source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails where it registers.
        drop(cached.acquire());
    })
}

/// Registers `gadget` on `host`. `workspace` is the data directory of the
/// host's services, which holds the gadget's home.
pub fn register(
    host: &mut GadgetHost,
    context: &ProvisioningContext,
    runtime: &Arc<WasmRuntime>,
    registry: &mut GadgetSources,
    workspace: &Path,
    gadget: &BuiltGadget,
) -> anyhow::Result<()> {
    let id = gadget.id;
    let source = open_source(&gadget.path).with_context(|| format!("open the build of {id}"))?;
    let manifest = source.manifest().clone();
    let gadget_id = manifest.gadget.id.clone();
    let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, source.as_ref())
        .with_context(|| format!("read the capability requests of {id}"))?;
    let console = host.console().clone();
    let compile_cache = shared_compile_cache(runtime, &source, &console);
    let edge = gadget.edge;
    let permissions = EdgePermissions::of(&requests, edge);
    host.register_with_caps::<WasmGadgetBridge, _>(
        &gadget_id,
        requests,
        context,
        Some(source.root_path()),
        |provisioned, links| {
            let mut caps = Arc::into_inner(provisioned)
                .context("the host hands the capabilities to the gadget alone")?;
            replace_edges(&mut caps, edge, &permissions, workspace, id)?;
            WasmGadgetBridge::new(
                manifest,
                Arc::clone(runtime),
                links,
                Arc::clone(&source),
                workspace,
                compile_cache,
                Arc::new(caps),
            )
        },
        GadgetSourceKind::System,
    )
    .with_context(|| format!("register {id}"))?;
    registry.insert(gadget_id, source);
    Ok(())
}

/// The permissions of a manifest that an edge is built from.
struct EdgePermissions {
    /// The gadget's HTTP capability as its manifest grants it, for an edge
    /// that changes where its requests go.
    http: Option<Arc<HttpCap>>,
    filesystem: Vec<String>,
    command: Option<Vec<torchsnap_gadget_manifest::CommandPermissionDef>>,
}

impl EdgePermissions {
    fn of(requests: &[CapRequest], edge: Edge) -> Self {
        let mut permissions = Self {
            http: None,
            filesystem: Vec::new(),
            command: None,
        };
        for request in requests {
            match request {
                CapRequest::Http { permissions: http } => {
                    if let Edge::LocalService { granted_port, port } = edge {
                        permissions.http = Some(Arc::new(
                            HttpCap::from_permissions(http).with_port_rerouted(granted_port, port),
                        ));
                    }
                }
                CapRequest::Filesystem { permissions: fs } => {
                    permissions.filesystem.clone_from(&fs.read);
                }
                CapRequest::Command { permissions: rules } => {
                    permissions.command = Some(rules.clone());
                }
                _ => {}
            }
        }
        permissions
    }
}

/// The text of the `osascript` that stands in for the real one: it answers
/// the status script that Amphetamine is running with no session, which is
/// what the gadget reads to offer a start.
const FAKE_OSASCRIPT: &str = "#!/bin/sh\necho 'false|0|false'\n";

fn replace_edges(
    caps: &mut ProvisionedCaps,
    edge: Edge,
    permissions: &EdgePermissions,
    workspace: &Path,
    id: &str,
) -> anyhow::Result<()> {
    match edge {
        Edge::Host => {}
        Edge::NoNetwork => {
            caps.http = Some(Arc::new(HttpCap::new(Vec::new())));
        }
        Edge::LocalService { .. } => {
            caps.http = Some(Arc::clone(
                permissions
                    .http
                    .as_ref()
                    .context("the gadget declares no HTTP origin")?,
            ));
        }
        Edge::Amphetamine => {
            let paths = GadgetPaths {
                platform: Arc::new(PlatformPaths {
                    home: workspace.join("home"),
                    xdg_config: workspace.join("xdg-config"),
                    xdg_data: workspace.join("xdg-data"),
                }),
                gadget_data: workspace.join("gadget-home").join(id),
                gadget_archive: PathBuf::new(),
            };
            let root = workspace.join("amphetamine-root");
            let plist = root.join("Applications/Amphetamine.app/Contents/Info.plist");
            std::fs::create_dir_all(plist.parent().context("the plist has a folder")?)
                .context("make the folders of Amphetamine's bundle")?;
            std::fs::write(&plist, "<plist/>").context("write Amphetamine's Info.plist")?;
            caps.filesystem = Some(Arc::new(
                FilesystemCap::below_root(&permissions.filesystem, &paths, &root)
                    .context("compile the filesystem patterns below the made-up root")?,
            ));

            let programs = workspace.join("amphetamine-programs");
            std::fs::create_dir_all(&programs).context("make the program folder")?;
            let osascript = programs.join("osascript");
            std::fs::write(&osascript, FAKE_OSASCRIPT).context("write the fake osascript")?;
            make_executable(&osascript)?;
            let rules = permissions
                .command
                .as_deref()
                .context("the gadget declares no command rule")?;
            caps.command = Some(Arc::new(
                CommandCap::new(
                    rules,
                    &paths,
                    &[torchsnap_base::app_dirs::OwnDir::Data(
                        workspace.to_path_buf(),
                    )],
                    CommandProfile::macos(std::env::temp_dir()),
                )
                .context("compile the command rules")?
                .with_search_path(programs.to_str().context("a UTF-8 program folder")?),
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn make_executable(program: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))
        .context("make the fake osascript executable")
}

#[cfg(not(unix))]
fn make_executable(_program: &Path) -> anyhow::Result<()> {
    anyhow::bail!("the fake osascript runs on Unix systems only")
}

#[cfg(test)]
#[path = "built_gadgets_tests.rs"]
mod tests;
