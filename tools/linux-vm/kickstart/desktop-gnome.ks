# Kickstart, part 2 of 2 for the GNOME desktop: Fedora Workstation with
# gdm, autologin into a Wayland session and an unattended session.

%packages
@^workstation-product-environment
%end

%post --erroronfail
# =========================================================
# Autologin
# =========================================================

# A `text` install leaves the machine at multi-user.target, which stops
# at a console login.
systemctl set-default graphical.target

# Wayland is gdm's default, so the file names only the account.
cat > /etc/gdm/custom.conf <<'GDM'
[daemon]
AutomaticLoginEnable=True
AutomaticLogin=torchsnap
GDM

# =========================================================
# Settings for every user of the machine
# =========================================================

# A user-set value shadows these defaults; the account is new, so none
# exists. The dconf database is compiled here, so the first session
# reads it without a running D-Bus.
mkdir -p /etc/dconf/profile /etc/dconf/db/local.d
cat > /etc/dconf/profile/user <<'PROFILE'
user-db:user
system-db:local
PROFILE
cat > /etc/dconf/db/local.d/50-torchsnap-vm <<'DCONF'
[org/gnome/desktop/session]
idle-delay=uint32 0

[org/gnome/desktop/screensaver]
lock-enabled=false
idle-activation-enabled=false

[org/gnome/desktop/lockdown]
disable-lock-screen=true

[org/gnome/settings-daemon/plugins/power]
sleep-inactive-ac-type='nothing'
sleep-inactive-battery-type='nothing'
idle-dim=false

[org/gnome/shell]
welcome-dialog-last-shown-version='999'

[org/gnome/desktop/peripherals/mouse]
accel-profile='flat'

[org/gnome/software]
allow-updates=false
download-updates=false
download-updates-notify=false

[org/gnome/desktop/notifications]
show-in-lock-screen=false
DCONF
dconf update

# =========================================================
# No first-login wizard, no update checker
# =========================================================

# gnome-initial-setup skips a user whose home holds this marker.
mkdir -p /etc/skel/.config
echo yes > /etc/skel/.config/gnome-initial-setup-done
mkdir -p /home/torchsnap/.config
echo yes > /home/torchsnap/.config/gnome-initial-setup-done
chown -R torchsnap:torchsnap /home/torchsnap/.config

# GNOME Software starts in the background at every login to look for
# updates. A Hidden=true copy in /etc/xdg/autostart overrides the packaged
# entry.
for entry in org.gnome.Software; do
    printf '[Desktop Entry]\nType=Application\nName=%s\nHidden=true\n' "$entry" \
        > "/etc/xdg/autostart/$entry.desktop"
done
%end
