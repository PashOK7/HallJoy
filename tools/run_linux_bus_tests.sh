#!/bin/sh
# Exercise the desktop services on a disposable session bus. No service
# directory, inherited desktop endpoint or graphical login is required.
set -eu
[ "$#" -gt 0 ] || { echo "Pass the private bus test command." >&2; exit 2; }
[ "$(id -u)" != 0 ] || { echo "Run bus tests as an ordinary user." >&2; exit 2; }
command -v dbus-daemon >/dev/null
unset DBUS_SESSION_BUS_ADDRESS DBUS_STARTER_ADDRESS DBUS_STARTER_BUS_TYPE
unset DISPLAY WAYLAND_SOCKET WAYLAND_DISPLAY
umask 077
work=$(mktemp -d /tmp/halljoy-bus-XXXXXXXX)
case "$work" in /tmp/halljoy-bus-????????) ;; *) exit 2 ;; esac
bus=''
cleanup() {
    code=$?
    trap - EXIT INT TERM
    if [ -n "$bus" ]; then
        kill "$bus" 2>/dev/null || :
        wait "$bus" 2>/dev/null || :
    fi
    rm -f "$work/bus" "$work/private.conf"
    rmdir "$work"
    exit "$code"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/bus"
cat > "$work/private.conf" <<END
<busconfig>
  <type>session</type>
  <listen>$DBUS_SESSION_BUS_ADDRESS</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
END
dbus-daemon --nofork --config-file="$work/private.conf" &
bus=$!
tries=0
while [ ! -S "$work/bus" ]; do
    kill -0 "$bus"
    tries=$((tries+1))
    [ "$tries" -lt 100 ] || { echo "Bus did not start." >&2; exit 1; }
    sleep 0.05
done
"$@"
