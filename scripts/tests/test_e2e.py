import os
from pathlib import Path
import subprocess
import tempfile
import unittest


DRIVER = Path(__file__).resolve().parents[1] / "e2e" / "e2e"


@unittest.skipIf(os.name == "nt", "The host driver runs in Bash")
class E2eTests(unittest.TestCase):
    def calls(self, commands):
        with tempfile.TemporaryDirectory() as work:
            result = subprocess.run(
                ["bash", "-c", r"""
                    git() { pwd; }
                    swiftvm() {
                        printf '%s\0' "$@" '' >> calls
                        case "$*" in
                            *import-source.ps1) echo 'Source ready' ;;
                            *muxy-vm-build.ps1) echo 'muxy-server: {}' ;;
                            control*) echo '{"results":[{"look":{"elements":[
                                {"name":"gamma","role":"tab","number":2},
                                {"name":"gamma","role":"item","number":5},
                                {"name":"gamma","role":"item","number":7}
                            ]}}]}' ;;
                        esac
                    }
                    source "$1" help >/dev/null
                    mkdir logs
                """ + commands, "test", DRIVER],
                cwd=work, capture_output=True, text=True,
                env={**os.environ, "MUXY_E2E_PACKAGE": "test-desktop", "MUXY_E2E_BINARY": "test-app"},
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            data = (Path(work) / "calls").read_text()
            return [call.split("\0") for call in data.split("\0\0") if call]

    def test_build_and_launch_receive_the_same_app_selection(self):
        for platform, setup in [("wayland", "up_unix"), ("windows", "up_windows")]:
            with self.subTest(platform=platform):
                vm = f"muxy-e2e-test-{platform}"
                calls = self.calls(f"{setup} {vm} test .\nguest {vm} launch")
                build = "muxy-vm-build.ps1" if platform == "windows" else "muxy-vm-build"
                for step in (build, "launch"):
                    call, = [args for args in calls if args[0] == "exec" and args[-1].endswith(step)]
                    options = call[:call.index("--")]
                    values = [options[i + 1] for i, arg in enumerate(options) if arg == "--env"]
                    self.assertIn("MUXY_E2E_PACKAGE=test-desktop", values)
                    self.assertIn("MUXY_E2E_BINARY=test-app", values)

    def test_named_click_scopes_to_the_app_and_counts_only_matching_roles(self):
        for platform in ("wayland", "macos", "windows"):
            with self.subTest(platform=platform):
                first, click = self.calls(
                    f"cmd_click_element muxy-e2e-test-{platform} gamma --role item --nth 2"
                )
                self.assertEqual(first[first.index("--app") + 1], "test-app")
                self.assertEqual(click, ["control", f"vm-{platform}", "click", "7"])
