"""Exercise local Core and CLI executables with a compiled-in synthetic child."""
import argparse
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from threading import Timer


def check_windows_tree(core, cli, work, env):
    import ctypes
    from ctypes import wintypes

    api = ctypes.WinDLL("kernel32", use_last_error=True)
    api.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    api.OpenProcess.restype = wintypes.HANDLE
    api.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    api.WaitForSingleObject.restype = wintypes.DWORD
    api.CloseHandle.argtypes = [wintypes.HANDLE]
    api.CloseHandle.restype = wintypes.BOOL
    run_id = "os-job-fixture"
    cases = (("tree_cancel", "canceled"), ("tree_deadline", "timed_out"),
             ("wrong_id", "unknown"), ("owner_exited", None))
    for scenario, expected in cases:
        data = {"run_id": run_id, "case": "tree_deadline" if scenario == "tree_deadline" else "tree_cancel"}
        command = [core, "run-fixture", "--controlled-stdin", "--events", "ndjson"]
        with subprocess.Popen(command, cwd=work, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
            watchdog = Timer(12, process.kill)
            watchdog.start()
            handles = []
            try:
                process.stdin.write(json.dumps(data).encode() + b"\n")
                process.stdin.flush()
                first = process.stdout.readline()
                started = json.loads(first)
                ids = started["fixture_member_ids"]
                if started["fixture_active_members"] != 2 or len(set(ids)) != 2:
                    raise ValueError("expected two live members")
                for pid in ids:
                    handle = api.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE only
                    if not handle:
                        raise ctypes.WinError(ctypes.get_last_error())
                    handles.append(handle)
                    if api.WaitForSingleObject(handle, 0) != 258:  # WAIT_TIMEOUT: still alive
                        raise ValueError("fixture already stopped before the request")
                control = None
                if scenario == "owner_exited":
                    process.kill()
                elif scenario != "tree_deadline":
                    target = "other" if scenario == "wrong_id" else run_id
                    control = json.dumps({"run_id": target, "control": "cancel"}).encode() + b"\n"
                tail, stderr = process.communicate(control, timeout=8)
                if any(api.WaitForSingleObject(handle, 2000) != 0 for handle in handles):
                    raise ValueError("an observed fixture process survived")
                if expected is not None:
                    terminal = json.loads(tail)
                    if (terminal["outcome"] != expected or terminal["fixture_active_members"] != 0
                            or terminal["fixture_pipes_drained"] is not True or stderr or process.returncode != 1):
                        raise ValueError("Core tree outcome or teardown evidence mismatch")
                elif tail or process.returncode == 0:
                    raise ValueError("abandoned run produced a terminal receipt")
                interpreted = subprocess.run([cli, "provider", "inspect-core-receipt", run_id], cwd=work,
                                             env=env, input=first + tail, capture_output=True, timeout=5)
                if interpreted.returncode != 1 or (json.loads(interpreted.stdout) if interpreted.stdout else None) != (
                        {"outcome": expected} if expected else None):
                    raise ValueError("CLI tree receipt mismatch")
                print(f"{scenario}: 2 live process handles, both exited; {expected or 'incomplete receipt'}")
            finally:
                watchdog.cancel()
                for handle in handles:
                    api.CloseHandle(handle)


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

    # V1 has no grant event. Both readers must retain the permission state
    # across ordinary progress and distinguish invalid success from valid review.
    for sequence, outcome, valid in [
        (["progress"], "success", True),
        (["permission_requested", "progress"], "success", False),
        (["permission_denied", "progress"], "success", False),
        (["permission_requested"], "needs_review", True),
        (["permission_requested", "permission_denied"], "failed", True),
    ]:
        names = ["run_started", *sequence, "run_finished"]
        events = [{"v": 1, "run_id": run_id, "seq": i, "event": name}
                  for i, name in enumerate(names, 1)]
        events[-1]["outcome"] = outcome
        stream = b"".join(json.dumps(event).encode() + b"\n" for event in events)
        for reader, invalid_code in [([default_core, "inspect-receipt", "--run-id", run_id], 2), (consume, 1)]:
            code = (0 if outcome == "success" else 1) if valid else invalid_code
            result = invoke(reader, stream, code)
            if valid:
                expect(json.loads(result.stdout) == {"outcome": outcome}, "permission outcome changed")
            else:
                expect(not result.stdout and result.stderr.strip() == b"invalid_output", "expected rejected receipt")
    print("Both readers passed five permission and outcome cases.")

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
    if os.name == "nt":
        check_windows_tree(core, cli, work, env)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("core", "cli", "default-core"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    with TemporaryDirectory() as directory:
        check(args.core.resolve(strict=True), args.cli.resolve(strict=True),
              args.default_core.resolve(strict=True), Path(directory))
