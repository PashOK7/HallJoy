#!/usr/bin/env python3
"""Every place where HallJoy may use the network, start a program or publish.

A new address, client, listener or helper program must be added here on purpose,
together with docs/development/SECURITY_REVIEW.md. Whether the update settings
are obeyed is tested by desktop::updates::tests::requests_follow_the_settings.
"""
from __future__ import annotations

import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CRATES = ("HallJoyApp", "HallJoyRust", "HallJoyWindows", "HallJoyLinux", "HallJoyMac", "HallJoyAndroid")
SUFFIXES = {".rs", ".java", ".html", ".js", ".xml", ".plist", ".py", ".h", ".c", ".m", ".rules", ".service"}

UPDATE_CHECK = "HallJoyRust/src/update_check.rs"
HOST = "HallJoyApp/src/desktop_host.rs"
UPDATES = "HallJoyApp/src/desktop_updates.rs"
OVERLAY = "HallJoyApp/src/overlay.rs"

ADDRESS = re.compile(r"\b(?:https?|wss?|ftp)://([\w.-]*)")
LOCAL = "127.0.0.1"
# Host names and the files that may contain them. An empty name is a bare scheme.
ADDRESSES = {
    "api.github.com": {UPDATE_CHECK},
    "github.com": {UPDATE_CHECK, "HallJoyApp/src/desktop_driver.rs"},
    "discord.gg": {"HallJoyRust/src/support_banner_layout.rs"},
    LOCAL: {OVERLAY, "HallJoyApp/src/overlay_stream.rs", "HallJoyApp/src/desktop_overlay.rs",
            "HallJoyApp/src/desktop_links.rs", "HallJoyAndroid/src/services.rs", "HallJoyWindows/src/actions.rs"},
    "": {"HallJoyRust/src/overlay_http.rs", "HallJoyWindows/src/actions.rs", "HallJoyAndroid/src/services.rs"},
    # Names of formats and test data. Nothing connects to them.
    "example.com": {UPDATE_CHECK},
    "host": {"HallJoyLinux/src/desktop_dialogs.rs"},
    "schemas.microsoft.com": {"HallJoyWindows/build_resources.rs"},
    "www.apple.com": {"HallJoyMac/resources/org.halljoy.desktop.login.plist"},
    "schemas.android.com": {"HallJoyAndroid/AndroidManifest.xml",
                            "HallJoyAndroid/tests/instrumentation/AndroidManifest.xml"},
    "invalid.invalid": {"HallJoyAndroid/tests/instrumentation/HallJoyChecks.java"},
}

CLIENT = re.compile(
    r"\b(TcpListener|TcpStream|UdpSocket|ToSocketAddrs|WinHttp\w*|InternetOpen\w*|InternetConnect\w*"
    r"|URLDownload\w*|WSAConnect|WSASocket\w*|getaddrinfo|DnsQuery\w*|AF_INET6?|reqwest|ureq|hyper|curl|wget"
    r"|HttpURLConnection|openConnection|java\.net|URLSession|XMLHttpRequest|WebSocket|EventSource|sendBeacon"
    r"|WebTransport|importScripts|Invoke-WebRequest|Invoke-RestMethod)\b")
CLIENTS = {
    HOST: {"curl", "wget"},
    OVERLAY: {"TcpListener", "TcpStream"},
    "HallJoyApp/src/overlay_stream.rs": {"TcpStream"},
    "HallJoyApp/src/overlay_accept_unix.rs": {"TcpListener", "TcpStream"},
    "HallJoyWindows/src/overlay_accept.rs": {"TcpListener", "TcpStream"},
}

# The first argument of each started program. Tests start more of them.
PROGRAM = re.compile(r"\bCommand::new\(\s*([^()]*(?:\([^()]*\))*[^()]*)\)")
PROGRAMS = {
    HOST: {'"/usr/bin/curl"', '"curl"', '"wget"', '"tar"', '"dpkg-deb"', '"xdg-open"', '"xdg-user-dir"',
           '"notify-send"', '"sh"', "std::env::current_exe().unwrap()", "program", "path", "command"},
    "HallJoyApp/src/desktop_fonts.rs": {'"fc-match"'},
    "HallJoyApp/src/desktop_language_fonts.rs": {'"fc-match"'},
    "HallJoyApp/src/platform/desktop.rs": {"std::env::current_exe().unwrap()"},
    "HallJoyApp/src/platform/typing.rs": {"std::env::current_exe()?"},
    "HallJoyWindows/src/pad.rs": {"std::env::current_exe()?"},
    "HallJoyWindows/build_resources.rs": {'"python"'},
    "HallJoyLinux/src/access_helper.rs": {"program"},
    "HallJoyLinux/src/platform/access_setup.rs": {"PKEXEC"},
}
TEST_FILE = re.compile(r"(^|/)tests?/|_tests?\.rs$|usb_fixture_dual\.rs$")

# Crates that would add a network client, name resolution or telemetry.
CRATE = re.compile(r"^(reqwest|ureq|hyper.*|curl.*|isahc|attohttpc|minreq|surf|quinn.*|h2|tungstenite"
                   r"|tokio-tungstenite|hickory-.*|trust-dns-.*|native-tls|openssl.*|rustls.*|sentry.*"
                   r"|opentelemetry.*|posthog.*|segment|self_update)$")


def source_errors(files: dict[str, str]) -> list[str]:
    errors = []
    for name, text in files.items():
        for host in {match[1] for match in ADDRESS.finditer(text)}:
            if name not in ADDRESSES.get(host, ()):
                errors.append(f"{name}: address {host or '(none)'} is not allowed here")
        for owner in {match[1] for match in re.finditer(r"github\.com/([\w.{}-]+)/HallJoy\b", text)} - {"PashOK7"}:
            errors.append(f"{name}: link to another HallJoy project: {owner}")
        for client in {match[1] for match in CLIENT.finditer(text)} - CLIENTS.get(name, set()):
            errors.append(f"{name}: network client {client} is not allowed here")
        if not TEST_FILE.search(name):
            for program in {match[1].strip() for match in PROGRAM.finditer(text)} - PROGRAMS.get(name, set()):
                errors.append(f"{name}: starts {program}")
        for bound in re.findall(r"TcpListener::bind\(((?:[^()]|\([^()]*\))*)", text):
            if "LOCALHOST" not in bound:
                errors.append(f"{name}: listens on {bound}")
        if re.search(r"(?<![\d.])0\.0\.0\.0(?![\d.])|Ipv[46]Addr::UNSPECIFIED", text):
            errors.append(f"{name}: names an address of all networks")
    check = files.get(UPDATE_CHECK, "")
    if re.findall(r'REPOSITORY: &str = "([^"]*)"', check) != ["PashOK7/HallJoy"]:
        errors.append(f"{UPDATE_CHECK}: updates must come from PashOK7/HallJoy only")
    if len(re.findall(r"api\.github\.com/repos/\{REPOSITORY\}/releases/latest", check)) != 1 \
            or check.count("api.github.com") != 1:
        errors.append(f"{UPDATE_CHECK}: expected one request address")
    updates = files.get(UPDATES, "")
    if updates.count("host::releases") != 1 or "if isolated { no_network } else { host::releases }" not in updates:
        errors.append(f"{UPDATES}: requests must go through Updates::network")
    for option in ("AT_STARTUP", "DAILY"):
        if updates.count(f'get(SECTION, {option}) == Some("1")') != 1:
            errors.append(f"{UPDATES}: {option} must be off until the user turns it on")
    if "fn requests_follow_the_settings()" not in updates:
        errors.append(f"{UPDATES}: the test of the update settings is missing")
    return errors


def crate_errors(name: str, crates: set[str]) -> list[str]:
    return [f"{name}: network crate {crate}" for crate in sorted(crates) if CRATE.match(crate)]


def workflow_errors(name: str, text: str) -> list[str]:
    errors = []
    if not re.search(r"^permissions:\n  contents: read\n(?!  \S)", text, re.M):
        errors.append(f"{name}: the token must be limited to 'contents: read'")
    if re.search(r"^\s*(\w[\w-]*): write\b|write-all|\bpull_request_target\b", text, re.M):
        errors.append(f"{name}: write access or pull_request_target")
    errors += [f"{name}: {action} is not pinned to a commit"
               for action in re.findall(r"uses:\s*(\S+)", text) if not re.search(r"@[0-9a-f]{40}$", action)]
    return errors


def read(root: Path) -> dict[str, str]:
    return {path.relative_to(root / "src").as_posix(): path.read_text(encoding="utf-8", errors="replace")
            for crate in CRATES for path in sorted((root / "src" / crate).rglob("*"))
            if path.suffix in SUFFIXES and path.is_file() and "target" not in path.parts}


def main() -> int:
    errors = source_errors(read(ROOT))
    for crate in CRATES[1:]:
        lock = tomllib.loads((ROOT / "src" / crate / "Cargo.lock").read_text(encoding="utf-8"))
        errors += crate_errors(crate, {package["name"] for package in lock["package"]})
    for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
        errors += workflow_errors(path.name, path.read_text(encoding="utf-8").replace("\r\n", "\n"))
    for error in errors:
        print(f"FAIL: {error}")
    print(f"NETWORK_POLICY_STATIC_AUDIT={'FAIL' if errors else 'PASS'}")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
