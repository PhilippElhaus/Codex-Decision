"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { activateAssistance } = require("../../vscode-control/assistance");
const { loadWithVscode, until } = require("../support/vscode-loader.cjs");

function fixture() {
  const commands = new Map(), items = new Map(), results = [], messages = [], documents = [];
  items.add = item => items.set(item.id, item);
  const controller = { items, dispose() {}, createTestItem: (id, label) => ({ id, label }),
    createTestRun: (_request, name, persist) => ({ started() {}, failed(item, message) { results.push({ item, message, name, persist }); }, end() {} }) };
  const vscode = {
    tests: { createTestController: () => controller },
    TestRunRequest: class { constructor(items) { this.include = items; } }, TestMessage: class { constructor(message) { this.message = message; } },
    commands: { registerCommand(name, handler) { commands.set(name, handler); return { dispose() {} }; } },
    window: { showTextDocument: async () => {}, showWarningMessage: async message => messages.push(message),
      showInformationMessage: async message => messages.push(message), showQuickPick: async items => items[1] },
    workspace: { openTextDocument: async document => { documents.push(document); return document; } },
  };
  return { vscode, context: { subscriptions: [], extensionUri: { fsPath: "/extension" } }, commands, items, results, messages, documents };
}

test("failure review publishes supplied failures and keeps uncertain model advice separate", async () => {
  const f = fixture(), calls = [];
  activateAssistance(f.vscode, f.context, { dataDirectory: () => "/data", sessionId: () => "selected-thread",
    resolveRuntime: async () => ({}), send: async (_runtime, payload) => {
      calls.push(payload); return { workflow: "triage_failure", advisory: true,
        cause: { choice: "application", confidence: 0.3 }, priority: { score: 1.5 } };
    } });
  const original = "assertion failed: left 1, right 2";
  const result = await f.commands.get("codexDecision.triageFailure")({ name: "native case", output: original });
  assert.equal(result.advisory, true);
  assert.equal(calls[0].session_id, "selected-thread");
  assert.equal(f.results[0].message.message, original);
  assert.equal(f.results[0].persist, false);
  assert.match(f.results[0].item.description, /uncertain/);
  assert.equal(f.documents.length, 1);
  for (const item of f.context.subscriptions) item.dispose();
});

test("one-click triage sends the selected private failure once and reveals its original with Choice and Score", async t => {
  const f = fixture();
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "decision-triage-panel-"));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const logs = path.join(directory, "logs");
  await fs.mkdir(logs, { mode: 0o700 });
  const filename = path.join(logs, "failed-test.json");
  const config = enabled => fs.writeFile(path.join(directory, "config.json"), JSON.stringify(
    { schema_version: 4, enabled, mode: "replace", relevance_policy: { relevant_max: 5 } }));
  await config(true);
  const capture = { version: 1, id: "c".repeat(64), name: "cargo test", excerpt: true,
    output: "assertion failed: left 1, right 2\n" };
  const write = value => fs.writeFile(filename, JSON.stringify(value), { mode: 0o600 });
  await write(capture);
  const calls = [], reveals = [], messages = [];
  let active = directory, action, send, fail;
  f.vscode.Uri = { joinPath: (_root, ...parts) => parts.join("/") };
  f.vscode.commands.executeCommand = async (command, item) => reveals.push({ command, item });
  const assistance = activateAssistance(f.vscode, f.context, {
    dataDirectory: () => directory, sessionId: () => "active", sessionDirectory: () => active,
    resolveRuntime: async () => ({}), send: async (_target, payload) => {
      calls.push(payload);
      return new Promise((resolve, reject) => { send = resolve; fail = reject; });
    } });
  const { LatestDecisionProvider } = loadWithVscode(require.resolve("../../vscode-control/panel"), f.vscode);
  const panel = new LatestDecisionProvider({}, () => active, Date.now, () => {}, assistance.triageCapturedFailure);
  t.after(() => { panel.dispose(); for (const item of f.context.subscriptions) item.dispose(); });
  const view = { visible: true,
    onDidChangeVisibility: () => ({ dispose() {} }), onDidDispose() {},
    webview: { cspSource: "vscode-resource:", asWebviewUri: uri => uri,
      onDidReceiveMessage(handler) { action = handler; return { dispose() {} }; },
      async postMessage(message) { messages.push(message); return true; } } };
  panel.resolveWebviewView(view);
  panel.stop();
  action({ type: "ready" });
  const waitOffer = async predicate => until(async () => {
    await panel.refresh();
    return predicate(messages.at(-1)?.activity?.triageFailure);
  }, 10_000);
  await waitOffer(offer => offer?.id === capture.id);
  const offer = messages.at(-1), click = { type: "triageFailure", scope: offer.scope, id: capture.id };
  assert.deepEqual(offer.activity.triageFailure, { id: capture.id, name: capture.name, excerpt: true });
  assert.equal(JSON.stringify(offer).includes(capture.output.trim()), false);
  assert.deepEqual(calls, [], "offers make no provider request");
  await action({ ...click, scope: click.scope + 1 });
  await action({ ...click, id: "0".repeat(64) });
  await config(false);
  await action(click);
  await panel.refresh();
  assert.equal(messages.at(-1).activity.triageFailure, undefined);
  assert.equal(calls.length, 0);

  await config(true);
  await waitOffer(offer => offer?.id === capture.id);
  await write({ ...capture, id: "a".repeat(64) });
  await action(click);
  assert.equal(calls.length, 0, "a stale offer cannot send newer evidence");
  await write(capture);
  await waitOffer(offer => offer?.id === capture.id && !offer.state);
  const review = action({ ...click, output: "forged evidence", name: "forged command" });
  await until(() => calls.length === 1, 10_000);
  await action(click);
  await panel.refresh();
  assert.equal(messages.at(-1).activity.triageFailure.state, "running");
  assert.deepEqual(calls, [{ workflow: "triage_failure", session_id: "active",
    failure: { name: capture.name, output: capture.output } }]);
  const result = { cause: { choice: "test", confidence: .9 }, priority: { score: 1.5 }, advisory: true };
  send(result);
  await review;
  await panel.refresh();
  await action(click);
  assert.equal(calls.length, 1);
  assert.equal(messages.at(-1).activity.triageFailure.state, "done");
  assert.equal(f.results[0].name, "Imported failure excerpt");
  assert.equal(f.results[0].message.message, capture.output);
  assert.match(f.results[0].item.description, /test.*1\.50\/2/);
  assert.deepEqual(reveals, [{ command: "vscode.revealTestInExplorer", item: f.results[0].item }]);

  const secondId = "e".repeat(64);
  await write({ ...capture, id: secondId });
  await waitOffer(offer => offer?.id === secondId);
  const retryClick = { ...click, id: secondId };
  const failed = action(retryClick);
  await until(() => calls.length === 2, 10_000);
  fail(new Error("synthetic transport fault"));
  await failed;
  await panel.refresh();
  assert.equal(messages.at(-1).activity.triageFailure.state, "error");
  assert.equal(calls.length, 2, "a provider error waits for an explicit retry");
  const late = action(retryClick);
  await until(() => calls.length === 3, 10_000);
  active = null;
  send(result);
  await late;
  assert.equal(reveals.length, 1, "late results never open in a different thread");
});

test("all assistance commands use the native service and never activate registration during startup", async () => {
  const f = fixture(), calls = [];
  let registrations = 0;
  activateAssistance(f.vscode, f.context, { dataDirectory: () => "/data", resolveRuntime: async () => ({}),
    register: async () => { registrations++; }, send: async (_runtime, payload, options) => {
      calls.push({ payload, options }); return { advisory: true, candidates: payload.candidates };
    } });
  assert.equal(registrations, 0);
  const candidates = [{ id: "source", text: "Exact Unicode λ source" }];
  const result = await f.commands.get("codexDecision.rankContext")({ query: "task", candidates });
  assert.deepEqual(result.candidates, candidates);
  await f.commands.get("codexDecision.configureCompletionReview")();
  assert.equal(calls[1].options.flag, "--assistance-settings");
  assert.equal(calls[1].payload.completion_verification, "observe");
  await f.commands.get("codexDecision.registerMcp")();
  assert.equal(registrations, 1);
  for (const item of f.context.subscriptions) item.dispose();
  assert.equal(await f.commands.get("codexDecision.rankContext")({ query: "task", candidates }), undefined);
});

test("lifecycle configuration reads current flags, saves one option and leaves cancelled choices alone", async () => {
  const f = fixture(), requests = [], choices = [];
  activateAssistance(f.vscode, f.context, { dataDirectory: () => "/data", resolveRuntime: async () => ({}),
    send: async (_runtime, payload, options) => {
      assert.equal(options.flag, "--assistance-settings");
      requests.push(payload);
      return { version: 1, completion_verification: "observe", compact_handoff: true };
    } });
  f.vscode.window.showQuickPick = async items => {
    choices.push(items);
    return items.find(item => item.key === "compact_handoff" || item.enabled === false);
  };
  await f.commands.get("codexDecision.configureLifecycle")();
  assert.equal(choices[0].length, 5);
  assert.equal(choices[0].find(item => item.key === "compact_handoff").description, "On");
  assert.deepEqual(requests, [{}, { version: 1, compact_handoff: false }]);
  f.vscode.window.showQuickPick = async items => items.find(item => item.key === "interrupt_recovery");
  await f.commands.get("codexDecision.configureLifecycle")();
  assert.deepEqual(requests.slice(2), [{}]);
});
