"""Sign the platform programs as one disposable iPhone app and relay its console to platforms.rs."""

import hashlib
import json
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path

CTL = ["/usr/bin/xcrun", "devicectl"]
# In seconds, for all that comes before the app is gone from the iPhone again. platforms.rs kills this script after 1200, which would
# leave it there.
LIMIT = 1000


def iphone():
    data = subprocess.check_output([*CTL, "list", "devices", "--quiet", "--json-output", "-"])
    phones = []
    for device in json.loads(data)["result"]["devices"]:
        props = device["properties"]
        hardware = props["hardware"]
        if (hardware["fidelity"] == "physical" and hardware["productFamily"] == "iPhone"
                and props["connection"].get("transportType") == "wired"):
            phones.append(hardware["udid"])
    if len(phones) != 1:
        sys.exit(f"expected one USB iPhone, found {len(phones)}")
    return phones[0]


def identities():
    """The certificates that this Mac has a key for, by their SHA-1, which is also how `codesign` finds one."""
    said = subprocess.check_output(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"], text=True)
    return set(re.findall(r"^ *\d+\) ([0-9A-F]{40}) ", said, re.MULTILINE))


def provision(app, device, bundle):
    """Gives the app a profile. Returns its entitlements, and the identity to sign with, which has to be one of the profile's."""
    own = identities()
    now = datetime.now(timezone.utc).replace(tzinfo=None)  # As a property list has dates.
    profiles = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"
    for path in profiles.glob("*.mobileprovision"):
        profile = plistlib.loads(subprocess.check_output(["/usr/bin/security", "cms", "-D", "-i", path]))
        if profile["ExpirationDate"] <= now:
            continue
        signers = [hashlib.sha1(it).hexdigest().upper() for it in profile["DeveloperCertificates"]]
        signer = next((it for it in signers if it in own), None)
        rights = profile["Entitlements"]
        prefix, _, pattern = rights.get("application-identifier", "").partition(".")
        if (signer and device in profile.get("ProvisionedDevices", []) and rights.get("get-task-allow")
                and pattern.endswith("*") and bundle.startswith(pattern[:-1])):
            shutil.copyfile(path, app / "embedded.mobileprovision")
            entitlements = app.parent / "entitlements.plist"
            entitlements.write_bytes(plistlib.dumps({
                "application-identifier": f"{prefix}.{bundle}",
                "com.apple.developer.team-identifier": rights["com.apple.developer.team-identifier"],
            }))
            return entitlements, signer
    sys.exit("install a wildcard development profile for the USB iPhone in Xcode, with a certificate whose key is on this Mac")


def run(folder, target, work):
    end = time.monotonic() + LIMIT
    device = iphone()
    bundle = f"ai.kixel.mir2llvm.test-{uuid.uuid4()}"
    app = work / "Test.app"
    images = app / "Frameworks"
    images.mkdir(parents=True)
    entitlements, signer = provision(app, device, bundle)
    (app / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": "Test",
        "CFBundleIdentifier": bundle,
        "CFBundleName": "Test",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": "1.0",
        "CFBundleVersion": "1",
        "UIApplicationSceneManifest": {"UIApplicationSupportsMultipleScenes": False},
    }))
    subprocess.run(["/usr/bin/xcrun", "--sdk", "iphoneos", "clang", "-target", target,
                    "-fobjc-arc", "-framework", "UIKit", "-framework", "Foundation",
                    Path(__file__).with_suffix(".m"), "-o", app / "Test"], check=True)
    programs = folder / "programs.txt"
    shutil.copy(programs, app)
    sign = ["/usr/bin/codesign", "--force", "--sign", signer]
    for name in programs.read_text().splitlines():
        shutil.copy(folder / name, images / f"{name}.dylib")
    for library in folder.glob("*.dylib"):
        shutil.copy(library, images)
    for image in images.iterdir():
        subprocess.run([*sign, image], check=True)
    subprocess.run([*sign, "--entitlements", entitlements, app], check=True)
    report = work / "launch.json"
    try:
        subprocess.run([*CTL, "device", "install", "app", "--device", device, app], check=True,
                       timeout=max(1, end - time.monotonic()))
        subprocess.run([*CTL, "device", "process", "launch", "--device", device, "--console",
                        "--json-output", report, bundle], check=True, timeout=max(1, end - time.monotonic()))
        result = json.loads(report.read_text())["result"]["terminationResult"]
        if result.get("exitCode") != 0:
            sys.exit(f"iPhone test app failed: {result}")
    finally:
        subprocess.run([*CTL, "device", "uninstall", "app", "--device", device, bundle], check=True, timeout=100)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        run(Path(sys.argv[1]), sys.argv[2], Path(work))
