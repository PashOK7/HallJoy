#!/usr/bin/env python3
"""Exercise the overlay through the normal Rust-mapping executable on loopback."""
import argparse
import json
from pathlib import Path
import socket
import subprocess
import sys
import time
import struct
import statistics

from check_overlay_http_framing import ResponseReader, bootstrap_session, expect_status, request, wait_until_ready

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


def verify_delivery(address, port, pipe):
    cookie = bootstrap_session(address, port)
    latencies = []
    with socket.create_connection(address, timeout=2) as client:
        reader = ResponseReader(client)
        client.sendall(request(port, "/state", "keep-alive", cookie=cookie))
        _, headers, payload = reader.read()
        keys = json.loads(payload)["keys"]
        space = next(i for i, key in enumerate(keys) if key["hid"] == 44)
        scene = headers["x-halljoy-scene"]
        for i in range(24):
            rev = headers["x-halljoy-revision"]
            path = f"/live?after={rev}&scene={scene}"
            client.sendall(request(port, path, "keep-alive", cookie=cookie))
            time.sleep(0.004)
            start = time.perf_counter()
            pipe.write(b"0" if i % 2 else b"1")
            pipe.flush()
            status, headers, body = reader.read()
            latencies.append((time.perf_counter()-start)*1000)
            if ("200 OK" not in status or headers["x-halljoy-scene"] != scene
                    or headers["x-halljoy-revision"] == rev or len(body) != len(keys)*4
                    or struct.unpack_from("<H", body, space*4)[0] != (0 if i % 2 else 1000)):
                raise RuntimeError("Live overlay lost or delayed the Space transition")
        if statistics.median(latencies) > 250:
            raise RuntimeError("Overlay waiter depended on the idle timeout")
        print(f"OVERLAY_EVENT_CHECK=PASS events={len(latencies)} "
              f"median_ms={statistics.median(latencies):.3f} max_ms={max(latencies):.3f}")


def verify_stream(address, port, pipe, delta=False):
    cookie = bootstrap_session(address, port)
    timings = []
    with socket.create_connection(address, timeout=3) as client:
        client.sendall(request(port, "/state", "keep-alive", cookie=cookie))
        _, headers, payload = ResponseReader(client).read()
        keys = json.loads(payload)["keys"]
        space = next(i for i, key in enumerate(keys) if key["hid"] == 44)
        if headers.get("x-halljoy-stream") != "1":
            raise RuntimeError("The page cannot negotiate continuous delivery")
        url = f"/stream?after={headers['x-halljoy-revision']}&scene={headers['x-halljoy-scene']}"
        if delta:
            if headers.get("x-halljoy-delta") != "1":
                raise RuntimeError("The page cannot negotiate sparse overlay updates")
            url += "&delta=1"
        client.sendall(request(port, url, "close", cookie=cookie))
        with client.makefile("rb") as stream:
            if b"200 OK" not in stream.readline(2048):
                raise RuntimeError("The authenticated stream was rejected")
            negotiated = False
            for _ in range(32):
                line = stream.readline(2048)
                if line.strip().lower() == b"x-halljoy-delta: 1":
                    negotiated = True
                if line == b"\r\n":
                    break
            else:
                raise RuntimeError("Missing end of overlay headers")

            if negotiated != delta:
                raise RuntimeError("Unexpected update format for this client")

            def read_packet():
                size, = struct.unpack("<I", stream.read(4))
                if not 1 <= size <= 1 + 10 * len(keys):
                    raise RuntimeError("Unexpected packet length")
                data = stream.read(size)
                if len(data) != size:
                    raise RuntimeError("Truncated stream")
                return data

            if read_packet() != b"\x03":
                raise RuntimeError("Missing immediate stream heartbeat")
            for i in range(24):
                time.sleep(0.004)
                start = time.perf_counter()
                pipe.write(b"0" if i % 2 else b"1")
                pipe.flush()
                body = read_packet()
                while body == b"\x03" and time.perf_counter() - start < 2:
                    body = read_packet()
                timings.append((time.perf_counter() - start) * 1000)
                expected = 0 if i % 2 else 1000
                if delta:
                    if body != struct.pack("<BHHHH", 4, 1, space, expected, expected):
                        raise RuntimeError("Sparse stream lost or misrouted Space")
                elif (body[0] != 1 or len(body) != 1 + len(keys)*4
                      or struct.unpack_from("<H", body, 1 + space*4)[0] != expected):
                    raise RuntimeError("Streaming overlay lost a transition")
    if statistics.median(timings) > 250:
        raise RuntimeError("Overlay streaming depended on an idle timeout")
    mode = "DELTA" if delta else "STREAM"
    print(f"OVERLAY_{mode}_CHECK=PASS events={len(timings)} packet_bytes={4+len(body)} "
          f"median_ms={statistics.median(timings):.3f} max_ms={max(timings):.3f}")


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
        cwd=ROOT, stdin=subprocess.PIPE, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    ) as app:
        try:
            wait_until_ready(address, 5000)
            verify_state(address, port)
            verify_delivery(address, port, app.stdin)
            verify_stream(address, port, app.stdin)
            verify_stream(address, port, app.stdin, delta=True)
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
