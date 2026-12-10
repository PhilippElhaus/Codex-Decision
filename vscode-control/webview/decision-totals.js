"use strict";

(() => {
  const metrics = [
    ["completed", "Outputs evaluated", "Tool outputs for which Decision finished reviewing individual lines."],
    ["replaced", "Outputs shortened", "Shorter tool outputs prepared by Decision for this thread."],
    ["linesActuallyOmitted", "Lines removed", "Original lines left out of those shortened outputs."],
  ];

  function count(value, partial = false) {
    if (!Number.isSafeInteger(value) || value < 0) return "—";
    return (partial ? "≥" : "") + value.toLocaleString("en-US");
  }

  function render(totals = {}) {
    const section = document.createElement("section");
    section.className = "totals-layout";
    section.setAttribute("aria-label", "Totals for this thread");
    const list = document.createElement("dl");
    list.className = "totals-metrics";
    for (const [name, label, meaning] of metrics) {
      const metric = document.createElement("div");
      metric.className = "totals-metric";
      metric.dataset.metric = name;
      const caption = document.createElement("dt");
      caption.textContent = label;
      const value = document.createElement("dd");
      value.textContent = count(totals[name], totals.partialCounters?.includes(name));
      metric.title = meaning;
      if (value.textContent === "—") metric.title += " The count is unknown.";
      else if (totals.partialCounters?.includes(name)) metric.title += " The saved history gives a lower bound.";
      metric.append(caption, value);
      list.appendChild(metric);
    }
    section.appendChild(list);
    return section;
  }

  window.DecisionTotals = { count, render };
})();
