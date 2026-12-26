"use strict";

const https = require("node:https");
const fs = require("node:fs/promises");
const { constants, lstatSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { promisify } = require("node:util");
const { createHash } = require("node:crypto");
// The callback API also resolves Windows RAM drives that native realpath rejects.
const realpath = promisify(require("node:fs").realpath);
const { version: CURRENT_VERSION, publisher, name } = require("./package.json");
const { readFileRecord, parseUniqueJson, validateDirectoryPath } = require("./private-records");
const CONTROL_ID = `${publisher}.${name}`;
const REPOSITORY_ID = 1389646078;
const RELEASES = "https://api.github.com/repositories/" + REPOSITORY_ID + "/releases";
const RELEASE_API = RELEASES + "/latest";
const MAX_VSIX_BYTES = 50_000_000;
const DAY_MS = 24 * 60 * 60 * 1000;
const RETRY_MS = 60 * 60 * 1000;
const LAST_CHECK = "codexDecision.updates.lastCheck";

function refusal(message) { return Object.assign(new Error(message), { decisionUpdate: true }); }
function cancelled() { return Object.assign(refusal("Decision update was cancelled"), { cancelled: true }); }
function stableVersion(value) {
  if (typeof value !== "string" || !/^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(value)) return null;
  const parts = value.split(".").map(Number);
  return parts.every(Number.isSafeInteger) ? parts : null;
}
function newer(actual, expected) {
  const a = stableVersion(actual), b = stableVersion(expected);
  if (!a || !b) return false;
  for (let index = 0; index < a.length; index += 1) if (a[index] !== b[index]) return a[index] > b[index];
  return false;
}

// An activated Extension object can keep its old version after a CLI install.
// Only the current profile's exact selection and manifest establish the version.
function matchingLocation(location, directory) {
  if (location === undefined) return true;
  if (!location || typeof location !== "object" || location.authority || location.query || location.fragment ||
      (location.scheme !== undefined && location.scheme !== "file")) return false;
  const paths = [location.fsPath, location.path].filter(value => value !== undefined);
  return paths.length > 0 && paths.every(value => {
    if (typeof value !== "string" || value.split(/[\\/]/).includes("..")) return false;
    const local = process.platform === "win32" ? value.replace(/^\/([a-z]:\/)/i, "$1") : value;
    return path.isAbsolute(local) && path.relative(directory, local) === "";
  });
}

async function profileRecord(filename, limit) {
  const before = await fs.lstat(filename, { bigint: true });
  if (!before.isFile() || before.nlink !== 1n) return null;
  const record = await readFileRecord(filename, limit);
  if (!record) return null;
  return { bytes: record.bytes, unchanged() {
    const after = lstatSync(filename, { bigint: true });
    return after.isFile() && after.nlink === 1n && before.dev === after.dev && before.ino === after.ino &&
      before.mtimeNs === after.mtimeNs && before.ctimeNs === after.ctimeNs && before.size === after.size;
  } };
}

async function registeredControlVersion(context) {
  try {
    const loaded = context.extensionUri?.fsPath ?? context.extensionPath;
    const storage = context.globalStorageUri?.fsPath;
    if (!loaded || !storage || !path.isAbsolute(loaded) || !path.isAbsolute(storage) ||
        (context.extensionPath && path.relative(loaded, context.extensionPath) !== "") ||
        !path.basename(loaded).startsWith(CONTROL_ID + "-") ||
        !stableVersion(path.basename(loaded).slice(CONTROL_ID.length + 1)) ||
        path.basename(storage) !== CONTROL_ID || path.basename(path.dirname(storage)) !== "globalStorage") return null;
    const profile = path.dirname(path.dirname(storage));
    const root = path.dirname(loaded);
    await validateDirectoryPath(storage);
    await validateDirectoryPath(root);
    let registry;
    if (path.basename(profile) === "User") {
      // Global storage may be shared. Never guess which named profile is active.
      if (!(await fs.lstat(profile)).isDirectory()) return null;
      const named = path.join(profile, "profiles");
      await validateDirectoryPath(named);
      const profiles = await fs.readdir(named, { withFileTypes: true })
        .catch(error => { if (error.code === "ENOENT") return []; throw error; });
      if (profiles.some(entry => entry.name !== "builtin" && (entry.isDirectory() || entry.isSymbolicLink()))) return null;
      registry = path.join(root, "extensions.json");
    } else if (path.basename(path.dirname(profile)) === "profiles" &&
        path.basename(path.dirname(path.dirname(profile))) === "User" && path.basename(profile) !== "builtin") {
      registry = path.join(profile, "extensions.json");
    } else return null;
    const record = await profileRecord(registry, 4_000_000);
    if (!record) return null;
    const rows = parseUniqueJson(record.bytes).filter(row => row?.identifier?.id?.toLowerCase() === CONTROL_ID);
    if (rows.length !== 1 || rows[0].identifier.id !== CONTROL_ID) return null;
    const { version, relativeLocation, location } = rows[0];
    if (!stableVersion(version) || relativeLocation !== CONTROL_ID + "-" + version) return null;
    const directory = path.join(root, relativeLocation);
    if (!matchingLocation(location, directory)) return null;
    await validateDirectoryPath(directory);
    const manifest = await profileRecord(path.join(directory, "package.json"), 256_000);
    if (!manifest) return null;
    const installed = parseUniqueJson(manifest.bytes);
    return installed.publisher === publisher && installed.name === name && installed.version === version &&
      manifest.unchanged() && record.unchanged() ? version : null;
  } catch { return null; }
}

function releaseCandidate(release, currentVersion = CURRENT_VERSION) {
  if (!release || release.draft !== false || release.prerelease !== false || typeof release.tag_name !== "string" ||
      ("repository_id" in release && release.repository_id !== REPOSITORY_ID)) {
    throw refusal("GitHub did not return a stable Decision release");
  }
  const version = release.tag_name.replace(/^v/, "");
  if (release.tag_name !== `v${version}` || !stableVersion(version) || !stableVersion(currentVersion)) {
    throw refusal("Decision release version is invalid");
  }
  if (!newer(version, currentVersion)) return null;
  const name = `codex-decision-${version}.vsix`;
  const assets = Array.isArray(release.assets) ? release.assets.filter(asset => asset?.name === name) : [];
  if (assets.length !== 1) throw refusal("The Decision release does not contain one matching VSIX");
  const asset = assets[0];
  // Owner names can change or be reused. Only the repository and asset IDs
  // select a download. A browser link is optional descriptive metadata.
  const browser = asset.browser_download_url;
  if (asset.state !== "uploaded" || !Number.isSafeInteger(asset.id) || asset.id < 1 ||
      (browser !== undefined && (typeof browser !== "string" ||
        !/^https:\/\/github\.com\/[a-z0-9-]+\/Codex-Decision\/releases\/download\//i.test(browser) ||
        browser.split("/").slice(5).join("/") !== "releases/download/" + release.tag_name + "/" + name)) ||
      !Number.isSafeInteger(asset.size) || asset.size <= 0 || asset.size > MAX_VSIX_BYTES ||
      typeof asset.digest !== "string" || !/^sha256:[a-fA-F0-9]{64}$/.test(asset.digest)) {
    throw refusal("The Decision VSIX has invalid download metadata or no SHA-256 digest");
  }
  const url = RELEASES + "/assets/" + asset.id;
  return { version, name, url, size: asset.size, sha256: asset.digest.slice(7).toLowerCase() };
}

function safeUrl(value, redirects, asset) {
  let url;
  try { url = new URL(value); } catch { throw refusal("GitHub update redirected to an invalid URL"); }
  const id = value.slice((RELEASES + "/assets/").length);
  const initial = asset ? /^[1-9]\d*$/.test(id) && Number.isSafeInteger(Number(id)) &&
    value === RELEASES + "/assets/" + id : value === RELEASE_API;
  const cdn = asset && ["release-assets.githubusercontent.com", "objects.githubusercontent.com"].includes(url.hostname);
  if (url.protocol !== "https:" || url.username || url.password || url.port || url.hash ||
      !(redirects === 0 ? initial : cdn)) {
    throw refusal("GitHub update redirected outside its release download hosts");
  }
  return url;
}

// One wall-clock deadline covers headers, stalled bodies, and every redirect.
async function requestBytes(initial, { maxBytes, asset = false, timeoutMs = 30_000, signal, get = https.get } = {}) {
  if (!Number.isSafeInteger(maxBytes) || maxBytes <= 0 || maxBytes > MAX_VSIX_BYTES) throw refusal("GitHub update response size limit is invalid");
  const deadline = Date.now() + timeoutMs;
  let next = initial;
  for (let redirects = 0; redirects <= 3; redirects += 1) {
    const url = safeUrl(next, redirects, asset);
    if (signal?.aborted) throw cancelled();
    const remaining = deadline - Date.now();
    if (remaining <= 0) throw refusal("GitHub update request timed out");
    const reply = await new Promise((resolve, reject) => {
      let request, response, settled = false;
      const finish = (error, value) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        signal?.removeEventListener("abort", abort);
        if (error) { response?.destroy(); request?.destroy(); reject(error); }
        else resolve(value);
      };
      const abort = () => finish(cancelled());
      const timer = setTimeout(() => finish(refusal("GitHub update request timed out")), remaining);
      signal?.addEventListener("abort", abort, { once: true });
      try {
        request = get(url, { headers: { "User-Agent": "Codex-Decision-Updater", Accept: asset ? "application/octet-stream" : "application/vnd.github+json" } }, incoming => {
          response = incoming;
          if ([301, 302, 303, 307, 308].includes(incoming.statusCode)) {
            let redirect;
            try { redirect = new URL(incoming.headers.location).href; }
            catch { finish(refusal("GitHub update returned an invalid redirect")); return; }
            incoming.destroy();
            finish(null, { redirect });
            return;
          }
          if (incoming.statusCode !== 200) { finish(refusal(`GitHub update request returned HTTP ${Number(incoming.statusCode) || 0}`)); return; }
          if (incoming.headers["content-length"] && (!/^\d+$/.test(incoming.headers["content-length"]) || Number(incoming.headers["content-length"]) > maxBytes)) {
            finish(refusal("GitHub update response exceeds the size limit")); return;
          }
          const chunks = [];
          let length = 0;
          incoming.on("error", () => finish(refusal("GitHub update response failed")));
          incoming.on("aborted", () => finish(refusal("GitHub update response was interrupted")));
          incoming.on("data", chunk => {
            length += chunk.length;
            if (length > maxBytes) finish(refusal("GitHub update response exceeds the size limit"));
            else chunks.push(chunk);
          });
          incoming.on("end", () => {
            if (incoming.complete === false || (incoming.headers["content-length"] !== undefined &&
                Number(incoming.headers["content-length"]) !== length)) {
              finish(refusal("GitHub update response was interrupted"));
            } else finish(null, { bytes: Buffer.concat(chunks, length) });
          });
        });
        request.on("error", () => finish(refusal("GitHub update request failed")));
      } catch { finish(refusal("GitHub update request failed")); }
    });
    if (reply.bytes) return reply.bytes;
    next = reply.redirect;
  }
  throw refusal("GitHub update exceeded the redirect limit");
}

async function temporaryRoot(selected = os.tmpdir()) {
  if (!path.isAbsolute(selected) || /^(?:d:[\\/]|\/mnt\/d(?:\/|$))/i.test(selected)) {
    throw refusal("Decision update downloads need a temporary directory outside D:");
  }
  const root = path.resolve(selected);
  for (let current = root; ; current = path.dirname(current)) {
    const info = await fs.lstat(current);
    if (info.isSymbolicLink() || !info.isDirectory()) throw refusal("Decision update temporary path contains a link or invalid directory");
    if (path.dirname(current) === current) break;
  }
  const resolved = await realpath(root);
  if (/^(?:d:[\\/]|\/mnt\/d(?:\/|$))/i.test(resolved)) throw refusal("Decision update downloads need a temporary directory outside D:");
  return resolved;
}

async function downloadRelease(candidate, options = {}) {
  const request = options.request || requestBytes;
  const bytes = await request(candidate.url, { maxBytes: candidate.size, asset: true, timeoutMs: 120_000, signal: options.signal });
  if (options.signal?.aborted) throw cancelled();
  if (bytes.length !== candidate.size || createHash("sha256").update(bytes).digest("hex") !== candidate.sha256) {
    throw refusal("The downloaded Decision VSIX does not match GitHub's SHA-256 digest and size");
  }
  if (!require("./update-vsix").matchesRelease(bytes, candidate.version)) {
    throw refusal("The downloaded Decision VSIX has an invalid publisher, name, version or archive");
  }
  const root = await temporaryRoot(options.tempRoot);
  const directory = await fs.mkdtemp(path.join(root, "codex-decision-update-"));
  const filename = path.join(directory, candidate.name);
  const verify = async () => {
    if (await temporaryRoot(root) !== root || path.dirname(directory) !== root ||
        !(await fs.lstat(directory)).isDirectory()) throw refusal("Decision update temporary path changed");
    const changed = () => refusal("Decision update temporary VSIX changed");
    const same = info => info.isFile() && info.nlink === 1n && info.size === BigInt(candidate.size) &&
      original && info.dev === original.dev && info.ino === original.ino;
    if (!same(await fs.lstat(filename, { bigint: true }))) throw changed();
    const file = await fs.open(filename, constants.O_RDONLY | (constants.O_NOFOLLOW || 0) | (constants.O_NONBLOCK || 0));
    const hash = createHash("sha256");
    let before;
    try {
      before = await file.stat({ bigint: true });
      if (!same(before)) throw changed();
      const buffer = Buffer.alloc(64 * 1024);
      for (let offset = 0; offset < candidate.size;) {
        const { bytesRead } = await file.read(buffer, 0, Math.min(buffer.length, candidate.size - offset), offset);
        if (!bytesRead) throw changed();
        hash.update(buffer.subarray(0, bytesRead));
        offset += bytesRead;
      }
    } finally { await file.close(); }
    if (hash.digest("hex") !== candidate.sha256) throw changed();
    // Recheck synchronously after the last asynchronous profile read, before
    // granting VS Code the path. Do not retain open handles through install.
    return () => {
      const after = lstatSync(filename, { bigint: true });
      if (!same(after) || after.mtimeNs !== before.mtimeNs || after.ctimeNs !== before.ctimeNs) throw changed();
    };
  };
  const cleanup = async () => {
    if (await temporaryRoot(root) !== root || path.dirname(directory) !== root ||
        !(await fs.lstat(directory)).isDirectory()) throw refusal("Decision update temporary cleanup path changed");
    const entries = await fs.readdir(directory);
    if (entries.some(entry => entry !== candidate.name)) throw refusal("Decision update temporary directory contains unknown files");
    if (entries.length) {
      const confirm = await verify();
      confirm();
      await fs.unlink(filename);
    }
    await fs.rmdir(directory);
  };
  let original;
  try {
    const file = await fs.open(filename, "wx", 0o600);
    try {
      await file.writeFile(bytes);
      original = await file.stat({ bigint: true });
    } finally { await file.close(); }
    return { filename, verify, cleanup };
  } catch (error) { await cleanup(); throw error; }
}

function activateUpdates(vscode, context, options = {}) {
  if (!vscode.commands?.registerCommand || !vscode.commands?.executeCommand || !vscode.Uri?.file ||
      !vscode.window?.createOutputChannel || !vscode.workspace?.getConfiguration || !context.subscriptions) return null;
  const output = vscode.window.createOutputChannel("Decision Updates");
  const request = options.request || requestBytes;
  const download = options.download || downloadRelease;
  const now = options.now || Date.now;
  const enabled = () => vscode.workspace.getConfiguration("codexDecision").get("autoUpdate", true) !== false;
  const production = vscode.ExtensionMode?.Production != null && context.extensionMode === vscode.ExtensionMode.Production;
  const loadedVersion = options.currentVersion || CURRENT_VERSION;
  const readInstalledVersion = options.installedControlVersion || (() => registeredControlVersion(context));
  async function installedControlVersion() {
    const version = await readInstalledVersion();
    if (!stableVersion(version) || !stableVersion(loadedVersion) || newer(loadedVersion, version)) {
      throw refusal("Decision could not verify the active profile's installed extension. Check the profile and reload VS Code.");
    }
    return version;
  }
  output.appendLine(`Decision updater loaded for control ${loadedVersion}.`);
  let inFlight = null, controller = null, disposed = false, activeManual = false;
  let checkingHosts, unsavedCheck;
  function notify(method, message, action) {
    try {
      void Promise.resolve(vscode.window[method](message, ...(action ? [action] : []))).then(async selected => {
        if (selected !== "Reload Window") return;
        // The current check owns temporary files until its finally block completes.
        const pending = inFlight;
        if (pending) await pending;
        if (!disposed) return vscode.commands.executeCommand("workbench.action.reloadWindow");
      }).catch(() => {});
    } catch { /* Notifications must not hold installation or cleanup open. */ }
  }
  async function check({ manual = false, hostVersion } = {}) {
    if (disposed) return { status: "cancelled" };
    if (inFlight) {
      if (stableVersion(hostVersion) && production && enabled()) checkingHosts.add(hostVersion);
      return inFlight;
    }
    const previous = unsavedCheck ?? context.globalState?.get?.(LAST_CHECK);
    // Older releases stored only the time of the last attempt.
    const lastTime = typeof previous === "number" ? previous : previous?.time;
    const hosts = Array.isArray(previous?.hosts) ? previous.hosts : [];
    const newHost = stableVersion(hostVersion) && !hosts.includes(hostVersion);
    const time = now();
    const interval = previous?.completed === false ? RETRY_MS : DAY_MS;
    const recent = Number.isFinite(lastTime) && lastTime <= time && time - lastTime < interval;
    if (!manual && (!production || !enabled() || !newHost && recent)) {
      return { status: "skipped" };
    }
    // An interrupted download or failed install can retry on the next hourly tick.
    checkingHosts = new Set(hosts);
    if (newHost) checkingHosts.add(hostVersion);
    const record = async completed => {
      unsavedCheck = { time, completed, hosts: [...checkingHosts].slice(-8) };
      if (!context.globalState?.update) return;
      try {
        await context.globalState.update(LAST_CHECK, unsavedCheck);
        unsavedCheck = undefined;
      } catch {
        if (!disposed) output.appendLine("Decision could not save the update check time.");
      }
    };
    controller = new AbortController();
    activeManual = manual;
    const signal = controller.signal;
    const task = (async () => {
      let downloaded;
      let completed = false;
      try {
        await record(false);
        const initial = await installedControlVersion();
        if (disposed || signal.aborted) throw cancelled();
        output.appendLine(`Checking GitHub releases for an update to Decision ${initial}.`);
        const bytes = await request(RELEASE_API, { maxBytes: 1_000_000, signal });
        let release;
        try { release = JSON.parse(bytes.toString("utf8")); } catch { throw refusal("GitHub returned invalid Decision release metadata"); }
        const candidate = releaseCandidate(release, initial);
        let confirm;
        // A peer window can finish installing while the release asset is downloading.
        if (candidate) {
          downloaded = await download(candidate, { request, signal, tempRoot: options.tempRoot });
          if (disposed || signal.aborted || !manual && !enabled()) throw cancelled();
          confirm = await downloaded.verify();
        }
        const selected = await installedControlVersion();
        if (newer(initial, selected)) throw refusal("Decision's profile selection changed. Reload VS Code before retrying.");
        if (disposed || signal.aborted || !manual && !enabled()) throw cancelled();
        if (!candidate || !newer(candidate.version, selected)) {
          completed = true;
          output.appendLine(`No newer stable Decision release than ${selected} is available.`);
          if (manual) notify("showInformationMessage", selected === loadedVersion
            ? `Decision ${selected} is up to date.`
            : `Decision ${selected} is installed. Reload VS Code to activate the update.`,
          selected === loadedVersion ? undefined : "Reload Window");
          return { status: "current", version: selected };
        }
        // A Uri selects VSIX installation. A string would select a Marketplace ID.
        const uri = vscode.Uri.file(downloaded.filename);
        confirm();
        await vscode.commands.executeCommand("workbench.extensions.installExtension", uri);
        const installedVersion = await installedControlVersion();
        if (installedVersion !== candidate.version) {
          throw refusal("Decision could not confirm installation in this profile. Check the installed version before retrying.");
        }
        completed = true;
        output.appendLine(`Decision ${installedVersion} was installed from its verified GitHub release VSIX. Reload VS Code to activate it.`);
        if (!disposed) notify("showInformationMessage", `Decision ${installedVersion} is installed. Reload VS Code to activate the update.`, "Reload Window");
        return { status: "installed", version: installedVersion };
      } catch (error) {
        if (signal.aborted || disposed || error?.cancelled) return { status: "cancelled" };
        const message = error?.decisionUpdate ? error.message : "Decision update failed during download or installation; check file access and VS Code extension installation";
        output.appendLine(message);
        if (manual) notify("showWarningMessage", message);
        return { status: "failed", message };
      } finally {
        if (downloaded) {
          try { await downloaded.cleanup(); }
          catch { if (!disposed) output.appendLine("Decision update temporary files could not be removed safely."); }
        }
        await record(completed);
      }
    })();
    inFlight = task;
    try { return await task; }
    finally { if (inFlight === task) { inFlight = null; controller = null; checkingHosts = null; } }
  }
  const startup = setTimeout(() => { void check(); }, options.delayMs ?? 2000);
  const interval = setInterval(() => { void check(); }, options.checkEveryMs ?? 60 * 60 * 1000);
  startup.unref?.(); interval.unref?.();
  const disposable = { dispose() { disposed = true; clearTimeout(startup); clearInterval(interval); controller?.abort(); } };
  context.subscriptions.push(output, vscode.commands.registerCommand("codexDecision.checkForUpdates", () => check({ manual: true })), disposable);
  if (vscode.workspace?.onDidChangeConfiguration) context.subscriptions.push(vscode.workspace.onDidChangeConfiguration(event => {
    if (event.affectsConfiguration("codexDecision.autoUpdate") && !enabled() && !activeManual) controller?.abort();
  }));
  return { check, installedControlVersion, dispose: () => disposable.dispose() };
}

module.exports = { activateUpdates, registeredControlVersion, newer, releaseCandidate, downloadRelease, requestBytes, temporaryRoot, RELEASE_API };
