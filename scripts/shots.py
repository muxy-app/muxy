#!/usr/bin/env -S uv run --no-project --with pillow python
import argparse
import filecmp
import os
import shutil
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from functools import reduce
from html import escape
from pathlib import Path
from time import monotonic
from urllib.parse import quote

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
MODULE = Path("crates/muxy-app/src/model/tests/screenshots.rs")
TEST = "model::tests::screenshots::render_screens"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def archive(rev, folder):
    commit = git("rev-parse", "--verify", "--end-of-options", f"{rev}^{{commit}}")
    folder.mkdir()
    tar = folder.with_suffix(".tar")
    git("archive", "--format=tar", "-o", tar, commit)
    subprocess.run(["tar", "-xf", tar, "-C", folder], check=True)
    test = folder / MODULE
    if not test.is_file() or "fn render_screens(" not in test.read_text():
        sys.exit(f"{rev} ({commit[:8]}) does not contain the capture test {TEST}")
    return commit


def capture(source, dest, commit):
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target/shots")).resolve()
    env = dict(os.environ, MUXY_SHOTS=str(dest), CARGO_TARGET_DIR=str(target), SEED="0")
    env.pop("RUSTUP_TOOLCHAIN", None)
    rust_bin = Path(env.get("CARGO_HOME", Path.home() / ".cargo")) / "bin"
    if (rust_bin / "rustup").is_file():
        env["PATH"] = str(rust_bin) + os.pathsep + env["PATH"]
    print(f"Capturing {commit[:8]}", flush=True)
    for path in source.rglob("*"):
        if not path.is_symlink():
            os.utime(path)
    subprocess.run(
        ["cargo", "test", "--locked", "-p", "muxy-app", "--all-features", TEST,
         "--", "--ignored", "--exact"],
        env=env, cwd=source, check=True,
    )
    if not any(dest.glob("*.png")):
        sys.exit(f"{commit[:8]} did not run {TEST} or produced no PNGs")


def difference(a, b, dest):
    if filecmp.cmp(a, b, shallow=False):
        with Image.open(a) as image:
            Image.new("1", image.size).save(dest)
        return 0
    with Image.open(a) as left, Image.open(b) as right:
        size = max(left.width, right.width), max(left.height, right.height)
        bounds = (0, 0, *size)
        delta = ImageChops.difference(left.convert("RGBA").crop(bounds), right.convert("RGBA").crop(bounds))
        mask = reduce(ImageChops.lighter, delta.split())
        count = size[0] * size[1] - mask.histogram()[0]
        mask.point([0] + [255] * 255).save(dest)
        return count if left.size == right.size else "resized"


def gallery(folder, labels):
    changed, same = [], []
    (folder / "diff").mkdir()
    names = {p.name for side in ("a", "b") for p in (folder / side).glob("*.png")}
    for name in sorted(names):
        a, b, diff = (folder / side / name for side in ("a", "b", "diff"))
        title = escape(Path(name).stem)
        pixels = None
        if not a.exists() or not b.exists():
            status = "added" if b.exists() else "removed"
        else:
            pixels = difference(a, b, diff)
            status = f"{pixels:,} pixels" if isinstance(pixels, int) else pixels
        figures = []
        for label, path in zip(("A", "B", "Pixel diff"), (a, b, diff)):
            url = quote(path.relative_to(folder).as_posix())
            image = f'<a href="{url}"><img loading="lazy" alt="{title} {label}" src="{url}"></a>'
            figures.append(f'<figure><figcaption>{label}</figcaption>{image if path.exists() else "—"}</figure>')
        row = f'<div>{"".join(figures)}</div>'
        if pixels == 0:
            same.append(f'<details><summary>{title}</summary>{row}</details>')
        else:
            changed.append(f'<section><h2>{title} · {status}</h2>{row}</section>')
    counts = f"{len(changed)} changed · {len(same)} identical"
    (folder / "index.html").write_text(f"""<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Muxy screenshots</title>
<style>
body{{font:16px system-ui;background:#17181b;color:#eceef3;margin:3vw}}
h1{{font-size:24px}} h2{{font-size:18px;margin-top:2em}}
div{{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px}}
figure{{margin:0}} figcaption{{color:#bbc1cc;margin-bottom:8px}}
img{{width:100%;cursor:zoom-in}} summary{{cursor:pointer;color:#a6ceff;line-height:1.7}}
</style>
<h1>Muxy · {counts}</h1><p>A · {labels[0]} &nbsp; B · {labels[1]}</p>
{"".join(changed)}
<h2>Identical</h2>{"".join(same)}</html>""", encoding="utf-8")
    print(counts)


@contextmanager
def output_directory(path):
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    fd = os.open(path.anchor or ".", flags)
    try:
        for part in path.parts[bool(path.anchor):]:
            try:
                os.mkdir(part, dir_fd=fd)
            except FileExistsError:
                pass
            child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        if os.listdir(fd):
            sys.exit(f"Output directory is not empty: {path}")
        yield fd
    finally:
        os.close(fd)


def publish(source, directory):
    for path in source.iterdir():
        if path.is_dir():
            os.mkdir(path.name, dir_fd=directory)
            child = os.open(path.name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory)
            try:
                publish(path, child)
            finally:
                os.close(child)
        else:
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            with path.open("rb") as src, os.fdopen(os.open(path.name, flags, 0o666, dir_fd=directory), "wb") as dest:
                shutil.copyfileobj(src, dest)


def main():
    parser = argparse.ArgumentParser(description="Compare two Muxy revisions headlessly on macOS.")
    parser.add_argument("revA")
    parser.add_argument("revB")
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    start = monotonic()
    if sys.platform != "darwin":
        sys.exit("Headless Metal capture requires macOS")
    with output_directory(args.out) as output, tempfile.TemporaryDirectory() as tmp:
        a, b, results = (Path(tmp) / name for name in ("a", "b", "results"))
        commits = archive(args.revA, a), archive(args.revB, b)
        for folder, commit in zip((a, b), commits):
            capture(folder, results / folder.name, commit)
        labels = [f"{escape(rev)} ({commit[:8]})" for rev, commit in zip((args.revA, args.revB), commits)]
        gallery(results, labels)
        publish(results, output)
    print(f"{args.out / 'index.html'} in {monotonic() - start:.1f}s")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
