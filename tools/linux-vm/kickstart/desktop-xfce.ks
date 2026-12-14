# Kickstart, part 2 of 2 for the XFCE desktop: Fedora's Xfce group with
# lightdm, autologin into an X11 session and an unattended session.

%packages
@xfce-desktop
lightdm
lightdm-gtk
xorg-x11-server-Xorg
xorg-x11-drv-libinput
xfce4-terminal
# The screensaver would lock the unattended session.
-xfce4-screensaver
-light-locker
%end

%post --erroronfail
# A `text` install leaves the machine at multi-user.target, which stops
# at a console login.
systemctl set-default graphical.target
systemctl enable lightdm.service

mkdir -p /etc/lightdm/lightdm.conf.d
cat > /etc/lightdm/lightdm.conf.d/50-torchsnap-vm.conf <<'LIGHTDM'
[Seat:*]
autologin-user=torchsnap
autologin-user-timeout=0
autologin-session=xfce
LIGHTDM

# No blanking, no DPMS, no suspend. xfce4-power-manager reads this
# system default until the account sets its own value. It reads
# `inactivity-on-ac` as minutes until the system sleeps, 0 meaning never.
mkdir -p /etc/xdg/xfce4/xfconf/xfce-perchannel-xml
cat > /etc/xdg/xfce4/xfconf/xfce-perchannel-xml/xfce4-power-manager.xml <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-power-manager" version="1.0">
  <property name="xfce4-power-manager" type="empty">
    <property name="dpms-enabled" type="bool" value="false"/>
    <property name="blank-on-ac" type="int" value="0"/>
    <property name="dpms-on-ac-sleep" type="uint" value="0"/>
    <property name="dpms-on-ac-off" type="uint" value="0"/>
    <property name="inactivity-on-ac" type="uint" value="0"/>
    <property name="lock-screen-suspend-hibernate" type="bool" value="false"/>
  </property>
</channel>
XML
%end
