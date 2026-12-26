"use strict";

const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");
const { runIntegration, activateIntegration, failureMessage } = require("../../vscode-control/integration");

function patchError(diagnostic, code = 1) {
  return Object.assign(new Error("synthetic child failure"), { code, stderr: `decisionctl: ${diagnostic}\n` });
}

function fixture(states = ["unpatched", "ready"]) {
  const controlRoot = "C:\\Users\\Fixture User\\.vscode\\extensions\\decision-$(`quoted`)";
  const localAppData = "C:\\Users\\Fixture User\\AppData\\Local";
  const host = { packageJSON: { version: "26.1007.21434" },
    extensionPath: "C:\\Users\\Fixture User\\.vscode\\extensions\\openai.chatgpt-26.1007.21434" };
  const binary = path.win32.join(controlRoot, "plugin", "hooks", "bin", "linux-x86_64", "decisionctl");
  const backup = path.win32.join(localAppData, "Codex", "codex-decision", "rollback", host.packageJSON.version);
  const calls = [];
  const created = [];
  const links = new Set();
  const missing = new Set([backup]);
  const io = {
    async lstat(filename) {
      if (missing.has(filename)) throw Object.assign(new Error("missing"), { code: "ENOENT" });
      return { isDirectory: () => filename !== binary, isFile: () => filename === binary,
        isSymbolicLink: () => links.has(filename) };
    },
    async mkdir(filename) { created.push(filename); missing.delete(filename); },
  };
  const options = { host, controlRoot, localAppData, platform: "win32", io,
    dataDirectory: "\\\\wsl.localhost\\Ubuntu\\home\\fixture\\.codex\\plugins\\data\\decision",
    async run(command, args, limits) {
      calls.push({ command, args, limits });
      assert.equal(command, "wsl.exe");
      assert.deepEqual(args.slice(0, 3), ["-d", "Ubuntu", "-e"]);
      if (args[3] === "wslpath") {
        assert.equal(args[4], "-u");
        return { stdout: `/mnt/${args[5][0].toLowerCase()}${args[5].slice(2).replaceAll("\\", "/")}\n` };
      }
      const next = states.shift();
      if (next instanceof Error) throw next;
      if (args[5] !== "status") return { stdout: `${args[5]} ready\n` };
      return { stdout: JSON.stringify({ status: next, version: host.packageJSON.version }) };
    } };
  return { options, calls, created, links, missing, backup,
    actions: () => calls.filter((call) => call.args[4] === "patch-webview").map((call) => call.args[5]) };
}

test("first integration installation applies only after pinned status and verifies the final host", async () => {
  const setup = fixture(["unpatched", "applied", "ready"]);
  const rollbackParent = path.win32.dirname(setup.backup);
  setup.missing.add(rollbackParent);
  const result = await runIntegration(setup.options);
  assert.deepEqual(result, { status: "ready", version: "26.1007.21434", changed: true, action: "apply" });
  assert.deepEqual(setup.actions(), ["status", "apply", "status"]);
  assert.deepEqual(setup.created, [rollbackParent], "the patcher owns the version backup directory");
  const invocation = setup.calls.find((call) => call.args[5] === "apply");
  assert.equal(invocation.args[7], "/mnt/c/Users/Fixture User/.vscode/extensions/decision-$(`quoted`)");
  assert.ok(invocation.args[3].endsWith("/plugin/hooks/bin/linux-x86_64/decisionctl"));
  assert.equal(invocation.limits.windowsHide, true);
});

test("managed outdated controls update while healthy controls and diagnostics do no patch writes", async () => {
  const outdated = fixture(["outdated", "updated", "ready"]);
  assert.equal((await runIntegration(outdated.options)).action, "update");
  assert.deepEqual(outdated.actions(), ["status", "update", "status"]);
  const ready = fixture(["ready"]);
  assert.equal((await runIntegration(ready.options)).changed, false);
  assert.deepEqual(ready.actions(), ["status"]);
  const diagnostic = fixture(["unpatched"]);
  assert.equal((await runIntegration({ ...diagnostic.options, repair: false })).status, "unpatched");
  assert.deepEqual(diagnostic.actions(), ["status"]);
});

test("native Windows patches with the native checker and literal Windows paths without WSL", async () => {
  const setup = fixture();
  const binary = path.win32.join(setup.options.controlRoot, "plugin", "hooks", "bin", "windows-x86_64", "decisionctl.exe");
  const originalStat = setup.options.io.lstat;
  setup.options.io.lstat = async (filename) => filename === binary
    ? { isDirectory: () => false, isFile: () => true, isSymbolicLink: () => false } : originalStat(filename);
  const marketplacePath = "C:\\Users\\Fixture User\\AppData\\Local\\Decision $(`literal`)\\marketplace.json";
  const states = ["unpatched", "applied", "ready"];
  const calls = [];
  const result = await runIntegration({ ...setup.options, backend: "native", distro: null,
    dataDirectory: "C:\\Users\\Fixture User\\.codex\\plugins\\data\\decision", marketplacePath,
    run: async (command, args, limits) => {
      calls.push({ command, args, limits });
      assert.equal(command, binary);
      assert.equal(limits.env.CODEX_DECISION_MARKETPLACE_PATH, marketplacePath);
      assert.equal(limits.windowsHide, true);
      const next = states.shift();
      return { stdout: args[1] === "status"
        ? JSON.stringify({ status: next, version: setup.options.host.packageJSON.version }) : "applied" };
    } });
  assert.equal(result.status, "ready");
  assert.equal(result.changed, true);
  assert.deepEqual(calls.map((call) => call.args[1]), ["status", "apply", "status"]);
  assert.deepEqual(calls[0].args, ["patch-webview", "status", "--root", setup.options.controlRoot,
    "--extension", setup.options.host.extensionPath, "--backup", setup.backup]);
});

test("unknown versions, changed hosts, and malformed checker output cannot trigger a mutation", async () => {
  for (const [diagnostic, message] of [
    ["unsupported Codex extension version; revalidate the composer patch", /unsupported Codex extension version/],
    ["unverified Codex image helper", /Restore the verified native Decision patch.*Repair Integration/],
    ["patched file changed: out/extension.js", /did not match the verified patch/],
  ]) {
    const setup = fixture([patchError(diagnostic)]);
    await assert.rejects(runIntegration(setup.options), message);
    assert.deepEqual(setup.actions(), ["status"]);
  }
  for (const stdout of ["garbage", "{}", '{"status":"ready","version":"another-version"}']) {
    const setup = fixture();
    const originalRun = setup.options.run;
    setup.options.run = async (...args) => args[1][5] === "status" ? { stdout } : originalRun(...args);
    await assert.rejects(runIntegration(setup.options), /invalid status/);
    assert.deepEqual(setup.actions(), []);
  }
  const incomplete = fixture(["unpatched", "applied", "outdated"]);
  await assert.rejects(runIntegration(incomplete.options), /did not pass verification/);
});

test("Remote WSL uses the Linux checker and a Linux rollback directory", async () => {
  const home = "/home/fixture";
  const controlRoot = `${home}/.vscode-server/extensions/decision`;
  const extensionPath = `${home}/.vscode-server/extensions/openai.chatgpt`;
  const binary = `${controlRoot}/plugin/hooks/bin/linux-x86_64/decisionctl`;
  const actions = [];
  const result = await runIntegration({
    platform: "linux", homeDirectory: home, controlRoot, backend: "linux",
    host: { extensionPath, packageJSON: { version: "26.1111.21308" } },
    io: { lstat: async filename => ({ isDirectory: () => filename !== binary,
      isFile: () => filename === binary, isSymbolicLink: () => false }) },
    run: async (command, args, options) => {
      assert.equal(command, binary);
      assert.equal(options.env.CODEX_DECISION_REMOTE_EXTENSION_HOST, "1");
      assert.deepEqual(args.slice(2), ["--root", controlRoot, "--extension", extensionPath,
        "--backup", `${home}/.local/state/codex-decision/rollback/26.1111.21308`]);
      actions.push(args[1]);
      return { stdout: JSON.stringify({ version: "26.1111.21308", status: actions.length === 1 ? "unpatched" : "ready" }) };
    },
  });
  assert.equal(result.changed, true);
  assert.deepEqual(actions, ["status", "apply", "status"]);
});

test("integration rejects drive D and linked patch or rollback ancestors", async () => {
  for (const changes of [{ controlRoot: "D:\\Tools\\Decision" }, { localAppData: "D:\\Users\\Fixture" },
    { host: { packageJSON: { version: "26.1007.21434" }, extensionPath: "D:\\extensions\\Codex" } }]) {
    const setup = fixture();
    await assert.rejects(runIntegration({ ...setup.options, ...changes }), /outside D:/);
    assert.deepEqual(setup.created, []);
    assert.deepEqual(setup.calls, []);
  }
  const setup = fixture();
  setup.links.add(path.win32.join(setup.options.localAppData, "Codex"));
  await assert.rejects(runIntegration(setup.options), /linked or invalid directory/);
  assert.deepEqual(setup.calls, []);
});

test("concurrent windows retry busy checks and accept only a verified completed patch", async () => {
  const busy = patchError("Decision patch is busy; retry later");
  const setup = fixture([busy, "ready"]);
  assert.equal((await runIntegration(setup.options)).changed, false);
  assert.deepEqual(setup.actions(), ["status", "status"]);
  const conflict = patchError("Codex asset already exists: webview/assets/decision-control.js");
  const concurrent = fixture(["unpatched", conflict, "ready"]);
  assert.equal((await runIntegration(concurrent.options)).status, "ready");
  assert.deepEqual(concurrent.actions(), ["status", "apply", "status"]);
  const foreign = fixture(["unpatched", conflict, patchError("patched file changed: out/extension.js")]);
  await assert.rejects(runIntegration(foreign.options), /did not match the verified patch/);
});

test("persistent patch contention remains retryable after the immediate retries", async () => {
  const busy = patchError("Decision patch is busy; retry later");
  const setup = fixture([busy, busy, busy, busy]);
  await assert.rejects(runIntegration(setup.options), (error) => {
    assert.equal(error.retryable, true);
    assert.equal(error.message, "Decision patch is busy; retry later");
    return true;
  });
  assert.deepEqual(setup.actions(), ["status", "status", "status", "status"]);
});

test("temporary patch process failures retry without forwarding process details", async () => {
  for (const duringConversion of [false, true]) {
    const setup = fixture();
    const originalRun = setup.options.run;
    setup.options.run = async (...args) => {
      if ((args[1][3] === "wslpath") === duringConversion) {
        throw Object.assign(new Error("private process details"), { code: "ETIMEDOUT", stderr: "private output" });
      }
      return originalRun(...args);
    };
    await assert.rejects(runIntegration(setup.options), (error) => {
      assert.equal(error.retryable, true);
      assert.match(error.message, duringConversion ? /WSL path conversion/ : /patch verification/);
      assert.doesNotMatch(failureMessage(error), /private/);
      return true;
    });
    assert.deepEqual(setup.actions(), []);
  }
});

function extensionFixture(setup, bootstrap, globalState, options = {}) {
  const commands = new Map();
  const notifications = [];
  const log = [];
  const executed = [];
  const listeners = {};
  const settings = { autoRepairIntegration: options.autoRepairIntegration ?? true };
  const context = { extensionUri: { fsPath: setup.options.controlRoot }, subscriptions: [], globalState };
  const vscode = {
    window: {
      createOutputChannel: () => ({ appendLine: options.appendLine || ((line) => log.push(line)), show: () => {}, dispose() {} }),
      showInformationMessage: async (...args) => { notifications.push(args); },
      showWarningMessage: async (...args) => { notifications.push(args); },
    },
    commands: {
      registerCommand: (name, action) => { commands.set(name, action); return { dispose() {} }; },
      executeCommand: async (name) => { executed.push(name); },
    },
    extensions: { getExtension: () => setup.options.host,
      onDidChange: (listener) => { listeners.extensions = listener; return { dispose() {} }; } },
    workspace: {
      getConfiguration: () => ({ get: (name, fallback) => settings[name] ?? fallback }),
      onDidChangeConfiguration: (listener) => { listeners.config = listener; return { dispose() {} }; },
    },
  };
  options.configureVscode?.(vscode);
  const integration = activateIntegration(vscode, context, { ...setup.options, ready: bootstrap,
    dataDirectory: () => setup.options.dataDirectory, checkTrust: async () => "trusted", ...options });
  return { integration, commands, notifications, log, executed, listeners, settings, vscode,
    dispose() { for (const entry of context.subscriptions.reverse()) entry.dispose(); } };
}

test("a verified UI patch reports modified hook trust and preserves panel repair until reviewed", async () => {
  const setup = fixture(["unpatched", "applied", "ready", "ready", "ready", "ready", "ready"]);
  let trust = "modified";
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready" }), undefined,
    { checkTrust: async () => trust, retryDelaysMs: [5] });
  try {
    const repaired = await extension.integration.inspect(true, false);
    assert.equal(repaired.status, "hook-review");
    assert.equal(repaired.patchStatus, "ready");
    assert.equal(repaired.hookTrust, "modified");
    assert.match(extension.integration.integrationFault, /modified.*\/hooks/);
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.match(extension.notifications[0][0], /Reload VS Code.*modified.*\/hooks/);
    assert.deepEqual(extension.notifications[0].slice(1), ["Reload Window"]);
    const checked = await extension.commands.get("codexDecision.checkIntegration")();
    assert.equal(checked.status, "hook-review");
    assert.equal(extension.notifications.length, 2);
    await extension.integration.inspect(true, false);
    assert.equal(extension.notifications.length, 2);
    assert.doesNotMatch(extension.log.join("\n"), /integration ready|retry the temporary/i);
    assert.deepEqual(setup.actions(), ["status", "apply", "status", "status", "status"]);
    trust = "trusted";
    assert.equal((await extension.commands.get("codexDecision.checkIntegration")()).status, "ready");
    assert.equal(extension.integration.integrationFault, null);
    assert.match(extension.notifications.at(-1)[0], /UI patch is verified.*PostToolUse is trusted and enabled/);
    trust = "unavailable";
    assert.equal((await extension.commands.get("codexDecision.checkIntegration")()).status, "trust-unverified");
    assert.match(extension.notifications.at(-1)[0], /could not verify PostToolUse/);
  } finally { extension.dispose(); }
});

test("a previously observed missing patch offers one reload only for the repaired host", async () => {
  for (const replaceHost of [false, true]) {
    const setup = fixture(["unpatched", "ready", "ready"]);
    const extension = extensionFixture(setup);
    try {
      await extension.commands.get("codexDecision.checkIntegration")();
      assert.deepEqual(extension.notifications[0].slice(1), ["Repair Integration"]);
      if (replaceHost) setup.options.host.extensionPath += "-replacement";
      await extension.integration.inspect(true, false);
      await extension.integration.inspect(true, false);
      const reloads = extension.notifications.filter(([, action]) => action === "Reload Window");
      assert.equal(reloads.length, replaceHost ? 0 : 1);
      assert.deepEqual(setup.actions(), ["status", "status", "status"]);
    } finally { extension.dispose(); }
  }
});

test("inconclusive hook checks and temporary MCP failures recover silently", async () => {
  for (const temporary of ["unknown", "unavailable", "mcp"]) {
    let checks = 0;
    let bindings = 0;
    const setup = fixture(["ready", "ready"]);
    const extension = extensionFixture(setup, { pluginRoot: "/installed", decisionctl: "/ctl", codex: "/codex" }, undefined, {
      retryDelaysMs: [5],
      checkTrust: async () => ++checks === 1 && temporary !== "mcp" ? temporary : "trusted",
      syncMcp: async () => { if (++bindings === 1 && temporary === "mcp") throw new Error("temporarily busy"); },
    });
    try {
      assert.equal((await extension.integration.inspect(true, false)).status, "retrying");
      await waitFor(() => checks === 2);
      assert.equal(bindings, 2);
      assert.equal(extension.integration.integrationFault, null);
      assert.deepEqual(extension.notifications, []);
    } finally { extension.dispose(); }
  }
});

test("confirmed hook problems clear after approval or switching workspace", async () => {
  for (const changeWorkspace of [false, true]) {
    let checks = 0;
    let foldersChanged;
    const setup = fixture(["ready"]);
    const extension = extensionFixture(setup, { status: "ready" }, undefined, {
      trustRecheckMs: 20,
      checkTrust: async () => ++checks === 1 ? "disabled" : "trusted",
      configureVscode(vscode) {
        vscode.workspace.workspaceFolders = [{ uri: { fsPath: "/first" } }];
        vscode.workspace.onDidChangeWorkspaceFolders = handler => { foldersChanged = handler; return { dispose() {} }; };
      },
    });
    try {
      assert.equal((await extension.integration.inspect(true, false)).status, "hook-review");
      assert.match(extension.integration.integrationFault, /disabled.*\/hooks/);
      if (changeWorkspace) {
        extension.vscode.workspace.workspaceFolders = [{ uri: { fsPath: "/second" } }];
        foldersChanged();
      } else {
        await waitFor(() => checks === 2);
      }
      assert.equal(extension.integration.integrationFault, null);
      assert.deepEqual(extension.notifications, []);
      assert.deepEqual(setup.actions(), ["status"]);
    } finally { extension.dispose(); }
  }
});

test("activation waits for bundled plugin installation and restores the panel through a public command", async () => {
  const setup = fixture(["unpatched", "applied", "ready", "ready"]);
  let release;
  const bootstrap = new Promise((resolve) => { release = resolve; });
  const extension = extensionFixture(setup, bootstrap);
  try {
    const pending = extension.integration.inspect(true, false);
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(setup.calls, [], "the patch cannot race plugin installation");
    release({ distro: "Ubuntu" });
    assert.equal((await pending).changed, true);
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.match(extension.notifications[0][0], /Reload VS Code/);
    await extension.commands.get("codexDecision.checkIntegration")();
    assert.match(extension.notifications[1][0], /is verified/);
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"], "polls must not repeatedly steal focus");
  } finally { extension.dispose(); }
});

test("no selected workspace defers hook trust without a startup warning", async () => {
  const setup = fixture(["ready", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready" }), undefined,
    { checkTrust: async () => "no-workspace" });
  try {
    const automatic = await extension.integration.inspect(true, false);
    assert.equal(automatic.status, "ready");
    assert.equal(automatic.hookTrust, "no-workspace");
    assert.equal(extension.notifications.length, 0);
    assert.match(extension.log.at(-1), /no workspace folder is selected/);
    await extension.commands.get("codexDecision.checkIntegration")();
    assert.match(extension.notifications.at(-1)[0], /trust has not been checked/);
  } finally { extension.dispose(); }
});

async function completesWithoutDismissal(operation) {
  let timer;
  try {
    return await Promise.race([operation, new Promise((_resolve, reject) => {
      timer = setTimeout(() => reject(new Error("Integration waited for notification dismissal")), 500);
    })]);
  } finally { clearTimeout(timer); }
}

test("unanswered reload and status notifications do not hold the integration task open", async () => {
  const setup = fixture(["unpatched", "applied", "ready", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready", distro: "Ubuntu" }));
  extension.vscode.window.showInformationMessage = (...args) => {
    extension.notifications.push(args);
    return new Promise(() => {});
  };
  try {
    assert.equal((await completesWithoutDismissal(extension.integration.inspect(true, false))).changed, true);
    assert.equal((await completesWithoutDismissal(extension.commands.get("codexDecision.checkIntegration")())).status, "ready");
    assert.equal(extension.notifications.length, 2);
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.deepEqual(setup.actions(), ["status", "apply", "status", "status"]);
  } finally { extension.dispose(); }
});

test("an unanswered error notification permits a manual bootstrap retry", async () => {
  const setup = fixture(["ready"]);
  let corrected = false;
  const extension = extensionFixture(setup, async () => {
    if (!corrected) throw new Error("Decision bootstrap needs corrected settings");
    return { status: "ready", distro: "Ubuntu" };
  });
  const pendingNotification = (...args) => {
    extension.notifications.push(args);
    return new Promise(() => {});
  };
  extension.vscode.window.showWarningMessage = pendingNotification;
  extension.vscode.window.showInformationMessage = pendingNotification;
  try {
    assert.equal((await completesWithoutDismissal(extension.integration.inspect(true, false))).status, "failed");
    corrected = true;
    assert.equal((await completesWithoutDismissal(extension.commands.get("codexDecision.repairIntegration")())).status, "ready");
    assert.equal(extension.notifications.length, 2);
    assert.deepEqual(setup.actions(), ["status"]);
  } finally { extension.dispose(); }
});

test("the reload notification still runs its optional action after verification completes", async () => {
  const setup = fixture(["unpatched", "applied", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve());
  let choose;
  extension.vscode.window.showInformationMessage = () => new Promise((resolve) => { choose = resolve; });
  try {
    assert.equal((await completesWithoutDismissal(extension.integration.inspect(true, false))).status, "ready");
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    choose("Reload Window");
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision", "workbench.action.reloadWindow"]);
  } finally { extension.dispose(); }
});

test("a bundled plugin upgrade restores a hidden panel once when the Codex patch is already healthy", async () => {
  const setup = fixture(["ready", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve({ status: "installed", distro: "Ubuntu" }));
  try {
    await extension.integration.inspect(true, false);
    await extension.integration.inspect(true, false);
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.deepEqual(extension.notifications, [], "a healthy patch does not require another reload");
    assert.deepEqual(setup.actions(), ["status", "status"]);
  } finally { extension.dispose(); }
});

function panelMigrationState(version) {
  let stored = version;
  const updates = [];
  return { updates,
    get: () => stored,
    async update(key, value) { updates.push({ key, value }); stored = value; },
  };
}

test("an already deployed hook and patch restore the hidden panel once per control version", async () => {
  const controlVersion = require("../../vscode-control/package.json").version;
  for (const previous of [undefined, "0.0.0"]) {
    const state = panelMigrationState(previous);
    const setup = fixture(["ready", "ready"]);
    const extension = extensionFixture(setup, Promise.resolve({ status: "ready", distro: "Ubuntu" }), state);
    try {
      await extension.integration.inspect(true, false);
      await extension.integration.inspect(true, false);
      assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
      assert.equal(state.updates.length, 1);
      assert.equal(state.updates[0].value, controlVersion);
      assert.deepEqual(setup.actions(), ["status", "status"], "a panel migration must not rewrite the verified patch");
    } finally { extension.dispose(); }
    const reloaded = extensionFixture(fixture(["ready", "ready", "ready", "ready"]),
      Promise.resolve({ status: "ready", distro: "Ubuntu" }), state);
    try {
      await reloaded.integration.inspect(true, false);
      await reloaded.integration.inspect(true, false);
      assert.deepEqual(reloaded.executed, [], "reloads of the migrated version must preserve the user's focus");
      await reloaded.commands.get("codexDecision.repairIntegration")();
      await reloaded.commands.get("codexDecision.repairIntegration")();
      assert.deepEqual(reloaded.executed, ["codexDecision.showLatestDecision", "codexDecision.showLatestDecision"],
        "manual repair must reopen a panel the user hid after an earlier repair");
      assert.equal(state.updates.length, 1);
    } finally { reloaded.dispose(); }
  }
});

test("the panel migration is saved only after the public focus command succeeds", async () => {
  const state = panelMigrationState();
  const setup = fixture(["ready", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready", distro: "Ubuntu" }), state);
  const execute = extension.vscode.commands.executeCommand;
  extension.vscode.commands.executeCommand = async () => { throw new Error("view unavailable"); };
  try {
    const verified = await extension.integration.inspect(true, false);
    assert.equal(verified.status, "ready");
    assert.equal(verified.panelRecoveryFailed, true);
    assert.deepEqual(state.updates, []);
    extension.vscode.commands.executeCommand = execute;
    assert.equal((await extension.integration.inspect(true, false)).status, "ready");
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.equal(state.updates.length, 1);
  } finally { extension.dispose(); }
});

test("an unavailable diagnostics channel cannot undo a verified patch or suppress its reload notice", async () => {
  const setup = fixture(["unpatched", "applied", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve({ status: "installed", distro: "Ubuntu" }),
    undefined, { appendLine() { throw new Error("unavailable private synthetic output channel"); } });
  try {
    const verified = await extension.commands.get("codexDecision.repairIntegration")();
    assert.equal(verified.status, "ready");
    assert.equal(verified.changed, true);
    assert.deepEqual(setup.actions(), ["status", "apply", "status"]);
    assert.match(extension.notifications[0][0], /Reload VS Code/);
  } finally { extension.dispose(); }
});

test("contexts without persistent state do not repeatedly focus a healthy panel automatically", async () => {
  for (let reload = 0; reload < 2; reload += 1) {
    const extension = extensionFixture(fixture(["ready", "ready"]), Promise.resolve({ status: "ready", distro: "Ubuntu" }));
    try {
      await extension.integration.inspect(true, false);
      await extension.integration.inspect(true, false);
      assert.deepEqual(extension.executed, []);
    } finally { extension.dispose(); }
  }
});

test("corrected configuration and manual repair retry a failed bootstrap without a window reload", async () => {
  const setup = fixture(["ready", "ready"]);
  let corrected = false;
  let installations = 0;
  const extension = extensionFixture(setup, async () => {
    installations += 1;
    if (!corrected) throw new Error("Decision dataDirectory does not match the active Codex plugin");
    return { status: "ready", distro: "Ubuntu" };
  });
  try {
    assert.equal((await extension.integration.inspect(true, false)).status, "failed");
    assert.deepEqual(setup.calls, []);
    corrected = true;
    extension.listeners.config({ affectsConfiguration: () => true });
    const deadline = Date.now() + 2000;
    while (!setup.actions().length && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    assert.deepEqual(setup.actions(), ["status"]);
    assert.equal(installations, 2, "a corrected setting must start a new installation check");
    assert.equal((await extension.commands.get("codexDecision.repairIntegration")()).status, "ready");
    assert.equal(installations, 3, "manual repair must use current settings");
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
    assert.equal(extension.notifications.length, 2, "one initial failure and one recovered manual status");
  } finally { extension.dispose(); }
});

async function waitFor(check) {
  const deadline = Date.now() + 1000;
  while (!check() && Date.now() < deadline) await new Promise((resolve) => setTimeout(resolve, 5));
  assert.ok(check(), "the scheduled integration check did not complete");
}

test("temporary installation failures recover automatically with a bounded retry budget", async () => {
  for (const persistent of [false, true]) {
    const setup = fixture(["ready"]);
    let attempts = 0;
    const extension = extensionFixture(setup, async () => {
      attempts += 1;
      if (persistent || attempts < 3) throw Object.assign(new Error("temporary file or process access failure"), { retryable: true });
      return { status: "ready", distro: "Ubuntu" };
    }, undefined, { retryDelaysMs: [5, 5] });
    try {
      assert.equal((await extension.integration.inspect(true, false)).status, "retrying");
      await waitFor(() => persistent ? extension.notifications.length === 1 : setup.actions().length === 1);
      assert.equal(attempts, 3);
      assert.equal(extension.notifications.length, persistent ? 1 : 0);
      assert.deepEqual(setup.actions(), persistent ? [] : ["status"]);
      await new Promise((resolve) => setTimeout(resolve, 25));
      assert.equal(attempts, 3, "retries must stop after success or exhaustion");
    } finally { extension.dispose(); }
  }
});

test("configuration changes debounce pending retries before checking the new settings", async () => {
  for (const retryable of [false, true]) {
    const setup = fixture();
    let attempts = 0;
    const extension = extensionFixture(setup, async () => {
      attempts += 1;
      throw Object.assign(new Error("installation unavailable"), { retryable });
    }, undefined, { retryDelaysMs: [10] });
    try {
      assert.equal((await extension.integration.inspect(true, false)).status, retryable ? "retrying" : "failed");
      extension.settings.autoRepairIntegration = false;
      extension.listeners.config({ affectsConfiguration: () => true });
      await new Promise((resolve) => setTimeout(resolve, 30));
      assert.equal(attempts, 1);
      assert.deepEqual(setup.actions(), []);
      assert.equal(extension.notifications.length, retryable ? 0 : 1);
    } finally { extension.dispose(); }
  }
});

test("disposing the extension cancels a pending temporary installation retry", async () => {
  const setup = fixture();
  let attempts = 0;
  const extension = extensionFixture(setup, async () => {
    attempts += 1;
    throw Object.assign(new Error("installation unavailable"), { retryable: true });
  }, undefined, { retryDelaysMs: [10] });
  assert.equal((await extension.integration.inspect(true, false)).status, "retrying");
  extension.dispose();
  await new Promise((resolve) => setTimeout(resolve, 30));
  assert.equal(attempts, 1);
});

test("concurrent manual checks serialize their bootstrap factories", async () => {
  const setup = fixture(["ready", "ready", "ready"]);
  let active = 0;
  let maximum = 0;
  const extension = extensionFixture(setup, async () => {
    active += 1;
    maximum = Math.max(maximum, active);
    await new Promise((resolve) => setTimeout(resolve, 10));
    active -= 1;
    return { status: "ready", distro: "Ubuntu" };
  });
  try {
    await Promise.all(Array.from({ length: 3 }, () => extension.integration.inspect(true, true)));
    assert.equal(maximum, 1);
    assert.deepEqual(setup.actions(), ["status", "status", "status"]);
    assert.deepEqual(extension.executed, Array(3).fill("codexDecision.showLatestDecision"));
  } finally { extension.dispose(); }
});

test("Codex extension changes repair the new selected installation after the initial check", async () => {
  const setup = fixture(["ready", "unpatched", "applied", "ready"]);
  const extension = extensionFixture(setup, Promise.resolve());
  try {
    await extension.integration.inspect(true, false);
    setup.options.host.packageJSON.version = "26.1008.12345";
    setup.options.host.extensionPath = "C:\\Users\\Fixture User\\.vscode\\extensions\\openai.chatgpt-26.1008.12345";
    extension.listeners.extensions();
    const deadline = Date.now() + 2000;
    while (setup.actions().length < 4 && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    assert.deepEqual(setup.actions(), ["status", "status", "apply", "status"]);
    const update = setup.calls.find((call) => call.args[5] === "apply");
    assert.ok(update.args[9].endsWith("openai.chatgpt-26.1008.12345"));
    assert.ok(update.args[11].endsWith("/rollback/26.1008.12345"));
    assert.deepEqual(extension.executed, ["codexDecision.showLatestDecision"]);
  } finally { extension.dispose(); }
});

test("a host replaced during bootstrap repeats the same command against the selected host", async () => {
  const setup = fixture(["unpatched"]);
  const hosts = [];
  const extension = extensionFixture(setup, async () => {
    hosts.push(setup.options.host.extensionPath);
    if (hosts.length === 1) {
      setup.options.host = { extensionPath: hosts[0] + "-replacement", packageJSON: { version: "26.1007.21434" } };
    }
    return { status: "ready", distro: "Ubuntu" };
  });
  try {
    extension.settings.autoRepairIntegration = false;
    assert.equal((await extension.commands.get("codexDecision.checkIntegration")()).status, "unpatched");
    assert.equal(hosts.length, 2);
    assert.deepEqual(setup.actions(), ["status"]);
    assert.ok(setup.calls.find(call => call.args[5] === "status").args[9].endsWith("-replacement"));
  } finally { extension.dispose(); }
});

test("startup and in-place file events recheck quietly until the patch verifier observes a repair", async () => {
  const conflict = patchError("Codex asset already exists: webview/assets/decision-control.js");
  const setup = fixture(["ready", "ready", "unpatched", conflict, "ready", "ready", "outdated", "updated", "ready"]);
  setup.options.host.extensionUri = setup.options.host.extensionPath;
  const watchers = [];
  let installs = 0;
  const extension = extensionFixture(setup, () => { installs += 1; }, undefined, {
    checkTrust: async () => "modified",
    configureVscode(vscode) {
      vscode.Uri = { joinPath: (base, ...parts) => path.win32.join(base, ...parts) };
      vscode.RelativePattern = class { constructor(base, pattern) { Object.assign(this, { base, pattern }); } };
      vscode.workspace.createFileSystemWatcher = pattern => {
        const watcher = { pattern, onDidChange(fn) { this.change = fn; }, onDidCreate(fn) { this.create = fn; },
          onDidDelete(fn) { this.remove = fn; },
          dispose() { this.disposed = true; } };
        watchers.push(watcher);
        return watcher;
      };
    },
  });
  try {
    const hostWatcher = watchers.find(watcher => watcher.pattern.pattern === "extension.js");
    const assets = path.win32.join(setup.options.host.extensionUri, "webview", "assets");
    const chunkWatcher = watchers.find(watcher => watcher.pattern.base === path.win32.join(assets, "async"));
    assert.equal(chunkWatcher.pattern.pattern, "{*.js,*.mjs}");
    assert.ok(watchers.some(watcher => watcher.pattern.base === assets &&
      watcher.pattern.pattern === "{*.js,*.mjs,decision-icon.png}"));
    hostWatcher.create();
    await waitFor(() => extension.integration.integrationFault);
    assert.match(extension.integration.integrationFault, /modified.*\/hooks/);
    assert.deepEqual(extension.notifications, [], "a ready patch discovered at startup needs no reload");
    hostWatcher.remove();
    hostWatcher.change();
    await waitFor(() => setup.actions().length === 2);
    assert.deepEqual(extension.notifications, [], "repeated events on verified files are silent");
    hostWatcher.change();
    await waitFor(() => extension.notifications.length === 1);
    assert.deepEqual(extension.notifications[0].slice(1), ["Reload Window"],
      "this window must reload a patch another window already repaired");
    assert.equal(installs, 3);
    hostWatcher.change();
    await waitFor(() => setup.actions().length === 6);
    assert.equal(extension.notifications.length, 1, "offer a reload only once for external changes");
    chunkWatcher.remove();
    chunkWatcher.create();
    chunkWatcher.change();
    await waitFor(() => extension.notifications.length === 2);
    assert.deepEqual(setup.actions(), ["status", "status", "status", "apply", "status", "status", "status", "update", "status"]);
    setup.options.host.extensionUri += "-new";
    extension.listeners.extensions();
    assert.ok(hostWatcher.disposed);
    assert.ok(chunkWatcher.disposed);
    assert.equal(watchers.filter(watcher => !watcher.disposed).length, 5);
    extension.settings.autoRepairIntegration = false;
    extension.listeners.config({ affectsConfiguration: () => true });
    assert.ok(watchers.every(watcher => watcher.disposed));
    await waitFor(() => installs === 6);
    hostWatcher.change();
    await new Promise(resolve => setTimeout(resolve, 550));
    assert.equal(installs, 6, "a queued event from a disposed watcher must not schedule bootstrap");
  } finally { extension.dispose(); }
  assert.ok(watchers.every(watcher => watcher.disposed));
});

test("MCP reconciliation uses the verified install and reports failures alongside patch health", async () => {
  for (const fail of [false, true]) {
    const setup = fixture(["unpatched", "applied", "ready"]);
    const install = { status: "ready", distro: "Ubuntu", pluginRoot: "/installed",
      decisionctl: "/installed/decisionctl", codex: "/codex" };
    let syncs = 0;
    const extension = extensionFixture(setup, async () => install, undefined, { syncMcp: async result => {
      assert.equal(result, install);
      assert.deepEqual(setup.actions(), []);
      syncs += 1;
      if (fail) throw new Error("private diagnostic");
      return "updated";
    }, retryDelaysMs: [] });
    try {
      const result = await extension.integration.inspect(true, false);
      assert.equal(syncs, 1);
      assert.equal(result.mcpBinding, fail ? "failed" : "updated");
      assert.equal(result.status, fail ? "mcp-repair" : "ready");
      assert.equal(result.patchStatus, "ready");
      assert.doesNotMatch(extension.log.join(" "), /private diagnostic/);
    } finally { extension.dispose(); }
  }
});

test("changing Codex's WSL runtime setting reruns installation and selects the new checker", async () => {
  const setup = fixture(["ready"]);
  const nativeBinary = path.win32.join(setup.options.controlRoot, "plugin", "hooks", "bin", "windows-x86_64", "decisionctl.exe");
  const originalStat = setup.options.io.lstat;
  setup.options.io.lstat = async (filename) => filename === nativeBinary
    ? { isDirectory: () => false, isFile: () => true, isSymbolicLink: () => false } : originalStat(filename);
  const originalRun = setup.options.run;
  let nativeChecks = 0;
  setup.options.run = async (command, args, limits) => {
    if (command !== nativeBinary) return originalRun(command, args, limits);
    assert.deepEqual(args.slice(0, 2), ["patch-webview", "status"]);
    nativeChecks += 1;
    return { stdout: JSON.stringify({ status: "ready", version: setup.options.host.packageJSON.version }) };
  };
  let useWsl = true;
  let installations = 0;
  const extension = extensionFixture(setup, async () => {
    installations += 1;
    if (!useWsl) setup.options.dataDirectory = "C:\\Users\\Fixture User\\.codex\\plugins\\data\\decision";
    return { status: "ready", backend: useWsl ? "wsl" : "native", distro: useWsl ? "Ubuntu" : null };
  });
  try {
    assert.equal((await extension.integration.inspect(true, false)).status, "ready");
    assert.equal(installations, 1);
    useWsl = false;
    extension.listeners.config({ affectsConfiguration: (key) => key === "chatgpt.runCodexInWindowsSubsystemForLinux" });
    await waitFor(() => nativeChecks === 1);
    assert.equal(installations, 2, "runtime changes must rerun the installation factory");
    assert.deepEqual(setup.actions(), ["status"], "the new runtime must not reuse the WSL checker");
    assert.deepEqual(extension.notifications, []);
  } finally { extension.dispose(); }
});

test("manual check bootstraps once, uses verified runtime data, and only probes the patch", async () => {
  const setup = fixture(["unpatched"]);
  setup.options.dataDirectory = "\\\\wsl.localhost\\StaleDistro\\home\\fixture\\.codex\\data";
  const state = panelMigrationState();
  let bootstraps = 0;
  const extension = extensionFixture(setup, async () => {
    bootstraps += 1;
    return { status: "installed", backend: "wsl", distro: "Ubuntu",
      dataDirectory: "\\\\wsl.localhost\\Ubuntu\\home\\fixture\\.codex\\data" };
  }, state);
  extension.settings.autoRepairIntegration = false;
  try {
    const result = await extension.commands.get("codexDecision.checkIntegration")();
    assert.equal(result.status, "unpatched");
    assert.equal(bootstraps, 1);
    assert.deepEqual(setup.actions(), ["status"]);
    assert.ok(setup.calls.every(({ args }) => args[1] === "Ubuntu"));
    assert.deepEqual(extension.executed, []);
    assert.deepEqual(state.updates, []);
    assert.match(extension.notifications[0][0], /Bundled hook installed/);
  } finally { extension.dispose(); }
});

test("disabling automatic UI repair keeps hook and MCP updates, runtime switches and manual commands", async () => {
  const setup = fixture(["unpatched", "applied", "ready"]);
  let installs = 0;
  const bindings = [];
  let distro = "Ubuntu";
  const extension = extensionFixture(setup, async () => {
    if (++installs === 1) throw Object.assign(new Error("temporary install failure"), { retryable: true });
    return { status: "installed", distro, pluginRoot: "/installed", decisionctl: "/installed/decisionctl", codex: "/codex" };
  }, undefined, { autoRepairIntegration: false, retryDelaysMs: [5],
    syncMcp: async install => { bindings.push(install.distro); return "current"; } });
  try {
    await waitFor(() => bindings.length === 1);
    assert.equal(installs, 2, "startup retries temporary hook installer failures while UI repair is disabled");
    distro = "Debian";
    extension.listeners.config({ affectsConfiguration: key => key === "chatgpt.runCodexInWindowsSubsystemForLinux" });
    await waitFor(() => bindings.length === 2);
    assert.deepEqual(bindings, ["Ubuntu", "Debian"]);
    assert.deepEqual(setup.calls, []);
    assert.deepEqual(extension.executed, []);
    assert.deepEqual(extension.notifications, []);
    distro = "Ubuntu";
    assert.equal((await extension.commands.get("codexDecision.repairIntegration")()).status, "ready");
    assert.deepEqual(setup.actions(), ["status", "apply", "status"]);
  } finally { extension.dispose(); }
});

test("fresh installs can use the bootstrap distribution without a configured WSL data path", async () => {
  const setup = fixture(["ready"]);
  assert.equal((await runIntegration({ ...setup.options, dataDirectory: "", distro: "Ubuntu" })).status, "ready");
  await assert.rejects(runIntegration({ ...setup.options, dataDirectory: "", distro: "Ubuntu;bad" }), /WSL distribution/);
  assert.deepEqual(await runIntegration({ ...setup.options, platform: "darwin" }), { status: "unsupported-platform" });
  const dotted = fixture(["ready"]);
  const run = dotted.options.run;
  assert.equal((await runIntegration({ ...dotted.options, dataDirectory: "", distro: "Ubuntu-24.04",
    run: (command, args, limits) => {
      assert.equal(args[1], "Ubuntu-24.04");
      return run(command, [args[0], "Ubuntu", ...args.slice(2)], limits);
    } })).status, "ready");
});

test("the installed marketplace reaches the patcher as a literal scoped environment argument", async () => {
  const setup = fixture(["ready"]);
  const originalRun = setup.options.run;
  const marketplacePath = "/home/fixture/.local/share/Decision $(`literal`)/.agents/plugins/marketplace.json";
  const scoped = [];
  setup.options.run = (command, args, limits) => {
    if (args[3] === "env") {
      scoped.push(args);
      assert.equal(args[4], `CODEX_DECISION_MARKETPLACE_PATH=${marketplacePath}`);
      assert.ok(args[5].endsWith("/plugin/hooks/bin/linux-x86_64/decisionctl"));
      return originalRun(command, [...args.slice(0, 3), ...args.slice(5)], limits);
    }
    return originalRun(command, args, limits);
  };
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready", distro: "Ubuntu", marketplacePath }));
  try {
    assert.equal((await extension.integration.inspect(true, false)).status, "ready");
    assert.equal(scoped.length, 1);
  } finally { extension.dispose(); }
  for (const invalid of ["relative.json", "/home/fixture/../other.json", "/home/fixture/marketplace\n.json"]) {
    const unsafe = fixture();
    await assert.rejects(runIntegration({ ...unsafe.options, marketplacePath: invalid }), /marketplace path is invalid/);
    assert.deepEqual(unsafe.calls, []);
    assert.deepEqual(unsafe.created, []);
  }
});

test("a superseded running control quietly defers to the installed version and offers reload on manual checks", async () => {
  const setup = fixture([]);
  const releases = [];
  const state = panelMigrationState();
  const installed = "1000.0.0";
  const extension = extensionFixture(setup, async () => { throw new Error("Installed Decision hook is newer than this VSIX"); },
    state, { installedControlVersion: async () => installed, checkCompatibleRelease: version => releases.push(version) });
  try {
    await waitFor(() => extension.log.some(line => line.includes(`Decision ${installed} is installed`)));
    assert.deepEqual(extension.notifications, []);
    assert.deepEqual(extension.executed, []);
    extension.vscode.window.showInformationMessage = async (...args) => { extension.notifications.push(args); return "Reload Window"; };
    for (const command of ["checkIntegration", "repairIntegration"]) {
      const result = await extension.commands.get(`codexDecision.${command}`)();
      assert.equal(result.status, "reload-needed");
      assert.match(result.message, /Reload this window/);
      assert.deepEqual(extension.notifications.at(-1), [result.message, "Reload Window"]);
    }
    assert.deepEqual(extension.executed, ["workbench.action.reloadWindow", "workbench.action.reloadWindow"]);
    assert.deepEqual(releases, []);
    assert.deepEqual(setup.calls, []);
    assert.deepEqual(state.updates, []);
    assert.doesNotMatch(extension.log.join("\n"), /integration unavailable|retry the temporary/i);
  } finally { extension.dispose(); }
});

test("a newer hook with no known pending control requests update recovery and never patches the host", async () => {
  const current = require("../../vscode-control/package.json").version;
  for (const installedControlVersion of [() => current, async () => { throw new Error("private registry details"); }]) {
    const setup = fixture([]);
    const releases = [];
    const extension = extensionFixture(setup, async () => { throw new Error("Installed Decision hook is newer than this VSIX"); },
      undefined, { installedControlVersion, checkCompatibleRelease: version => releases.push(version) });
    try {
      assert.equal((await extension.integration.inspect(true, false)).status, "update-needed");
      assert.deepEqual(releases, [setup.options.host.packageJSON.version]);
      assert.deepEqual(extension.notifications, []);
      extension.vscode.window.showWarningMessage = async (...args) => { extension.notifications.push(args); return "Check for Updates"; };
      const result = await extension.commands.get("codexDecision.repairIntegration")();
      assert.equal(result.status, "update-needed");
      assert.match(result.message, /matching VSIX/);
      assert.deepEqual(extension.notifications, [[result.message, "Check for Updates"]]);
      assert.deepEqual(extension.executed, ["codexDecision.checkForUpdates"]);
      assert.deepEqual(releases, [setup.options.host.packageJSON.version]);
      assert.deepEqual(setup.calls, []);
      assert.doesNotMatch(extension.log.join("\n"), /private registry details|retry the temporary/i);
    } finally { extension.dispose(); }
  }
});

test("diagnostics expose bounded errors without child process output or private environment", async () => {
  const error = Object.assign(patchError("unsupported Codex extension version; revalidate the composer patch"),
    { stdout: "synthetic-value", env: { FIXTURE: "synthetic-env" } });
  const setup = fixture([error, error]);
  const releases = [];
  const extension = extensionFixture(setup, Promise.resolve(), undefined, {
    checkCompatibleRelease: async version => { releases.push(version); },
  });
  try {
    assert.equal((await extension.integration.inspect(true, false)).status, "hook-only");
    await extension.integration.inspect(true, false);
    assert.equal(extension.notifications.length, 0, "unreviewed UI assets do not interrupt startup");
    assert.doesNotMatch(JSON.stringify(extension.log), /synthetic/);
    assert.deepEqual(setup.actions(), ["status", "status"]);
    assert.deepEqual(releases, [setup.options.host.packageJSON.version, setup.options.host.packageJSON.version]);
  } finally { extension.dispose(); }
});

test("unrecognized checker failures report the phase without retaining child details", async () => {
  const setup = fixture(["unpatched", patchError("synthetic process error from the test fixture")]);
  const extension = extensionFixture(setup, Promise.resolve());
  try {
    const result = await extension.integration.inspect(true, false);
    assert.equal(result.status, "failed");
    assert.match(result.message, /Decision patch apply failed/);
    assert.doesNotMatch(JSON.stringify([result, extension.log, extension.notifications]), /synthetic/);
    assert.deepEqual(setup.actions(), ["status", "apply"]);
  } finally { extension.dispose(); }
});

test("filesystem diagnostics give actionable fixed text instead of reporting local paths", () => {
  const error = Object.assign(new Error("fixture path"), { code: "EACCES", syscall: "lstat" });
  assert.equal(failureMessage(error), "Decision integration could not access a required file or directory");
});

test("unsupported-host diagnostics identify the loaded control and explain VSIX recovery without patching", async () => {
  const setup = fixture([patchError("unsupported Codex assets; revalidate the composer patch", 2)]);
  setup.options.host.packageJSON.version = "26.1021.22027";
  const extension = extensionFixture(setup, Promise.resolve({ status: "ready", distro: "Ubuntu" }));
  extension.vscode.window.showWarningMessage = async (...args) => {
    extension.notifications.push(args);
    return "Check for Updates";
  };
  try {
    const result = await extension.integration.inspect(true, true);
    assert.equal(result.status, "failed");
    const metadata = require("../../vscode-control/package.json");
    assert.equal(extension.log[0], `Decision control ${metadata.version}; bundled hook ${metadata.codexDecisionHookVersion}.`);
    assert.ok(extension.log.some((line) => line.includes("Codex 26.1021.22027: unsupported Codex assets")));
    assert.match(extension.log.at(-1), /VS Code's Extensions menu \(Install from VSIX\).*reload the window.*Decision: Repair Integration/);
    assert.match(extension.notifications[0][0], /Install from VSIX/);
    assert.deepEqual(extension.notifications[0].slice(1), ["Check for Updates", "Show Diagnostics"]);
    await waitFor(() => extension.executed.includes("codexDecision.checkForUpdates"));
    assert.deepEqual(setup.actions(), ["status"], "an unsupported checker must not apply or update the patch");
  } finally { extension.dispose(); }
});
