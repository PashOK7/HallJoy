.DEFAULT_GOAL := start
.PHONY: start
# Launch the existing portable EXE without dependency checks, downloads or builds.
start:
	@cmd.exe /d /c Start.cmd

# BEGIN DATA MAINTENANCE — Windows; existing targets are preserved.
MAINTAIN_EXISTING_TARGETS := start
include ../../04-tools/admin/project-maintenance/maintenance.mk
# END DATA MAINTENANCE
