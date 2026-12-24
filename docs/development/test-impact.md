# Function-level test impact analysis

This repository has one test project. A dependency-free launcher coordinates Cargo, Node's built-in runner, and Python unittest. Local selection uses recorded per-test function coverage.

## Full verification

[Verify](../../.github/workflows/verify.yml) runs on GitHub-hosted runners for pull requests and pushes to `main`. The Linux `offline` job passes `--full` to all three native suites. It skips collection, restore and upload of suite baselines. Changes to shipped binaries already require full testing, and a valid map checksum cannot prove that every test was recorded.

Check the Verify job logs and workflow result for the exact revision. The `package` job requires `windows`, `offline`, and `browser` to pass. It uses the Windows binaries from that run and builds the Linux binaries for both [release packages](builds.md). Local selections and plans cannot certify a release.

## Commands

Run from the repository root with Node 22 or newer, Python, Git, and Rust available:

```bash
npm test
npm run test:full
npm run tia:collect
npm run test:affected -- --base=main --head=HEAD
```

`npm test` builds the native test runtime, then runs all three selectors concurrently. `test:full` always executes the complete native suites. Verdicts are not cached. `tia:collect` runs the suites sequentially and replaces function evidence only after successful validation.

`test:affected` compares committed Git revisions. An empty comparison does no work. A nonempty comparison runs the local selectors. If Git cannot resolve a revision or compute the diff, the launcher forces `--full` for every native suite. Both paths also run the browser, quality, interruption and package smoke checks after the native suites pass. Use `npm test` for uncommitted work.

Set `PYTHON` to an explicit interpreter path when needed. The launcher places bytecode under `.cache/python`. Cargo defaults to `.cache/cargo`; `CARGO_TARGET_DIR` selects a different native build directory. Baselines live under `.cache/tia`. Instrumented Rust builds use `.cache/cargo-coverage`. Shared dependency download caches remain user-local.

Rust coverage requires `rustup component add llvm-tools-preview` for the active toolchain. Inspect plans without executing tests:

```bash
python scripts/tia/run.py node --plan
python scripts/tia/run.py python --plan
python scripts/tia/run.py rust --plan
```

Plans show the mode, reason and selected test identities. Each selector compares the current source snapshot with its baseline. Collection can include uncommitted work, but source changes during collection prevent baseline replacement.

## Function evidence

| Runner | Collection | Selection |
| --- | --- | --- |
| Node | V8 function coverage around each top-level test; initialization and file hooks apply to every test in that worker | Escaped native name patterns per entrypoint |
| Python | Function-call tracing per unittest method; discovery and class fixtures apply to every method | Fully qualified unittest method identities |
| Rust | LLVM instrumentation per native test process, including instrumented hook/CLI children | Rebuild test targets, then run exact native test names |

Nested Node cases retain their parent lifecycle. Imported `.cases.cjs` files register once in their existing worker. Rust private tests remain beside private code. Rustdoc checks remain complete. Python discovery remains recursive under `tests/`.

Selection maps changed lines to the smallest recorded containing function. Each changed function needs direct coverage from at least one test. Otherwise the entire suite runs. When coverage exists, the selector includes all tests that executed the function, explicit readers of the file and child-process cases. A file read or child process alone cannot establish function coverage.

## Full-suite fallback

Missing or corrupt maps and mismatches in runtime versions, platform, native CLI bytes or execution settings trigger full testing. Added or deleted files, module-level changes, unmapped functions, fixtures, configuration, generated assets and cross-language changes also run complete relevant suites. Changes to Node test declarations or helpers run the full Node suite because the recorded test names may no longer match.

Cargo integration targets always accompany selected Rust unit cases because child processes can clear instrumentation settings. Browser, provider-failure, interruption/publication, native Windows, and production-package checks retain their complete CI boundaries. Documentation changes still reach Python's link and package checks.

If a local selection looks incomplete, run `npm run test:full` to bypass the maps. Use `npm run tia:collect` on a known-good checkout to replace them. A failed collection preserves the previous map for that suite. Maps stay in the ignored local cache and never enter release packages.
