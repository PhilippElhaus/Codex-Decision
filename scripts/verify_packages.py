"""Check exact release contents, source bytes, versions, and binary targets."""

import argparse
import json
import os
import re
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
import zipfile

if __package__:
    from .release_privacy import check_privacy, native_roots
else:
    from release_privacy import check_privacy, native_roots


ROOT = Path(__file__).resolve().parents[1]
PLUGIN_FILES = (
    ".codex-plugin/plugin.json", "skills/decision-output/SKILL.md", "hooks/hooks.json",
    "hooks/bin/linux-x86_64/decision-hook", "hooks/bin/linux-x86_64/decisionctl",
    "hooks/bin/windows-x86_64/decision-hook.exe", "hooks/bin/windows-x86_64/decisionctl.exe",
    "assets/logo.png", "assets/icon.png", "config.example.json", "LICENSE",
)
CONTROL_FILES = (
    "assistance.js", "assistance-client.js", "delivery-report.js",
    "config-contract.json", "core.js", "activity-cache.js", "extension.js", "icon.png", "package.json",
    "integration.js", "integrated-install.js", "mcp-binding.js", "native-command.js", "updates.js", "update-vsix.js",
    "patch-assets/host-bridge.jsfrag", "patch-assets/route-bridge.jsfrag",
    "panel-state.js", "panel.js", "schema.js", "providers.js", "private-paths.js", "private-records.js", "publication-journal.js", "media/decision-panel.svg",
    "webview/decision-control.js", "webview/decision-panel.css", "webview/decision-panel.js",
    "webview/decision-totals.js",
    "webview/decision-settings.js",
)


def check_entries(archive, expected, root=ROOT):
    names = archive.namelist()
    if len(names) != len(set(names)) or set(names) != set(expected):
        raise ValueError("Archive contents differ from the release allowlist")
    if sum(item.file_size for item in archive.infolist()) > 100_000_000:
        raise ValueError("Archive exceeds the uncompressed size limit")
    check_public_metadata(archive, root)


def check_public_metadata(archive, root=ROOT):
    """Check actual members, including generated VSCE metadata and compressed payloads."""
    internal_url = re.compile(
        rb"https?://(?:[a-z0-9-]+\.)+(?:lan|internal|local)(?=[:/\s\"'<>]|$)",
        re.IGNORECASE,
    )
    roots = native_roots(root, os.environ)
    check_privacy(archive.comment, roots)
    for info in archive.infolist():
        name = info.filename
        check_privacy(info.extra + info.comment, roots)
        if "/hooks/bin/" in name:
            continue  # check_binaries also verifies the platform and release version.
        data = archive.read(info)
        check_privacy(data, roots)
        if name.endswith((".md", ".json", ".js", ".jsfrag", ".xml", ".vsixmanifest")):
            if internal_url.search(data):
                raise ValueError(f"Release text contains an internal deployment URL: {name}")


def check_bytes(archive, mapping, root):
    for archived, source in mapping.items():
        path = root / source
        if path.is_symlink() or archive.read(archived) != path.read_bytes():
            raise ValueError(f"Packaged file differs from source: {source}")


def check_elf(data):
    if len(data) < 64 or data[:6] != b"\x7fELF\x02\x01" or data[18:20] != b"\x3e\x00":
        raise ValueError("Package requires Linux x86_64 ELF binaries")


def check_pe(data):
    if len(data) < 64 or data[:2] != b"MZ":
        raise ValueError("Package requires Windows x86_64 PE binaries")
    offset = int.from_bytes(data[60:64], "little")
    if offset > len(data) - 26 or data[offset:offset + 6] != b"PE\0\0d\x86" or data[offset + 24:offset + 26] != b"\x0b\x02":
        raise ValueError("Package requires Windows x86_64 PE binaries")


PLATFORMS = {
    "windows-x86_64": (".exe", check_pe, "Windows"),
    "linux-x86_64": ("", check_elf, "Linux"),
}
PROGRAMS = ("decision-hook", "decisionctl")


def check_binary(data, platform, binary, version, roots):
    _, check, label = PLATFORMS[platform]
    check_privacy(data, roots, binary=True)
    check(data)
    if not re.search(re.escape(f"{binary} {version}".encode()) + rb"(?=[\s\0]|$)", data):
        raise ValueError(f"{label} binary version differs from package")
    if b"CODEX_DECISION_TEST_ENDPOINT" in data:
        raise ValueError("Production package contains a verification hook")


def check_runtime(directory, platform, version, roots):
    suffix = PLATFORMS[platform][0]
    for binary in PROGRAMS:
        path = directory / (binary + suffix)
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 50_000_000:
            raise ValueError("Missing, linked or oversized release runtime")
        check_binary(path.read_bytes(), platform, binary, version, roots)


def verify_runtimes(root=ROOT, platforms=PLATFORMS):
    version = json.loads((root / ".codex-plugin/plugin.json").read_text())["version"]
    roots = native_roots(root, os.environ)
    for platform in platforms:
        folder = root / "hooks/bin" / platform
        expected = {name + PLATFORMS[platform][0] for name in PROGRAMS}
        if folder.is_symlink() or {entry.name for entry in folder.iterdir()} != expected:
            raise ValueError("Native directory differs from the release allowlist")
        check_runtime(folder, platform, version, roots)


def check_binaries(archive, prefix, root=ROOT):
    version = json.loads(archive.read(f"{prefix}/.codex-plugin/plugin.json"))["version"]
    roots = native_roots(root, os.environ)
    for platform, (suffix, _, label) in PLATFORMS.items():
        for binary in PROGRAMS:
            name = f"{prefix}/hooks/bin/{platform}/{binary}{suffix}"
            check_binary(archive.read(name), platform, binary, version, roots)
            if label == "Linux" and not (archive.getinfo(name).external_attr >> 16) & 0o111:
                raise ValueError(f"Packaged binary is not executable: {binary}")


def check_release_identity(plugin, control, path, suffix):
    if (plugin["name"] != "codex-decision" or control["publisher"] != "elhaus-labs" or
            control["name"] != "codex-decision-control"):
        raise ValueError("Invalid Decision release identity")
    version = control["version"]
    if (not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version) or
            version != plugin["version"] or version != control["codexDecisionHookVersion"]):
        raise ValueError("Plugin, hook and control versions differ")
    if Path(path).name != f"codex-decision-{version}.{suffix}":
        raise ValueError("Archive filename differs from the release version")


def verify_plugin(path, root=ROOT):
    mapping = {f"codex-decision/{name}": name for name in PLUGIN_FILES}
    with zipfile.ZipFile(path) as archive:
        check_entries(archive, mapping, root)
        check_bytes(archive, mapping, root)
        manifest = json.loads(archive.read("codex-decision/.codex-plugin/plugin.json"))
        control = json.loads((root / "vscode-control/package.json").read_text())
        check_release_identity(manifest, control, path, "zip")
        check_binaries(archive, "codex-decision", root)


def verify_control(path, root=ROOT):
    mapping = {f"extension/{name}": f"vscode-control/{name}" for name in CONTROL_FILES}
    mapping.update({f"extension/plugin/{name}": name for name in PLUGIN_FILES})
    mapping.update({"extension/LICENSE.txt": "vscode-control/LICENSE",
                    "extension/readme.md": "vscode-control/README.md"})
    with zipfile.ZipFile(path) as archive:
        check_entries(archive, {*mapping, "extension.vsixmanifest", "[Content_Types].xml"}, root)
        check_bytes(archive, mapping, root)
        package = json.loads(archive.read("extension/package.json"))
        identities = ET.fromstring(archive.read("extension.vsixmanifest")).findall(".//{*}Identity")
        if (len(identities) != 1 or identities[0].get("Id") != package["name"] or
                identities[0].get("Version") != package["version"] or identities[0].get("Publisher") != package["publisher"]):
            raise ValueError("VSIX identity differs from the control package")
        plugin = json.loads(archive.read("extension/plugin/.codex-plugin/plugin.json"))
        check_release_identity(plugin, package, path, "vsix")
        check_binaries(archive, "extension/plugin", root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plugin", type=Path)
    parser.add_argument("--vsix", type=Path)
    parser.add_argument("--runtimes", choices=["all", *PLATFORMS])
    args = parser.parse_args()
    if not args.plugin and not args.vsix and not args.runtimes:
        parser.error("provide --plugin, --vsix or --runtimes")
    if args.runtimes:
        verify_runtimes(platforms=PLATFORMS if args.runtimes == "all" else [args.runtimes])
        print("Verified native runtime inventory, platform, version and build privacy")
    for archive, verify in ((args.plugin, verify_plugin), (args.vsix, verify_control)):
        if archive:
            verify(archive)
            print(f"Verified {archive.name}: exact contents, source bytes and build privacy")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, ET.ParseError, zipfile.BadZipFile):
        sys.exit("Decision release verification failed. Check identity, inventory, binaries and build privacy.")
