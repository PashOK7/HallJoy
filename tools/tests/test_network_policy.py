import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location(
    "network_policy", ROOT / "src/HallJoyProject/tests/network_policy_static_audit.py")
policy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(policy)


class NetworkPolicyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.files = policy.read(ROOT)

    def errors(self, name, change):
        files = dict(self.files)
        files[name] = change(files.get(name, ""))
        self.assertNotEqual(files[name], self.files.get(name), "the change must apply")
        return policy.source_errors(files)

    def test_the_checkout_follows_the_policy(self):
        self.assertEqual(policy.main(), 0)

    def test_new_network_use_is_found(self):
        name = "HallJoyApp/src/desktop_new.rs"
        for line in ('"https://telemetry.example.org/collect"', '"http://192.168.0.1/"', "TcpStream::connect(address)",
                     "UdpSocket::bind(address)", 'Command::new("curl")', "Command::new(browser)",
                     'open("https://github.com/PashOK7/HallJoy")', "reqwest::get(url)"):
            self.assertTrue(self.errors(name, lambda _: line), line)
        page = "HallJoyApp/catalog/input_overlay.html"
        for line in ("navigator.sendBeacon('/x')", "new WebSocket(url)", "fetch('https://example.org')"):
            self.assertTrue(self.errors(page, lambda text: text + line), line)

    def test_another_update_source_is_found(self):
        for old, new in (("PashOK7/HallJoy", "d9911/HallJoy"), ("api.github.com", "api.mirror.org"),
                         ("REPOSITORY: &str", "REPOSITORIES: [&str; 2]")):
            self.assertTrue(self.errors(policy.UPDATE_CHECK, lambda text: text.replace(old, new)), new)

    def test_a_listener_outside_this_computer_is_found(self):
        for new in ("Ipv4Addr::UNSPECIFIED", "address"):
            self.assertTrue(self.errors(policy.OVERLAY, lambda text: text.replace("Ipv4Addr::LOCALHOST", new)), new)

    def test_a_request_outside_the_settings_is_found(self):
        self.assertTrue(self.errors(policy.UPDATES, lambda text: text.replace(
            "let network = self.network;", "let network = host::releases;")))
        self.assertTrue(self.errors(policy.UPDATES, lambda text: text.replace("requests_follow_the_settings", "x")))
        for option in ("AT_STARTUP", "DAILY"):
            self.assertTrue(self.errors(policy.UPDATES, lambda text: text.replace(
                f'{option}) == Some("1")', f'{option}) != Some("0")')), option)

    def test_network_crates_and_open_workflows_are_found(self):
        self.assertEqual(policy.crate_errors("x", {"serde", "url", "webbrowser"}), [])
        self.assertEqual(len(policy.crate_errors("x", {"reqwest", "hyper-util", "sentry-core", "rustls"})), 4)
        good = "on: push\npermissions:\n  contents: read\n\njobs:\n  x:\n    steps:\n      - uses: a/b@" + "0" * 40 + "\n"
        self.assertEqual(policy.workflow_errors("x", good), [])
        for bad in (good.replace("0" * 40, "v4"), good.replace("contents: read", "contents: write"),
                    good.replace("permissions:\n  contents: read\n", ""),
                    good.replace("  contents: read\n", "  contents: read\n  packages: write\n"),
                    good.replace("on: push", "on:\n  pull_request_target:")):
            self.assertTrue(policy.workflow_errors("x", bad), bad)


if __name__ == "__main__":
    unittest.main()
