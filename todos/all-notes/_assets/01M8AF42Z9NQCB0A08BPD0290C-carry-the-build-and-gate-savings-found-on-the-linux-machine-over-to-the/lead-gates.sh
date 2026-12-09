#!/usr/bin/env bash
# Runs the lead's merge gates for one agent branch in its worktree and
# writes every command with its exit status into the logbook.
#
# Usage: lead-gates.sh <worktree> <slug> [portable]
#   portable: also run `just check-portable` (for platform changes).
#
# The gates are `just fullcycle` taken apart into its steps, plus
# `just test-visual` and the todo vault check, each step run once. Two
# things differ from running the recipes as they are:
#
# - Every step runs even when an earlier one fails, so one run shows all
#   problems; the overall status is the worst of them. `just fullcycle`
#   stops at the first failure.
# - `check-workspace` (`cargo check --workspace --all-targets`, plain and
#   with the visual-tests features) is left out: `lint-workspace-clippy`
#   runs clippy with the same targets and features, and clippy compiles
#   everything `cargo check` does. Running both makes each rebuild the
#   workspace crates' metadata after the other.
#
# Until 2026-11-25 the gates ran their own steps and then all of
# `just fullcycle`, which repeated lint, the workspace tests, the gadget
# build and staging: 1,217 s and 19.9 GB of SSD writes for the align
# merge (plans/disk-writes.tsv). Each step's seconds and SSD writes now
# go into the log and, as a line labelled `<slug>-gate`, into
# plans/disk-writes.tsv.
#
# Which test gates run follows from the branch's diff against
# gpui-rewrite (gate-plan.py, Jakob 2026-11-25: a test that reads
# nothing the branch changed cannot give a new result). The plan and
# the reason for each decision go into the log. The cheap gates (fmt,
# lint, shellcheck, WIT and gadget checks, the gadget build and staging,
# the architecture test, the todo vault) always run. GATES_FULL=1 runs
# every gate regardless of the diff; the lead does that once per round
# on gpui-rewrite, to catch what a missing rule in gate-plan.py lets
# through.
set -uo pipefail

wt="$1"
slug="$2"
portable="${3:-}"
plans=/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/plans
log="$plans/lead-${slug}-merge-check.log"
disk_log="$plans/disk-writes.tsv"
export CARGO_BUILD_JOBS=4

cd "$wt" || exit 1
# A log of an earlier run is kept, never overwritten: it moves to the
# first free `.<n>` name.
if [ -e "$log" ]; then
  n=1
  while [ -e "$log.$n" ]; do n=$((n + 1)); done
  mv "$log" "$log.$n"
fi
{
  echo "# lead gates for ${slug} at $(git rev-parse --short HEAD), $(date +%Y-%m-%dT%H:%M%z)"
  echo "\$ git status --short"
  git status --short
} >"$log"

disk0() {
  python3 -I "$plans/tools/disk-written.py" disk0
}

swapped_out_bytes() {
  vm_stat | awk '/^Swapouts/ { gsub(/\./, "", $2); print $2 * 16384 }'
}

overall=0
run() {
  local start_bytes start_swap start_time stamp rc gb swap_gb seconds
  start_bytes=$(disk0)
  start_swap=$(swapped_out_bytes)
  start_time=$(date +%s)
  stamp=$(date "+%Y-%m-%dT%H:%M:%S%z")
  echo "\$ $*" >>"$log"
  "$@" >>"$log" 2>&1
  rc=$?
  seconds=$(($(date +%s) - start_time))
  gb=$(awk -v a="$start_bytes" -v b="$(disk0)" 'BEGIN { printf "%.2f", (b - a) / 1e9 }')
  swap_gb=$(awk -v a="$start_swap" -v b="$(swapped_out_bytes)" 'BEGIN { printf "%.2f", (b - a) / 1e9 }')
  echo "exit ${rc} (${seconds} s, ${gb} GB to the SSD, ${swap_gb} GB swapped out)" >>"$log"
  # The other build slots' holders are not known here; the outer
  # build-slot.sh line of the whole gate run records them.
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$stamp" "${slug}-gate" \
    "$(printf '%s ' "$@" | cut -c1-160)" "$seconds" "$gb" "$rc" "?" "?" "$swap_gb" >>"$disk_log"
  if [ "$rc" -ne 0 ]; then overall=1; fi
}


# =========================================================
# Gate plan
# =========================================================

if [ -n "${GATES_FULL:-}" ]; then
  ROOT_TESTS=all GADGET_TESTS=all TOOL_TESTS=1 VISUAL=1 BUNDLE=1
  echo "# gate plan: GATES_FULL=1, every gate" >>"$log"
else
  plan=$(python3 -I "$plans/tools/gate-plan.py" "$wt" gpui-rewrite) || {
    echo "# gate plan failed, every gate" >>"$log"
    plan='ROOT_TESTS=all GADGET_TESTS=all TOOL_TESTS=1 VISUAL=1 BUNDLE=1'
  }
  echo "# gate plan against gpui-rewrite:" >>"$log"
  printf '%s\n' "$plan" | sed 's/^/#   /' >>"$log"
  eval "$(printf '%s\n' "$plan" | grep -v '^#')"
fi

skip() {
  echo "\$ (skipped) $1: $2" >>"$log"
}

host=$(rustc -vV | sed -n 's|host: ||p')

run just fmt-check
run just build-gadgets
# The bundled-gadget tests of the plain workspace read the staged
# archives, which a rebase across a WIT change leaves stale.
run just stage-bundled-gadgets
run just lint-workspace
run just lint-gadgets
run just lint-shell
run just check-wit
run just check-gadgets

# Root tests: the selected packages, and the architecture test always
# (it reads every source file and costs seconds).
if [ "$ROOT_TESTS" = all ]; then
  run env TORCHSNAP_REQUIRE_GADGET_BUILDS=1 cargo test --workspace --locked --no-fail-fast
else
  packages=(-p torchsnap-architecture)
  for crate in $ROOT_TESTS; do
    [ "$crate" = torchsnap-architecture ] || packages+=(-p "$crate")
  done
  run env TORCHSNAP_REQUIRE_GADGET_BUILDS=1 cargo test --locked --no-fail-fast "${packages[@]}"
fi

# Gadget tests: `just test-gadgets` runs the whole gadgets workspace and
# gadget-ui once more with `send-tasks`; a selection does the same for
# the selected packages.
if [ "$GADGET_TESTS" = all ]; then
  run just test-gadgets
elif [ -n "$GADGET_TESTS" ]; then
  gadget_packages=()
  for crate in $GADGET_TESTS; do gadget_packages+=(-p "$crate"); done
  run env -C gadgets cargo test --target "$host" "${gadget_packages[@]}"
  case " $GADGET_TESTS " in
  *" torchsnap-gadget-ui "*) run env -C gadgets cargo test -p torchsnap-gadget-ui --features send-tasks --target "$host" ;;
  esac
else
  skip "gadget tests" "no gadgets package changed"
fi

# Tool tests: every file, or the test modules whose inputs changed
# (gate-plan.py rule 8), run the way `just test-tools` runs them.
if [ "$TOOL_TESTS" = all ]; then
  run just test-tools
elif [ -n "$TOOL_TESTS" ]; then
  read -r -a tool_modules <<<"$TOOL_TESTS"
  run env -C tools/tests PYTHONDONTWRITEBYTECODE=1 python3 -m unittest "${tool_modules[@]}"
else
  skip "just test-tools" "nothing the tool tests read changed"
fi
if [ -n "$VISUAL" ]; then run just test-visual; else skip "just test-visual" "neither torchsnap-ui nor torchsnap-app affected"; fi
run ntropy --vault "$wt/todos" reconcile -n --strict
if [ "$portable" = "portable" ]; then run just check-portable; fi
if [ -n "$BUNDLE" ]; then run just bundle-smoke; else skip "just bundle-smoke" "torchsnap-app not affected"; fi

echo "overall ${overall}" >>"$log"
exit "$overall"
