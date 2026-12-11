"use strict";

const vscode = require("vscode");
const { readLatestPanelDecision, readPanelActivity } = require("./panel-state");

const VIEW_ID = "codexDecisionDecision";
const MIN_SETTLED_MS = 1000;
// Match the line animation in webview/decision-panel.js before accepting a newer snapshot.
const BAR_FILL_MS = 900;
const PERCENT_FADE_MS = 180;
const MIN_DISPLAY_MS = BAR_FILL_MS + PERCENT_FADE_MS + MIN_SETTLED_MS;

class LatestDecisionProvider {
  constructor(extensionUri, dataDirectory, now = () => Date.now(), onFault = () => {}, triageFailure = null,
    installationDirectory = () => null) {
    this.extensionUri = extensionUri;
    this.dataDirectory = dataDirectory;
    this.installationDirectory = installationDirectory;
    this.now = now;
    this.onFault = onFault;
    this.triageFailure = triageFailure;
    this.displayedFailureId = null;
    this.reviews = new Map();
    this.view = null;
    this.timer = null;
    this.pending = null;
    this.cache = {};
    this.lastMessage = "";
    this.lastActivity = "";
    this.displayedDecision = null;
    this.lastDecisionId = null;
    this.nextDecisionAt = 0;
    this.directory = undefined;
    this.unscopedDirectory = null;
    this.generation = 0;
    this.awaitingReady = false;
  }

  resolveWebviewView(view) {
    this.view = view;
    this.generation += 1;
    this.awaitingReady = true;
    this.displayedFailureId = null;
    this.lastMessage = "";
    this.lastActivity = "";
    const webview = view.webview;
    webview.options = { enableScripts: true, localResourceRoots: [vscode.Uri.joinPath(this.extensionUri, "webview")] };
    const style = webview.asWebviewUri(vscode.Uri.joinPath(this.extensionUri, "webview", "decision-panel.css"));
    const script = webview.asWebviewUri(vscode.Uri.joinPath(this.extensionUri, "webview", "decision-panel.js"));
    const totalsScript = webview.asWebviewUri(vscode.Uri.joinPath(this.extensionUri, "webview", "decision-totals.js"));
    const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${webview.cspSource}; script-src ${webview.cspSource};"><link rel="stylesheet" href="${style}"></head><body><main id="app" aria-live="polite"></main><script src="${totalsScript}"></script><script src="${script}"></script></body></html>`;
    const ready = webview.onDidReceiveMessage((message) => {
      if (this.view === view && message?.type === "ready") {
        this.awaitingReady = false;
        this.generation += 1;
        this.lastMessage = "";
        this.lastActivity = "";
        this.lastDecisionId = null;
        this.nextDecisionAt = 0;
        this.displayedFailureId = null;
        void this.refresh();
      }
      if (message?.type === "triageFailure") return this.reviewFailure(view, message);
    });
    const visibility = view.onDidChangeVisibility(() => {
      if (this.view !== view) return;
      if (view.visible) this.start();
      else this.stop();
    });
    view.onDidDispose(() => {
      ready.dispose();
      visibility.dispose();
      if (this.view === view) {
        this.stop();
        this.view = null;
        this.generation += 1;
      }
    });
    // Subscribe before loading the document, and wait for its message listener.
    webview.html = html;
    if (view.visible) this.start();
  }

  start() {
    if (!this.timer) this.timer = setInterval(() => { void this.refresh(); }, 1000);
    void this.refresh();
  }

  stop() {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    this.nextDecisionAt = 0;
  }

  async reviewFailure(view, { id, scope }) {
    const directory = this.directory;
    const current = () => view === this.view && view.visible && !this.awaitingReady &&
      scope === this.generation && id === this.displayedFailureId && directory === this.dataDirectory();
    if (!this.triageFailure || !directory || typeof id !== "string" || !/^[a-f0-9]{64}$/.test(id)) return;
    const key = `${directory}/${id}`;
    try {
      if (!current() || ["running", "done"].includes(this.reviews.get(key))) return;
      if (!this.reviews.has(key) && this.reviews.size >= 64) {
        const oldest = [...this.reviews].find(([, state]) => state !== "running");
        if (!oldest) return;
        this.reviews.delete(oldest[0]);
      }
      this.reviews.set(key, "running");
      void this.refresh();
      if (await this.triageFailure(directory, id, current)) this.reviews.set(key, "done");
      else this.reviews.delete(key);
    } catch {
      this.reviews.set(key, "error");
    }
    if (this.view?.visible) void this.refresh();
  }

  async refresh() {
    if (!this.view?.visible || this.awaitingReady) return;
    let directory;
    let unscopedDirectory = null;
    let directoryFault = false;
    try {
      directory = this.dataDirectory();
      if (!directory) unscopedDirectory = this.installationDirectory();
    }
    catch {
      directoryFault = true;
      directory = null;
    }
    if (directory !== this.directory || unscopedDirectory !== this.unscopedDirectory) {
      this.directory = directory;
      this.unscopedDirectory = unscopedDirectory;
      this.generation += 1;
      this.cache = {};
      this.displayedFailureId = null;
      this.lastMessage = "";
      this.lastActivity = "";
      this.displayedDecision = null;
      this.lastDecisionId = null;
      this.nextDecisionAt = 0;
    }
    if (this.pending) return this.pending;
    const generation = this.generation;
    const view = this.view;
    const current = () => {
      if (generation !== this.generation || view !== this.view) return false;
      try {
        return directory === this.dataDirectory() && (Boolean(directory) || unscopedDirectory === this.installationDirectory());
      }
      catch { return directoryFault; }
    };
    const task = (async () => {
      let message;
      let serialized;
      let activitySerialized;
      try {
        if (directoryFault) throw new Error("Decision data directory is unavailable");
        const refreshDecision = this.now() >= this.nextDecisionAt;
        const [decision, activity] = await Promise.all([
          directory ? refreshDecision ? readLatestPanelDecision(directory, this.cache) : this.displayedDecision : null,
          directory || unscopedDirectory ? readPanelActivity(directory || unscopedDirectory, this.cache, !directory) : null,
        ]);
        if (!current()) return;
        if (activity?.triageFailure) {
          const state = this.reviews.get(`${directory}/${activity.triageFailure.id}`);
          if (state) activity.triageFailure = { ...activity.triageFailure, state };
        }
        this.onFault(null);
        serialized = refreshDecision ? JSON.stringify(decision) : this.lastMessage;
        activitySerialized = JSON.stringify(activity);
        if (serialized === this.lastMessage && activitySerialized === this.lastActivity) return;
        message = serialized !== this.lastMessage ?
          { type: "decision", decision, ...(activity ? { activity } : {}) } : { type: "activity", activity };
      } catch (error) {
        if (!current()) return;
        this.onFault("Latest Decision decision could not be read");
        const activity = directory ? { unavailable: true, calls: null,
          message: "Saved activity could not be read for this thread." } :
          unscopedDirectory || directoryFault ? { installation: true, unavailable: true, calls: null,
            message: "Saved installation activity could not be read." } : null;
        message = { type: "decision", decision: null, ...(activity ? { activity } : {}) };
        serialized = JSON.stringify(null);
        activitySerialized = JSON.stringify(activity);
      }
      if ((serialized !== this.lastMessage || activitySerialized !== this.lastActivity) && view.visible) {
        let delivered;
        try { delivered = await view.webview.postMessage({ ...message, scope: generation }); }
        catch { return; }
        if (delivered === false || !current()) return;
        this.lastMessage = serialized;
        this.lastActivity = activitySerialized;
        this.displayedFailureId = message.activity?.triageFailure?.id ?? null;
        if (message.type === "activity") return;
        this.displayedDecision = message.decision;
        if (message.decision?.id !== undefined && message.decision.id !== this.lastDecisionId) {
          this.lastDecisionId = message.decision.id;
          this.nextDecisionAt = this.now() + MIN_DISPLAY_MS;
        } else if (!message.decision) {
          this.lastDecisionId = null;
          this.nextDecisionAt = 0;
        }
      }
    })();
    this.pending = task;
    try { return await task; } finally {
      this.pending = null;
      if (generation !== this.generation && this.view?.visible) void this.refresh();
    }
  }

  dispose() { this.stop(); this.generation += 1; this.view = null; }
}

module.exports = { LatestDecisionProvider, VIEW_ID, MIN_DISPLAY_MS };
