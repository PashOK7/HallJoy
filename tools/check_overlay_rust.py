#!/usr/bin/env python3
"""Exercise the overlay through the normal Rust-mapping executable on loopback."""
import argparse
import json
from pathlib import Path
import socket
import subprocess
import sys

from check_overlay_http_framing import bootstrap_session, expect_status, request, wait_until_ready

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT / "tools"


def verify_state(address, port):
    cookie = bootstrap_session(address, port)
    state = json.loads(expect_status(address, request(port, "/state", cookie=cookie), 200))
    required = {"tick", "fillDirection", "accent", "effects", "strengths", "settings", "labelStyle", "keys"}
    if set(state) != required or not state["keys"]:
        raise RuntimeError("The live request did not return the full overlay schema and keyboard layout")
    for key in state["keys"]:
        if {"label", "hid", "row", "x", "y", "w", "h", "raw", "out"} - key.keys():
            raise RuntimeError("The live snapshot omitted overlay geometry or depth fields")
        if not isinstance(key["label"], str) or key["raw"] != 0 or key["out"] != 0:
            raise RuntimeError("The headless snapshot failed to emit labels and neutral travel")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    args = parser.parse_args()
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    address = ("127.0.0.1", port)
    with subprocess.Popen(
        [str(args.exe.resolve()), "--halljoy-test-rust-overlay-server", str(port)],
        cwd=ROOT, stdin=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW,
    ) as app:
        try:
            wait_until_ready(address, 5000)
            verify_state(address, port)
            for name in (
                "check_overlay_http_framing.py",
                "check_overlay_responsiveness.py",
                "check_overlay_concurrency_origin.py",
            ):
                subprocess.run([sys.executable, str(TOOLS / name), "--port", str(port)], check=True, timeout=30)
            # Exercise cooperative shutdown with an incomplete request in flight.
            with socket.create_connection(address, timeout=1) as client:
                client.sendall(b"GET /state HTTP/1.1\r\n")
                app.stdin.close()
                if app.wait(10) != 0:
                    raise RuntimeError(f"Overlay test process returned {app.returncode}")
                try:
                    if client.recv(1):
                        raise RuntimeError("Overlay sent data while closing an incomplete request")
                except (ConnectionResetError, ConnectionAbortedError):
                    pass
        finally:
            app.stdin.close()
            try:
                app.wait(10)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait(5)
    print("RUST_OVERLAY_IMAGE=PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
