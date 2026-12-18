#!/usr/bin/env python3
import argparse
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "crates/muxy-ui/assets/icons"
SOURCE = ROOT / "crates/muxy-ui/src/icon/orbit.rs"
PROVIDER = "provider-"
NAME = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
ACRONYMS = {"cpu": "CPU", "dna": "DNA", "qr": "QR", "rss": "RSS", "tv": "TV"}


def variant(name):
    return "".join(part[:1].upper() + part[1:] for part in name.split("-"))


def title(name):
    return " ".join(ACRONYMS.get(part, part[:1].upper() + part[1:]) for part in name.split("-"))


def literal(text):
    return json.dumps(text, ensure_ascii=False)


def read(orbit):
    keywords = {}
    for icons in json.loads((orbit / "icons.json").read_text()).values():
        keywords.update(icons)
    files = {path.stem: path for path in (orbit / "svg").glob("*.svg")}
    if set(keywords) != set(files):
        sys.exit(f"icons.json and svg/ disagree: {sorted(set(keywords) ^ set(files))}")
    for name in files:
        if not NAME.match(name) or name.startswith(PROVIDER):
            sys.exit(f"unexpected icon name: {name}")
    return {name: (files[name], " ".join(keywords[name].lower().split())) for name in sorted(files)}


def copy(icons):
    for path in ASSETS.glob("*.svg"):
        if not path.name.startswith(PROVIDER) and path.stem not in icons:
            path.unlink()
    for name, (path, _) in icons.items():
        shutil.copyfile(path, ASSETS / f"{name}.svg")


def generate(icons):
    lines = [
        "#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]",
        "pub enum Icon {",
        *(f"    {variant(name)}," for name in icons),
        "}",
        "",
        "#[derive(Debug)]",
        "pub struct Orbit {",
        "    pub icon: Icon,",
        "    pub name: &'static str,",
        "    pub path: &'static str,",
        "    pub title: &'static str,",
        "    pub keywords: &'static str,",
        "}",
        "",
        f"pub static ICONS: [Orbit; {len(icons)}] = [",
    ]
    for name, (_, keywords) in icons.items():
        lines += [
            "    Orbit {",
            f"        icon: Icon::{variant(name)},",
            f"        name: {literal(name)},",
            f"        path: {literal(f'icons/{name}.svg')},",
            f"        title: crate::l10n::tr_key!({literal(title(name))}),",
            f"        keywords: {literal(keywords)},",
            "    },",
        ]
    lines.append("];")
    SOURCE.write_text("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(
        description="Copy the Orbit icon set into muxy-ui and regenerate its Icon enum."
    )
    parser.add_argument("orbit", type=Path, help="a checkout of github.com/saeedvaziry/orbit-icons")
    icons = read(parser.parse_args().orbit.expanduser().resolve())
    copy(icons)
    generate(icons)
    print(f"synced {len(icons)} icons")


if __name__ == "__main__":
    main()
