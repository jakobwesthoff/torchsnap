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
// `argv_matcher` and passes them here. At runtime, `start()`
// matches the requested `(binary, argv)` against the compiled
// rules, where no match means `Denied`, and returns the future
// that runs the child and drains its output.
// =========================================================

use std::path::PathBuf;

use super::command_profile::CommandProfile;
use crate::gadget_source::argv_matcher::{self, CompiledCommandRule};
use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::console::{Collector, Level, Log};
use torchsnap_base::error::{Cause, Chain};
use torchsnap_base::paths::PathResolver;
use torchsnap_gadget_manifest::CommandPermissionDef;
use torchsnap_gadget_manifest::permissions::is_opener_name;

mod child;
mod spawn_dirs;
mod writable_areas;

use child::{ChildCall, run_child_with_caps};
use spawn_dirs::{STALE_SPAWN_DIR_TTL, SpawnDirs, sweep_stale_spawn_dirs};
use writable_areas::{
    Scope, WritableAreas, check_guest_cwd, check_rule_locations, prepare_rule_root,
};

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
    /// The system's values: where each spawn's private directories are
    /// created (see [`SpawnDirs`]), the child's `PATH` and the inherited
    /// environment keys.
    profile: CommandProfile,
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
        profile: CommandProfile,
    ) -> anyhow::Result<Self> {
        let writable = WritableAreas::for_gadget(own_dirs, resolver);
        let mut load_notes = Vec::new();
        let rules = compile_checked_rules(rules_raw, resolver, &writable, &mut load_notes)?;
        sweep_stale_spawn_dirs(&profile.spawn_base, STALE_SPAWN_DIR_TTL);
        Ok(Self {
            rules,
            writable,
            profile,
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
            profile: CommandProfile::macos(std::env::temp_dir()),
            console: Collector::new(false).log(),
            load_notes: Vec::new(),
        }
    }

    /// Create spawn directories below `base` instead of the profile's
    /// spawn base, so a test can see what a run leaves behind.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_spawn_base(mut self, base: PathBuf) -> Self {
        self.profile.spawn_base = base;
        self
    }

    /// Give the child `search_path` as its `PATH`, so a test can put a
    /// program of its own on it, such as a fake of the program a gadget's
    /// rule names. Only the Unix tests make such programs.
    #[cfg(all(unix, any(test, feature = "test-support")))]
    #[must_use]
    pub fn with_search_path(mut self, search_path: &str) -> Self {
        self.profile.search_path = search_path.to_owned();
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
        let program = resolve_program(binary, &self.profile.search_path);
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

        // The program receives each `path-under` argument as its canonical
        // path, so it reads the path that was checked and a link such as
        // `/proc/self/cwd` cannot point somewhere else in the child. The
        // message names an argument by its position: its value is what the
        // gadget chose, and the message reaches the log file.
        let mut args = options.args;
        for (index, root) in argv_matcher::path_under_arguments(rule, &args) {
            let position = index + 1;
            let canonical = crate::gadget_source::path_safety::canonical_under_root(
                std::path::Path::new(&args[index]),
                root,
            )
            .ok()
            .and_then(|path| path.into_os_string().into_string().ok())
            .ok_or_else(|| {
                CommandCapError::denied(format!("argument {position} cannot be resolved to a path"))
            })?;
            self.writable
                .deny_touching(std::path::Path::new(&canonical), Scope::Argument)
                .map_err(|reason| {
                    CommandCapError::denied(format!("argument {position} {reason}"))
                })?;
            args[index] = canonical;
        }
        check_stdin(options.stdin.as_deref(), &rule.bounds)?;
        let env_overrides = check_env_overrides(rule, &options.env, &self.writable)?;
        let guest_cwd = check_guest_cwd(rule, options.cwd.as_deref(), &self.writable)?;
        let rule_default_cwd = match (&guest_cwd, &rule.cwd) {
            (None, Some(root)) => Some(prepare_rule_root(root, &self.writable)?),
            _ => None,
        };

        let spawn_dirs = SpawnDirs::create(&self.profile.spawn_base)
            .map_err(|e| {
                CommandCapError::spawn_failed_by(
                    format!(
                        "create the spawn directory in \"{}\"",
                        self.profile.spawn_base.display()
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
            &self.profile,
            &spawn_dirs,
            &env_overrides,
        );

        Ok(PreparedRun {
            call: ChildCall {
                binary: binary.to_owned(),
                program,
                args,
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
// Environment
//
// The child inherits only the keys of the profile: locale and time
// zone settings, and on Linux the variables of the desktop session.
// Its `PATH` is fixed, so a bare `binary` name and the program's own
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

/// The child's environment: the keys the profile inherits, its search
/// path as `PATH`, the spawn's `HOME` and `TMPDIR`, then `overrides`, each
/// replacing a key of the same name.
fn build_command_env(
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    profile: &CommandProfile,
    spawn_dirs: &SpawnDirs,
    overrides: &[(std::ffi::OsString, std::ffi::OsString)],
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    use std::ffi::OsString;

    let mut env: Vec<(OsString, OsString)> = inherited
        .into_iter()
        .filter(|(key, _)| profile.inherits(key))
        .collect();
    env.push(("PATH".into(), profile.search_path.clone().into()));
    env.push(("HOME".into(), spawn_dirs.home().into()));
    env.push(("TMPDIR".into(), spawn_dirs.tmp().into()));

    for (key, value) in overrides {
        let key = key.clone();
        env.retain(|(existing, _)| existing != &key);
        env.push((key, value.clone()));
    }

    env
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
