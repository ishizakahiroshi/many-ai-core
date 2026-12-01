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
CONTRACT = "src/provider_contract.rs"
VENDORED = "rust/src/core_provider_contract.rs"
PIN = "rust/assets/provider/core-contract.rev"


def canonical(data):
    return hashlib.sha256(data.replace(b"\r\n", b"\n")).digest()

def blob(repo, revision, name):
    return subprocess.check_output(["git", "-C", repo, "cat-file", "blob", f"{revision}:{name}"])


def contract_files():
    files = [
        (CONTRACT, VENDORED),
        ("src/provider_launch.rs", "rust/src/core_provider_launch.rs"),
        ("src/provider_session.rs", "rust/src/core_provider_session.rs"),
        ("src/provider_usage.rs", "rust/src/core_provider_usage.rs"),
        ("src/claude_launch.rs", "rust/src/core_claude_launch.rs"),
        ("src/opencode_overlay.rs", "rust/src/wrapper/opencode_overlay.rs"),
        ("src/windows_resume.rs", "rust/src/process/windows_resume.rs"),
    ]
    files.extend((f"src/{name}", f"rust/src/bin/core_contract/{name}") for name in ("core_receipt.rs", "stream-v1.json"))
    files.extend((f"manifests/{name}.json", f"{MANIFESTS}/{name}.json") for name in sorted(NAMES))
    return files


def sync(cli, core):
    revision = subprocess.check_output(["git", "-C", core, "rev-parse", "HEAD"], text=True).strip()
    updates = [(target, blob(core, revision, source)) for source, target in contract_files()]
    updates.append((PIN, (revision + "\n").encode()))
    pending = []
    for target, content in updates:
        path = cli / target
        if path.is_file() and canonical(path.read_bytes()) == canonical(content):
            continue
        dirty = subprocess.check_output(["git", "-C", cli, "status", "--porcelain", "--", target])
        if dirty:
            raise ValueError(f"local changes in {target}; preserve them before syncing")
        pending.append((path, content))
    for path, content in pending:
        path.write_bytes(content)
    print(f"Synced provider sources from Core {revision}.")


def check(cli, core, iris=None):
    errors = []
    revision = (cli / PIN).read_text(encoding="ascii").strip()
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError(f"invalid Core revision in {PIN}")
    for source, target in contract_files():
        pinned = canonical(blob(core, revision, source))
        if any(canonical(path.read_bytes()) != pinned for path in (core / source, cli / target)):
            errors.append("pinned provider contract drift: " + target)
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
    catalog = re.search(r"(?s)\bcatalog!\((.*?)\);", (core / CONTRACT).read_text(encoding="utf-8"))
    ids = re.findall(r'"([a-z-]+)"', catalog.group(1)) if catalog else []
    if set(ids) != NAMES or len(ids) != len(NAMES):
        errors.append("built-in provider catalog drift")
    if canonical((cli / "rust/src/orchestration/core_framing.rs").read_bytes()) != canonical((core / "src/framing.rs").read_bytes()):
        errors.append("framing implementation drift")
    if iris is not None and canonical((core / "src/stream-v1.json").read_bytes()) != canonical((iris / "picker/workers/stream-v1.json").read_bytes()):
        errors.append("picker receipt contract drift")
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--iris", type=Path, help="also check the Iris picker fixture consumer")
    parser.add_argument("--sync-cli", action="store_true", help="copy the committed Core catalog and receipt reader into a CLI checkout and pin their revision")
    args = parser.parse_args()
    try:
        cli = args.cli.resolve()
        core = Path(__file__).resolve().parents[1]
        if args.sync_cli:
            sync(cli, core)
        errors = check(cli, core, args.iris)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print("Failed to inspect pinned sources:", exc, file=sys.stderr)
        return 2
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        return 1
    print(f"Matched {len(NAMES)} historical manifests at {BASE[:12]}, the pinned catalog/overlay implementation and framing/receipt contracts.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
