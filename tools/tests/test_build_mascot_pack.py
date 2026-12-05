# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/build-mascot-pack. The tool has no `.py` suffix, so it
# is loaded by path. The sources are small stand-ins in a temporary
# directory; one test packs the real assets/mascot/.

import contextlib
import importlib.machinery
import importlib.util
import io
import os
import pathlib
import tempfile
import time
import unittest
import zipfile

_path = pathlib.Path(__file__).resolve().parent.parent / "build-mascot-pack"
_loader = importlib.machinery.SourceFileLoader("build_mascot_pack", str(_path))
_spec = importlib.util.spec_from_loader("build_mascot_pack", _loader)
pack_tool = importlib.util.module_from_spec(_spec)
_loader.exec_module(pack_tool)

REPO = pathlib.Path(__file__).resolve().parent.parent.parent

DATA_FILES = {
    "mascots.json": b'{"original": {}}',
    "mascot-groups.json": b"{}",
    "timezone-coordinates.json": b"{}",
}
IMAGES = {
    "snappy-original-96.webp": b"RIFF-96",
    "snappy-original-192.webp": b"RIFF-192",
    "snappy-original-384.webp": b"RIFF-384",
}


def write_sources(directory, extra=None, without=()):
    """The mascot export in miniature, plus files the pack must leave out."""
    files = {**DATA_FILES, **IMAGES, "occasions.json": b"[]", "notes.txt": b"x"}
    files.update(extra or {})
    for name in without:
        files.pop(name)
    for name, data in files.items():
        (directory / name).write_bytes(data)


def run(*argv):
    with contextlib.redirect_stdout(io.StringIO()):
        return pack_tool.main([str(arg) for arg in argv])


class BuildMascotPackTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self._tmp.name)
        self.src = self.dir / "mascot"
        self.src.mkdir()
        self.out = self.dir / "out" / "mascots.pack"

    def tearDown(self):
        self._tmp.cleanup()

    def test_the_pack_holds_the_images_and_the_three_data_files_only(self):
        write_sources(self.src)
        self.assertEqual(run(self.src, self.out), 0)
        with zipfile.ZipFile(self.out) as pack:
            self.assertEqual(
                sorted(pack.namelist()), sorted({**DATA_FILES, **IMAGES})
            )

    def test_every_entry_is_stored_uncompressed_with_its_bytes(self):
        write_sources(self.src)
        run(self.src, self.out)
        with zipfile.ZipFile(self.out) as pack:
            for info in pack.infolist():
                self.assertEqual(info.compress_type, zipfile.ZIP_STORED, info.filename)
                self.assertEqual(info.compress_size, info.file_size, info.filename)
            self.assertEqual(pack.read("snappy-original-192.webp"), b"RIFF-192")

    def test_entries_are_sorted_by_name(self):
        write_sources(self.src)
        run(self.src, self.out)
        with zipfile.ZipFile(self.out) as pack:
            self.assertEqual(pack.namelist(), sorted(pack.namelist()))

    def test_the_same_sources_give_the_same_bytes_whatever_their_mtime(self):
        write_sources(self.src)
        run(self.src, self.out)
        first = self.out.read_bytes()
        later = time.time() + 86400
        for path in self.src.iterdir():
            os.utime(path, (later, later))
        run(self.src, self.out)
        self.assertEqual(self.out.read_bytes(), first)

    def test_a_changed_image_changes_the_pack(self):
        write_sources(self.src)
        run(self.src, self.out)
        first = self.out.read_bytes()
        (self.src / "snappy-original-96.webp").write_bytes(b"RIFF-other")
        run(self.src, self.out)
        self.assertNotEqual(self.out.read_bytes(), first)

    def test_entry_dates_are_the_zip_epoch(self):
        write_sources(self.src)
        run(self.src, self.out)
        with zipfile.ZipFile(self.out) as pack:
            for info in pack.infolist():
                self.assertEqual(info.date_time, (1980, 1, 1, 0, 0, 0))

    def test_a_missing_data_file_fails_and_leaves_no_pack(self):
        write_sources(self.src, without=["mascot-groups.json"])
        with self.assertRaisesRegex(pack_tool.PackError, "mascot-groups.json"):
            run(self.src, self.out)
        self.assertFalse(self.out.exists())

    def test_a_source_without_images_fails(self):
        write_sources(self.src, without=list(IMAGES))
        with self.assertRaisesRegex(pack_tool.PackError, "no .webp"):
            run(self.src, self.out)

    def test_a_missing_source_directory_fails(self):
        with self.assertRaisesRegex(pack_tool.PackError, "not a directory"):
            run(self.dir / "nowhere", self.out)

    def test_a_failed_build_keeps_the_previous_pack(self):
        write_sources(self.src)
        run(self.src, self.out)
        before = self.out.read_bytes()
        (self.src / "mascots.json").unlink()
        with self.assertRaises(pack_tool.PackError):
            run(self.src, self.out)
        self.assertEqual(self.out.read_bytes(), before)

    def test_the_real_export_packs_all_images(self):
        run(REPO / "assets/mascot", self.out)
        images = sorted((REPO / "assets/mascot").glob("*.webp"))
        with zipfile.ZipFile(self.out) as pack:
            self.assertEqual(len(pack.namelist()), len(images) + len(DATA_FILES))
            self.assertTrue(
                all(i.compress_type == zipfile.ZIP_STORED for i in pack.infolist())
            )


if __name__ == "__main__":
    unittest.main()
