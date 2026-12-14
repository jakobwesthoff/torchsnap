# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/build-linux-icon and the icons it tracks. The SVG step
# runs with the standard library. The render tests need `rsvg-convert`
# and skip without it, as the tracked PNGs are checked without it.

import importlib.machinery
import importlib.util
import pathlib
import re
import shutil
import struct
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zlib

TOOLS = pathlib.Path(__file__).resolve().parent.parent
REPO = TOOLS.parent


def load(name, file):
    loader = importlib.machinery.SourceFileLoader(name, str(TOOLS / file))
    spec = importlib.util.spec_from_loader(name, loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


icon = load("build_linux_icon", "build-linux-icon")
png_check = load("png_check", "png-check")

SVG = "{http://www.w3.org/2000/svg}"
TRACKED = REPO / "packaging/linux/icons"


def app_icon_source():
    """The SVG of the candidate that `app_icon` in `just/assets.just`
    names, which `just app-icon-linux` builds the tracked icon from."""
    recipes = (REPO / "just/assets.just").read_text()
    match = re.search(r'^app_icon := "([^"]+)"$', recipes, re.MULTILINE)
    assert match, "just/assets.just names no app_icon"
    name = match.group(1)
    return REPO / "assets/app-icon" / name / f"{name}.svg"


def read_rgba(path):
    """(width, height, rows of RGBA bytes) of an 8-bit RGBA PNG."""
    data = path.read_bytes()
    header, idat = None, []
    for kind, body in png_check.read_chunks(data):
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
    width, height, depth, colour, _, _, interlace = header
    assert (depth, colour, interlace) == (8, 6, 0), f"{path} is not 8-bit RGBA"
    raw = zlib.decompress(b"".join(idat))
    return width, height, png_check.unfilter(raw, height, width * 4, 4)


def alpha_at(rows, x, y):
    return rows[y][x * 4 + 3]


class ShapedSvgTest(unittest.TestCase):
    SOURCE = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" '
        'height="1024"><rect id="sky" width="1024" height="1024" fill="#123456"/></svg>\n'
    )

    def test_the_drawing_is_inset_to_896_of_1024(self):
        root = ET.fromstring(icon.shaped_svg(self.SOURCE))
        nested = root.find(f"{SVG}g/{SVG}svg")
        self.assertEqual(
            (nested.get("x"), nested.get("y"), nested.get("width"), nested.get("height")),
            ("64", "64", "896", "896"),
        )
        self.assertEqual(nested.get("viewBox"), "0 0 1024 1024")

    def test_the_drawing_is_clipped_to_a_rounded_square_of_a_fifth_of_its_edge(self):
        root = ET.fromstring(icon.shaped_svg(self.SOURCE))
        clip = root.find(f"{SVG}clipPath/{SVG}rect")
        self.assertEqual((clip.get("x"), clip.get("width")), ("64", "896"))
        self.assertAlmostEqual(int(clip.get("rx")) / 896, 0.2, delta=0.005)
        self.assertEqual(root.find(f"{SVG}g").get("clip-path"), "url(#icon-shape)")

    def test_the_drawing_of_the_source_is_kept(self):
        root = ET.fromstring(icon.shaped_svg(self.SOURCE))
        self.assertEqual(root.find(f"{SVG}g/{SVG}svg/{SVG}rect").get("fill"), "#123456")

    def test_a_source_that_is_not_an_svg_is_refused(self):
        with self.assertRaises(icon.IconError):
            icon.shaped_svg("<html></html>")


class TrackedIconTest(unittest.TestCase):
    def test_the_tracked_svg_is_what_the_tool_makes_of_the_app_icon(self):
        tracked = TRACKED / "scalable/apps/app.torchsnap.svg"
        self.assertEqual(tracked.read_text(), icon.shaped_svg(app_icon_source().read_text()))

    def test_every_size_is_tracked_with_its_own_pixel_size(self):
        for size in icon.SIZES:
            with self.subTest(size=size):
                width, height, _ = read_rgba(TRACKED / f"{size}x{size}/apps/app.torchsnap.png")
                self.assertEqual((width, height), (size, size))

    def test_the_corners_are_transparent_and_the_centre_is_not(self):
        _, _, rows = read_rgba(TRACKED / "256x256/apps/app.torchsnap.png")
        self.assertEqual(alpha_at(rows, 0, 0), 0)
        self.assertEqual(alpha_at(rows, 255, 255), 0)
        self.assertEqual(alpha_at(rows, 128, 128), 255)

    def test_the_margin_is_transparent(self):
        # 64 of 1024 is 16 of 256 px: the middle of every edge is empty.
        _, _, rows = read_rgba(TRACKED / "256x256/apps/app.torchsnap.png")
        for x, y in ((128, 8), (128, 247), (8, 128), (247, 128)):
            self.assertEqual(alpha_at(rows, x, y), 0, (x, y))
        self.assertEqual(alpha_at(rows, 128, 20), 255)


class SourceArgumentTest(unittest.TestCase):
    def test_the_tool_refuses_to_run_without_a_source(self):
        # The source follows `app_icon`, which only the recipe knows, so
        # the tool has no default that could fall behind it.
        with tempfile.TemporaryDirectory() as scratch, self.assertRaises(SystemExit):
            icon.main(["--out", scratch])


@unittest.skipIf(shutil.which("rsvg-convert") is None, "rsvg-convert is not installed")
class RenderTest(unittest.TestCase):
    def test_the_tool_writes_the_theme_layout(self):
        with tempfile.TemporaryDirectory() as scratch:
            out = pathlib.Path(scratch)
            self.assertEqual(
                icon.main(["--source", str(app_icon_source()), "--out", str(out)]), 0
            )
            self.assertTrue((out / "scalable/apps/app.torchsnap.svg").is_file())
            for size in icon.SIZES:
                width, height, _ = read_rgba(out / f"{size}x{size}/apps/app.torchsnap.png")
                self.assertEqual((width, height), (size, size))
            _, _, rows = read_rgba(out / "256x256/apps/app.torchsnap.png")
            self.assertEqual(alpha_at(rows, 0, 0), 0)
            self.assertEqual(alpha_at(rows, 128, 128), 255)


if __name__ == "__main__":
    unittest.main()
