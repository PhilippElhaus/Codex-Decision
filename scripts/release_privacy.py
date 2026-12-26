"""Remap local Rust source paths and refuse private paths in release bytes."""

import os
from pathlib import Path
import re
import subprocess


# These patterns must also catch a build made by a different user or CI host.
# They deliberately match path structures, never author names or copyright text.
PRIVATE_PATHS = (
    b"/users/", b"/home/", b"/root/", b"/appdata/local/", b"/appdata/roaming/",
    b"/.cargo/", b"/registry/src/", b"/git/checkouts/", b"/.rustup/", b"/toolchains/",
    b"/tmp/", b"/var/tmp/", b"/temp/", b"/_work/", b"/__w/", b"/github/workspace/",
    b"/hostedtoolcache/", b"/actions-runner/", b"/.cache/cargo/",
)
DRIVE_PATH = re.compile(rb"[a-z]:/[a-z0-9._-][^/\x00\r\n]{0,192}/")
WIDE_DRIVE_PATH = re.compile(rb"[a-z]\x00:\x00/\x00(?:/\x00)?[a-z0-9._-](?:\x00[^/\x00\r\n]){0,192}\x00/")
SEPARATOR = "\x1f"


def short_windows_path(source):
    """Some native build systems pass DOS aliases to cl.exe."""
    if os.name != "nt":
        return None
    import ctypes
    buffer = ctypes.create_unicode_buffer(32768)
    count = ctypes.windll.kernel32.GetShortPathNameW(source, buffer, len(buffer))
    return buffer.value if 0 < count < len(buffer) else None


def native_roots(root, environment):
    """Cover both logical paths and host-resolved aliases, including short Windows names."""
    roots = {}

    def add(value, label):
        if not value:
            return
        path = Path(value).absolute()
        for candidate in (path, path.resolve()):
            if candidate.parent != candidate:
                roots[str(candidate)] = label

    for key in ("HOME", "USERPROFILE"):
        add(environment.get(key), "account")
    home = Path.home()
    add(home, "account")
    cargo = Path(environment.get("CARGO_HOME") or home / ".cargo")
    add(cargo, "cargo")
    add(cargo / "registry/src", "dependencies")
    add(cargo / "git/checkouts", "checkouts")
    add(environment.get("RUSTUP_HOME") or home / ".rustup", "rustup")
    for key in ("TEMP", "TMP", "TMPDIR", "RUNNER_TEMP"):
        add(environment.get(key), "scratch")
    if os.name == "posix":
        add("/tmp", "scratch")
        add("/var/tmp", "scratch")
    for key in ("GITHUB_WORKSPACE", "RUNNER_WORKSPACE", "PWD"):
        if environment.get(key) and Path(environment[key]).is_absolute():
            add(environment[key], "checkout")
    add(Path.cwd(), "checkout")
    add(root, "checkout")
    for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
        add(environment.get(key), "output")
    return roots


def build_roots(root, environment, target_dir, sysroot, packages):
    roots = native_roots(root, environment)
    for package in packages:
        directory = Path(package["manifest_path"]).parent
        if not directory.is_absolute():
            raise ValueError("Invalid Cargo dependency path")
        if directory.is_relative_to(root):
            continue
        # Group registry packages to keep the encoded Windows environment small.
        # Also cover vendored, git and out-of-tree path dependencies.
        if directory.parent.parent.parts[-2:] == ("registry", "src"):
            directory = directory.parent
        for path in (directory, directory.resolve()):
            roots[str(path)] = "dependencies"
    for path, label in ((target_dir, "output"), (sysroot, "compiler")):
        if not path.is_absolute() or path.parent == path:
            raise ValueError("Invalid Rust release directory")
        for value in (path, path.resolve()):
            roots[str(value)] = label
    if os.name == "nt":
        for path, label in tuple(roots.items()):
            short = short_windows_path(path)
            if short:
                roots[short] = label
    return roots


def release_environment(environment, target, roots):
    # Match Cargo precedence. Encoded flags preserve spaces within one argument.
    # Plain RUSTFLAGS uses whitespace-separated arguments, without shell quoting.
    encoded = environment.get("CARGO_ENCODED_RUSTFLAGS")
    if encoded is not None:
        flags = encoded.split(SEPARATOR) if encoded else []
    else:
        key = "CARGO_TARGET_" + target.upper().replace("-", "_") + "_RUSTFLAGS"
        flags = environment.get("RUSTFLAGS", environment.get(key, environment.get("CARGO_BUILD_RUSTFLAGS", ""))).split()
    # rustc takes the last matching prefix. Put the most specific paths last.
    for source, label in sorted(roots.items(), key=lambda pair: (len(pair[0]), pair[0])):
        if not source or any(c in source for c in ("\0", "\n", "\r", SEPARATOR)):
            raise ValueError("Invalid Rust release prefix")
        variants = [source]
        if target.endswith("-windows-msvc"):
            native = source.replace("/", "\\")
            variants.extend((native, native.replace("\\", "/")))
            if re.match(r"^[A-Za-z]:\\", native):
                variants.append("\\\\?\\" + native)
        for prefix in dict.fromkeys(variants):
            # A relative virtual prefix cannot join a preceding diagnostic
            # ending in ':' to form what looks like an absolute drive path.
            flags.append(f"--remap-path-prefix={prefix}=rust-build/{label}")
    result = dict(environment)
    result.pop("RUSTFLAGS", None)
    result["CARGO_ENCODED_RUSTFLAGS"] = SEPARATOR.join(flags)
    if target.endswith("-windows-msvc"):
        # Native dependencies also embed __FILE__. MSVC needs deterministic
        # compilation for /pathmap to affect those strings. It takes the first
        # matching prefix. Keep registry paths ahead of broader home aliases.
        mappings = []
        for path, label in sorted(roots.items(), key=lambda pair: len(pair[0]), reverse=True):
            if label == "dependencies" or not any(
                path.casefold().startswith(parent.casefold() + "\\") for parent in roots
            ):
                mappings.append(f"/pathmap:{path}=rust-build/{label}")
        options = subprocess.list2cmdline(["/experimental:deterministic", *mappings])
        result["CL"] = (options + " " + environment.get("CL", "")).rstrip()
    return result


def check_privacy(data, roots=(), *, binary=False):
    """Do not include matched bytes, environment values or paths in errors."""
    # Keep string boundaries when looking for drive letters. Joining unrelated
    # NUL-delimited data can turn a diagnostic and a path into a false drive.
    # A wide pattern starting on the letter works in both UTF-16 byte orders.
    raw = data.lower().replace(b"\\\\", b"\\").replace(b"\\", b"/")
    if binary and (DRIVE_PATH.search(raw) or WIDE_DRIVE_PATH.search(raw)):
        raise ValueError("Release contains a private build path")
    normalized = raw.replace(b"\0", b"").replace(b"//", b"/")
    if any(marker in normalized for marker in PRIVATE_PATHS):
        raise ValueError("Release contains a private build path")
    for source in roots:
        marker = str(source).replace("\\", "/").rstrip("/").lower().encode()
        if marker and marker + b"/" in normalized:
            raise ValueError("Release contains a private build path")
