"""Regression coverage for the framing source shared with the CLI."""
import importlib.util
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("consumer", ROOT / "scripts/check-consumer.py")
consumer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(consumer)


class FramingPinTest(unittest.TestCase):
    def test_compares_each_copy_with_pinned_source(self):
        source = "src/framing.rs"
        target = "rust/src/orchestration/core_framing.rs"
        with TemporaryDirectory() as directory:
            core, cli = (Path(directory) / name for name in ("core", "cli"))
            files = dict(consumer.contract_files())
            files[source] = target
            for src, dst in files.items():
                for path in [core / src, cli / dst]:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes((ROOT / src).read_bytes())
            pin = cli / consumer.PIN
            pin.parent.mkdir(parents=True, exist_ok=True)
            pin.write_text("1" * 40, encoding="ascii")
            original = (ROOT / source).read_bytes()
            # Git's immutable objects are represented by the original bytes.
            def blob(repo, revision, name):
                self.assertEqual((repo, revision), (core, "1" * 40))
                return (ROOT / name).read_bytes()

            def historical_manifest(command):
                self.assertEqual(command[0:5], ["git", "-C", cli, "cat-file", "blob"])
                revision, path = command[5].split(":", 1)
                self.assertEqual(revision, consumer.BASE)
                return (ROOT / "manifests" / Path(path).name).read_bytes()

            with patch.object(consumer, "blob", blob), patch.object(
                consumer.subprocess, "check_output", historical_manifest
            ):
                for core_changed, cli_changed in ((False, False), (True, False),
                                                  (False, True), (True, True)):
                    with self.subTest(core=core_changed, cli=cli_changed):
                        for path, changed in ((core / source, core_changed), (cli / target, cli_changed)):
                            path.write_bytes(original + (b"\n// drift\n" if changed else b""))
                        errors = consumer.check(cli, core)
                        self.assertEqual(bool(errors), core_changed or cli_changed, errors)


if __name__ == "__main__":
    unittest.main()
