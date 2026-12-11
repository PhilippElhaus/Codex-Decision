"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const { validateSessionPath, validateDirectoryPath, readConfig, readSessionActivity, describeHookActivity } = require("./core");
const {readFileRecord,parseUniqueJson} = require("./private-records");
const {readPublishedRecord} = require("./publication-journal");

const FILTERS = new Set(["output", "test_build", "search_listing"]);
const MAX_SNAPSHOT_BYTES = 8 * 1024 * 1024;
function probability(value) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0 || value > 1) {
    throw new Error("Invalid Decision panel probability");
  }
  return value;
}

// A visual retention index, not a Decision probability. The action separates kept
// and omitted lines; the original Noul values determine position within each band.
function retentionIndex(row) {
  if (row.can_omit == null) return row.task_relevant ?? null;
  const omissionResistance = 1 - row.can_omit;
  if (row.action === "omit") return 0.35 * omissionResistance;
  const keepEvidence = Math.max(omissionResistance, row.exact_needed,
    row.task_relevant ?? 0);
  return 0.65 + 0.35 * keepEvidence;
}

function parsePanelDecision(value) {
  if (!value || ![3, 4, 5, 6].includes(value.version)) throw new Error("Unsupported Decision panel decision");
  const identifier = /^[a-f0-9]{32}$/;
  const integer = (number, limit = 2_000_000) => Number.isSafeInteger(number) && number >= 0 && number <= limit;
  const reasons = new Set(["protected", "budget_unjudged", "below_omit_cutoff", "exact_text",
    "task_relevant", "irrelevant", "confident_omission", "representative", "last_line"]);
  const totals = value.totals;
  const batch = value.batch;
  const completeRows = value.version >= 5;
  const classificationRequests = value.version >= 6 ? totals?.classification_requests : value.version >= 4 ? 1 : 0;
  if (!identifier.test(value.id) || !identifier.test(value.receipt_id) ||
      typeof value.at !== "string" || !Number.isFinite(Date.parse(value.at)) ||
      !FILTERS.has(value.filter) || !new Set(["processing", "keep", "candidate", "replace"]).has(value.status) ||
      !batch || (value.version >= 4 && value.filter !== "output") || !integer(batch.number) || batch.number < 1 ||
      !integer(batch.count) || batch.count < batch.number ||
      !integer(batch.target_count, value.version >= 4 ? 10_000 : 250) || batch.target_count < 1 ||
      !Array.isArray(value.rows) || (!completeRows && value.rows.length !== batch.target_count) ||
      !totals || ["seen", "judged", "kept", "omitted", "protected", "unjudged", "requests"]
        .some((name) => !integer(totals[name])) ||
      (completeRows ? value.rows.length !== totals.seen || !integer(totals.seen, 10_000) : totals.judged < value.rows.length) ||
      totals.judged > totals.seen || batch.target_count > totals.judged ||
      totals.protected > totals.seen || totals.unjudged > totals.seen ||
      totals.omitted > totals.judged || totals.kept + totals.omitted !== totals.seen ||
      !integer(classificationRequests, 1) || totals.requests !== batch.number + classificationRequests || !integer(value.batch_elapsed_ms, 3_600_000)) {
    throw new Error("Invalid Decision batch decision");
  }
  let previousLine = 0;
  const rows = value.rows.map((row, index) => {
    const unscored = completeRows && row?.task_relevant == null;
    if (!row || !integer(row.line) || row.line <= previousLine || row.line > totals.seen ||
        typeof row.excerpt !== "string" || row.excerpt.length > 120 ||
        !["keep", "omit"].includes(row.action) || !reasons.has(row.reason) ||
        (value.version === 3 && (typeof row.can_omit !== "number" || typeof row.exact_needed !== "number")) ||
        (value.version >= 4 && (row.can_omit != null || row.exact_needed != null || (!unscored && typeof row.task_relevant !== "number"))) ||
        (completeRows && row.line !== index + 1) ||
        (unscored && (row.action !== "keep" || !["protected", "budget_unjudged"].includes(row.reason))) ||
        (row.protected_reason != null && (typeof row.protected_reason !== "string" ||
          !/^[a-z0-9_]{1,80}$/.test(row.protected_reason) || row.action !== "keep" ||
          !["protected", "representative", "last_line"].includes(row.reason))) ||
        (row.task_relevant != null && typeof row.task_relevant !== "number")) {
      throw new Error("Invalid Decision batch row");
    }
    previousLine = row.line;
    if (value.version === 3) { probability(row.can_omit); probability(row.exact_needed); }
    if (row.task_relevant != null) probability(row.task_relevant);
    return { line: row.line, excerpt: row.excerpt, action: row.action, reason: row.reason,
      can_omit: row.can_omit ?? null, exact_needed: row.exact_needed ?? null,
      task_relevant: row.task_relevant ?? null, retention_index: retentionIndex(row),
      protected_reason: row.protected_reason ?? null };
  });
  if (completeRows && (rows.filter(row => row.task_relevant !== null).length !== totals.judged ||
      rows.filter(row => row.action === "omit").length !== totals.omitted ||
      rows.filter(row => row.protected_reason !== null).length !== totals.protected ||
      rows.filter(row => row.reason === "budget_unjudged").length !== totals.unjudged)) {
    throw new Error("Decision panel rows do not match totals");
  }
  return { version: value.version, id: value.id, receipt_id: value.receipt_id, at: value.at,
    filter: value.filter, status: value.status, batch: { number: batch.number, count: batch.count,
      target_count: batch.target_count }, rows, totals, batch_elapsed_ms: value.batch_elapsed_ms };
}

async function readLatestPanelDecision(directory, cache = null) {
  const filename = path.join(directory, "logs", "latest-decision.json");
  try {
    await validateSessionPath(directory);
    await validateDirectoryPath(path.dirname(filename));
    const record = await readPublishedRecord(directory,"snapshot",async options => {
      if (!options.strict) {
        try {
          const details = await fs.lstat(filename);
          if (!details.isFile() || details.isSymbolicLink() || details.size > MAX_SNAPSHOT_BYTES) throw new Error("Unsafe Decision panel decision file");
          const fingerprint = `${filename}:${details.dev}:${details.ino}:${details.mtimeMs}:${details.ctimeMs}:${details.size}`;
          if (cache?.fingerprint === fingerprint) return {bytes:null,fingerprint,value:cache.value};
        } catch(error) {if (error.code !== "ENOENT") throw error;}
      }
      return readFileRecord(filename,MAX_SNAPSHOT_BYTES,options);
    });
    if (record === null) {if (cache) cache.fingerprint = null;return null;}
    if (record.bytes === null || cache?.fingerprint === record.fingerprint) return cache.value;
    const value = parseUniqueJson(record.bytes);
    const parsed = parsePanelDecision(value);
    if (cache) { cache.fingerprint = record.fingerprint; cache.value = parsed; }
    return parsed;
  } catch (error) {
    if (error.code === "ENOENT") { if (cache) cache.fingerprint = null; return null; }
    if (error.message === "Unsafe Decision private record") throw new Error("Unsafe Decision panel decision file");
    throw error;
  }
}

function sentCalls(stats) {
  if (!stats) return { count: null, partial: true };
  const { calls, requestCancelled, partialCounters } = stats;
  if (!partialCounters.includes("calls") && Number.isSafeInteger(calls)) {
    if (calls === 0) return { count: 0, partial: false };
    if (Number.isSafeInteger(requestCancelled) && !partialCounters.includes("requestCancelled")) {
      return { count: calls - requestCancelled, partial: false };
    }
  }
  // An unresolved or historical request intent may never have reached transport.
  // Validated calls and failed sends are disjoint. HTTP receipts overlap both.
  const completedOutputs = (stats.completed ?? 0) + (stats.classificationKeptFull ?? 0);
  const count = Math.max(stats.responsesReceived ?? 0, (stats.responsesValidated ?? 0) +
    (stats.requestFailures ?? 0), completedOutputs);
  return { count: count || null, partial: true };
}

// Only the command and ID cross into the webview. Re-open the private original
// when the user asks for triage, even if the cached offer still looks current.
async function readCapturedTestFailure(directory, summaryCache) {
  const logs = path.join(directory, "logs");
  const filename = path.join(logs, "failed-test.json");
  await validateSessionPath(directory);
  await validateSessionPath(logs);
  if (summaryCache?.failureFingerprint) {
    const info = await fs.lstat(filename).catch(error => {
      if (error.code !== "ENOENT") throw error;
      return null;
    });
    if (!info) return null;
    if (info.isFile() && info.nlink === 1 &&
        (process.platform === "win32" || info.uid === process.getuid() && !(info.mode & 0o077)) &&
        summaryCache.failureFingerprint === `${filename}:${info.dev}:${info.ino}:${info.mtimeMs}:${info.ctimeMs}:${info.size}`) {
      return summaryCache.failureOffer;
    }
  }
  const record = await readFileRecord(filename, 150_000, { strict: true });
  if (!record) return null;
  const value = parseUniqueJson(record.bytes);
  if (!value || value.version !== 1 || Object.keys(value).length !== 5 ||
      typeof value.id !== "string" || !/^[a-f0-9]{64}$/.test(value.id) ||
      typeof value.name !== "string" || !value.name.trim() || /\p{Cc}/u.test(value.name) || Buffer.byteLength(value.name) > 512 ||
      typeof value.output !== "string" || !value.output.trim() || value.output.includes("\0") || Buffer.byteLength(value.output) > 24_000 ||
      typeof value.excerpt !== "boolean") throw new Error("Invalid captured Decision test failure");
  const { id, name, output, excerpt } = value;
  if (!summaryCache) return { id, name, output, excerpt };
  summaryCache.failureFingerprint = record.fingerprint;
  summaryCache.failureOffer = { id, name, excerpt };
  return summaryCache.failureOffer;
}

function summarizeCalls(stats, assistance, partialCounters) {
  const filtering = sentCalls(stats);
  const advisory = sentCalls(assistance);
  const workflows = assistance?.hookHealth?.workflow_requests || {};
  const { verify_completion = 0, review_report = 0, ...otherWorkflows } = workflows;
  const callsByUse = { filtering: filtering.count, ...otherWorkflows };
  const completionReviews = verify_completion + review_report;
  if (completionReviews) callsByUse.completion = completionReviews;
  if (filtering.partial) partialCounters.push("filtering");
  // Older ledgers recorded total sends without their purpose. Keep those
  // sends visible without assigning them to a workflow retrospectively.
  const classified = Object.values(workflows).reduce((sum, value) => sum + value, 0);
  const unclassified = (advisory.count ?? 0) - classified;
  if (unclassified > 0 || advisory.partial) {
    callsByUse.unclassified = unclassified || null;
    if (advisory.partial) partialCounters.push("unclassified");
  }
  const known = (filtering.count ?? 0) + (advisory.count ?? 0);
  const partial = filtering.partial || advisory.partial;
  const calls = Number.isSafeInteger(known) && (known > 0 || !partial) ? known : null;
  if (partial && calls !== null) partialCounters.push("calls");
  return { calls, callsByUse };
}

async function readPanelActivity(directory, cache = {}, installation = false) {
  const [stats, assistance, config] = await Promise.all([
    readSessionActivity(directory),
    readSessionActivity(path.join(directory, "assistance")).catch(() => null),
    installation ? null : readConfig(directory),
  ]);
  const partialCounters = stats.partialCounters.filter(key =>
    ["completed", "replaced", "linesActuallyOmitted"].includes(key));
  const { calls, callsByUse } = summarizeCalls(stats, assistance, partialCounters);
  const { completed, replaced, linesActuallyOmitted } = stats;
  const totals = { completed, replaced, linesActuallyOmitted, callsByUse, partialCounters };
  if (installation) return { installation: true, calls, totals };
  let hookActivity = describeHookActivity(config.enabled, stats.hookHealth);
  if (hookActivity.kind === "skip") hookActivity = { kind: "ready", message: "Waiting for tool output." };
  const triageFailure = config.enabled ? await readCapturedTestFailure(directory, cache).catch(() => null) : null;
  return { calls, totals,
    message: hookActivity.message, hookActivity, ...(triageFailure ? { triageFailure } : {}) };
}

module.exports = { parsePanelDecision, readLatestPanelDecision, readPanelActivity, readCapturedTestFailure };
