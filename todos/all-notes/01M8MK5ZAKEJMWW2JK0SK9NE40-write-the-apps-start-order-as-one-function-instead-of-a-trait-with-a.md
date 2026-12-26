---
title: "Write the app's start order as one function instead of a trait with a recording fake"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Write the app's start order as one function instead of a trait with a recording fake

The start of the GPUI app is a trait, `StartSteps`, with 21 methods, a function `run` that calls them in order, the real implementation `AppStart`, and a test fake that records the method names. The test asserts that `run` calls the methods in the order `run` lists them. Because the steps are separate methods, what one step produces for a later one travels through eight `Option` fields of `AppStart`, each unwrapped with an `if let Some` that cannot fail. One plain function with local variables states the order once, lets the compiler check the hand-overs, and needs no fake.

## Finding

`crates/torchsnap-app/src/start.rs`:

- `trait StartSteps` (lines 42 to 69) and `run` (72 to 96).
- `AppStart` (100 to 117): `failure`, `launcher`, `settings`, `gadgets`, `console`, `shortcuts`, `welcome`, `install`, `maintenance`, all `Option`, filled in `core` (164 to 188) and taken in `models`, `windows` and `feature_models` (212 to 255) behind `if let Some(..)`, with the comment "The core step stored both ports, or the start ended there".
- Thirteen of the 21 methods are one-line forwards (`fn keymap(&mut self, cx) { keymap::init(cx); }`).

`crates/torchsnap-app/src/start_tests.rs`:

- `Recording` implements all 21 methods by pushing a string (lines 10 to 79).
- `the_steps_run_in_the_order_of_the_architecture` (83 to 113) compares the recorded names with a list that repeats the body of `run`. `nothing_after_core_runs_when_core_fails` (117 to 138) checks the early return.
- `rg StartSteps crates` finds no other implementer and no other caller of `run` than `main.rs`.

## Why it is worth less than it costs

The test cannot fail unless someone edits `run` and forgets to edit the list in the test beside it; it proves nothing about the real steps, which it replaces with the fake. What would be worth knowing, that the models exist before a window is registered or that the keymap comes after the windows, is exactly what local variables give for free: `windows::launcher::init(core.launcher, models.., cx)` does not compile before `models` exists.

The trait costs the 21 signatures three times (trait, real, fake), the `Option` fields with their impossible `None` branches, and a `start_failed` step whose input (`failure`) is state on the struct instead of the error it reports.

## Proposal

`pub fn run(cx: &mut App) -> Result<(), StartFailure>`: the steps as statements in order, `let core = adapters::core::start(..)?;`, the ports moved out of `core` into the calls that need them. `main.rs` reports the failure (`spawn_failed_start_report`, which stays as it is with its own tests). `StartSteps`, `AppStart`'s fields, `Recording` and the two order tests go. The order is documented where it is written; the step numbers in comments go, since `start.rs` numbers no steps and no document in the repository does. Comments elsewhere that say 'start step 14' name the function instead (`rg -n 'start step' crates`).

What it loses: the order is no longer pinned by a test. A reordering that compiles and breaks at run time (the tray before the keymap, say) would be caught by the app tests that start the whole app (`crates/torchsnap-app/tests/`), not by a unit test. I think that is the right place for it.

## Effort and risk

Small. Check the tests that call single steps of `AppStart` by name, if any (`rg 'AppStart' crates`), and `docs/` passages that name `StartSteps`.

## The same cause elsewhere: globals as hand-overs between steps

Because a step is a method with only `cx` to carry data, several steps pass their results on through GPUI globals that exist for the start alone:

- `adapters/core.rs`: `OpenedStore(Option<anyhow::Result<(AppDirs, Arc<dyn SettingsStore>)>>)` set by the open-store step (line 170) and taken by the core step (269 to 270); `EarlyRuntime(Option<tokio::runtime::Runtime>)` (241 to 258, taken at 278); `StartedStore` (215 to 232, 291); `SettingsRecovery` (196 to 202), read once by `models::init`.
- `adapters/console.rs`: `EarlyConsole { collector, notifier }` (201 to 243) and `ConsoleHandle` (249), read back by the core step (`core.rs:285, 407`).
- `install.rs`: `ReopenSettings(bool)` (32 to 45), read by a later step (125 to 131).
- `models::init` calls `crate::adapters::core::recovered_settings(cx)`, so a model module names an adapter only because of the `SettingsRecovery` global. With one start function the path is an argument.

Each is an `Option` in a global with `try_global` and a fallback for "the earlier step did not run", a state only a test that calls steps out of order can reach. With the start as one function these are local variables.

The long-lived models show the same split in a smaller form: three live in `AppState::models` (`app_state.rs:29-33`), four in a newtype global each with its own `model(cx)` (`install.rs:26`, `shortcuts.rs:15`, `update/mod.rs:36`, `models/maintenance.rs:157`), and the launcher keeps a second set of handles to settings, gadgets and the session in `session::LauncherWindow` (`windows/launcher/session.rs:44-54`). One struct of models, built by the start function and set as one global, would be the single place a window looks.

## To assess

- Does a test or tool start the app with only some of the steps (a reason to keep them separately callable)? Then keep free functions per step, still without the trait.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small; the hand-over globals are the medium part and can follow.
- Holds (nine `Option` fields with `failure`, not eight). No doc names `StartSteps`.
