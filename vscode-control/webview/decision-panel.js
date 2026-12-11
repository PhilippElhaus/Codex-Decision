"use strict";

(() => {
  const vscode = acquireVsCodeApi();
  const app = document.getElementById("app");
  const BAR_FILL_MS = 900;
  const PERCENT_FADE_MS = 180;
  let currentId = null;
  let animation = 0;
  let cachedLayout = null;
  let cachedHeader = null;
  const cachedRows = [];
  let visibleRows = 0;
  let currentActivity = null;
  let latestDecision = null;
  let pausedDecision = null;
  let currentScope;
  let pendingTriageId = null;
  let panelMode = vscode.getState?.()?.panelMode === "totals" ? "totals" : "latest";

  function element(tag, className, label) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (label !== undefined) node.textContent = label;
    return node;
  }

  function append(parent, ...children) {
    for (const child of children) parent.appendChild(child);
    return parent;
  }

  function emptyMessage(message) {
    return append(element("section", "empty"), element("p", "empty-status", message));
  }

  function activityMessage() {
    const health = currentActivity?.hookActivity;
    if (health?.kind === "skip" || health?.kind === "ready") return "";
    return health?.message || currentActivity?.message || "";
  }

  function showEmpty() {
    currentId = null;
    cachedLayout = null;
    cachedHeader = null;
    cachedRows.length = 0;
    visibleRows = 0;
    cancelAnimationFrame(animation);
    const message = !currentActivity || currentActivity.installation ? "Select a Codex thread to see its activity." :
      activityMessage() || "No evaluated output yet.";
    app.replaceChildren(makeHeader("Decision").header);
    if (!currentActivity?.triageFailure || currentActivity.hookActivity?.kind === "error") {
      const empty = emptyMessage(message);
      empty.title = currentActivity?.hookActivity?.detail || "";
      app.appendChild(empty);
    }
  }

  function makeHeader(label) {
    const title = element("strong", "batch-title", label);
    const counts = element("span", "activity-counts");
    const status = element("span", "batch-status");
    const resume = element("button", "resume-live", "Resume live");
    resume.type = "button";
    resume.hidden = true;
    const meta = append(element("div", "batch-meta"), counts);
    const tabs = element("nav", "panel-tabs");
    tabs.setAttribute("aria-label", "Decision view");
    for (const [mode, name] of [["latest", "Latest"], ["totals", "Totals"]]) {
      const button = element("button", "panel-tab", name);
      button.type = "button";
      button.dataset.panelMode = mode;
      button.setAttribute("aria-pressed", String(panelMode === mode));
      tabs.appendChild(button);
    }
    const caption = append(element("div", "batch-caption"), title, status, resume);
    const heading = append(element("div", "batch-heading"), tabs, caption);
    const activity = element("div", "activity-status");
    activity.hidden = true;
    activity.setAttribute("aria-label", "Latest hook activity");
    return { header: append(element("header", "batch-header"), heading, meta, activity), title, status, counts };
  }

  function updateFailureAction() {
    const header = app.querySelector(".batch-header");
    const failure = currentActivity?.triageFailure;
    let row = header.querySelector(".failed-test");
    if (panelMode !== "latest" || !failure) {
      row?.remove();
      return;
    }
    if (!row) {
      const button = element("button", "triage-failure");
      button.type = "button";
      row = append(element("div", "failed-test"), element("span", "failure-label"),
        element("code", "failure-name"), button);
      header.appendChild(row);
    }
    row.querySelector(".failure-label").textContent = failure.excerpt ? "Failed test (excerpt)" : "Failed test";
    row.querySelector(".failure-name").textContent = failure.name;
    const button = row.querySelector(".triage-failure");
    const state = pendingTriageId === failure.id ? "running" : failure.state;
    button.textContent = { running: "Reviewing…", done: "Reviewed", error: "Retry triage" }[state] || "Triage failure";
    button.disabled = state === "running" || state === "done";
    button.title = state === "done" ? "Review available in Test Explorer" :
      "Send this failure to your Decision provider for a likely cause and review priority";
  }

  function updateActivity() {
    const counts = app.querySelector(".activity-counts");
    const calls = currentActivity?.calls;
    const partial = currentActivity?.totals?.partialCounters?.includes("calls");
    const value = window.DecisionTotals.count(calls, partial);
    counts.textContent = `${value} API call${calls === 1 ? "" : "s"}`;
    counts.hidden = Boolean(currentActivity?.installation && panelMode === "latest");
    counts.title = (currentActivity?.installation ? "Decision provider calls outside threads in this installation." :
      "Decision provider calls for this thread.") + " ≥ means at least this many calls. A dash means the count is unknown.";
    const status = app.querySelector(".activity-status");
    const message = latestDecision && panelMode === "latest" ? activityMessage() : "";
    status.hidden = !message;
    status.textContent = message;
    status.title = message ? currentActivity?.hookActivity?.detail || "" : "";
    app.querySelector(".resume-live").hidden = !pausedDecision || panelMode !== "latest";
    updateFailureAction();
  }

  function batchTitle(decision) {
    const totals = decision.totals;
    if (decision.status === "processing") return `${totals.judged} / ${totals.seen} judged`;
    if (decision.status === "candidate") return `${totals.omitted} / ${totals.seen} proposed removals`;
    return `${decision.status === "replace" ? totals.omitted : 0} / ${totals.seen} removed`;
  }

  function batchStatus(decision) {
    return decision.status === "candidate" ? "Preview" :
      decision.status === "replace" ? "Filtered" : decision.status === "processing" ? "Evaluating" : "Full output kept";
  }

  function batchStatusDetail(decision) {
    return decision.status === "candidate" ? "Preview only. Full output kept." :
      decision.status === "replace" ? "The hook shortened the output. Delivery to Codex is not verified." : "";
  }

  function showSelectedView() {
    const focusedTab = document.activeElement?.dataset.panelMode;
    const focusTriage = document.activeElement?.matches(".triage-failure");
    if (panelMode === "totals") {
      currentId = null;
      cancelAnimationFrame(animation);
      const { header } = makeHeader(currentActivity?.installation ? "Installation · outside threads" :
        currentActivity ? "This thread" : "Decision");
      let body;
      if (!currentActivity) body = emptyMessage("Select a Codex thread to see its activity.");
      else if (currentActivity.unavailable) body = emptyMessage(currentActivity.message);
      else body = window.DecisionTotals.render(currentActivity.totals, currentActivity.installation);
      app.replaceChildren(header, body);
    } else if (pausedDecision || latestDecision) {
      renderBatchDecision(pausedDecision || latestDecision);
    } else {
      showEmpty();
    }
    for (const button of app.querySelectorAll(".panel-tab")) {
      button.setAttribute("aria-pressed", String(button.dataset.panelMode === panelMode));
      if (focusedTab === button.dataset.panelMode && document.activeElement !== button) {
        button.focus({ preventScroll: true });
      }
    }
    updateActivity();
    if (focusTriage) app.querySelector(".triage-failure:enabled")?.focus({ preventScroll: true });
  }

  app.addEventListener("click", event => {
    if (event.target.closest(".triage-failure:enabled")) {
      const failure = currentActivity?.triageFailure;
      if (!failure || panelMode !== "latest") return;
      pendingTriageId = failure.id;
      updateFailureAction();
      vscode.postMessage({ type: "triageFailure", scope: currentScope, id: failure.id });
      return;
    }
    if (event.target.closest(".resume-live")) {
      pausedDecision = null;
      showSelectedView();
      return;
    }
    const button = event.target.closest("button[data-panel-mode]");
    if (!button || button.dataset.panelMode === panelMode) return;
    panelMode = button.dataset.panelMode;
    pausedDecision = null;
    vscode.setState?.({ panelMode });
    showSelectedView();
  });

  function pauseAtRow(target) {
    if (!pausedDecision && latestDecision && target?.closest(".batch-row")) {
      pausedDecision = latestDecision;
      updateActivity();
    }
  }

  for (const type of ["pointerdown", "focusin", "wheel"]) {
    app.addEventListener(type, event => pauseAtRow(event.target), { passive: true });
  }
  document.addEventListener("selectionchange", () => {
    const selection = document.getSelection();
    if (!selection || selection.isCollapsed) return;
    const target = selection.anchorNode;
    pauseAtRow(target?.nodeType === Node.ELEMENT_NODE ? target : target?.parentElement);
  });

  function renderBatchDecision(decision) {
    if (decision.id === currentId) {
      const title = app.querySelector(".batch-title");
      if (title && title.textContent !== batchTitle(decision)) title.textContent = batchTitle(decision);
      const status = app.querySelector(".batch-status");
      if (status && status.textContent !== batchStatus(decision)) status.textContent = batchStatus(decision);
      if (status) status.title = batchStatusDetail(decision);
      if (status?.title) status.tabIndex = 0;
      else status?.removeAttribute("tabindex");
      return;
    }
    currentId = decision.id;
    cancelAnimationFrame(animation);
    if (!cachedLayout) {
      const { title, status, header } = makeHeader();
      const list = element("div", "batch-list");
      cachedLayout = append(element("div", "batch-layout"), header, list);
      cachedHeader = { title, status, list };
    }
    const layout = cachedLayout;
    const { title, status, list } = cachedHeader;
    if (title.textContent !== batchTitle(decision)) title.textContent = batchTitle(decision);
    if (status.textContent !== batchStatus(decision)) status.textContent = batchStatus(decision);
    status.title = batchStatusDetail(decision);
    if (status.title) status.tabIndex = 0;
    else status.removeAttribute("tabindex");
    const fills = [];
    const values = [];
    list.setAttribute("role", "list");
    list.setAttribute("aria-label", "Lines in the latest Decision result");
    list.setAttribute("aria-live", "off");
    let index = 0;
    for (const row of decision.rows) {
      const cached = cachedRows[index];
      const score = row.retention_index;
      const unscored = score == null;
      const reason = (row.protected_reason || row.reason).replaceAll("_", " ");
      const protection = row.reason === "budget_unjudged" ? "Awaiting judgment; kept in full" : `Protected: ${reason}`;
      const item = cached?.item || element("div");
      item.className = `batch-row ${row.action}`;
      if (unscored) item.classList.add("unscored");
      item.setAttribute("role", "listitem");
      item.setAttribute("aria-label", `Line ${row.line}: ${row.action}. ${unscored ? `${protection}. No Decision score.` : `${decision.version >= 4 ? "Task relevance" : "Retention index"} ${score.toFixed(2)}.`}`);
      item.title = unscored ? `${row.excerpt}\nLine ${row.line} · ${protection} · no Decision relevance score` : row.can_omit === null ? `${row.excerpt}\nLine ${row.line} · ${reason} · task relevance ${row.task_relevant.toFixed(2)}` : `${row.excerpt}\nLine ${row.line} · ${reason} · retention index ${score.toFixed(2)} (display only) · Decision can omit ${row.can_omit?.toFixed(2) ?? "—"} · exact text ${row.exact_needed?.toFixed(2) ?? "—"}${row.task_relevant === null ? "" : ` · task relevance ${row.task_relevant.toFixed(2)}`}`;
      const track = cached?.track || element("div", "batch-bar-track");
      track.setAttribute("aria-hidden", "true");
      const fill = cached?.fill || element("span", "batch-bar-fill", "█".repeat(10));
      fill.style.width = "0%";
      if (!unscored) fills.push({ node: fill, score });
      if (!cached) append(track, element("span", "batch-bar-empty", "·".repeat(10)), fill);
      const value = cached?.value || element("span", "batch-value");
      if (value.textContent !== (unscored ? "—" : `${Math.round(score * 100)}%`)) value.textContent = unscored ? "—" : `${Math.round(score * 100)}%`;
      value.style.opacity = unscored ? "1" : "0";
      value.title = unscored ? `${protection}. No Decision relevance score.` : `${decision.version >= 4 ? "Task relevance" : "Retention index (display only)"}: ${score.toPrecision(4)}. ${decision.version < 4 ? reason : row.action === "omit" ? "At or below the omission cutoff." : row.reason === "task_relevant" ? "Above the omission cutoff." : reason}`;
      if (!unscored) values.push(value);
      const action = cached?.action || element("span", "batch-action");
      if (action.textContent !== row.action) action.textContent = row.action;
      action.title = unscored ? protection : reason;
      const number = cached?.number || element("span", "batch-line-number");
      const excerpt = cached?.excerpt || element("span", "batch-excerpt");
      if (number.textContent !== String(row.line)) number.textContent = String(row.line);
      if (excerpt.textContent !== (row.excerpt || "(empty line)")) excerpt.textContent = row.excerpt || "(empty line)";
      if (!cached) append(item, number, excerpt, action, track, value);
      if (item.parentNode !== list) list.appendChild(item);
      if (!cached) cachedRows[index] = { item, number, excerpt, action, track, fill, value };
      index += 1;
    }
    for (let i = index; i < visibleRows; i++) cachedRows[i].item.remove();
    visibleRows = index;
    if (layout.parentNode !== app) app.replaceChildren(layout);
    // Start the clock on the first frame, after the zero-width state can paint.
    // Do not turn this explicit user-requested animation off for reduced motion.
    let started = null;
    let filled = false;
    function frame(now) {
      if (started === null) started = now;
      const elapsed = Math.max(0, now - started);
      const linear = Math.min(1, elapsed / BAR_FILL_MS);
      const progress = 1 - (1 - linear) ** 3;
      if (!filled) {
        for (const fill of fills) fill.node.style.width = `${(fill.score * progress * 100).toFixed(2)}%`;
        filled = linear === 1;
      }
      if (elapsed >= BAR_FILL_MS) {
        const opacity = Math.min(1, (elapsed - BAR_FILL_MS) / PERCENT_FADE_MS);
        for (const value of values) value.style.opacity = String(opacity);
      }
      if (elapsed < BAR_FILL_MS + PERCENT_FADE_MS) animation = requestAnimationFrame(frame);
    }
    animation = requestAnimationFrame(frame);
  }

  window.addEventListener("message", ({ data }) => {
    if (data?.type !== "activity" && data?.type !== "decision") return;
    if (data.scope !== currentScope) {
      currentScope = data.scope;
      currentId = null;
      pausedDecision = null;
      latestDecision = null;
      currentActivity = null;
      pendingTriageId = null;
    }
    if (data.type === "decision") latestDecision = data.decision || null;
    if (data.type === "activity" || "activity" in data || !latestDecision) currentActivity = data.activity ?? null;
    const failure = currentActivity?.triageFailure;
    if (failure?.id !== pendingTriageId || failure?.state) pendingTriageId = null;
    if (!latestDecision || currentActivity?.unavailable) pausedDecision = null;
    showSelectedView();
  });
  showSelectedView();
  vscode.postMessage({ type: "ready" });
})();
