import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("release", ROOT / "scripts/release.py")
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)


class BetaVersionTests(unittest.TestCase):
    def test_shallow_history_is_rejected(self):
        with patch.object(release, "git", return_value="true"):
            with self.assertRaisesRegex(ValueError, "full checkout"):
                release.checkout_version(ROOT)

    def test_version_is_beta_version_file_and_commit_count(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            git_output = {("rev-parse", "--is-shallow-repository"): "false", ("rev-list", "--count", "HEAD"): "1234"}
            with patch.object(release, "git", side_effect=lambda _, *args: git_output[args]):
                (root / "BETA_VERSION").write_text("2.1.0\n")
                self.assertEqual(release.checkout_version(root), "2.1.0-beta.1234")
                for invalid in ("", "2.1", "v2.1.0", "2.1.0-beta"):
                    (root / "BETA_VERSION").write_text(invalid)
                    with self.subTest(base=invalid), self.assertRaises(ValueError):
                        release.checkout_version(root)

    def test_release_versions_reject_other_channels_and_unsafe_paths(self):
        for version in (
            "2.0.0", "2.0.0-beta.0", "2.0.0-beta.001", "2.0.0-beta-1", "2.0-beta.1", "2.0.0.0-beta.1",
            "2.0.0-alpha.1", "2.0.0-beta.1/../x", "2.0.0-beta.1\n", "2.0.0-beta.1-beta.2",
        ):
            with self.subTest(version=version), self.assertRaises(ValueError):
                release.build_number(version)
        self.assertEqual(release.build_number("2.0.0-beta.1000"), "1000")
        self.assertEqual(release.build_number("2.1.0-beta.7"), "7")

    def test_versions_are_stable_or_beta(self):
        self.assertEqual(release.channel("2.1.0"), "stable")
        self.assertEqual(release.channel("2.1.0-beta.7"), "beta")
        for version in ("2.0.0-beta-0", "2.1", "v2.1.0", "2.1.0-rc.1", "2.1.0\n"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                release.channel(version)

    def test_each_channel_installs_as_its_own_app(self):
        keys = ("CFBundleName", "CFBundleIdentifier", "CFBundleShortVersionString", "CFBundleVersion")
        info = release.bundle_info("2.1.0-beta.1234", "1234")
        self.assertEqual([info[key] for key in keys], ["Muxy Beta", "com.muxy-beta.app", "2.1.0", "1234"])
        self.assertNotIn("SUPublicEDKey", info)
        self.assertIn("NSLocalNetworkUsageDescription", info)
        self.assertEqual(info["NSAppTransportSecurity"], {"NSAllowsArbitraryLoadsInWebContent": True})
        [folders] = info["CFBundleDocumentTypes"]
        self.assertEqual(folders["LSItemContentTypes"], ["public.folder"])
        self.assertEqual(folders["LSHandlerRank"], "Alternate")
        [links] = info["CFBundleURLTypes"]
        self.assertEqual(links["CFBundleURLSchemes"], ["muxy-beta"])
        info = release.bundle_info("2.1.0", "1234")
        self.assertEqual([info[key] for key in keys], ["Muxy", "com.muxy.app", "2.1.0", "1234"])
        [links] = info["CFBundleURLTypes"]
        self.assertEqual(links["CFBundleURLSchemes"], ["muxy"])
        self.assertEqual(info["SUPublicEDKey"], "X5YPWvD11Qthw+41DPZQRK8aOYBlPjjfeWW2k3510cY=")
        for version, build in (("2.1.0-beta.1234", "1235"), ("2.1.0", "0"), ("2.1.0", "x")):
            with self.subTest(version=version, build=build), self.assertRaises(ValueError):
                release.bundle_info(version, build)


class ServiceTests(unittest.TestCase):
    def test_each_channel_offers_its_own_folder_services_that_the_app_answers(self):
        provider = (ROOT / "crates/muxy-ui/src/services/macos.rs").read_text()
        titles = []
        for version in ("2.1.0", "2.1.0-beta.1"):
            info = release.bundle_info(version, "1")
            for entry in info["NSServices"]:
                with self.subTest(version=version, message=entry["NSMessage"]):
                    titles.append(entry["NSMenuItem"]["default"])
                    self.assertEqual(entry["NSSendFileTypes"], ["public.folder"])
                    self.assertEqual(entry["NSPortName"], info["CFBundleName"])
                    self.assertIn(f"#[unsafe(method({entry['NSMessage']}:userData:error:))]", provider)
        self.assertEqual(len(set(titles)), 4)


class StampTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for source in [ROOT / "Cargo.toml", ROOT / "Cargo.lock", *ROOT.glob("crates/*/Cargo.toml")]:
            destination = self.root / source.relative_to(ROOT)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, destination)

    def test_stamp_changes_only_workspace_versions_and_is_repeatable(self):
        before = {name: (self.root / name).read_text() for name in ("Cargo.toml", "Cargo.lock")}
        release.stamp_version(self.root, "2.0.0-beta.1234")
        release.stamp_version(self.root, "2.0.0-beta.1234")
        for name, original in before.items():
            self.assertEqual(
                (self.root / name).read_text(),
                original.replace('version = "2.0.0-beta-0"', 'version = "2.0.0-beta.1234"'),
            )


@unittest.skipIf(os.name == "nt", "The release publisher runs in Bash on Ubuntu")
class PublishTests(unittest.TestCase):
    def test_both_channels_require_upload_and_checksum_both_windows_archives(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            scripts = root / "scripts"
            scripts.mkdir()
            for name in ("publish-release.sh", "release.py"):
                shutil.copy(ROOT / "scripts" / name, scripts / name)
            (scripts / "publish-update.py").touch()
            (root / "BETA_VERSION").write_text("2.6.0\n")

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

            git("init", "-q", "-b", "main")
            git("-c", "user.name=Muxy", "-c", "user.email=muxy@example.com", "-c", "commit.gpgSign=false",
                "commit", "-q", "--allow-empty", "-m", "beta")
            git("-c", "tag.gpgSign=false", "tag", "v2.6.0-beta.1")
            git("remote", "add", "origin", str(root))
            gh = root / "gh"
            gh.write_text("""#!/usr/bin/env python3
import json, sys
from pathlib import Path
if sys.argv[1:3] == ["release", "upload"]:
    names = sys.argv[sys.argv.index("--clobber") + 1:]
    Path("uploads.json").write_text(json.dumps([{"name": n, "size": Path(n).stat().st_size} for n in names]))
elif sys.argv[1:3] == ["release", "view"]:
    if sys.argv[-1] != "assets":
        sys.exit(1)
    print(json.dumps({"assets": json.loads(Path("uploads.json").read_text())}))
""")
            gh.chmod(0o755)
            env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"], GITHUB_SHA=git("rev-parse", "HEAD"),
                       GITHUB_REF="refs/heads/main", GITHUB_REPOSITORY="muxy-app/muxy", BETA_TAG="v2.6.0-beta.1",
                       RELEASE_NOTES="Portable Windows release", DRAFT="true")
            for version in ("2.6.0", "2.6.0-beta.1"):
                with self.subTest(version=version):
                    artifacts = root / version
                    artifacts.mkdir()
                    names = ["install-muxy.sh", "install-desktop-linux.py", "muxy-desktop.apparmor",
                             f"muxy-mobile-{version}-ios.zip", f"muxy-mobile-{version}-android.zip", f"muxy-mobile-{version}.json"]
                    stable = release.channel(version) == "stable"
                    for arch, deb_arch in (("arm64", "arm64"), ("x86_64", "amd64")):
                        names += [f"muxy-{version}-linux-{arch}.tar.gz", f"muxy-desktop-{version}-linux-{arch}.tar.gz",
                                  f"Muxy-{version}-linux-{arch}.AppImage", f"muxy-desktop{'' if stable else '-beta'}_{version}_{deb_arch}.deb"]
                        if stable or arch == "arm64":
                            names += [f"Muxy-{version}-{arch}.dmg", f"muxy-{version}-macos-{arch}.zip"]
                        if stable:
                            names.append(f"appcast-{arch}.xml")
                    for name in names:
                        (artifacts / name).write_bytes(b"release")
                    command = ["bash", str(scripts / "publish-release.sh"), version, str(artifacts)]
                    windows = [f"muxy-{version}-windows-{arch}.zip" for arch in ("arm64", "x86_64")]
                    for name in windows:
                        (artifacts / name).write_bytes(name.encode())
                    for name in windows:
                        (artifacts / name).unlink()
                        result = subprocess.run(command, env=env, capture_output=True, text=True)
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn(f"missing regular release asset: {name}", result.stderr)
                        self.assertFalse((artifacts / "uploads.json").exists())
                        (artifacts / name).write_bytes(name.encode())
                    subprocess.run(command, env=env, check=True, capture_output=True)
                    uploads = {asset["name"] for asset in json.loads((artifacts / "uploads.json").read_text())}
                    self.assertIn("SHA256SUMS", uploads)
                    checksums = (artifacts / "SHA256SUMS").read_text().splitlines()
                    for name in windows:
                        self.assertIn(name, uploads)
                        self.assertIn(f"{hashlib.sha256(name.encode()).hexdigest()}  {name}", checksums)


if __name__ == "__main__":
    unittest.main()
