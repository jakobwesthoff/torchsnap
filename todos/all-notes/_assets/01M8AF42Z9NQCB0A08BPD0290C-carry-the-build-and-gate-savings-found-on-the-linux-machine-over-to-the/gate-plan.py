#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
#
# Works out which of the lead's merge gates a branch needs, from the
# files it changed (Jakob, 2026-11-25: a test that reads nothing the
# branch changed cannot give a new result, so it does not run).
#
#   gate-plan.py <worktree> <base> [head]
#
# <head> defaults to HEAD; naming another commit replays the decision
# for an earlier merge.
#
# Prints shell assignments for lead-gates.sh, then one "# reason" line
# per decision, so the gate log shows why each gate ran or was skipped:
#
#   ROOT_TESTS=all | "<crate> <crate> ..." | ""
#   GADGET_TESTS=all | "<crate> ..." | ""
#   TOOL_TESTS=all | "<test module> ..." | ""
#   VISUAL=1 | ""
#   BUNDLE=1 | ""
#
# The rules, in the order they are applied to each changed file (the
# diff from the merge base of <base> and HEAD, renames split into the
# old and the new path):
#
# 1. A file no rule knows makes every gate run. An unknown input is
#    tested by everything, never by less.
# 2. Build and recipe files (root Cargo.toml and Cargo.lock, .cargo/,
#    rust-toolchain.toml, Justfile, just/) change how everything builds
#    or how the gates themselves run: every root and gadgets test,
#    visual and bundle. Tool tests follow rule 8 for them too.
# 3. assets/ and packaging/ feed the app bundle and the UI: every root
#    test, visual and bundle; tool tests by rule 8.
# 4. A file inside a root workspace package selects that package and,
#    through `cargo metadata`, every workspace package that depends on
#    it by any kind of dependency (normal, dev, build), transitively.
# 5. A file inside the gadgets workspace selects that gadgets package
#    and its dependents there. Any gadgets change also makes every root
#    test run: root crates read the gadget WIT and the gadget schema
#    files, and root tests load the built gadgets.
# 6. Files that only document (docs/, todos/, Markdown and the licence
#    files at the root) select nothing by themselves.
# 7. On top of 4 to 6, every package and the tool tests also read files
#    outside their own directory. Each string literal in their sources
#    that names a repository path (`"../../gadgets/gadget-sdk/wit"`,
#    `"assets/bang.json"`) is taken as an input of theirs; a changed
#    file under such a path selects them too. This over-approximates:
#    a literal that is never read still counts.
# 8. Tool tests are chosen per test file in tools/tests/. A test file's
#    inputs are itself, the tool it is named after (test_png_check.py:
#    tools/png-check), every tool it names (`tools/<name>` or a quoted
#    tool name), the path literals of those tools, the repository path
#    literals and root files (Cargo.toml, Cargo.lock, Justfile,
#    CHANGELOG.md) it names, and the .just file of every recipe whose
#    name it quotes. A change to the shared helpers (bundle_fixtures.py,
#    fixtures/) runs every tool test, as does rule 1. In one run the
#    whole suite took 274 s, 200 of them in tests of the release
#    recipes, which a change to other recipes or to crates never needs.
#
# The cheap gates (fmt, clippy, the architecture test, shellcheck, the
# todo vault) are not decided here; lead-gates.sh always runs them. A
# full gate run once per round on gpui-rewrite (GATES_FULL=1) catches
# what a missing rule lets through.

import json
import os
import re
import subprocess
import sys
from pathlib import Path

worktree = Path(sys.argv[1]).resolve()
base = sys.argv[2]
head = sys.argv[3] if len(sys.argv) > 3 else "HEAD"

GADGETS = "gadgets"
DOC_ONLY_DIRS = ("docs/", "todos/")
DOC_ONLY_ROOT_FILES = {"LICENSE", "THIRD-PARTY-NOTICES", "CLAUDE.md"}
BUILD_FILES = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "Justfile"}
BUILD_DIRS = (".cargo/", "just/")
BUNDLE_INPUT_DIRS = ("assets/", "packaging/")
UI_CRATES = {"torchsnap-ui", "torchsnap-app"}
REPO_TOP_DIRS = ("crates/", "gadgets/", "assets/", "packaging/", "docs/", "tools/", "just/", "examples/")


def git(*args):
    return subprocess.run(
        ["git", "-C", str(worktree), *args], capture_output=True, text=True, check=True
    ).stdout


def changed_files():
    merge_base = git("merge-base", base, head).strip()
    out = git("diff", "--name-only", "--no-renames", f"{merge_base}..{head}")
    return [line for line in out.splitlines() if line]


def workspace_packages(manifest_dir):
    """Packages of one workspace, each with its directory relative to
    the repository and the names of the workspace packages it uses."""
    meta = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--offline", "--no-deps"],
            cwd=manifest_dir, capture_output=True, text=True, check=True,
        ).stdout
    )
    names = {p["name"] for p in meta["packages"]}
    packages = {}
    for p in meta["packages"]:
        directory = Path(p["manifest_path"]).parent.relative_to(worktree).as_posix() + "/"
        uses = {d["name"] for d in p["dependencies"] if d["name"] in names}
        packages[p["name"]] = {"dir": directory, "uses": uses}
    return packages


def with_dependents(selected, packages):
    """The selected packages plus every package that reaches one of them
    through its dependencies."""
    result = set(selected)
    grew = True
    while grew:
        grew = False
        for name, p in packages.items():
            if name not in result and p["uses"] & result:
                result.add(name)
                grew = True
    return result


def owner(path, packages):
    """The package whose directory holds the path; the deepest wins, so a
    fixture crate inside a crate's tests counts for its own crate if it
    is a package, else for the crate around it."""
    best = None
    for name, p in packages.items():
        if path.startswith(p["dir"]) and (best is None or len(p["dir"]) > len(packages[best]["dir"])):
            best = name
    return best


LITERAL = re.compile(r'"((?:\.\./)+[^"\s./][^"\s]*|(?:' + "|".join(re.escape(d) for d in REPO_TOP_DIRS) + r')[^"\s]*)"')


def literal_inputs(directory, suffixes):
    """Repository paths named by string literals in the sources below a
    directory, resolved against the file's own directory and against the
    directory (a crate resolves `CARGO_MANIFEST_DIR`-relative paths, a
    macro like `include_str!` file-relative ones), plus root-relative
    literals as they are."""
    inputs = set()
    for root, dirs, files in os.walk(worktree / directory):
        dirs[:] = [d for d in dirs if d not in ("target", "target.noindex", ".git", "__pycache__")]
        for name in files:
            if not name.endswith(suffixes):
                continue
            source = Path(root) / name
            try:
                text = source.read_text(errors="ignore")
            except OSError:
                continue
            for match in LITERAL.finditer(text):
                literal = match.group(1)
                if literal.startswith("../"):
                    for anchor in (source.parent, worktree / directory):
                        resolved = os.path.normpath(anchor / literal)
                        if resolved.startswith(str(worktree) + os.sep):
                            inputs.add(Path(resolved).relative_to(worktree).as_posix())
                else:
                    inputs.add(literal.rstrip("/"))
    return inputs


def reads(path, inputs):
    return any(path == i or path.startswith(i + "/") for i in inputs)


TOOL_TESTS_DIR = "tools/tests"
TOOL_TEST_HELPERS = ("tools/tests/bundle_fixtures.py", "tools/tests/fixtures/")
ROOT_FILE_LITERALS = ("Cargo.toml", "Cargo.lock", "Justfile", "CHANGELOG.md", "rust-toolchain.toml")
RECIPE_LINE = re.compile(r"^@?([A-Za-z][A-Za-z0-9_-]*)(?:[ \t][^:=\n]*)?:(?!=)")


def file_literals(relative):
    """Repository paths named by string literals in one file, resolved as
    literal_inputs does, plus the root files it names by bare name."""
    source = worktree / relative
    try:
        text = source.read_text(errors="ignore")
    except OSError:
        return set()
    inputs = set()
    for match in LITERAL.finditer(text):
        literal = match.group(1)
        if literal.startswith("../"):
            resolved = os.path.normpath(source.parent / literal)
            if resolved.startswith(str(worktree) + os.sep):
                inputs.add(Path(resolved).relative_to(worktree).as_posix())
        else:
            inputs.add(literal.rstrip("/"))
    for name in ROOT_FILE_LITERALS:
        if f'"{name}"' in text:
            inputs.add(name)
    return inputs


def just_recipes():
    """Every recipe name of the Justfile and just/*.just, with its file."""
    recipes = {}
    files = [worktree / "Justfile", *sorted((worktree / "just").glob("*.just"))]
    for path in files:
        if not path.is_file():
            continue
        for line in path.read_text(errors="ignore").splitlines():
            match = RECIPE_LINE.match(line)
            if match:
                recipes[match.group(1)] = path.relative_to(worktree).as_posix()
    return recipes


def tool_test_inputs():
    """Per tool test module (test_x), the paths whose change it can see."""
    tests_dir = worktree / TOOL_TESTS_DIR
    if not tests_dir.is_dir():
        return {}
    tools_dir = worktree / "tools"
    tool_names = {p.name for p in tools_dir.iterdir() if p.name not in ("tests", "__pycache__")}
    recipes = just_recipes()
    result = {}
    for test in sorted(tests_dir.glob("test_*.py")):
        relative = test.relative_to(worktree).as_posix()
        text = test.read_text(errors="ignore")
        inputs = {relative} | file_literals(relative)
        named = {test.stem[len("test_"):].replace("_", "-")}
        named |= set(re.findall(r"tools/([A-Za-z0-9_.-]+)", text))
        named |= {n for n in re.findall(r'"([A-Za-z0-9_.-]+)"', text) if n in tool_names}
        for name in named & tool_names:
            tool = f"tools/{name}"
            inputs.add(tool)
            if (worktree / tool).is_dir():
                inputs |= literal_inputs(tool, (".py", ".sh", ".just", ""))
            else:
                inputs |= file_literals(tool)
        for name, recipe_file in recipes.items():
            if f'"{name}"' in text or f"just {name}" in text:
                inputs.add(recipe_file)
        result[test.stem] = inputs
    return result


def main():
    files = changed_files()
    root = workspace_packages(worktree)
    gadgets = workspace_packages(worktree / GADGETS)
    reasons = []
    full = False
    root_all = False
    root_sel, gadget_sel = set(), set()
    visual = bundle = False
    tools_all = False
    tool_sel = set()

    root_inputs = {n: literal_inputs(p["dir"], (".rs",)) for n, p in root.items()}
    tool_tests = tool_test_inputs()

    for f in files:
        # Rule 8 first: which tool test files see this file.
        if f.startswith(TOOL_TEST_HELPERS) or f in TOOL_TEST_HELPERS:
            tools_all = True
            reasons.append(f"{f}: shared tool test helper, every tool test")
        else:
            seen_by = sorted(t for t, inputs in tool_tests.items() if reads(f, inputs))
            if seen_by:
                tool_sel |= set(seen_by)
                reasons.append(f"{f}: tool tests {' '.join(seen_by)}")
        if f in BUILD_FILES or f.startswith(BUILD_DIRS):
            root_all = visual = bundle = True
            gadget_sel = set(gadgets)
            reasons.append(f"{f}: build or recipe file, every root and gadgets test, visual, bundle")
            continue
        if f.startswith(BUNDLE_INPUT_DIRS):
            root_all = visual = bundle = True
            reasons.append(f"{f}: bundle input, every root test, visual, bundle")
            continue
        handled = False
        if f.startswith(GADGETS + "/"):
            handled = True
            if f in (f"{GADGETS}/Cargo.toml", f"{GADGETS}/Cargo.lock") or f.startswith(f"{GADGETS}/.cargo/"):
                gadget_sel = set(gadgets)
                reasons.append(f"{f}: gadgets build file, every gadgets test")
            else:
                name = owner(f, gadgets)
                if name:
                    gadget_sel |= with_dependents({name}, gadgets)
                    reasons.append(f"{f}: gadgets package {name} and its dependents")
                else:
                    gadget_sel = set(gadgets)
                    reasons.append(f"{f}: in gadgets/ but no package, every gadgets test")
            root_all = True
            reasons.append(f"{f}: gadgets change, every root test (root reads WIT and schema, loads built gadgets)")
        elif f.startswith(DOC_ONLY_DIRS) or f in DOC_ONLY_ROOT_FILES or ("/" not in f and f.endswith(".md")):
            handled = True
            reasons.append(f"{f}: documentation only")
        else:
            name = owner(f, root)
            if name:
                handled = True
                root_sel |= with_dependents({name}, root)
                reasons.append(f"{f}: package {name} and its dependents")
            elif f.startswith("tools/") or f.startswith(".github/"):
                handled = True
                if not any(reads(f, inputs) for inputs in tool_tests.values()):
                    reasons.append(f"{f}: no tool test reads it")
        # Rule 7: readers outside the owner.
        for crate, inputs in root_inputs.items():
            if reads(f, inputs) and crate not in root_sel:
                root_sel |= with_dependents({crate}, root)
                handled = True
                reasons.append(f"{f}: read by {crate} (a path literal in its sources)")
        if any(reads(f, inputs) for inputs in tool_tests.values()):
            handled = True
        if not handled:
            full = True
            reasons.append(f"{f}: no rule knows it, every gate")

    if full:
        root_all = tools_all = visual = bundle = True
        gadget_sel = set(gadgets)
    if root_all:
        root_sel = set(root)
    if root_sel & UI_CRATES:
        visual = True
    if "torchsnap-app" in root_sel:
        bundle = True

    def listing(selected, everything):
        if selected and selected == set(everything):
            return "all"
        return " ".join(sorted(selected))

    print(f'ROOT_TESTS="{listing(root_sel, root)}"')
    print(f'GADGET_TESTS="{listing(gadget_sel, gadgets)}"')
    if tools_all or (tool_tests and tool_sel == set(tool_tests)):
        tool_listing = "all"
    else:
        tool_listing = " ".join(sorted(tool_sel))
    print(f'TOOL_TESTS="{tool_listing}"')
    print(f'VISUAL="{1 if visual else ""}"')
    print(f'BUNDLE="{1 if bundle else ""}"')
    for r in reasons:
        print(f"# {r}")


if __name__ == "__main__":
    main()
