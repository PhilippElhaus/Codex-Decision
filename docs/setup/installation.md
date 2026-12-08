# Install and verify

Download the integrated VSIX from the [latest release](https://github.com/PhilippElhaus/Codex-Decision/releases/latest). Open the local Windows workspace or Remote WSL workspace that runs Codex. In **Extensions** (`Ctrl+Shift+X`), select **… → Install from VSIX…**, and choose `codex-decision-0.18.0.vsix`.

If double-clicking the file opens **Visual Studio VSIX Installer**, close that installer and use the VS Code menu. You can also install from a terminal:

```bash
code --install-extension codex-decision-0.18.0.vsix --force
```

This package contains Windows x86_64 and Linux x86_64 hooks, the skill, session controls, settings, and verified composer patch. Install in each workspace host where you use Codex. The bundled CLI installs the hook in each runtime. Remote WSL reuses an existing UNC data path for its own distribution and remembers automatic discovery separately from the Windows setting. Older Windows extension versions that use the former WSL launcher continue to follow that launcher setting. Activation updates an existing local plugin without changing its identity or data directory. A fresh install registers the bundled local marketplace. The installer preserves credentials, settings, session flags, saved originals, and Codex hook trust records. It rejects ambiguous plugin registrations instead of creating a duplicate hook.

By default the extension repairs supported Codex builds at startup and after extension or settings changes. Repairs verify the build's exact files and keep rollback copies outside the repository. A different package version can reuse a reviewed profile only when all four original assets match. Unknown or changed assets show a diagnostic. **Decision: Check Integration (May Install Hook)** can install or refresh the hook and save its runtime location. The command verifies the UI patch without applying it and does not open the panel. Automatic repair runs separately if enabled. Do not use either integration command for a read-only audit. **Decision: Repair Integration** retries the bootstrap, repairs the verified UI patch, and opens the panel. Run **Developer: Reload Window** after the UI patch changes. If only panel recovery failed, run **Decision: Show Latest Decision**.

Temporary installation failures retry after 2, 5, and 15 seconds when automatic repair is enabled. Each retry reruns installation instead of reusing a rejected startup result. Timeouts and recognized temporary access failures can retry. Invalid metadata, conflicting registrations, unsupported builds, and other deterministic refusals report immediately. The **Decision Integration** output channel names the failed phase and a safe diagnostic. It does not print private process output. Manual repair starts a fresh attempt after the underlying problem is corrected.

Decision and Chime use the same `CODEX_HOME/plugins/.companion-install.lock` for the selected runtime. A companion waits up to 11 minutes for the other installer, then retries automatically. This bound covers a complete transaction with several 90-second CLI commands, including failure recovery. The 24-minute parent deadline covers the lock wait and transaction. The kernel releases ownership when the process exits. Keep the retained lock file in place.

The Decision installer backs up cached hook versions before a refresh. It restores older cache paths after Codex completes or fails the refresh. Existing threads can keep their recorded paths; new threads load the selected version. Keep the installation rollback files until the update is verified.

Each patch command waits up to 10 seconds for another Decision check or repair to release its lock. This prevents concurrent VS Code windows from reporting a busy error during normal verification. The kernel releases the lock when its process exits. If contention continues, Decision reports the diagnostic before writing any Codex files. Run **Decision: Repair Integration** to retry.

Open `/hooks` in the Codex window that runs your tools. Review any new or modified **Codex Decision** hook definitions. If you approve them, trust them and start a new local thread. Windows and Remote WSL keep separate trust records. The installer preserves those records. The five provider-backed lifecycle settings also require an explicit choice in **Decision: Configure Lifecycle Hooks**.

For a CLI check, pass the affected window's working directory with `--cwd` and its Codex executable with `--codex`. Omitting `--codex` uses `codex` on `PATH`, which can select another installation.

```bash
decisionctl check-hook-trust --cwd /absolute/path/to/workspace --codex /absolute/path/to/codex
```

A successful API connection test does not establish hook activity. When enabled, the composer also reflects current hook, version, configuration, and panel faults. A current hook error or version mismatch makes it red even if the API probe succeeds. A restored receipt from an older hook version is amber until a new local result verifies the installed version. A newer successful result or intentional skip clears an older hook-error indication. The composer and Decision panel show the selected thread's same request and skip counts and current hook-activity explanation.

Check integration, hook trust, and the selected thread's enabled flag when no decisions appear. A normal local result produces a fresh hook-health record. Small, exact-source, sensitive, and unsupported outputs can skip intentionally. A classification keep already used an API request but produces no line judgments. The [measurement guide](../operations/measurement.md) separates these stages and reports the observed limits.

A new local thread starts enabled. Each thread retains its later on/off choice and activity under `PLUGIN_DATA/sessions/<sha256-of-session-id>/`. Provider settings and credentials remain shared by the installation. Windows WSL directories use `700` and configuration files use `600`. After one minute without a receipt, the control reports missing hook activity.

Code-mode hooks act on nested tools. Decision's `continue: false` feedback does not reject the JavaScript tool promise, so a script can still print its original return value. A saved replacement receipt does not establish model-context reduction. See the [official code-mode hook contract](https://learn.chatgpt.com/docs/hooks#tool-calls-from-code-mode).

Build the integrated package with `./scripts/build_control.sh`. Generated packages stay in `.local/submission/`. See [VS Code architecture](../architecture/vscode.md) for patch boundaries and supported builds.

## Recover after a Codex update

1. Install the latest Decision VSIX through **Extensions → … → Install from VSIX…** in VS Code on the affected machine.
2. Run **Developer: Reload Window** to load the new extension.
3. Run **Decision: Repair Integration**.
4. Reload the window after a successful repair.
5. Run **Decision: Check Integration (May Install Hook)** and confirm that it reports `ready`.

For a `WSL path conversion` failure, check the selected WSL distribution before retrying repair. Keep Codex's Windows/WSL setting aligned with the runtime you use; changing runtimes selects a separate Decision data store.

Codex's `could not start its user interface` message is a separate renderer-startup failure. Decision's unsupported-version check refuses before it writes any Codex files. If the UI still fails after the update and repair, inspect the **Codex** output channel and **Developer: Open Webview Developer Tools** for the first renderer error. Preserve the rollback directory and plugin data. Do not remove credentials or chat history to troubleshoot this message.

## GitHub updates

The extension provides automatic updates from this repository's public GitHub Releases. No Marketplace listing or GitHub sign-in is required. Install the VSIX once on each older machine to enable the updater.

The installed control checks for a newer stable release at startup when the previous check is at least 24 hours old. It also checks while VS Code stays open. It downloads the matching `codex-decision-<version>.vsix`, verifies its size and GitHub's SHA-256 digest, and passes the local package to VS Code's extension installer. A successful update offers **Reload Window**. The updater does not force a reload during your work. Normal activation after reload updates the bundled hook and repairs supported Codex builds.

Run **Decision: Check for Updates** to bypass the daily interval. Disable `codexDecision.autoUpdate` in user settings to stop automatic checks and installation. The manual command still works. Development and extension-test instances do not check automatically. Prereleases, older versions, missing assets, and invalid downloads are not installed. The **Decision Updates** output channel reports update status. An offline or rate-limited background check leaves the current installation in place.

Update requests go to the fixed GitHub repository and GitHub's release-asset hosts. They do not include chat content, tool output, provider credentials, or a GitHub token. See [data handling](../reference/privacy.md).

## Standalone CLI

Linux x86_64 CLI users can install the hook without VS Code:

```bash
codex plugin marketplace add https://github.com/PhilippElhaus/Codex-Decision
codex plugin add codex-decision@codex-decision
```

Build its ZIP with `./scripts/build_submission.sh`. A registered local marketplace uses its own source directory. Update that source from the package before running `codex plugin add`; preserve the previous package for rollback. `codex plugin marketplace upgrade` refreshes Git marketplaces.

Without the session control, enable the hook explicitly. To opt into installation-wide filtering, add `"scope": "global"` to schema-5 `PLUGIN_DATA/config.json` and set `"enabled": true`. A session config overrides this global choice. [config.example.json](../../config.example.json) shows the fields.

The current session schema is 5. Shared settings use schema 4. See [configuration](../reference/configuration.md) for precedence and defaults.
