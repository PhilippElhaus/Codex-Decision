# Codex Decision

<img src="assets/logo.png" width="56" alt="Codex Decision logo">

Codex Decision selects repetitive lines for removal from supported local tool output. Local safeguards keep diagnostics, exact source, exhaustive results, and completion evidence. Every shortened result links to its complete original.

**Codex Decision 0.21.0** — [Download the integrated VSIX](https://github.com/PhilippElhaus/Codex-Decision/releases/latest).

## Get started

Install the VSIX in **Visual Studio Code** through **Extensions → … → Install from VSIX…**, or run:

```bash
code --install-extension codex-decision-0.21.0.vsix --force
```

The package contains Windows and Linux x86_64 runtimes, session controls, settings, a panel, and a verified Codex UI patch. Native Windows needs no WSL or Python. Install the extension in the same workspace host as Codex, including Ubuntu for Remote WSL. Each runtime retains its own plugin data and credentials.

Reload VS Code after integration repair. Review the **Codex Decision** hook definitions in `/hooks` when Codex requests trust. Select **OpenAI Decisions**, **TypeSafe Jev**, or a compatible **Custom provider** in **Connect Decision**. Test and save the connection. Credentials stay out of chat.

Click **decision** in the composer to change the current thread's enabled state. Open **Codex settings → Decision** to choose Monitor or Filter, adjust relevance, and manage retention. In the **Decision** panel, **Latest** shows the last line evaluation. **Totals** shows API calls by use and the thread's filtering results. With no thread selected, it shows calls made outside threads, including connection checks and MCP tools.

<img src="docs/images/decision-panel.png" width="1000" alt="Decision panel with synthetic line judgments and thread activity">

The integrated VSIX updates the control, hook, CLI and skill together. It also moves an existing standard Decision MCP registration to the matching executable. Reload the window when prompted and start a new thread to load the updated hook.

Decision can repair the composer after a Codex update without waiting for a new Decision release when the [integration checks](docs/architecture/vscode.md#supported-patch-profiles) recognize the new layout. If the checks fail, Decision leaves the composer unchanged. The hook remains available. With automatic updates enabled, Decision checks GitHub for a compatible release when it encounters an unsupported build.

Use **Decision: Check Integration (May Install Hook)** to verify the UI patch after hook bootstrap. Use **Decision: Repair Integration** to retry synchronization and restore the composer and panel.

A prepared replacement does not prove downstream context reduction or billed-token savings. Code-mode wrappers can still print an original nested tool result. See [measurement limits](docs/operations/measurement.md).

## Additional Decision tools

Run **Decision: Register MCP Tools in Codex** to add the native `rank_context`, `triage_failure`, and `verify_completion` tools. The companion also provides editor commands for each workflow and publishes failure reviews in Test Explorer. Scores remain advisory; function coverage selects tests.

Use **Decision: Show Usage Measurements** to compare observed Monitor/Filter token usage and inspect reported provider cache hits. Use **Decision: Configure Completion Verification** for opt-in Stop review. Observe reports unsupported claims. Enforce can request one continuation for an explicit contradiction. See [context ranking](docs/reference/context-ranking.md), [failure triage](docs/reference/failure-triage.md), and [completion verification](docs/reference/completion-verification.md).

**Decision: Configure Lifecycle Hooks** lets you enable five automatic workflows individually. [Requirements and patch review](docs/reference/requirements.md) compares requested outcomes and proposed edits with explicit instructions. [Evidence handoffs](docs/reference/evidence-handoffs.md) rank observations for a starting worker or a thread that has just been compacted. [Interrupt recovery](docs/reference/interruption.md) suggests a read-only check when you explicitly resume an interrupted operation. The local filter also recognizes PowerShell source reads such as `Get-Content -LiteralPath README.md`.

## Documentation

Start with the [documentation index](docs/README.md). Direct guides:

- [Installation and recovery](docs/setup/installation.md)
- [Provider credentials and custom endpoints](docs/setup/providers.md)
- [Using the composer and panel](docs/reference/usage.md)
- [Configuration](docs/reference/configuration.md), [filtering](docs/reference/filtering.md), and [privacy](docs/reference/privacy.md)
- [Architecture](docs/architecture/overview.md)
- [Tests](tests/README.md), [function-level test selection](docs/development/test-impact.md), and [package builds](docs/development/builds.md)

Development uses native Cargo, Node's built-in runner, and Python unittest. The dependency-free test launcher selects tests from valid per-test function coverage. Missing or uncertain evidence runs the complete relevant suite. CI retains browser, Windows, interruption, provider-failure, and package gates. Build and analysis caches stay under ignored `.cache/`; release and review artifacts stay under `.local/`.
