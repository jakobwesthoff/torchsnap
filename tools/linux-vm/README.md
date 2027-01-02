# Linux test VM

A KVM virtual machine with a full Fedora desktop, installed by a
kickstart file, driven by plain QEMU. It answers one question: does
Torchsnap render and behave correctly in a real Linux desktop session. It
says nothing about speed, since the guest renders with software Vulkan
(lavapipe).

The machine can run one of these desktops:

| Name | Desktop | Session | Logged in by |
|---|---|---|---|
| `gnome` | GNOME | Wayland | gdm |
| `kde` | KDE Plasma | Wayland | sddm |
| `xfce` | XFCE | X11 | lightdm |
| `mate` | MATE | X11 | lightdm |
| `cinnamon` | Cinnamon | X11 | lightdm |

A further desktop needs a `kickstart/desktop-<name>.ks`, an entry in
`implemented_desktops` and one in `session_process` in
`tools/linux-vm/vm`. Fedora 45 has no GNOME X11 session (its repositories
lack `gnome-session-xsession`).

## Files

| Path | Role |
|---|---|
| `tools/linux-vm/vm` | Entry script (bash) |
| `tools/linux-vm/qmp` | QMP client for screenshots, keys, text and clicks (Python, run with `python3 -I`) |
| `tools/linux-vm/kickstart/base.ks` | Kickstart part shared by all desktops: disk, account, SSH, no updates |
| `tools/linux-vm/kickstart/desktop-gnome.ks` | Kickstart part for GNOME: packages, gdm autologin, dconf defaults |
| `tools/linux-vm/kickstart/desktop-xfce.ks` | Kickstart part for XFCE: packages, lightdm autologin, power defaults |
| `tools/linux-vm/kickstart/desktop-kde.ks` | Kickstart part for KDE Plasma: packages, sddm autologin, lock and power defaults |
| `tools/linux-vm/kickstart/desktop-mate.ks` | Kickstart part for MATE: packages, lightdm autologin, lock and power defaults |
| `tools/linux-vm/kickstart/desktop-cinnamon.ks` | Kickstart part for Cinnamon: packages, lightdm autologin, lock and power defaults |
| `tools/tests/test_linux_vm.py` | Tests of the QMP message building and the argument checks |

## The VM folder

The script keeps everything it creates in one folder that you choose.
Before the first command, set `TORCHSNAP_VM_DIR` to that folder, best in
your shell's profile:

```
export TORCHSNAP_VM_DIR=~/torchsnap-vms
```

The script fills it with `iso/`, the SSH key `id_ed25519`, `run/` for the
pid file and QMP socket, and one directory per desktop with `disk.qcow2`
and `vars.fd` (UEFI variables). The desktop images are large, so pick a
disk with room for them.

## Host packages

`qemu-system-x86-core` and `qemu-img` (already there),
`qemu-device-display-virtio-vga` and its dependency
`qemu-device-display-virtio-gpu`. VNC is part of the core package. UEFI
firmware comes from `edk2-ovmf`, which was already installed. The
script also uses `gpg`, `curl`, `mkfs.vfat` and `mcopy` (dosfstools,
mtools), all present.

## Build

```
tools/linux-vm/vm build gnome
```

The command

1. downloads the Fedora netinstall ISO of the host's release (read from
   `/etc/os-release`) into `iso/`, once. It verifies the signature of the
   checksum file against the Fedora release key from `fedora-gpg-keys`
   and the ISO against the checksum.
2. renders `base.ks` plus `desktop-gnome.ks` with the release and a
   fresh SSH public key, and puts the result on a small disk labelled
   `OEMDRV`, which Anaconda reads without a boot parameter.
3. runs the installer headless in QEMU. The packages come from the
   Fedora mirrors, about 2 GiB. The run takes 10 to 20 minutes.
4. boots the new system once, waits for the autologin session, shuts it
   down and takes the internal snapshot `clean`.

To rebuild, delete `$TORCHSNAP_VM_DIR/gnome` and run the build again. The
ISO stays.

## Start, stop, reset

```
tools/linux-vm/vm start        # boots and waits for the GNOME session
tools/linux-vm/vm status
tools/linux-vm/vm stop         # clean shutdown, over `systemctl poweroff`
tools/linux-vm/vm reset        # stops, then returns the disk to the snapshot `clean`
```

One VM runs at a time. The guest has 4 GiB RAM, 3 vCPUs and a 40 GiB
sparse disk (`TORCHSNAP_VM_MEMORY`, `TORCHSNAP_VM_CPUS`,
`TORCHSNAP_VM_DISK_SIZE` change them for the next start or build).

## Watch from the Mac

QEMU's VNC server listens on `127.0.0.1:5901` of the VM host, with no
password. It is reachable only through an SSH tunnel:

```
ssh -N -L 5901:localhost:5901 <vm-host>
```

Then connect TigerVNC Viewer (`brew install --cask tigervnc-viewer`) to
`localhost:5901`. The Screen Sharing app of macOS asks for a password,
which this server does not have, and fails to connect (tried
2026-12-10). The tunnel prints `connect failed: Connection refused`
while the VM is stopped. The VNC view shares the keyboard and pointer
with the agents' QMP input.

## Use by agents

```
vm screenshot /abs/path/shot.png   # PNG straight from QEMU
vm key ctrl+alt+t                  # keys held together: ctrl, alt, shift, super, f1..f12, ...
vm keydown alt+tab                 # keys stay down, for a screenshot of a switcher
vm keyup alt+tab                   # releases them, last key first
vm type 'hello world'              # US-layout ASCII
vm click 960 540 [left|middle|right]
vm ssh [command...]                # account torchsnap, key login, passwordless sudo
vm copy-in <path> [dest]           # scp -r into the guest, default the home directory
```

Input goes through QMP as a real keyboard and a USB tablet, so the
desktop sees what it would see from hardware, including the path a global
shortcut takes. The VM starts at 1920x1080; a VNC viewer that resizes the remote session changes the mode (TigerVNC did, to 2080x1335). Clicks take pixel coordinates of the current screen, which `click` measures from a screendump.
The guest takes no input from QMP while it is not running; the commands
then fail with "VM is not running". SSH listens on `127.0.0.1:2222` of the
host.

## The guest session

- Autologin of `torchsnap` into GNOME on Wayland through gdm.
- No screen lock, no idle blanking, no suspend, no initial-setup wizard,
  no welcome tour, no update checks or notifications.
- US keyboard layout, time zone Europe/Berlin, hostname `torchsnap-vm`.
- The login keyring is empty and locked, since autologin does not type a
  password.
- GNOME opens its overview on the first login. `vm start` presses Escape
  20 seconds after the shell is up and waits 2 seconds for the animation.

## Disk and RAM

Measured on 2026-12-10 with the GNOME image: the disk image is 11 GiB
on the host after the install (7.2 GiB used inside the guest of 37 GiB),
the ISO 1.2 GiB. A running guest has 4 GiB assigned; QEMU's resident
size reached 4.0 GiB with the desktop up and the guest itself used
1.7 GiB plus cache. A stopped VM costs only disk. The first start of the
built image reaches the desktop in 20 to 40 seconds.

## Running Torchsnap in the guest

A debug build reads the mascot export, the emoji font and
`THIRD-PARTY-NOTICES` from a checkout, by default the one it was built
from, which the guest does not have. `TORCHSNAP_REPO_ROOT` names a copy of
those files in the guest.

The bundled gadgets come from the folder `gadgets/` in the directory that
`TORCHSNAP_RESOURCE_DIR` names. Without that variable the app starts with
no gadgets. The compile helper must sit next to the binary,
since the app looks for it only there.

Build on the host:

```
cargo build -p torchsnap-app -p torchsnap-helper-compile
just stage-bundled-gadgets
```

Copy the build to `~/ts` in the guest, the checkout files to `~/ts/repo`,
each at its path in the checkout, and the gadgets to
`~/ts/resources/gadgets`:

```
stage=$(mktemp -d)
mkdir -p "$stage/repo/assets" "$stage/resources"
cp -R assets/mascot assets/fonts "$stage/repo/assets/"
cp THIRD-PARTY-NOTICES "$stage/repo/"
cp -R target/bundled-gadgets "$stage/resources/gadgets"
vm ssh 'mkdir -p ~/ts'
vm copy-in target/debug/torchsnap ts/
vm copy-in target/debug/torchsnap-helper-compile ts/
vm copy-in "$stage/repo" ts/
vm copy-in "$stage/resources" ts/
```

Every start goes through one script, `~/ts/torchsnap-run`, since the
profile names the run directory in which a second start looks for the
running app:

```
vm ssh 'cat > ~/ts/torchsnap-run && chmod +x ~/ts/torchsnap-run' <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
export TORCHSNAP_PROFILE_DIR="$HOME/ts/profile"
export TORCHSNAP_REPO_ROOT="$HOME/ts/repo"
export TORCHSNAP_RESOURCE_DIR="$HOME/ts/resources"
exec "$HOME/ts/torchsnap" "$@"
EOF
```

Start it inside the session. The display name differs by desktop:
GNOME uses the Wayland socket `wayland-0`, KDE `wayland-1`, and the
desktops on X11 have the display `:0`. `ls /run/user/1000` in the guest
lists the sockets (`wayland-*`).

```
vm ssh 'cd ~/ts && XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0 \
  DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus \
  setsid nohup ./torchsnap-run >log 2>&1 </dev/null &'
```

`vm ssh` does not return while the app runs; run it with `timeout` or
in the background.

On KDE write `WAYLAND_DISPLAY=wayland-1`. On a desktop on X11 replace
`WAYLAND_DISPLAY=wayland-0` with `DISPLAY=:0`.

To try the clipboard history on GNOME, let the desktop session start the
app instead:

```
vm ssh 'systemd-run --user --collect \
  -p StandardOutput=append:$HOME/ts/log -p StandardError=append:$HOME/ts/log \
  ~/ts/torchsnap-run'
```

On GNOME, Torchsnap reads the clipboard through Xwayland and needs the
name of that display as well. The session passes it on. Started with the
command further up, the app runs, but the history stays empty.

The first start of a new profile opens the welcome, which cannot be
closed before it finished. To skip it, stop the app, set
`"welcome.seen_revision": 1` (and `"updates.automatic_checks": false`)
in `~/ts/profile/config/app.torchsnap/settings.json`, which the app
writes at its first start, and start again.
Without the welcome, the first start shows nothing; a second start opens
the launcher, and one more closes it.

To open the launcher with a key as a user would, bind the start script
to Super+Space. GNOME binds Super+Space to switching the input source by
default, and while it does, the custom binding fails ("Failed to grab
accelerator" in `journalctl --user`), so that binding goes first:

```
vm ssh 'export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
  gsettings set org.gnome.desktop.wm.keybindings switch-input-source "[]"
  gsettings set org.gnome.desktop.wm.keybindings switch-input-source-backward "[]"
  base=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/torchsnap/
  gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings "[\"$base\"]"
  schema=org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:$base
  gsettings set "$schema" name Torchsnap
  gsettings set "$schema" command "$HOME/ts/torchsnap-run"
  gsettings set "$schema" binding "<Super>space"'
vm key super+space
```

The display scale changes live with `gdctl`, for example to 1.5:

```
vm ssh 'XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus \
  gdctl set --logical-monitor --primary --monitor Virtual-1 --scale 1.5'
```

The control socket is off by default. Set `control_channel.enabled` to
`true` in the same `settings.json` and restart. The socket is then
`~/ts/profile/run/control.sock`; see
[Test instances](https://docs.torchsnap.app/control-api/#test-instances).
The guest has `python3` but not `socat`.

## Removal

```
tools/linux-vm/vm stop
rm -rf "${TORCHSNAP_VM_DIR:?}"
sudo dnf remove qemu-device-display-virtio-vga qemu-device-display-virtio-gpu
sudo dnf remove qemu-system-x86-core qemu-img
sudo dnf autoremove    # read the list first
```

The directory holds the images, the ISO and the key; nothing else on the
host is touched.
