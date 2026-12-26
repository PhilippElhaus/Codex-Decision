#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
"$repo_root/scripts/build_hook.sh"
python3 -B "$repo_root/scripts/verify_packages.py" --runtimes all
"$repo_root/hooks/bin/linux-x86_64/decisionctl" package --root "$repo_root"
version=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$repo_root/.codex-plugin/plugin.json")
python3 "$repo_root/scripts/verify_packages.py" --plugin "$repo_root/.local/submission/codex-decision-$version.zip"
