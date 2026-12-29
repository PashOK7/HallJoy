# Input and local data

HallJoy reads supported keyboard HID reports, including physical key travel, to
produce virtual Xbox controller input. It can also block normal keyboard output
for configured bindings. This is the purpose of the application; it should not
be described as reading no keyboard input.

HallJoy's [README](../README.md) describes automatic crash/missing-keyboard reports
and optional continuous diagnostic logging, disabled by default. Reports and
crash dumps can contain technical device/process information. Review them before
sharing with support. This page is not a complete audit of the application's
input processing, memory contents or network behavior.

The installer adds no telemetry, account, service, autostart or network
request. It does not launch HallJoy or install ViGEmBus. Installing that driver
remains an explicit action in HallJoy with separate administrator approval.

The optional portable updater contacts GitHub only when invoked. It downloads
the official release and verifies its published SHA-256. A checksum does not
establish publisher identity or replace code signing.

HallJoy itself contacts the internet only to check for a new version:

- once per launch if **Check for updates at startup** in Global settings is on;
- at most once in 24 hours if **Check once a day** is on. The
  time of the last request is saved, so restarts do not repeat it;
- when **Check for updates** is clicked.

Both options are off until you turn them on. With both off, nothing is sent without a click. A failed check is not repeated
until the next launch, the next day or a click.

Each check sends one HTTPS request to `api.github.com`, for the latest release of
`PashOK7/HallJoy`. It sends no
settings, keyboard, version or computer information. GitHub can see the IP address
and the fixed name `HallJoy-Update-Check`. The check itself downloads
nothing. It uses the curl program of the system, or wget on Linux systems without
curl. It is not available on Android.

Input Overlay serves the travel of the shown keys to browsers on this computer while its
server runs. The page at `/data` lists the pressed keys with their travel in percent. It
answers only while **Show pressed keys and percent at /data** is on, and it is off by
default. The list of the last presses exists only in the open page. Anyone who sees the
page can read what you type, including passwords.

HallJoy has no telemetry or analytics and never sends logs. You copy a log and post it
yourself.

On Windows, **Install update** downloads `HallJoy.exe` of that release from
`github.com`. HallJoy compares its size and SHA-256 with the values published by
GitHub, asks the new file for its version, and replaces the program only after
**Restart and update** is clicked. If the new version stops within eight seconds
of starting, the old file is put back. The replaced program stays beside the new
one as `HallJoy.previous.exe`. The SHA-256 protects against a damaged download.
It does not prove who published the release. Copies made by the setup program
get **Open download page** instead.

On Linux, a copy unpacked from the portable archive updates itself in the same way
from the `.tar.gz` of the release. If HallJoy was installed from the `.deb`, it saves
the new package as `HallJoy-update.deb` in the Downloads folder, checks it and opens
it in the installer of the system. That installer asks for the administrator password.
HallJoy never sees it. RPM and Arch packages, and macOS, get the download page.

Normal user data is stored under `%LOCALAPPDATA%\HallJoy`. A `HallJoy.portable`
marker beside the EXE selects data beside that EXE. The repository's portable
helper uses `.local/portable`, which is ignored by Git. Uninstalling the installed
copy keeps user data by default. Its **Delete settings, profiles, logs and cached
data** checkbox is initially unchecked. Selecting it permanently removes this
Windows user's shared HallJoy data, known installed-copy diagnostics, crash dumps
and owned temporary extracts. Separate portable folders and the shared ViGEmBus
driver remain. See
[portable data and backups](PORTABLE.md) for explicit transfers between copies.

Implementation references: `src/HallJoyProject/HallJoy/app_paths.cpp`,
`debug_log.cpp`, `analog_host_client.cpp`, and the optional scripts in `tools/`.
