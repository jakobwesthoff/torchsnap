# Kickstart, part 1 of 2: everything that does not depend on the desktop.
# `vm build` joins this file with `desktop-<name>.ks`, replaces the
# @PLACEHOLDERS@ and hands the result to Anaconda on a disk labelled OEMDRV.

text
# The build waits for QEMU to exit, so the installer powers the VM off.
poweroff

lang en_US.UTF-8
# The QMP client types US key codes (tools/linux-vm/qmp), so the guest
# has to read them as US.
keyboard us
timezone Europe/Berlin --utc
network --bootproto=dhcp --device=link --activate --hostname=torchsnap-vm

# The mirrors give the same release as the host, so the guest matches
# what a user of that release has.
url --metalink="https://mirrors.fedoraproject.org/metalink?repo=fedora-@RELEASE@&arch=x86_64"
repo --name=updates --metalink="https://mirrors.fedoraproject.org/metalink?repo=updates-released-f@RELEASE@&arch=x86_64"

# The ISO is a network installer; the virtio disk is the only target and
# the OEMDRV disk with this file must stay untouched.
ignoredisk --only-use=vda
zerombr
clearpart --all --initlabel --drives=vda
autopart --type=plain --nohome
bootloader --location=mbr --timeout=1 --boot-drive=vda

# No root login and no password for the test account. It gets in over SSH
# by key and escalates with passwordless sudo (see %post); gdm's
# autologin does not ask for a password.
rootpw --lock
user --name=torchsnap --groups=wheel --gecos="Torchsnap test account" --lock
sshkey --username=torchsnap "@SSH_PUBKEY@"

selinux --enforcing
firewall --enabled --ssh
services --enabled=sshd
# No initial-setup wizard on the first boot. The desktop part keeps the
# GNOME one quiet for the user.
firstboot --disable

%packages
@core
openssh-server
rsync
%end

%post --erroronfail
# The VM is a test machine behind a localhost-only port forward, so the
# account may become root without a password.
cat > /etc/sudoers.d/torchsnap <<'SUDOERS'
torchsnap ALL=(ALL) NOPASSWD: ALL
SUDOERS
chmod 0440 /etc/sudoers.d/torchsnap

# An unattended guest must not wake up to check for updates, install
# them or offer them in a notification.
systemctl mask dnf-makecache.timer dnf-makecache.service \
    packagekit-offline-update.service
%end
