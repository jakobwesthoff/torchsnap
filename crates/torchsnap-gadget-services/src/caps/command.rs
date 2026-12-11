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
// rules — no match means `Denied`.
//
// All I/O (spawn, stdin write, stdout/stderr drain) happens
// inside `tokio::task::block_in_place` so the synchronous-
// from-the-guest's-perspective call doesn't block the tokio
// executor.
// =========================================================

use std::path::PathBuf;

use crate::gadget_source::argv_matcher::{self, CompiledCommandRule};
use crate::gadget_source::path_safety::{Containment, lies_within};
use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::console::{Collector, Level, Log};
use torchsnap_base::error::{Cause, Chain};
use torchsnap_base::paths::PathResolver;
use torchsnap_gadget_manifest::CommandPermissionDef;
use torchsnap_gadget_manifest::permissions::{is_opener_name, path_tokens};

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
pub fn timeout_ceiling_ms(rule: Option<u32>) -> u64 {
    rule.map_or(u64::MAX, u64::from).min(MAX_COMMAND_TIMEOUT_MS)
}

/// The most output per stream a command of a rule may keep: the rule's
/// `max-output-bytes` cut to the host maximum. The install review shows
/// this value.
pub fn output_ceiling_bytes(rule: Option<u64>) -> u64 {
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
    Denied {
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
    TimedOut,
    #[error("output too large")]
    OutputTooLarge(Vec<u8>, Vec<u8>),
}

impl CommandCapError {
    /// A call the rule or the writable areas do not allow.
    fn denied(message: impl Into<String>) -> Self {
        Self::Denied {
            message: message.into(),
            source: None,
        }
    }

    /// A denial that follows from `source`, such as a path that escapes
    /// its root.
    fn denied_by(message: impl Into<String>, source: impl Into<Cause>) -> Self {
        Self::Denied {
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
            Self::Denied { message, source } | Self::SpawnFailed { message, source } => {
                let prefix = if matches!(self, Self::Denied { .. }) {
                    "permission denied"
                } else {
                    "spawn failed"
                };
                match source {
                    Some(source)
                        if !source.is::<crate::gadget_source::path_safety::PathError>() =>
                    {
                        format!("{prefix}: {message}: {}", Chain(source.as_ref()))
                    }
                    _ => format!("{prefix}: {message}"),
                }
            }
            Self::TimedOut | Self::OutputTooLarge(..) => self.to_string(),
        }
    }

    /// The text of the WIT variant's payload: the message and the outer
    /// message of its source, which is what a gadget saw before the
    /// source was kept. The chain below goes to the host's log only.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied { message, source } | Self::SpawnFailed { message, source } => {
                match source {
                    Some(source) => format!("{message}: {}", guest_cause(source.as_ref())),
                    None => message.clone(),
                }
            }
            Self::TimedOut | Self::OutputTooLarge(..) => self.to_string(),
        }
    }
}

/// The text of a source as the gadget saw it.
///
/// A path error used to print the io error of a failed canonicalization
/// in its own message, so the gadget's text for it carries the whole
/// chain. Every other source is shown by its own message.
fn guest_cause(source: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    if source.is::<crate::gadget_source::path_safety::PathError>() {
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
/// [`CommandCapError::TimedOut`], not a result.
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
/// lies in an area the gadget can write: Torchsnap's `own_dirs`
/// ([`torchsnap_base::app_dirs::AppDirs::own_dirs`]) and the gadget's
/// package. The install review runs this so a gadget that would fail to
/// load is refused before it is installed; [`CommandCap::new`] runs it
/// again at load.
pub fn check_command_rules(
    rules_raw: &[CommandPermissionDef],
    resolver: &impl PathResolver,
    own_dirs: &[OwnDir],
) -> anyhow::Result<()> {
    let writable = WritableAreas::for_gadget(own_dirs, resolver);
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
    /// roots or fixed values lie in an area the gadget can write (see
    /// [`check_command_rules`]).
    pub fn new(
        rules_raw: &[CommandPermissionDef],
        resolver: &impl PathResolver,
        own_dirs: &[OwnDir],
    ) -> anyhow::Result<Self> {
        let writable = WritableAreas::for_gadget(own_dirs, resolver);
        let mut load_notes = Vec::new();
        let rules = compile_checked_rules(rules_raw, resolver, &writable, &mut load_notes)?;
        let spawn_base = default_spawn_base();
        sweep_stale_spawn_dirs(&spawn_base, STALE_SPAWN_DIR_TTL);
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
    /// gadget's only writable area, as it is.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_compiled_rules(rules: Vec<CompiledCommandRule>, app_data_dir: PathBuf) -> Self {
        Self {
            rules,
            writable: WritableAreas {
                own: vec![OwnDir::Data(app_data_dir)],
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
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_spawn_base(mut self, base: PathBuf) -> Self {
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

/// The areas whose files the gadget controls: Torchsnap's own
/// directories ([`torchsnap_base::app_dirs::AppDirs::own_dirs`]) and
/// the gadget's own package.
///
/// Each own directory holds files gadgets decide. The data directory
/// holds every gadget's `gadget-home/<id>/`, the installed packages in
/// `gadgets/` and the host's stores, which keep values gadgets set. The
/// cache directory holds the icons gadgets hand over, the log directory
/// the log file with the gadgets' records. Where these directories lie
/// is the platform's choice in `AppDirs`. How confinement works beyond
/// them on other platforms is open (todo
/// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
#[derive(Debug, Clone)]
struct WritableAreas {
    own: Vec<OwnDir>,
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
    /// A program argument: the own directories, except the gadget's own
    /// package, whose scripts a granted interpreter may run. The review
    /// shows such an argument as written.
    Argument,
}

impl WritableAreas {
    /// Torchsnap's `own_dirs` and the package `resolver` names as
    /// `${gadget-archive}`, when it names one.
    fn for_gadget(own_dirs: &[OwnDir], resolver: &impl PathResolver) -> Self {
        let package = resolver
            .resolve("gadget-archive")
            .filter(|package| !package.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf);
        Self {
            own: own_dirs.to_vec(),
            package,
        }
    }

    /// Whether `path` lies in an area of `scope`.
    fn holds(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let in_own = || any_inside(self.own.iter().map(|own| lies_within(path, own.path())));
        let in_package = || match &self.package {
            Some(package) => lies_within(path, package),
            None => Containment::Outside,
        };
        match scope {
            Scope::Configuration => any_inside([in_own(), in_package()]),
            Scope::Argument => match in_own() {
                Containment::Inside if in_package() == Containment::Inside => Containment::Outside,
                other => other,
            },
        }
    }

    /// Whether `path` lies in an area of `scope` or contains one.
    fn touches(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let contains_own = any_inside(self.own.iter().map(|own| lies_within(own.path(), path)));
        let contains_package = match (&self.package, scope) {
            (Some(package), Scope::Configuration) => lies_within(package, path),
            _ => Containment::Outside,
        };
        any_inside([self.holds(path, scope), contains_own, contains_package])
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
    /// package when it is that one, else the first own directory it lies
    /// in or contains. Called once `path` was found to touch an area, so
    /// one of them matches. Should none, the words name the own folders as
    /// a whole.
    fn describe_area_near(&self, path: &std::path::Path, scope: Scope) -> String {
        let near = |area: &std::path::Path| {
            lies_within(path, area) == Containment::Inside
                || lies_within(area, path) == Containment::Inside
        };
        if let Some(package) = &self.package
            && scope == Scope::Configuration
            && near(package)
        {
            return format!("the gadget's package \"{}\"", package.display());
        }
        match self.own.iter().find(|own| near(own.path())) {
            Some(own) => {
                let folder = match own {
                    OwnDir::Data(_) => "data folder",
                    OwnDir::Cache(_) => "cache folder",
                    OwnDir::Logs(_) => "log folder",
                };
                format!("Torchsnap's {folder} \"{}\"", own.path().display())
            }
            None => "one of Torchsnap's own folders".to_owned(),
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
    use crate::gadget_source::path_safety::{self, PathError};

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
const STALE_SPAWN_DIR_TTL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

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
            torchsnap_base::best_effort::remove_dir_all(&path);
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
            torchsnap_base::record!(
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
                torchsnap_base::best_effort::discard(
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
    let canonical = crate::gadget_source::path_safety::canonical_under_root(requested, root)
        .map_err(|e| {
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
        // pipes can keep them open.
        let drained = drain_pipes(&mut stdout_task, &mut stderr_task).await;
        Ok((status, drained))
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
            torchsnap_base::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the spawn error is the one reported; the kill is cleanup",
            );
            Err(e)
        }
        Some(Err(_elapsed)) => {
            abort_pipes(&stdin_task);
            torchsnap_base::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the timeout is the one reported; the kill is cleanup",
            );
            Err(CommandCapError::TimedOut)
        }
        None => {
            abort_pipes(&stdin_task);
            torchsnap_base::best_effort::discard(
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

/// What the readers get on top of the grace to be polled. A machine that
/// stalls the whole runtime for the grace, or a worker that serves the
/// timer before the reader that is already at the end of its pipe, ends
/// the grace with output still unread in a pipe nobody holds.
const READER_CATCH_UP: tokio::time::Duration = tokio::time::Duration::from_millis(100);

/// Waits for both readers to reach the end of their pipes after the child
/// has exited, and gives `None` when a process the child started holds a
/// pipe open past the grace and the catch-up.
async fn drain_pipes(
    stdout_task: &mut tokio::task::JoinHandle<std::io::Result<()>>,
    stderr_task: &mut tokio::task::JoinHandle<std::io::Result<()>>,
) -> Option<(ReaderEnd, ReaderEnd)> {
    let mut drain = std::pin::pin!(async {
        let stdout = stdout_task.await;
        let stderr = stderr_task.await;
        (stdout, stderr)
    });
    if let Ok(drained) = tokio::time::timeout(PIPE_DRAIN_GRACE, &mut drain).await {
        return Some(drained);
    }
    tokio::time::timeout(READER_CATCH_UP, drain).await.ok()
}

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
    torchsnap_base::best_effort::discard(child.start_kill(), "the child may be gone already");

    torchsnap_base::best_effort::discard(
        tokio::time::timeout(KILL_GRACE, child.wait()).await,
        "a child that outlasts the grace is killed next",
    );

    signal_group(group, GroupSignal::Kill);
    torchsnap_base::best_effort::discard(child.start_kill(), "the child may be gone already");
    torchsnap_base::best_effort::discard(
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
#[path = "command_tests.rs"]
mod tests;
