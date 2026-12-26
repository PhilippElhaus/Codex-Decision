#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
version=$(node -p 'require(process.argv[1]).version' "$repo_root/vscode-control/package.json")
destination="$repo_root/.local/submission/codex-decision-$version.vsix"
mkdir -p "$repo_root/.local/submission"
if [ -e "$destination" ]; then
    echo 'Control archive already exists; advance the control version before rebuilding.' >&2
    exit 2
fi
"$repo_root/scripts/build_hook.sh"
python3 -B "$repo_root/scripts/verify_packages.py" --runtimes all
stage="$repo_root/.local/submission/integrated-control-$version"
python3 "$repo_root/scripts/stage_control.py" "$stage"
cd "$stage"
npx --yes @vscode/vsce@4.0.0 package --no-dependencies --out "$destination"
python3 "$repo_root/scripts/verify_packages.py" --vsix "$destination"
