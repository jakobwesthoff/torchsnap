---
title: "Find why the launcher adapter test of a view input failed once with NoSuchView"
kind: bug
component: gadget-host
impact: low
origin: implementation
tags: [testing, gpui-rewrite, concurrency]
---
# Find why the launcher adapter test of a view input failed once with NoSuchView

The test `adapters::launcher::tests::an_input_reaches_the_view_and_its_answer_is_an_update` (`crates/torchsnap-app/src/adapters/launcher_tests.rs`, around line 1708) failed once on 2026-12-02 with `NoSuchView("items")`, during an agent's gate run in a worktree whose changes did not touch the launcher adapter or the gadget runtime (switch and progress track colours, the mascot overlay text, the drop zone). It passed in the rerun and in every gate run since, so it looks flaky. Not reproduced; the cause is unknown.

## To find out

- Whether the test can send its input before the view named `items` is registered in the gadget runtime (an ordering between opening the view and the first input), for example by running it in a loop (`cargo nextest run -p torchsnap-app an_input_reaches_the_view --retries 0` repeated a few hundred times, or with a stress tool) and under load.
- If it reproduces: whether the race is in the test's setup or in the adapter, which would then be a product bug a fast user could hit.

## Evidence

The panic of the failing run (logbook of the GPUI rewrite on mother, `logs/20261202T114848-gatesc.log`, 2026-12-02):

```
thread 'adapters::launcher::tests::an_input_reaches_the_view_and_its_answer_is_an_update' panicked at crates/torchsnap-app/src/adapters/launcher_tests.rs:1602:10:
the running gadget opens its view: NoSuchView("items")
```

So the `expect` at line 1602, where the test's running gadget opens its view, got `NoSuchView`: the view was not known to the runtime when the test opened it.

## Decisions

- 2026-12-02, Jakob: file it as a todo.
