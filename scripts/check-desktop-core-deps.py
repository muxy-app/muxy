import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def check(metadata):
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    graph = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    pending = [member for member in metadata["workspace_members"] if names[member] == "muxy-desktop-core"]
    if not pending:
        raise ValueError("muxy-desktop-core is missing from the workspace")
    visited = set()
    while pending:
        package = pending.pop()
        if package in visited:
            continue
        visited.add(package)
        name = names[package]
        if name.startswith(("gpui", "rune", "muxy-ui")) or name in {"muxy-app", "muxy-app-next"}:
            raise ValueError(f"muxy-desktop-core depends on forbidden package {name}")
        for dep in graph[package]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                pending.append(dep["pkg"])


if __name__ == "__main__":
    try:
        check(json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--all-features", "--format-version=1"], cwd=ROOT)))
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
