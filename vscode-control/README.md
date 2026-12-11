# Codex Decision for VS Code

The integrated extension contains the native Decision hook, skill, composer control, settings, and bottom panel. Install it alongside Codex in each workspace host. Remote WSL runs the Linux x86_64 hook and uses its own data store. The older Windows-to-WSL Codex launcher remains supported where the installed Codex release provides it.

Install the release VSIX through **Extensions → … → Install from VSIX…** in Visual Studio Code. Reload after integration repair. Review the current hook in `/hooks` when Codex requires trust. **Decision: Check Integration (May Install Hook)** verifies the UI patch after hook bootstrap. It is not a read-only audit command. Use **Decision: Repair Integration** to apply the verified UI patch or reopen the panel.

Connect through OpenAI Decisions, TypeSafe Jev, or a compatible custom endpoint. Saved secrets stay private. Click **decision** to change the selected thread. Settings apply to the installation. The panel shows the latest line evaluation, API calls by use, and output totals for the selected thread. With no thread selected, **Totals** shows calls made outside threads.

Decision watches the installed Codex files and repairs the composer on supported builds, including after a partial reinstall. A newly unsupported build keeps the hook available and triggers a stable-release check. The VSIX keeps the control, hook, CLI and skill on the same release and refreshes standard MCP registrations that use an older hook. Start a new thread to load an updated hook. Automatic updates verify the package size and SHA-256 and offer a window reload. Disable `codexDecision.autoUpdate` for manual checks.

Prepared hook output does not establish delivered context or token savings. Code-mode wrappers can still print original nested results.

Current guides:

- [Configure automatic requirements checks, evidence handoffs, and interrupt recovery](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/configuration.md)

- [Context ranking and Codex MCP registration](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/context-ranking.md)
- [Failure triage in Test Explorer](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/failure-triage.md)
- [Opt-in completion verification](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/completion-verification.md)

- [Install and recover](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/setup/installation.md)
- [Configure providers](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/setup/providers.md)
- [Use the composer and panel](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/usage.md)
- [Privacy](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/reference/privacy.md)
- [VS Code architecture and supported patch profiles](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/architecture/vscode.md)
- [Measure effectiveness](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/operations/measurement.md)
- [Build and verify](https://github.com/PhilippElhaus/Codex-Decision/blob/main/docs/development/builds.md)

From this directory, `npm test` runs the existing Node suite. Repository-level Nx commands and function-coverage collection are documented in the [test guide](https://github.com/PhilippElhaus/Codex-Decision/blob/main/tests/README.md).
