"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const os = require("node:os");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { wslLocation } = require("./private-paths");
const { inspectHookTrust, trustWorkspace } = require("./integrated-install");
const { syncMcpBinding } = require("./mcp-binding");
const { newer } = require("./updates");
const runFile = promisify(execFile);
const { version: CONTROL_VERSION, codexDecisionHookVersion: HOOK_VERSION } = require("./package.json");
const PANEL_VERSION_KEY = "codexDecision.integration.panelControlVersion";
const PATCH_BUSY = "Decision patch is busy; retry later";
const RESTORE_NATIVE = "Restore the verified native Decision patch before switching to WSL, then run Decision: Repair Integration";
const NEWER_HOOK = "Installed Decision hook is newer than this VSIX";
const PATCH_CONFLICTS = new Set([
  "Codex asset already exists: webview/assets/decision-control.js",
  "Codex asset already exists: webview/assets/decision-settings.js",
  "Codex asset already exists: webview/assets/decision-icon.png",
]);

function windowsPath(filename) {
  if (typeof filename !== "string" || !/^[A-Za-z]:[\\/]/.test(filename) ||
      /^[dD]:/.test(filename) || filename.includes("\0")) {
    throw new Error("Decision integration paths must be absolute and outside D:");
  }
  return path.win32.normalize(filename);
}

// Windows directory links and reparse points must not redirect patch or rollback writes.
async function directoryPath(filename, create, io, paths = path.win32) {
  let target;
  if (paths === path.win32) target = windowsPath(filename);
  else if (typeof filename === "string" && paths.isAbsolute(filename) &&
      paths.normalize(filename) === filename && !/[\r\n\0]/.test(filename) &&
      !/^\/mnt\/d(?:\/|$)/i.test(filename)) target = filename;
  else throw new Error("Decision integration needs an absolute Linux path off D:");
  const root = paths.parse(target).root;
  let current = root;
  for (const part of target.slice(root.length).split(paths.sep).filter(Boolean)) {
    current = paths.join(current, part);
    let info;
    try { info = await io.lstat(current); }
    catch (error) {
      if (!create || error.code !== "ENOENT") throw error;
      try { await io.mkdir(current, { mode: 0o700 }); }
      catch (mkdirError) { if (mkdirError.code !== "EEXIST") throw mkdirError; }
      info = await io.lstat(current);
    }
    if (!info.isDirectory() || info.isSymbolicLink()) {
      throw new Error("Decision integration path contains a linked or invalid directory");
    }
  }
  return target;
}

function patchStatus(stdout, version) {
  if (typeof stdout !== "string" || stdout.length > 4096) {
    throw new Error("Decision integration checker returned invalid status");
  }
  let result;
  try { result = JSON.parse(stdout); }
  catch { throw new Error("Decision integration checker returned invalid status"); }
  if (!result || result.version !== version ||
      !["ready", "unpatched", "outdated"].includes(result.status)) {
    throw new Error("Decision integration checker returned invalid status");
  }
  return { version: result.version, status: result.status };
}

function patchCommandFailure(error, action) {
  const stderr = error?.stderr;
  const text = [1, 2].includes(error?.code) && typeof stderr === "string" && stderr.length <= 4096 ? stderr.trim() : "";
  const diagnostic = text.startsWith("decisionctl: ") ? text.slice("decisionctl: ".length) : "";
  if (diagnostic === PATCH_BUSY) return Object.assign(new Error(PATCH_BUSY), { patchFailure: "busy" });
  if (diagnostic === "unverified Codex image helper") return new Error(RESTORE_NATIVE);
  if (PATCH_CONFLICTS.has(diagnostic)) {
    return Object.assign(new Error("A Decision patch asset already exists; check integration before repairing"),
      { patchFailure: "asset-exists" });
  }
  if (diagnostic === "unsupported Codex extension version; revalidate the composer patch" ||
      diagnostic === "unsupported Codex assets; revalidate the composer patch" ||
      diagnostic === "Decision patch paths must not contain links" || diagnostic === "rollback metadata changed") {
    return new Error(diagnostic);
  }
  if (/^(?:Codex extension file changed|patched file changed|rollback file changed): [^\r\n]+$/.test(diagnostic)) {
    return new Error("Codex or rollback files did not match the verified patch; preserve them for review");
  }
  return new Error(`Decision patch ${action} failed; check the bundled runtime and file access`);
}

async function runIntegration({ host, controlRoot, dataDirectory, distro, backend, localAppData, marketplacePath,
  repair = true, platform = process.platform, homeDirectory = os.homedir(), io = fs, run = runFile }) {
  if (platform !== "win32" && platform !== "linux") return { status: "unsupported-platform" };
  const linuxHost = platform === "linux";
  const paths = linuxHost ? path.posix : path.win32;
  if (!host) throw new Error("Install the Codex extension to use Decision integration");
  const version = host.packageJSON?.version;
  if (typeof version !== "string" || !/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error("Codex extension version could not be identified");
  }
  const location = wslLocation(dataDirectory || "");
  const distribution = distro || location?.distro;
  const useWsl = !linuxHost && (backend ? backend === "wsl" : Boolean(distribution));
  if (useWsl && (typeof distribution !== "string" || !/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$/.test(distribution))) {
    throw new Error("Decision integration needs an installed WSL distribution");
  }
  if (marketplacePath != null && (typeof marketplacePath !== "string" ||
      /[\r\n\0]/.test(marketplacePath) || (useWsl || linuxHost
        ? !path.posix.isAbsolute(marketplacePath) || path.posix.normalize(marketplacePath) !== marketplacePath
        : !/^[A-Za-z]:[\\/]/.test(marketplacePath) || path.win32.normalize(marketplacePath) !== marketplacePath))) {
    throw new Error("Decision integration marketplace path is invalid");
  }
  const extension = await directoryPath(host.extensionPath, false, io, paths);
  const source = await directoryPath(controlRoot, false, io, paths);
  const linuxBinary = useWsl || linuxHost;
  const binary = paths.join(source, "plugin", "hooks", "bin",
    linuxBinary ? "linux-x86_64" : "windows-x86_64", linuxBinary ? "decisionctl" : "decisionctl.exe");
  await directoryPath(paths.dirname(binary), false, io, paths);
  const binaryInfo = await io.lstat(binary);
  if (!binaryInfo.isFile() || binaryInfo.isSymbolicLink()) {
    throw new Error("Decision integration checker is missing or linked");
  }
  const base = await directoryPath(linuxHost ? homeDirectory : localAppData, false, io, paths);
  if (base === paths.parse(base).root) {
    throw new Error("Decision rollback needs the user-local application data directory");
  }
  const stateDirectory = linuxHost ? paths.join(base, ".local", "state") : paths.join(base, "Codex");
  const parent = await directoryPath(paths.join(stateDirectory, "codex-decision", "rollback"), true, io, paths);
  const backup = paths.join(parent, version);
  try { await directoryPath(backup, false, io, paths); }
  catch (error) { if (error.code !== "ENOENT") throw error; }
  const execute = async (program, args, action) => {
    try {
      return await (useWsl
        ? run("wsl.exe", ["-d", distribution, "-e", program, ...args],
          { timeout: 30_000, maxBuffer: 16_384, windowsHide: true })
        : run(program, args, { timeout: 30_000, maxBuffer: 16_384, windowsHide: true,
          ...(marketplacePath || linuxHost ? { env: { ...process.env,
            ...(marketplacePath ? { CODEX_DECISION_MARKETPLACE_PATH: marketplacePath } : {}),
            ...(linuxHost ? { CODEX_DECISION_REMOTE_EXTENSION_HOST: "1" } : {}),
          } } : {}) }));
    } catch (error) {
      if (["EAGAIN", "EBUSY", "EINTR", "EIO", "ETIMEDOUT"].includes(error?.code) ||
          error?.killed === true && error.signal === "SIGTERM" && error.code == null) {
        const phase = program === "wslpath" ? "WSL path conversion" : "patch verification";
        throw Object.assign(new Error(`Decision integration is temporarily unavailable during ${phase}; retry repair`),
          { retryable: true });
      }
      if (action) throw patchCommandFailure(error, action);
      throw new Error("Decision integration failed during WSL path conversion; check WSL availability");
    }
  };
  // Pass each path as an argument. Never interpolate a shell program.
  const convert = async (filename) => {
    const result = await execute("wslpath", ["-u", filename]);
    const converted = result.stdout?.trim();
    if (typeof converted !== "string" || !converted.startsWith("/") || /[\r\n\0]/.test(converted) ||
        path.posix.normalize(converted) !== converted) {
      throw new Error("Decision integration path could not be converted for WSL");
    }
    return converted;
  };
  const converted = useWsl ? await Promise.all([binary, source, extension, backup].map(convert))
    : [binary, source, extension, backup];
  const argumentsFor = (action) => ["patch-webview", action, "--root", converted[1],
    "--extension", converted[2], "--backup", converted[3]];
  const invoke = async (action) => {
    for (let attempt = 0; ; attempt += 1) {
      try {
        return await execute(useWsl && marketplacePath ? "env" : converted[0], useWsl && marketplacePath
          ? [`CODEX_DECISION_MARKETPLACE_PATH=${marketplacePath}`, converted[0], ...argumentsFor(action)]
          : argumentsFor(action), action);
      }
      catch (error) {
        if (error.patchFailure !== "busy") throw error;
        if (attempt >= 3) {
          throw Object.assign(new Error(PATCH_BUSY), { retryable: true });
        }
        await new Promise((resolve) => setTimeout(resolve, 250 * 2 ** attempt));
      }
    }
  };
  const status = async () => patchStatus((await invoke("status")).stdout, version);
  const before = await status();
  if (!repair || before.status === "ready") return { ...before, changed: false };
  const action = before.status === "unpatched" ? "apply" : "update";
  try { await invoke(action); }
  catch (error) {
    // Another VS Code window can complete the same verified patch between status and apply.
    if (action !== "apply" || error.patchFailure !== "asset-exists") throw error;
    const concurrent = await status();
    if (concurrent.status !== "ready") throw error;
    return { ...concurrent, changed: false, repairedByPeer: true };
  }
  const after = await status();
  if (after.status !== "ready") throw new Error("Decision integration repair did not pass verification");
  return { ...after, changed: true, action };
}

function failureMessage(error) {
  if (error?.code === "ENOENT") return "A Decision integration file or directory is missing; check the installation";
  if (["EACCES", "EPERM"].includes(error?.code)) return "Decision integration could not access a required file or directory";
  if (typeof error?.syscall === "string") return "Decision integration failed while accessing local files";
  const text = typeof error?.message === "string" ? error.message : "";
  if (text.length <= 350 && !/[\r\n\0]/.test(text) &&
      SAFE_FAILURES.some((rule) => typeof rule === "string" ? rule === text : rule.test(text))) return text;
  return "Decision integration could not be verified; check the selected runtime and installation";
}

const SAFE_FAILURES = [
  PATCH_BUSY,
  RESTORE_NATIVE,
  "unsupported Codex extension version; revalidate the composer patch",
  "unsupported Codex assets; revalidate the composer patch",
  "Decision patch paths must not contain links", "rollback metadata changed",
  "Codex or rollback files did not match the verified patch; preserve them for review",
  "A Decision patch asset already exists; check integration before repairing",
  "Codex extension version could not be identified", "Install the Codex extension to use Decision integration",
  "Install the Codex VS Code extension before repairing Decision",
  "This Decision package requires Linux x86_64 or Windows with WSL",
  /^Decision patch (?:status|apply|update) failed; check the bundled runtime and file access$/,
  /^Decision integration is temporarily unavailable during (?:WSL path conversion|patch verification); retry repair$/,
  /^Decision integration (?:paths must be absolute and outside D:|needs an absolute Linux path off D:|path contains a linked or invalid directory|checker returned invalid status|needs an installed WSL distribution|marketplace path is invalid|checker is missing or linked|failed during WSL path conversion; check WSL availability|path could not be converted for WSL|repair did not pass verification)$/,
  "Decision rollback needs the user-local application data directory",
  "Decision dataDirectory does not match the active Codex plugin; correct it before repair",
  "Codex runs in Windows, but Decision dataDirectory is not a local Windows path; clear the Decision dataDirectory setting or enable Codex WSL integration",
  "Multiple Decision registrations need an explicit selection",
  "Decision is disabled in Codex; enable its existing registration before repair",
  NEWER_HOOK,
  "Decision control and bundled hook versions differ; reinstall the matching VSIX",
  "This Decision registration needs a local marketplace for integrated updates",
  "Decision requires an available WSL Linux distribution",
  "Decision and Codex must use the same WSL distribution",
  "The Decision VSIX has an incomplete hook payload",
  /^Decision installation (?:is temporarily unavailable during (?:WSL discovery|WSL path conversion|hook installer); check WSL availability|failed during (?:WSL discovery|WSL path conversion|hook installer); check WSL availability and file access|returned (?:invalid|incomplete) metadata)$/,
  /^Decision installation (?:lock timed out|lock was interrupted|is busy); retry repair$/,
];

function activateIntegration(vscode, context, { dataDirectory, ready = Promise.resolve(), checkCompatibleRelease, installedControlVersion,
  platform = process.platform, localAppData = process.env.LOCALAPPDATA, run = runFile, io = fs,
  checkTrust = inspectHookTrust, syncMcp = syncMcpBinding, retryDelaysMs = [2000, 5000, 15000],
  trustRecheckMs = 60_000 } = {}) {
  if (!vscode.extensions?.getExtension || !context.extensionUri?.fsPath) return null;
  const output = vscode.window.createOutputChannel("Decision Integration");
  const report = (line) => { try { output.appendLine(line); } catch {} };
  report(`Decision control ${CONTROL_VERSION}; bundled hook ${HOOK_VERSION}.`);
  let inFlight = null;
  let disposed = false;
  let timer = null;
  let retryTimer = null;
  let retryCount = 0;
  let reportedFailure = null;
  let workspace = trustWorkspace(vscode);
  let scopeGeneration = 0;
  let trustTimer;
  let trustGeneration = 0;
  let integrationFault = null;
  let panelRestored = false;
  let hostAwaitingRepair;
  const selectedHost = () => vscode.extensions.getExtension("openai.chatgpt");
  const configuration = () => vscode.workspace.getConfiguration("codexDecision");
  const automaticUi = () => configuration().get("autoRepairIntegration", true) !== false;
  function retry() {
    if (retryCount >= retryDelaysMs.length) return false;
    const delay = retryDelaysMs[retryCount++];
    report(`Decision will retry the temporary integration failure (${retryCount}/${retryDelaysMs.length}).`);
    clearTimeout(retryTimer);
    retryTimer = setTimeout(() => { if (!disposed) void inspect(true, false); }, delay);
    return true;
  }
  async function verifyTrust(installation, rechecking = false) {
    clearTimeout(trustTimer);
    const generation = ++trustGeneration;
    let status;
    try { status = await checkTrust(vscode, installation); }
    catch { status = "unavailable"; }
    if (disposed || generation !== trustGeneration) return status;
    const needsReview = ["modified", "untrusted", "disabled"].includes(status);
    integrationFault = needsReview
      ? `Decision PostToolUse is ${status}. Review it in /hooks.` : null;
    if (needsReview) {
      // Approval can change in Codex without a VS Code configuration event.
      // Re-read trust only. No installation, provider request or permission change.
      trustTimer = setTimeout(() => { void verifyTrust(installation, true); }, trustRecheckMs);
    } else if (rechecking && ["unavailable", "unknown"].includes(status)) {
      schedule();
    }
    return status;
  }
  function notify(method, message, actions, selected) {
    try {
      const reply = vscode.window[method](message, ...actions);
      void Promise.resolve(reply).then((choice) => {
        if (!disposed) return selected(choice);
      }).catch(() => { if (!disposed) report("Decision integration notification action failed."); });
    } catch {
      report("Decision integration notification could not be displayed.");
    }
  }
  const restorePanel = async (force = false) => {
    if (force || !panelRestored) {
      await vscode.commands.executeCommand("codexDecision.showLatestDecision");
      panelRestored = true;
    }
  };
  function checkRelease(hostVersion) {
    if (hostVersion && checkCompatibleRelease) {
      void Promise.resolve().then(() => !disposed && checkCompatibleRelease(hostVersion))
        .catch(() => { if (!disposed) report("Decision could not check for a compatible release."); });
    }
  }
  async function inspect(repair, manual) {
    while (inFlight) {
      if (!manual) return inFlight;
      await inFlight;
    }
    if (manual) {
      clearTimeout(retryTimer);
      retryCount = 0;
    }
    const inspectSelectedHost = async () => {
      const scope = scopeGeneration;
      let mcpBinding;
      const host = selectedHost();
      const hostPath = host?.extensionPath;
      const selectedVersion = host?.packageJSON?.version;
      const hostVersion = typeof selectedVersion === "string" && /^\d+\.\d+\.\d+$/.test(selectedVersion) ? selectedVersion : null;
      const hostChanged = () => {
        const current = selectedHost();
        return current?.extensionPath !== hostPath || current?.packageJSON?.version !== selectedVersion;
      };
      try {
        const installation = await (typeof ready === "function" ? ready() : ready);
        if (disposed) return;
        // A Codex update can finish while its old CLI is installing the hook.
        // Re-run bootstrap against the new host before touching its webview.
        if (hostChanged()) return { status: "host-changed" };
        if (installation?.status === "installed") report("Bundled Decision hook installed and verified.");
        if (installation?.pluginRoot && installation.decisionctl && installation.codex) {
          try {
            mcpBinding = await syncMcp(installation);
            if (mcpBinding === "updated") report("Decision MCP registration updated to the installed runtime.");
          } catch {
            mcpBinding = "failed";
            report("Decision MCP binding could not be verified.");
          }
          if (disposed) return;
          if (hostChanged()) return { status: "host-changed" };
        }
        const checkUi = manual || automaticUi();
        const result = checkUi ? await runIntegration({
          host,
          controlRoot: context.extensionUri.fsPath,
          dataDirectory: installation?.dataDirectory || dataDirectory?.(),
          distro: installation?.distro,
          backend: installation?.backend,
          marketplacePath: installation?.marketplacePath,
          localAppData, repair, platform, run, io,
        }) : { status: "disabled", version: hostVersion, changed: false };
        if (disposed || result.status === "unsupported-platform") return result;
        if (hostChanged()) return { status: "host-changed" };
        // A watcher can report unchanged files at startup. Remember only a
        // verified need for repair, including one another window completed.
        if (result.changed || result.repairedByPeer || ["unpatched", "outdated"].includes(result.status)) {
          hostAwaitingRepair = { path: hostPath, version: hostVersion };
        }
        if (scope !== scopeGeneration) return { status: "rescheduled" };
        const hookTrust = await verifyTrust(installation);
        if (disposed) return;
        if (scope !== scopeGeneration) return { status: "rescheduled" };
        if (hostChanged()) return { status: "host-changed" };
        const needsReview = Boolean(integrationFault);
        const inconclusive = ["unavailable", "unknown"].includes(hookTrust);
        const trustNotice = hookTrust === "trusted" ? "Decision PostToolUse is trusted and enabled."
          : hookTrust === "no-workspace" ? "Decision PostToolUse trust has not been checked because no workspace folder is selected."
          : integrationFault || "Decision could not verify PostToolUse for this workspace.";
        report(`Codex ${result.version}: Decision UI patch ${result.status}${result.changed ? ` (${result.action})` : ""}. ${trustNotice}`);
        const mcpFault = mcpBinding === "failed";
        const retrying = !manual && (inconclusive || mcpFault) && retry();
        if (!inconclusive && !mcpFault) { clearTimeout(retryTimer); retryCount = 0; }
        let panelRecoveryFailed = false;
        if (repair && (manual || automaticUi())) {
          try {
            const migratePanel = result.status === "ready" && typeof context.globalState?.get === "function" &&
              typeof context.globalState?.update === "function" && context.globalState.get(PANEL_VERSION_KEY) !== CONTROL_VERSION;
            if (result.changed || manual || installation?.status === "installed" || migratePanel) await restorePanel(manual);
            if (migratePanel) await context.globalState.update(PANEL_VERSION_KEY, CONTROL_VERSION);
          } catch {
            panelRecoveryFailed = true;
            report("Decision patch verification succeeded, but panel recovery failed; run Decision: Show Latest Decision.");
          }
        }
        const needsReload = result.status === "ready" && hostAwaitingRepair?.path === hostPath &&
          hostAwaitingRepair.version === hostVersion;
        if (needsReload) hostAwaitingRepair = undefined;
        const patchNotice = needsReload ? "The Decision UI patch was repaired. Reload VS Code to activate it."
          : !checkUi ? "Automatic Decision UI repair is disabled."
          : result.status === "ready" ? "The Decision UI patch is verified." : "The Decision UI patch needs repair.";
        const mcpNotice = mcpFault && !retrying ? " Decision MCP binding could not be verified. Run Decision: Repair Integration to retry." : "";
        const message = (installation?.status === "installed" ? "Bundled hook installed. " : "") + patchNotice +
          (manual || needsReview ? " " + trustNotice : "") + mcpNotice;
        if (manual || needsReload || (mcpFault && !retrying && reportedFailure !== message)) {
          const actions = needsReload ? ["Reload Window"] : (checkUi && result.status !== "ready") || mcpFault ? ["Repair Integration"] : [];
          notify(needsReview || mcpFault ? "showWarningMessage" : "showInformationMessage", message, actions, (selected) => {
            if (selected === "Reload Window") return vscode.commands.executeCommand("workbench.action.reloadWindow");
            if (selected === "Repair Integration") schedule(true);
          });
        }
        reportedFailure = mcpFault && !retrying ? message : null;
        let status = checkUi ? result.status : "hook-only";
        if (result.status === "ready" || !checkUi) {
          if (needsReview) status = "hook-review";
          else if (retrying) status = "retrying";
          else if (mcpFault) status = "mcp-repair";
          else if (inconclusive) status = "trust-unverified";
        }
        return { ...result, status,
          patchStatus: result.status, hookTrust, ...(mcpBinding ? { mcpBinding } : {}), ...(panelRecoveryFailed ? { panelRecoveryFailed } : {}) };
      } catch (error) {
        if (disposed) return;
        if (hostChanged()) return { status: "host-changed" };
        const diagnostic = failureMessage(error);
        if (diagnostic === NEWER_HOOK) {
          let selected;
          try { selected = await installedControlVersion?.(); } catch { /* The active profile may be unavailable. */ }
          if (disposed) return;
          if (hostChanged()) return { status: "host-changed" };
          if (scope !== scopeGeneration) return { status: "rescheduled" };
          clearTimeout(retryTimer);
          clearTimeout(trustTimer);
          trustGeneration++;
          retryCount = 0;
          integrationFault = null;
          const pendingReload = newer(selected, CONTROL_VERSION);
          const message = pendingReload
            ? `Decision ${selected} is installed. Reload this window to activate it.`
            : `The installed Decision hook is newer than control ${CONTROL_VERSION}. Check for a newer Decision control or install the matching VSIX.`;
          if (manual || reportedFailure !== message) report(message);
          if (manual) {
            const action = pendingReload ? "Reload Window" : "Check for Updates";
            notify(pendingReload ? "showInformationMessage" : "showWarningMessage", message, [action], selectedAction => {
              if (selectedAction === action) return vscode.commands.executeCommand(
                pendingReload ? "workbench.action.reloadWindow" : "codexDecision.checkForUpdates");
            });
          } else if (!pendingReload) checkRelease(hostVersion);
          reportedFailure = message;
          return { status: pendingReload ? "reload-needed" : "update-needed", message };
        }
        const message = `${hostVersion ? `Codex ${hostVersion}: ` : ""}${diagnostic}`;
        const recovery = /^unsupported Codex (?:extension version|assets)/.test(diagnostic)
          ? "Run Decision: Check for Updates or install the latest Codex Decision VSIX through VS Code's Extensions menu (Install from VSIX), reload the window, then run Decision: Repair Integration."
          : "";
        report(`Decision integration unavailable: ${message}`);
        if (recovery) report(recovery);
        if (recovery && !manual) {
          checkRelease(hostVersion);
          return { status: "hook-only", message, ...(mcpBinding ? { mcpBinding } : {}) };
        }
        if (!manual && error.retryable === true && retry()) {
          return { status: "retrying", message };
        }
        if (manual || reportedFailure !== message) {
          reportedFailure = message;
          notify("showWarningMessage", `Decision integration is unavailable: ${message}${recovery ? `. ${recovery}` : ""}`,
            recovery ? ["Check for Updates", "Show Diagnostics"] : ["Show Diagnostics"], (selected) => {
            if (selected === "Check for Updates") return vscode.commands.executeCommand("codexDecision.checkForUpdates");
            if (selected === "Show Diagnostics") output.show(true);
          });
        }
        return { status: "failed", message };
      }
    };
    const task = (async () => {
      let result;
      do { result = await inspectSelectedHost(); } while (!disposed && result?.status === "host-changed");
      return result;
    })();
    inFlight = task;
    try { return await task; }
    finally { if (inFlight === task) inFlight = null; }
  }
  function schedule(manual = false) {
    clearTimeout(timer);
    clearTimeout(retryTimer);
    retryCount = 0;
    timer = setTimeout(async () => {
      if (inFlight) await inFlight;
      if (!disposed) void inspect(true, manual);
    }, manual ? 0 : 500);
  }
  function changeScope() {
    scopeGeneration++;
    trustGeneration++;
    clearTimeout(trustTimer);
    integrationFault = null;
    workspace = trustWorkspace(vscode);
    schedule();
  }
  const recheckWorkspace = () => { if (workspace !== trustWorkspace(vscode)) changeScope(); };
  // VS Code can reinstall the same host version in place. The extension list
  // need not change when the installer replaces its files.
  let watchedRoot;
  const watchers = [];
  function watchHostFiles() {
    const root = automaticUi() ? selectedHost()?.extensionUri : undefined;
    if (root?.toString() === watchedRoot) return;
    for (const watcher of watchers.splice(0)) watcher.dispose();
    watchedRoot = root?.toString();
    hostAwaitingRepair = undefined;
    if (!root || !vscode.workspace.createFileSystemWatcher || !vscode.RelativePattern) return;
    try {
      for (const [parts, pattern] of [
        [[], "package.json"], [["out"], "extension.js"], [["webview"], "index.html"],
        [["webview", "assets"], "{*.js,*.mjs,decision-icon.png}"],
        // Rspack can replace just the router or image chunk during a reinstall.
        [["webview", "assets", "async"], "{*.js,*.mjs}"],
      ]) {
        const base = parts.length ? vscode.Uri.joinPath(root, ...parts) : root;
        const watcher = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(base, pattern));
        watchers.push(watcher);
        const changed = () => {
          if (automaticUi() && watchedRoot === root.toString()) schedule();
        };
        watcher.onDidChange(changed);
        watcher.onDidCreate(changed);
        watcher.onDidDelete(changed);
      }
    } catch {
      report("Decision could not watch installed Codex files. Startup and extension changes will still verify integration.");
    }
  }
  for (const listener of [
    vscode.workspace.onDidChangeWorkspaceFolders?.(recheckWorkspace),
    vscode.window.onDidChangeActiveTextEditor?.(recheckWorkspace),
  ]) if (listener) context.subscriptions.push(listener);
  context.subscriptions.push(output,
    vscode.commands.registerCommand("codexDecision.checkIntegration", () => inspect(false, true)),
    vscode.commands.registerCommand("codexDecision.repairIntegration", () => inspect(true, true)),
    vscode.extensions.onDidChange(() => { watchHostFiles(); changeScope(); }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("codexDecision.autoRepairIntegration")) watchHostFiles();
      if (event.affectsConfiguration("codexDecision") ||
          event.affectsConfiguration("chatgpt.runCodexInWindowsSubsystemForLinux") ||
          event.affectsConfiguration("chatgpt.cliExecutable")) changeScope();
    }),
    { dispose() {
      disposed = true;
      clearTimeout(trustTimer);
      clearTimeout(timer);
      clearTimeout(retryTimer);
      for (const watcher of watchers) watcher.dispose();
    } });
  watchHostFiles();
  schedule();
  return { inspect, get integrationFault() { return integrationFault; } };
}
module.exports = { activateIntegration, runIntegration, patchStatus, failureMessage };
