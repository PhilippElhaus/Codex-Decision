#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ "$(uname -s)" != Linux ] || [ "$(uname -m)" != x86_64 ]; then
    echo 'Submission builds require Linux x86_64 (WSL is supported).' >&2
    exit 2
fi
target_dir=${CARGO_TARGET_DIR:-"$HOME/.cache/codex-decision/cargo-target"}
export CARGO_TARGET_DIR=$target_dir
release_dir="$target_dir/x86_64-unknown-linux-gnu/release"
python3 -B "$repo_root/scripts/build_release.py" linux-x86_64 "$target_dir"
"$release_dir/decisionctl" check-release-versions --root "$repo_root"
install -D -m 755 "$release_dir/decision-hook" "$repo_root/hooks/bin/linux-x86_64/decision-hook"
install -D -m 755 "$release_dir/decisionctl" "$repo_root/hooks/bin/linux-x86_64/decisionctl"
python3 -B "$repo_root/scripts/verify_packages.py" --runtimes linux-x86_64
