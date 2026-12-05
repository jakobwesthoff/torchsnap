# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/png-check and the --check-pixels option of
# tools/bench-memory-windows. The PNGs are built here and the app is a
# stub script, so no Torchsnap build has to run.

import importlib.machinery
import importlib.util
import json
import os
import shutil
import socketserver
import pathlib
import stat
import struct
import subprocess
import tempfile
import unittest
import zlib

TOOLS = pathlib.Path(__file__).resolve().parent.parent
loader = importlib.machinery.SourceFileLoader("png_check", str(TOOLS / "png-check"))
spec = importlib.util.spec_from_loader("png_check", loader)
png_check = importlib.util.module_from_spec(spec)
loader.exec_module(png_check)


def chunk(kind, body):
    crc = zlib.crc32(kind + body) & 0xFFFFFFFF
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", crc)


def make_png(width, height, colour, pixels, filter_kind=0, depth=8, interlace=0):
    """PNG whose pixel (x, y) is `pixels(x, y)`, as bytes of the colour type.

    With a non-zero filter_kind every row is stored filtered that way,
    so the decoder's unfiltering is exercised against a real encoder.
    """
    bpp = png_check.CHANNELS[colour]
    stride = width * bpp
    prev = bytes(stride)
    raw = b""
    for y in range(height):
        row = b"".join(pixels(x, y) for x in range(width))
        out = bytearray()
        for i in range(stride):
            left = row[i - bpp] if i >= bpp else 0
            upleft = prev[i - bpp] if i >= bpp else 0
            predictor = {
                0: 0,
                1: left,
                2: prev[i],
                3: (left + prev[i]) >> 1,
                4: png_check.paeth(left, prev[i], upleft),
            }[filter_kind]
            out.append((row[i] - predictor) & 255)
        raw += bytes([filter_kind]) + bytes(out)
        prev = row
    header = struct.pack(">IIBBBBB", width, height, depth, colour, 0, 0, interlace)
    return (
        png_check.SIGNATURE
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def gradient(x, y):
    return bytes([x * 30 % 256, y * 50 % 256, (x + y) * 7 % 256, 255])


def flat(x, y):
    return bytes([20, 30, 40, 255])


def flat_with_dot(x, y):
    return bytes([255, 255, 255, 255]) if (x, y) == (3, 2) else flat(x, y)


class PngCheckTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def write(self, data, name="shot.png"):
        path = os.path.join(self.dir.name, name)
        with open(path, "wb") as handle:
            handle.write(data)
        return path

    def assert_rejected(self, data, fragment):
        with self.assertRaises(png_check.PngError) as caught:
            png_check.check(self.write(data))
        self.assertIn(fragment, str(caught.exception))

    def test_varied_image_passes(self):
        png_check.check(self.write(make_png(8, 6, 6, gradient)))

    def test_every_row_filter_decodes(self):
        for kind in range(5):
            with self.subTest(filter=kind):
                png_check.check(self.write(make_png(8, 6, 6, gradient, kind)))
                self.assert_rejected(make_png(8, 6, 6, flat, kind), "one colour")

    def test_single_odd_pixel_counts_as_content(self):
        png_check.check(self.write(make_png(8, 6, 6, flat_with_dot)))

    def test_uniform_rgba_fails(self):
        self.assert_rejected(make_png(8, 6, 6, flat), "one colour")

    def test_fully_transparent_fails(self):
        self.assert_rejected(make_png(4, 4, 6, lambda x, y: bytes(4)), "one colour")

    def test_grey_and_rgb_color_types(self):
        png_check.check(self.write(make_png(5, 5, 0, lambda x, y: bytes([x * 40]))))
        self.assert_rejected(make_png(5, 5, 0, lambda x, y: bytes([9])), "one colour")
        png_check.check(self.write(make_png(5, 5, 2, lambda x, y: gradient(x, y)[:3])))

    def test_one_pixel_image_is_uniform(self):
        self.assert_rejected(make_png(1, 1, 6, flat), "one colour")

    def test_zero_sized_image_fails(self):
        self.assert_rejected(make_png(0, 0, 6, flat), "no pixels")

    def test_empty_file_fails(self):
        self.assert_rejected(b"", "empty")

    def test_missing_file_fails(self):
        with self.assertRaises(png_check.PngError) as caught:
            png_check.check(os.path.join(self.dir.name, "absent.png"))
        self.assertIn("cannot read", str(caught.exception))

    def test_garbage_fails(self):
        self.assert_rejected(b"definitely not a png", "not a PNG")

    def test_truncated_pixel_data_fails(self):
        data = make_png(8, 6, 6, gradient)
        self.assert_rejected(data[: len(data) // 2], "truncated")

    def test_unsupported_depth_and_interlace_fail(self):
        self.assert_rejected(make_png(4, 4, 6, gradient, depth=16), "unsupported")
        self.assert_rejected(make_png(4, 4, 6, gradient, interlace=1), "unsupported")

    def test_cli_exit_status(self):
        good = self.write(make_png(8, 6, 6, gradient), "good.png")
        bad = self.write(make_png(8, 6, 6, flat), "bad.png")
        tool = str(TOOLS / "png-check")
        ok = subprocess.run(["python3", "-I", tool, good], capture_output=True)
        self.assertEqual(ok.returncode, 0)
        fail = subprocess.run(["python3", "-I", tool, bad], capture_output=True, text=True)
        self.assertEqual(fail.returncode, 1)
        self.assertIn("one colour", fail.stderr)
        usage = subprocess.run(["python3", "-I", tool], capture_output=True)
        self.assertEqual(usage.returncode, 2)


# A stand-in for the app: serves the control socket where the script
# looks for it and answers window.screenshot with the PNG the test picked
# through STUB_SHOT (good, flat, empty or error).
STUB_APP = r"""#!/usr/bin/env python3
import json, os, socketserver, subprocess, sys
sys.path.insert(0, os.environ["STUB_TESTS_DIR"])
import test_png_check as t

profile = os.environ["TORCHSNAP_PROFILE_DIR"]
h = 2166136261
for b in profile.encode():
    h = ((h ^ b) * 16777619) & 0xFFFFFFFF
user_temp = subprocess.check_output(["getconf", "DARWIN_USER_TEMP_DIR"], text=True).strip()
sockdir = "%sts-%08x" % (user_temp, h)
os.makedirs(sockdir, exist_ok=True)
sock = sockdir + "/control.sock"
if os.path.exists(sock):
    os.remove(sock)

class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        req = json.loads(self.rfile.readline())
        method, params = req["method"], req["params"]
        result = {}
        if method == "status":
            result = {"ready": True}
        if method == "window.screenshot":
            mode = os.environ["STUB_SHOT"]
            if mode == "error":
                reply = {"jsonrpc": "2.0", "id": 1, "error": {"code": -1, "message": "window-screenshot feature missing"}}
                self.wfile.write((json.dumps(reply) + "\n").encode())
                return
            data = {
                "good": lambda: t.make_png(8, 6, 6, t.gradient),
                "flat": lambda: t.make_png(8, 6, 6, t.flat),
                "empty": lambda: b"",
            }[mode]()
            open(params["path"], "wb").write(data)
            result = {"path": params["path"]}
        self.wfile.write((json.dumps({"jsonrpc": "2.0", "id": 1, "result": result}) + "\n").encode())

class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True

Server(sock, Handler).serve_forever()
"""

STUB_MEMSNAP = """#!/usr/bin/env bash
while [[ $# -gt 0 ]]; do
    [[ "$1" == "-o" ]] && out="$2"
    shift
done
echo '{"processes":[{"auxiliary":{"phys_footprint":104857600}}]}' >>"$out"
"""


@unittest.skipUnless(
    shutil.which("socat") and shutil.which("jq") and shutil.which("footprint"),
    "needs socat, jq and footprint",
)
class BenchMemoryWindowsPixelsTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        # The script finds memsnap, png-check and test-instance-socket next to itself.
        self.tools = pathlib.Path(self.dir.name) / "tools"
        self.tools.mkdir()
        for name in ("bench-memory-windows", "png-check", "test-instance-socket"):
            shutil.copy(TOOLS / name, self.tools / name)
        memsnap = self.tools / "memsnap"
        memsnap.write_text(STUB_MEMSNAP)
        memsnap.chmod(memsnap.stat().st_mode | stat.S_IXUSR)
        self.app = pathlib.Path(self.dir.name) / "app"
        self.app.write_text(STUB_APP)
        self.app.chmod(self.app.stat().st_mode | stat.S_IXUSR)
        self.out = pathlib.Path(self.dir.name) / "report.tsv"

    def run_script(self, shot, *extra):
        env = dict(
            os.environ,
            STUB_SHOT=shot,
            STUB_TESTS_DIR=str(pathlib.Path(__file__).resolve().parent),
        )
        return subprocess.run(
            [
                str(self.tools / "bench-memory-windows"),
                "--app", str(self.app),
                "--out", str(self.out),
                "--only", "welcome",
                "--settle", "0",
                *extra,
            ],
            env=env,
            capture_output=True,
            text=True,
            timeout=120,
        )

    def test_painted_window_passes(self):
        result = self.run_script("good", "--check-pixels")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("welcome\topen pixels\tok", self.out.read_text())

    def test_blank_window_fails_the_scenario(self):
        result = self.run_script("flat", "--check-pixels")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("one colour", result.stderr)
        self.assertIn("shows nothing on screen", result.stderr)
        self.assertNotIn("closed", self.out.read_text())

    def test_empty_png_fails_the_scenario(self):
        result = self.run_script("empty", "--check-pixels")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("file is empty", result.stderr)

    def test_screenshot_error_fails_the_scenario(self):
        result = self.run_script("error", "--check-pixels")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("window.screenshot failed", result.stderr)

    def test_without_the_option_no_screenshot_is_taken(self):
        result = self.run_script("flat")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("pixels", self.out.read_text())


if __name__ == "__main__":
    unittest.main()
