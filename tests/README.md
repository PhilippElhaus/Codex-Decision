# Tests

The [Verify workflow](../.github/workflows/verify.yml) runs on GitHub-hosted runners for pull requests and pushes to `main`. The Linux job runs the full Rust, Node and Python suites without restoring or saving coverage maps. Native Windows, Chromium, provider-failure, interruption, publication and package checks remain mandatory. CI uses stable Rust, Node 22 and Python 3.12. Offline validation uses synthetic replies and needs no API key.

## Run native suites

From the repository root:

```bash
cargo test --locked -p codex-decision
cargo clippy --locked --all-targets -- -D warnings
npm test --prefix vscode-control
python -B -m unittest discover -s tests -p 'test_*.py'
```

Set `DECISIONCTL_TEST` to the freshly built `decisionctl` when the Cargo target directory is nonstandard. This prevents the retained-history differential check from skipping for a missing verification binary.

Use the dependency-free launcher for function-level selection. No npm installation is required:

```bash
npm run tia:collect
npm test
npm run test:affected -- --base=main --head=HEAD
npm run test:full
```

The launcher builds the native test runtime before Node's differential checks. Cargo output defaults to `.cache/cargo`. Coverage and Python bytecode use separate `.cache/` subdirectories. Set `PYTHON` to an explicit interpreter path when needed. Local Rust coverage collection requires `llvm-tools-preview`.

Use `npm run test:full` to bypass local selection. An unavailable Git comparison forces all three native suites to run in full. A changed function without direct coverage forces its full suite even if a test reads the file. See [test impact analysis](../docs/development/test-impact.md) for local collection, fallback and recovery. Confirm the full Verify result before release.

## Discovery and ownership

Node discovers `.test.cjs` entrypoints recursively under `tests/`, including existing `e2e`, `edge`, and `load` directories. New `end2end`, `edgecase`, and `regression` directories are also discovered. Imported `.cases.cjs` modules register once in their existing worker. Activity cases live under `tests/unit/activity/`; extension cases live under `tests/integration/extension/`. Preserve declaration order, shared globals, and the composer's ordered lifecycle. Loader mocks restore the original loader in `finally`.

Rust private tests remain beside private code. Integration targets remain under `rust/decision/tests/`. Provider encoding, models, response parity, and budget tests share the `providers` target. Process, custom-provider, and platform tests retain their boundaries. Python discovery uses `test_*.py` under `tests/`.

Advisory tests cover exact original preservation, both provider protocols, Score distributions, structured-input budgets, cache counts, MCP framing, and native Stop continuation. They also cover private Windows fixtures, incomplete/stale evidence, measurement gaps, command cancellation, and Test Explorer publication of original failures. Use synthetic loopback endpoints; no provider key is needed.

Trace hook, bridge, packaging, generated fragments, dynamic loads, and runtime file reads before narrowing a suite. File-name filters alone are not impact analysis. Keep complete coverage when the dependency boundary is uncertain.

The `assistance_process` Cargo target exercises prompt capture, multi-hunk patch conflicts, claim and deliverable review, worker and compact evidence ranking, and interrupted-operation recovery through the native hook entry point. The lifecycle settings integration tests exercise the VS Code commands and partial updates. Fast-path unit tests cover literal PowerShell reads.

## Mandatory boundary checks

Linux runs standard permissions and repeats telemetry contracts with `umask 077`. Native process tests cover exact originals, incomplete and failed batches, privacy, request bounds, publication/interruption recovery, configuration, trust inspection, and pinned patch lifecycle. Native Windows checks cover installers, bounded reads, credentials, private records, updates, telemetry, and atomic writes. File-link checks can skip when the platform lacks link permission; directory-junction checks remain separate.

Native Windows CI runs the `decision-hook` and `decisionctl` unit targets alongside the native process tests. The Python submission-host check runs on POSIX because it executes a shell build entry point. The other Python package checks also run on Windows.

Node covers the host/route bridges, settings, per-thread state, panel recovery, private paths, provider transport and TLS, updater verification, publication readers, and log retention. Python covers packaging, installer preservation, documentation links, and TIA fallback boundaries. Chromium renders the real composer, settings and both Decision panel tabs. Packaging verifies both production runtimes and exact source bytes.

More procedures:

- [Synthetic corpus, stress, and interruption checks](../docs/development/evaluation.md)
- [CPU, allocation, and concurrency checks](../docs/development/performance.md)
- [Browser validation and screenshots](../docs/development/browser.md)
- [Builds and packaged-runtime checks](../docs/development/builds.md)
- [Read-only usage audit](../docs/operations/measurement.md) and [telemetry audit](../docs/operations/telemetry.md)

## Native and lab-specific checks

Lab-Control containers can have a nonexecutable `/tmp`. Keep ordinary data there. Set `CODEX_DECISION_TEST_EXECUTABLE_TMP_ROOT` to an explicit executable user cache or ignored `/workspace/.local/` directory for executable fixtures. The publication barrier accepts `--barrier-build-root` for its shared library.

The noninteractive Windows package check is documented in [builds](../docs/development/builds.md). Optional desktop checks launch isolated VS Code windows:

```powershell
pwsh -NoProfile -File vscode-control/scripts/windows_integrated_smoke.ps1 -Native
pwsh -NoProfile -File vscode-control/scripts/windows_panel_smoke.ps1 -Distro Ubuntu
```

The integrated check selects the current VSIX and the installed Codex host. Use `-Vsix` or `-HostExtension` to select explicit inputs. To check the older Windows-hosted WSL launcher, omit `-Native` and pass a supported Windows host that also ships `bin/linux-x86_64/codex`. Remote WSL runs its own Linux extension host and has a separate deployment check. For optional WSL publication tests, set `CODEX_DECISION_TEST_WSL_DISTRO=Ubuntu` before running Node tests from Windows. Use isolated synthetic profiles and preserve installed extensions, keys, chats, and live runtime state.
