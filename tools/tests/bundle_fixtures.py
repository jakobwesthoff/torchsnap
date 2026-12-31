# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Shared setup of the bundle tool tests: a stub arm64 binary with stub
# helper executables next to it, and a resource tree that satisfies the repository's real manifest, so the
# tests exercise `packaging/macos/` as it is tracked.

import json
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest
import zipfile

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
BUNDLE_APP = REPO / "tools/bundle-app"
VERIFY_BUNDLE = REPO / "tools/verify-bundle"
MANIFEST = REPO / "packaging/macos/resources.manifest"
MIN_MACOS = REPO / "packaging/macos/min-macos"
REQUIRED = REPO / "packaging/macos/required-resources.txt"
REQUIRED_GADGET_ASSETS = REPO / "packaging/macos/required-gadget-assets.txt"
LIST_HELPERS = REPO / "tools/list-helpers"
LINUX_MANIFEST = REPO / "packaging/linux/resources.manifest"
LINUX_REQUIRED = REPO / "packaging/linux/required-files.txt"


def helper_executables():
    """The executable names of `packaging/helpers.toml`."""
    listing = subprocess.run(
        [str(LIST_HELPERS), "--executables"], check=True, capture_output=True, text=True
    )
    return listing.stdout.split()


def recipe_dependencies(justfile_text, name):
    """The dependencies listed on the header line of recipe `name`, in order."""
    header = re.search(rf"^{re.escape(name)}(?: [^:\n]*)?:([^\n]*)$", justfile_text, re.MULTILINE)
    assert header, f"recipe {name} not found"
    return header.group(1).split()


def manifest_entries(path=MANIFEST):
    """The (source, destination) pairs of a manifest, comments dropped."""
    entries = []
    for line in path.read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            source, destination = line.split()
            entries.append((source, destination))
    return entries


MASCOT_PACK_SOURCE = "target/mascot/mascots.pack"


def write_mascot_pack(path, variants=("original",), drop=(), extra=(), method=zipfile.ZIP_STORED):
    """A mascot pack in miniature: three sizes of every variant and the
    three data files, as `tools/build-mascot-pack` writes them.

    `drop` names entries to leave out, `extra` entries to add, `method`
    the compression of every entry.
    """
    names = [f"snappy-{v}-{size}.webp" for v in variants for size in (96, 192, 384)]
    data = {
        "mascots.json": json.dumps({v: {} for v in variants}),
        "mascot-groups.json": "{}",
        "timezone-coordinates.json": "{}",
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", method) as pack:
        for name in [*names, *data, *extra]:
            if name not in drop:
                pack.writestr(name, data.get(name, "webp " + name))


RUST_LICENCES_SOURCE = "target/licences/rust-crates.txt"
SQLITE_CRATES = ("rusqlite", "libsqlite3-sys", "torchsnap-gadget-sql")


def write_rust_licences(path, app=SQLITE_CRATES, gadgets=("serde",), second_part=True):
    """The licence file in miniature, with the headings of
    `tools/generate-licences` and the crate lines of
    `packaging/licences/about.hbs`. `app` and `gadgets` name the crates
    of the two parts."""
    def listing(names):
        return "".join(f"  {name} 1.0.0\n" for name in names)

    text = "Part 1 of 2: the crates linked into the app\n\n" + listing(app)
    if second_part:
        text += "\nPart 2 of 2: the crates compiled into the gadgets\n\n"
    text += listing(gadgets)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


BANG_ENTRIES = [{"t": "w", "s": "Wikipedia", "u": "https://en.wikipedia.org/wiki/{{{s}}}", "d": "en.wikipedia.org"}]


def write_gadget_archive(path, entries=None):
    """A `.torchsnap` archive in miniature: a manifest and, by default,
    the bundled bang data the bangs gadget reads as its offline fallback.

    `entries` maps entry names to text and replaces the defaults.
    """
    if entries is None:
        entries = {"manifest.toml": "[gadget]\n", "assets/bang.json": json.dumps(BANG_ENTRIES)}
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in entries.items():
            archive.writestr(name, data)


def populate_source_tree(root, skip=(), manifest=MANIFEST, required_file=REQUIRED, real=()):
    """Create a file for every source of `manifest` below `root`.

    A source without a file suffix is a directory with one file in it,
    a glob gets one match. Sources named in `skip` are left out, to
    test the failure for a missing one. Sources below a prefix of `real`
    are copied from the checkout: the verifier reads their content.
    """
    required = [
        l.strip()
        for l in required_file.read_text().splitlines()
        if l.strip() and not l.startswith("#")
    ]
    for source, destination in manifest_entries(manifest):
        if source in skip:
            continue
        if source == MASCOT_PACK_SOURCE:
            write_mascot_pack(root / source)
            continue
        if source == RUST_LICENCES_SOURCE:
            write_rust_licences(root / source)
            continue
        if source.startswith(tuple(real)):
            (root / source).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(REPO / source, root / source)
            continue
        if (REPO / source).is_dir():
            # A tracked directory, such as the icon theme tree, is copied
            # as it is: its file names are part of what the check reads.
            shutil.copytree(REPO / source, root / source)
            continue
        if source.endswith("*.torchsnap"):
            write_gadget_archive(root / source.replace("*", "app-torchsnap-bangs"))
            continue
        if "*" in source:
            # Name the matches after the required files that land in the
            # glob's destination, so the bundle can satisfy them.
            names = [
                pathlib.PurePosixPath(r).name
                for r in required
                if str(pathlib.PurePosixPath(r).parent) == destination
            ] or ["sample" + source.split("*")[-1]]
            paths = [root / source.replace("*", "x").rsplit("/", 1)[0] / n for n in names]
        else:
            path = root / source
            # Licence files such as `LICENSE` have no suffix either.
            is_file = "." in path.name or path.name in ("LICENSE", "THIRD-PARTY-NOTICES")
            paths = [path if is_file else path / "sample.webp"]
        for path in paths:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"stub " + source.encode())


def compile_stub(directory, min_os="12.0", arch="arm64", text=None, exit_code=None):
    """Compile a tiny Mach-O executable for `arch` with the given minos.

    `text` lands in the binary as a string constant, to give the
    path-leak check something to find. Without `exit_code` the stub
    exits with the marker's first byte, which no check accepts as a
    pass.
    """
    source = directory / "stub.c"
    result = "marker[0]" if exit_code is None else f"marker[0] ? {exit_code} : {exit_code}"
    source.write_text(
        'const char *marker = "%s";\nint main(void) { return %s; }\n'
        % (text or "stub", result)
    )
    suffix = "" if exit_code is None else f"-exit{exit_code}"
    binary = directory / ("stub-" + arch + "-" + min_os + suffix)
    subprocess.run(
        ["cc", "-arch", arch, "-mmacosx-version-min=" + min_os, "-o", str(binary), str(source)],
        check=True,
        capture_output=True,
    )
    return binary


class BundleCase(unittest.TestCase):
    """A scratch directory with a stub binary and a source tree."""

    def setUp(self):
        if shutil.which("cc") is None:
            self.skipTest("needs a C compiler for the stub binary")
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="bundle-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.sources = self.scratch / "sources"
        self.sources.mkdir()
        populate_source_tree(self.sources)
        self.out = self.scratch / "out"
        self.app = self.out / "Torchsnap.app"

    def run_tool(self, tool, *args, env=None):
        return subprocess.run(
            [str(tool), *map(str, args)], capture_output=True, text=True, env=env
        )

    def assemble(self, binary=None, version="1.2.3", extra=(), helpers=True):
        """Assemble a bundle. With `helpers`, a copy of the stub stands
        next to the binary under each helper's name, as cargo leaves the
        helpers next to the app."""
        binary = binary or compile_stub(self.scratch)
        if helpers:
            self.place_helpers(binary.parent)
        return self.run_tool(
            BUNDLE_APP,
            "--binary", binary,
            "--version", version,
            "--out", self.out,
            "--source-root", self.sources,
            *extra,
        )

    def place_helpers(self, directory, **stub):
        """A stub under each helper's name in `directory`, compiled with
        `stub` (the arguments of `compile_stub`) in a directory of its
        own, so it never replaces a binary a test compiled."""
        workdir = self.scratch / "helper-stub"
        workdir.mkdir(exist_ok=True)
        compiled = compile_stub(workdir, **{"text": "helper", **stub})
        for name in helper_executables():
            shutil.copyfile(compiled, directory / name)

    def assemble_ok(self, **kwargs):
        result = self.assemble(**kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result


class LinuxBundleCase(unittest.TestCase):
    """A scratch directory with a stub binary and a source tree for the
    Linux bundle. The assembly does not look into the binary, so a text
    file stands in for the ELF executable and no compiler is needed."""

    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="bundle-linux-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.sources = self.scratch / "sources"
        self.sources.mkdir()
        populate_source_tree(
            self.sources, manifest=LINUX_MANIFEST, required_file=LINUX_REQUIRED,
            real=("packaging/linux/app.",),
        )
        self.out = self.scratch / "out"
        self.prefix = self.out / "torchsnap"
        self.build = self.scratch / "build"
        self.build.mkdir()
        self.binary = self.build / "torchsnap"
        self.binary.write_bytes(b"stub executable")

    def place_helpers(self):
        for name in helper_executables():
            (self.build / name).write_bytes(b"helper " + name.encode())

    def assemble(self, helpers=True, extra=()):
        if helpers:
            self.place_helpers()
        return subprocess.run(
            [str(BUNDLE_APP), "--platform", "linux", "--binary", str(self.binary),
             "--out", str(self.out), "--source-root", str(self.sources), *map(str, extra)],
            capture_output=True, text=True,
        )

    def assemble_ok(self, **kwargs):
        result = self.assemble(**kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result
