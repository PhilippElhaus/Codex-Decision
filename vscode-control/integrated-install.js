"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { wslLocation, decisionDirectoryForHost } = require("./private-paths");
const { version, codexDecisionHookVersion } = require("./package.json");
const runFile = promisify(execFile);
const MANAGED_DATA_KEY = "codexDecision.installation.managedDataDirectory";
const REMOTE_DATA_KEY = "codexDecision.installation.remoteDataDirectory";

function remoteDataKey(distro = process.env.WSL_DISTRO_NAME) {
  return `${REMOTE_DATA_KEY}.${(distro || "").toLowerCase()}`;
}

function cleanJson(stdout) {
  try { return JSON.parse(stdout.trim()); }
  catch { throw new Error("Decision installation returned invalid metadata"); }
}

async function runInstaller(execute, binary, { payload, codex, dataDirectory, home }) {
  const args = ["install", "--payload", payload, "--codex", codex];
  if (dataDirectory) args.push("--data-directory", dataDirectory);
  if (home) args.push("--home", home);
  try {
    const reply = await execute(binary, args, { timeout: 1_440_000, maxBuffer: 16_384, windowsHide: true });
    return cleanJson(reply.stdout);
  } catch (error) {
    if (error.code === "DECISION_INSTALL_TEMPORARY") throw error;
    if (typeof error.stdout === "string") {
      const failure = cleanJson(error.stdout);
      if (failure.status === "error" && typeof failure.error === "string") {
        throw Object.assign(new Error(failure.error), { retryable: failure.retryable === true });
      }
    }
    throw new Error("Decision could not install its bundled hook in the Codex environment");
  }
}

function linuxPath(filename) {
  return typeof filename === "string" && filename.startsWith("/") &&
    !/[\r\n\0]/.test(filename) && path.posix.normalize(filename) === filename;
}

function trustWorkspace(vscode) {
  const editor = vscode.window.activeTextEditor?.document.uri;
  const folders = vscode.workspace.workspaceFolders;
  const folder = (editor && vscode.workspace.getWorkspaceFolder?.(editor)) ??
    (folders?.length === 1 ? folders[0] : undefined);
  return folder?.uri.fsPath;
}

// Trust belongs to the app-server that executes tools in this workspace.
// The installer still uses the host's bundled CLI for plugin management.
async function inspectHookTrust(vscode, installation) {
  try {
    const { decisionctl, pluginId, codex, convert, execute } = installation;
    const workspace = trustWorkspace(vscode);
    if (!/^codex-decision@[A-Za-z0-9_-]+$/.test(pluginId) || !decisionctl || !codex) {
      return "unavailable";
    }
    if (!workspace) return "no-workspace";
    const override = vscode.workspace.getConfiguration("chatgpt").get("cliExecutable");
    const executable = typeof override === "string" && override.trim() ? override : codex;
    const cwd = await convert(workspace);
    const { stdout } = await execute(decisionctl, [
      "check-hook-trust", "--codex", executable, "--cwd", cwd, "--plugin-id", pluginId, "--json",
    ], { timeout: 40_000, maxBuffer: 16_384, windowsHide: true });
    const reply = JSON.parse(stdout);
    if (reply.pluginId === pluginId && ["trusted", "modified", "untrusted", "disabled", "unknown"].includes(reply.status)) {
      return reply.status;
    }
  } catch {
    // Subprocess errors can contain local paths, arguments, and private output.
  }
  return "unavailable";
}

async function ensureIntegratedInstall(vscode, context, options = {}) {
  const processRun = options.run || runFile;
  const run = async (...args) => {
    try { return await processRun(...args); }
    catch (error) {
      const target = args[0] === "wsl.exe" ? args[1][args[1].indexOf("-e") + 1] : args[0];
      const phase = target === "printenv" ? "WSL discovery" : target === "wslpath" ? "WSL path conversion" : "hook installer";
      if (["EAGAIN", "EBUSY", "EINTR", "EIO", "ETIMEDOUT"].includes(error.code) ||
          error.killed === true && error.signal === "SIGTERM" && error.code == null) {
        throw Object.assign(new Error(`Decision installation is temporarily unavailable during ${phase}; check WSL availability`),
          { code: "DECISION_INSTALL_TEMPORARY", retryable: true });
      }
      // Only the bundled installer's fixed JSON protocol can reach the parser.
      const action = args[0] === "wsl.exe" ? args[1][args[1].indexOf("-e") + 2] : args[1][0];
      if (action !== "install") {
        throw new Error(`Decision installation failed during ${phase}; check WSL availability and file access`);
      }
      throw error;
    }
  };
  const platform = options.platform || process.platform;
  const extensionRoot = context.extensionPath || context.extensionUri?.fsPath;
  if (!extensionRoot) return { status: "not-packaged" };
  const payload = path.join(extensionRoot, "plugin");
  let manifest;
  try { manifest = JSON.parse(await fs.readFile(path.join(payload, ".codex-plugin", "plugin.json"), "utf8")); }
  catch { throw new Error("The Decision VSIX has an incomplete hook payload"); }
  if (manifest?.name !== "codex-decision" || manifest.version !== version || version !== codexDecisionHookVersion) {
    throw new Error("Decision control and bundled hook versions differ; reinstall the matching VSIX");
  }
  const host = vscode.extensions?.getExtension("openai.chatgpt");
  if (!host?.extensionPath) throw new Error("Install the Codex VS Code extension before repairing Decision");
  const requestedDirectory = typeof options.dataDirectory === "function" ? options.dataDirectory() : options.dataDirectory;
  const remoteWsl = platform === "linux" && vscode.env?.remoteName === "wsl";
  const selectedDirectory = remoteWsl
    ? decisionDirectoryForHost(requestedDirectory, "wsl", options.wslDistro) : requestedDirectory;
  const useWsl = platform === "win32" &&
    vscode.env?.remoteName !== "wsl" &&
    vscode.workspace.getConfiguration("chatgpt")?.get?.("runCodexInWindowsSubsystemForLinux", false) === true;
  const backend = platform === "win32" ? useWsl ? "wsl" : "native" : "linux";
  const managed = context.globalState?.get?.(MANAGED_DATA_KEY);
  const ownsDirectory = typeof managed?.dataDirectory === "string" &&
    managed.dataDirectory === selectedDirectory && ["native", "wsl", "linux"].includes(managed.backend);
  // Automatically discovered locations belong to their Codex runtime. Switching
  // runtimes selects that runtime's store; each installation keeps its own data.
  const configured = ownsDirectory && managed.backend !== backend ? undefined : selectedDirectory;
  const saveDirectory = async (directory, verifiedCanonical = false) => {
    if (remoteWsl) {
      await context.globalState?.update?.(remoteDataKey(options.wslDistro), directory);
      return;
    }
    if (directory !== selectedDirectory) await vscode.workspace.getConfiguration("codexDecision").update("dataDirectory", directory,
      vscode.ConfigurationTarget.Global);
    if (!selectedDirectory || ownsDirectory || verifiedCanonical) await context.globalState?.update?.(MANAGED_DATA_KEY,
      { dataDirectory: directory, backend });
  };
  if (platform === "win32" && !useWsl) {
    if (configured && (!path.win32.isAbsolute(configured) || /^[\\/]/.test(configured))) {
      throw new Error("Codex runs in Windows, but Decision dataDirectory is not a local Windows path; clear the Decision dataDirectory setting or enable Codex WSL integration");
    }
    const installNative = options.installNative || (values => runInstaller(run,
      path.join(payload, "hooks", "bin", "windows-x86_64", "decisionctl.exe"), values));
    const codex = path.join(host.extensionPath, "bin", "windows-x86_64", "codex.exe");
    const result = await installNative({ payload, codex, dataDirectory: configured });
    if (result.version !== version || !["ready", "installed"].includes(result.status) ||
        typeof result.dataDirectory !== "string" || !path.win32.isAbsolute(result.dataDirectory) ||
        /[\r\n\0]/.test(result.dataDirectory) || typeof result.decisionctl !== "string") {
      throw new Error("Decision installation returned incomplete metadata");
    }
    await saveDirectory(configured || result.dataDirectory,
      Boolean(configured) && path.win32.normalize(configured) === path.win32.normalize(result.dataDirectory));
    return { ...result, codex, backend: "native", distro: null, execute: run, convert: async (filename) => filename };
  }
  let distro = null;
  let execute;
  let convert = async (filename) => filename;
  if (platform === "win32") {
    distro = wslLocation(configured || "")?.distro || null;
    if (!distro) {
      const reply = await run("wsl.exe", ["-e", "printenv", "WSL_DISTRO_NAME"], { timeout: 15_000, maxBuffer: 4096 });
      distro = reply.stdout.trim();
      if (!/^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/.test(distro)) throw new Error("Decision requires an available WSL Linux distribution");
    }
    const prefix = ["-d", distro, "-e"];
    execute = (binary, args, settings) => run("wsl.exe", [...prefix, binary, ...args], settings);
    convert = async (filename) => {
      const location = wslLocation(filename);
      if (location) {
        if (location.distro.toLowerCase() !== distro.toLowerCase()) throw new Error("Decision and Codex must use the same WSL distribution");
        return location.filename;
      }
      // A copied Linux setting is already in the selected Codex filesystem.
      if (filename === configured && linuxPath(filename)) return filename;
      if (!path.win32.isAbsolute(filename) || /[\r\n\0]/.test(filename)) {
        throw new Error("Decision installation needs an absolute Windows or WSL path");
      }
      const result = await execute("wslpath", ["-u", filename], { timeout: 10_000, maxBuffer: 4096 });
      const converted = result.stdout?.trim();
      if (!linuxPath(converted)) throw new Error("Decision installation path could not be converted for WSL");
      return converted;
    };
  } else if (platform === "linux") {
    execute = run;
  } else {
    throw new Error("This Decision package requires Linux x86_64 or Windows with WSL");
  }
  const [installer, linuxPayload, codex, linuxConfigured] = await Promise.all([
    convert(path.join(payload, "hooks", "bin", "linux-x86_64", "decisionctl")),
    convert(payload), convert(path.join(host.extensionPath, "bin", "linux-x86_64", "codex")),
    configured ? convert(configured) : null,
  ]);
  const result = await runInstaller(execute, installer, { payload: linuxPayload, codex, dataDirectory: linuxConfigured });
  if (result.version !== version || !["ready", "installed"].includes(result.status) || typeof result.dataDirectory !== "string" ||
      !linuxPath(result.dataDirectory) || !linuxPath(result.decisionctl)) {
    throw new Error("Decision installation returned incomplete metadata");
  }
  const discovered = platform === "win32"
    ? `\\\\wsl.localhost\\${distro}${result.dataDirectory.replaceAll("/", "\\")}` : result.dataDirectory;
  // Windows consumers cannot read /home paths directly. Persist the matching UNC
  // path even when an old setting was copied from a Linux/remote window.
  const directory = platform === "win32" && linuxPath(configured) ? discovered : configured || discovered;
  // Older controls stored discovered paths without an ownership marker. The
  // installer verifies the configured directory against Codex's canonical store
  // before success, so that exact verified location can join automatic switching.
  await saveDirectory(directory, Boolean(linuxConfigured) && linuxConfigured === result.dataDirectory);
  return { ...result, codex, dataDirectory: directory, linuxDataDirectory: result.dataDirectory,
    backend: platform === "win32" ? "wsl" : "linux", distro, execute, convert };
}

module.exports = { ensureIntegratedInstall, inspectHookTrust, trustWorkspace, remoteDataKey, runInstaller };
