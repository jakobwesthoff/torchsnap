# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Shared helpers of the tool tests.

import importlib.machinery
import importlib.util
import pathlib
import subprocess

TOOLS = pathlib.Path(__file__).resolve().parent.parent


def load_tool(name):
    """Import the Python tool `tools/<name>`, which has no `.py` suffix, as a module.

    Every call runs the tool's top level again and returns a fresh module.
    """
    path = TOOLS / name
    loader = importlib.machinery.SourceFileLoader(path.name.replace("-", "_"), str(path))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


def write_executable(path, text):
    """Write `text` to `path` as an executable, creating missing directories."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


def scratch_git(cwd, *args, env=None):
    """Run git in the scratch repository `cwd` and return what it prints.

    Commits and tags work without a configured identity.
    """
    command = ["git", "-C", str(cwd), "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args]
    return subprocess.run(command, env=env, check=True, capture_output=True, text=True).stdout
