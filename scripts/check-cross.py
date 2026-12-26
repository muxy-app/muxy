import os
from pathlib import Path
import subprocess
import sys
import tempfile

TARGETS = {
    "x86_64-unknown-linux-musl": ["ghostty-vt", "fontconfig", "freetype"],
    "x86_64-pc-windows-gnullvm": ["ghostty-vt"],
}

WINDRES = """#!/bin/sh
set -eu
[ "$1" = --input ] && [ "$3" = --output ] || exit 1
exec zig rc /i "$(dirname "$2")" /fo "$4" -- "$2"
"""


def main():
    failed = []
    print("Type checking only. Skips linking, Windows shader compilation and running tests.", flush=True)
    with tempfile.TemporaryDirectory() as tools:
        windres = Path(tools) / "x86_64-w64-mingw32-windres"
        windres.write_text(WINDRES)
        windres.chmod(0o755)
        env = dict(os.environ, PATH=tools + os.pathsep + os.environ["PATH"])
        cache = Path(env.get("CARGO_TARGET_DIR", "target")).resolve() / "zigbuild"
        env.setdefault("CARGO_ZIGBUILD_CACHE_DIR", str(cache))
        for target, libraries in TARGETS.items():
            print(f"{target} skips native build scripts for {', '.join(libraries)}", flush=True)
            command = ["cargo-zigbuild", "clippy", "--locked", "--keep-going", "--target", target]
            if target.endswith("-musl"):
                command.extend(["--config", f'target.{target}.rustflags=["-Ctarget-feature=-crt-static"]'])
            for library in libraries:
                command.extend(["--config", f"target.{target}.{library}.rustc-link-lib=[]"])
            command.extend(["--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"])
            if subprocess.run(command, env=env).returncode:
                failed.append(target)
    if failed:
        sys.exit(f"Cross-check failed for {', '.join(failed)}")


if __name__ == "__main__":
    main()
