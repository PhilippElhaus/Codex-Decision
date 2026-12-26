# Build and verify packages

Build from the repository root with Python 3.12 and stable Rust. Production packages need fresh Windows x86_64 and Linux x86_64 binaries from the same source revision.

1. On Windows, use an existing MSVC Rust toolchain:

   ```powershell
   pwsh -NoProfile -File scripts/build_hook_windows.ps1
   ```

2. On Linux x86_64 or WSL, build both packages:

   ```bash
   ./scripts/build_submission.sh
   ./scripts/build_control.sh
   ```

Production Linux builds use the user-local Cargo build directory unless `CARGO_TARGET_DIR` is set. Native development builds use `.cache/cargo`. Dependency download caches stay in their normal user locations. Archives go to `.local/submission/`. Existing same-version archives are retained. Advance the release version before rebuilding an existing archive.

The ZIP contains the standalone hook, CLI, skill, and assets. The VSIX also contains the control, webviews, and patch fragments. Both artifacts use one stable release version. Verification checks the archive names, VSIX publisher and extension identity, control and plugin manifests, executable formats and versions, and exact file contents. The control build pins VSCE 4.0.0. Both builds run [verify_packages.py](../../scripts/verify_packages.py).

The `verification` Cargo profile uses optimized packing with debug assertions and synthetic loopback support. Release packaging builds a separate production profile with the test endpoint disabled.

CI builds Windows binaries in its Windows job. The package job downloads those binaries from the same run, builds Linux production binaries, and verifies both archives. Validation artifacts remain available for seven days. CI does not publish a release.

### Public release privacy

Both native build scripts use [build_release.py](../../scripts/build_release.py).
It keeps the effective Cargo flags and adds Rust path remapping for the
profile, Cargo sources and dependencies, compiler, checkout, temporary
files and output directory. On Windows it also maps the C compiler's
source paths. Raw compiler commands and diagnostics can contain local paths.
Keep them out of release logs.

The scripts check each runtime pair before copying it. The package builders
check all four files and then inspect the actual ZIP and VSIX members.
After collecting both packages, verify the release inputs together.

```sh
python3 -B scripts/verify_packages.py --runtimes all \
  --plugin .local/submission/codex-decision-0.21.1.zip \
  --vsix .local/submission/codex-decision-0.21.1.vsix
```

If a path check fails, hold both archives and rebuild the affected runtime
from the reviewed source with the compiler mappings in place. Keep public
authorship and license files. Signal verifies the exact standalone ZIP
inventory, including all four binaries, against the installed plugin. Use
the same plugin bytes in both packages.

## Transfer and rollback

Keep the verified `v0.21.0` archives and per-host patch originals. Publish
the migration ZIP and VSIX from one reviewed revision under the original
owner before transfer. Check the stable client under both owners against
repository ID `1389646078`, retaining release and asset IDs, sizes and
SHA-256 values. Stop if the repository ID, access or package identity changes.
Never replace a published tag.

An [older client may need one manual VSIX installation](../setup/installation.md#github-updates).
Install the companion per workspace host. It includes the plugin. Preserve
the existing trust records and caches. Confirm installed and loaded versions
separately after the user's reload and in a new thread.

If qualification fails, leave the native UI and working hook in place.
For rollback, stop automatic repair before using the matching CLI's
`patch-webview restore` with that host's original extension path, control
root and verified rollback directory. If any file conflicts, stop and retain
the originals. Recover the previous matching VSIX and plugin snapshot together.
Avoid downgrading an active shared hook or restoring another companion's files.
Reconcile the current owner, published tag and selected versions before retrying.

Before a Windows release, run the noninteractive packaged-runtime check:

```powershell
pwsh -NoProfile -File vscode-control/scripts/windows_background_smoke.ps1 `
  -Vsix .local/submission/codex-decision-0.21.1.vsix `
  -HostExtension '<absolute-installed-Codex-extension>'
```

Optional desktop checks launch isolated VS Code windows. Run them when an interactive check is authorized. Use [browser checks](browser.md) for background rendering validation. See [installation](../setup/installation.md) for trust and installed-hook verification.

The background check supports reviewed host profiles `26.1007.21434`, `26.1021.22027`, `26.51021.22027`, `26.1111.21308`, `26.1117.31558`, `26.1123.101703`, `26.1209.32027`, `26.1215.22330`, `26.1215.41732`, `26.1215.61830`, and `26.1218.51550`. This check requires a reviewed host even when the installed extension can recognize an unlisted build. It copies verified originals into an isolated temporary profile. It checks native installation, restart and concurrent reuse, both PowerShell hook launchers, panel readers, MCP discovery, completion settings, measurement reporting, and exact patch application and restoration. It checks the host bridge, composer script order and router event. It also verifies that the native image helper stays unchanged.

## Publish and deploy

After source, native Windows, browser, TIA, and production-package checks pass, commit the source and matching binaries. Push that commit and verify the complete **Verify** workflow. A failed job must pass before publishing.

Publish a stable GitHub release with the matching `v<version>` tag. Attach the verified standalone ZIP and integrated VSIX. Record SHA-256 hashes with the release assets. Keep archive versions aligned with the plugin, Cargo, and control manifests.

Install the verified VSIX with `code --install-extension <archive> --force`. Verify the installed version. Reload the extension host to activate new code. The integrated installer refreshes the matching plugin and retains cached paths used by existing threads. Verify integration and review changed hooks in `/hooks`. Preserve runtime recovery files. Register MCP through **Decision: Register MCP Tools in Codex** when those tools are wanted. Completion verification remains off until configured.
