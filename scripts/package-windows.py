#!/usr/bin/env python3
"""Package a Windows release build as muxy-VERSION-windows-ARCH.zip."""

import argparse
from pathlib import Path
import shutil
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

import release  # noqa: E402

BINARIES = ("muxy-app.exe", "muxy.exe", "muxy-server.exe")
ARCHES = ("x86_64", "arm64")


def package(version, arch, binaries, output):
    """Verify the packaged executables before moving the release ZIP into place."""
    release.channel(version)
    if arch not in ARCHES:
        raise ValueError(f"unknown Windows architecture {arch}")
    output.mkdir(parents=True, exist_ok=True)
    folder = f"muxy-{version}-windows-{arch}"
    destination = output / f"{folder}.zip"
    temporary = tempfile.mkdtemp(dir=output)
    try:
        archive = Path(temporary) / destination.name
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zipped:
            for name in BINARIES:
                zipped.write(binaries / name, f"{folder}/{name}")
            notices = ("LICENSE", "NOTICE", "crates/muxy-server/src/detection/THIRD_PARTY.md",
                       "crates/muxy-server/src/detection/LICENSE-herdr")
            zipped.writestr(f"{folder}/LICENSE", b"\n".join((ROOT / path).read_bytes() for path in notices))
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(temporary)
        for name in BINARIES:
            release.check_build(version, Path(temporary) / folder / name)
        archive.replace(destination)
    finally:
        shutil.rmtree(temporary, ignore_errors=True)
    return destination


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("arch", choices=ARCHES)
    parser.add_argument("binaries", type=Path, help="the folder Cargo built the release into")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(package(args.version, args.arch, args.binaries, args.output))


if __name__ == "__main__":
    main()
