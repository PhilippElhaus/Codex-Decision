"""Reject stale, extra, duplicate, and wrongly targeted release files."""

from pathlib import Path
import json
import os
import subprocess
import tempfile
import unittest
import zipfile

from scripts.verify_packages import (
    CONTROL_FILES, PLUGIN_FILES, check_public_metadata, verify_control, verify_plugin,
)
from scripts.stage_control import stage_control


ROOT = Path(__file__).resolve().parents[2]


class PackageTests(unittest.TestCase):
    def test_staging_rejects_missing_sources_before_creating_output(self):
        with tempfile.TemporaryDirectory(prefix="decision-stage-preflight-") as directory:
            root = Path(directory)
            for name in [*("vscode-control/" + name for name in CONTROL_FILES),
                         "vscode-control/LICENSE", "vscode-control/README.md", *PLUGIN_FILES]:
                if name == PLUGIN_FILES[-1]:
                    continue
                source = root / name
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_bytes(b"fixture")
            destination = root / "stage"
            with self.assertRaisesRegex(ValueError, "Missing or linked release source"):
                stage_control(destination, root)
            self.assertFalse(destination.exists())
            (root / PLUGIN_FILES[-1]).write_bytes(b"fixture")
            stage_control(destination, root)
            self.assertTrue((destination / "plugin" / PLUGIN_FILES[-1]).is_file())

    def test_release_text_rejects_internal_deployment_urls(self):
        with tempfile.TemporaryDirectory(prefix="decision-public-package-") as directory:
            filename = Path(directory) / "fixture.zip"
            # File selection and URL matching are independent scanner branches.
            for name, url in [
                ("extension/readme.md", "https://private.example.lan/v1/decisions"),
                ("plugin/.codex-plugin/plugin.json", "https://provider.example.internal:8443/api"),
                ("extension/providers.js", "HTTPS://PRIVATE.EXAMPLE.LOCAL/api"),
            ]:
                with zipfile.ZipFile(filename, "w") as archive:
                    archive.writestr(name, url)
                with zipfile.ZipFile(filename) as archive:
                    with self.assertRaisesRegex(ValueError, "internal deployment URL"):
                        check_public_metadata(archive)

    def test_public_examples_preserve_user_configurable_private_connections(self):
        with tempfile.TemporaryDirectory(prefix="decision-public-package-") as directory:
            filename = Path(directory) / "fixture.zip"
            with zipfile.ZipFile(filename, "w") as archive:
                archive.writestr("extension/readme.md", "https://provider.example.com/v1/decisions")
                archive.writestr("extension/providers.js", (ROOT / "vscode-control/providers.js").read_bytes())
            with zipfile.ZipFile(filename) as archive:
                check_public_metadata(archive)

    def test_integrated_control_requires_the_complete_matching_hook(self):
        with tempfile.TemporaryDirectory(prefix="decision-integrated-package-") as directory:
            root = Path(directory)
            for source in [*("vscode-control/" + name for name in CONTROL_FILES),
                           "vscode-control/LICENSE", "vscode-control/README.md", *PLUGIN_FILES]:
                target = root / source
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((ROOT / source).read_bytes())
            package = json.loads((root / "vscode-control/package.json").read_text())
            def archive(with_plugin=True, identity_id=None, filename=None, executable=True):
                output_path = root / (filename or f"codex-decision-{package['version']}.vsix")
                with zipfile.ZipFile(output_path, "w") as output:
                    for name in CONTROL_FILES:
                        output.write(root / "vscode-control" / name, "extension/" + name)
                    for source, target in [("LICENSE", "LICENSE.txt"), ("README.md", "readme.md")]:
                        output.write(root / "vscode-control" / source, "extension/" + target)
                    if with_plugin:
                        for name in PLUGIN_FILES:
                            info = zipfile.ZipInfo("extension/plugin/" + name)
                            if name.startswith("hooks/bin/linux-"):
                                info.external_attr = (0o100755 if executable else 0o100644) << 16
                            output.writestr(info, (root / name).read_bytes())
                    output.writestr("[Content_Types].xml", "<Types/>")
                    output.writestr("extension.vsixmanifest", '<Package><Identity Id="' +
                                    (identity_id or package["name"]) + '" Version="' + package["version"] +
                                    '" Publisher="' + package["publisher"] + '"/></Package>')
                return output_path
            verify_control(archive(), root)
            with self.assertRaisesRegex(ValueError, "not executable"):
                verify_control(archive(executable=False), root)
            with self.assertRaisesRegex(ValueError, "Archive filename"):
                verify_control(archive(filename="codex-decision-0.0.0.vsix"), root)
            with self.assertRaisesRegex(ValueError, "identity differs"):
                verify_control(archive(identity_id="another-extension"), root)
            with self.assertRaisesRegex(ValueError, "allowlist"):
                verify_control(archive(with_plugin=False), root)
            control = root / "vscode-control/package.json"
            original = control.read_bytes()
            package["version"] = "0.0.0"
            control.write_text(json.dumps(package))
            with self.assertRaisesRegex(ValueError, "versions differ"):
                verify_control(archive(), root)
            control.write_bytes(original)
            package = json.loads(original)
            manifest = root / ".codex-plugin/plugin.json"
            value = json.loads(manifest.read_text())
            value["version"] = "0.0.0"
            manifest.write_text(json.dumps(value))
            with self.assertRaisesRegex(ValueError, "versions differ"):
                verify_control(archive(), root)

    def test_plugin_contents_target_and_source_bytes(self):
        with tempfile.TemporaryDirectory(prefix="jev-package-") as directory:
            root = Path(directory)
            for name in PLUGIN_FILES:
                target = root / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((ROOT / name).read_bytes())
            control = root / "vscode-control/package.json"
            control.parent.mkdir()
            control.write_bytes((ROOT / "vscode-control/package.json").read_bytes())

            def archive(extra=False, changed=False):
                version = json.loads(control.read_text())["version"]
                path = root / f"codex-decision-{version}.zip"
                with zipfile.ZipFile(path, "w") as output:
                    for name in PLUGIN_FILES:
                        data = (root / name).read_bytes()
                        if changed and name == "LICENSE":
                            data += b"stale"
                        info = zipfile.ZipInfo("codex-decision/" + name)
                        info.external_attr = 0o100755 << 16
                        output.writestr(info, data)
                    if extra:
                        output.writestr("codex-decision/unexpected.txt", b"fixture")
                return path

            verify_plugin(archive(), root)
            with self.assertRaisesRegex(ValueError, "allowlist"):
                verify_plugin(archive(extra=True), root)
            with self.assertRaisesRegex(ValueError, "differs from source"):
                verify_plugin(archive(changed=True), root)
            # The source and archive agree, but both carry the wrong target.
            binary = root / "hooks/bin/linux-x86_64/decision-hook"
            data = binary.read_bytes()
            version = json.loads(control.read_text())["codexDecisionHookVersion"].encode()
            binary.write_bytes(data.replace(version, b"outdated"))
            with self.assertRaisesRegex(ValueError, "Linux binary version differs"):
                verify_plugin(archive(), root)
            binary.write_bytes(data + b"CODEX_DECISION_TEST_ENDPOINT")
            with self.assertRaisesRegex(ValueError, "verification hook"):
                verify_plugin(archive(), root)
            binary.write_bytes(data[:18] + b"\xb7\x00" + data[20:])
            with self.assertRaisesRegex(ValueError, "Linux x86_64"):
                verify_plugin(archive(), root)
            binary.write_bytes(data)
            native = root / "hooks/bin/windows-x86_64/decision-hook.exe"
            windows = native.read_bytes()
            native.write_bytes(windows + b"CODEX_DECISION_TEST_ENDPOINT")
            with self.assertRaisesRegex(ValueError, "verification hook"):
                verify_plugin(archive(), root)
            offset = int.from_bytes(windows[60:64], "little")
            native.write_bytes(windows[:offset + 4] + b"\x64\xaa" + windows[offset + 6:])
            with self.assertRaisesRegex(ValueError, "Windows x86_64"):
                verify_plugin(archive(), root)

    @unittest.skipUnless(os.name == "posix", "submission entry point requires a POSIX shell")
    def test_submission_rejects_unsupported_host_before_cargo(self):
        # Some Lab data mounts are noexec. Keep this executable fixture in an
        # explicitly selected build cache there, without moving payload data.
        with tempfile.TemporaryDirectory(prefix="jev-target-",
                                         dir=os.environ.get("CODEX_DECISION_TEST_EXECUTABLE_TMP_ROOT")) as directory:
            tool = Path(directory) / "uname"
            tool.write_text('#!/bin/sh\ncase "$1" in -s) echo Darwin;; -m) echo arm64;; esac\n')
            tool.chmod(0o755)
            # Refuse a broken fixture before shell PATH lookup can silently
            # fall back to the real uname and start a production build.
            simulated = subprocess.run([str(tool), "-s"], capture_output=True, text=True)
            self.assertEqual(simulated.returncode, 0)
            self.assertEqual(simulated.stdout.strip(), "Darwin")
            environment = {**os.environ, "PATH": directory + os.pathsep + os.environ["PATH"]}
            result = subprocess.run([str(ROOT / "scripts/build_submission.sh")], env=environment,
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("require Linux x86_64", result.stderr)


if __name__ == "__main__":
    unittest.main()
