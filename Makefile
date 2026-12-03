# HallJoy developer commands. Run `make` or `make help` for the list.
#
# Windows: GNU make from Git for Windows, MSYS2, Chocolatey or winget
# (ezwinports.make). Recipes only call powershell.exe, python and git, so they
# work whether make uses sh or cmd.exe.

PYTHON ?= python
PS     := powershell.exe -NoProfile -ExecutionPolicy Bypass -File

.DEFAULT_GOAL := help
.PHONY: help build build-fast check start update sync lint lint-all format clean distclean linux linux-check

help:
	$(info HallJoy commands:)
	$(info   make build        full build from scratch with all checks, same as BUILD.cmd)
	$(info   .                 then refreshes build/HallJoy.exe and build/HallJoy-setup.exe)
	$(info   make build-fast   incremental build with the pinned runtime)
	$(info   make check        verify the build environment only)
	$(info   make start        run the portable HallJoy, same as Start.cmd)
	$(info   make update       download the latest released HallJoy into .local/portable)
	$(info   make sync         fetch origin and upstream and show how this branch compares)
	$(info   make lint         clang-format check of lines changed since upstream/main)
	$(info   make format       reformat those changed lines in place)
	$(info   make lint-all     report every C/C++ file that differs from .clang-format, read-only)
	$(info   make clean        remove build intermediates: build/obj and caches)
	$(info   make distclean    clean plus the dependency cache .cache, BUILD.cmd downloads it again)
	$(info   make linux        build the Linux daemon src/HallJoyLinux, on Linux)
	$(info   make linux-check  build and test the Linux daemon, on Linux)
	@exit 0

# BUILD.cmd pauses at the end for double-click use; call its script directly.
build:
	$(PS) tools/build.ps1
	$(PS) tools/publish_build_root.ps1

build-fast:
	$(PS) tools/build_release.ps1

check:
	$(PS) tools/build.ps1 -CheckOnly

start:
	$(PS) tools/start_portable.ps1

update:
	$(PS) tools/update_portable.ps1

sync:
	git fetch --prune origin
	git fetch --prune upstream
	git status -sb
	git log --oneline -5 upstream/main

lint:
	$(PYTHON) tools/lint.py

format:
	$(PYTHON) tools/lint.py --fix

lint-all:
	$(PYTHON) tools/lint.py --all

clean:
	$(PYTHON) tools/clean_build.py

distclean:
	$(PYTHON) tools/clean_build.py --deep

linux:
	$(MAKE) -C src/HallJoyLinux

linux-check:
	$(MAKE) -C src/HallJoyLinux check
