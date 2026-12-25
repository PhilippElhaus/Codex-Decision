"use strict";

// Runs with native Node only. It never starts VS Code or reads a user profile.
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const crypto = require("node:crypto");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const run = promisify(execFile);
const [taskRoot, control, host, codex, report] = process.argv.slice(2);
const digest = bytes => crypto.createHash("sha256").update(bytes).digest("hex");

async function fingerprint(filenames) {
  return Promise.all(filenames.map(async filename => {
    const stat = await fs.stat(filename);
    return [filename, stat.size, stat.mtimeMs, digest(await fs.readFile(filename))];
  }));
}

async function checkComposer(original, patched) {
  const [handler, html] = await Promise.all(original.slice(0, 2).map(([file]) => fs.readFile(file, "utf8")));
  assert.equal(handler.split('executeCommand("codexDecision.bridge"').length, 2, "one host bridge");
  const scripts = '<script src="./assets/decision-control.js"></script>\n<script src="./assets/decision-settings.js"></script>\n';
  assert.equal(html.split(scripts).length, 2, "one set of Decision scripts");
  assert.ok(html.indexOf(scripts) < html.indexOf('<script type="module"'), "load Decision before the app");
  const changed = original.slice(2).filter((entry, i) => entry[3] !== patched[i + 2][3]);
  assert.equal(changed.length, 1, "native Windows must leave the image helper intact");
  const router = await fs.readFile(changed[0][0], "utf8");
  assert.equal(router.split('new Event("codex-decision-route")').length, 2, "one route event in the router");
}

async function hook(installation, command, shell, session, toolResult = {}) {
  const event = JSON.stringify({ hook_event_name: "PostToolUse", session_id: session,
    tool_name: "exec_command", tool_use_id: "background-fixture", tool_input: { cmd: "printf routine" },
    tool_response: "Synthetic routine output", ...toolResult });
  return new Promise((resolve, reject) => {
    const child = execFile(shell, ["-NoProfile", "-NonInteractive", "-Command", command], {
      env: { ...process.env, PLUGIN_ROOT: installation.pluginRoot, PLUGIN_DATA: installation.dataDirectory },
      timeout: 30_000, maxBuffer: 8192, windowsHide: true,
    }, (error, stdout, stderr) => {
      if (error) reject(new Error(`Packaged hook failed under ${path.basename(shell)} (${error.code})`));
      else resolve({ stdout, stderr });
    });
    child.stdin.end(event);
  });
}

async function main() {
  assert.equal(process.platform, "win32");
  for (const filename of [taskRoot, control, host, codex, report]) assert(path.isAbsolute(filename));
  const result = { ok: false, packageSha256: process.env.DECISION_BACKGROUND_PACKAGE_SHA256,
    runId: process.env.DECISION_BACKGROUND_RUN_ID, checks: [] };
  const checkpoint = () => fs.writeFile(report, JSON.stringify(result, null, 2) + "\n");
  try {
    const { runInstaller } = require(path.join(control, "integrated-install.js"));
    const core = require(path.join(control, "core.js"));
    const payload = path.join(control, "plugin");
    const bundledCli = path.join(payload, "hooks/bin/windows-x86_64/decisionctl.exe");
    const FILES = (await fs.readdir(payload, { withFileTypes: true, recursive: true }))
      .filter(entry => entry.isFile()).map(entry => path.relative(payload, path.join(entry.parentPath, entry.name)));
    const install = options => runInstaller(run, bundledCli, options);
    const options = { payload, codex, home: path.join(taskRoot, "home"), codexHome: process.env.CODEX_HOME };
    const pluginParent = path.join(options.codexHome, "plugins");
    const unrelated = path.join(options.home, "unrelated");
    const junction = path.join(pluginParent, "unrelated-fixture-link");
    await fs.mkdir(pluginParent, { recursive: true });
    await fs.mkdir(unrelated);
    await fs.symlink(unrelated, junction, "junction");
    let first;
    try {
      first = await install(options);
      assert((await fs.lstat(junction)).isSymbolicLink());
      assert.equal(await fs.readlink(junction), unrelated);
    } finally {
      await fs.unlink(junction);
      await fs.rmdir(unrelated);
    }
    result.checks.push("native installation tolerates an unrelated junction in the shared plugin directory");
    assert.equal(first.status, "installed");
    const controlPackage = JSON.parse(await fs.readFile(path.join(control, "package.json")));
    const version = controlPackage.codexDecisionHookVersion;
    assert.equal(first.version, version);
    for (const key of ["marketplacePath", "dataDirectory", "pluginRoot", "decisionctl"]) {
      assert.equal(first[key], path.win32.normalize(first[key]), key);
    }
    for (const filename of FILES) assert.deepEqual(await fs.readFile(path.join(first.pluginRoot, filename)),
      await fs.readFile(path.join(payload, filename)), `cache exactness: ${filename}`);
    const watched = FILES.map(filename => path.join(first.pluginRoot, filename));
    const before = await fingerprint(watched);
    assert.equal((await install(options)).status, "ready");
    const concurrent = await Promise.all([install(options), install(options)]);
    assert(concurrent.every(item => item.status === "ready"));
    assert.deepEqual(await fingerprint(watched), before);
    const listed = JSON.parse((await run(codex, ["plugin", "list", "--json"],
      { timeout: 30_000, maxBuffer: 2_000_000, windowsHide: true })).stdout);
    const registrations = listed.installed.filter(item => item.name === "codex-decision");
    assert.equal(registrations.length, 1);
    assert.equal(registrations[0].enabled, true);
    assert.equal(registrations[0].version, version);
    result.checks.push("actual native Codex installs the exact packaged payload once; restart and concurrent checks preserve every cached byte and timestamp");
    const trust = await run(first.decisionctl,
      ["check-hook-trust", "--cwd", taskRoot, "--codex", codex, "--plugin-id", first.pluginId, "--json"],
      { timeout: 40_000, maxBuffer: 8192, windowsHide: true });
    const hookReview = JSON.parse(trust.stdout);
    assert.equal(hookReview.pluginId, first.pluginId);
    assert.equal(hookReview.status, "untrusted");
    result.checks.push("the bundled Codex app-server reports the freshly installed PostToolUse hook awaiting its first review");
    await assert.rejects(fs.access(path.join(first.dataDirectory, ".env")), { code: "ENOENT" });

    const session = "background-native-thread";
    const selected = core.sessionDirectory(first.dataDirectory, session);
    assert.equal((await core.ensureSessionDefaults(selected)).enabled, true);
    await core.writeSelection(selected, false);
    const manifest = JSON.parse(await fs.readFile(path.join(first.pluginRoot, "hooks/hooks.json")));
    const command = manifest.hooks.PostToolUse[0].hooks[0].commandWindows;
    assert.equal(typeof command, "string");
    const shells = ["pwsh.exe", path.join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe")];
    for (const shell of shells) {
      const reply = await hook(first, command, shell, session);
      assert.equal(reply.stderr, "");
      assert.deepEqual(JSON.parse(reply.stdout), {});
    }
    await assert.rejects(fs.access(path.join(selected, "logs")), { code: "ENOENT" });
    await core.writeSelection(selected, true);
    const reply = await hook(first, command, shells[0], session);
    assert.equal(reply.stderr, "");
    assert.deepEqual(JSON.parse(reply.stdout), {});
    const health = await core.readHookHealth(selected);
    assert.equal(health.seen, 1);
    assert.equal(health.skipped, 1);
    assert.equal(health.api_requests, 0);
    assert.equal(health.errors, 0);
    result.checks.push("packaged hook receives stdin under PowerShell 7 and its 5.1 fallback; enabled short-output handling writes private health with no API request");

    const logs = path.join(selected, "logs");
    await fs.writeFile(path.join(logs, "latest-decision.json"), JSON.stringify({ version: 4,
      id: "a".repeat(32), receipt_id: "b".repeat(32), at: "2020-01-01T00:00:00Z", filter: "output", status: "keep",
      batch: { number: 1, count: 1, target_count: 2 }, batch_elapsed_ms: 20,
      rows: [{ line: 1, excerpt: "Synthetic routine line", action: "omit", reason: "irrelevant", task_relevant: .01 },
        { line: 2, excerpt: "Synthetic diagnostic line", action: "keep", reason: "task_relevant", task_relevant: .99 }],
      totals: { seen: 2, judged: 2, kept: 1, omitted: 1, protected: 0, unjudged: 0, requests: 2 } }));
    const panel = require(path.join(control, "panel-state.js"));
    assert.equal((await panel.readLatestPanelDecision(selected)).rows.length, 2);
    assert.equal((await panel.readPanelActivity(selected)).calls, 0);
    result.checks.push("packaged panel readers load native snapshots and hook activity without a desktop window");

    const testInput = { cmd: "node --test example.test.js" };
    const runTest = (exit_code, output) => hook(first, command, shells[0], session, {
      cwd: taskRoot, tool_input: testInput, tool_response: { exit_code, output },
    });
    await runTest(1, "AssertionError: expected 2, received 1");
    const offered = await panel.readPanelActivity(selected);
    assert.equal(offered.triageFailure.name, testInput.cmd);
    assert.match(offered.triageFailure.id, /^[a-f0-9]{64}$/);
    assert(!JSON.stringify(offered).includes("AssertionError"));
    assert.equal(offered.calls, 0);
    await runTest(0, "One test passed");
    assert(!((await panel.readPanelActivity(selected)).triageFailure));
    result.checks.push("a failed test offers triage without an API call and a passing rerun clears the offer");

    const assistance = require(path.join(control, "assistance-client.js"));
    const { syncMcpBinding } = require(path.join(control, "mcp-binding.js"));
    const binding = { ...first, codex, backend: "native" };
    assert.equal(await syncMcpBinding(binding), "unregistered");
    const previouslyRegistered = path.join(path.dirname(first.pluginRoot), "0.0.1", "hooks/bin/windows-x86_64/decision-hook.exe");
    await run(codex, ["mcp", "add", "codex-decision", "--env", `PLUGIN_DATA=${first.dataDirectory}`,
      "--", previouslyRegistered, "--mcp"], { windowsHide: true });
    assert.equal(await syncMcpBinding(binding), "updated");
    assert.equal(await syncMcpBinding(binding), "current");
    result.checks.push("the Codex app-server moves an existing MCP registration to the installed hook and leaves a fresh install opted out");
    const nativeRuntime = { command: path.join(first.pluginRoot, "hooks/bin/windows-x86_64/decision-hook.exe"), args: [],
      env: { ...process.env, PLUGIN_DATA: first.dataDirectory } };
    const handshake = await assistance.runProcess(nativeRuntime.command, ["--mcp"], { env: nativeRuntime.env,
      input: [JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } }),
        JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list" })].join("\n") + "\n" });
    const mcp = handshake.trim().split("\n").map(line => JSON.parse(line));
    assert.equal(mcp[0].result.serverInfo.version, version);
    assert.deepEqual(mcp[1].result.tools.map(tool => tool.name), ["rank_context", "triage_failure", "verify_completion"]);
    await assistance.request(nativeRuntime, { version: 1, completion_verification: "observe" }, { flag: "--assistance-settings" });
    const review = JSON.parse(await fs.readFile(path.join(first.dataDirectory, "assistance.json")));
    assert.equal(review.completion_verification, "observe");
    const newFlags = await assistance.request(nativeRuntime, { version: 1, worker_briefing: true }, { flag: "--assistance-settings" });
    assert.equal(newFlags.completion_verification, "observe");
    assert.equal((await assistance.request(nativeRuntime, {}, { flag: "--assistance-settings" })).worker_briefing, true);
    await assistance.request(nativeRuntime, { version: 1, completion_verification: "off" }, { flag: "--assistance-settings" });
    const delivery = require(path.join(control, "delivery-report.js"));
    const measurements = await delivery.readDeliveryReport(selected);
    assert.equal(measurements.delivery, "unverified");
    assert.equal(measurements.causal_savings, null);
    result.checks.push("packaged MCP lists all three advisory tools; native completion settings round-trip; usage report preserves delivery uncertainty");

    const hostManifest = JSON.parse(await fs.readFile(path.join(host, "package.json")));
    result.codexVersion = hostManifest.version;
    result.controlVersion = controlPackage.version;
    result.version = version;
    const entries = await fs.readdir(path.join(host, "webview/assets"), { recursive: true, withFileTypes: true });
    const modules = entries.filter(entry => entry.isFile()).map(entry => path.join(entry.parentPath, entry.name));
    assert.equal(modules.length, 2, "the host fixture must contain both hash-verified webview modules");
    const hostFiles = [path.join(host, "out/extension.js"), path.join(host, "webview/index.html"), ...modules];
    const original = await fingerprint(hostFiles);
    const rollbackParent = path.join(process.env.LOCALAPPDATA, "Codex/codex-decision/rollback");
    await fs.mkdir(rollbackParent, { recursive: true });
    const backup = path.join(rollbackParent, hostManifest.version);
    const patch = async action => run(first.decisionctl,
      ["patch-webview", action, "--root", control, "--extension", host, "--backup", backup],
      { timeout: 30_000, maxBuffer: 8192, windowsHide: true });
    assert.equal(JSON.parse((await patch("status")).stdout).status, "unpatched");
    await patch("apply");
    assert.equal(JSON.parse((await patch("status")).stdout).status, "ready");
    const patched = await fingerprint([...hostFiles, path.join(backup, "manifest.json")]);
    await checkComposer(original, patched);
    result.checks.push("one host bridge, ordered composer scripts and one router event with the native image helper unchanged");
    const { runIntegration } = require(path.join(control, "integration.js"));
    const inspected = await runIntegration({ host: { extensionPath: host, packageJSON: hostManifest },
      controlRoot: control, dataDirectory: first.dataDirectory, backend: "native",
      localAppData: process.env.LOCALAPPDATA, repair: true });
    assert.equal(inspected.status, "ready");
    assert.equal(inspected.changed, false);
    assert.deepEqual(await fingerprint([...hostFiles, path.join(backup, "manifest.json")]), patched);
    await patch("restore");
    assert.equal(JSON.parse((await patch("status")).stdout).status, "unpatched");
    const restored = await fingerprint(hostFiles);
    assert.deepEqual(restored.map(item => [item[0], item[1], item[3]]), original.map(item => [item[0], item[1], item[3]]));
    for (const filename of ["decision-control.js", "decision-settings.js", "decision-icon.png"]) {
      await assert.rejects(fs.access(path.join(host, "webview/assets", filename)), { code: "ENOENT" });
    }
    result.checks.push("native checker verifies four real pinned Codex assets, applies the patch, leaves a ready patch unchanged, and restores exact original hashes");
    result.ok = true;
  } catch (error) {
    result.error = String(error.message).replace(/[\r\n\t]/g, " ").slice(0, 1200);
    process.exitCode = 1;
  } finally { await checkpoint(); }
}

main().catch(() => { process.exitCode = 1; });
