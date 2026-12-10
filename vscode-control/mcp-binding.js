"use strict";

const path = require("node:path");
const { spawn } = require("node:child_process");

// Only adopt a previous version of this installation's own MCP command.
// The same server name can also belong to a user-configured transport.
function bindingState(row, installation) {
  if (!row) return "unregistered";
  const native = installation.backend === "native";
  const paths = native ? path.win32 : path.posix;
  const data = installation.linuxDataDirectory || installation.dataDirectory;
  if (row.enabled === false || row.url != null || row.cwd != null || typeof row.command !== "string" ||
      !Array.isArray(row.args) || row.args.length !== 1 || row.args[0] !== "--mcp" || row.env?.PLUGIN_DATA !== data ||
      Object.keys(row.env).length !== 1 || row.env_vars?.length) return "unmanaged";
  const root = installation.pluginRoot;
  const hook = native ? "decision-hook.exe" : "decision-hook";
  const relative = paths.join("hooks", "bin", native ? "windows-x86_64" : "linux-x86_64", hook);
  if (!paths.isAbsolute(row.command) || paths.normalize(row.command) !== row.command ||
      !paths.isAbsolute(root) || paths.basename(root) !== installation.version) return "unmanaged";
  const suffix = paths.relative(paths.dirname(root), row.command).split(paths.sep);
  const previous = suffix.shift();
  if (suffix.join(paths.sep) !== relative || !/^\d+\.\d+\.\d+$/.test(previous)) return "unmanaged";
  if (previous === installation.version) return "current";
  const target = installation.version.split(".").map(BigInt);
  const old = previous.split(".").map(BigInt);
  const difference = old.findIndex((part, i) => part !== target[i]);
  return difference !== -1 && old[difference] < target[difference] ? "outdated" : "unmanaged";
}

async function reconcile(installation, request, retry = true) {
  const snapshot = await request("config/read", { includeLayers: true });
  if (!snapshot.config || !Array.isArray(snapshot.layers)) throw new Error("Missing Codex configuration");
  const row = config => config?.mcp_servers?.["codex-decision"];
  const effective = row(snapshot.config);
  const state = bindingState(effective, installation);
  if (state !== "outdated") return state;
  const index = snapshot.layers.findIndex(layer => layer.name?.type === "user" && layer.name.profile == null);
  if (index < 0 || snapshot.layers.slice(0, index).some(layer => row(layer.config)?.command != null))
    return "unmanaged";
  const user = snapshot.layers[index];
  const local = row(user?.config);
  if (local?.command !== effective.command || bindingState(local, installation) !== "outdated" ||
      !user.version || !user.name.file) return "unmanaged";
  const paths = installation.backend === "native" ? path.win32 : path.posix;
  const command = paths.join(paths.dirname(installation.decisionctl),
    installation.backend === "native" ? "decision-hook.exe" : "decision-hook");
  if (bindingState({ ...local, command }, installation) !== "current") throw new Error("Invalid Decision MCP target");
  // Codex owns this file. Its conditional, single-key write preserves other
  // servers, tool approvals, and edits made after we read the user layer.
  try {
    const written = await request("config/value/write", { keyPath: "mcp_servers.codex-decision.command",
      value: command, mergeStrategy: "replace", filePath: user.name.file, expectedVersion: user.version });
    if (written.status !== "ok" || written.overriddenMetadata) throw new Error("Decision MCP configuration changed");
  } catch (error) {
    if (retry) return reconcile(installation, request, false);
    throw error;
  }
  const verified = await request("config/read", { includeLayers: false });
  if (bindingState(row(verified.config), installation) !== "current") throw new Error("Decision MCP binding was not updated");
  return "updated";
}

async function syncMcpBinding(installation) {
  const wsl = installation.backend === "wsl";
  const args = [...(wsl ? ["-d", installation.distro, "-e", installation.codex] : []),
    "app-server", "--listen", "stdio://"];
  const child = spawn(wsl ? "wsl.exe" : installation.codex, args,
    { windowsHide: true, stdio: ["pipe", "pipe", "ignore"] });
  let sequence = 0, pending, ended = false, buffer = "";
  const failure = () => {
    ended = true;
    pending?.reject(new Error("Decision could not verify its Codex MCP binding"));
    pending = null;
  };
  child.once("error", failure);
  child.once("close", failure);
  child.stdout.on("error", failure);
  child.stdin.on("error", failure);
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", chunk => {
    if (ended) return;
    buffer += chunk;
    if (Buffer.byteLength(buffer) > 2_000_000) return failure();
    let newline;
    while ((newline = buffer.indexOf("\n")) !== -1) {
      let message;
      try { message = JSON.parse(buffer.slice(0, newline)); } catch { return failure(); }
      buffer = buffer.slice(newline + 1);
      if (pending && message.id === sequence) {
        if (message.error || !message.result) pending.reject(new Error("Codex declined the MCP configuration request"));
        else pending.resolve(message.result);
        pending = null;
      }
    }
  });
  const request = (method, params) => new Promise((resolve, reject) => {
    if (ended) return reject(new Error("Decision MCP configuration is unavailable"));
    pending = { resolve, reject };
    child.stdin.write(JSON.stringify({ id: ++sequence, method, params }) + "\n");
  });
  const timer = setTimeout(failure, 15_000);
  try {
    await request("initialize", { clientInfo: { name: "codex_decision_mcp_binding", version: installation.version } });
    child.stdin.write('{"method":"initialized","params":{}}\n');
    return await reconcile(installation, request);
  } finally {
    clearTimeout(timer);
    child.stdin.end();
    const kill = setTimeout(() => child.kill(), 1000);
    kill.unref();
    child.once("close", () => clearTimeout(kill));
  }
}

module.exports = { bindingState, reconcile, syncMcpBinding };
