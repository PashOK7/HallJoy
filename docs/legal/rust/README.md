# Rust dependency notices for desktop and Android packages

The packaging CLIs run tools/rust_notices.py against the locked, offline
Cargo graph for each architecture. They combine the normal dependencies
of both architectures in a universal build. The generated appendix joins
the existing top-level notices in the archive. This is a packaging check.
It does not audit license compatibility, standard library components,
system libraries or rights to redistribute other software.

Run cargo fetch --locked with the target project's manifest before
working offline. To inspect just the appendix, run one of the following
commands in the project root.

~~~sh
python -B tools/rust_notices.py Linux
python -B tools/rust_notices.py macOS
python -B tools/rust_notices.py Android
~~~

Each command writes rust-notices.md under the corresponding build/obj
directory. To reuse an already reviewed appendix from the same revision,
pass its path to the package command with --notices.

Most texts come directly from the downloaded crate directories. Some
crates omit the upstream license files. For those, sources.json records
the upstream commit from the crate's .cargo_vcs_info.json, the applicable
crate names and versions, the source URL and the files kept here. A text
checksum covers UTF-8 with LF newlines. The epaint_default_fonts package
also includes the individual font notices in its fonts directory.

The objc2 licensing note is retained alongside the MIT grant from the
project. The dispatch 0.2.0 manifest lists Steven Sheldon and MIT but
does not include a separate license text. The same author's MIT grant
is included, with that package's manifest identified as the source of
its declaration. Check new versions individually. An unrelated crate
at a known commit cannot inherit these notices by sharing the commit ID.

After changing a dependency, review the new Cargo declaration and its
source. A missing, changed or unmatched fallback stops package generation.
Retain existing author attributions. Keep build outputs and machine-local
SDK files outside the source tree.
