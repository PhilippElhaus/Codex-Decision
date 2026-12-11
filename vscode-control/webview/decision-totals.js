"use strict";

(() => {
  const metrics = [
    ["completed", "Outputs evaluated", "Tool outputs for which Decision finished reviewing individual lines."],
    ["replaced", "Outputs shortened", "Shorter tool outputs prepared by Decision for this thread."],
    ["linesActuallyOmitted", "Lines removed", "Original lines left out of those shortened outputs."],
  ];
  const uses = [
    ["filtering", "Output filtering", "Classification and line evaluations, including outputs kept in full."],
    ["rank_context", "Context ranking", "Ranking evidence for handoffs, restored context, and commands."],
    ["review_patch", "Patch review", "Checking proposed edits against the thread’s requirements."],
    ["triage_failure", "Failure triage", "Reviewing a test or command failure."],
    ["completion", "Completion review", "Reviewing completion evidence and final reports."],
    ["resume_verification", "Interruption recovery", "Reviewing interrupted operations when work resumes."],
    ["connection_check", "Connection checks", "Testing the configured Decision provider."],
    ["unclassified", "Unclassified assistance", "Recorded assistance calls without a known workflow."],
  ];

  function count(value, partial = false) {
    if (!Number.isSafeInteger(value) || value < 0) return "—";
    return (partial ? "≥" : "") + value.toLocaleString("en-US");
  }

  function metricList(metrics, values, partial, isUsage = false) {
    const list = document.createElement("dl");
    list.className = isUsage ? "totals-uses" : "totals-metrics";
    for (const [name, label, meaning] of metrics) {
      if (isUsage && (values[name] === undefined || values[name] === 0)) continue;
      const metric = document.createElement("div");
      metric.className = isUsage ? "totals-use" : "totals-metric";
      metric.dataset.metric = name;
      const caption = document.createElement("dt");
      caption.textContent = label;
      const value = document.createElement("dd");
      value.textContent = count(values[name], partial?.includes(name));
      metric.title = meaning;
      if (value.textContent === "—") metric.title += " The count is unknown.";
      else if (partial?.includes(name)) metric.title += " The saved history gives a lower bound.";
      metric.append(caption, value);
      list.appendChild(metric);
    }
    return list;
  }

  function render(totals = {}, installation = false) {
    const section = document.createElement("section");
    section.className = "totals-layout";
    section.setAttribute("aria-label", installation ? "Activity outside threads" : "Totals for this thread");
    const byUse = metricList(uses, totals.callsByUse || {}, totals.partialCounters, true);
    if (byUse.childElementCount) {
      const heading = document.createElement("h3");
      heading.textContent = "API calls by use";
      section.append(heading, byUse);
    }
    if (!installation || metrics.some(([key]) => totals[key] > 0)) {
      section.appendChild(metricList(metrics, totals, totals.partialCounters));
    } else if (!byUse.childElementCount) {
      const message = document.createElement("p");
      message.className = "empty-status";
      message.textContent = "No API calls recorded outside threads.";
      section.appendChild(message);
    }
    return section;
  }

  window.DecisionTotals = { count, render };
})();
