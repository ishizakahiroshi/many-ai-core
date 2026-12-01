"""Exercise local Core and CLI executables with a compiled-in synthetic child."""
import argparse
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


def check(core, cli, default_core, work):
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR") if key in os.environ}
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TMP", "TEMP", "TMPDIR"):
        env[key] = str(work)
    env["CORE_FIXTURE_PARENT_CANARY"] = "acceptance-only"

    def invoke(command, payload, expected_code):
        data = payload if isinstance(payload, bytes) else json.dumps(payload).encode()
        result = subprocess.run(command, cwd=work, env=env, input=data, capture_output=True, timeout=15)
        if result.returncode != expected_code:
            raise RuntimeError(f"{command[1]} returned {result.returncode}, expected {expected_code}")
        return result

    def expect(condition, label):
        if not condition:
            raise ValueError(label)

    start = ["run-fixture", "--request-stdin", "--events", "ndjson"]
    run_id = "cross-consumer-fixture"
    consume = [cli, "provider", "inspect-core-receipt", run_id]
    cases = {
        "success": ("success", None),
        "status_error": ("failed", "provider_failed"),
        "diagnostic": ("needs_review", "diagnostic_present"),
        "nonzero": ("failed", "provider_failed"),
        "empty": ("unknown", "output_lost"),
        "deadline": ("timed_out", None),
    }
    for case, (outcome, error) in cases.items():
        status = 0 if outcome == "success" else 1
        actual = invoke([core, *start], {"run_id": run_id, "case": case}, status)
        receipt = {"v": 1, "event": "run_finished", "seq": 1, "run_id": run_id,
                   "outcome": outcome, "error": error}
        expect(not actual.stderr and json.loads(actual.stdout) == receipt, f"{case}: Core receipt")
        reader = invoke(consume, actual.stdout, status)
        expect(json.loads(reader.stdout) == {"outcome": outcome}, f"{case}: CLI receipt")
        print(f"{case}: {outcome}")

    bad_streams = [
        {**receipt, "run_id": "other-run"},
        {**receipt, "seq": 2},
        {**receipt, "v": 2},
        {**receipt, "outcome": "success", "error": "provider_failed"},
    ]
    for data in bad_streams:
        expect(not invoke(consume, data, 1).stdout, "malformed receipt reached stdout")

    fixture_request = {"run_id": run_id, "case": "success"}
    for invalid in [{**fixture_request, "executable": "untrusted"}, {**fixture_request, "case": "other"}]:
        expect(not invoke([core, *start], invalid, 2).stdout, "invalid fixture input accepted")
    expect(not invoke([default_core, *start], fixture_request, 2).stdout, "fixture enabled by default")
    request = {"protocol_version": 1, "run_id": run_id, "provider": "antigravity", "mode": "headless",
               "billing": "subscription_required", "permission_preset": "bounded", "profile": "offline-fixture",
               "cwd": str(work), "prompt": "one synthetic turn", "timeout_ms": 5000, "log_policy": "minimal"}
    for binary in (core, default_core):
        held = invoke([binary, "run", "--request-stdin", "--events", "ndjson"], request, 1)
        expect(json.loads(held.stdout)["error"] == "billing_unverified", "live execution gate changed")
    print("Default build, live execution gates and rejected requests/receipts passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("core", "cli", "default-core"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    with TemporaryDirectory() as directory:
        check(args.core.resolve(strict=True), args.cli.resolve(strict=True),
              args.default_core.resolve(strict=True), Path(directory))
