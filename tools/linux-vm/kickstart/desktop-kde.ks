# Kickstart, part 2 of 2 for the KDE Plasma desktop: Plasma on Wayland
# with sddm, autologin and an unattended session. Fedora 45 ships Plasma
# Login Manager in the `kde-desktop` group; sddm stays in the repos, so
# the part names the packages itself and leaves the group out.

%packages
plasma-desktop
plasma-workspace
plasma-workspace-wallpapers
kwin-wayland
sddm
sddm-wayland-plasma
breeze-icon-theme
kscreen
dolphin
konsole
xdg-desktop-portal-kde
kde-gtk-config
plasma-systemmonitor
google-noto-emoji-fonts
# The welcome and the update notifier would pop up in the unattended
# session.
-plasma-welcome
-plasma-discover-notifier
%end

%post --erroronfail
# A `text` install leaves the machine at multi-user.target, which stops
# at a console login.
systemctl set-default graphical.target
systemctl enable sddm.service

mkdir -p /etc/sddm.conf.d
cat > /etc/sddm.conf.d/50-torchsnap-vm.conf <<'SDDM'
[Autologin]
User=torchsnap
Session=plasma.desktop
SDDM

# =========================================================
# No lock, no blanking, no suspend, no wallet prompt
# =========================================================

# The account is new, so a skeleton config reaches it. It is also written
# to the existing home, since the user exists before %post runs.
for home in /etc/skel /home/torchsnap; do
    mkdir -p "$home/.config"
    cat > "$home/.config/kscreenlockerrc" <<'RC'
[Daemon]
Autolock=false
LockOnResume=false
RC
    cat > "$home/.config/kwalletrc" <<'RC'
[Wallet]
Enabled=false
RC
    cat > "$home/.config/powerdevilrc" <<'RC'
[AC][Display]
DimDisplayWhenIdle=false
TurnOffDisplayWhenIdle=false

[AC][SuspendAndShutdown]
AutoSuspendAction=0
# 8 is "shut down". `vm stop` sends the power button; the default shows a
# logout dialog and the guest stays up.
PowerButtonAction=8

[Battery][Display]
DimDisplayWhenIdle=false
TurnOffDisplayWhenIdle=false

[Battery][SuspendAndShutdown]
AutoSuspendAction=0
PowerButtonAction=8
RC
done
chown -R torchsnap:torchsnap /home/torchsnap/.config
%end
