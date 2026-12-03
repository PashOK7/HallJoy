#!/bin/sh
# Runs halljoy-linux against the scripted fake SDK and checks the frames.
set -eu
build="$1"
config="$build/e2e.ini"
printf '[Linux]\nSdkLibrary=%s/libwooting_analog_sdk.so\nPollHz=500\n[Pad1_Axes]\nLX_Minus=4\nLX_Plus=7\nLY_Minus=22\nLY_Plus=26\n[Pad1_Buttons]\nA=44\n' \
    "$(cd "$build" && pwd)" > "$config"
out=$(timeout -s INT 1 "$build/halljoy-linux" --print --config "$config" 2>/dev/null || true)
echo "$out"
expect() {
    echo "$out" | grep -q -- "$1" || { echo "e2e: missing frame: $1" >&2; exit 1; }
}
expect 'LX      0 LY  32767 .* buttons 0x0000'   # W fully pressed
expect 'LX -32768 LY      0 .* buttons 0x0001'   # A + Space
last=$(echo "$out" | tail -n 1)
echo "$last" | grep -q 'LX      0 LY      0 RX      0 RY      0 LT   0 RT   0 buttons 0x0000' ||
    { echo "e2e: pad did not return to neutral" >&2; exit 1; }
echo "e2e: OK"
