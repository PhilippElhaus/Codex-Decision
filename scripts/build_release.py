"""Build and inspect one native Decision release pair without logging local paths."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

if __package__:
    from .release_privacy import build_roots, release_environment
    from .verify_packages import ROOT, check_runtime
else:
    from release_privacy import build_roots, release_environment
    from verify_packages import ROOT, check_runtime


TARGETS = {
    "windows-x86_64": "x86_64-pc-windows-msvc",
    "linux-x86_64": "x86_64-unknown-linux-gnu",
}


def run(command, environment, root, step):
    # Cargo diagnostics can include full rustc commands, remap sources and
    # dependency paths. Never forward a raw command or child output to CI.
    result = subprocess.run(command, cwd=root, env=environment, stdin=subprocess.DEVNULL,
                            capture_output=True, check=False)
    if result.returncode:
        raise ValueError(f"{step} failed")
    return result.stdout


def build(root, platform, target_dir, environment):
    target = TARGETS[platform]
    target_dir = target_dir.absolute()
    manifest = ["--manifest-path", str(root / "Cargo.toml")]
    compiler = environment.get("RUSTC") or "rustc"
    sysroot = Path(os.fsdecode(run([compiler, "--print", "sysroot"], environment, root, "Compiler lookup")).strip())
    metadata = json.loads(run(["cargo", "metadata", "--locked", "--format-version", "1",
                               "--filter-platform", target, *manifest], environment, root, "Dependency lookup"))
    roots = build_roots(root, environment, target_dir, sysroot, metadata["packages"])
    env = release_environment(environment, target, roots)
    run(["cargo", "build", "--locked", *manifest, "--target", target, "--release",
         "-p", "codex-decision", "--target-dir", str(target_dir)], env, root, "Production build")
    version = json.loads((root / ".codex-plugin/plugin.json").read_text())["version"]
    check_runtime(target_dir / target / "release", platform, version, roots)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=TARGETS)
    parser.add_argument("target_dir", type=Path)
    args = parser.parse_args()
    try:
        build(ROOT, args.platform, args.target_dir, os.environ)
    except (OSError, ValueError, KeyError, TypeError, RuntimeError):
        sys.exit("Decision native release build or privacy verification failed. No runtime was copied.")
    print("Verified native release pair before copying")


if __name__ == "__main__":
    main()
