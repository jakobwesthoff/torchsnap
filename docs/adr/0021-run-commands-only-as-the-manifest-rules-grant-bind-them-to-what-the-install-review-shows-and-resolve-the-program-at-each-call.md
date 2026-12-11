# 21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call

Date: 2026-04-27

## Status

Accepted

Amends [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md)

Amends [19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing](0019-bound-a-gadget-by-its-component-imports-and-manifest-permissions-guard-its-paths-and-defer-signing.md)

Amended by [16. Give the gadget API its shape, schedule gadget work from the manifest and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-schedule-gadget-work-from-the-manifest-and-name-the-manifest-ids-and-permissions.md)

Amended by [82. Keep command rules out of all of Torchsnap's own directories](0082-keep-command-rules-out-of-all-of-torchsnap-s-own-directories.md)

Amended by [87. Run gadget programs on Linux with a per-system command profile](0087-run-gadget-programs-on-linux-with-a-per-system-command-profile.md)

## Context

A meaningful class of gadgets wraps a command line program: git, a package
manager, a system utility. A gadget cannot spawn a process through WASI, and
the WIT imports are its sandbox (ADR 19), so running a program needs an import
of its own that keeps the manifest and the install review as the boundary.
Other launchers solve this by giving an extension unrestricted process access
and relying on review and a central store. Torchsnap installs archives from
arbitrary sources without a central store, so the shape of what a gadget may
run has to be declared and shown to the user.

A program reads configuration from its working directory and the directories
above it, and from `HOME`. A gadget that chooses the working directory, or
that wrote files there earlier, makes the program run code that the rule does
not show. A denylist of environment variable names lets through credentials
it does not list, such as `PGPASSWORD` or `DATABASE_URL`, and a gadget that
could set any variable could set `LD_PRELOAD`, `DYLD_INSERT_LIBRARIES` or
`NODE_OPTIONS`, which make a program load code the rule does not show.

A command rule names its binary as a bare name or an absolute path
(see "Rules" below). A call is matched against the rule by the exact string. For a
bare name the host searches the child's `PATH`, which the fixed environment below sets to
`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`. A
gadget cannot set `PATH`, and the host's own `PATH` is not passed on.

The search runs for every call. On a Mac with Homebrew, the Homebrew
prefix is writable by the user who installed it (on Apple silicon
`/opt/homebrew/bin`). A process running as that user can place a
program there under a granted name that the system directories do not
provide, such as `rg` or `jq`, and every later call of a gadget with
that grant runs it.

Resolving the name to an absolute path once, when the gadget loads,
would fix the path for the gadget's lifetime. It would not stop a
program placed there before the gadget loads, and a process that can
write into the Homebrew prefix already runs code as the user.

A `[[permissions.command]]` rule could name an opener such as
`open`, `xdg-open` or `start`. An opener hands its argument to the
application registered for it, so a rule that grants one lets the gadget
open any file or URL with any application, past `[permissions.opener]`.
Either kind of program name can be a symbolic link, so the name in the
rule does not say which file runs. The command capability checks a call
when the gadget starts it and spawns the child later, when the request
runs.

Measured on macOS 27.0.1 (2026-11-20): a hard link of `/usr/bin/open`
into a user directory fails with "Operation not permitted". A
byte-for-byte copy of it is killed when it starts, with the termination
reason "Launch Constraint Violation". A copy re-signed ad hoc
(`codesign -f -s -`) runs as `open`.

## Decision

### The `command` interface

The WIT interface `command` has `start(binary, options)` and `take(request)`.
The host runs the program off the guest's store and the gadget reads the
outcome when the `completed` event names the request (ADR 44). `options` holds
`args`, `cwd`, `env`, `stdin`, `timeout-ms` and `max-output-bytes`. A result
has the exit code or the `signal`, `stdout`, `stderr` and `output-incomplete`.
`command-error` is `spawn-failed`, `timed-out`, `output-too-large` with the
bytes read so far, and `other`. No shell runs: the arguments go directly to
the program. No process handle, no streaming and no PTY exist. A gadget that
imports `command` without a `[[permissions.command]]` rule is refused at load.

### Rules with constraints per argument

A gadget declares repeated `[[permissions.command]]` rules in its manifest.
Each names a `binary` and a sequence of `argv` constraints:

```toml
[[permissions.command]]
binary = "git"
argv = [
    { kind = "literal", literal = "rev-parse" },
    { kind = "literal", literal = "HEAD" },
]
```

The constraint kinds are `literal` (an exact match), `enum` (one of N exact
strings), `glob`, `regex` (anchored, compiled at parse time), `path-under` (a
canonicalized path under a declared root, with no symlink escape, which may
name a file that does not exist yet), `any-string` (an explicit
acknowledgement of free-form input) and `rest` (a constraint for every
remaining position). The variables `${gadget-data}`, `${gadget-archive}`,
`${home}`, `${xdg-config}` and `${xdg-data}` resolve once when the gadget is
enabled. At call time the host matches the observed `(binary, argv)` against
the rules with the pure matcher in `argv_matcher.rs` and answers a mismatch
with `denied`. With no rule there is no execution. If two rules accept the
same `(binary, argv)`, the manifest fails to load and names both rules, so no
decision depends on the order of the rules.

Argument constraints restrict the shape of a call, not its consequences. A
program such as `git` reads `~/.gitconfig` and `/etc/gitconfig`, which can name
a pager or an editor, and an interpreter that loads a script is constrained
only by the script's path. The constraints defend against unintended misuse of
a legitimate program and against a gadget that lets a remote response choose
its arguments. The next sections bound what a program can read as
configuration and what it inherits.

### Termination and output

Each spawn puts the child in its own process group. On timeout, and when the
gadget is disabled, the host signals the group: SIGTERM, a grace period of
250 ms, then SIGKILL, so grandchildren go too. `stdout` and `stderr` are piped
into buffers with a byte cap, never inherited from the host. When the cap is
exceeded the host kills the child and returns the partial bytes with
`output-too-large`.

### Permissions are binding

What the install review shows bounds what a gadget can do. A grant read
as "may run `git log`" must not mean more. The argument constraints are a
boundary and no defense against a trusted author alone.

### Binary

A rule's `binary` is an absolute path or a bare program name. A relative
path such as `bin/tool` is rejected at parse time, since it would be
looked up in the working directory, which the guest may choose.

### Working directory

A rule's `cwd` is the root of the working directories a call may use.
Its variables resolve like those of `path-under` roots. The manifest
parser requires it to be non-empty, to start with `/` or a variable,
and to contain no `..` segment.

| Rule `cwd` | Call passes a `cwd` | Result |
|---|---|---|
| present | yes | The path must be absolute, contain no `..` component, and canonicalize under the root; otherwise the call is denied. A path inside the root that is missing or not a directory fails to spawn. |
| present | no | The root, created when it does not exist. |
| absent | yes | Denied. |
| absent | no | An empty directory created for this one call. |

The program starts in the canonical path, so it runs where the check
looked. A path with `..` is refused because a lexical check reads
`root/link/..` as `root`, while the kernel resolves it against the
link's target.

The directory for a call without a working directory is created per
call, mode 0700, below the host's temporary directory, and removed when
the call returns, after the directories inside it are made writable for
the owner. It replaces `exec-cwd/`.

### Environment

The program inherits nothing but `LANG`, `LANGUAGE`, `LC_*`, `TZ` and
`__CF_USER_TEXT_ENCODING`. Its `PATH` is fixed to
`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`, which
replaces the host's own `PATH`, which a gadget does not see; the Homebrew directories are in
it because command grants exist mostly for Homebrew-installed tools,
whose own subprocess lookups need them. `HOME` and `TMPDIR` point at two
further empty directories of the call, next to its working directory.

A rule declares the variables a call may set, each with a value
constraint from the argv vocabulary except `rest`:

    [permissions.command.env]
    GIT_AUTHOR_NAME = { kind = "regex", pattern = "[A-Za-z ]{1,64}" }

A call may not override the environment freely. A call that sets an
undeclared variable, a value with a NUL byte or a value outside its
constraint is denied. The manifest parser rejects an empty key, a key
with `=` or a NUL byte, and, whatever the case, keys starting with
`LD_`, `DYLD_`, `GIT_CONFIG_KEY_`, `GIT_CONFIG_VALUE_` or `NPM_CONFIG_`
and the keys `PATH`, `HOME`, `TMPDIR`, `NODE_OPTIONS`, `NODE_PATH`,
`PYTHONPATH`, `PYTHONSTARTUP`, `PYTHONHOME`, `PERL5LIB`, `PERL5OPT`,
`RUBYOPT`, `RUBYLIB`, `JAVA_TOOL_OPTIONS`, `BASH_ENV`, `ENV`, `IFS`,
`ZDOTDIR`, `PROMPT_COMMAND`, `SHELL`, `PAGER`, `LESSOPEN`, `EDITOR`,
`VISUAL`, `BROWSER`, `SSH_ASKPASS`, `GIT_SSH`, `GIT_SSH_COMMAND`,
`GIT_EXTERNAL_DIFF`, `GIT_PAGER`, `GIT_EDITOR`, `GIT_SEQUENCE_EDITOR`,
`GIT_ASKPASS`, `GIT_PROXY_COMMAND`, `GIT_EXEC_PATH`, `GIT_CONFIG_COUNT`
and `GIT_CONFIG_PARAMETERS`. This list is defense in depth on top of
declared, reviewed keys; its incompleteness does not carry the
guarantee.

Declared values must not point into areas the gadget may write. A
`literal` or `enum` value names a path only absolutely: a relative path
in it, alone, in a list or after `--option=`, is rejected at parse time,
and a URL of a scheme other than `file` names no path. A `path-under`
value must be absolute, contain no `..` and lie under its root, and the
program receives its canonical path. A value checked only by `regex`,
`glob` or `any-string` must not contain a path separator.

### Nothing the gadget can write is configuration

Config-reading programs are not singled out by a list of binaries,
since such a list is always incomplete. Instead, nothing the gadget can
write may be visible to a spawned program as configuration. The areas
the gadget can write are the app's data directory, which holds every
gadget's `gadget-home/<id>/`, the installed packages in `gadgets/` and
the stores that keep values gadgets set, and, for working directories
and environment values, the gadget's own package (`${gadget-archive}`).
Arguments may name files in the own package, such as a script a granted
interpreter runs; the review shows such an argument as written.

- The manifest parser rejects a rule `cwd`, a `path-under` root and a
  `literal` or `enum` value that uses `${gadget-data}`, and for working
  directories and environment values also `${gadget-archive}`. Roots
  and paths inside fixed values may not contain `..`.
- When the install review is built and when the gadget loads, the
  resolved roots and the absolute paths inside fixed values are checked
  against those areas, through symlinks and ignoring case; a rule with
  one inside is refused in the review and does not load. A path that
  cannot be resolved at load, such as one through a dangling symlink, is
  checked when a call uses it.
- At run time the working directory a call runs in and every path a
  call passes for a `path-under` argument or environment value may
  neither lie in those areas nor contain them, since programs look for
  configuration below the directories they are given. A path that
  cannot be checked is denied. Argument paths with `..` do not match.

### Install review

The review shows each command rule's `cwd` and declared variables as
written, so a rule whose `cwd` or variables change is a new grant. It
describes every command grant the same way and names no programs: the
"Runs programs" group says "Each program runs outside the gadget's
sandbox, with your rights.", a rule with an `any-string` argument,
alone or as the `rest` constraint, is marked "Any arguments", and a
variable with an `any-string` value is marked "Any value" on its own line. The gadget
cards in the settings show the same. Per-rule timeout, output and stdin limits
stay out of the review while the host does not enforce them.

### Openers and the program's resolution

A manifest whose command rule names an opener (`open`, `xdg-open` or
`start`, compared without case, bare or as the last component of a path)
is refused.

When a gadget starts a command, the host resolves the rule's program to a
file, following every link: the rule's name itself when it is a path,
otherwise the first executable file of that name in a directory of the
fixed `PATH`, in the order `execvp` tries them. The host refuses the call
when that file's name is an opener's. The child runs that resolved file;
on Unix it gets the name the rule gives as its argv[0]. A program that
does not resolve fails the call when the request runs, even if a program
of that name has appeared in between: a bare name the fixed `PATH` does
not hold fails as a spawn that found no program, and a path fails with
the error the system gave when it was resolved.

The lookup of a bare name runs at every call. The host does not resolve
it at load, and it does not limit the lookup to directories the user
cannot write. This is a known limit of the command API: a grant of a bare
name trusts whatever program carries that name in the fixed `PATH` at the
moment of the call. A gadget author who needs one specific program names
it by its absolute path.

The host does not look for openers by inode, content or code signature. A
copy of an opener re-signed ad hoc and a script that runs `/usr/bin/open`
pass the check under another name; the install review shows the program
the rule names.

### The install review shows a rule's limits

The host enforces `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes`
of a command rule (ADR 45, "Commands"): a call's
timeout is cut to `timeout-ms-max` and to 30 minutes, its output per
stream to `max-output-bytes` and to 64 MiB, and a stdin longer than
`max-stdin-bytes` is refused as `denied`. `cwd` is shown too.

The install review and the gadget cards of the Gadgets page show these
limits. A rule's limits are the values the host enforces: a bound above
the host's maximum reads as the maximum. They go into one line under the
program, after the folder and variable lines, for example "limited to 1
minute, 1 MiB of output per stream and 4 KiB of input". The line names
only a limit tighter than the host's own, so a rule without bounds of its
own gets no line. Stdin has no host maximum, so a `max-stdin-bytes`
always shows. The gadget cards draw every line of a program as the review
does (folder, variables, limits).

In a replace review, a program that the installed version already had
counts like this:

- a raised limit is a new grant: the program is listed as added, and the
  installed rule is not listed as removed;
- a lowered or an equal limit changes nothing;
- one limit raised and another lowered is a new grant;
- a changed program, argument rule, folder or variable is listed as
  before, the new rule as added and the old as removed.

A rule with no `max-stdin-bytes` allows more than any rule that has one.
A replace that raises a limit does not name the old value.

## Consequences

- A call that passes a working directory under a rule without `cwd` is
  denied with `permission-denied`.
- A program run without a working directory starts in an empty
  directory; nothing from earlier calls is there.
- A bare `binary` name resolves only through the fixed `PATH`; a program
  installed elsewhere needs an absolute `binary`.
- A call that sets an environment variable its rule does not declare is
  denied with `permission-denied`. A dynamic value that is a path needs
  a `path-under` declaration, and a dynamic URL a `literal` or `enum`.
- Programs that find their configuration through `HOME`, such as git,
  do not find the user's files there. Programs that look up the home
  directory in the user database, such as ssh, or use the per-user
  temporary and cache directories macOS reports without the
  environment, still reach the user's real directories.
- `/`, `/Users`, the home directory, `~/Library` and
  `~/Library/Application Support` contain the app's data directory, so
  none of them can be a call's working directory, including as the
  default of a rule `cwd` such as `${home}`, or a `path-under` value.
- A `regex`, `glob` or `any-string` argument can still name a path in
  those areas, absolutely or relative with `..`; only the review's
  display of the pattern bounds that. A program whose arguments let it
  write files can still plant configuration in one call for the next.
  Programs still read configuration the user keeps in their own
  directories.
- Between the check of a working directory and the program's start,
  another writer could swap a component of the path for a symlink: a
  second gadget with a writing grant, or a process left over from an
  earlier call. Opening the directory and changing into it by file
  descriptor would close that gap and is not done.
- The per-call directories, the fixed `PATH` and the inherited
  `__CF_USER_TEXT_ENCODING` are the values of macOS. ADR 87 gives Linux
  its own.

- Homebrew tools work from both Homebrew prefixes without absolute
  paths in the manifest, so one manifest covers Intel and Apple silicon
  Macs.
- The install review shows the name the rule grants, not the program a
  later call will run.
- A same-user process that writes into a directory of the fixed `PATH`
  can change what a granted bare name runs. The command API does not
  defend against it.
- A link changed between the check and the spawn does not change the
  program that runs. The resolved file, or a directory on its path,
  replaced in that window still can, since macOS starts a program only by
  its path.
- A `#!` script started through a symbolic link gets its resolved path as
  `$0`, since the kernel hands the interpreter the path it executed.
- A bare name whose only matches on the fixed `PATH` lack an execute bit
  fails with "No such file or directory" instead of "Permission denied".
