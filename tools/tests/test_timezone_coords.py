# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/generate-timezone-coords. zone.tab lines are written
# here, so no test depends on the zone.tab of the machine.

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "generate-timezone-coords"

# Degrees and minutes, degrees minutes and seconds, a whole degree
# (the JSON must print 35, not 35.0, as the committed file does), a
# southern and a western position, and lines the tool has to skip.
ZONE_TAB = (
    "# comment line\n"
    "\n"
    "DE\t+5230+01322\tEurope/Berlin\tmost of Germany\n"
    "ZA\t-2615+02800\tAfrica/Johannesburg\n"
    "MW\t-1547+03500\tAfrica/Blantyre\n"
    "US\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\n"
    "XX\tbroken\n"
)


def generate(text):
    with tempfile.TemporaryDirectory() as tmp:
        path = pathlib.Path(tmp) / "zone.tab"
        path.write_text(text)
        return subprocess.run([sys.executable, "-I", str(TOOL), str(path)],
                              capture_output=True, text=True)


class TimezoneCoordsTest(unittest.TestCase):
    def test_converts_degrees_and_minutes_to_three_decimals(self):
        coords = json.loads(generate(ZONE_TAB).stdout)
        self.assertEqual(coords["Europe/Berlin"], [52.5, 13.367])

    def test_converts_seconds_and_signs(self):
        coords = json.loads(generate(ZONE_TAB).stdout)
        self.assertEqual(coords["America/New_York"], [40.714, -74.006])
        self.assertEqual(coords["Africa/Johannesburg"], [-26.25, 28.0])

    def test_skips_comments_blank_and_short_lines(self):
        coords = json.loads(generate(ZONE_TAB).stdout)
        self.assertEqual(sorted(coords), ["Africa/Blantyre", "Africa/Johannesburg",
                                          "America/New_York", "Europe/Berlin"])

    def test_output_matches_the_committed_format(self):
        # Two-space indent, one number per line, keys sorted, whole
        # numbers without a decimal point.
        out = generate(ZONE_TAB).stdout
        self.assertIn('  "Africa/Johannesburg": [\n    -26.25,\n    28\n  ],\n', out)
        self.assertLess(out.index("Africa/Blantyre"), out.index("Europe/Berlin"))

    def test_rounds_to_three_decimals(self):
        # 30 arc seconds are 0.008333 degrees.
        out = generate("AA\t+000030+0000030\tZone/Round\n")
        self.assertEqual(json.loads(out.stdout)["Zone/Round"], [0.008, 0.008])

    def test_missing_argument_prints_the_usage(self):
        result = subprocess.run([sys.executable, "-I", str(TOOL)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Usage", result.stderr)

    def test_the_tool_needs_no_bun(self):
        self.assertNotIn("bun", TOOL.read_text().splitlines()[0])


if __name__ == "__main__":
    unittest.main()
