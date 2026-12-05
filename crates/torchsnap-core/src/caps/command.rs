// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// CommandCap
//
// Process-spawning capability with permission checking, a
// minimal environment, timeout enforcement, and output
// capping. The gadget declares `[[permissions.command]]`
// rules in its manifest; the bridge compiles them via
// `argv_matcher` and passes them here. At runtime, `run()`
// matches the requested `(binary, argv)` against the compiled
// rules — no match means `PermissionDenied`.
//
// All I/O (spawn, stdin write, stdout/stderr drain) happens
// inside `tokio::task::block_in_place` so the synchronous-
// from-the-guest's-perspective call doesn't block the tokio
// executor.
// =========================================================

use std::path::PathBuf;

use crate::console::{Collector, Level, Log};
use crate::error::{Cause, Chain};
use crate::paths::PathResolver;
use crate::wasm::argv_matcher::{self, CompiledCommandRule};
use crate::wasm::manifest::CommandPermissionDef;
use crate::wasm::manifest::permissions::{is_opener_name, path_tokens};
use crate::wasm::path_safety::{Containment, lies_within};

// =========================================================
// Constants
// =========================================================

const DEFAULT_COMMAND_TIMEOUT_MS: u64 = 10_000;
/// A command runs in a request, outside the gadget's call, and a turn-off
/// kills it with its process group, so a build or an upgrade a gadget
/// starts may take this long.
const MAX_COMMAND_TIMEOUT_MS: u64 = 30 * 60 * 1_000;
const DEFAULT_COMMAND_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_COMMAND_OUTPUT_BYTES: u64 = 64 * 1024 * 1024;

/// The longest a command of a rule may run: the rule's `timeout-ms-max`
/// cut to the host maximum. The install review shows this value.
pub(crate) fn timeout_ceiling_ms(rule: Option<u32>) -> u64 {
    rule.map_or(u64::MAX, u64::from).min(MAX_COMMAND_TIMEOUT_MS)
}

/// The most output per stream a command of a rule may keep: the rule's
/// `max-output-bytes` cut to the host maximum. The install review shows
/// this value.
pub(crate) fn output_ceiling_bytes(rule: Option<u64>) -> u64 {
    rule.unwrap_or(u64::MAX).min(MAX_COMMAND_OUTPUT_BYTES)
}

/// Resolve the effective command timeout from the gadget-requested
/// value: default when unset, clamped to the rule's ceiling and the host
/// maximum.
fn resolve_timeout_ms(requested: Option<u32>, rule: &argv_matcher::RuleBounds) -> u64 {
    requested
        .map(|v| v as u64)
        .unwrap_or(DEFAULT_COMMAND_TIMEOUT_MS)
        .min(timeout_ceiling_ms(rule.timeout_ms_max))
}

/// Resolve the effective output-size cap from the gadget-requested
/// value: default when unset, clamped to the rule's ceiling and the host
/// maximum.
fn resolve_max_output_bytes(requested: Option<u64>, rule: &argv_matcher::RuleBounds) -> u64 {
    requested
        .unwrap_or(DEFAULT_COMMAND_OUTPUT_BYTES)
        .min(output_ceiling_bytes(rule.max_output_bytes))
}

/// Refuse stdin over the rule's ceiling. Unlike a timeout or an output cap
/// it cannot be cut, since the command would read other input than the
/// gadget sent.
fn check_stdin(
    stdin: Option<&[u8]>,
    rule: &argv_matcher::RuleBounds,
) -> Result<(), CommandCapError> {
    match (stdin, rule.max_stdin_bytes) {
        (Some(bytes), Some(max)) if bytes.len() as u64 > max => {
            Err(CommandCapError::denied(format!(
                "stdin of {} bytes is over the rule's max-stdin-bytes of {max}",
                bytes.len()
            )))
        }
        _ => Ok(()),
    }
}

// =========================================================
// Error type
// =========================================================

/// Command capability error. Mirrors the WIT `command-error`
/// variants 1:1; the WASM bridge layer provides `From` impls
/// for the WIT type.
#[derive(Debug, thiserror::Error)]
pub enum CommandCapError {
    #[error("permission denied: {message}")]
    PermissionDenied {
        message: String,
        #[source]
        source: Option<Cause>,
    },
    #[error("spawn failed: {message}")]
    SpawnFailed {
        message: String,
        #[source]
        source: Option<Cause>,
    },
    #[error("command timed out")]
    Timeout,
    #[error("output too large")]
    OutputTooLarge(Vec<u8>, Vec<u8>),
}

impl CommandCapError {
    /// A call the rule or the writable areas do not allow.
    fn denied(message: impl Into<String>) -> Self {
        Self::PermissionDenied {
            message: message.into(),
            source: None,
        }
    }

    /// A denial that follows from `source`, such as a path that escapes
    /// its root.
    fn denied_by(message: impl Into<String>, source: impl Into<Cause>) -> Self {
        Self::PermissionDenied {
            message: message.into(),
            source: Some(source.into()),
        }
    }

    /// A spawn that cannot start for a reason of the host's own.
    fn spawn_failed(message: impl Into<String>) -> Self {
        Self::SpawnFailed {
            message: message.into(),
            source: None,
        }
    }

    /// A spawn that cannot start because `source` failed.
    fn spawn_failed_by(message: impl Into<String>, source: impl Into<Cause>) -> Self {
        Self::SpawnFailed {
            message: message.into(),
            source: Some(source.into()),
        }
    }

    /// The text the host's audit record carries, which also reaches the log
    /// file: what `Chain` prints, without the chain of a path error, whose
    /// text names the path a gadget chose.
    pub fn log_text(&self) -> String {
        match self {
            Self::PermissionDenied { message, source } | Self::SpawnFailed { message, source } => {
                let prefix = if matches!(self, Self::PermissionDenied { .. }) {
                    "permission denied"
                } else {
                    "spawn failed"
                };
                match source {
                    Some(source) if !source.is::<crate::wasm::path_safety::PathError>() => {
                        format!("{prefix}: {message}: {}", Chain(source.as_ref()))
                    }
                    _ => format!("{prefix}: {message}"),
                }
            }
            Self::Timeout | Self::OutputTooLarge(..) => self.to_string(),
        }
    }

    /// The text of the WIT variant's payload: the message and the outer
    /// message of its source, which is what a gadget saw before the
    /// source was kept. The chain below goes to the host's log only.
    pub fn guest_message(&self) -> String {
        match self {
            Self::PermissionDenied { message, source } | Self::SpawnFailed { message, source } => {
                match source {
                    Some(source) => format!("{message}: {}", guest_cause(source.as_ref())),
                    None => message.clone(),
                }
            }
            Self::Timeout | Self::OutputTooLarge(..) => self.to_string(),
        }
    }
}

/// The text of a source as the gadget saw it.
///
/// A path error used to print the io error of a failed canonicalization
/// in its own message, so the gadget's text for it carries the whole
/// chain. Every other source is shown by its own message.
fn guest_cause(source: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    if source.is::<crate::wasm::path_safety::PathError>() {
        Chain(source).to_string()
    } else {
        source.to_string()
    }
}

// =========================================================
// Native types
// =========================================================

/// Options for a single `command::run` call. Fields mirror
/// the WIT `command-options` record; the bridge provides
/// `From` impls for conversion.
pub struct CommandOptions {
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub stdin: Option<Vec<u8>>,
    pub timeout_ms: Option<u32>,
    pub max_output_bytes: Option<u64>,
}

/// Result of a command that exited. The WIT `command-result` record is
/// built from every field, `output_incomplete` included, which the host
/// also keeps for its own log. A command the timeout stopped is
/// [`CommandCapError::Timeout`], not a result.
#[derive(Debug)]
pub struct CommandResult {
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The command exited, but a process it started still held its output
    /// pipes when the drain grace ended, so `stdout` and `stderr` hold what
    /// was read until then.
    pub output_incomplete: bool,
}

// =========================================================
// CommandPermissions
// =========================================================

/// Permission configuration for constructing a `CommandCap`.
/// Wraps the raw manifest command rules; a domain-specific
/// type replacing the manifest struct is tracked for a later
/// todo.
pub struct CommandPermissions {
    pub rules: Vec<CommandPermissionDef>,
}

// =========================================================
// CommandCap
// =========================================================

pub struct CommandCap {
    rules: Vec<CompiledCommandRule>,
    writable: WritableAreas,
    /// Where each spawn's private directories are created (see
    /// [`SpawnDirs`]).
    spawn_base: PathBuf,
    /// The child's `PATH`, which a bare `binary` name is looked up on.
    search_path: String,
    /// Where the capability's own records go. Off until
    /// [`CommandCap::with_console`] attaches the gadget's handle.
    console: Log,
    /// Findings of the load-time check that wait for a console to
    /// be written to.
    load_notes: Vec<String>,
}

/// Compile `rules_raw` and check that no root or fixed value of them
/// lies in an area the gadget can write. The install review runs this
/// so a gadget that would fail to load is refused before it is
/// installed; [`CommandCap::new`] runs it again at load.
pub fn check_command_rules(
    rules_raw: &[CommandPermissionDef],
    resolver: &impl PathResolver,
    gadget_data_dir: &std::path::Path,
) -> anyhow::Result<()> {
    let writable = WritableAreas::for_gadget(gadget_data_dir, resolver)?;
    compile_checked_rules(rules_raw, resolver, &writable, &mut Vec::new()).map(|_| ())
}

fn compile_checked_rules(
    rules_raw: &[CommandPermissionDef],
    resolver: &impl PathResolver,
    writable: &WritableAreas,
    notes: &mut Vec<String>,
) -> anyhow::Result<Vec<CompiledCommandRule>> {
    let mut rules = Vec::with_capacity(rules_raw.len());
    for (index, raw) in rules_raw.iter().enumerate() {
        let rule = argv_matcher::compile_rule(raw, index, resolver)?;
        check_rule_locations(&rule, index, writable, notes)?;
        rules.push(rule);
    }
    Ok(rules)
}

impl CommandCap {
    /// Compile raw `[[permissions.command]]` rules from the
    /// manifest against the provided resolver and construct
    /// a capability. Fails on the first rule that cannot be
    /// compiled (consistent with `FilesystemCap::new`), or whose
    /// roots or fixed values lie in an area the gadget can write.
    pub fn new(
        rules_raw: &[CommandPermissionDef],
        resolver: &impl PathResolver,
        gadget_data_dir: PathBuf,
    ) -> anyhow::Result<Self> {
        let writable = WritableAreas::for_gadget(&gadget_data_dir, resolver)?;
        let mut load_notes = Vec::new();
        let rules = compile_checked_rules(rules_raw, resolver, &writable, &mut load_notes)?;
        let spawn_base = default_spawn_base();
        sweep_stale_spawn_dirs(&spawn_base, STALE_SPAWN_DIR_AGE);
        Ok(Self {
            rules,
            writable,
            spawn_base,
            search_path: COMMAND_PATH.to_owned(),
            console: Collector::new(false).log(),
            load_notes,
        })
    }

    /// Write this capability's records through `console`, the
    /// gadget's handle, and write the notes of the load-time check
    /// that were waiting for it.
    #[must_use]
    pub fn with_console(mut self, console: Log) -> Self {
        for note in self.load_notes.drain(..) {
            console.write(Level::Warn, "gadget.cap.command", note, Vec::new(), None);
        }
        self.console = console;
        self
    }

    /// Construct from pre-compiled rules. Test-only escape
    /// hatch so integration tests can build fixtures with
    /// hand-crafted rule sets without going through the full
    /// manifest → compile pipeline. `app_data_dir` is taken as the
    /// gadget's writable area as it is.
    #[cfg(test)]
    pub(crate) fn from_compiled_rules(
        rules: Vec<CompiledCommandRule>,
        app_data_dir: PathBuf,
    ) -> Self {
        Self {
            rules,
            writable: WritableAreas {
                app_data: app_data_dir,
                package: None,
            },
            spawn_base: default_spawn_base(),
            search_path: COMMAND_PATH.to_owned(),
            console: Collector::new(false).log(),
            load_notes: Vec::new(),
        }
    }

    /// Create spawn directories below `base` instead of the host's
    /// temp directory, so a test can see what a run leaves behind.
    #[cfg(test)]
    pub(crate) fn with_spawn_base(mut self, base: PathBuf) -> Self {
        self.spawn_base = base;
        self
    }

    /// Give the child `search_path` as its `PATH`, so a test can put a
    /// program of its own on it, such as a fake of the program a gadget's
    /// rule names. Only the Unix tests make such programs.
    #[cfg(all(unix, any(test, feature = "test-support")))]
    #[must_use]
    pub fn with_search_path(mut self, search_path: &str) -> Self {
        self.search_path = search_path.to_owned();
        self
    }

    /// Starts a command. Every check runs and the spawn directories are
    /// made here, so a denial or a missing directory is a start error and
    /// creates nothing. The returned future runs the child and owns the
    /// directories: they go when it ends, after the child has exited or
    /// been killed. Firing the sender kills the child and its group;
    /// dropping the future kills the child.
    pub fn start(
        &self,
        binary: &str,
        options: CommandOptions,
    ) -> Result<
        (
            impl Future<Output = Result<CommandResult, CommandCapError>> + Send + 'static,
            tokio::sync::oneshot::Sender<()>,
        ),
        CommandCapError,
    > {
        let prepared = self.prepare(binary, options)?;
        let (kill, killed) = tokio::sync::oneshot::channel();
        Ok((prepared.execute(killed), kill))
    }

    /// Every check of a call and the spawn directories, before anything
    /// runs.
    fn prepare(
        &self,
        binary: &str,
        options: CommandOptions,
    ) -> Result<PreparedRun, CommandCapError> {
        let Ok(rule) = argv_matcher::matches(&self.rules, binary, &options.args) else {
            return Err(CommandCapError::denied(format!(
                "no `[[permissions.command]]` rule accepts `{binary}` with the given argv"
            )));
        };

        // Every check that can deny the call runs before anything is
        // created on disk.

        // The manifest refuses an opener by the name the rule gives it; a
        // link can give one another name, so the program the name resolves
        // to is checked as well, and that file is the one that runs. A
        // program that does not resolve fails only when the call starts, as
        // a failed spawn, after every refusal below.
        let program = resolve_program(binary, &self.search_path);
        if let Ok(program) = &program
            && program
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_opener_name)
        {
            return Err(CommandCapError::denied(format!(
                "`{binary}` resolves to the opener \"{}\"; use the opener permission instead",
                program.display()
            )));
        }

        for value in argv_matcher::path_under_arguments(rule, &options.args) {
            // The message names the argument by its position: its value is
            // what the gadget chose, and the message reaches the log file.
            let position = options
                .args
                .iter()
                .position(|argument| argument == value)
                .map_or(0, |index| index + 1);
            self.writable
                .deny_touching(std::path::Path::new(value), Scope::Argument)
                .map_err(|reason| {
                    CommandCapError::denied(format!("argument {position} {reason}"))
                })?;
        }
        check_stdin(options.stdin.as_deref(), &rule.bounds)?;
        let env_overrides = check_env_overrides(rule, &options.env, &self.writable)?;
        let guest_cwd = check_guest_cwd(rule, options.cwd.as_deref(), &self.writable)?;
        let rule_default_cwd = match (&guest_cwd, &rule.cwd) {
            (None, Some(root)) => Some(prepare_rule_root(root, &self.writable)?),
            _ => None,
        };

        let spawn_dirs = SpawnDirs::create(&self.spawn_base)
            .map_err(|e| {
                CommandCapError::spawn_failed_by(
                    format!(
                        "create the spawn directory in \"{}\"",
                        self.spawn_base.display()
                    ),
                    e,
                )
            })?
            .with_console(self.console.clone());

        let cwd = guest_cwd
            .or(rule_default_cwd)
            .unwrap_or_else(|| spawn_dirs.cwd().to_path_buf());

        let env = build_command_env(
            std::env::vars_os(),
            &self.search_path,
            &spawn_dirs,
            &env_overrides,
        );

        Ok(PreparedRun {
            call: ChildCall {
                binary: binary.to_owned(),
                program,
                args: options.args,
                cwd,
                env,
                stdin: options.stdin,
                timeout_ms: resolve_timeout_ms(options.timeout_ms, &rule.bounds),
                max_output_bytes: resolve_max_output_bytes(options.max_output_bytes, &rule.bounds),
            },
            spawn_dirs,
        })
    }
}

/// What a child is started with.
struct ChildCall {
    /// The name the rule gives, which the child gets as `argv[0]`.
    binary: String,
    /// The file `binary` resolved to when the call was checked, or why it
    /// did not resolve.
    program: std::io::Result<PathBuf>,
    args: Vec<String>,
    cwd: PathBuf,
    env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    max_output_bytes: u64,
}

/// A call that passed every check, with its directories made.
struct PreparedRun {
    call: ChildCall,
    spawn_dirs: SpawnDirs,
}

impl PreparedRun {
    /// Runs the child. The directories are held to the end, after the
    /// child has exited or been killed, so they outlast every use by the
    /// child.
    async fn execute(
        self,
        killed: tokio::sync::oneshot::Receiver<()>,
    ) -> Result<CommandResult, CommandCapError> {
        let outcome = run_child_with_caps(self.call, killed).await;
        drop(self.spawn_dirs);
        outcome
    }
}

// =========================================================
// The gadget's writable areas
//
// Nothing the gadget can write may be visible to a program as
// configuration. Every root a rule names, every fixed value that
// names a path, and every path a call passes is kept out of the
// areas whose files the gadget controls. A working directory or a
// path argument also may not contain such an area, since programs
// look for configuration below the directories they are given.
// =========================================================

/// The areas whose files the gadget controls.
///
/// macOS-specific in what they hold: `app_data` is the app's data
/// directory with every gadget's `gadget-home/<id>/`, the installed
/// packages in `gadgets/`, and the host's own stores, which keep
/// values gadgets set. Other platforms need their own choice (todo
/// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
#[derive(Debug, Clone)]
struct WritableAreas {
    app_data: PathBuf,
    /// The gadget's own package (`${gadget-archive}`). A directory for
    /// a development gadget, the archive file for an installed one.
    package: Option<PathBuf>,
}

/// What a path is used for, which decides the areas it must avoid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// A working directory or an environment value: everything the
    /// gadget controls, its own package included.
    Configuration,
    /// A program argument: the app data, except the gadget's own
    /// package, whose scripts a granted interpreter may run. The review
    /// shows such an argument as written.
    Argument,
}

impl WritableAreas {
    /// The areas of the gadget whose data directory is
    /// `gadget_data_dir`, which the host lays out as
    /// `<app data>/gadget-home/<id>/`.
    fn for_gadget(
        gadget_data_dir: &std::path::Path,
        resolver: &impl PathResolver,
    ) -> anyhow::Result<Self> {
        let gadget_home = gadget_data_dir
            .parent()
            .filter(|parent| parent.file_name().is_some_and(|name| name == "gadget-home"));
        let Some(app_data) = gadget_home.and_then(std::path::Path::parent) else {
            anyhow::bail!(
                "the gadget's data directory \"{}\" is not in the host's layout \
                 <app data>/gadget-home/<id>/",
                gadget_data_dir.display()
            );
        };
        let package = resolver
            .resolve("gadget-archive")
            .filter(|package| !package.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf);
        Ok(Self {
            app_data: app_data.to_path_buf(),
            package,
        })
    }

    /// Whether `path` lies in an area of `scope`.
    fn holds(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let in_package = || match &self.package {
            Some(package) => lies_within(path, package),
            None => Containment::Outside,
        };
        match scope {
            Scope::Configuration => any_inside([lies_within(path, &self.app_data), in_package()]),
            Scope::Argument => match lies_within(path, &self.app_data) {
                Containment::Inside if in_package() == Containment::Inside => Containment::Outside,
                other => other,
            },
        }
    }

    /// Whether `path` lies in an area of `scope` or contains one.
    fn touches(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let contains_package = match (&self.package, scope) {
            (Some(package), Scope::Configuration) => lies_within(package, path),
            _ => Containment::Outside,
        };
        any_inside([
            self.holds(path, scope),
            lies_within(&self.app_data, path),
            contains_package,
        ])
    }

    /// `Err` with the reason when `path` lies in or contains an area of
    /// `scope`, or when that cannot be established.
    fn deny_touching(&self, path: &std::path::Path, scope: Scope) -> Result<(), String> {
        match self.touches(path, scope) {
            Containment::Outside => Ok(()),
            Containment::Inside => Err(format!(
                "lies in or contains {}, which the gadget can write",
                self.describe_area_near(path, scope)
            )),
            Containment::Undetermined(reason) => Err(format!(
                "cannot be checked against the areas the gadget can write: {reason}"
            )),
        }
    }

    /// The area `path` lies in or contains, in words: the gadget's
    /// package when it is that one, else the app data directory.
    fn describe_area_near(&self, path: &std::path::Path, scope: Scope) -> String {
        match &self.package {
            Some(package)
                if scope == Scope::Configuration
                    && (lies_within(path, package) == Containment::Inside
                        || lies_within(package, path) == Containment::Inside) =>
            {
                format!("the gadget's package \"{}\"", package.display())
            }
            _ => format!("Torchsnap's data folder \"{}\"", self.app_data.display()),
        }
    }
}

/// `Inside` if any is, else the first `Undetermined`, else `Outside`.
fn any_inside(results: impl IntoIterator<Item = Containment>) -> Containment {
    let mut undetermined = None;
    for result in results {
        match result {
            Containment::Inside => return Containment::Inside,
            Containment::Undetermined(reason) => {
                undetermined.get_or_insert(reason);
            }
            Containment::Outside => {}
        }
    }
    undetermined.map_or(Containment::Outside, Containment::Undetermined)
}

/// Load-time check of one compiled rule: its `cwd` root, its
/// `path-under` roots and the paths in its fixed values must not lie in
/// an area the gadget can write. A path that cannot be resolved now (a
/// volume not mounted, a dangling link) is accepted here; the check at
/// run time denies it if it is still unresolved then.
fn check_rule_locations(
    rule: &CompiledCommandRule,
    rule_index: usize,
    writable: &WritableAreas,
    notes: &mut Vec<String>,
) -> anyhow::Result<()> {
    use argv_matcher::CompiledArgvConstraint as C;

    let notes = std::cell::RefCell::new(notes);
    let check = |path: &std::path::Path, scope: Scope, field: &str| -> anyhow::Result<()> {
        match writable.holds(path, scope) {
            Containment::Inside => anyhow::bail!(
                "Command rule {rule_index}: {field} \"{}\" lies in {}, which the gadget can write",
                path.display(),
                writable.describe_area_near(path, scope)
            ),
            Containment::Undetermined(reason) => {
                notes.borrow_mut().push(format!(
                    "Command rule {rule_index}: {field} \"{}\" is checked when a call uses it, \
                     since it cannot be resolved now: {reason}",
                    path.display()
                ));
                Ok(())
            }
            Containment::Outside => Ok(()),
        }
    };
    let check_constraint = |constraint: &C, scope: Scope, field: &str| -> anyhow::Result<()> {
        let constraint = match constraint {
            C::Rest(inner) => inner.as_ref(),
            other => other,
        };
        match constraint {
            C::PathUnder(root) => check(root, scope, &format!("the path-under root of {field}")),
            C::Literal(value) => check_fixed_value(value, scope, field, &check),
            C::Enum(values) => values
                .iter()
                .try_for_each(|value| check_fixed_value(value, scope, field, &check)),
            C::Glob(_) | C::Regex(_) | C::AnyString | C::Rest(_) => Ok(()),
        }
    };

    if let Some(root) = &rule.cwd {
        check(root, Scope::Configuration, "the working directory")?;
    }
    for (argv_index, constraint) in rule.argv.iter().enumerate() {
        check_constraint(
            constraint,
            Scope::Argument,
            &format!("argument {argv_index}"),
        )?;
    }
    for (key, constraint) in &rule.env {
        check_constraint(
            constraint,
            Scope::Configuration,
            &format!("the environment variable {key}"),
        )?;
    }
    Ok(())
}

/// Check every absolute path inside a fixed value, alone, in a list or
/// after `--option=`.
fn check_fixed_value(
    value: &str,
    scope: Scope,
    field: &str,
    check: &impl Fn(&std::path::Path, Scope, &str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    path_tokens(value)
        .into_iter()
        .filter(|token| token.starts_with('/'))
        .try_for_each(|token| check(std::path::Path::new(token), scope, field))
}

// =========================================================
// Working directory
//
// A rule's `cwd` is the root of the working directories a call
// may choose; without one, a call cannot choose at all. The child
// is started in the canonical path, so what was checked is what
// it runs in. A guest path with `..` is refused outright: the
// lexical check reads `root/link/..` as `root`, while the kernel
// resolves it against the link's target.
// =========================================================

/// The working directory the guest asked for, checked against the
/// rule's root, or `None` when it asked for none.
fn check_guest_cwd(
    rule: &CompiledCommandRule,
    guest: Option<&str>,
    writable: &WritableAreas,
) -> Result<Option<PathBuf>, CommandCapError> {
    use crate::wasm::path_safety::{self, PathError};

    let Some(guest) = guest else {
        return Ok(None);
    };
    let Some(root) = &rule.cwd else {
        return Err(CommandCapError::denied(format!(
            "the rule for \"{}\" declares no cwd, so a call cannot choose a working directory",
            rule.binary
        )));
    };
    let requested = std::path::Path::new(guest);
    if requested
        .components()
        .any(|component| component == std::path::Component::ParentDir)
    {
        return Err(CommandCapError::denied("working directory contains \"..\""));
    }

    let canonical = match path_safety::canonical_under_root(requested, root) {
        Ok(canonical) => canonical,
        Err(
            e @ (PathError::CandidateNotAbsolute(_)
            | PathError::DanglingSymlink(_)
            | PathError::EscapesRoot { .. }),
        ) => {
            return Err(CommandCapError::denied_by(
                "working directory is not inside the rule's cwd",
                e,
            ));
        }
        Err(
            e @ (PathError::RootNotAbsolute(_)
            | PathError::RootCanonicalize { .. }
            | PathError::CandidateCanonicalize(_)),
        ) => {
            return Err(CommandCapError::spawn_failed_by(
                "resolve working directory",
                e,
            ));
        }
    };

    writable
        .deny_touching(&canonical, Scope::Configuration)
        .map_err(|reason| CommandCapError::denied(format!("working directory {reason}")))?;

    match std::fs::metadata(&canonical) {
        Ok(meta) if meta.is_dir() => Ok(Some(canonical)),
        Ok(_) => Err(CommandCapError::spawn_failed(
            "working directory is not a directory",
        )),
        Err(e) => Err(CommandCapError::spawn_failed_by("working directory", e)),
    }
}

/// The rule's root as the default working directory, created when
/// it does not exist yet. It is checked before it is created, since
/// creating follows symlinks, and again once it is canonical.
fn prepare_rule_root(
    root: &std::path::Path,
    writable: &WritableAreas,
) -> Result<PathBuf, CommandCapError> {
    writable
        .deny_touching(root, Scope::Configuration)
        .map_err(|reason| rule_cwd_denied(root, &reason))?;
    let canonical = std::fs::create_dir_all(root)
        .and_then(|()| root.canonicalize())
        .map_err(|e| {
            CommandCapError::spawn_failed_by(
                format!("prepare the rule's cwd \"{}\"", root.display()),
                e,
            )
        })?;
    writable
        .deny_touching(&canonical, Scope::Configuration)
        .map_err(|reason| rule_cwd_denied(root, &reason))?;
    Ok(canonical)
}

/// The refusal for a rule root that lies in, or around, an area the
/// gadget can write. `reason` is the writable areas' own wording.
fn rule_cwd_denied(root: &std::path::Path, reason: &str) -> CommandCapError {
    CommandCapError::denied(format!("the rule's cwd \"{}\" {reason}", root.display()))
}

// =========================================================
// Per-spawn directories
//
// Every spawn gets a fresh, empty directory tree that nothing
// else has written to. A program run without a rule `cwd` works
// in its `cwd/`, so no file the gadget planted earlier can act as
// its configuration. The tree is removed when the run ends.
//
// macOS-specific: the tree lives in `std::env::temp_dir()`, which
// is the per-user `$TMPDIR` below `/var/folders/` there; on Linux
// it is the shared `/tmp`. The 0700 mode and the chmod-then-remove
// cleanup rely on Unix permissions. Other platforms need their
// own choice (todo
// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
// =========================================================

const SPAWN_DIR_PREFIX: &str = "torchsnap-command-";

fn default_spawn_base() -> PathBuf {
    std::env::temp_dir()
}

/// Spawn directories older than this are left over from a host that
/// exited without removing them; a call lasts at most a minute.
const STALE_SPAWN_DIR_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Remove spawn directories in `base` that a crashed or killed host
/// left behind: entries with the spawn prefix that are directories
/// (not symlinks), owned by this user, and older than `max_age`.
/// Best effort; an entry that cannot be inspected or removed stays.
fn sweep_stale_spawn_dirs(base: &std::path::Path, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(SPAWN_DIR_PREFIX)
        {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        #[cfg(unix)]
        let owned_by_us = {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: `getuid` has no preconditions and cannot fail.
            meta.uid() == unsafe { libc::getuid() }
        };
        #[cfg(not(unix))]
        let owned_by_us = true;
        let stale = meta
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > max_age);
        if meta.is_dir() && owned_by_us && stale {
            make_tree_removable(&path);
            crate::best_effort::remove_dir_all(&path);
        }
    }
}

/// The directories of one spawn, removed on drop: the working
/// directory for a rule without `cwd`, and the child's `HOME` and
/// `TMPDIR`, kept apart so the program's temporary files do not
/// land where it looks for configuration.
struct SpawnDirs {
    root: PathBuf,
    cwd: PathBuf,
    home: PathBuf,
    tmp: PathBuf,
    /// Where the failure to remove the tree is reported.
    console: Log,
}

impl SpawnDirs {
    fn create(base: &std::path::Path) -> std::io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(SPAWN_DIR_PREFIX);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        // Until `keep`, a failure below removes the half-built tree.
        let root = builder.tempdir_in(base)?;
        let [cwd, home, tmp] = ["cwd", "home", "tmp"].map(|name| root.path().join(name));
        for dir in [&cwd, &home, &tmp] {
            private_dir_builder().create(dir)?;
        }
        Ok(Self {
            root: root.keep(),
            cwd,
            home,
            tmp,
            console: Collector::new(false).log(),
        })
    }

    fn with_console(mut self, console: Log) -> Self {
        self.console = console;
        self
    }

    fn cwd(&self) -> &std::path::Path {
        &self.cwd
    }

    fn home(&self) -> &std::path::Path {
        &self.home
    }

    fn tmp(&self) -> &std::path::Path {
        &self.tmp
    }
}

impl Drop for SpawnDirs {
    fn drop(&mut self) {
        // A program may leave directories it made read-only, which
        // `remove_dir_all` cannot empty.
        make_tree_removable(&self.root);
        if let Err(e) = std::fs::remove_dir_all(&self.root) {
            crate::record!(
                self.console,
                Warn,
                "gadget.cap.command",
                path = self.root;
                "Could not remove the spawn directory \"{}\": {e}",
                self.root.display()
            );
        }
    }
}

fn private_dir_builder() -> std::fs::DirBuilder {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new()
    }
}

/// Give the owner full access to every directory below `root`,
/// without following symlinks, so the whole tree can be removed.
fn make_tree_removable(root: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        // Iterative, since a program can nest directories deeper than
        // the stack would allow for recursion.
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(meta) = std::fs::symlink_metadata(&dir) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let mode = meta.permissions().mode();
            if mode & 0o700 != 0o700 {
                crate::best_effort::discard(
                    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode | 0o700)),
                    "a directory that cannot be made writable fails the removal that follows",
                );
            }
            if let Ok(entries) = std::fs::read_dir(&dir) {
                pending.extend(entries.flatten().map(|entry| entry.path()));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = root;
}

// =========================================================
// Environment
//
// The child inherits nothing but locale and time zone settings. Its
// `PATH` is fixed, so a bare `binary` name and the program's own
// subprocess lookups resolve the same way on every machine, and its
// `HOME` and `TMPDIR` are the spawn's own empty directories, so
// programs that find configuration through them see none of the
// user's files.
// =========================================================

/// The guest's env overrides, checked against the keys and value
/// constraints the rule declares. A `path-under` value is replaced by
/// its canonical path, so the program reads the path that was checked.
/// A value checked only by a pattern (`regex`, `glob`, `any-string`)
/// may not contain a path separator: it can then name nothing but
/// something relative to the program's working directory or `HOME`.
fn check_env_overrides(
    rule: &CompiledCommandRule,
    overrides: &[(String, String)],
    writable: &WritableAreas,
) -> Result<Vec<(std::ffi::OsString, std::ffi::OsString)>, CommandCapError> {
    use argv_matcher::CompiledArgvConstraint as C;

    let mut checked = Vec::with_capacity(overrides.len());
    for (key, value) in overrides {
        let Some((_, constraint)) = rule.env.iter().find(|(declared, _)| declared == key) else {
            return Err(CommandCapError::denied(format!(
                "the rule for \"{}\" does not declare the environment variable {key}",
                rule.binary
            )));
        };
        if value.contains('\0') {
            return Err(CommandCapError::denied(format!(
                "the value of {key} contains a NUL byte"
            )));
        }
        let value = match constraint {
            C::PathUnder(root) => checked_path_value(key, value, root, writable)?,
            other => {
                if !argv_matcher::value_matches(other, value) {
                    return Err(CommandCapError::denied(format!(
                        "the value of {key} does not meet the rule's constraint"
                    )));
                }
                if matches!(other, C::Regex(_) | C::Glob(_) | C::AnyString)
                    && value.chars().any(std::path::is_separator)
                {
                    return Err(CommandCapError::denied(format!(
                        "the value of {key} contains a path separator; declare it as \
                         path-under to pass a path"
                    )));
                }
                value.into()
            }
        };
        checked.push((key.into(), value));
    }
    Ok(checked)
}

/// A `path-under` env value: absolute, without `..`, under the
/// declared root, and neither in nor around an area the gadget can
/// write. Returns the canonical path.
fn checked_path_value(
    key: &str,
    value: &str,
    root: &std::path::Path,
    writable: &WritableAreas,
) -> Result<std::ffi::OsString, CommandCapError> {
    let requested = std::path::Path::new(value);
    if requested
        .components()
        .any(|component| component == std::path::Component::ParentDir)
    {
        return Err(CommandCapError::denied(format!(
            "the value of {key} contains \"..\""
        )));
    }
    let canonical =
        crate::wasm::path_safety::canonical_under_root(requested, root).map_err(|e| {
            CommandCapError::denied_by(
                format!("the value of {key} is not inside the declared root"),
                e,
            )
        })?;
    writable
        .deny_touching(&canonical, Scope::Configuration)
        .map_err(|reason| CommandCapError::denied(format!("the value of {key} {reason}")))?;
    Ok(canonical.into_os_string())
}

/// The child's `PATH`. macOS-specific: the system directories plus
/// the Homebrew prefixes of Intel (`/usr/local/bin`) and Apple
/// silicon (`/opt/homebrew/bin`) Macs, where the command-line tools
/// gadgets run are usually installed. Other platforms need their own
/// list (todo
/// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
const COMMAND_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin";

/// The file a child started as `binary` runs, with every link resolved:
/// `binary` itself when it names a path, otherwise the first executable
/// file of that name in a directory of `search_path`, the order `execvp`
/// tries them in. A bare name that no directory holds fails with the
/// error of a spawn that finds no program; a path that does not resolve
/// fails with the error the system gives for it.
fn resolve_program(binary: &str, search_path: &str) -> std::io::Result<PathBuf> {
    let candidate = if binary.contains('/') {
        PathBuf::from(binary)
    } else {
        search_path
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(|dir| std::path::Path::new(dir).join(binary))
            .find(|path| is_executable_file(path))
            .ok_or_else(no_such_program)?
    };
    candidate.canonicalize()
}

/// The error of a spawn that finds no program, with the text the guest has
/// always seen for it on Unix.
fn no_such_program() -> std::io::Error {
    #[cfg(unix)]
    {
        std::io::Error::from_raw_os_error(libc::ENOENT)
    }
    #[cfg(not(unix))]
    {
        std::io::Error::from(std::io::ErrorKind::NotFound)
    }
}

fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Whether the host's value of `key` passes to the child.
/// `__CF_USER_TEXT_ENCODING` is macOS-specific: CoreFoundation reads
/// the default text encoding from it. Other platforms need their own
/// choice (todo
/// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
fn is_inherited_env_key(key: &std::ffi::OsStr) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };
    matches!(key, "LANG" | "LANGUAGE" | "TZ" | "__CF_USER_TEXT_ENCODING") || key.starts_with("LC_")
}

/// The child's environment: the inherited locale keys, `search_path`
/// as `PATH`, the spawn's `HOME` and `TMPDIR`, then `overrides`, each
/// replacing a key of the same name.
fn build_command_env(
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    search_path: &str,
    spawn_dirs: &SpawnDirs,
    overrides: &[(std::ffi::OsString, std::ffi::OsString)],
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    use std::ffi::OsString;

    let mut env: Vec<(OsString, OsString)> = inherited
        .into_iter()
        .filter(|(key, _)| is_inherited_env_key(key))
        .collect();
    env.push(("PATH".into(), search_path.into()));
    env.push(("HOME".into(), spawn_dirs.home().into()));
    env.push(("TMPDIR".into(), spawn_dirs.tmp().into()));

    for (key, value) in overrides {
        let key = key.clone();
        env.retain(|(existing, _)| existing != &key);
        env.push((key, value.clone()));
    }

    env
}

// =========================================================
// Process spawn with timeout and output capping
// =========================================================

async fn run_child_with_caps(
    call: ChildCall,
    mut killed: tokio::sync::oneshot::Receiver<()>,
) -> Result<CommandResult, CommandCapError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::sync::oneshot::error::TryRecvError;

    let ChildCall {
        binary,
        program,
        args,
        cwd,
        env,
        stdin: stdin_bytes,
        timeout_ms,
        max_output_bytes,
    } = call;

    // A kill that arrived while the call waited to start ends it before a
    // child exists. A dropped sender is no kill.
    let mut killed = match killed.try_recv() {
        Ok(()) => return Err(cancelled()),
        Err(TryRecvError::Empty) => Some(killed),
        Err(TryRecvError::Closed) => None,
    };

    let program =
        program.map_err(|e| CommandCapError::spawn_failed_by(format!("spawn `{binary}`"), e))?;
    let mut command = tokio::process::Command::new(&program);
    command
        .args(&args)
        .current_dir(&cwd)
        .env_clear()
        .envs(env)
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A future dropped mid-run ends its child; the group is ended by
        // the kill path or the tail of this function.
        .kill_on_drop(true);

    // The child runs the file that was checked, under the name the rule
    // gives, since a program may read which name started it.
    #[cfg(unix)]
    command.process_group(0).arg0(&binary);

    let mut child = command
        .spawn()
        .map_err(|e| CommandCapError::spawn_failed_by(format!("spawn `{binary}`"), e))?;
    // Saved now: the id is gone once the child is reaped, and the group
    // outlives it.
    let group = child.id();

    let stdout = child
        .stdout
        .take()
        .expect("stdout configured to piped on spawn");
    let stderr = child
        .stderr
        .take()
        .expect("stderr configured to piped on spawn");

    // The readers run before stdin is written: a child that answers
    // while it is still being fed fills its stdout pipe, and nothing
    // drains it otherwise. The writer is a task of its own because a
    // child that never reads stdin blocks the write for good.
    let stdout_capture = SharedCapture::default();
    let stderr_capture = SharedCapture::default();
    let mut stdout_task = tokio::spawn(read_capped(
        stdout,
        max_output_bytes,
        std::sync::Arc::clone(&stdout_capture),
    ));
    let mut stderr_task = tokio::spawn(read_capped(
        stderr,
        max_output_bytes,
        std::sync::Arc::clone(&stderr_capture),
    ));
    let mut stdin_task = stdin_bytes.and_then(|bytes| {
        child
            .stdin
            .take()
            .map(|mut child_stdin| tokio::spawn(async move { child_stdin.write_all(&bytes).await }))
    });

    // Writing stdin, waiting and draining share one ceiling. Tasks
    // are aborted, not awaited, when it passes: a grandchild that
    // outlives the group kill keeps the pipes open, and awaiting a
    // reader would wait for it.
    let timeout = tokio::time::Duration::from_millis(timeout_ms);
    let finished = tokio::select! {
        finished = tokio::time::timeout(timeout, async {
        let status = loop {
            tokio::select! {
                status = child.wait() => break status,
                Some(joined) = async {
                    match stdin_task.as_mut() {
                        Some(writing) => Some(writing.await),
                        None => None,
                    }
                }, if stdin_task.is_some() => {
                    // A finished handle must not be polled again, whatever
                    // the task's outcome was.
                    stdin_task = None;
                    if let Ok(Err(e)) = joined {
                        return Err(CommandCapError::spawn_failed_by("writing stdin", e));
                    }
                }
            }
        };
        let status =
            status.map_err(|e| CommandCapError::spawn_failed_by("waiting for child", e))?;

        // A child that exited without reading all of stdin leaves the
        // write failing, which the select above may not have seen yet.
        if let Some(writing) = stdin_task.as_mut()
            && let Ok(Ok(Err(e))) = tokio::time::timeout(PIPE_DRAIN_GRACE, writing).await
        {
            return Err(CommandCapError::spawn_failed_by("writing stdin", e));
        }

        // The child is gone, so only a process that inherited the
        // pipes can keep them open. It gets a short grace to let go.
        let drained = tokio::time::timeout(PIPE_DRAIN_GRACE, async {
            let stdout = (&mut stdout_task).await;
            let stderr = (&mut stderr_task).await;
            (stdout, stderr)
        })
        .await;
        Ok((status, drained.ok()))
    }) => Some(finished),
        () = kill_requested(&mut killed) => None,
    };

    let abort_pipes = |stdin_task: &Option<tokio::task::JoinHandle<std::io::Result<()>>>| {
        stdout_task.abort();
        stderr_task.abort();
        if let Some(stdin_task) = stdin_task {
            stdin_task.abort();
        }
    };

    let outcome = match finished {
        Some(Ok(Ok((status, Some((stdout_end, stderr_end)))))) => {
            abort_pipes(&stdin_task);
            finished_call(
                status,
                take_capture(&stdout_capture, Some(stdout_end)),
                take_capture(&stderr_capture, Some(stderr_end)),
                false,
            )
        }
        Some(Ok(Ok((status, None)))) => {
            // The child exited but something it started still holds its
            // pipes, or a reader got no time to reach the end of its file.
            // The status is the child's own, so it is the result; the
            // output is what the readers had by now.
            abort_pipes(&stdin_task);
            finished_call(
                status,
                take_capture(&stdout_capture, None),
                take_capture(&stderr_capture, None),
                true,
            )
        }
        Some(Ok(Err(e))) => {
            abort_pipes(&stdin_task);
            crate::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the spawn error is the one reported; the kill is cleanup",
            );
            Err(e)
        }
        Some(Err(_elapsed)) => {
            abort_pipes(&stdin_task);
            crate::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the timeout is the one reported; the kill is cleanup",
            );
            Err(CommandCapError::Timeout)
        }
        None => {
            abort_pipes(&stdin_task);
            crate::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the cancellation is the one reported; the kill is cleanup",
            );
            Err(cancelled())
        }
    };

    // A command does not outlive its call: whatever it started in its
    // group, a background process included, ends with it. When the group is
    // already empty its id could belong to another group by now; that is
    // accepted as very unlikely, since the id was the child's own a moment
    // ago.
    signal_group(group, GroupSignal::Kill);
    outcome
}

/// Completes when a kill is fired. A dropped sender is no kill: the wait
/// then never ends, so the call is bounded by its timeout alone.
async fn kill_requested(killed: &mut Option<tokio::sync::oneshot::Receiver<()>>) {
    if let Some(receiver) = killed
        && receiver.await.is_ok()
    {
        return;
    }
    std::future::pending::<()>().await;
}

/// The error of a call that was killed on request. Nobody reads it: the
/// request table has dropped the entry by the time the kill is fired.
fn cancelled() -> CommandCapError {
    CommandCapError::spawn_failed("the command was cancelled")
}

/// The result of a command that exited. `output_incomplete` says the readers
/// had not reached the end of the pipes when the call stopped waiting for them.
fn finished_call(
    status: std::process::ExitStatus,
    stdout: Captured,
    stderr: Captured,
    output_incomplete: bool,
) -> Result<CommandResult, CommandCapError> {
    let Captured {
        bytes: stdout_bytes,
        overflowed: stdout_over,
    } = stdout;
    let Captured {
        bytes: stderr_bytes,
        overflowed: stderr_over,
    } = stderr;

    if stdout_over || stderr_over {
        return Err(CommandCapError::OutputTooLarge(stdout_bytes, stderr_bytes));
    }

    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(signal_name)
    };
    #[cfg(not(unix))]
    let signal = None;

    Ok(CommandResult {
        exit_code: status.code(),
        signal,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
        output_incomplete,
    })
}

/// How long the pipes of a child that has exited may stay open for
/// a process the child started.
const PIPE_DRAIN_GRACE: tokio::time::Duration = tokio::time::Duration::from_millis(500);

/// What a pipe reader has read so far. The reader fills it while it runs,
/// so output read before the call gave up on the pipe is still there.
#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    /// More than the cap arrived; `bytes` holds the first `cap` of them.
    overflowed: bool,
}

type SharedCapture = std::sync::Arc<std::sync::Mutex<Captured>>;

/// The two ways a reader task ends: its own result, or the join error of a
/// task that panicked or was aborted.
type ReaderEnd = Result<std::io::Result<()>, tokio::task::JoinError>;

/// Takes what `capture` holds. A reader that failed leaves nothing, as a
/// command whose pipe cannot be read has no output to report. A reader that
/// is still running (`end` is `None`) may append after this; the lines it
/// adds to the emptied buffer are never looked at.
fn take_capture(capture: &std::sync::Mutex<Captured>, end: Option<ReaderEnd>) -> Captured {
    let taken = std::mem::take(&mut *capture.lock().expect("no code panics under the lock"));
    match end {
        None | Some(Ok(Ok(()))) => taken,
        Some(Ok(Err(_)) | Err(_)) => Captured::default(),
    }
}

/// Reads `reader` into `capture` until its end, or until more than `cap`
/// bytes have arrived: reading one byte past the cap is how an overflow is
/// told from an output of exactly `cap` bytes.
async fn read_capped<R>(reader: R, cap: u64, capture: SharedCapture) -> std::io::Result<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    use tokio::io::AsyncReadExt;

    let mut reader = reader;
    let cap_usize = cap.try_into().unwrap_or(usize::MAX);
    let mut chunk = [0u8; 8192];
    loop {
        let read = reader.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        // The lock is never held across an await.
        let mut captured = capture.lock().expect("no code panics under the lock");
        captured.bytes.extend_from_slice(&chunk[..read]);
        if captured.bytes.len() > cap_usize {
            captured.bytes.truncate(cap_usize);
            captured.overflowed = true;
            return Ok(());
        }
    }
}

/// What to send to a command's process group.
#[derive(Clone, Copy)]
enum GroupSignal {
    Terminate,
    Kill,
}

/// Signal every process of the group `group`, the id of the child that led
/// it. It works after the child was reaped, when the child no longer knows
/// its id. A group that is gone answers with an error that is ignored.
fn signal_group(group: Option<u32>, signal: GroupSignal) {
    #[cfg(unix)]
    if let Some(group) = group {
        let signal = match signal {
            GroupSignal::Terminate => libc::SIGTERM,
            GroupSignal::Kill => libc::SIGKILL,
        };
        // SAFETY: `kill` takes plain integers and has no memory effects.
        unsafe {
            libc::kill(-(group as i32), signal);
        }
    }
    #[cfg(not(unix))]
    let _ = (group, signal);
}

/// How long the child gets to end after a terminate signal, and how long
/// the wait after the kill signal may take.
const KILL_GRACE: tokio::time::Duration = tokio::time::Duration::from_millis(250);

/// End the child and its group: terminate, a grace for the child to go,
/// then kill. The last wait is bounded as well, so a child that cannot be
/// reaped does not hold the call.
async fn kill_child_with_grace(
    child: &mut tokio::process::Child,
    group: Option<u32>,
) -> std::io::Result<()> {
    signal_group(group, GroupSignal::Terminate);
    #[cfg(not(unix))]
    crate::best_effort::discard(child.start_kill(), "the child may be gone already");

    crate::best_effort::discard(
        tokio::time::timeout(KILL_GRACE, child.wait()).await,
        "a child that outlasts the grace is killed next",
    );

    signal_group(group, GroupSignal::Kill);
    crate::best_effort::discard(child.start_kill(), "the child may be gone already");
    crate::best_effort::discard(
        tokio::time::timeout(KILL_GRACE, child.wait()).await,
        "the child is torn down, so its status no longer matters",
    );
    Ok(())
}

#[cfg(unix)]
fn signal_name(signal: i32) -> String {
    match signal {
        libc::SIGTERM => "SIGTERM".to_string(),
        libc::SIGKILL => "SIGKILL".to_string(),
        libc::SIGINT => "SIGINT".to_string(),
        libc::SIGHUP => "SIGHUP".to_string(),
        libc::SIGSEGV => "SIGSEGV".to_string(),
        libc::SIGABRT => "SIGABRT".to_string(),
        libc::SIGPIPE => "SIGPIPE".to_string(),
        n => format!("SIG({n})"),
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's blocking view of `start`: runs the command to its end.
    trait RunForTests {
        fn run(
            &self,
            binary: &str,
            options: CommandOptions,
        ) -> Result<CommandResult, CommandCapError>;
    }

    impl RunForTests for CommandCap {
        fn run(
            &self,
            binary: &str,
            options: CommandOptions,
        ) -> Result<CommandResult, CommandCapError> {
            let prepared = self.prepare(binary, options)?;
            // The sender is dropped at once: nothing can ask a blocking run
            // to stop, and a dropped sender never fires the receiver.
            let (_, never_killed) = tokio::sync::oneshot::channel();
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(prepared.execute(never_killed))
            })
        }
    }

    // ─── CommandPermissions ───────────────────────────────

    #[test]
    fn command_permissions_stores_rules() {
        let perms = CommandPermissions {
            rules: vec![CommandPermissionDef {
                binary: "/usr/bin/echo".into(),
                argv: vec![],
                cwd: None,
                timeout_ms_max: None,
                max_output_bytes: None,
                max_stdin_bytes: None,
                env: Default::default(),
            }],
        };
        assert_eq!(perms.rules.len(), 1);
        assert_eq!(perms.rules[0].binary, "/usr/bin/echo");
    }

    #[test]
    fn command_permissions_empty_rules() {
        let perms = CommandPermissions { rules: vec![] };
        assert!(perms.rules.is_empty());
    }

    // ─── timeout / output clamp arithmetic ────────────────

    const NO_RULE_BOUNDS: argv_matcher::RuleBounds = argv_matcher::RuleBounds {
        timeout_ms_max: None,
        max_output_bytes: None,
        max_stdin_bytes: None,
    };

    #[test]
    fn timeout_clamps_to_30_minutes() {
        assert_eq!(
            resolve_timeout_ms(Some(999_999_999), &NO_RULE_BOUNDS),
            1_800_000
        );
        assert_eq!(MAX_COMMAND_TIMEOUT_MS, 1_800_000);
    }

    #[test]
    fn timeout_default_when_none() {
        assert_eq!(
            resolve_timeout_ms(None, &NO_RULE_BOUNDS),
            DEFAULT_COMMAND_TIMEOUT_MS
        );
    }

    #[test]
    fn timeout_passes_through_in_range_value() {
        assert_eq!(resolve_timeout_ms(Some(5_000), &NO_RULE_BOUNDS), 5_000);
    }

    #[test]
    fn a_rules_timeout_ceiling_clamps_the_guest_and_the_default() {
        let rule = argv_matcher::RuleBounds {
            timeout_ms_max: Some(5_000),
            ..NO_RULE_BOUNDS
        };
        assert_eq!(resolve_timeout_ms(Some(60_000), &rule), 5_000);
        assert_eq!(resolve_timeout_ms(None, &rule), 5_000);
        assert_eq!(resolve_timeout_ms(Some(1_000), &rule), 1_000);
    }

    #[test]
    fn a_rules_timeout_ceiling_above_the_host_maximum_leaves_the_host_maximum() {
        let rule = argv_matcher::RuleBounds {
            timeout_ms_max: Some(u32::MAX),
            ..NO_RULE_BOUNDS
        };
        assert_eq!(
            resolve_timeout_ms(Some(u32::MAX), &rule),
            MAX_COMMAND_TIMEOUT_MS
        );
    }

    #[test]
    fn the_timeout_ceiling_is_the_rules_bound_cut_to_the_host_maximum() {
        assert_eq!(timeout_ceiling_ms(None), MAX_COMMAND_TIMEOUT_MS);
        assert_eq!(timeout_ceiling_ms(Some(5_000)), 5_000);
        assert_eq!(
            timeout_ceiling_ms(Some(MAX_COMMAND_TIMEOUT_MS as u32)),
            MAX_COMMAND_TIMEOUT_MS
        );
        assert_eq!(timeout_ceiling_ms(Some(u32::MAX)), MAX_COMMAND_TIMEOUT_MS);
    }

    #[test]
    fn the_output_ceiling_is_the_rules_bound_cut_to_the_host_maximum() {
        assert_eq!(output_ceiling_bytes(None), MAX_COMMAND_OUTPUT_BYTES);
        assert_eq!(output_ceiling_bytes(Some(1024)), 1024);
        assert_eq!(
            output_ceiling_bytes(Some(MAX_COMMAND_OUTPUT_BYTES)),
            MAX_COMMAND_OUTPUT_BYTES
        );
        assert_eq!(
            output_ceiling_bytes(Some(u64::MAX)),
            MAX_COMMAND_OUTPUT_BYTES
        );
    }

    #[test]
    fn output_bytes_clamps_to_max() {
        assert_eq!(
            resolve_max_output_bytes(Some(u64::MAX), &NO_RULE_BOUNDS),
            MAX_COMMAND_OUTPUT_BYTES
        );
    }

    #[test]
    fn output_bytes_default_when_none() {
        assert_eq!(
            resolve_max_output_bytes(None, &NO_RULE_BOUNDS),
            DEFAULT_COMMAND_OUTPUT_BYTES
        );
    }

    #[test]
    fn output_bytes_passes_through_in_range_value() {
        assert_eq!(resolve_max_output_bytes(Some(1024), &NO_RULE_BOUNDS), 1024);
    }

    #[test]
    fn a_rules_output_ceiling_clamps_the_guest_and_the_default() {
        let rule = argv_matcher::RuleBounds {
            max_output_bytes: Some(1024),
            ..NO_RULE_BOUNDS
        };
        assert_eq!(resolve_max_output_bytes(Some(1024 * 1024), &rule), 1024);
        assert_eq!(resolve_max_output_bytes(None, &rule), 1024);
    }

    /// Stdin cannot be cut without changing what the command reads, so a
    /// call over the rule's ceiling is refused.
    #[test]
    fn stdin_over_the_rules_ceiling_is_refused() {
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/cat".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: argv_matcher::RuleBounds {
                    max_stdin_bytes: Some(4),
                    ..NO_RULE_BOUNDS
                },
            }],
            PathBuf::from("/tmp/test"),
        );
        let prepared = cap.prepare(
            "/bin/cat",
            CommandOptions {
                args: vec![],
                cwd: None,
                env: vec![],
                stdin: Some(b"12345".to_vec()),
                timeout_ms: None,
                max_output_bytes: None,
            },
        );
        let Err(error) = prepared else {
            panic!("expected PermissionDenied, the call was let through");
        };
        match error {
            CommandCapError::PermissionDenied { message, .. } => {
                assert!(message.contains("max-stdin-bytes"), "{message}");
            }
            other => panic!("expected PermissionDenied, got {other:?}"),
        }
    }

    // ─── permission denied ────────────────────────────────

    #[test]
    fn run_with_empty_rules_returns_permission_denied() {
        let cap = CommandCap::from_compiled_rules(vec![], PathBuf::from("/tmp/test"));
        let result = cap.run(
            "/bin/echo",
            CommandOptions {
                args: vec!["hello".into()],
                cwd: None,
                env: vec![],
                stdin: None,
                timeout_ms: None,
                max_output_bytes: None,
            },
        );
        match result {
            Err(CommandCapError::PermissionDenied { message, .. }) => {
                assert!(message.contains("/bin/echo"));
            }
            other => panic!("expected PermissionDenied, got {other:?}"),
        }
    }

    // ─── default working directory ────────────────────────

    /// A cap over `/bin/pwd`, `/bin/ls -A` and `/bin/sh -c <script>`,
    /// with the gadget's data directory in the host layout below
    /// `root`.
    fn spawning_cap(root: &std::path::Path) -> CommandCap {
        use argv_matcher::CompiledArgvConstraint as C;
        let paths = gadget_paths(root, "spawner");
        CommandCap::from_compiled_rules(
            vec![
                CompiledCommandRule {
                    binary: "/bin/pwd".into(),
                    argv: vec![],
                    cwd: None,
                    env: vec![],
                    bounds: Default::default(),
                },
                CompiledCommandRule {
                    binary: "/bin/ls".into(),
                    argv: vec![C::Literal("-A".into())],
                    cwd: None,
                    env: vec![],
                    bounds: Default::default(),
                },
                CompiledCommandRule {
                    binary: "/bin/sh".into(),
                    argv: vec![C::Literal("-c".into()), C::AnyString],
                    cwd: None,
                    env: vec![],
                    bounds: Default::default(),
                },
                CompiledCommandRule {
                    binary: "/usr/bin/env".into(),
                    argv: vec![],
                    cwd: None,
                    env: vec![],
                    bounds: Default::default(),
                },
            ],
            paths.gadget_data,
        )
    }

    #[cfg(unix)]
    fn stdout_line(result: &CommandResult) -> String {
        String::from_utf8_lossy(&result.stdout)
            .trim_end()
            .to_string()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn default_cwd_is_outside_the_gadget_data_dir() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

        let data = gadget_paths(root.path(), "spawner").gadget_data;
        std::fs::create_dir_all(&data).expect("data dir");
        let data = data.canonicalize().expect("canonical data dir");
        assert!(
            !std::path::Path::new(&cwd).starts_with(&data),
            "the default cwd `{cwd}` lies in the gadget's data directory"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn each_spawn_gets_its_own_cwd() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        let first = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));
        let second = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

        assert_ne!(first, second, "two spawns shared the cwd `{first}`");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn default_cwd_is_removed_after_the_run() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

        assert!(
            !std::path::Path::new(&cwd).exists(),
            "the default cwd `{cwd}` outlived the run"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn no_exec_cwd_is_created_in_the_gadget_data_dir() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        cap.run("/bin/pwd", options(&[])).expect("pwd runs");

        let data = gadget_paths(root.path(), "spawner").gadget_data;
        assert!(
            !data.join("exec-cwd").exists(),
            "a run created `exec-cwd/` in the gadget's data directory"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn default_cwd_is_empty() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());
        cap.run("/bin/sh", options(&["-c", "touch left-behind"]))
            .expect("sh runs");

        let listing = cap.run("/bin/ls", options(&["-A"])).expect("ls runs");

        assert_eq!(stdout_line(&listing), "", "the default cwd is not empty");
    }

    /// A cap whose spawn directories go below a base the test owns,
    /// so the test can see whether a run leaves anything behind.
    fn cap_with_spawn_base(root: &std::path::Path) -> (CommandCap, PathBuf) {
        let base = root.join("spawn-base");
        std::fs::create_dir_all(&base).expect("spawn base");
        (spawning_cap(root).with_spawn_base(base.clone()), base)
    }

    fn entries(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn spawn_dirs_are_removed_after_a_timeout() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let mut opts = options(&["-c", "sleep 5"]);
        opts.timeout_ms = Some(150);

        let result = cap.run("/bin/sh", opts);

        assert!(
            matches!(result, Err(CommandCapError::Timeout)),
            "{result:?}"
        );
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn spawn_dirs_are_removed_after_too_much_output() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let mut opts = options(&["-c", "head -c 1024 /dev/zero"]);
        opts.max_output_bytes = Some(64);

        let result = cap.run("/bin/sh", opts);

        assert!(
            matches!(result, Err(CommandCapError::OutputTooLarge(..))),
            "{result:?}"
        );
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn spawn_dirs_are_removed_after_a_failed_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let base = root.path().join("spawn-base");
        std::fs::create_dir_all(&base).expect("spawn base");
        let missing = root.path().join("no-such-program");
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: missing.to_string_lossy().into_owned(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            gadget_paths(root.path(), "spawner").gadget_data,
        )
        .with_spawn_base(base.clone());

        let result = cap.run(&missing.to_string_lossy(), options(&[]));

        assert!(
            matches!(result, Err(CommandCapError::SpawnFailed { .. })),
            "{result:?}"
        );
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    // ─── openers behind another name ──────────────────────

    /// A program `dir/name` that creates `marker` when it runs.
    #[cfg(unix)]
    fn marker_program(dir: &std::path::Path, name: &str, marker: &std::path::Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        std::fs::create_dir_all(dir).expect("program dir");
        let program = dir.join(name);
        std::fs::write(
            &program,
            format!("#!/bin/sh\n/usr/bin/touch '{}'\n", marker.display()),
        )
        .expect("write the program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("make the program executable");
        program
    }

    /// A cap with one rule that grants `binary` without arguments, whose
    /// children get `search_path` as their `PATH`.
    #[cfg(unix)]
    fn cap_granting(root: &std::path::Path, binary: &str, search_path: &str) -> CommandCap {
        CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: binary.to_owned(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            gadget_paths(root, "spawner").gadget_data,
        )
        .with_search_path(search_path)
    }

    /// An opener hands its argument to any registered application, so a
    /// link that gives one an innocent name is refused like the opener.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_symlink_to_an_opener_under_another_name_is_denied() {
        for opener in ["open", "xdg-open", "Start"] {
            let root = tempfile::TempDir::new().expect("tempdir");
            let marker = root.path().join("ran");
            let target = marker_program(&root.path().join("bin"), opener, &marker);
            let launcher = root.path().join("launcher");
            std::os::unix::fs::symlink(&target, &launcher).expect("link the opener");
            let binary = launcher.to_string_lossy().into_owned();

            let result =
                cap_granting(root.path(), &binary, COMMAND_PATH).run(&binary, options(&[]));

            match result {
                Err(CommandCapError::PermissionDenied { message, .. }) => {
                    assert!(message.contains("opener"), "{opener}: {message}");
                }
                other => panic!("{opener}: expected PermissionDenied, got {other:?}"),
            }
            assert!(!marker.exists(), "{opener}: the opener ran");
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bare_name_that_the_path_resolves_to_an_opener_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let marker = root.path().join("ran");
        let target = marker_program(&root.path().join("bin"), "xdg-open", &marker);
        let search_dir = root.path().join("search");
        std::fs::create_dir_all(&search_dir).expect("search dir");
        std::os::unix::fs::symlink(&target, search_dir.join("launcher")).expect("link the opener");

        let result = cap_granting(root.path(), "launcher", &search_dir.to_string_lossy())
            .run("launcher", options(&[]));

        match result {
            Err(CommandCapError::PermissionDenied { message, .. }) => {
                assert!(message.contains("opener"), "{message}");
            }
            other => panic!("expected PermissionDenied, got {other:?}"),
        }
        assert!(!marker.exists(), "the opener ran");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_symlink_to_a_program_that_is_no_opener_runs() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let marker = root.path().join("ran");
        let target = marker_program(&root.path().join("bin"), "opener-tool", &marker);
        let runner = root.path().join("runner");
        std::os::unix::fs::symlink(&target, &runner).expect("link the program");
        let binary = runner.to_string_lossy().into_owned();

        cap_granting(root.path(), &binary, COMMAND_PATH)
            .run(&binary, options(&[]))
            .expect("the program runs");

        assert!(marker.exists(), "the program did not run");
    }

    // ─── the program that runs is the program checked ─────

    /// A link pointed at an opener between the check and the start does not
    /// change what runs.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_link_changed_after_the_check_does_not_change_the_program_that_runs() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let tool_ran = root.path().join("tool.ran");
        let open_ran = root.path().join("open.ran");
        let tool = marker_program(&root.path().join("bin"), "tool", &tool_ran);
        let opener = marker_program(&root.path().join("bin"), "open", &open_ran);
        let link = root.path().join("launcher");
        std::os::unix::fs::symlink(&tool, &link).expect("link the tool");
        let binary = link.to_string_lossy().into_owned();
        let cap = cap_granting(root.path(), &binary, COMMAND_PATH);

        let (run, _kill) = cap
            .start(&binary, options(&[]))
            .expect("a link to the tool passes the check");
        std::fs::remove_file(&link).expect("unlink");
        std::os::unix::fs::symlink(&opener, &link).expect("link the opener");
        run.await.expect("the checked program runs");

        assert!(tool_ran.exists(), "the checked program did not run");
        assert!(!open_ran.exists(), "the opener ran");
    }

    /// A program reads the name it was started by from `argv[0]`, so a link
    /// keeps working as the rule's name.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_started_through_a_link_sees_the_rule_name_as_argv0() {
        use argv_matcher::CompiledArgvConstraint as C;
        let root = tempfile::TempDir::new().expect("tempdir");
        let link = root.path().join("launcher");
        std::os::unix::fs::symlink("/bin/bash", &link).expect("link bash");
        let binary = link.to_string_lossy().into_owned();
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: binary.clone(),
                argv: vec![C::Literal("-c".into()), C::AnyString],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            gadget_paths(root.path(), "spawner").gadget_data,
        );

        let result = cap
            .run(&binary, options(&["-c", r#"printf %s "$0""#]))
            .expect("bash runs");

        assert_eq!(String::from_utf8_lossy(&result.stdout), binary);
    }

    /// A program that is missing at the check fails the call even when it
    /// appears before the start, so nothing unchecked runs.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_missing_at_the_check_does_not_run_when_it_appears_later() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let search_dir = root.path().join("search");
        std::fs::create_dir_all(&search_dir).expect("search dir");
        let bare = ("late-tool".to_owned(), "late-tool", search_dir.clone());
        let absolute = (
            root.path().join("late").to_string_lossy().into_owned(),
            "late",
            root.path().to_path_buf(),
        );

        for (binary, name, dir) in [bare, absolute] {
            let marker = root.path().join(format!("{name}.ran"));
            let cap = cap_granting(root.path(), &binary, &search_dir.to_string_lossy());
            let (run, _kill) = cap
                .start(&binary, options(&[]))
                .expect("a missing program is no refusal");
            marker_program(&dir, name, &marker);

            let error = run.await.expect_err("the program was missing at the check");

            match WitCommandError::from(error) {
                WitCommandError::SpawnFailed(message) => assert_eq!(
                    message,
                    format!("spawn `{binary}`: No such file or directory (os error 2)")
                ),
                other => panic!("{binary}: expected SpawnFailed, got {other:?}"),
            }
            assert!(!marker.exists(), "{binary}: the late program ran");
        }
    }

    /// A refusal of the arguments comes before a missing program, so a call
    /// the rule denies cannot tell which programs exist.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_argument_with_a_missing_program_is_denied_not_reported_missing() {
        use argv_matcher::CompiledArgvConstraint as C;
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        let missing = root.path().join("no-such-program");
        let binary = missing.to_string_lossy().into_owned();
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: binary.clone(),
                argv: vec![C::PathUnder(root.path().to_path_buf())],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            gadget_paths(root.path(), "w").gadget_data,
        );
        let inside_app_data = app_data.join("gadget-home/w/sql").display().to_string();

        assert_denied(cap.run(&binary, options(&[&inside_app_data])));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn spawn_dirs_with_read_only_subdirectories_are_removed() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());

        let result = cap
            .run(
                "/bin/sh",
                options(&[
                    "-c",
                    "mkdir -p a/b && touch a/b/f && chmod 555 a/b a && chmod 000 a",
                ]),
            )
            .expect("sh runs");

        assert_eq!(
            result.exit_code,
            Some(0),
            "{:?}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn denied_call_creates_no_spawn_dir() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let mut guest_cwd = options(&[]);
        guest_cwd.cwd = Some(root.path().to_string_lossy().into_owned());
        let mut undeclared_env = options(&[]);
        undeclared_env.env = vec![("GIT_DIR".into(), "x".into())];
        let denials = [
            ("argv no rule accepts", options(&["unexpected-argument"])),
            ("cwd without a rule cwd", guest_cwd),
            ("env not declared", undeclared_env),
        ];

        for (case, opts) in denials {
            let result = cap.run("/bin/pwd", opts);

            assert!(
                matches!(result, Err(CommandCapError::PermissionDenied { .. })),
                "{case}: {result:?}"
            );
            assert_eq!(entries(&base), Vec::<String>::new(), "{case}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn spawn_dirs_are_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::TempDir::new().expect("tempdir");

        let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");

        let root = dirs.cwd().parent().expect("cwd has a parent");
        for dir in [root, dirs.cwd()] {
            let mode = std::fs::metadata(dir)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
        }
        assert!(
            root.file_name()
                .expect("root has a name")
                .to_string_lossy()
                .starts_with(SPAWN_DIR_PREFIX)
        );
    }

    #[test]
    fn dropping_spawn_dirs_removes_them() {
        let base = tempfile::TempDir::new().expect("tempdir");
        let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
        std::fs::write(dirs.cwd().join("file"), b"x").expect("write");

        drop(dirs);

        assert_eq!(entries(base.path()), Vec::<String>::new());
    }

    #[test]
    fn dropping_spawn_dirs_that_are_already_gone_does_not_panic() {
        let base = tempfile::TempDir::new().expect("tempdir");
        let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
        std::fs::remove_dir_all(dirs.cwd().parent().expect("root")).expect("remove");

        drop(dirs);

        assert_eq!(entries(base.path()), Vec::<String>::new());
    }

    #[test]
    fn making_a_missing_tree_removable_is_a_no_op() {
        let base = tempfile::TempDir::new().expect("tempdir");
        make_tree_removable(&base.path().join("missing"));
    }

    #[test]
    fn a_missing_spawn_base_fails_the_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path()).with_spawn_base(root.path().join("missing"));

        let result = cap.run("/bin/pwd", options(&[]));

        assert!(
            matches!(result, Err(CommandCapError::SpawnFailed { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn spawn_dirs_in_a_missing_base_fail_to_create() {
        let base = tempfile::TempDir::new().expect("tempdir");
        assert!(SpawnDirs::create(&base.path().join("missing")).is_err());
    }

    // ─── the child's environment ──────────────────────────

    /// The child's environment as `/usr/bin/env` prints it, which adds
    /// nothing of its own (a shell would add `PWD`, `SHLVL` and `_`).
    #[cfg(unix)]
    fn child_env(cap: &CommandCap) -> Vec<(String, String)> {
        let result = cap.run("/usr/bin/env", options(&[])).expect("env runs");
        String::from_utf8_lossy(&result.stdout)
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[cfg(unix)]
    fn child_var(env: &[(String, String)], key: &str) -> Option<String> {
        env.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn child_env_has_only_allowlisted_keys() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        let unexpected: Vec<String> = child_env(&cap)
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| {
                !matches!(
                    key.as_str(),
                    "LANG"
                        | "LANGUAGE"
                        | "TZ"
                        | "__CF_USER_TEXT_ENCODING"
                        | "PATH"
                        | "HOME"
                        | "TMPDIR"
                ) && !key.starts_with("LC_")
            })
            .collect();

        assert_eq!(
            unexpected,
            Vec::<String>::new(),
            "keys outside the allowlist"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn child_path_is_the_fixed_path() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = spawning_cap(root.path());

        let path = child_var(&child_env(&cap), "PATH");

        assert_eq!(
            path.as_deref(),
            Some("/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin")
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn child_home_and_tmpdir_are_empty_spawn_dirs() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let base = base.canonicalize().expect("canonical base");

        let result = cap
            .run(
                "/bin/sh",
                options(&[
                    "-c",
                    "cd \"$HOME\" && pwd -P && ls -A && cd \"$TMPDIR\" && pwd -P && ls -A",
                ]),
            )
            .expect("sh runs");

        let output = String::from_utf8_lossy(&result.stdout).into_owned();
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(
            lines.len(),
            2,
            "HOME or TMPDIR is missing or not empty: {output:?}"
        );
        for dir in lines {
            assert!(
                std::path::Path::new(dir).starts_with(&base),
                "`{dir}` is not a spawn directory"
            );
        }
    }

    #[test]
    fn credentials_are_not_inherited() {
        let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
        let inherited = [
            "PGPASSWORD",
            "MYSQL_PWD",
            "DATABASE_URL",
            "SENTRY_DSN",
            "KUBECONFIG",
            "GITHUB_TOKEN",
            "SSH_AUTH_SOCK",
            "USER",
        ]
        .map(|key| (key.into(), "secret".into()));

        let env = build_command_env(inherited, COMMAND_PATH, &dirs, &[]);

        let leaked: Vec<_> = env
            .iter()
            .filter(|(_, value)| value == "secret")
            .map(|(key, _)| key.clone())
            .collect();
        assert_eq!(leaked, Vec::<std::ffi::OsString>::new());
    }

    #[test]
    fn locale_and_time_zone_are_inherited() {
        let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
        let inherited = [
            ("LANG", "de_DE.UTF-8"),
            ("LANGUAGE", "de"),
            ("LC_CTYPE", "UTF-8"),
            ("LC_ALL", "C"),
            ("TZ", "Europe/Berlin"),
            ("__CF_USER_TEXT_ENCODING", "0x1F5:0x0:0x0"),
        ]
        .map(|(key, value)| (key.into(), value.into()));

        let env = build_command_env(inherited.clone(), COMMAND_PATH, &dirs, &[]);

        for (key, value) in inherited {
            assert!(
                env.contains(&(key.clone(), value)),
                "{key:?} was not inherited"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_key_that_is_not_utf8_is_not_inherited() {
        use std::os::unix::ffi::OsStringExt;
        let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
        let key = std::ffi::OsString::from_vec(b"LC_\xff".to_vec());

        let env = build_command_env([(key.clone(), "x".into())], COMMAND_PATH, &dirs, &[]);

        assert!(!env.iter().any(|(name, _)| name == &key));
    }

    #[test]
    fn host_path_home_and_tmpdir_are_replaced() {
        let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
        let inherited = [
            ("PATH", "/Users/me/evil:/usr/bin"),
            ("HOME", "/Users/me"),
            ("TMPDIR", "/var/folders/xy/T/"),
        ]
        .map(|(key, value)| (key.into(), value.into()));

        let env = build_command_env(inherited, COMMAND_PATH, &dirs, &[]);

        let value = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(value("PATH"), Some(COMMAND_PATH.into()));
        assert_eq!(value("HOME"), Some(dirs.home().as_os_str().to_owned()));
        assert_eq!(value("TMPDIR"), Some(dirs.tmp().as_os_str().to_owned()));
    }

    #[test]
    fn overrides_replace_existing_env_vars() {
        let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
        let inherited = [("LANG".into(), "de_DE.UTF-8".into())];

        let env = build_command_env(
            inherited,
            COMMAND_PATH,
            &dirs,
            &[("LANG".into(), "C".into())],
        );

        let langs: Vec<_> = env.iter().filter(|(key, _)| key == "LANG").collect();
        assert_eq!(langs, vec![&("LANG".into(), "C".into())]);
    }

    // ─── declared environment overrides ───────────────────

    /// A cap over `/usr/bin/env` whose rule declares the env keys of
    /// `declaration` (TOML table body), compiled for a gadget laid out
    /// below `root`.
    fn env_cap(root: &std::path::Path, declaration: &str) -> CommandCap {
        let manifest = crate::wasm::manifest::Manifest::parse(&format!(
            r#"
            [gadget]
            id = "env"
            name = "Env"
            description = "Env"
            version = "0.1.0"
            wasm = "env.wasm"
            icon = "heroicons:beaker"
            [[permissions.command]]
            binary = "/usr/bin/env"
            [permissions.command.env]
            {declaration}
            "#
        ))
        .expect("test manifest parses");
        let rules = manifest.permissions.expect("permissions").command;
        let paths = gadget_paths(root, "env");
        CommandCap::new(&rules, &paths, paths.gadget_data.clone()).expect("rules compile")
    }

    fn with_env(pairs: &[(&str, &str)]) -> CommandOptions {
        let mut opts = options(&[]);
        opts.env = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        opts
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn undeclared_env_override_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_COMMITTER_NAME", "x")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ld_preload_override_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("LD_PRELOAD", "evil.so")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_override_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("PATH", "/tmp")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn env_key_case_must_match_the_declaration() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("git_author_name", "x")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn env_value_violating_its_constraint_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(
            root.path(),
            r#"LC_ALL = { kind = "enum", values = ["C", "en_US.UTF-8"] }"#,
        );

        assert_denied(cap.run("/usr/bin/env", with_env(&[("LC_ALL", "de_DE.UTF-8")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn env_value_with_nul_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_AUTHOR_NAME", "a\0b")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pattern_env_value_with_a_path_separator_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_DIR = { kind = "any-string" }"#);

        assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_DIR", "../repo/.git")])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_env_value_outside_root_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        std::fs::create_dir_all(root.path().join("elsewhere")).expect("elsewhere");
        let cap = env_cap(
            root.path(),
            r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
        );

        let outside = root.path().join("elsewhere");
        assert_denied(cap.run(
            "/usr/bin/env",
            with_env(&[("GIT_DIR", &outside.to_string_lossy())]),
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_env_value_with_dotdot_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let repo = projects(root.path()).join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        let cap = env_cap(
            root.path(),
            r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
        );

        let value = repo.join("../repo");
        assert_denied(cap.run(
            "/usr/bin/env",
            with_env(&[("GIT_DIR", &value.to_string_lossy())]),
        ));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_env_value_reaches_the_child_canonical() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let repo = projects(root.path()).join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        std::os::unix::fs::symlink(&repo, projects(root.path()).join("alias")).expect("link");
        let cap = env_cap(
            root.path(),
            r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
        );

        let value = projects(root.path()).join("alias");
        let result = cap
            .run(
                "/usr/bin/env",
                with_env(&[("GIT_DIR", &value.to_string_lossy())]),
            )
            .expect("env runs");

        let env = String::from_utf8_lossy(&result.stdout).into_owned();
        let canonical = repo.canonicalize().expect("canonical repo");
        assert!(
            env.lines()
                .any(|line| line == format!("GIT_DIR={}", canonical.display())),
            "{env}"
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn declared_env_override_reaches_the_child() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

        let result = cap
            .run("/usr/bin/env", with_env(&[("GIT_AUTHOR_NAME", "Jo Doe")]))
            .expect("env runs");

        assert!(String::from_utf8_lossy(&result.stdout).contains("GIT_AUTHOR_NAME=Jo Doe\n"));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn declared_override_replaces_a_base_key() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = env_cap(root.path(), r#"LANG = { kind = "literal", value = "C" }"#);

        let result = cap
            .run("/usr/bin/env", with_env(&[("LANG", "C")]))
            .expect("env runs");

        let stdout = String::from_utf8_lossy(&result.stdout).into_owned();
        let langs: Vec<&str> = stdout
            .lines()
            .filter(|line| line.starts_with("LANG="))
            .collect();
        assert_eq!(langs, vec!["LANG=C"]);
    }

    // ─── the gadget's writable areas ──────────────────────

    /// Compile one rule (TOML body below `binary = "/bin/pwd"`) for the
    /// gadget `w` laid out below `root` (app data at `root/app-data`).
    fn cap_from_rule(
        root: &std::path::Path,
        body: &str,
        paths: &crate::paths::GadgetPaths,
    ) -> anyhow::Result<CommandCap> {
        let manifest = crate::wasm::manifest::Manifest::parse(&format!(
            r#"
            [gadget]
            id = "w"
            name = "W"
            description = "W"
            version = "0.1.0"
            wasm = "w.wasm"
            icon = "heroicons:beaker"
            [[permissions.command]]
            binary = "/bin/pwd"
            {body}
            "#
        ))?;
        let rules = manifest.permissions.expect("permissions").command;
        let _ = root;
        CommandCap::new(&rules, paths, paths.gadget_data.clone())
    }

    /// `root/app-data` with the gadget's data, another gadget's data and
    /// the installed packages, created.
    fn app_data(root: &std::path::Path) -> PathBuf {
        let app_data = root.join("app-data");
        for dir in ["gadget-home/w/sql", "gadget-home/other", "gadgets"] {
            std::fs::create_dir_all(app_data.join(dir)).expect("app data dirs");
        }
        app_data
    }

    fn load_error(root: &std::path::Path, body: &str) -> String {
        match cap_from_rule(root, body, &gadget_paths(root, "w")) {
            Ok(_) => "loaded".to_string(),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn cwd_root_resolving_into_gadget_data_is_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());

        let error = load_error(
            root.path(),
            &format!("cwd = \"{}\"", app_data.join("gadget-home/w/sql").display()),
        );

        assert!(error.contains("the gadget can write"), "{error}");
    }

    #[test]
    fn roots_in_other_gadgets_data_or_packages_are_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        let bodies = [
            format!("cwd = \"{}\"", app_data.join("gadget-home/other").display()),
            format!("cwd = \"{}\"", app_data.join("gadgets").display()),
            format!(
                "argv = [{{ kind = \"path-under\", root = \"{}\" }}]",
                app_data.join("gadget-home/other").display()
            ),
            format!(
                "[permissions.command.env]\nX = {{ kind = \"path-under\", root = \"{}\" }}",
                app_data.display()
            ),
        ];

        let loaded: Vec<&String> = bodies
            .iter()
            .filter(|body| load_error(root.path(), body) == "loaded")
            .collect();

        assert_eq!(loaded, Vec::<&String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_root_into_app_data_is_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::fs::create_dir_all(root.path().join("home")).expect("home");
        std::os::unix::fs::symlink(&app_data, root.path().join("home/link")).expect("link");

        let error = load_error(root.path(), "cwd = \"${home}/link/gadget-home\"");

        assert!(error.contains("the gadget can write"), "{error}");
    }

    /// APFS is case-insensitive by default: a root spelled in other case
    /// names the same directory.
    #[cfg(target_os = "macos")]
    #[test]
    fn case_variant_root_into_app_data_is_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        let variant = root.path().join("APP-DATA/GADGET-HOME/w/new");
        if !root.path().join("APP-DATA").exists() {
            return;
        }
        let _ = app_data;

        let error = load_error(root.path(), &format!("cwd = \"{}\"", variant.display()));

        assert!(error.contains("the gadget can write"), "{error}");
    }

    #[test]
    fn literal_values_resolving_into_app_data_are_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path()).display().to_string();
        let bodies = [
            format!("argv = [{{ kind = \"literal\", value = \"{app_data}/gadget-home/w/x\" }}]"),
            format!(
                "argv = [{{ kind = \"literal\", value = \"--file={app_data}/./gadget-home/x\" }}]"
            ),
            format!(
                "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"/etc:{app_data}//gadget-home/w\" }}"
            ),
            format!(
                "[permissions.command.env]\nX = {{ kind = \"enum\", values = [\"file://{app_data}/gadgets/w.torchsnap\"] }}"
            ),
        ];

        let loaded: Vec<&String> = bodies
            .iter()
            .filter(|body| load_error(root.path(), body) == "loaded")
            .collect();

        assert_eq!(loaded, Vec::<&String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn literal_through_symlink_into_app_data_is_rejected() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::os::unix::fs::symlink(&app_data, root.path().join("alias")).expect("link");

        let error = load_error(
            root.path(),
            &format!(
                "argv = [{{ kind = \"literal\", value = \"{}/gadget-home/w\" }}]",
                root.path().join("alias").display()
            ),
        );

        assert!(error.contains("the gadget can write"), "{error}");
    }

    #[test]
    fn a_dev_gadget_package_is_off_limits_for_cwd_and_env() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        let package = root.path().join("repo/gadgets/w");
        std::fs::create_dir_all(package.join("scripts")).expect("package");
        let mut paths = gadget_paths(root.path(), "w");
        paths.gadget_archive = package.clone();
        let bodies = [
            format!("cwd = \"{}\"", package.join("scripts").display()),
            format!(
                "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"{}/x\" }}",
                package.display()
            ),
        ];

        let loaded: Vec<&String> = bodies
            .iter()
            .filter(|body| cap_from_rule(root.path(), body, &paths).is_ok())
            .collect();

        assert_eq!(loaded, Vec::<&String>::new());
    }

    #[test]
    fn argv_may_name_files_in_the_gadget_package() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        let paths = gadget_paths(root.path(), "w");

        let cap = cap_from_rule(
            root.path(),
            "argv = [{ kind = \"literal\", value = \"${gadget-archive}\" }]",
            &paths,
        );

        assert!(cap.is_ok(), "{:?}", cap.err());
    }

    #[test]
    fn gadget_data_dir_outside_gadget_home_fails_to_load() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let mut paths = gadget_paths(root.path(), "w");
        paths.gadget_data = root.path().join("somewhere/w");

        let cap = cap_from_rule(root.path(), "", &paths);

        assert!(
            cap.is_err(),
            "loaded with a data directory outside gadget-home"
        );
    }

    /// A root that cannot be resolved at load (a dangling link) loads,
    /// and the check at run time denies it.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn root_through_dangling_symlink_loads_but_is_denied_at_run() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        std::fs::create_dir_all(root.path().join("home")).expect("home");
        std::os::unix::fs::symlink(root.path().join("missing"), root.path().join("home/link"))
            .expect("link");
        let cap = cap_from_rule(
            root.path(),
            "cwd = \"${home}/link/repo\"",
            &gadget_paths(root.path(), "w"),
        )
        .expect("loads");

        assert_denied(cap.run("/bin/pwd", options(&[])));
    }

    /// A rule whose root contains the app data (here: the test root).
    fn broad_cap(root: &std::path::Path) -> CommandCap {
        cap_from_rule(
            root,
            &format!(
                "cwd = \"{}\"\nargv = [{{ kind = \"rest\", constraint = {{ kind = \"path-under\", root = \"{}\" }} }}]\n[permissions.command.env]\nGIT_DIR = {{ kind = \"path-under\", root = \"{}\" }}",
                root.display(),
                root.display(),
                root.display()
            ),
            &gadget_paths(root, "w"),
        )
        .expect("a root containing the app data loads")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_in_gadget_data_under_a_broad_root_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        let cap = broad_cap(root.path());

        assert_denied(cap.run("/bin/pwd", with_cwd(&app_data.join("gadget-home/w/sql"))));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_through_symlink_into_app_data_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects")).expect("projects");
        std::os::unix::fs::symlink(
            app_data.join("gadget-home/other"),
            root.path().join("projects/link"),
        )
        .expect("link");
        let cap = broad_cap(root.path());

        assert_denied(cap.run("/bin/pwd", with_cwd(&root.path().join("projects/link"))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cwd_containing_the_app_data_dir_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        let cap = broad_cap(root.path());

        assert_denied(cap.run("/bin/pwd", with_cwd(root.path())));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn default_cwd_at_a_root_containing_the_app_data_dir_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        let cap = broad_cap(root.path());

        assert_denied(cap.run("/bin/pwd", options(&[])));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn broad_root_containing_the_app_data_dir_allows_other_dirs() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        let projects = root.path().join("projects");
        std::fs::create_dir_all(&projects).expect("projects");
        let cap = broad_cap(root.path());

        let result = cap.run("/bin/pwd", with_cwd(&projects));

        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_argv_value_in_app_data_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects")).expect("projects");
        let cap = broad_cap(root.path());
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.args = vec![app_data.join("gadget-home/w/sql").display().to_string()];

        assert_denied(cap.run("/bin/pwd", opts));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_argv_value_containing_the_app_data_dir_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects")).expect("projects");
        let cap = broad_cap(root.path());
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.args = vec![root.path().display().to_string()];

        assert_denied(cap.run("/bin/pwd", opts));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_argv_value_with_dotdot_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects/a")).expect("projects");
        let cap = broad_cap(root.path());
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.args = vec![root.path().join("projects/a/../a").display().to_string()];

        assert_denied(cap.run("/bin/pwd", opts));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn path_under_env_value_in_app_data_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects")).expect("projects");
        let cap = broad_cap(root.path());
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.env = vec![(
            "GIT_DIR".into(),
            app_data.join("gadget-home/other").display().to_string(),
        )];

        assert_denied(cap.run("/bin/pwd", opts));
    }

    #[test]
    fn stale_spawn_dirs_are_swept() {
        let base = tempfile::TempDir::new().expect("tempdir");
        let stale = base.path().join(format!("{SPAWN_DIR_PREFIX}stale"));
        let fresh = base.path().join(format!("{SPAWN_DIR_PREFIX}fresh"));
        let unrelated = base.path().join("unrelated");
        for dir in [&stale, &fresh, &unrelated] {
            std::fs::create_dir_all(dir.join("home")).expect("dir");
        }
        let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        for dir in [&stale, &unrelated] {
            std::fs::File::open(dir)
                .expect("open dir")
                .set_modified(two_hours_ago)
                .expect("set mtime");
        }

        sweep_stale_spawn_dirs(base.path(), std::time::Duration::from_secs(3600));

        let mut left = entries(base.path());
        left.sort();
        assert_eq!(
            left,
            vec![format!("{SPAWN_DIR_PREFIX}fresh"), "unrelated".to_string()]
        );
    }

    #[test]
    fn sweeping_a_missing_base_does_nothing() {
        let base = tempfile::TempDir::new().expect("tempdir");
        sweep_stale_spawn_dirs(&base.path().join("missing"), std::time::Duration::ZERO);
    }

    #[test]
    fn without_a_package_only_the_app_data_is_writable() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        let writable = WritableAreas {
            app_data: app_data.clone(),
            package: None,
        };

        for scope in [Scope::Configuration, Scope::Argument] {
            assert_eq!(
                writable.holds(&app_data.join("x"), scope),
                Containment::Inside
            );
            assert_eq!(writable.holds(root.path(), scope), Containment::Outside);
        }
    }

    #[cfg(unix)]
    #[test]
    fn sweeping_leaves_symlinks_alone() {
        let base = tempfile::TempDir::new().expect("tempdir");
        let target = tempfile::TempDir::new().expect("target");
        let link = base.path().join(format!("{SPAWN_DIR_PREFIX}link"));
        std::os::unix::fs::symlink(target.path(), &link).expect("link");

        sweep_stale_spawn_dirs(base.path(), std::time::Duration::ZERO);

        assert!(link.symlink_metadata().is_ok());
        assert!(target.path().exists());
    }

    // ─── the rule's cwd root ──────────────────────────────

    /// A cap over `/bin/pwd` whose one rule declares `rule_cwd`, for a
    /// gadget laid out below `root` (home at `root/home`).
    fn pwd_cap(root: &std::path::Path, rule_cwd: Option<&str>) -> CommandCap {
        let paths = gadget_paths(root, "pwd");
        let rule = CommandPermissionDef {
            binary: "/bin/pwd".into(),
            argv: vec![],
            cwd: rule_cwd.map(str::to_string),
            timeout_ms_max: None,
            max_output_bytes: None,
            max_stdin_bytes: None,
            env: Default::default(),
        };
        CommandCap::new(&[rule], &paths, paths.gadget_data.clone()).expect("rule compiles")
    }

    fn with_cwd(cwd: &std::path::Path) -> CommandOptions {
        let mut opts = options(&[]);
        opts.cwd = Some(cwd.to_string_lossy().into_owned());
        opts
    }

    /// `root/home/projects`, created, as the rule root
    /// `${home}/projects` resolves it.
    fn projects(root: &std::path::Path) -> PathBuf {
        let projects = root.join("home/projects");
        std::fs::create_dir_all(&projects).expect("projects dir");
        projects
    }

    fn assert_denied(result: Result<CommandResult, CommandCapError>) {
        assert!(
            matches!(result, Err(CommandCapError::PermissionDenied { .. })),
            "expected PermissionDenied, got {result:?}"
        );
    }

    fn assert_spawn_failed(result: Result<CommandResult, CommandCapError>) {
        assert!(
            matches!(result, Err(CommandCapError::SpawnFailed { .. })),
            "expected SpawnFailed, got {result:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_without_rule_cwd_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = pwd_cap(root.path(), None);

        assert_denied(cap.run("/bin/pwd", with_cwd(root.path())));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_outside_rule_root_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        let elsewhere = root.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(&elsewhere)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_escaping_with_dotdot_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        std::fs::create_dir_all(root.path().join("home/elsewhere")).expect("elsewhere");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("../elsewhere"))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_with_dotdot_inside_root_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        std::fs::create_dir_all(projects.join("repo")).expect("repo");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("repo/../repo"))));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_through_symlink_out_of_root_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        let elsewhere = root.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        std::os::unix::fs::symlink(&elsewhere, projects.join("link")).expect("symlink");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("link"))));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_through_dangling_symlink_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        std::os::unix::fs::symlink(root.path().join("missing"), projects.join("link"))
            .expect("symlink");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("link"))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn relative_guest_cwd_is_denied() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_denied(cap.run("/bin/pwd", with_cwd(std::path::Path::new("."))));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn rule_cwd_is_the_default_cwd() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

        assert_eq!(
            std::path::Path::new(&cwd),
            projects.canonicalize().expect("canonical projects")
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn missing_rule_cwd_root_is_created_for_the_default() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let result = cap.run("/bin/pwd", options(&[]));

        assert!(result.is_ok(), "{result:?}");
        assert!(root.path().join("home/projects").is_dir());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_inside_rule_root_is_used() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let repo = projects(root.path()).join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let cwd = stdout_line(&cap.run("/bin/pwd", with_cwd(&repo)).expect("pwd runs"));

        assert_eq!(
            std::path::Path::new(&cwd),
            repo.canonicalize().expect("canonical repo")
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_equal_to_rule_root_is_used() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let cwd = stdout_line(&cap.run("/bin/pwd", with_cwd(&projects)).expect("pwd runs"));

        assert_eq!(
            std::path::Path::new(&cwd),
            projects.canonicalize().expect("canonical projects")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_guest_cwd_inside_root_fails_to_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let projects = projects(root.path());
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_spawn_failed(cap.run("/bin/pwd", with_cwd(&projects.join("missing"))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_under_a_missing_rule_root_fails_to_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_spawn_failed(cap.run(
            "/bin/pwd",
            with_cwd(&root.path().join("home/projects/repo")),
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_rule_root_that_cannot_be_created_fails_to_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        std::fs::create_dir_all(root.path().join("home")).expect("home");
        std::fs::write(root.path().join("home/projects"), b"a file").expect("file");
        let cap = pwd_cap(root.path(), Some("${home}/projects/repo"));

        assert_spawn_failed(cap.run("/bin/pwd", options(&[])));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_that_is_a_file_fails_to_spawn() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let file = projects(root.path()).join("file");
        std::fs::write(&file, b"x").expect("file");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        assert_spawn_failed(cap.run("/bin/pwd", with_cwd(&file)));
    }

    /// APFS volumes are case-insensitive by default, so a guest path in
    /// other case names the same directory and stays inside the root.
    #[cfg(target_os = "macos")]
    #[tokio::test(flavor = "multi_thread")]
    async fn guest_cwd_in_other_case_resolves_inside_root() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let repo = projects(root.path()).join("Repo");
        std::fs::create_dir_all(&repo).expect("repo");
        let other_case = repo.with_file_name("REPO");
        if !other_case.exists() {
            // A case-sensitive volume has no such directory.
            return;
        }
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let cwd = stdout_line(
            &cap.run("/bin/pwd", with_cwd(&other_case))
                .expect("pwd runs"),
        );

        assert_eq!(
            std::path::Path::new(&cwd),
            repo.canonicalize().expect("canonical repo")
        );
    }

    // ─── awake, the gadget that ships with a command grant ─

    /// Paths for a gadget whose data directory follows the host's
    /// `<app data>/gadget-home/<id>/` layout below `root`.
    fn gadget_paths(root: &std::path::Path, gadget_id: &str) -> crate::paths::GadgetPaths {
        crate::paths::GadgetPaths {
            platform: std::sync::Arc::new(crate::paths::PlatformPaths {
                home: root.join("home"),
                xdg_config: root.join("home/Library/Application Support"),
                xdg_data: root.join("home/Library/Application Support"),
            }),
            gadget_data: root.join("app-data/gadget-home").join(gadget_id),
            gadget_archive: root
                .join("app-data/gadgets")
                .join(format!("{gadget_id}.torchsnap")),
        }
    }

    fn options(args: &[&str]) -> CommandOptions {
        CommandOptions {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: None,
            env: vec![],
            stdin: None,
            timeout_ms: Some(5_000),
            max_output_bytes: None,
        }
    }

    /// The three scripts `gadgets/awake/src/backend/amphetamine.rs`
    /// sends, copied verbatim, so the host keeps accepting exactly
    /// what awake emits.
    const AWAKE_STATUS_SCRIPT: &str = "\
if application \"Amphetamine\" is running then\n\
tell application \"Amphetamine\"\n\
set isActive to session is active\n\
set remaining to session time remaining\n\
set displayAllowed to display sleep allowed\n\
end tell\n\
return isActive as text & \"|\" & remaining as text & \"|\" & displayAllowed as text\n\
else\n\
return \"not-running\"\n\
end if";
    const AWAKE_STOP_SCRIPT: &str = "tell application \"Amphetamine\" to end session";
    const AWAKE_START_SCRIPT: &str = "tell application \"Amphetamine\" to start new session \
         with options {duration:30, interval:minutes, displaySleepAllowed:false}";

    #[test]
    fn awake_manifest_compiles_into_a_command_cap() {
        let manifest = crate::wasm::manifest::Manifest::parse(include_str!(
            "../../../../gadgets/awake/manifest.toml"
        ))
        .expect("awake's manifest parses");
        let rules = manifest
            .permissions
            .expect("awake declares permissions")
            .command;
        let root = tempfile::TempDir::new().expect("tempdir");
        let paths = gadget_paths(root.path(), "awake");

        let cap = CommandCap::new(&rules, &paths, paths.gadget_data.clone())
            .expect("awake's command rules compile");

        for script in [AWAKE_STATUS_SCRIPT, AWAKE_STOP_SCRIPT, AWAKE_START_SCRIPT] {
            argv_matcher::matches(
                &cap.rules,
                "osascript",
                &[String::from("-e"), script.into()],
            )
            .unwrap_or_else(|e| panic!("awake's rule rejects {script:?}: {e}"));
        }
        let altered = AWAKE_STOP_SCRIPT.replace("end session", "quit");
        assert!(
            argv_matcher::matches(&cap.rules, "osascript", &["-e".into(), altered]).is_err(),
            "awake's rule must not accept other scripts"
        );
    }

    /// Awake names its binary without a path, so this pins that a bare
    /// name still resolves and `osascript` runs in the environment the
    /// host gives commands. The script touches no other application.
    #[cfg(target_os = "macos")]
    #[tokio::test(flavor = "multi_thread")]
    async fn osascript_runs_by_name_in_the_command_environment() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let paths = gadget_paths(root.path(), "awake");
        let rule = CommandPermissionDef {
            binary: "osascript".into(),
            argv: vec![
                crate::wasm::manifest::ArgvConstraint::Literal { value: "-e".into() },
                crate::wasm::manifest::ArgvConstraint::Literal {
                    value: "return \"ok\"".into(),
                },
            ],
            cwd: None,
            timeout_ms_max: None,
            max_output_bytes: None,
            max_stdin_bytes: None,
            env: Default::default(),
        };
        let cap = CommandCap::new(&[rule], &paths, paths.gadget_data.clone()).expect("compile");

        let result = cap
            .run("osascript", options(&["-e", "return \"ok\""]))
            .expect("osascript runs");

        assert_eq!(
            result.exit_code,
            Some(0),
            "stderr: {:?}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"ok\n");
    }

    #[test]
    fn attaching_a_console_writes_the_load_time_notes_once_as_warn_records() {
        let collector = Collector::new(true);
        let mut cap = CommandCap::from_compiled_rules(vec![], PathBuf::from("/tmp/test"));
        cap.load_notes = vec!["Command rule 0: cwd is checked when a call uses it".into()];
        let cap = cap.with_console(collector.log().for_gadget("zerotier"));
        assert!(cap.load_notes.is_empty());
        let records: Vec<_> = collector.records().into_iter().skip(1).collect();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(records[0].target, "gadget.cap.command");
        assert_eq!(records[0].gadget.as_deref(), Some("zerotier"));
    }

    // ─── What a gadget sees, and what the host keeps ─────────

    use crate::wasm::bindings::torchsnap::host::command::CommandError as WitCommandError;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missing_program_reaches_the_guest_as_a_spawn_failure_with_the_os_reason() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let missing = root.path().join("no-such-program");
        let missing = missing.to_string_lossy().into_owned();
        let base = root.path().join("spawn-base");
        std::fs::create_dir_all(&base).expect("spawn base");
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: missing.clone(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            gadget_paths(root.path(), "spawner").gadget_data,
        )
        .with_spawn_base(base);

        let error = cap
            .run(&missing, options(&[]))
            .expect_err("nothing to spawn");

        let io = crate::error::find_source::<std::io::Error>(&error)
            .unwrap_or_else(|| panic!("{error:?} has no io::Error among its sources"));
        assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
        match WitCommandError::from(error) {
            WitCommandError::SpawnFailed(message) => assert_eq!(
                message,
                format!("spawn `{missing}`: No such file or directory (os error 2)")
            ),
            other => panic!("expected SpawnFailed, got {other:?}"),
        }
    }

    #[test]
    fn a_missing_spawn_base_reaches_the_guest_with_the_os_reason_and_keeps_it() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let missing_base = root.path().join("missing");
        let cap = spawning_cap(root.path()).with_spawn_base(missing_base.clone());

        let error = cap
            .run("/bin/pwd", options(&[]))
            .expect_err("no spawn base");

        assert!(
            crate::error::find_source::<std::io::Error>(&error).is_some(),
            "{error:?} has no io::Error among its sources"
        );
        match WitCommandError::from(error) {
            WitCommandError::SpawnFailed(message) => assert!(
                message.starts_with(&format!(
                    "create the spawn directory in \"{}\": No such file or directory (os error 2)",
                    missing_base.display()
                )),
                "{message}"
            ),
            other => panic!("expected SpawnFailed, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_cwd_outside_the_rule_root_keeps_the_path_error_and_its_text() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        let elsewhere = root.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        let elsewhere = std::fs::canonicalize(&elsewhere).expect("canonical");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let error = cap
            .run("/bin/pwd", with_cwd(&elsewhere))
            .expect_err("outside the root");

        assert!(
            crate::error::find_source::<crate::wasm::path_safety::PathError>(&error).is_some(),
            "{error:?} has no PathError among its sources"
        );
        // The start refusal the gadget reads is `start-error.permission-denied`
        // with this text.
        assert!(matches!(error, CommandCapError::PermissionDenied { .. }));
        let message = error.guest_message();
        assert!(
            message.starts_with("working directory is not inside the rule's cwd: "),
            "{message}"
        );
    }

    /// What a gadget chose must not reach the log file through the text of
    /// a denial, which the host's audit record carries. The gadget's own
    /// text may hold the path error, which names the path the gadget chose.
    fn assert_names_no_guest_text(error: &CommandCapError, secret: &str) {
        let text = error.log_text();
        assert!(!text.contains(secret), "{text}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_argument_is_named_by_its_position_and_not_its_value() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let app_data = app_data(root.path());
        std::fs::create_dir_all(root.path().join("projects")).expect("projects");
        let cap = broad_cap(root.path());
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.args = vec![
            app_data
                .join("gadget-home/w/SECRET-sql")
                .display()
                .to_string(),
        ];

        let error = cap.run("/bin/pwd", opts).expect_err("denied");

        assert_names_no_guest_text(&error, "SECRET-sql");
        assert!(!error.guest_message().contains("SECRET-sql"));
        assert!(
            error
                .guest_message()
                .starts_with("argument 1 lies in or contains")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_working_directory_outside_the_rule_root_is_not_quoted_in_either_text() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        let elsewhere = root.path().join("elsewhere-SECRET");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        let elsewhere = std::fs::canonicalize(&elsewhere).expect("canonical");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let error = cap
            .run("/bin/pwd", with_cwd(&elsewhere))
            .expect_err("outside the root");

        assert_names_no_guest_text(&error, "elsewhere-SECRET");
        assert!(
            error
                .guest_message()
                .starts_with("working directory is not inside the rule's cwd"),
            "{}",
            error.guest_message()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_working_directory_with_dotdot_or_under_a_missing_root_is_not_quoted() {
        let root = tempfile::TempDir::new().expect("tempdir");
        projects(root.path());
        let cap = pwd_cap(root.path(), Some("${home}/projects"));
        let dotdot = format!("{}/home/projects/../SECRET-dd", root.path().display());

        let error = cap
            .run("/bin/pwd", with_cwd(std::path::Path::new(&dotdot)))
            .expect_err("dotdot");

        assert_names_no_guest_text(&error, "SECRET-dd");

        let missing = tempfile::TempDir::new().expect("tempdir");
        let cap = pwd_cap(missing.path(), Some("${home}/projects"));
        let guest = missing.path().join("home/projects/SECRET-repo");

        let error = cap
            .run("/bin/pwd", with_cwd(&guest))
            .expect_err("the rule root does not exist");

        assert_names_no_guest_text(&error, "SECRET-repo");
    }

    /// The io cause of a root that cannot be canonicalized is part of
    /// the text the gadget sees, whether the path error prints it or a
    /// source of the path error carries it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_cwd_under_a_missing_rule_root_tells_the_gadget_the_os_reason() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let missing_root = root.path().join("home/projects");
        let guest_cwd = missing_root.join("repo");
        let cap = pwd_cap(root.path(), Some("${home}/projects"));

        let error = cap
            .run("/bin/pwd", with_cwd(&guest_cwd))
            .expect_err("the rule root does not exist");

        match WitCommandError::from(error) {
            WitCommandError::SpawnFailed(message) => assert_eq!(
                message,
                format!(
                    "resolve working directory: root path `{}` could not be \
                     canonicalized: No such file or directory (os error 2)",
                    missing_root.display()
                )
            ),
            other => panic!("expected SpawnFailed, got {other:?}"),
        }
    }

    // ─── the call's ceiling holds for pipes ───────────────

    /// Runs `run_child_with_caps` the way `CommandCap::run` does, but
    /// with a watchdog: a hang in the code under test fails the test
    /// instead of blocking the suite.
    #[cfg(unix)]
    async fn run_raw(
        binary: &str,
        args: &[&str],
        stdin: Option<Vec<u8>>,
        timeout_ms: u64,
        max_output_bytes: u64,
    ) -> Result<CommandResult, CommandCapError> {
        let call = run_child_with_caps(
            raw_call(binary, args, stdin, timeout_ms, max_output_bytes),
            tokio::sync::oneshot::channel().1,
        );
        tokio::time::timeout(tokio::time::Duration::from_secs(15), call)
            .await
            .expect("the call outlived the watchdog, so the ceiling does not hold")
    }

    /// A call of `binary` in `/` with an empty environment.
    #[cfg(unix)]
    fn raw_call(
        binary: &str,
        args: &[&str],
        stdin: Option<Vec<u8>>,
        timeout_ms: u64,
        max_output_bytes: u64,
    ) -> ChildCall {
        ChildCall {
            binary: binary.to_owned(),
            program: resolve_program(binary, COMMAND_PATH),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: PathBuf::from("/"),
            env: vec![],
            stdin,
            timeout_ms,
            max_output_bytes,
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn stdin_larger_than_the_pipe_buffer_reaches_a_child_that_echoes_it() {
        let stdin = vec![b'x'; 16 << 20];

        let result = run_raw("/bin/cat", &[], Some(stdin), 10_000, 32 << 20)
            .await
            .expect("cat echoes the input");

        assert_eq!(result.exit_code, Some(0));
        assert_eq!(result.stdout.len(), 16 << 20);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_child_that_never_reads_stdin_is_stopped_at_the_timeout() {
        let stdin = vec![b'x'; 1 << 20];

        let result = run_raw("/bin/sleep", &["20"], Some(stdin), 300, 1024).await;

        assert!(
            matches!(result, Err(CommandCapError::Timeout)),
            "{result:?}"
        );
    }

    /// A process the command started still holds the pipes when the drain
    /// grace ends. The command's own status and the output it wrote are
    /// the result; the call does not report a timeout for a command that
    /// exited.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_background_process_holding_stdout_does_not_hold_the_call() {
        let result = run_raw(
            "/bin/sh",
            &["-c", "sleep 20 & echo done"],
            None,
            10_000,
            1024,
        )
        .await
        .expect("the shell exited, so its status is the result");

        assert_eq!(result.exit_code, Some(0));
        assert_eq!(result.stdout, b"done\n");
        assert!(result.output_incomplete);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_background_process_holding_only_stderr_keeps_what_both_pipes_delivered() {
        let result = run_raw(
            "/bin/sh",
            &["-c", "echo out; echo err >&2; sleep 20 >/dev/null &"],
            None,
            10_000,
            1024,
        )
        .await
        .expect("the shell exited, so its status is the result");

        assert_eq!(result.exit_code, Some(0));
        assert_eq!(result.stdout, b"out\n");
        assert_eq!(result.stderr, b"err\n");
        assert!(result.output_incomplete);
    }

    /// The stdout reader ends at the first byte past the cap even though
    /// its pipe stays open, so the overflow is known while the stderr
    /// reader still waits for the background process.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn too_much_output_while_a_background_process_holds_a_pipe_is_output_too_large() {
        let result = run_raw(
            "/bin/sh",
            &["-c", "head -c 2000 /dev/zero; sleep 20 >/dev/null &"],
            None,
            10_000,
            1024,
        )
        .await;

        assert!(
            matches!(result, Err(CommandCapError::OutputTooLarge(..))),
            "{result:?}"
        );
    }

    /// Pins the flag against being set on every result.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_that_lets_go_of_its_pipes_has_complete_output() {
        let result = run_raw("/bin/sh", &["-c", "echo done"], None, 10_000, 1024)
            .await
            .expect("the shell runs");

        assert_eq!(result.stdout, b"done\n");
        assert!(!result.output_incomplete);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_child_that_exits_without_reading_stdin_reports_the_write_error() {
        let stdin = vec![b'x'; 1 << 20];

        let result = run_raw("/usr/bin/true", &[], Some(stdin), 10_000, 1024).await;

        assert!(
            matches!(result, Err(CommandCapError::SpawnFailed { .. })),
            "{result:?}"
        );
    }

    /// The write fails while the child still runs, so the call ends on the
    /// failed write and not on the child's exit or the timeout.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_child_that_closes_stdin_and_keeps_running_reports_the_write_error() {
        let stdin = vec![b'x'; 1 << 20];

        let result = run_raw(
            "/bin/sh",
            &["-c", "exec 0<&-; exec sleep 20"],
            Some(stdin),
            10_000,
            1024,
        )
        .await;

        match result {
            Err(CommandCapError::SpawnFailed { message, source }) => {
                assert_eq!(message, "writing stdin");
                assert!(source.is_some(), "the write error is kept as the cause");
            }
            other => panic!("expected SpawnFailed, got {other:?}"),
        }
    }

    // ─── waiting for the child, not for the clock ─────────
    //
    // A test that must hold on a loaded machine waits for what the child
    // reports on a fifo, and leaves the call unpolled meanwhile: an
    // unpolled call sends no signal and passes no grace, as on a runtime
    // that is slow to come back to it.

    /// How long a test waits for a child before it fails. It only ends a
    /// test that would otherwise hang, so it is generous.
    #[cfg(unix)]
    const CHILD_GUARD: std::time::Duration = std::time::Duration::from_secs(30);

    #[cfg(unix)]
    fn make_fifo(path: &std::path::Path) {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("path has no NUL");
        // SAFETY: `c_path` is a valid NUL-terminated string.
        let made = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(made, 0, "mkfifo failed");
    }

    /// Runs the blocking `wait` and returns what it returns, failing with
    /// `what` after `CHILD_GUARD`. The guard is real time, so a paused
    /// clock does not end it early.
    #[cfg(unix)]
    async fn wait_blocking<T: Send + 'static>(
        what: &'static str,
        wait: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        tokio::task::spawn_blocking(move || {
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                crate::best_effort::discard(
                    done_tx.send(wait()),
                    "a test that gave up no longer listens",
                );
            });
            done_rx.recv_timeout(CHILD_GUARD).expect(what)
        })
        .await
        .expect("the waiting task does not panic")
    }

    /// What a test hears from a script on a fifo.
    #[cfg(unix)]
    #[derive(Debug, PartialEq)]
    enum Heard {
        /// A line the script wrote.
        Line(String),
        /// The end of the file: every process that held the write end has
        /// exited.
        End,
    }

    #[cfg(unix)]
    type Listener = std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Heard>>>;

    /// Reads `fifo` on a thread of its own and passes on what it hears.
    /// The open blocks until the script opens the write end.
    #[cfg(unix)]
    fn listen(fifo: PathBuf) -> Listener {
        use std::io::BufRead;
        let (heard_tx, heard_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let file = std::fs::File::open(&fifo).expect("open the fifo");
            for line in std::io::BufReader::new(file).lines() {
                let line = line.expect("read the fifo");
                heard_tx.send(Heard::Line(line)).expect("the test listens");
            }
            heard_tx.send(Heard::End).expect("the test listens");
        });
        std::sync::Arc::new(std::sync::Mutex::new(heard_rx))
    }

    #[cfg(unix)]
    async fn hear(listener: &Listener, what: &'static str) -> Heard {
        let listener = std::sync::Arc::clone(listener);
        wait_blocking(what, move || {
            listener
                .lock()
                .expect("one hear at a time")
                .recv()
                .expect("the listener sends the end before it stops")
        })
        .await
    }

    /// The process id a script wrote as its next line.
    #[cfg(unix)]
    async fn hear_pid(listener: &Listener) -> i32 {
        match hear(listener, "the script notes its pid").await {
            Heard::Line(pid) => pid.parse().expect("a process id"),
            Heard::End => panic!("the script ended before it noted its pid"),
        }
    }

    /// How a child ended, as `waitid` reports it: `code` is `CLD_EXITED`
    /// with the exit status, or `CLD_KILLED` with the signal.
    #[cfg(unix)]
    #[derive(Debug, PartialEq)]
    struct ChildEnd {
        code: i32,
        status: i32,
    }

    /// Waits until the child `pid` has exited and leaves it unreaped, so
    /// that the call under test collects its status on its next poll.
    #[cfg(unix)]
    async fn exited_unreaped(pid: i32) -> ChildEnd {
        wait_blocking("the child exits", move || {
            let pid = libc::id_t::try_from(pid).expect("a process id is positive");
            loop {
                // SAFETY: `siginfo_t` is plain data, valid as all zeros.
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                // SAFETY: `info` is a valid out-pointer; WNOWAIT leaves the
                // child waitable.
                let waited = unsafe {
                    libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT)
                };
                if waited == 0 {
                    return ChildEnd {
                        code: info.si_code,
                        // SAFETY: `waitid` filled `info` for a child, so the
                        // status field is the one set.
                        status: unsafe { info.si_status() },
                    };
                }
                let error = std::io::Error::last_os_error();
                assert_eq!(
                    error.kind(),
                    std::io::ErrorKind::Interrupted,
                    "waitid {pid}: {error}"
                );
            }
        })
        .await
    }

    /// Polls `call` once and leaves it pending; it must not end.
    #[cfg(unix)]
    async fn poll_once<F>(mut call: std::pin::Pin<&mut F>)
    where
        F: Future,
        F::Output: std::fmt::Debug,
    {
        std::future::poll_fn(|cx| {
            if let std::task::Poll::Ready(outcome) = call.as_mut().poll(cx) {
                panic!("the call ended on a single poll: {outcome:?}");
            }
            std::task::Poll::Ready(())
        })
        .await;
    }

    // ─── no process outlives the call ─────────────────────

    /// The shell exits at once, but the `sleep` it started holds the pipes,
    /// so the call is still draining them when its ceiling passes. The
    /// clock is paused and the call left unpolled until the shell is
    /// waitable; the ceiling's poll reaps the shell before it looks at the
    /// clock, so the timeout comes after the reap however slow the machine
    /// is.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_timeout_after_the_child_was_reaped_still_ends_its_group() {
        let scratch = tempfile::TempDir::new().expect("tempdir");
        let fifo = scratch.path().join("talk");
        make_fifo(&fifo);
        let fifo_arg = fifo.to_string_lossy().into_owned();
        let ceiling_ms = 300;
        // The `sleep` keeps the fifo open, so the fifo ends when the
        // group's last process is gone.
        let script = "exec 3> \"$1\"; echo $$ >&3; sleep 1000 & echo x";
        let mut call = std::pin::pin!(run_child_with_caps(
            raw_call(
                "/bin/sh",
                &["-c", script, "sh", &fifo_arg],
                None,
                ceiling_ms,
                1024
            ),
            tokio::sync::oneshot::channel().1,
        ));

        poll_once(call.as_mut()).await;
        // The shell waits in `exec 3>` until the fifo has a reader, so it
        // cannot exit, and be reaped, within the poll that spawns it.
        let listener = listen(fifo);
        let pid = hear_pid(&listener).await;
        assert_eq!(
            exited_unreaped(pid).await,
            ChildEnd {
                code: libc::CLD_EXITED,
                status: 0
            },
            "the shell exits by itself before the ceiling"
        );
        tokio::time::advance(tokio::time::Duration::from_millis(ceiling_ms)).await;
        let result = call.await;

        assert!(
            matches!(result, Err(CommandCapError::Timeout)),
            "{result:?}"
        );
        assert_eq!(
            hear(&listener, "the group ends").await,
            Heard::End,
            "the shell's group outlived the timeout"
        );
    }

    /// The shell notes its pid, starts a `sleep` that holds none of the
    /// call's pipes, and exits. The call is left unpolled after its spawn
    /// until the shell is waitable, so the readers have reached the end of
    /// their files before the drain grace starts, however slow the machine
    /// is.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_detached_process_does_not_outlive_a_normal_exit() {
        let scratch = tempfile::TempDir::new().expect("tempdir");
        let fifo = scratch.path().join("talk");
        make_fifo(&fifo);
        let fifo_arg = fifo.to_string_lossy().into_owned();
        // The shell applies the redirections before it forks, so the
        // background process never holds the call's pipes. Redirecting
        // inside the forked process leaves a window in which it does.
        // The `sleep` keeps the fifo open, so the fifo ends when it is gone.
        let script =
            "exec 3> \"$1\"; echo $$ >&3; { sleep 1000 & } </dev/null >/dev/null 2>&1; exit 0";
        let mut call = std::pin::pin!(run_child_with_caps(
            raw_call(
                "/bin/sh",
                &["-c", script, "sh", &fifo_arg],
                None,
                10_000,
                1024
            ),
            tokio::sync::oneshot::channel().1,
        ));

        poll_once(call.as_mut()).await;
        // The shell waits in `exec 3>` until the fifo has a reader, so it
        // cannot exit, and be reaped, within the poll that spawns it.
        let listener = listen(fifo);
        let pid = hear_pid(&listener).await;
        assert_eq!(
            exited_unreaped(pid).await,
            ChildEnd {
                code: libc::CLD_EXITED,
                status: 0
            },
            "the shell exits by itself"
        );
        let result = call.await;

        let result = result.expect("the shell exits normally");
        assert_eq!(result.exit_code, Some(0));
        assert_eq!(
            hear(&listener, "the detached process ends").await,
            Heard::End,
            "the detached process outlived the call"
        );
    }

    // ─── what a pipe reader keeps ─────────────────────────

    /// A reader that yields `bytes`, then fails.
    struct FailsAfter {
        bytes: Option<Vec<u8>>,
    }

    impl tokio::io::AsyncRead for FailsAfter {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            match self.bytes.take() {
                Some(bytes) => {
                    buf.put_slice(&bytes);
                    std::task::Poll::Ready(Ok(()))
                }
                None => std::task::Poll::Ready(Err(std::io::Error::other("the pipe broke"))),
            }
        }
    }

    /// Feeds `bytes` through a pipe that stays open after them, which is
    /// how the reader of a held pipe looks, and returns what was captured
    /// once the reader finished or, when it did not, as it stands.
    async fn captured_from(bytes: &[u8], cap: u64) -> Captured {
        use tokio::io::AsyncWriteExt;
        let (mut writer, reader) = tokio::io::duplex(64 * 1024);
        let capture = SharedCapture::default();
        let reading = tokio::spawn(read_capped(reader, cap, std::sync::Arc::clone(&capture)));
        writer.write_all(bytes).await.expect("the pipe takes it");
        // Closing the pipe is the end of file the reader waits for. An
        // overflowing reader has already returned and the close is no news
        // to it.
        drop(writer);
        reading
            .await
            .expect("the reader does not panic")
            .expect("the pipe reads");
        take_capture(&capture, None)
    }

    #[tokio::test]
    async fn output_of_exactly_the_cap_does_not_overflow() {
        let captured = captured_from(&[b'x'; 1024], 1024).await;

        assert_eq!(captured.bytes.len(), 1024);
        assert!(!captured.overflowed);
    }

    #[tokio::test]
    async fn one_byte_past_the_cap_overflows_and_is_cut_to_the_cap() {
        let captured = captured_from(&[b'x'; 1025], 1024).await;

        assert_eq!(captured.bytes.len(), 1024);
        assert!(captured.overflowed);
    }

    #[tokio::test]
    async fn a_reader_that_fails_leaves_what_it_read_in_the_capture() {
        let capture = SharedCapture::default();
        let reader = FailsAfter {
            bytes: Some(b"partial".to_vec()),
        };

        let outcome = read_capped(reader, 1024, std::sync::Arc::clone(&capture)).await;

        assert!(outcome.is_err());
        assert_eq!(capture.lock().unwrap().bytes, b"partial");
        // A failed reader's output is not reported, as before.
        let reported = take_capture(&capture, Some(Ok(outcome)));
        assert!(reported.bytes.is_empty());
    }

    // ─── the awaited twin ─────────────────────────────────

    /// Runs `start` to its end.
    #[cfg(unix)]
    async fn start_and_wait(
        cap: &CommandCap,
        binary: &str,
        opts: CommandOptions,
    ) -> Result<CommandResult, CommandCapError> {
        let (future, _kill) = cap.start(binary, opts)?;
        future.await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_started_command_is_denied_before_its_spawn_dir_exists() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let mut guest_cwd = options(&[]);
        guest_cwd.cwd = Some(root.path().to_string_lossy().into_owned());
        let mut undeclared_env = options(&[]);
        undeclared_env.env = vec![("GIT_DIR".into(), "x".into())];
        let denials = [
            ("argv no rule accepts", options(&["unexpected-argument"])),
            ("cwd without a rule cwd", guest_cwd),
            ("env not declared", undeclared_env),
        ];

        for (case, opts) in denials {
            let result = cap.start("/bin/pwd", opts);

            assert!(
                matches!(result, Err(CommandCapError::PermissionDenied { .. })),
                "{case}: the start must be refused"
            );
            assert_eq!(entries(&base), Vec::<String>::new(), "{case}");
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_started_command_runs_and_its_spawn_dirs_are_gone_after() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());

        let (future, _kill) = cap.start("/bin/pwd", options(&[])).expect("pwd starts");
        assert_eq!(
            entries(&base).len(),
            1,
            "the directories exist from the start"
        );
        let result = future.await.expect("pwd runs");

        let cwd = stdout_line(&result);
        assert!(cwd.starts_with(&*base.canonicalize().unwrap().to_string_lossy()));
        assert!(!std::path::Path::new(&cwd).exists());
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_started_command_that_times_out_is_a_timeout_and_leaves_no_dirs() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let mut opts = options(&["-c", "sleep 5"]);
        opts.timeout_ms = Some(150);

        let result = start_and_wait(&cap, "/bin/sh", opts).await;

        assert!(
            matches!(result, Err(CommandCapError::Timeout)),
            "{result:?}"
        );
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    // ─── a child that holds back the terminate signal ─────
    //
    // A child that the terminate signal ends at once can be gone before
    // the poll that sent the signal checks on it, and that poll then reaps
    // it, so nothing is left to look at. A shell trap does not hold the
    // signal back reliably: bash 3.2, macOS's `sh`, can leave a trapped
    // signal pending while it blocks in `wait`. The child is therefore the
    // test binary itself, running `term_helper` alone.

    /// Names the directory with `term_helper`'s fifos `talk` and `go`. Set
    /// only for the child that `firing_the_kill_...` starts.
    #[cfg(unix)]
    const TERM_HELPER_DIR: &str = "TORCHSNAP_TEST_TERM_HELPER_DIR";

    #[cfg(unix)]
    const TERM_HELPER_TEST: &str = "caps::command::tests::term_helper";

    /// The libtest arguments that run `term_helper` alone.
    #[cfg(unix)]
    const TERM_HELPER_ARGS: [&str; 3] = ["--exact", TERM_HELPER_TEST, "--test-threads=1"];

    /// The write end of the pipe on which `term_helper`'s handler reports
    /// the terminate signal.
    #[cfg(unix)]
    static TERM_HEARD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    #[cfg(unix)]
    extern "C" fn note_term(_signal: libc::c_int) {
        let fd = TERM_HEARD.load(std::sync::atomic::Ordering::Relaxed);
        // SAFETY: `write` is async-signal-safe, and the byte outlives the
        // call.
        unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
    }

    /// The child of `firing_the_kill_...`; in every other run of the suite
    /// it returns at once. Its handler catches the terminate signal, so the
    /// signal does not end it on arrival, and reports it on a pipe. A mask
    /// would not do: it belongs to one thread, and the harness has others.
    /// The helper notes its pid on `talk`, waits for a line on `go`, then
    /// for the handler's report, and ends itself by the terminate signal
    /// with the default action restored.
    #[cfg(unix)]
    #[test]
    fn term_helper() {
        use std::io::{BufRead, Read, Write};
        use std::os::fd::FromRawFd;

        let Some(dir) = std::env::var_os(TERM_HELPER_DIR) else {
            return;
        };
        let dir = PathBuf::from(dir);

        let mut heard = [0; 2];
        // SAFETY: `heard` has room for the two descriptors.
        let piped = unsafe { libc::pipe(heard.as_mut_ptr()) };
        assert_eq!(piped, 0, "pipe: {}", std::io::Error::last_os_error());
        TERM_HEARD.store(heard[1], std::sync::atomic::Ordering::Relaxed);
        // SAFETY: `sigaction` is plain data, valid as all zeros, and the
        // handler calls only `write`.
        let installed = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            let handler: extern "C" fn(libc::c_int) = note_term;
            action.sa_sigaction = handler as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut())
        };
        assert_eq!(
            installed,
            0,
            "sigaction: {}",
            std::io::Error::last_os_error()
        );

        let mut talk = std::fs::OpenOptions::new()
            .write(true)
            .open(dir.join("talk"))
            .expect("open talk");
        writeln!(talk, "{}", std::process::id()).expect("note the pid");
        let go = std::fs::File::open(dir.join("go")).expect("open go");
        let mut line = String::new();
        std::io::BufReader::new(go)
            .read_line(&mut line)
            .expect("wait for go");
        // SAFETY: the read end is open and owned by nothing else.
        let mut heard_read = unsafe { std::fs::File::from_raw_fd(heard[0]) };
        heard_read
            .read_exact(&mut [0u8])
            .expect("wait for the terminate signal");

        // SAFETY: both take plain integers; `raise` signals this thread,
        // and the default action ends the process.
        unsafe {
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            libc::raise(libc::SIGTERM);
        }
        unreachable!("the terminate signal ends the helper");
    }

    /// A cap like `cap_with_spawn_base`'s that may also run `term_helper`,
    /// with its fifos below `fifo_root`.
    #[cfg(unix)]
    fn term_helper_cap(
        root: &std::path::Path,
        fifo_root: &std::path::Path,
    ) -> (CommandCap, PathBuf, String) {
        use argv_matcher::CompiledArgvConstraint as C;
        let base = root.join("spawn-base");
        std::fs::create_dir_all(&base).expect("spawn base");
        let binary = std::env::current_exe()
            .expect("the test binary's path")
            .to_string_lossy()
            .into_owned();
        let cap = CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: binary.clone(),
                argv: TERM_HELPER_ARGS
                    .iter()
                    .map(|arg| C::Literal((*arg).into()))
                    .collect(),
                cwd: None,
                env: vec![(
                    TERM_HELPER_DIR.into(),
                    C::PathUnder(fifo_root.canonicalize().expect("canonical fifo root")),
                )],
                bounds: Default::default(),
            }],
            gadget_paths(root, "spawner").gadget_data,
        )
        .with_spawn_base(base.clone());
        (cap, base, binary)
    }

    /// The kill sends the group a terminate signal, which ends the child.
    /// The child holds the signal back until the test has seen the call
    /// stay pending after the poll that sent it; the call is then left
    /// unpolled until the child has exited, so no kill signal can follow,
    /// and the dirs are checked after the child is gone.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn firing_the_kill_ends_the_child_and_keeps_the_dirs_until_it_has_exited() {
        let scratch = tempfile::TempDir::new().expect("tempdir");
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base, helper) = term_helper_cap(root.path(), scratch.path());
        let talk = scratch.path().join("talk");
        let go = scratch.path().join("go");
        make_fifo(&talk);
        make_fifo(&go);
        let mut opts = options(&TERM_HELPER_ARGS);
        opts.env = vec![(
            TERM_HELPER_DIR.into(),
            scratch.path().to_string_lossy().into_owned(),
        )];
        opts.timeout_ms = Some(60_000);
        let (future, kill) = cap.start(&helper, opts).expect("the helper starts");
        let mut call = std::pin::pin!(future);
        let listener = listen(talk);

        let pid = tokio::select! {
            outcome = call.as_mut() => panic!("the call ended before the kill: {outcome:?}"),
            pid = hear_pid(&listener) => pid,
        };
        assert_eq!(entries(&base).len(), 1, "the dirs exist while it runs");
        kill.send(()).expect("the future still listens");
        poll_once(call.as_mut()).await;
        wait_blocking("the helper takes the go", move || {
            use std::io::Write;
            let mut go = std::fs::OpenOptions::new()
                .write(true)
                .open(go)
                .expect("open go");
            writeln!(go, "go").expect("send the go");
        })
        .await;

        assert_eq!(hear(&listener, "the child exits").await, Heard::End);
        assert_eq!(
            exited_unreaped(pid).await,
            ChildEnd {
                code: libc::CLD_KILLED,
                status: libc::SIGTERM
            },
            "the terminate signal ended the child"
        );
        assert_eq!(entries(&base).len(), 1, "the dirs outlast the child");
        let ended = tokio::time::timeout(CHILD_GUARD, call)
            .await
            .expect("the kill ends the call");

        assert!(ended.is_err(), "a killed command is no result: {ended:?}");
        // SAFETY: signal 0 only asks whether the process exists.
        let exists = unsafe { libc::kill(pid, 0) } == 0;
        assert!(!exists, "the call did not reap the child {pid}");
        assert_eq!(entries(&base), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_future_without_a_kill_ends_the_child() {
        let scratch = tempfile::TempDir::new().expect("tempdir");
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, _base) = cap_with_spawn_base(root.path());
        let fifo = scratch.path().join("alive");
        make_fifo(&fifo);
        // `exec` makes `sleep` the child itself, holding the fifo's write
        // end: the read below sees the end of the file only when it dies.
        let script = format!("exec 3> '{}'; exec sleep 30", fifo.display());
        let mut opts = options(&["-c", &script]);
        opts.timeout_ms = Some(60_000);
        let (future, _kill) = cap.start("/bin/sh", opts).expect("sh starts");
        let task = tokio::spawn(future);
        let (opened_tx, opened_rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut file = std::fs::File::open(&fifo).expect("open the fifo");
            opened_tx.send(()).expect("the test listens");
            let mut sink = Vec::new();
            file.read_to_end(&mut sink)
                .expect("read until the writers are gone");
        });
        opened_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the child opened the fifo");

        task.abort();
        crate::best_effort::discard(task.await, "the aborted task ends with a cancellation");

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            reader.join().expect("the reader ends");
            done_tx.send(()).expect("the test listens");
        });
        done_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the child survived the drop of its future");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_kill_fired_before_the_spawn_starts_no_child() {
        let scratch = tempfile::TempDir::new().expect("tempdir");
        let root = tempfile::TempDir::new().expect("tempdir");
        let (cap, base) = cap_with_spawn_base(root.path());
        let witness = scratch.path().join("ran");
        let script = format!("echo ran > '{}'", witness.display());
        let (future, kill) = cap
            .start("/bin/sh", options(&["-c", &script]))
            .expect("sh starts");
        kill.send(()).expect("the future still listens");

        let result = future.await;

        assert!(result.is_err(), "{result:?}");
        assert!(!witness.exists(), "a child was spawned after the kill");
        assert_eq!(entries(&base), Vec::<String>::new());
    }
}
