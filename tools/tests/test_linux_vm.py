# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/linux-vm: the pure parts of the QMP client (key and text
# translation, message building, the exchange with a fake QMP server over a
# unix socket) and the argument checks of the `vm` entry script, which run
# before anything touches QEMU or the VM directory.

import json
import os
import pathlib
import socket
import subprocess
import tempfile
import threading
import unittest
import xml.etree.ElementTree as ET

from support import load_tool

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
QMP = REPO / "tools/linux-vm/qmp"
VM = REPO / "tools/linux-vm/vm"


qmp = load_tool("linux-vm/qmp")


def qcodes(keys):
    return [key["data"] for key in keys]


class KeyComboCase(unittest.TestCase):
    def test_single_key(self):
        self.assertEqual(qcodes(qmp.key_combo("a")), ["a"])

    def test_modifiers_come_first_in_the_order_given(self):
        self.assertEqual(qcodes(qmp.key_combo("ctrl+alt+t")), ["ctrl", "alt", "t"])

    def test_names_are_case_insensitive(self):
        self.assertEqual(qcodes(qmp.key_combo("Ctrl+Return")), ["ctrl", "ret"])

    def test_aliases_map_to_qemu_qcodes(self):
        self.assertEqual(qcodes(qmp.key_combo("super+enter")), ["meta_l", "ret"])
        self.assertEqual(qcodes(qmp.key_combo("escape")), ["esc"])
        self.assertEqual(qcodes(qmp.key_combo("space")), ["spc"])

    def test_every_key_is_a_qcode_object(self):
        self.assertEqual(qmp.key_combo("f5"), [{"type": "qcode", "data": "f5"}])

    def test_unknown_key_is_refused(self):
        with self.assertRaises(qmp.UsageError):
            qmp.key_combo("ctrl+bogus")

    def test_empty_combo_is_refused(self):
        with self.assertRaises(qmp.UsageError):
            qmp.key_combo("")
        with self.assertRaises(qmp.UsageError):
            qmp.key_combo("ctrl+")


class TypeTextCase(unittest.TestCase):
    def test_lowercase_letter_is_one_key(self):
        self.assertEqual(qmp.text_to_strokes("a"), [["a"]])

    def test_uppercase_letter_holds_shift(self):
        self.assertEqual(qmp.text_to_strokes("A"), [["shift", "a"]])

    def test_digits_and_space(self):
        self.assertEqual(qmp.text_to_strokes("1 "), [["1"], ["spc"]])

    def test_shifted_punctuation(self):
        self.assertEqual(qmp.text_to_strokes("!"), [["shift", "1"]])
        self.assertEqual(qmp.text_to_strokes("_"), [["shift", "minus"]])
        self.assertEqual(qmp.text_to_strokes(":"), [["shift", "semicolon"]])

    def test_plain_punctuation(self):
        self.assertEqual(qmp.text_to_strokes("/"), [["slash"]])
        self.assertEqual(qmp.text_to_strokes("."), [["dot"]])

    def test_newline_is_return_and_tab_is_tab(self):
        self.assertEqual(qmp.text_to_strokes("\n\t"), [["ret"], ["tab"]])

    def test_every_printable_ascii_character_has_a_stroke(self):
        for code in range(0x20, 0x7F):
            self.assertEqual(len(qmp.text_to_strokes(chr(code))), 1, chr(code))

    def test_non_ascii_is_refused(self):
        with self.assertRaises(qmp.UsageError):
            qmp.text_to_strokes("ä")


class MessageCase(unittest.TestCase):
    def test_send_key_holds_all_keys_of_a_stroke(self):
        message = qmp.send_key_command(["shift", "a"])
        self.assertEqual(message["execute"], "send-key")
        self.assertEqual(
            message["arguments"]["keys"],
            [{"type": "qcode", "data": "shift"}, {"type": "qcode", "data": "a"}],
        )

    def test_key_down_presses_the_keys_in_the_order_written(self):
        events = qmp.key_events("alt+tab", down=True)
        self.assertEqual(
            events,
            [
                {"type": "key", "data": {"down": True, "key": {"type": "qcode", "data": "alt"}}},
                {"type": "key", "data": {"down": True, "key": {"type": "qcode", "data": "tab"}}},
            ],
        )

    def test_key_up_releases_the_keys_in_reverse_order(self):
        events = qmp.key_events("alt+tab", down=False)
        self.assertEqual([e["data"]["key"]["data"] for e in events], ["tab", "alt"])
        self.assertEqual([e["data"]["down"] for e in events], [False, False])

    def test_key_events_refuse_an_unknown_key(self):
        with self.assertRaises(qmp.UsageError):
            qmp.key_events("alt+bogus", down=True)

    def test_screendump_asks_for_png(self):
        message = qmp.screendump_command("/tmp/x.png")
        self.assertEqual(
            message,
            {"execute": "screendump", "arguments": {"filename": "/tmp/x.png", "format": "png"}},
        )

    def test_pointer_position_is_scaled_to_the_tablet_range(self):
        move = qmp.click_steps(0, 0, "left", 1920, 1080)[0]
        self.assertEqual(move[0]["data"], {"axis": "x", "value": 0})
        self.assertEqual(move[1]["data"], {"axis": "y", "value": 0})
        move = qmp.click_steps(1919, 1079, "left", 1920, 1080)[0]
        self.assertEqual(move[0]["data"]["value"], 32767)
        self.assertEqual(move[1]["data"]["value"], 32767)

    def test_click_moves_then_presses_then_releases_in_separate_steps(self):
        # GNOME takes a press and a release in one batch for no click.
        move, press, release = qmp.click_steps(960, 540, "right", 1920, 1080)
        self.assertEqual([event["type"] for event in move], ["abs", "abs"])
        self.assertEqual(press, [{"type": "btn", "data": {"down": True, "button": "right"}}])
        self.assertEqual(release, [{"type": "btn", "data": {"down": False, "button": "right"}}])

    def test_click_outside_the_screen_is_refused(self):
        with self.assertRaises(qmp.UsageError):
            qmp.click_steps(1920, 0, "left", 1920, 1080)
        with self.assertRaises(qmp.UsageError):
            qmp.click_steps(-1, 0, "left", 1920, 1080)

    def test_unknown_button_is_refused(self):
        with self.assertRaises(qmp.UsageError):
            qmp.click_steps(1, 1, "thumb", 1920, 1080)

    def test_png_size_reads_the_header(self):
        # Signature, then the IHDR chunk: length, type, width, height.
        header = b"\x89PNG\r\n\x1a\n" + b"\x00\x00\x00\x0dIHDR"
        header += (2080).to_bytes(4, "big") + (1335).to_bytes(4, "big")
        self.assertEqual(qmp.png_size(header + b"\x08\x06\x00\x00\x00"), (2080, 1335))

    def test_png_size_refuses_other_data(self):
        with self.assertRaises(qmp.QmpError):
            qmp.png_size(b"P6\n1920 1080\n255\n")
        with self.assertRaises(qmp.QmpError):
            qmp.png_size(b"\x89PNG\r\n\x1a\n")


class FakeQmpServer:
    """Speaks the QMP handshake, then answers each command from `replies`."""

    def __init__(self, path, replies):
        self.received = []
        self.replies = list(replies)
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(path)
        self.listener.listen(1)
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        conn, _ = self.listener.accept()
        with conn, conn.makefile("rw") as stream:
            stream.write(json.dumps({"QMP": {"version": {}, "capabilities": []}}) + "\n")
            stream.flush()
            for line in stream:
                message = json.loads(line)
                self.received.append(message)
                if message["execute"] == "qmp_capabilities":
                    stream.write(json.dumps({"return": {}}) + "\n")
                else:
                    # An event in front of the reply, as QEMU sends them at any time.
                    stream.write(json.dumps({"event": "RTC_CHANGE", "data": {}}) + "\n")
                    stream.write(json.dumps(self.replies.pop(0)) + "\n")
                stream.flush()
        self.listener.close()


class ClientCase(unittest.TestCase):
    def setUp(self):
        self._dir = tempfile.TemporaryDirectory()
        self.addCleanup(self._dir.cleanup)
        self.path = os.path.join(self._dir.name, "qmp.sock")

    def test_commands_follow_the_capabilities_handshake(self):
        server = FakeQmpServer(self.path, [{"return": {}}])
        with qmp.Client(self.path) as client:
            client.execute({"execute": "stop"})
        server.thread.join(5)
        self.assertEqual([m["execute"] for m in server.received], ["qmp_capabilities", "stop"])

    def test_events_before_the_reply_are_skipped(self):
        server = FakeQmpServer(self.path, [{"return": {"status": "running"}}])
        with qmp.Client(self.path) as client:
            result = client.execute({"execute": "query-status"})
        server.thread.join(5)
        self.assertEqual(result, {"status": "running"})

    def test_error_reply_raises_with_the_description(self):
        server = FakeQmpServer(
            self.path, [{"error": {"class": "GenericError", "desc": "no such file"}}]
        )
        with qmp.Client(self.path) as client:
            with self.assertRaisesRegex(qmp.QmpError, "no such file"):
                client.execute({"execute": "screendump"})
        server.thread.join(5)

    def test_missing_socket_is_a_qmp_error(self):
        with self.assertRaisesRegex(qmp.QmpError, "not running"):
            qmp.Client(self.path).__enter__()


class VmScriptCase(unittest.TestCase):
    def run_vm(self, *args, vm_dir="/nonexistent-vm-dir", path=None):
        env = dict(os.environ, TORCHSNAP_VM_DIR=vm_dir or "")
        if vm_dir is None:
            del env["TORCHSNAP_VM_DIR"]
        if path is not None:
            env["PATH"] = f"{path}{os.pathsep}{env['PATH']}"
        return subprocess.run(
            [str(VM), *args], capture_output=True, text=True, env=env, check=False
        )

    def test_commands_that_need_the_vm_folder_say_to_set_it(self):
        calls = (
            ("build", "gnome"),
            ("start",),
            ("stop",),
            ("status",),
            ("reset",),
            ("ssh",),
            ("copy-in", "file"),
            ("screenshot", "shot.png"),
            ("key", "a"),
            ("keydown", "a"),
            ("keyup", "a"),
            ("type", "a"),
            ("click", "1", "1"),
        )
        with tempfile.TemporaryDirectory() as stubs:
            # Should the script go on after all, it meets these in place of
            # the programs that would reach a running VM or remove files.
            for tool in ("python3", "qemu-img", "qemu-system-x86_64", "rm", "scp", "ssh"):
                stub = pathlib.Path(stubs, tool)
                stub.write_text("#!/bin/sh\nexit 97\n")
                stub.chmod(0o755)
            for vm_dir in (None, ""):
                for call in calls:
                    with self.subTest(call=call, vm_dir=vm_dir):
                        result = self.run_vm(*call, vm_dir=vm_dir, path=stubs)
                        self.assertEqual(result.returncode, 1)
                        self.assertEqual(
                            result.stderr,
                            "vm: set TORCHSNAP_VM_DIR to the folder the VMs live in\n",
                        )

    def test_help_needs_no_vm_folder(self):
        result = self.run_vm("help", vm_dir=None)
        self.assertEqual(result.returncode, 0)
        self.assertIn("build <desktop>", result.stdout)

    def test_no_arguments_prints_usage_and_fails(self):
        result = self.run_vm()
        self.assertEqual(result.returncode, 2)
        self.assertIn("Usage:", result.stderr)

    def test_help_prints_usage_and_succeeds(self):
        result = self.run_vm("help")
        self.assertEqual(result.returncode, 0)
        self.assertIn("build <desktop>", result.stdout)

    def test_unknown_subcommand_fails(self):
        result = self.run_vm("frobnicate")
        self.assertEqual(result.returncode, 2)
        self.assertIn("unknown subcommand", result.stderr)

    def test_unknown_desktop_fails_before_touching_anything(self):
        result = self.run_vm("build", "windowmaker")
        self.assertEqual(result.returncode, 2)
        self.assertIn("unknown desktop", result.stderr)

    def test_every_desktop_with_a_kickstart_part_is_known(self):
        for desktop in ("gnome", "xfce", "kde", "mate", "cinnamon"):
            with self.subTest(desktop=desktop):
                result = self.run_vm("start", desktop)
                self.assertNotIn("unknown desktop", result.stderr)
                self.assertIn(f"no image for {desktop}", result.stderr)

    def test_build_needs_a_desktop(self):
        result = self.run_vm("build")
        self.assertEqual(result.returncode, 2)

    def test_screenshot_needs_a_file_name(self):
        result = self.run_vm("screenshot")
        self.assertEqual(result.returncode, 2)

    def test_keydown_and_keyup_need_a_combo(self):
        for subcommand in ("keydown", "keyup"):
            with self.subTest(subcommand=subcommand):
                self.assertEqual(self.run_vm(subcommand).returncode, 2)

    def test_click_needs_numeric_coordinates(self):
        result = self.run_vm("click", "left", "top")
        self.assertEqual(result.returncode, 2)


class XfceKickstartCase(unittest.TestCase):
    """The power settings the XFCE kickstart part writes for xfce4-power-manager."""

    def power_manager_properties(self):
        kickstart = (REPO / "tools/linux-vm/kickstart/desktop-xfce.ks").read_text()
        start = kickstart.index("xfce4-power-manager.xml <<'XML'\n")
        body = kickstart[kickstart.index("\n", start) + 1 :]
        channel = ET.fromstring(body[: body.index("\nXML\n")])
        return {
            prop.get("name"): prop.get("value")
            for prop in channel.iter("property")
            if prop.get("value") is not None
        }

    def test_the_guest_never_sleeps_on_inactivity(self):
        # xfce4-power-manager reads `inactivity-on-ac` as minutes and
        # treats only 0 as "never" (xfpm-manager.c of 4.20.0).
        self.assertEqual(self.power_manager_properties()["inactivity-on-ac"], "0")


if __name__ == "__main__":
    unittest.main()
