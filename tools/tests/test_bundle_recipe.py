# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The pack recipe of just/bundle.just writes the file that the bundle
# manifest reads.

import pathlib
import re
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
RECIPE = (REPO / "just/bundle.just").read_text()


class BundleRecipeTest(unittest.TestCase):
    def test_the_pack_recipe_writes_where_the_manifest_reads(self):
        manifest = (REPO / "packaging/macos/resources.manifest").read_text()
        path = re.search(r'MASCOT_PACK := "([^"]+)"', RECIPE).group(1)
        self.assertIn(f"{path} mascots.pack", manifest)


if __name__ == "__main__":
    unittest.main()
