"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const Module = require("node:module");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

test("the panel omits malformed or non-private test captures without losing normal totals", async t => {
  const { readPanelActivity, readCapturedTestFailure } = require("../../vscode-control/panel-state");
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "decision-failure-record-"));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const logs = path.join(directory, "logs"), filename = path.join(logs, "failed-test.json");
  await fs.mkdir(logs, { mode: 0o700 });
  await fs.writeFile(path.join(directory, "config.json"), JSON.stringify(
    { schema_version: 4, enabled: true, mode: "replace", relevance_policy: { relevant_max: 5 } }));
  const valid = { version: 1, name: "npm test", id: "2".repeat(64), output: "expected 9, got 7", excerpt: false };
  const cache = {};
  for (const bad of [{ ...valid, output: " " }, { ...valid, output: "λ".repeat(12_001) },
    { ...valid, excerpt: "false" }, { ...valid, id: "../outside" }, { ...valid, extra: true }]) {
    await fs.writeFile(filename, JSON.stringify(bad), { mode: 0o600 });
    await assert.rejects(readCapturedTestFailure(directory), /Invalid captured/);
    const activity = await readPanelActivity(directory, cache);
    assert.equal(activity.calls, 0);
    assert.equal(activity.triageFailure, undefined);
  }
  await fs.writeFile(filename, JSON.stringify(valid));
  assert.equal((await readPanelActivity(directory, cache)).triageFailure.id, valid.id);
  const link = path.join(directory, "linked-failure");
  await fs.link(filename, link);
  assert.equal((await readPanelActivity(directory, cache)).triageFailure, undefined);
  await assert.rejects(readCapturedTestFailure(directory), /Unsafe/);
  await fs.unlink(link);
  if (process.platform !== "win32") {
    await fs.chmod(filename, 0o644);
    assert.equal((await readPanelActivity(directory, cache)).triageFailure, undefined);
    await assert.rejects(readCapturedTestFailure(directory), /Unsafe/);
  }
});

test("panel counts calls made for the selected thread and sends only user-facing totals", async t => {
  const { readPanelActivity } = require("../../vscode-control/panel-state");
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "decision-panel-activity-"));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const directory = path.join(root, "sessions", "a".repeat(64));
  const advisory = path.join(directory, "assistance");
  const other = path.join(root, "sessions", "b".repeat(64));
  const fixture = require("../fixtures/activity-accounting.json").find(row => row.name === "current_exact");
  const writeHealth = async (target, fields) => {
    await fs.mkdir(path.join(target, "logs"), { recursive: true, mode: 0o700 });
    await fs.writeFile(path.join(target, "logs", "hook-health.json"),
      JSON.stringify({ ...fixture.health, ...fields }));
  };
  await writeHealth(directory, { last_skip: "choice_kept_full_output", last_skip_ms: 1 });
  await fs.writeFile(path.join(directory, "stats.json"), JSON.stringify(fixture.stats));
  const config = { schema_version: 4, enabled: true, mode: "replace", relevance_policy: { relevant_max: 5 } };
  await fs.writeFile(path.join(directory, "config.json"), JSON.stringify(config));
  await writeHealth(advisory, { api_requests: 3, responses_received: 2, responses_validated: 2,
    request_failures: 0, request_cancelled: 1, workflow_requests: { review_patch: 1 } });
  await writeHealth(path.join(root, "assistance"), { workflow_requests: {
    connection_check: 1, rank_context: 2, verify_completion: 1, review_report: 1 } });
  await writeHealth(other, {});
  const activity = await readPanelActivity(directory);
  assert.deepEqual(activity, { calls: 7, totals: { completed: 2, replaced: 1, linesActuallyOmitted: 6,
    callsByUse: { filtering: 5, review_patch: 1, unclassified: 1 }, partialCounters: [] }, message: "Waiting for tool output.",
    hookActivity: { kind: "ready", message: "Waiting for tool output." } });

  const installation = await readPanelActivity(root, {}, true);
  assert.equal(installation.installation, true);
  assert.equal(installation.calls, 5, "unscoped activity excludes all thread ledgers");
  assert.deepEqual(installation.totals.callsByUse, { filtering: 0, rank_context: 2, completion: 2, connection_check: 1 });
  assert.equal(installation.triageFailure, undefined);

  await writeHealth(advisory, { api_requests: 4, responses_received: 2, responses_validated: 2,
    request_failures: 0, request_cancelled: 1 });
  const pending = await readPanelActivity(directory);
  assert.equal(pending.calls, 7, "an unresolved registration can still be cancelled before send");
  assert.deepEqual(pending.totals.partialCounters, ["unclassified", "calls"]);
  await writeHealth(advisory, { api_requests: 4, responses_received: 2, responses_validated: 2,
    request_failures: 1, request_cancelled: 1 });
  const settled = await readPanelActivity(directory);
  assert.equal(settled.calls, 8, "a transport failure counts as a call made");
  assert.deepEqual(settled.totals.partialCounters, []);
  await fs.writeFile(path.join(advisory, "logs", "hook-health.json"), "{broken");
  const unreadable = await readPanelActivity(directory);
  assert.equal(unreadable.calls, 5);
  assert.deepEqual(unreadable.totals.partialCounters, ["unclassified", "calls"]);
  assert.equal(unreadable.totals.linesActuallyOmitted, 6);
});

test("incomplete historical request intents cannot become calls made", async t => {
  const { readPanelActivity } = require("../../vscode-control/panel-state");
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "decision-panel-history-"));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  assert.equal((await readPanelActivity(directory)).calls, 0, "fresh history has exact zero calls");
  await fs.mkdir(path.join(directory, "logs"));
  const healthPath = path.join(directory, "logs", "hook-health.json");
  const health = { version: 1, hook_version: "0.10.5", last_seen_ms: 1, api_requests: 14, skipped: 341 };
  await fs.writeFile(healthPath, JSON.stringify(health));
  assert.equal((await readPanelActivity(directory)).calls, null, "intents alone cannot prove transport");
  await fs.writeFile(path.join(directory, "stats.json"), JSON.stringify({ calls: 11,
    completed: 2, replaced: 1, timed: 11, elapsedMs: 4000 }));
  const activity = await readPanelActivity(directory);
  assert.equal(activity.calls, 2, "committed line evaluations each required at least one call");
  assert.ok(activity.totals.partialCounters.includes("calls"));
  assert.equal(activity.totals.linesActuallyOmitted, null);
  assert.equal(activity.hookActivity.kind, "disabled");
  await fs.writeFile(healthPath, JSON.stringify({ ...health, skip_counts: { choice_kept_full_output: 3 } }));
  assert.equal((await readPanelActivity(directory)).calls, 5, "a classification-only outcome also confirms a call");
});

test("panel keeps each decision visible through its animation and a one second rest", async () => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "decision-panel-test-"));
  const logs = path.join(directory, "logs");
  await fs.mkdir(logs);
  const filename = path.join(logs, "latest-decision.json");
  const messages = [];
  let onReady;
  let onVisibility;
  let onDispose;
  const fake = { Uri: { joinPath: (_root, ...parts) => parts.join("/") } };
  const originalLoad = Module._load;
  Module._load = function (request, parent, isMain) {
    if (request === "vscode") return fake;
    return originalLoad.call(this, request, parent, isMain);
  };
  let LatestDecisionProvider;
  let MIN_DISPLAY_MS;
  try {
    delete require.cache[require.resolve("../../vscode-control/panel")];
    ({ LatestDecisionProvider, MIN_DISPLAY_MS } = require("../../vscode-control/panel"));
  } finally {
    Module._load = originalLoad;
  }
  const oldId = "0".repeat(32);
  const make = (id, status, at) => {
    const rows = [{ line: 1, excerpt: "Build finished", action: "keep",
      reason: "below_omit_cutoff", can_omit: .2, exact_needed: .8, task_relevant: null }];
    return { version: 3, id, receipt_id: "e".repeat(32), at, filter: "output", status,
      batch: { number: 1, count: 1, target_count: 1 }, rows,
      totals: { seen: 1, judged: 1, kept: 1, omitted: 0, protected: 0, unjudged: 0, requests: 1 },
      batch_elapsed_ms: 24 };
  };
  await fs.writeFile(filename, JSON.stringify(make(oldId, "keep", new Date(Date.now() - 10_000).toISOString())));
  let now = Date.now();
  const provider = new LatestDecisionProvider({}, () => directory, () => now);
  assert.equal(MIN_DISPLAY_MS, 2080);
  const view = {
    visible: true,
    webview: {
      cspSource: "vscode-resource:",
      asWebviewUri: (uri) => uri,
      onDidReceiveMessage: (callback) => { onReady = callback; return { dispose() {} }; },
      postMessage: async (message) => { messages.push(message); return true; },
    },
    onDidChangeVisibility: (callback) => { onVisibility = callback; return { dispose() {} }; },
    onDidDispose: (callback) => { onDispose = callback; return { dispose() {} }; },
  };
  try {
    provider.resolveWebviewView(view);
    assert.match(view.webview.html, /Content-Security-Policy/);
    onReady({ type: "ready" });
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, oldId,
      "the current session's latest decision survives a VS Code reload");
    assert.equal(messages.at(-1).activity.calls, 0,
      "activity remains available alongside a saved decision");
    const health = { version: 1, hook_version: "0.11.2", last_seen_ms: Date.now(),
      skipped: 9, last_skip: "small", last_skip_ms: Date.now() };
    health.last_skip_ms = health.last_seen_ms;
    await fs.writeFile(path.join(logs, "hook-health.json"), JSON.stringify(health));
    await provider.refresh();
    assert.equal(messages.at(-1).type, "activity");
    assert.equal(messages.at(-1).activity.calls, null);
    assert.equal(Object.hasOwn(messages.at(-1).activity, "skipped"), false);
    assert.equal(messages.at(-1).activity.message, "Decision is off for this thread.");
    assert.equal(messages.at(-1).activity.totals.linesActuallyOmitted, null,
      "legacy health without omission history keeps that total unknown");
    assert.equal(provider.displayedDecision.id, oldId,
      "counters refresh during the animation rest without changing the displayed result");
    now += MIN_DISPLAY_MS;
    const newAt = new Date(now).toISOString();
    await fs.writeFile(filename, JSON.stringify(make("a".repeat(32), "keep", newAt)));
    await provider.refresh();
    assert.equal(messages.at(-1).decision.status, "keep");
    const count = messages.length;
    await provider.refresh();
    assert.equal(messages.length, count);
    await fs.writeFile(filename, JSON.stringify(make("b".repeat(32), "replace", newAt)));
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, "a".repeat(32));
    await fs.writeFile(filename, JSON.stringify(make("c".repeat(32), "replace", newAt)));
    now += MIN_DISPLAY_MS - 1;
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, "a".repeat(32));
    now += 1;
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, "c".repeat(32));
    assert.equal(messages.at(-1).decision.status, "replace");
    view.visible = false;
    onVisibility();
    await fs.writeFile(filename, JSON.stringify(make("d".repeat(32), "keep", newAt)));
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, "c".repeat(32));
    view.visible = true;
    onVisibility();
    await provider.refresh();
    assert.equal(messages.at(-1).decision.id, "d".repeat(32));
  } finally {
    onDispose?.();
    provider.dispose();
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("panel switches between unscoped activity and the selected thread, including during recovery", async () => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "decision-panel-test-"));
  const messages = [];
  const faults = [];
  const fake = { Uri: { joinPath: (_root, ...parts) => parts.join("/") } };
  const originalLoad = Module._load;
  Module._load = function (request, parent, isMain) {
    if (request === "vscode") return fake;
    return originalLoad.call(this, request, parent, isMain);
  };
  let LatestDecisionProvider;
  try {
    delete require.cache[require.resolve("../../vscode-control/panel")];
    ({ LatestDecisionProvider } = require("../../vscode-control/panel"));
  } finally { Module._load = originalLoad; }
  let active = null;
  const provider = new LatestDecisionProvider({}, () => active, () => Date.now(),
    (fault) => faults.push(fault), null, () => directory);
  provider.view = { visible: true, webview: { postMessage: async (message) => messages.push(message) } };
  try {
    await provider.refresh();
    const emptyScope = messages.at(-1).scope;
    assert.equal(messages.at(-1).decision, null);
    assert.equal(messages.at(-1).activity.installation, true);
    assert.equal(messages.at(-1).activity.calls, 0);
    assert.equal(faults.at(-1), null);
    active = directory;
    await fs.mkdir(path.join(directory, "logs"));
    await fs.writeFile(path.join(directory, "logs", "latest-decision.json"), "{broken");
    await provider.refresh();
    const activeScope = messages.at(-1).scope;
    assert.notEqual(activeScope, emptyScope);
    assert.deepEqual(messages.at(-1), { type: "decision", decision: null, scope: activeScope,
      activity: { unavailable: true, calls: null,
        message: "Saved activity could not be read for this thread." } });
    assert.equal(faults.at(-1), "Latest Decision decision could not be read");
    await fs.rm(path.join(directory, "logs", "latest-decision.json"));
    await fs.writeFile(path.join(directory, "stats.json"), JSON.stringify({
      calls: 3, completed: 1, replaced: 0, timed: 3, elapsedMs: 90 }));
    await provider.refresh();
    assert.equal(faults.at(-1), null);
    assert.equal(messages.at(-1).activity.unavailable, undefined);
    assert.equal(messages.at(-1).activity.calls, 1, "a repaired legacy file restores its confirmed minimum");
    assert.ok(messages.at(-1).activity.totals.partialCounters.includes("calls"));
  } finally {
    provider.dispose();
    await fs.rm(directory, { recursive: true, force: true });
  }
});
