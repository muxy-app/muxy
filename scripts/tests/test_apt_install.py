import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
STUBS = {
    "sudo": 'exec "$@"',
    "sleep": ":",
    "sed": ":",
    "timeout": """
shift
[[ "$1" == 0 ]] || export LIMITED=" limited"
shift
exec "$@"
""",
    "apt-get": """
STEP=update
[[ "$*" != *" install "* ]] || STEP=install
[[ "$*" != *" --download-only "* ]] || STEP=download
echo "$STEP${LIMITED:-}" >> "$STUB_CALLS"
if [[ "$STEP" == download && -n "${LIMITED:-}" && "$(grep -c download "$STUB_CALLS")" -le "$STUB_SLOW" ]]; then
    exit 124
fi
""",
}


@unittest.skipIf(sys.platform == "win32", "apt only runs on Linux")
class AptInstallTests(unittest.TestCase):
    def install(self, slow_downloads):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for name, body in STUBS.items():
                stub = directory / name
                stub.write_text(f"#!/bin/bash\n{body}\n")
                stub.chmod(0o755)
            calls = directory / "calls"
            result = subprocess.run(
                ["bash", ROOT / "scripts/apt-install.sh", "cmake"],
                env={**os.environ, "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}", "GITHUB_ACTIONS": "",
                     "STUB_CALLS": str(calls), "STUB_SLOW": str(slow_downloads)},
                capture_output=True, text=True, timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            return calls.read_text().splitlines()

    def test_a_slow_download_is_cut_off_and_retried_without_ever_limiting_the_installation(self):
        self.assertEqual(self.install(1), ["update limited", "download limited"] * 2 + ["install"])

    def test_a_network_that_stays_slow_delays_the_build_instead_of_failing_it(self):
        self.assertEqual(self.install(9), ["update limited", "download limited"] * 2 + ["update", "download", "install"])


if __name__ == "__main__":
    unittest.main()
