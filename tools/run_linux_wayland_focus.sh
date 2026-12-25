#!/bin/sh
# Run only a named HallJoy test command on a disposable software Wayland display.
# Usage examples are in docs/development/LINUX_DESKTOP.md.
set -eu
[ "$#" -gt 0 ] || { echo "Pass the private Wayland test command" >&2; exit 2; }
[ "$(id -u)" != 0 ] || { echo "Run the compositor as an ordinary user" >&2; exit 2; }
command -v sway >/dev/null
unset DISPLAY WAYLAND_SOCKET WAYLAND_DISPLAY SWAYSOCK I3SOCK
unset WLR_DRM_DEVICES WLR_DRM_NO_ATOMIC WLR_RENDER_DRM_DEVICE
umask 077
work=$(mktemp -d /tmp/halljoy-wayland-XXXXXXXX)
case "$work" in /tmp/halljoy-wayland-????????) ;; *) exit 2 ;; esac
compositor=''
cleanup() {
    code=$?
    trap - EXIT INT TERM
    if [ -n "$compositor" ]; then
        kill "$compositor" 2>/dev/null || true
        wait "$compositor" 2>/dev/null || true
    fi
    if [ "$code" != 0 ] && [ -f "$work/sway.log" ]; then
        tail -n 40 "$work/sway.log" >&2
    fi
    rm -rf -- "$work"
    exit "$code"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$work/runtime" "$work/config"
export XDG_RUNTIME_DIR="$work/runtime" XDG_SESSION_TYPE=wayland
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export WLR_HEADLESS_OUTPUTS=1 HALLJOY_PRIVATE_WAYLAND=1
cat >"$work/config/sway.conf" <<'EOF'
xwayland disable
output * mode 640x480
default_border none
focus_follows_mouse no
EOF
HOME="$work" XDG_CONFIG_HOME="$work/config" sway -c "$work/config/sway.conf" -d >"$work/sway.log" 2>&1 &
compositor=$!
i=0
while :; do
    for socket in "$XDG_RUNTIME_DIR"/wayland-*; do
        if [ -S "$socket" ]; then
            WAYLAND_DISPLAY=$(basename "$socket")
            export WAYLAND_DISPLAY
            break 2
        fi
    done
    kill -0 "$compositor" || exit 1
    i=$((i + 1))
    [ "$i" -lt 200 ] || { echo "No private Wayland display" >&2; exit 1; }
    sleep 0.1
done
"$@"
