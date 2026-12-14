# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/draw-crates, which writes the DOT source of the crate
# picture in docs/development.md.

import importlib.machinery
import importlib.util
import pathlib
import tomllib
import unittest

TOOLS = pathlib.Path(__file__).resolve().parent.parent
REPO = TOOLS.parent
loader = importlib.machinery.SourceFileLoader("draw_crates", str(TOOLS / "draw-crates"))
spec = importlib.util.spec_from_loader("draw_crates", loader)
draw_crates = importlib.util.module_from_spec(spec)
loader.exec_module(draw_crates)


class DrawCratesTest(unittest.TestCase):
    def test_every_member_of_the_root_workspace_has_a_group_and_a_line(self):
        # Without an entry a new crate is drawn in the wrong group and
        # without a line under its name.
        members = tomllib.loads((REPO / "Cargo.toml").read_text())["workspace"]["members"]
        for member in members:
            manifest = tomllib.loads((REPO / member / "Cargo.toml").read_text())
            with self.subTest(member=member):
                self.assertIn(manifest["package"]["name"], draw_crates.CRATES)

    def test_every_crate_is_in_a_band_the_picture_draws(self):
        # A crate in a band without a row in BANDS would be laid out but
        # have no band behind it.
        bands = {key for key, *_rest in draw_crates.BANDS}
        for name, (band, _line) in draw_crates.CRATES.items():
            with self.subTest(crate=name):
                self.assertIn(band, bands)

    def test_reduce_drops_the_edges_a_longer_path_implies(self):
        edges = [("a", "b"), ("a", "c"), ("a", "d"), ("b", "c"), ("c", "d")]
        self.assertEqual(draw_crates.reduce(edges), [("a", "b"), ("b", "c"), ("c", "d")])

    def test_reduce_keeps_the_edges_no_other_path_implies(self):
        edges = [("a", "b"), ("a", "c"), ("b", "d")]
        self.assertEqual(draw_crates.reduce(edges), edges)


if __name__ == "__main__":
    unittest.main()
