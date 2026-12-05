# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""`just doctor` lists every external tool that `just fullcycle` calls.

A fresh checkout that passes `just doctor` must not fail somewhere in the
middle of `just fullcycle` for a missing program. The test follows the
recipes of `fullcycle` (its dependencies and every `just <recipe>` line),
reads the commands they run, follows the scripts under `tools/` that they
start, and compares all of it with the tools `just/doctor.just` checks.

Everything is read from files and from `just --dump --dump-format json`,
which parses the Justfile and runs nothing. The test installs nothing and
never touches the network.

The command extraction is a heuristic, not a shell parser. It finds the
first word of each command in recipe bodies and shell scripts (pipelines,
`&&`, `||`, `;`, `$(...)`, backticks, `<(...)`, `if`/`for`/`case`
bodies, `env`/`exec`/`xargs` wrappers) and the programs that Python tools
start through `subprocess.<call>([...])`, `shutil.which(...)` and the
`run("...")` helper. It misses what is only built at run time: a program
name held in a variable, `eval`, `bash -c '...'`, a list passed to
`subprocess` through a variable, and programs that other programs start
(a compiler that a build script runs). A tool that slips through is
caught the first time somebody's fresh checkout fails, as before.
"""

import json
import pathlib
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest

MACOS_ONLY = "`just fullcycle` ends in `just bundle-smoke`, a macOS-only recipe"

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
DOCTOR = REPO / "just/doctor.just"

# Commands that need no `check` line in `just doctor`, each with the
# reason. A command is only listed here when it comes with the machine or
# with a tool that doctor does check. Everything else gets a `check`.
NOT_CHECKED = {
    # Shell builtins and keywords.
    **{
        name: "shell builtin"
        for name in (
            "echo printf cd exit set export trap read shift exec eval source local declare "
            "readonly unset true false return break continue wait umask type hash command "
            "pwd mapfile getopts test"
        ).split()
    },
    # POSIX utilities that every macOS and Linux installation has.
    **{
        name: "POSIX utility in /bin or /usr/bin"
        for name in (
            "cat cp rm mv mkdir rmdir mktemp tr sed awk diff grep head tail sort uniq cut wc "
            "tee chmod ln ls dirname basename date find xargs env sleep touch uname stat tar "
            "readlink expr"
        ).split()
    },
    # The shell of the POSIX-only scripts. Present on every macOS.
    "sh": "POSIX shell, present on every macOS",
    # `just` is what runs the recipes.
    "just": "runs the recipe that names it",
    # Delivered by rustup, which doctor checks, through rust-toolchain.toml.
    "rustc": "installed with the toolchain that the rustup check covers",
    # Delivered by Xcode and its command line tools, which the
    # `xcodebuild` check covers.
    "xcrun": "Xcode command line tool, covered by the xcodebuild check",
    "lipo": "Xcode command line tool, covered by the xcodebuild check",
    "vtool": "Xcode command line tool, covered by the xcodebuild check",
    "strings": "Xcode command line tool, covered by the xcodebuild check",
    # Part of macOS itself.
    "plutil": "macOS system tool in /usr/bin",
    "codesign": "macOS system tool in /usr/bin",
}

SHELL_INTERPRETERS = {"bash", "sh", "dash", "ksh"}

# Words that open or continue a command list: the next word is a command.
LIST_KEYWORDS = {"if", "then", "else", "elif", "do", "while", "until", "!", "{", "time"}
CLOSING_KEYWORDS = {"fi", "done", "}"}
# Commands whose arguments hold another command.
WRAPPERS = {"env", "exec", "xargs", "nohup", "nice", "sudo"}
# What `commands` puts in place of text it cannot or need not read.
PLACEHOLDERS = {"VAR", "CALL", "SUBST", "ARR"}

COMMAND_NAME = re.compile(r"[A-Za-z][\w.+-]*")
SCRIPT_PATH = re.compile(r"tools/[\w./-]+")
ASSIGNMENT = re.compile(r"[A-Za-z_]\w*\+?=")
ARRAY_ASSIGNMENT = re.compile(r"[A-Za-z_]\w*\+?=\(")
HEREDOC = re.compile(r"(?<!<)<<(?!<)-?\s*(['\"]?)(\w+)\1")
REDIRECTION = re.compile(r"[<>&]*[<>][<>&]*")
SEPARATOR = re.compile(r"[;&|]+")


# =========================================================
# Reading recipe bodies out of the JSON dump
# =========================================================


def render(item):
    """One element of a body line: literal text, or a `{{ ... }}` fragment.

    The dump nests fragments one level deep, as `[["variable", "X"]]`. A
    variable or parameter becomes a placeholder word, and the call of the
    `just` executable becomes `just`, so that the line reads as shell.
    """
    if isinstance(item, str):
        return item
    text = ""
    for fragment in item:
        if fragment[0] == "call" and fragment[1] == "just_executable":
            text += "just"
        elif fragment[0] == "call":
            text += "CALL"
        else:
            text += "VAR"
    return text


def shebang_interpreter(first_line):
    """The program a `#!` line starts, looking through `env` and its options."""
    words = shlex.split(first_line[2:].strip())
    if not words:
        return None
    program = pathlib.PurePosixPath(words[0]).name
    if program == "env":
        rest = [w for w in words[1:] if not w.startswith("-")]
        return pathlib.PurePosixPath(rest[0]).name if rest else None
    return program


def recipe_text(recipe):
    """The interpreter of a shebang recipe, and the body as shell text."""
    lines = []
    for line in recipe["body"]:
        text = "".join(render(item) for item in line)
        # `@` silences and `-` ignores the failure of a line in a plain
        # recipe; neither belongs to the command.
        if not recipe["shebang"]:
            text = text.lstrip().lstrip("@-")
        lines.append(text)
    if recipe["shebang"] and lines and lines[0].startswith("#!"):
        return shebang_interpreter(lines[0]), "\n".join(lines[1:])
    return None, "\n".join(lines)


# =========================================================
# Finding the commands in shell text
# =========================================================


def without_heredocs(text):
    """Drop the bodies of here-documents, whose lines are data, not commands.

    Only `<<` and `<<-` followed by a delimiter open one. A here-string
    (`<<<`) takes the next word and nothing more, so the lines after it
    stay.
    """
    kept = []
    delimiter = None
    for line in text.replace("\\\n", " ").split("\n"):
        if delimiter is not None:
            if line.strip() == delimiter:
                delimiter = None
            continue
        kept.append(line)
        opened = HEREDOC.search(line)
        if opened:
            delimiter = opened.group(2)
    return "\n".join(kept)


def matching_paren(text, opening):
    """Index of the `)` that closes the `(` at `opening`, honouring quotes."""
    depth = 0
    quote = None
    i = opening
    while i < len(text):
        char = text[i]
        if char == "\\" and quote != "'":
            i += 2
            continue
        if quote:
            if char == quote:
                quote = None
        elif char in "'\"":
            quote = char
        elif char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ValueError(f"unbalanced parenthesis in: {text!r}")


def scan(text):
    """Cut comments and nested command text out of `text`.

    Returns the text with every substitution replaced by a placeholder, and
    the bodies of those substitutions (`$(...)` and backticks, also inside
    double quotes, and `<(...)`), which hold commands of their own.
    Arithmetic (`$((...))`) and the elements of an array assignment hold no
    command and are dropped.
    """
    out = []
    bodies = []
    quote = None
    i = 0
    while i < len(text):
        char = text[i]
        if quote == "'":
            out.append(char)
            if char == "'":
                quote = None
            i += 1
            continue
        if char == "\\":
            out.append(text[i : i + 2])
            i += 2
            continue
        if char == "'" and quote is None:
            quote = "'"
        elif char == '"':
            quote = None if quote == '"' else '"'
        elif char == "`":
            end = text.find("`", i + 1)
            if end > 0:
                bodies.append(text[i + 1 : end])
                out.append("SUBST")
                i = end + 1
                continue
        elif text.startswith("$((", i):
            end = matching_paren(text, i + 1)
            out.append("0")
            i = end + 1
            continue
        elif text.startswith("$(", i):
            end = matching_paren(text, i + 1)
            bodies.append(text[i + 2 : end])
            out.append("SUBST")
            i = end + 1
            continue
        elif quote is None and (i == 0 or text[i - 1] in " \t\n;&|("):
            array = ARRAY_ASSIGNMENT.match(text, i)
            if char == "#":
                while i < len(text) and text[i] != "\n":
                    i += 1
                continue
            if array:
                end = matching_paren(text, array.end() - 1)
                bodies.extend(scan(text[array.end() : end])[1])
                out.append("ARR")
                i = end + 1
                continue
        if quote is None and text.startswith(("<(", ">("), i):
            end = matching_paren(text, i + 1)
            bodies.append(text[i + 2 : end])
            out.append("SUBST")
            i = end + 1
            continue
        out.append(char)
        i += 1
    return "".join(out), bodies


def commands(text):
    """Every command in the shell text as `(program, arguments)`.

    Keywords, builtins and the like come out as commands too: telling them
    from programs is the job of `NOT_CHECKED`. Words that cannot name a
    program (numbers, patterns, paths other than `tools/...`) are dropped.
    """
    clean, bodies = scan(without_heredocs(text))
    found = command_list(clean.replace("\n", " ; "))
    for body in bodies:
        found.extend(commands(body))
    return found


def command_list(text):
    lexer = shlex.shlex(text, posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    lexer.commenters = ""
    tokens = list(lexer)

    found = []
    current = None
    at_command = True
    skip_options = False
    depth = 0
    open_cases = 0
    in_patterns = False
    i = 0
    while i < len(tokens):
        token = tokens[i]
        i += 1
        if SEPARATOR.fullmatch(token):
            at_command = True
            current = None
            skip_options = False
            if token == ";;" and open_cases:
                in_patterns = True
            continue
        if REDIRECTION.fullmatch(token):
            i += 1
            continue
        if token == "esac":
            open_cases = max(open_cases - 1, 0)
            in_patterns = False
            at_command = False
            continue
        if in_patterns:
            if token == ")":
                in_patterns = False
                at_command = True
            continue
        if token == "(":
            depth += 1
            at_command = True
            current = None
            continue
        if token == ")":
            depth = max(depth - 1, 0)
            at_command = False
            continue
        if token == "((":
            while i < len(tokens) and tokens[i] != "))":
                i += 1
            i += 1
            at_command = False
            continue
        if not at_command:
            if current is not None:
                current[1].append(token)
            continue
        if skip_options and token.startswith("-"):
            continue
        if ASSIGNMENT.match(token) or token in LIST_KEYWORDS:
            continue
        if token in ("[", "[["):
            closing = "]" if token == "[" else "]]"
            while i < len(tokens) and tokens[i] != closing:
                i += 1
            i += 1
            at_command = False
            continue
        if token in ("for", "select"):
            while i < len(tokens) and not SEPARATOR.fullmatch(tokens[i]):
                i += 1
            at_command = False
            continue
        if token == "case":
            while i < len(tokens) and tokens[i] != "in":
                i += 1
            i += 1
            open_cases += 1
            in_patterns = True
            at_command = False
            continue
        if token in CLOSING_KEYWORDS:
            at_command = False
            continue
        accepted = (COMMAND_NAME.fullmatch(token) or SCRIPT_PATH.fullmatch(token)) and (
            token not in PLACEHOLDERS
        )
        if accepted:
            current = (token, [])
            found.append(current)
        else:
            current = None
        skip_options = token in WRAPPERS
        at_command = skip_options
    return found


def just_target(arguments, recipes):
    """The recipe a `just` command line runs, or None for `just --list`.

    Options come first. The two that take a value (`--justfile`,
    `--working-directory`, also `-f` and `-d`) are skipped with it.
    """
    i = 0
    while i < len(arguments):
        argument = arguments[i]
        if argument in ("--justfile", "-f", "--working-directory", "-d"):
            i += 2
        elif argument.startswith("-"):
            i += 1
        else:
            if argument in PLACEHOLDERS or argument.startswith("$"):
                return None
            if argument not in recipes:
                raise ValueError(f"`just {argument}` names no recipe of the Justfile")
            return argument
    return None


# =========================================================
# Following recipes and scripts
# =========================================================


def reachable(dump, start="fullcycle"):
    """The commands of `start` and of every recipe it depends on or calls."""
    recipes = dump["recipes"]
    calls = {}
    todo = [start]
    while todo:
        name = todo.pop()
        if name in calls:
            continue
        recipe = recipes[name]
        interpreter, text = recipe_text(recipe)
        found = commands(text)
        if interpreter:
            found.insert(0, (interpreter, []))
        calls[name] = found
        todo.extend(dependency["recipe"] for dependency in recipe["dependencies"])
        for program, arguments in found:
            if program == "just":
                target = just_target(arguments, recipes)
                if target:
                    todo.append(target)
    return calls


PYTHON_STARTS = [
    re.compile(r"""subprocess\.\w+\(\s*\[\s*["']([A-Za-z][\w.+-]*)["']"""),
    re.compile(r"""shutil\.which\(\s*["']([A-Za-z][\w.+-]*)["']"""),
    re.compile(r"""\brun\(\s*["']([A-Za-z][\w.+-]*)["']"""),
]


def script_tools(path, root, seen=None):
    """`(program, script)` pairs for a script of the repository: its
    interpreter and the programs it starts."""
    seen = set() if seen is None else seen
    relative = path.relative_to(root).as_posix()
    if relative in seen:
        return []
    seen.add(relative)
    source = path.read_text()
    lines = source.split("\n")
    interpreter = shebang_interpreter(lines[0]) if lines[0].startswith("#!") else None
    found = [(interpreter, relative)] if interpreter else []
    if interpreter in SHELL_INTERPRETERS:
        for program, _ in commands("\n".join(lines[1:])):
            if program.startswith("tools/"):
                found.extend(script_tools(root / program, root, seen))
            else:
                found.append((program, relative))
    elif interpreter and interpreter.startswith("python"):
        for pattern in PYTHON_STARTS:
            found.extend((program, relative) for program in pattern.findall(source))
    return found


def called_tools(dump, root=REPO):
    """Every program `fullcycle` needs, with the places that call it."""
    tools = {}

    def add(program, origin):
        tools.setdefault(program, set()).add(origin)

    for recipe, found in reachable(dump).items():
        for program, _ in found:
            if program.startswith("tools/"):
                script = root / program
                if not script.is_file():
                    raise ValueError(f"recipe {recipe} runs {program}, which does not exist")
                for tool, origin in script_tools(script, root):
                    add(tool, origin)
            else:
                add(program, f"recipe {recipe}")
    return tools


# =========================================================
# Reading the tool list of `just doctor`
# =========================================================

# The hand-written blocks of the doctor recipe print their success line
# through `printf` with the tool name as the quoted argument after the
# format string.
DOCTOR_CHECK = re.compile(r"^\s*check\s+([A-Za-z][\w.+-]*)\s", re.MULTILINE)
DOCTOR_PRINTF = re.compile(r'✓[^\n]*?%-14s[^\n]*?"\s+"([A-Za-z][\w.+-]*)"')


def doctor_tools(source):
    """The tools `just doctor` fails for, which is everything above `Optional:`."""
    required = source.split('echo "Optional:"')[0]
    return set(DOCTOR_CHECK.findall(required)) | set(DOCTOR_PRINTF.findall(required))


def uncovered(tools, listed):
    return {
        program: origins
        for program, origins in tools.items()
        if program not in listed and program not in NOT_CHECKED
    }


def load_dump():
    if shutil.which("just") is None:
        raise unittest.SkipTest("just is not installed")
    result = subprocess.run(
        ["just", "--dump", "--dump-format", "json"],
        cwd=REPO, capture_output=True, text=True, check=True,
    )
    return json.loads(result.stdout)


def recipe(*lines, shebang=False, dependencies=()):
    return {
        "shebang": shebang,
        "dependencies": [{"recipe": name} for name in dependencies],
        "body": [[line] for line in lines],
    }


def programs(text):
    return sorted(program for program, _ in commands(text))


# =========================================================
# Tests
# =========================================================


class CommandsTest(unittest.TestCase):
    CASES = {
        "pipeline and lists": ("a | b && c || d; e", ["a", "b", "c", "d", "e"]),
        "assignment prefix": ("X=1 Y=2 cmd", ["cmd"]),
        "assignment from substitution": ("x=$(foo --y) bar", ["bar", "foo"]),
        "quoted substitution": (
            "cmd --t \"$(rustc -vV | sed -n 's|host: ||p')\" -- -D",
            ["cmd", "rustc", "sed"],
        ),
        "substitution inside quoted text": (
            'echo "done ($(jq length "$dst") bangs)."',
            ["echo", "jq"],
        ),
        "nested quotes in a substitution": (
            'mkdir -p "$(dirname "$dst")"',
            ["dirname", "mkdir"],
        ),
        "backticks": ("a=`foo bar`", ["foo"]),
        "arithmetic": ("echo $((1 + 2))", ["echo"]),
        "process substitution": (
            'if ! diff -q <(wasm-tools component wit "$f") "$f" > /dev/null 2>&1; then\n'
            "    echo no\nfi",
            ["diff", "echo", "wasm-tools"],
        ),
        "array assignment": ('archives+=("gadgets/$id.torchsnap")\nzip x', ["zip"]),
        "for loop": ('for d in a b; do\n    cmd1 "$d"\ndone', ["cmd1"]),
        "case arms": (
            "case $? in\n    0) first ;;\n    1|2) second; exit 1 ;;\nesac",
            ["exit", "first", "second"],
        ),
        "commands after a case": (
            "case $x in\n    a) one ;;\nesac\ntwo",
            ["one", "two"],
        ),
        "here-document": ("cat > f <<EOF\nexec zig cc\nEOF\nafter", ["after", "cat"]),
        "here-string": ('mapfile -t ids <<< "$x"\nnext', ["mapfile", "next"]),
        "comments": ("# comment cmd\nreal # trailing cmd2", ["real"]),
        "comment hash inside a word": ('echo "${#ids[@]}" $#\nlast', ["echo", "last"]),
        "line continuation": ("run a \\\n  b | c", ["c", "run"]),
        "env wrapper": ("env FOO=1 tool --x", ["env", "tool"]),
        "test brackets": ("[ -s f ] && present || absent", ["absent", "present"]),
        "double brackets": ("[[ a == b && c ]]\nafter", ["after"]),
        "repository script": ("tools/stamp --opt", ["tools/stamp"]),
        "quoted trap handler": ("trap 'rm -f \"$tmp\"' EXIT", ["trap"]),
        "redirections": ("cmd >out 2>&1 &>/dev/null", ["cmd"]),
        "subshell": ("(cd x && make)", ["cd", "make"]),
        "placeholders are no commands": ("VAR build", []),
    }

    def test_commands(self):
        for name, (text, expected) in self.CASES.items():
            with self.subTest(name):
                self.assertEqual(programs(text), expected)

    def test_a_tool_only_inside_a_quoted_substitution_is_found(self):
        self.assertIn("rustc", programs('x "$(rustc -vV)"'))

    def test_arguments_are_kept_for_the_command(self):
        self.assertEqual(commands("just build-gadget one"), [("just", ["build-gadget", "one"])])


class JustTargetTest(unittest.TestCase):
    RECIPES = {"asset-bang-data": {}, "build-gadget": {}}

    def test_the_options_that_take_a_value_are_skipped(self):
        arguments = ["--justfile", "VAR", "--working-directory", ".", "asset-bang-data"]
        self.assertEqual(just_target(arguments, self.RECIPES), "asset-bang-data")

    def test_the_first_plain_word_is_the_recipe(self):
        self.assertEqual(just_target(["build-gadget", "$id"], self.RECIPES), "build-gadget")

    def test_a_call_without_a_recipe_runs_none(self):
        self.assertIsNone(just_target(["--list"], self.RECIPES))

    def test_an_unknown_recipe_fails_loudly(self):
        with self.assertRaises(ValueError):
            just_target(["nope"], self.RECIPES)


class RecipeTextTest(unittest.TestCase):
    def test_fragments_become_placeholders_and_just_stays_just(self):
        line = ['"', [["call", "just_executable"]], '" --justfile "', [["variable", "x"]], '" go']
        text = recipe_text({"shebang": False, "body": [line]})[1]
        self.assertEqual(text, '"just" --justfile "VAR" go')

    def test_a_shebang_names_the_interpreter(self):
        body = [["#!/usr/bin/env bash"], ["set -e"]]
        self.assertEqual(recipe_text({"shebang": True, "body": body}), ("bash", "set -e"))

    def test_env_options_are_skipped_in_a_shebang(self):
        self.assertEqual(shebang_interpreter("#!/usr/bin/env -S uv run"), "uv")

    def test_silencing_prefixes_are_not_part_of_the_command(self):
        self.assertEqual(recipe_text(recipe("@-frob x"))[1], "frob x")


class ReachableTest(unittest.TestCase):
    def dump(self):
        return {
            "recipes": {
                "fullcycle": recipe("just first", dependencies=["dep"]),
                "dep": recipe("depcmd"),
                "first": recipe("firstcmd", 'just --justfile x --working-directory . second'),
                "second": recipe("#!/usr/bin/env python3", "secondcmd", shebang=True),
                "unused": recipe("neverseen"),
            }
        }

    def test_dependencies_and_just_lines_are_followed(self):
        self.assertEqual(sorted(reachable(self.dump())), ["dep", "first", "fullcycle", "second"])

    def test_a_shebang_interpreter_counts_as_a_command(self):
        self.assertIn(("python3", []), reachable(self.dump())["second"])

    def test_a_tool_reached_only_through_a_called_recipe_is_found(self):
        self.assertIn("secondcmd", called_tools(self.dump()))

    def test_a_recipe_nobody_calls_is_not_followed(self):
        self.assertNotIn("neverseen", called_tools(self.dump()))


class ScriptToolsTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = pathlib.Path(self.directory.name)
        (self.root / "tools").mkdir()

    def write(self, name, text):
        path = self.root / "tools" / name
        path.write_text(text)
        return path

    def dump(self, line):
        return {"recipes": {"fullcycle": recipe(line)}}

    def test_a_shell_script_contributes_its_commands_and_interpreter(self):
        self.write("sh-tool", "#!/usr/bin/env bash\nset -e\nfrob \"$1\"\n")
        tools = called_tools(self.dump("tools/sh-tool"), self.root)
        self.assertEqual(tools["frob"], {"tools/sh-tool"})
        self.assertIn("bash", tools)

    def test_a_python_script_contributes_what_it_starts(self):
        self.write(
            "py-tool",
            "#!/usr/bin/env python3\nimport subprocess, shutil\n"
            'subprocess.run(\n    ["plutil", "-lint"])\n'
            'shutil.which("cargo-about")\nrun("lipo", "-archs")\n',
        )
        tools = called_tools(self.dump("tools/py-tool"), self.root)
        for expected in ("python3", "plutil", "cargo-about", "lipo"):
            self.assertIn(expected, tools)

    def test_a_script_started_by_a_script_is_followed(self):
        self.write("outer", "#!/bin/bash\ntools/inner\n")
        self.write("inner", "#!/bin/bash\ndeep-tool\n")
        self.assertIn("deep-tool", called_tools(self.dump("tools/outer"), self.root))

    def test_two_scripts_calling_each_other_end(self):
        self.write("ping", "#!/bin/bash\ntools/pong\n")
        self.write("pong", "#!/bin/bash\ntools/ping\n")
        called_tools(self.dump("tools/ping"), self.root)

    def test_a_missing_script_fails_loudly(self):
        with self.assertRaises(ValueError):
            called_tools(self.dump("tools/ghost"), self.root)


class DoctorToolsTest(unittest.TestCase):
    SOURCE = (
        'check rustup "pinned" "url"\n'
        '    check cargo-about "licences" "just install-cargo-about"\n'
        'printf "  ${green}✓${reset}  %-14s %s\\n" "xcodebuild" "$xcode"\n'
        'printf "  ${green}✓${reset}  %-14s installed\\n" "metal"\n'
        'printf "  ${green}✓${reset}  %-14s 3.11 or newer\\n" "python3 tomllib"\n'
        'printf "  ${green}✓${reset}  %-14s %s\\n" "$cmd" "$version"\n'
        'echo "Optional:"\n'
        'check cargo-audit "audit" "cargo install cargo-audit"\n'
    )

    def test_check_lines_and_printf_blocks_are_read(self):
        self.assertEqual(
            doctor_tools(self.SOURCE), {"rustup", "cargo-about", "xcodebuild", "metal"}
        )

    def test_optional_tools_do_not_count(self):
        self.assertNotIn("cargo-audit", doctor_tools(self.SOURCE))

    def test_the_real_doctor_recipe_is_read_through_both_forms(self):
        listed = doctor_tools(DOCTOR.read_text())
        for expected in ("rustup", "cargo-about", "xcodebuild", "metal", "wasm-tools"):
            self.assertIn(expected, listed)
        self.assertNotIn("cargo-audit", listed)


class UncoveredTest(unittest.TestCase):
    def test_a_tool_missing_from_doctor_is_reported_with_its_caller(self):
        dump = {"recipes": {"fullcycle": recipe("frobnicate --all", "echo done")}}
        self.assertEqual(
            uncovered(called_tools(dump), {"rustup"}),
            {"frobnicate": {"recipe fullcycle"}},
        )

    def test_a_listed_tool_is_covered(self):
        dump = {"recipes": {"fullcycle": recipe("frobnicate")}}
        self.assertEqual(uncovered(called_tools(dump), {"frobnicate"}), {})

    def test_every_allowance_has_a_reason(self):
        for name, reason in NOT_CHECKED.items():
            with self.subTest(name):
                self.assertTrue(reason.strip())

    def test_no_allowance_is_also_a_check(self):
        listed = doctor_tools(DOCTOR.read_text())
        self.assertEqual(sorted(set(NOT_CHECKED) & listed), [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class FullcycleTest(unittest.TestCase):
    def test_the_walk_reaches_what_fullcycle_really_runs(self):
        dump = load_dump()
        recipes = set(reachable(dump))
        for expected in ("bundle-smoke", "build-gadget", "asset-bang-data"):
            self.assertIn(expected, recipes)
        tools = called_tools(dump)
        for expected in ("wasm-tools", "cargo-about", "curl", "jq", "shellcheck", "cargo"):
            self.assertIn(expected, tools)

    def test_doctor_lists_every_tool_fullcycle_calls(self):
        missing = uncovered(called_tools(load_dump()), doctor_tools(DOCTOR.read_text()))
        report = "\n".join(
            f"  {program}: called by {', '.join(sorted(origins))}"
            for program, origins in sorted(missing.items())
        )
        self.assertEqual(
            missing,
            {},
            "`just fullcycle` calls tools that `just doctor` does not check:\n"
            f"{report}\n"
            "Add a `check <tool> ...` line to just/doctor.just above the Optional "
            "section, or, for a tool that comes with the machine or with a tool "
            "doctor checks, an entry with its reason to NOT_CHECKED in this file.",
        )


if __name__ == "__main__":
    unittest.main()
