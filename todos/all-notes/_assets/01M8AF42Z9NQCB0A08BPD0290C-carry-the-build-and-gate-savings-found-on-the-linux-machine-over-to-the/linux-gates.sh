#!/usr/bin/env bash
# The gate steps of `just fullcycle` that run on Linux, each measured on
# its own by measure-run.sh, so every step gets its own time and write
# figures next to the Mac's.
#
# Usage: linux-gates.sh [--full] <label> <dir> [step...]
#
# Steps (default: all, in this order):
#   fmt    `just fmt-check-workspace`
#   lint   the recipes of `just lint-workspace`; the release pass only
#          when a changed file names `debug_assertions`, or with --full
#   test   `just test-workspace` (nextest, then the doctests)
#   tools  the tool tests: every changed `tools/tests/test_*.py`, or all
#          of them when another file under `tools/` or `just/` changed,
#          or with --full
#   vault  `ntropy reconcile -n --strict` on the todo vault
#
# fmt, lint, test and tools are also left out when they passed before
# on the same inputs (see `gated` below).
#
# "Changed" is the working tree against its merge base with
# gpui-rewrite (GATE_BASE overrides the branch). --full runs every step
# whole; Jakob decided (2026-11-25) that a round runs it once.
#
# Left out because they need macOS: `just bundle-smoke` (the app
# bundle), `just test-visual` (Metal references). `just check` and the
# gadget lints are left out until wasm-tools is installed here.
#
# Every step runs even after one fails, so one run shows every failure.
# The exit code is the number of failed steps.
set -uo pipefail

full=false
if [[ "${1:-}" == "--full" ]]; then
  full=true
  shift
fi
if [[ $# -lt 2 ]]; then
  echo "usage: $0 [--full] <label> <dir> [step...]" >&2
  exit 2
fi

label="$1"
dir="$2"
shift 2
steps=("$@")
if [[ ${#steps[@]} -eq 0 ]]; then
  steps=(fmt lint test tools vault)
fi

meter=/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/tools/measure-run.sh
base=$(git -C "$dir" merge-base HEAD "${GATE_BASE:-gpui-rewrite}")
mapfile -t changed < <(git -C "$dir" diff --name-only "$base"; git -C "$dir" ls-files --others --exclude-standard)

# The release pass catches code that only one of the two profiles
# compiles. A file that names `debug_assertions` now, or did before the
# change, may hold such code.
release_needed() {
  local file
  for file in "${changed[@]}"; do
    [[ "$file" == *.rs ]] || continue
    if grep -q debug_assertions "$dir/$file" 2>/dev/null; then
      return 0
    fi
  done
  grep -q debug_assertions < <(git -C "$dir" diff "$base" -- '*.rs')
}

# Prints the tool test modules to run, one per line, or "all".
tool_tests() {
  local file tests=()
  for file in "${changed[@]}"; do
    case "$file" in
      tools/tests/test_*.py) tests+=("tools.tests.$(basename "$file" .py)") ;;
      tools/* | just/* | Justfile)
        echo all
        return
        ;;
    esac
  done
  printf '%s\n' "${tests[@]}"
}

failed=()
run() {
  local name="$1"
  shift
  echo
  echo "=== $name (${*})"
  if bash "$meter" "$label-$name" "$dir" "$@"; then
    return 0
  fi
  failed+=("$name")
  return 1
}

# A step that passed is not run again while its inputs stay the same: a
# fix in a tool test does not rerun the Rust tests. The fingerprint is the
# content of every tracked or new file below the step's inputs, so it
# survives a commit of the same content. --full runs every step anyway.
state=/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/state/gates
rust_inputs=(crates gadgets assets Cargo.toml Cargo.lock .cargo rust-toolchain.toml .kache.toml just Justfile)
tool_inputs=(tools just Justfile)

fingerprint() {
  (
    cd "$dir" || exit 1
    git ls-files --cached --others --exclude-standard -- "$@" |
      while IFS= read -r file; do
        [[ -f "$file" ]] && printf '%s %s\n' "$(git hash-object -- "$file")" "$file"
      done | sha256sum | cut -d' ' -f1
  )
}

# Runs `step` with `command...` unless it passed on the same inputs. The
# inputs come first, then `--`, then the command.
gated() {
  local step="$1"
  shift
  local inputs=()
  while [[ "$1" != -- ]]; do
    inputs+=("$1")
    shift
  done
  shift
  local print
  print=$(fingerprint "${inputs[@]}")
  if ! $full && [[ -f "$state/$step" && "$(cat "$state/$step")" == "$print" ]]; then
    echo
    echo "=== $step: left out, passed before on the same inputs"
    return 0
  fi
  if run "$step" "$@"; then
    mkdir -p "$state"
    echo "$print" >"$state/$step"
  fi
}

for step in "${steps[@]}"; do
  case "$step" in
    fmt) gated fmt "${rust_inputs[@]}" -- just fmt-check-workspace ;;
    lint)
      recipes=(lint-workspace-clippy)
      if $full || release_needed; then
        recipes+=(lint-workspace-release)
      else
        echo
        echo "=== lint: release pass left out, no changed file names debug_assertions"
      fi
      recipes+=(lint-workspace-colours lint-workspace-test-features lint-workspace-docs)
      gated lint "${rust_inputs[@]}" -- just "${recipes[@]}"
      ;;
    # Since ADR 0139 `just test-workspace` itself runs every test with
    # `--no-fail-fast` (nextest, then the doctests), so the gate runs it
    # as it is.
    test)
      gated test "${rust_inputs[@]}" -- just test-workspace
      ;;
    tools)
      mapfile -t modules < <(if $full; then echo all; else tool_tests; fi)
      if [[ ${#modules[@]} -eq 0 || -z "${modules[0]}" ]]; then
        echo
        echo "=== tools: left out, no tool or recipe file changed"
      elif [[ "${modules[0]}" == all ]]; then
        gated tools "${tool_inputs[@]}" -- just test-tools
      else
        gated tools "${tool_inputs[@]}" -- env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest "${modules[@]}"
      fi
      ;;
    # The todo vault is checked whole; it takes a second.
    vault) run vault ntropy --vault "$dir/todos" reconcile -n --strict ;;
    *)
      echo "unknown step: $step" >&2
      exit 2
      ;;
  esac
done

echo
if [[ ${#failed[@]} -eq 0 ]]; then
  echo "=== all steps passed: ${steps[*]}"
else
  echo "=== failed: ${failed[*]}"
fi
exit "${#failed[@]}"
