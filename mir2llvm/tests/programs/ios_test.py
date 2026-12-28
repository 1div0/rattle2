"""Tests what ios.py picks and how it cleans up, on any host and without an iPhone: all that it runs is a stand-in."""

import hashlib
import json
import plistlib
import subprocess
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

import ios

PHONE = "phone"
KEYS = [b"revoked", b"other team", b"own"]
PRINTS = [hashlib.sha1(it).hexdigest().upper() for it in KEYS]
DAY = timedelta(days=1)


def profile(name, days=1, certificates=(KEYS[2],), **more):
    now = datetime.now(timezone.utc).replace(tzinfo=None, microsecond=0)
    return plistlib.dumps({
        "Name": name,
        "ExpirationDate": now + days * DAY,
        "DeveloperCertificates": list(certificates),
        "ProvisionedDevices": [PHONE],
        "Entitlements": {
            "application-identifier": "TEAM.ai.kixel.*",
            "com.apple.developer.team-identifier": "TEAM",
            "get-task-allow": True,
        },
    } | more)


class Ios(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.profiles = self.home / "Library/Developer/Xcode/UserData/Provisioning Profiles"
        self.profiles.mkdir(parents=True)
        self.ran = []
        for name, stand_in in [("check_output", self.output), ("run", self.start)]:
            patch = mock.patch.object(subprocess, name, stand_in)
            patch.start()
            self.addCleanup(patch.stop)
        home = mock.patch.object(Path, "home", return_value=self.home)
        home.start()
        self.addCleanup(home.stop)
        self.install = lambda: None
        self.launch = lambda report: report.write_text('{"result": {"terminationResult": {"exitCode": 0}}}')

    def output(self, command, text=False):
        if "find-identity" in command:
            lines = [f'  {at}) {it} "Apple Development: A (B)"' for at, it in enumerate(PRINTS[1:], 1)]
            return "\n".join(lines) + "\n     2 valid identities found\n"
        if "cms" in command:
            return Path(command[-1]).read_bytes()
        phone = {"hardware": {"fidelity": "physical", "productFamily": "iPhone", "udid": PHONE},
                 "connection": {"transportType": "wired"}}
        return json.dumps({"result": {"devices": [{"properties": phone}]}})

    def start(self, command, check, timeout=None):
        self.ran.append(([str(it) for it in command], timeout))
        if "install" in command:
            self.install()
        if "launch" in command:
            self.launch(command[command.index("--json-output") + 1])

    def provision(self, *profiles):
        """The identity and the name of the profile that it takes of these."""
        for at, text in enumerate(profiles):
            (self.profiles / f"{at}.mobileprovision").write_bytes(text)
        app = self.home / "Test.app"
        app.mkdir()
        _, signer = ios.provision(app, PHONE, "ai.kixel.test")
        return signer, plistlib.loads((app / "embedded.mobileprovision").read_bytes())["Name"]

    def test_passes_over_a_profile_that_has_expired(self):
        self.assertEqual(self.provision(profile("old", days=-1), profile("new")), (PRINTS[2], "new"))

    def test_signs_with_a_certificate_of_the_profile(self):
        self.assertEqual(self.provision(profile("own", certificates=[KEYS[0], KEYS[2]])), (PRINTS[2], "own"))

    def test_passes_over_a_profile_without_a_key(self):
        self.assertEqual(self.provision(profile("a", certificates=[KEYS[0]]), profile("b")), (PRINTS[2], "b"))

    def test_refuses_when_none_is_left(self):
        with self.assertRaisesRegex(SystemExit, "install a wildcard development profile"):
            self.provision(profile("old", days=-1), profile("a", certificates=[KEYS[0]]))

    def run_app(self):
        (self.profiles / "own.mobileprovision").write_bytes(profile("own"))
        folder, work = self.home / "programs", self.home / "work"
        for it in [folder, work]:
            it.mkdir()
        (folder / "programs.txt").write_text("")
        ios.run(folder, "arm64-apple-ios16.0.0", work)

    def check_uninstalled(self, after):
        (last, timeout), (command, limit) = self.ran[-2:]
        self.assertIn(after, last)
        self.assertIn("uninstall", command)
        self.assertRegex(command[-1], "^ai.kixel.mir2llvm.test-")
        self.assertTrue(900 < timeout <= ios.LIMIT, timeout)
        # `ALL` in platforms.rs has it killed after 1200 seconds.
        self.assertLessEqual(ios.LIMIT + limit, 1100)

    def test_signs_and_uninstalls(self):
        self.run_app()
        self.check_uninstalled("launch")
        signed = [it for it, _ in self.ran if "/usr/bin/codesign" in it]
        self.assertEqual({it[it.index("--sign") + 1] for it in signed}, {PRINTS[2]})

    def test_uninstalls_an_app_that_hangs(self):
        def launch(report):
            raise subprocess.TimeoutExpired("devicectl", 1)

        self.launch = launch
        with self.assertRaises(subprocess.TimeoutExpired):
            self.run_app()
        self.check_uninstalled("launch")

    def test_uninstalls_what_was_half_installed(self):
        def install():
            raise subprocess.TimeoutExpired("devicectl", 1)

        self.install = install
        with self.assertRaises(subprocess.TimeoutExpired):
            self.run_app()
        self.check_uninstalled("install")


if __name__ == "__main__":
    unittest.main()
