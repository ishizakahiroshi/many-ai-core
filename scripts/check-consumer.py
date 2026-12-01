"""Check the provider and framing sources actually present in both local build trees."""
import argparse
import hashlib
import re
import subprocess
import sys
from pathlib import Path

BASE = "9ffaa297ba9cf5dd8176280de19ceeb6d8ffc14c"
MANIFESTS = "rust/assets/provider/manifests"
NAMES = {"claude", "codex", "copilot", "cursor-agent", "opencode", "grok", "command-code"}


def canonical(data):
    return hashlib.sha256(data.replace(b"\r\n", b"\n")).digest()


def check(cli, core):
    errors = []
    for folder in (cli / MANIFESTS, core / "manifests"):
        if {p.stem for p in folder.glob("*.json")} != NAMES:
            errors.append("provider set changed in " + str(folder))
    for name in sorted(NAMES):
        rel = f"{MANIFESTS}/{name}.json"
        pinned = subprocess.check_output(["git", "-C", cli, "cat-file", "blob", f"{BASE}:{rel}"])
        expected = canonical(pinned)
        for path in [cli / rel, core / "manifests" / f"{name}.json"]:
            if canonical(path.read_bytes()) != expected:
                errors.append(f"manifest drift: {path}")
    for source in (cli / "rust/src/profile/registry.rs", core / "src/registry.rs"):
        inclusions = re.findall(r'include_(?:str|bytes)!\("[^"]*/manifests/([^/"]+)\.json"\)', source.read_text(encoding="utf-8"))
        if set(inclusions) != NAMES or len(inclusions) != len(NAMES):
            errors.append(f"registry inclusion drift: {source}")
    if canonical((cli / "rust/src/orchestration/core_framing.rs").read_bytes()) != canonical((core / "src/framing.rs").read_bytes()):
        errors.append("framing implementation drift")
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    args = parser.parse_args()
    try:
        errors = check(args.cli.resolve(), Path(__file__).resolve().parents[1])
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print("Failed to inspect pinned sources:", exc, file=sys.stderr)
        return 2
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        return 1
    print(f"Matched {len(NAMES)} manifests, both registration lists and the shared line framer against {BASE[:12]}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
