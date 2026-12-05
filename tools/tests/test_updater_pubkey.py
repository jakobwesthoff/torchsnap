# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# `packaging/updater/pubkey.txt` is the key the GPUI updater compiles in
# (`include_str!` in `crates/torchsnap-core/src/updates/engine.rs`).
# While the Tauri app still ships, its `plugins.updater.pubkey` in
# `src-tauri/tauri.conf.json` must be the same key, byte for byte, or
# one of the two apps rejects every release.

import base64
import json
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PUBKEY_FILE = ROOT / "packaging" / "updater" / "pubkey.txt"
TAURI_CONF = ROOT / "src-tauri" / "tauri.conf.json"


class UpdaterPubkeyTest(unittest.TestCase):
    def test_pubkey_file_equals_the_tauri_config_key(self):
        if not TAURI_CONF.exists():
            self.skipTest("src-tauri is gone; nothing to compare against")
        config = json.loads(TAURI_CONF.read_text(encoding="utf-8"))
        self.assertEqual(
            PUBKEY_FILE.read_bytes(),
            config["plugins"]["updater"]["pubkey"].encode("utf-8"),
        )

    def test_pubkey_file_names_the_release_key(self):
        decoded = base64.b64decode(PUBKEY_FILE.read_bytes(), validate=True)
        first_line = decoded.decode("utf-8").splitlines()[0]
        self.assertEqual(first_line, "untrusted comment: minisign public key: 98AE138837DF1AC")


if __name__ == "__main__":
    unittest.main()
