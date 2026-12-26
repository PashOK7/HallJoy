"""Build synthetic Cargo dependency files without running a compiler."""
from hashlib import sha256
from pathlib import Path
import tempfile
import unittest

from tools import check_shared_app as app


class ControlFontTests(unittest.TestCase):
    def test_unmodified_selawik_and_upstream_license_ship_together(self):
        fonts = app.ROOT / "src/HallJoyApp/fonts"
        for name, digest in (
            ("selawk.ttf", "e9d98518d8ac2817782a9a382430463a2e0793ea68350b695bb727d9a830ee1c"),
            ("selawkb.ttf", "f0db5e174a90e0956ad7d2844bdca1d5e6da92ec65b2c04e57ba9b180668c904"),
        ):
            self.assertEqual(sha256((fonts / name).read_bytes()).hexdigest(), digest)
        notices = (app.ROOT / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
        section = notices.split("## Microsoft Selawik", 1)[1].split("\n## ", 1)[0]
        license_text = section[section.index("Copyright 2015, Microsoft Corporation"):].rstrip() + "\n"
        self.assertEqual(sha256(license_text.encode()).hexdigest(),
                         "77b7c2506d4efb22e09c8ccf10159f4956eab3ef7c007fef95de136bcf45300c")


class ArchitectureTests(unittest.TestCase):
    def test_release_cannot_lose_policy_that_compiled_in_tests(self):
        for condition in ("windows", "unix", 'target_os = "linux"', "any(windows, test)",
                          'all(feature = "desktop", windows)', 'not(target_os = "linux")'):
            with self.subTest(condition=condition):
                for code in (f"#[cfg({condition})]\nfn tick() {{}}",
                             f"fn tick() {{ if cfg!({condition}) {{ return; }} }}"):
                    with self.assertRaisesRegex(ValueError, "branches by OS"):
                        app.check_source(app.APP + "platform/worker.rs", code)

    def test_test_only_and_both_desktop_gates_are_distinct(self):
        code = ('#[cfg(any(windows, target_os = "linux"))]\nfn tick() {}\n'
                '#[cfg(test)]\nmod checks {\n    #[cfg(windows)]\n    fn sample() {}\n}\n')
        app.check_source(app.APP + "platform/worker.rs", code)
        with self.assertRaisesRegex(ValueError, "branches by OS"):
            app.check_source(app.APP + "platform/worker.rs", code + "#[cfg(unix)]\nfn broken() {}")

    def test_driver_import_does_not_exempt_worker_or_logic(self):
        path = app.APP + "platform/midi.rs"
        app.check_source(path, '#[cfg(windows)]\n#[path = "native.rs"]\nmod driver;\n')
        with self.assertRaisesRegex(ValueError, "branches by OS"):
            app.check_source(path, "#[cfg(any(windows, test))]\nfn worker() {}")

    def test_path_overrides_and_inline_os_dispatch_stay_in_adapters(self):
        path = app.APP + "desktop.rs"
        app.check_source(path, '#[cfg_attr(windows, path = "../../HallJoyWindows/src/window.rs")]\nmod host;')
        with self.assertRaisesRegex(ValueError, "cfg_attr"):
            app.check_source(path, '#[cfg_attr(windows, path = "other_screen.rs")]\nmod page;')
        for line in ('std::env::consts::OS == "linux"', "use windows_sys::Win32::UI;",
                     "use std::os::unix::fs::OpenOptionsExt;"):
            with self.assertRaisesRegex(ValueError, "native API"):
                app.check_source(app.APP + "platform/worker.rs", line)

    def test_repository_has_common_logic_on_both_hosts(self):
        self.assertGreater(app.check_architecture(), 0)


class SharedAppTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="HallJoy shared ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def fixture(self, target, exclude=(), extra=()):
        host, image = app.ADAPTERS[target]
        modules = app.REQUIRED | app.CONTROL_FONTS
        if target in app.FULL_DESKTOP:
            modules.update(app.DESKTOP_REQUIRED)
        if target != "android":
            modules.add(app.APP + "main.rs")
        modules.add(f"src/{host}/src/host.rs")
        modules.difference_update(exclude)
        modules.update(extra)
        inputs = []
        for name in sorted(modules):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            if not path.exists():
                path.write_bytes(name.encode() if name in app.CONTROL_FONTS else b"// source\n")
            # Cargo depfiles may spell a module via the platform manifest.
            if name.startswith(app.APP):
                path = self.root / "src" / host / ".." / Path(name).relative_to("src")
            inputs.append(str(path).replace(" ", "\\ "))
        # Multiple negative cases can target the same host in this fixture.
        folder = Path(tempfile.mkdtemp(prefix=host, dir=self.root))
        executable = folder / image
        with executable.open("xb") as f:
            f.write(b"\x00".join(name.encode() for name in sorted(app.CONTROL_FONTS)))
        deps = folder / "binary.d"
        deps.write_text(str(executable).replace(" ", "\\ ") + ": " + " ".join(inputs) + "\n",
                        encoding="utf-8")
        return deps

    def test_platform_entry_and_shared_modules_with_spaces_in_checkout(self):
        selected = {os: self.fixture(os) for os in app.ADAPTERS}
        for line in app.report(selected, self.root):
            self.assertIn(f"shared_files={len(app.REQUIRED)}/", line)

    def test_one_host_is_a_presence_check_and_never_100_percent(self):
        line, = app.report({"linux": self.fixture("linux")}, self.root)
        self.assertIn(f"app_and_core_files={len(app.REQUIRED | app.DESKTOP_REQUIRED)+1}", line)
        self.assertNotIn("source_overlap", line)
        with self.assertRaisesRegex(ValueError, "at least one"):
            app.report({}, self.root)

    def test_activity_entry_requires_the_same_catalog_as_desktop(self):
        path = self.fixture("android", [app.APP + "platform/release_catalog.rs"])
        with self.assertRaisesRegex(ValueError, "missing shared modules.*release_catalog"):
            app.sources(path, "android", self.root)

    def test_a_forked_viewport_cannot_replace_the_shared_module(self):
        path = self.fixture("windows", [app.APP + "desktop_viewport.rs"],
                            ["src/HallJoyWindows/src/desktop_viewport.rs"])
        with self.assertRaisesRegex(ValueError, "missing shared modules"):
            app.sources(path, "windows", self.root)

    def test_each_font_asset_is_required_even_when_the_module_is_present(self):
        for omitted in sorted(app.CONTROL_FONTS):
            with self.subTest(omitted=omitted):
                deps = self.fixture("linux", [omitted])
                with self.assertRaisesRegex(ValueError, "missing embedded control fonts"):
                    app.sources(deps, "linux", self.root)

    def test_count_the_original_font_bytes_in_the_actual_binary(self):
        for copies in (0, 2):
            deps = self.fixture("windows")
            binary = deps.parent / "HallJoy.exe"
            names = sorted(app.CONTROL_FONTS)
            expected = b"\x00".join(name.encode() for name in names)
            self.assertEqual(binary.read_bytes(), expected)
            binary.write_bytes(names[0].encode() * copies + names[1].encode())
            with self.assertRaisesRegex(ValueError, f"expected one copy.*found {copies}"):
                app.sources(deps, "windows", self.root)

    def test_missing_and_foreign_binaries(self):
        path = self.fixture("linux")
        with self.assertRaisesRegex(ValueError, "expected a binary"):
            app.sources(path, "windows", self.root)
        (path.parent / "halljoy-linux").unlink()
        with self.assertRaisesRegex(ValueError, "expected a binary"):
            app.sources(path, "linux", self.root)

    def test_old_win32_surface_is_not_part_of_the_application(self):
        path = self.fixture("windows", extra=[app.CORE+"windows_ui_surface.rs"])
        with self.assertRaisesRegex(ValueError, "Win32 reference modules"):
            app.sources(path, "windows", self.root)

    def test_desktop_requires_runtime_consumers_in_both_binaries(self):
        for platform in sorted(app.FULL_DESKTOP):
            for name in ("digital_preview", "pointer_worker", "midi_controls", "overlay_updates"):
                with self.subTest(platform=platform, module=name):
                    path = self.fixture(platform, [app.APP + f"platform/{name}.rs"])
                    with self.assertRaisesRegex(ValueError, f"missing shared modules.*{name}"):
                        app.sources(path, platform, self.root)

    def test_new_shared_code_cannot_silently_run_on_one_host_only(self):
        groups = {os: set(app.HOST_FILES[os]) | app.DESKTOP_REQUIRED for os in app.FULL_DESKTOP}
        self.assertEqual(app.shared_desktop(groups), app.DESKTOP_REQUIRED)
        for platform in sorted(groups):
            extra = app.CORE + f"only_on_{platform}.rs"
            groups[platform].add(extra)
            with self.assertRaisesRegex(ValueError, "mismatch.*only_on_"):
                app.shared_desktop(groups)
            groups[platform].remove(extra)

    def test_foreign_desktop_adapter_is_rejected(self):
        path = self.fixture("linux", extra=["src/HallJoyWindows/src/host.rs"])
        with self.assertRaisesRegex(ValueError, "unexpected adapter"):
            app.sources(path, "linux", self.root)

    def test_native_source_reference_is_detected(self):
        path = self.fixture("windows", extra=["src/HallJoyProject/HallJoy/app.cpp"])
        with self.assertRaisesRegex(ValueError, "unexpected native source"):
            app.sources(path, "windows", self.root)


if __name__ == "__main__":
    unittest.main()
