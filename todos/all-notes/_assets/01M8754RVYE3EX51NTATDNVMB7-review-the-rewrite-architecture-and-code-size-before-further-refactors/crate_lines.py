#!/usr/bin/env python3
"""Production code lines of every Rust crate in a tree, for the size figures.

Counts with prodcode.py: tests, test-gated modules, blank lines and
comments left out. A crate is a directory with a Cargo.toml and a src/.

Usage: crate_lines.py <tree>
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from prodcode import code_lines, rust_files  # noqa: E402

tree = sys.argv[1]
total = 0
for directory, subdirs, files in sorted(os.walk(tree)):
    subdirs[:] = [d for d in subdirs if d not in ("target", "node_modules", ".git")]
    if "Cargo.toml" in files and os.path.isdir(os.path.join(directory, "src")):
        count = sum(sum(1 for _ in code_lines(path)) for path in rust_files(os.path.join(directory, "src")))
        total += count
        print(f"{os.path.relpath(directory, tree):40} {count:7}")
print(f"{'TOTAL':40} {total:7}")
