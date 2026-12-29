# Kickstart, part 2 of 2 for the MATE desktop: Fedora's MATE group with
# lightdm, autologin into an X11 session and an unattended session.

%packages
@mate-desktop
lightdm
lightdm-gtk
xorg-x11-server-Xorg
xorg-x11-drv-libinput
%end

%post --erroronfail
# A `text` install leaves the machine at multi-user.target, which stops
# at a console login.
systemctl set-default graphical.target
systemctl enable --force lightdm.service

mkdir -p /etc/lightdm/lightdm.conf.d
cat > /etc/lightdm/lightdm.conf.d/50-torchsnap-vm.conf <<'LIGHTDM'
[Seat:*]
autologin-user=torchsnap
autologin-user-timeout=0
autologin-session=mate
LIGHTDM

# A user-set value shadows these defaults; the account is new, so none
# exists. The screen can still be locked by hand, but nothing locks,
# blanks or suspends an idle session.
mkdir -p /etc/dconf/profile /etc/dconf/db/local.d
cat > /etc/dconf/profile/user <<'PROFILE'
user-db:user
system-db:local
PROFILE
cat > /etc/dconf/db/local.d/50-torchsnap-vm <<'DCONF'
[org/mate/screensaver]
idle-activation-enabled=false

[org/mate/power-manager]
sleep-computer-ac=0
sleep-display-ac=0
DCONF
dconf update
%end
