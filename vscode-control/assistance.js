"use strict";

const crypto = require("node:crypto");
const path = require("node:path");
const client = require("./assistance-client");
const { parseUniqueJson } = require("./private-records");
const { readDeliveryReport } = require("./delivery-report");
const { readConfig } = require("./core");
const { readCapturedTestFailure } = require("./panel-state");

function activateAssistance(vscode, context, { dataDirectory, sessionDirectory, sessionId,
  ready = null, resolveRuntime = client.runtime, send = client.request, register = client.registerMcp } = {}) {
  const controller = vscode.tests?.createTestController("codex-decision-failure-reviews", "Decision failure reviews");
  const ids = [];
  let disposed = false;
  const cancellations = new Set();
  if (controller) context.subscriptions.push(controller);
  context.subscriptions.push({ dispose() { disposed = true; for (const abort of cancellations) abort.abort(); } });
  const runtime = async () => {
    const installation = ready ? await ready() : null;
    return resolveRuntime(context.extensionUri.fsPath, dataDirectory(), { installation });
  };
  const show = async result => {
    if (disposed) return;
    const document = await vscode.workspace.openTextDocument({ language: "json", content: JSON.stringify(result, null, 2) });
    if (!disposed) await vscode.window.showTextDocument(document, { preview: true });
    return result;
  };
  const invoke = async (payload, selectedSession = sessionId?.(), target = runtime()) => {
    const abort = new AbortController(); cancellations.add(abort);
    try { return await send(await target, { ...payload, ...(selectedSession ? { session_id: selectedSession } : {}) }, { signal: abort.signal }); }
    finally { cancellations.delete(abort); }
  };
  const selected = () => {
    const editor = vscode.window.activeTextEditor;
    const text = editor && !editor.selection.isEmpty ? editor.document.getText(editor.selection) : "";
    if (!text.trim()) throw new Error("Select the evidence in an editor, or pass structured evidence to the Decision command");
    return text;
  };
  const command = (name, handler) => context.subscriptions.push(vscode.commands.registerCommand(`codexDecision.${name}`, async args => {
    try {
      if (disposed) return;
      return await handler(args);
    } catch (error) {
      if (!disposed) await vscode.window.showWarningMessage(error.message);
    }
  }));

  command("rankContext", async args => {
    let payload = args;
    if (!payload) {
      const text = selected();
      const query = await vscode.window.showInputBox({ title: "Decision context ranking", prompt: "Task or question to rank this evidence against" });
      if (!query?.trim()) return;
      payload = { query, candidates: [{ id: "selection", text }] };
    }
    return show(await invoke({ ...payload, workflow: "rank_context" }));
  });

  function publishFailure(failure, result, excerpt = false) {
    if (!controller || disposed) return null;
    const id = crypto.randomUUID(), label = failure.name.replace(/[\r\n\x00-\x1f]/g, " ").slice(0, 160);
    const item = controller.createTestItem(id, label);
    const confidence = result.cause.confidence;
    item.description = `Advisory: ${confidence >= 0.5 ? result.cause.choice : "uncertain"}; priority ${result.priority.score.toFixed(2)}/2`;
    controller.items.add(item); ids.push(id);
    while (ids.length > 64) controller.items.delete(ids.shift());
    // Publish the supplied failure, never a model-generated pass/fail result.
    const run = controller.createTestRun(new vscode.TestRunRequest([item]),
      excerpt ? "Imported failure excerpt" : "Imported failure evidence", false);
    run.started(item);
    run.failed(item, new vscode.TestMessage(failure.output)); run.end();
    return item;
  }
  command("triageFailure", async args => {
    const failure = args?.failure || args || { name: path.basename(vscode.window.activeTextEditor?.document.fileName || "Selected failure"), output: selected() };
    if (typeof failure.name !== "string" || typeof failure.output !== "string") throw new Error("Provide a failure name and its original output");
    const result = await invoke({ workflow: "triage_failure", failure });
    publishFailure(failure, result);
    return show(result);
  });

  async function triageCapturedFailure(directory, id, panelCurrent) {
    const selectedSession = sessionId?.();
    const current = () => !disposed && selectedSession && sessionId() === selectedSession &&
      sessionDirectory?.() === directory && panelCurrent();
    const readCurrent = async () => {
      if (!current() || !(await readConfig(directory)).enabled) return null;
      const capture = await readCapturedTestFailure(directory);
      return current() && capture?.id === id ? capture : null;
    };
    if (!current()) return false;
    const target = await runtime();
    const capture = await readCurrent();
    if (!capture) return false;
    const failure = { name: capture.name, output: capture.output };
    const result = await invoke({ workflow: "triage_failure", failure }, selectedSession, target);
    if (!(await readCurrent())) return false;
    const item = publishFailure(failure, result, capture.excerpt);
    if (item) {
      try { await vscode.commands.executeCommand("vscode.revealTestInExplorer", item); return true; }
      catch { /* The review is available even when Test Explorer cannot open. */ }
    }
    if (current()) await show({ ...result, failure, excerpt: capture.excerpt });
    return true;
  }

  command("verifyCompletion", async args => {
    const payload = args || parseUniqueJson(selected());
    return show(await invoke({ ...payload, workflow: "verify_completion" }));
  });
  command("showUsageMeasurements", async () => {
    const directory = sessionDirectory?.();
    if (!directory) throw new Error("Select a Codex chat before opening its usage measurements");
    return show(await readDeliveryReport(directory));
  });
  command("configureCompletionReview", async () => {
    const modes = [
      { label: "Off", description: "Do not retain or send completion evidence", mode: "off" },
      { label: "Observe", description: "Review bounded current-turn evidence; report unsupported claims", mode: "observe" },
      { label: "Enforce", description: "Continue once when evidence contradicts a completion claim", mode: "enforce" },
    ];
    const selected = await vscode.window.showQuickPick(modes, { title: "Decision completion verification" });
    if (!selected) return;
    await send(await runtime(), { version: 1, completion_verification: selected.mode }, { flag: "--assistance-settings" });
    await vscode.window.showInformationMessage(`Decision completion verification: ${selected.label}. Applies to enabled Decision sessions.`);
  });
  command("configureLifecycle", async () => {
    const target = await runtime();
    const options = { flag: "--assistance-settings" };
    const settings = await send(target, {}, options);
    const features = [
      ["requirements_review", "Review requested outcomes", "Compare the user’s requested outcomes with observed evidence at Stop. Requires Observe or Enforce completion verification."],
      ["patch_review", "Review proposed patches", "Check eligible patch hunks against explicit requirements from the current prompt."],
      ["worker_briefing", "Brief a starting worker", "Rank recent evidence for the worker’s role and give it the most relevant references."],
      ["compact_handoff", "Restore evidence after compaction", "Rank retained evidence and return references when Codex compacts a thread."],
      ["interrupt_recovery", "Review interrupted operations", "Record pending operations locally and suggest a read-only check on explicit resume."],
    ].map(([key, label, detail]) => ({ key, label, detail, description: settings[key] === true ? "On" : "Off" }));
    const feature = await vscode.window.showQuickPick(features, { title: "Decision lifecycle hooks" });
    if (!feature) return;
    const choice = await vscode.window.showQuickPick([
      { label: "On", enabled: true, description: "Use the selected Decision provider for this workflow in enabled chats" },
      { label: "Off", enabled: false, description: "Disable this workflow" },
    ], { title: feature.label });
    if (!choice) return;
    await send(target, { version: 1, [feature.key]: choice.enabled }, options);
    await vscode.window.showInformationMessage(`${feature.label} is ${choice.label.toLowerCase()}.`);
  });
  command("registerMcp", async () => {
    await register(await runtime());
    await vscode.window.showInformationMessage("Decision MCP registered in Codex configuration. Start a new Codex chat to load rank_context, triage_failure, and verify_completion.");
  });
  return { controller, triageCapturedFailure };
}

module.exports = { activateAssistance };
