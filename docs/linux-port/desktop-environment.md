# Desktop environment for Linux development on "mother"

## Summary

Recommendation: run the desktops in KVM virtual machines driven by plain
QEMU, one qcow2 image per desktop, disks under `/scratch`. Start with
Fedora and GNOME. Skip libvirt.

- Host cost: `qemu-system-x86-core` and `qemu-img`, 17 packages, 35 MiB
  download. It brings OVMF (UEFI) with it. No daemon, no service, no
  config in `/etc`.
- Remote view: QEMU's built-in VNC bound to localhost, reached from the
  Mac through an SSH tunnel.
- Agent control: QMP has `screendump`, `send-key` and `input-send-event`.
  Screenshots and input then need no cooperation from the guest, so none of
  the testbed's unsafe-mode extension, uinput rules or ydotool is needed.
  The control socket and `just`-style commands run inside the guest over SSH.
- Fidelity: a guest runs a complete login session with gdm, logind,
  portals and a keyring, as a user would have it.
- Removal: delete the VM directory under `/scratch`, then
  `sudo dnf remove` the two packages and `dnf autoremove`.
- More desktops: each is another image next to the first. A shared base
  image plus a qcow2 overlay per desktop keeps them small. Only the
  desktop-specific provisioning step differs.
- X11 on GNOME is an open question (see the end).

Runner-up: a rootless podman container per compositor. The Pi testbed's
headless GNOME session had no keyboard, pointer or Xwayland (see option 2).

## Comparison

| | 1 VM (QEMU/KVM) | 2 Podman + headless compositor | 3 Compositor on host | 4 nspawn / bwrap |
|---|---|---|---|---|
| Host packages | 17 pkgs, 35 MiB (qemu-system-x86-core, qemu-img) | 17 pkgs, 32 MiB (podman) | gnome-shell 115 pkgs 127 MiB; sway 25 pkgs 8 MiB; wayvnc 30 pkgs 25 MiB; plasma-desktop 275 pkgs 268 MiB | nspawn: systemd-container, upgrades 8 host packages. bwrap: none (installed) |
| Runs where | Guest kernel and full OS | Container, host kernel | Host user session | Container, host kernel |
| Remote view | QEMU VNC over SSH tunnel; RDP possible inside guest | wayvnc or gnome-remote-desktop in container | wayvnc / grd on host | same as 2 |
| Agent screenshots | QMP `screendump`, no guest help | compositor tool (grim, or GNOME unsafe mode) | same | same |
| Agent input | QMP `input-send-event`, real virtual keyboard | virtual-input protocols or compositor API; uinput not in a container by default | same, or host uinput | same |
| Control socket | SSH into guest | `podman exec` | local | `machinectl shell` / bwrap |
| Wayland | yes | yes | yes | yes |
| X11 | yes, if the guest distro offers it | Xvfb or Xwayland in image | host needs Xvfb etc. | same as 2 |
| Vulkan | lavapipe (software) works; virtio-gpu Venus possible | host `/dev/dri` render node passes through, lavapipe fallback | host Intel iGPU directly | same as 2 |
| Fidelity | highest | medium: no real seat or login | medium | medium |
| Extra desktop later | new image, overlay on shared base | new image, shared layers | more host packages | new rootfs |
| Setup effort | medium | medium to high | low | high |
| Removal | delete dir, remove 2 pkgs | `podman system reset`, remove pkg | remove many pkgs | remove pkg, delete rootfs |

## Facts that constrain every option

- Host: Fedora 45 Server, SELinux enforcing, cgroup v2, user namespaces
  work, `/dev/kvm` and `/dev/dri/renderD128` are world-writable,
  `/dev/uinput` is root-only (mode 0600), 4 cores, 898 GB free on
  `/scratch`, `/etc/subuid` has a range for jakob, linger is on, passwordless
  sudo exists (`id`, `getenforce`, `ls -l /dev/...`, `loginctl`,
  `sudo -n true`, all run read-only).
- Vulkan on the host already works: `mesa-vulkan-drivers` is installed
  and ships `lvp_icd` (lavapipe), `intel_icd` and `virtio_icd`
  (`rpm -ql mesa-vulkan-drivers`).
- GPUI 0.3.0 renders through wgpu (`gpui_renderer_wgpu`), which asks for
  `Backends::all()` and picks an adapter itself; `GPUI_DEVICE_ID` overrides
  the choice (`wgpu_context.rs:215,327`). A software adapter is accepted on
  first start. It is only rejected when the device is lost and recreated
  (`wgpu_renderer.rs:2225-2236`, `new_rejecting_software`). wgpu's default
  features include `vulkan` and `gles` (`wgpu-31.0.1/Cargo.toml:52-57`).
- GPUI's Wayland backend implements `zwlr_layer_shell_v1`
  (`gpui_platform_linux-0.3.0/src/linux/wayland.rs:10`, `layer_shell`),
  which, per the todo "Make the launcher display work on Linux", mutter
  does not offer.
- Torchsnap's open Linux todos: GlobalShortcuts portal through `ashpd`
  on Wayland, `global-hotkey` (X11 grab) on X11, tray through
  `tray-icon` 0.28. The `tray-icon` and hotkey paths both depend on
  the desktop (todos `01KPV9HW...` and `01KMH12N...`).

## Lessons from the Raspberry Pi testbed (`origin/linux-testbed`)

- GNOME 48 under gdm with autologin; Screenshot, Screencast and Eval
  D-Bus methods answer only in unsafe mode, which GNOME Shell 48 could
  switch on only from inside the shell, so the testbed shipped a Shell
  extension (`unsafe-mode@testbed.torchsnap.app`) that also closed the
  overview after login.
- Input went through ydotool and `/dev/uinput`, with a udev rule for the
  `input` group.
- gnome-remote-desktop needs an unlocked keyring, so the testbed created an
  unencrypted default keyring `testbed`.
- Screen lock, blanking and suspend had to be switched off through a dconf
  default, and the screen shield still came up on its own at times.
- A second, headless GNOME session ran with virtual monitors, but
  keyboard and pointer did not reach it and it had no Xwayland, so the
  clipboard gadget was off there.
- Tray icons need GNOME's AppIndicator extension, off by default.
- The provisioning list in the howto, "What provisioning opens up",
  counts these as deliberate weakenings. In a VM they weaken the guest
  only.
- Provisioning was split into `base.sh` and `desktop-gnome.sh`, with
  idempotent check/apply steps. That layout fits several desktops.

## Option 1: KVM virtual machines (recommended)

- Install: `sudo dnf install qemu-system-x86-core qemu-img`. Dry run
  (`dnf install --assumeno`): 17 packages, 35 MiB. `qemu-kvm` pulls 86
  packages (48 MiB) with GTK, SDL, SPICE, USB redirect and Ceph block
  drivers that are not needed. libvirt (`libvirt-daemon-kvm`) is 134
  packages, 79 MiB, plus a daemon. `quickemu` is 299 KiB installed
  (`dnf info`), but I did not check what it downloads or whether it
  needs the larger qemu set.
- Layout: `/scratch/torchsnap-vms/<desktop>/{disk.qcow2,vars.fd,run}`
  and nothing outside it. A script starts QEMU with `-enable-kvm`,
  `-vnc 127.0.0.1:N`, a QMP unix socket in the VM directory and user-mode
  networking with `hostfwd` for SSH. The Mac connects with
  `ssh -L 5900:localhost:590N mother` and any VNC client.
- Guest: a Fedora Workstation image, or a minimal Fedora image with
  the GNOME group installed by script. Which image source and
  install route is not decided (open question 2).
- Display and Vulkan: `virtio-gpu` without 3D gives a 2D framebuffer
  and the guest renders with lavapipe. `virtio-gpu-gl` with Venus
  (`hostmem=8G,blob=true,venus=true`) needs host Linux 6.13+ and
  virglrenderer 1.0.0+, guest Mesa 24.2.0+; the host kernel is 7.2.
  The QEMU docs warn that 3D acceleration gives the guest wide access to
  the host GPU, so it suits trusted guests only. I did not test it. It
  needs the `qemu-device-display-virtio-gpu-gl` and `virglrenderer`
  packages, which `qemu-system-x86-core` alone may not pull; check at
  install time.
- Agent control: QMP reference lists `screendump`, `send-key` and
  `input-send-event` (key, button, move). PNG output from `screendump` is
  not confirmed in what I read; PPM is the fallback and can be converted
  on the Mac. Control socket: `ssh -p <fwd> user@localhost` and run the
  torchsnap client in the guest, or forward the unix socket.
- Fidelity: real gdm, logind, portals, keyring and GNOME Shell. Keystrokes
  from QMP arrive as a real keyboard, which is the path the GlobalShortcuts
  portal sees. Autologin and a disabled lock screen remain guest setup.
- Several desktops: `qemu-img create -b base.qcow2 -F qcow2 -f qcow2
  kde.qcow2` gives a cheap overlay; internal snapshots (`qemu-img snapshot`)
  give a clean state to return to before each test run. All desktops
  share one provisioning tree: `base` plus `desktop-<name>` steps, the split the testbed's
  provisioning already used. Disk and RAM are paid per
  running VM against 4 cores and 31 GB on the host; I measured nothing of
  the guests themselves. A stopped VM costs only disk. Desktop package sizes from dry runs
  (host-side, indicative for a guest install): plasma-desktop 268 MiB
  download, XFCE group 752 MiB, gdm/gnome-shell 127 MiB.
- Removal: stop QEMU, `rm -rf /scratch/torchsnap-vms`, `sudo dnf remove
  qemu-system-x86-core qemu-img`, `sudo dnf autoremove` (review the list
  first). Nothing else is touched.

## Option 2: rootless Podman with a headless compositor

- Install: `podman`, 17 packages, 32 MiB (dry run). Subuid and subgid
  ranges already exist for jakob. Rootless needs `container-selinux`.
- Compositors: `gnome-shell --headless --virtual-monitor WxH` is the
  documented community recipe, paired with `grdctl --headless` and
  `gnome-remote-desktop-headless.service`; sources disagree on needing
  systemd units from GNOME 46+ and a GitHub issue reports the headless daemon
  attaching to the console session when no headless session runs
  (links below, community sources, not tried here). sway plus wayvnc is
  simpler: 55 packages, 33 MiB in the image, nothing on the host.
- Fidelity: this is the weak point. The Pi testbed's headless GNOME had
  no keyboard or pointer and no Xwayland. A container also has no logind
  seat, so portals, the keyring and focus behaviour need extra setup
  inside, and a launcher "takes focus" test would run against a
  compositor nobody logs into.
- GPU: pass `/dev/dri/renderD128` (world-writable) for the Intel iGPU, or
  use lavapipe from the image.
- Several desktops: one image per compositor, base layers shared.
  KDE Plasma and XFCE in a container were not looked into.
- Removal: `podman system reset`, `sudo dnf remove podman`, delete
  `~/.local/share/containers`.

## Option 3: compositor directly on the host

- sway is 8 MiB, weston 2 MiB, wayvnc 25 MiB (dry runs); GNOME Shell is
  115 packages and 127 MiB, Plasma 275 packages and 268 MiB. Each
  desktop adds to the host, which the brief tries to avoid. Sessions run
  as jakob next to SSH sessions and share `$HOME`, the host's D-Bus
  user bus and its settings. The app's config and keyring would mix with
  the host's.

## Option 4: systemd-nspawn and bwrap

- `systemd-container` installs with 8 host package upgrades and 8
  replacements (dry run), a bigger footprint than QEMU. It boots a full OS
  tree with its own systemd and shares the host kernel.
- bwrap is installed (`rpm -q bubblewrap`). Not evaluated further: it
  starts a process tree, not a booted OS.

## Option 5: other

- Quickemu: a wrapper over QEMU that downloads images itself. Saves
  scripting but I did not check its image sources or flags.
- Real hardware: the Pi testbed (Raspberry Pi 5, GNOME 48) from the old
  branch.

## Open questions for Jakob

1. Is a VM acceptable, given that its GPU path is software or Venus and
   cannot judge rendering speed? A flicker or frame-time check would
   need the real iGPU.
2. Guest image: Fedora Workstation ISO installed once by hand, a Fedora
   cloud image with scripted desktop install, or Ubuntu? Ubuntu may be
   needed if X11 under GNOME matters, since Fedora 45 ships GNOME 51
   and I did not verify that it still has an Xorg session.
3. Which X11 coverage counts: XFCE (X11 by nature) alone, or GNOME on
   Xorg too?
4. Remove the old testbed's unsafe-mode and uinput approach entirely in
   favour of QMP, or keep it for the physical Pi?
5. VNC from QEMU has weak auth. Is an SSH tunnel with a localhost-only
   bind enough, or should RDP inside the guest be set up too?
6. Is a one-time `sudo dnf install` of two packages fine, or must it be
   fully rootless (QEMU from a container, with `/dev/kvm` passed in)?

## Sources

- Host commands run on 2026-12-10: `getenforce`, `stat -fc %T
  /sys/fs/cgroup`, `unshare -Ur true`, `ls -l /dev/dri /dev/kvm /dev/uinput`,
  `id`, `loginctl show-user`, `rpm -q ...`, `rpm -ql mesa-vulkan-drivers`,
  `dnf info`, `dnf install --assumeno --setopt=install_weak_deps=False ...`.
- `git show origin/linux-testbed:.claude/skills/linux-testbed/SKILL.md`,
  `docs/Howto-test-on-a-raspberry-pi.md`,
  `tools/linux-testbed/provision/desktop-gnome.sh`,
  `.../gnome/unsafe-mode@testbed.torchsnap.app/extension.js`.
- `~/.cargo/registry/src/*/gpui_renderer_wgpu-0.3.0/src/wgpu_context.rs`,
  `wgpu_renderer.rs`; `gpui_platform_linux-0.3.0/src/linux/wayland.rs`;
  `wgpu-31.0.1/Cargo.toml`.
- Repo todos: `todos/all-notes/01KMH12N6QN7N3MTE2ABQP9ZQ9-make-the-launcher-display-work-on-linux.md`,
  `todos/all-notes/01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md`.
- QEMU virtio-gpu docs: https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html
- QMP reference: https://www.qemu.org/docs/master/interop/qemu-qmp-ref.html
- Headless GNOME, community and project threads (not tried here):
  https://bbs.archlinux.org/viewtopic.php?id=280176,
  https://gitlab.gnome.org/GNOME/gnome-remote-desktop/-/merge_requests/215,
  https://github.com/wrouesnel/grd-with-usb-redirect/issues/2
