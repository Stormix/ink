"""Select the Ink release, if any, in a push to main."""

import os
from pathlib import Path
import re
import subprocess
import tomllib


def git(*args):
    return subprocess.check_output(["git", *args], encoding="utf-8")


def version_at(ref):
    manifest = tomllib.loads(git("show", f"{ref}:Cargo.toml"))
    return manifest["workspace"]["package"]["version"]


def numbers(version):
    return tuple(map(int, version.split(".")))


before = os.environ["BEFORE"]
previous = version_at(before)
version = version_at("HEAD")
if version == previous:
    print(f"Ink is still at {version}")
    raise SystemExit(0)

stable = r"[0-9]+\.[0-9]+\.[0-9]+"
if not re.fullmatch(stable, version) or numbers(version) <= numbers(previous):
    raise SystemExit(f"Expected a stable version higher than {previous}, got {version}")

for tag in git("tag", "--list", "v*").splitlines():
    if re.fullmatch(stable, tag[1:]) and numbers(tag[1:]) > numbers(version):
        raise SystemExit(f"Cannot release {version} after {tag}")

if not git("diff", "--name-only", before, "HEAD", "--", "CHANGELOG.md"):
    raise SystemExit(f"Missing changelog update for {version}")

sections = re.split(r"^## ", Path("CHANGELOG.md").read_text(encoding="utf-8"), flags=re.M)
heading, _, notes = sections[1].partition("\n") if len(sections) > 1 else ("", "", "")
if heading.split()[:1] != [version] or not notes.strip():
    raise SystemExit(f"Expected release notes for {version} at the top of CHANGELOG.md")

Path("notes.md").write_text(notes.strip() + "\n", encoding="utf-8")
with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
    print(f"version={version}", file=output)
