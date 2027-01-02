#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Opens and closes a Torchsnap window again and again and notes when its graphics memory goes and who frees its layer.

Usage: measure-closes.py <checkout> <label> <instances> <closes> settings|update

Runs on macOS in a session at the screen, with a release bundle (`just bundle`) in <checkout> that was built with
layer-probe.patch. Stuck means IOSurface above 0 at 12 s after the close. Instances run one after the other, and nothing
else may load the machine, as load hides the fault. Each instance has a throw-away profile."""
import importlib.machinery, importlib.util, os, re, subprocess, sys, time
sys.dont_write_bytecode = True
ROOT = os.path.abspath(sys.argv[1])
def load(name):
    loader = importlib.machinery.SourceFileLoader(name.replace("-", "_"), f"{ROOT}/tools/{name}")
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader)); loader.exec_module(mod); return mod
bench = load("bench-speed")
APP = f"{ROOT}/target/bundle/Torchsnap.app/Contents/MacOS/torchsnap"

class Warm(bench.Instance):
    """Starts once to fill the compile cache, then again on the same profile, which is what gets measured."""
    def start_warm(self, settings=None, first_s=20, settle_s=10):
        bench.PROFILE_SETTINGS.update(settings or {})
        self.start(); control = bench.Control(self.socket); bench.wait_for_control(control, self, 60)
        time.sleep(first_s)
        self.proc.terminate(); self.proc.wait(timeout=20)
        env = dict(os.environ, TORCHSNAP_PROFILE_DIR=self.profile, TORCHSNAP_TEST_INSTANCE="1")
        with open(self.log_path, "wb") as log:
            self.proc = subprocess.Popen([APP], env=env, stdout=log, stderr=subprocess.STDOUT)
        control = bench.Control(self.socket); bench.wait_for_control(control, self, 60)
        time.sleep(settle_s)
        return control

label, instances, closes, mode = sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
os.environ["TS_PROBE"] = "1"

def memory(pid):
    out = subprocess.run(["footprint", "-f", "bytes", "-p", str(pid)], capture_output=True, text=True).stdout
    if "Footprint:" not in out: sys.exit(f"footprint gave nothing for {pid}: {out[:200]}")
    return sum(int(m.group(1)) for m in re.finditer(r"^\s*(\d+) B\s+.*\bIOSurface\s*$", out, re.M)) / 1e6

def probes(path):
    """Each freed layer: time, whether on the main thread, the stack's function names."""
    with open(path, errors="replace") as file: text = file.read()
    for m in re.finditer(r"PROBE freed \S+ at ([\d.]+) main=(\w+)\n(.*?)PROBE end", text, re.S):
        names = [" ".join(line.split()[3:])[:110] for line in m.group(3).splitlines() if len(line.split()) > 3]
        yield float(m.group(1)), m.group(2) == "true", names

def run(instance, pid, log, open_window, close_window):
    rows = []
    for n in range(closes):
        before = memory(pid); open_window(); time.sleep(4); opened = memory(pid)
        known = len(list(probes(log))); close_window(); wall, t0 = time.time(), time.monotonic()
        held = None
        while True:
            held = memory(pid); t = time.monotonic() - t0
            if held == 0 or t >= 12: break
            time.sleep(0.4)
        freed = [(at - wall, main, names) for at, main, names in list(probes(log))[known:]]
        rows.append((held > 0, freed))
        who = "; ".join(f"layer freed +{at:.2f} s on {'main' if main else 'WORKER'}" for at, main, _ in freed) or "layer not freed"
        print(f"{label} {instance}.{n+1} {'STUCK' if held > 0 else 'ok   '} before {before:.1f} open {opened:.1f} end {held:.1f} after {t:.1f} s; {who}", flush=True)
    return rows

rows = []
for i in range(1, instances + 1):
    inst = Warm(APP)
    try:
        c = inst.start_warm()
        try: c.call("dismiss")
        except bench.ControlError: pass
        time.sleep(1)
        rows += run(i, inst.proc.pid, inst.log_path, lambda: c.call("window.open", {"id": mode}), lambda: c.call("window.close", {"id": mode}))
    finally: inst.stop()
print(f"{label}: stuck {sum(stuck for stuck, _ in rows)} of {len(rows)}")
shapes = {}
for stuck, freed in rows:
    for at, main, names in freed: shapes.setdefault((main, tuple(names)), []).append(at)
for (main, names), times in sorted(shapes.items(), key=lambda item: -len(item[1]))[:4]:
    print(f"\n{len(times)} layers freed on {'the main thread' if main else 'a WORKER'}, +{min(times):.2f} to +{max(times):.2f} s:")
    for name in names[:30]: print("   ", name)
