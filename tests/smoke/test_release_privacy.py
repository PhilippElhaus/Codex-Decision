"""Offline release checks. All native fixture files live outside the checkout."""

import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from scripts import build_release
from scripts.release_privacy import SEPARATOR, build_roots, check_privacy, release_environment
from scripts.verify_packages import (
    CONTROL_FILES, PLUGIN_FILES, ROOT, verify_control, verify_plugin, verify_runtimes,
)


class BuildPrivacyTests(unittest.TestCase):
    def test_selects_existing_flags_and_remaps_both_native_targets(self):
        for target in build_release.TARGETS.values():
            windows = target.endswith("-msvc")
            home = r"C:\Users\Example Operator" if windows else "/home/example operator"
            sep = "\\" if windows else "/"
            source = home + sep + "checkout"
            for flags, original in [
                ({"RUSTFLAGS": "-C opt-level=s --cfg=fixture"}, ["-C", "opt-level=s", "--cfg=fixture"]),
                ({"CARGO_ENCODED_RUSTFLAGS": "-C" + SEPARATOR + "link-arg=a b", "RUSTFLAGS": "--ignored"},
                 ["-C", "link-arg=a b"]),
                ({"CARGO_BUILD_RUSTFLAGS": "-Copt-level=3"}, ["-Copt-level=3"]),
            ]:
                parent = {**flags, "CL": "/DKEEP_ME"}
                env = release_environment(parent, target, {source: "checkout", home: "account"})
                self.assertEqual(parent, {**flags, "CL": "/DKEEP_ME"})
                actual = env["CARGO_ENCODED_RUSTFLAGS"].split(SEPARATOR)
                self.assertEqual(actual[:len(original)], original)
                self.assertNotIn("RUSTFLAGS", env)
                broad = f"--remap-path-prefix={home}=rust-build/account"
                narrow = f"--remap-path-prefix={source}=rust-build/checkout"
                self.assertLess(actual.index(broad), actual.index(narrow))
                if windows:
                    self.assertIn("/experimental:deterministic", env["CL"])
                    self.assertIn("/pathmap:", env["CL"])
                    self.assertIn("/DKEEP_ME", env["CL"])
                    self.assertIn(narrow.replace("\\", "/"), actual)
                else:
                    self.assertEqual(env["CL"], "/DKEEP_ME")

    def test_dependency_sysroot_work_and_temporary_directories_have_distinct_maps(self):
        with tempfile.TemporaryDirectory() as name:
            base = Path(name)
            registry = base / "external/registry/src/index.test"
            env = {"HOME": str(base / "account"), "USERPROFILE": str(base / "profile"),
                   "CARGO_HOME": str(base / "cargo"), "TMPDIR": str(base / "scratch"),
                   "RUNNER_TEMP": str(base / "runner"), "GITHUB_WORKSPACE": str(base / "ci")}
            roots = build_roots(base / "source", env, base / "output", base / "compiler", [
                {"manifest_path": str(registry / "fixture-0.1.0/Cargo.toml")},
                {"manifest_path": str(base / "external/path-dep/Cargo.toml")},
            ])
            for folder in ("account", "profile", "cargo", "cargo/registry/src", "cargo/git/checkouts",
                           "scratch", "runner", "ci", "source", "external/path-dep", "output", "compiler"):
                self.assertIn(str(base / folder), roots)
            self.assertIn(str(Path.cwd()), roots)
            self.assertIn(str(registry), roots)

    def test_diagnostics_do_not_repeat_command_output_or_build_paths(self):
        secret = "PRIVATE_FIXTURE"
        failure = subprocess.CompletedProcess(["cargo", secret], 1, secret.encode(), secret.encode())
        with patch.object(subprocess, "run", return_value=failure), self.assertRaises(ValueError) as caught:
            build_release.run(["cargo", secret], {}, ROOT, "Build")
        self.assertNotIn(secret, str(caught.exception))
        for marker in (r"C:\Users\PRIVATE_FIXTURE\file.rs", r"D:\\a\\PRIVATE_FIXTURE\\checkout\\src.rs",
                       "/home/PRIVATE_FIXTURE/src", "/root/.cargo/registry/src/PRIVATE_FIXTURE",
                       "/__w/PRIVATE_FIXTURE/repo", "/work/.rustup/toolchains/PRIVATE_FIXTURE",
                       "/tmp/PRIVATE_FIXTURE/runtime", "/custom/PRIVATE_FIXTURE/output/lib.rs"):
            for encoding in ("utf-8", "utf-16le", "utf-16be"):
                with self.assertRaisesRegex(ValueError, "private build path") as caught:
                    check_privacy(marker.encode(encoding), ["/custom/PRIVATE_FIXTURE"], binary=True)
                self.assertNotIn(secret, str(caught.exception))
        for source in ("LICENSE", ".codex-plugin/plugin.json", "vscode-control/LICENSE"):
            check_privacy((ROOT / source).read_bytes())

    def test_drive_paths_are_contiguous_in_one_encoding(self):
        check_privacy(b"status:\0/cache/item\0", binary=True)
        check_privacy(b"status:\0\0\0/asset/source.rs", binary=True)
        for encoding in ("utf-8", "utf-16le", "utf-16be"):
            for path in (r"F:\work\helper.c", "E:/ci/output.rs", r"D:\\runner\\checkout\\helper.rs"):
                with self.assertRaisesRegex(ValueError, "private build path"):
                    check_privacy(path.encode(encoding), binary=True)

    @unittest.skipUnless(os.name == "nt" and shutil.which("pwsh"), "requires native PowerShell 7")
    def test_windows_failure_does_not_add_the_workstation_script_location(self):
        with tempfile.TemporaryDirectory(prefix="decision-private-location-") as name:
            root = Path(name).resolve()
            scripts = root / "scripts"
            scripts.mkdir()
            for source in ("build_hook_windows.ps1", "build_release.py", "verify_packages.py", "release_privacy.py"):
                shutil.copyfile(ROOT / "scripts" / source, scripts / source)
            env = {**os.environ, "CARGO_TARGET_DIR": str(root / "target"), "CARGO_NET_OFFLINE": "true",
                   "RUSTC": str(root / "PRIVATE_FIXTURE_missing_compiler.exe")}
            result = subprocess.run(["pwsh", "-NoProfile", "-File", "scripts/build_hook_windows.ps1"],
                                    cwd=root, env=env, capture_output=True, timeout=30)
            self.assertNotEqual(result.returncode, 0)
            output = result.stdout + result.stderr
            self.assertTrue(b"No runtime was copied" in output)
            self.assertFalse(b"PRIVATE_FIXTURE" in output)
            check_privacy(output, [root])
            self.assertFalse((root / "hooks").exists())

    @unittest.skipUnless(sys.platform in ("win32", "linux") and platform.machine().lower() in ("amd64", "x86_64")
                         and shutil.which("cargo"), "requires a native x64 Rust toolchain")
    def test_locked_native_build_remaps_absolute_file_macros_and_preserves_flags(self):
        with tempfile.TemporaryDirectory(prefix="decision rust fixture ") as name:
            root = Path(name).resolve()
            self.assertNotEqual(root.drive.lower(), "d:")
            (root / ".codex-plugin").mkdir()
            (root / ".codex-plugin/plugin.json").write_text('{"version":"0.0.1"}')
            (root / "Cargo.toml").write_text(
                '[package]\nname="codex-decision"\nversion="0.0.1"\nedition="2021"\n'
                '[[bin]]\nname="decision-hook"\npath="hook.rs"\n'
                '[[bin]]\nname="decisionctl"\npath="cli.rs"\n')
            (root / "Cargo.lock").write_text('version = 4\n[[package]]\nname = "codex-decision"\nversion = "0.0.1"\n')
            (root / "location.rs").write_text('const ORIGIN: &str = file!();\n')
            for path, binary in (("hook", "decision-hook"), ("cli", "decisionctl")):
                (root / f"{path}.rs").write_text(
                    '#[cfg(not(fixture))] compile_error!("missing caller flags");\n'
                    'include!(concat!(env!("CARGO_MANIFEST_DIR"), "/location.rs"));\n'
                    'fn main(){println!("' + binary + ' 0.0.1 {}", ORIGIN);}\n')
            native = "windows-x86_64" if os.name == "nt" else "linux-x86_64"
            target_dir = root / "output"
            env = {**os.environ, "CARGO_NET_OFFLINE": "true", "CARGO_ENCODED_RUSTFLAGS": "--cfg=fixture"}
            build_release.build(root, native, target_dir, env)
            release = target_dir / build_release.TARGETS[native] / "release"
            for binary in ("decision-hook", "decisionctl"):
                data = (release / (binary + (".exe" if os.name == "nt" else ""))).read_bytes()
                self.assertTrue(b"rust-build/checkout" in data.replace(b"\\", b"/"))


class ArchivePrivacyTests(unittest.TestCase):
    """Exercise the actual ZIP and VSIX verifiers using inert header fixtures."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="decision-privacy-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.package = json.loads((ROOT / "vscode-control/package.json").read_text())
        self.version = self.package["version"]
        self.binaries = [name for name in PLUGIN_FILES if name.startswith("hooks/bin/")]
        self.assertEqual(len(self.binaries), 4)
        for name in [*PLUGIN_FILES, *("vscode-control/" + name for name in CONTROL_FILES),
                     "vscode-control/LICENSE", "vscode-control/README.md"]:
            file = self.root / name
            file.parent.mkdir(parents=True, exist_ok=True)
            if name in self.binaries:
                # Deliberately non-executable test bytes, never a release input.
                data = bytearray(128)
                if name.endswith(".exe"):
                    data[:2] = b"MZ"
                    data[60:64] = (64).to_bytes(4, "little")
                    data[64:70] = b"PE\0\0d\x86"
                    data[88:90] = b"\x0b\x02"
                else:
                    data[:6] = b"\x7fELF\x02\x01"
                    data[18:20] = b"\x3e\x00"
                data.extend(f"{file.stem} {self.version}\nfixture".encode())
                file.write_bytes(data)
            else:
                file.write_bytes((ROOT / name).read_bytes())

    def archive(self, vsix, extra=b""):
        suffix, prefix = ("vsix", "extension/plugin/") if vsix else ("zip", "codex-decision/")
        path = self.root / f"codex-decision-{self.version}.{suffix}"
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as output:
            for name in PLUGIN_FILES:
                info = zipfile.ZipInfo(prefix + name)
                info.external_attr = 0o100755 << 16
                output.writestr(info, (self.root / name).read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
            if vsix:
                for name in CONTROL_FILES:
                    output.write(self.root / "vscode-control" / name, "extension/" + name)
                output.write(self.root / "vscode-control/README.md", "extension/readme.md")
                output.write(self.root / "vscode-control/LICENSE", "extension/LICENSE.txt")
                output.writestr("[Content_Types].xml", b"<Types/>" + extra)
                output.writestr("extension.vsixmanifest", '<Package><Identity Id="codex-decision-control" '
                                f'Version="{self.version}" Publisher="elhaus-labs"/></Package>')
            else:
                output.comment = extra
        return path

    def test_all_four_runtime_slots_and_both_archive_prefixes_are_checked_independently(self):
        verify_runtimes(self.root)
        for vsix, verify in [(True, verify_control), (False, verify_plugin)]:
            verify(self.archive(vsix), self.root)
            for i, name in enumerate(self.binaries):
                with self.subTest(vsix=vsix, binary=name):
                    source = self.root / name
                    good = source.read_bytes()
                    marker = "/home/example/.cargo/registry/src/f.rs" if i < 2 else r"C:\Users\Example\source.c"
                    source.write_bytes(good + marker.encode("utf-16le" if i % 2 else "utf-8"))
                    with self.assertRaisesRegex(ValueError, "private build path"):
                        verify_runtimes(self.root)
                    # Bytes, allowlists, identities and versions still agree.
                    with self.assertRaisesRegex(ValueError, "private build path"):
                        verify(self.archive(vsix), self.root)
                    source.write_bytes(good)
            with self.assertRaisesRegex(ValueError, "private build path"):
                verify(self.archive(vsix, b"/home/example/checkout"), self.root)

    def test_unexpected_native_output_cannot_join_the_ci_upload(self):
        (self.root / "hooks/bin/windows-x86_64/extra.exe").write_bytes(b"fixture")
        with self.assertRaisesRegex(ValueError, "allowlist"):
            verify_runtimes(self.root)
