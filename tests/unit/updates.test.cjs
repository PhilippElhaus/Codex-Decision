"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { EventEmitter } = require("node:events");
const { PassThrough } = require("node:stream");
const { createHash } = require("node:crypto");
const test = require("node:test");
const { activateUpdates, registeredControlVersion, releaseCandidate, downloadRelease, requestBytes, temporaryRoot, RELEASE_API } = require("../../vscode-control/updates");
const control = require("../../vscode-control/package.json");

const archive = require("../support/update-vsix.cjs");
const vsix = archive();
function release(version = "0.16.0") {
  const name = `codex-decision-${version}.vsix`;
  return { tag_name: `v${version}`, draft: false, prerelease: false, assets: [{ name, id: 76, state: "uploaded", size: vsix.length,
    browser_download_url: `https://github.com/PhilippElhaus/Codex-Decision/releases/download/v${version}/${name}`,
    digest: `sha256:${createHash("sha256").update(vsix).digest("hex")}` }] };
}
async function fixture(operation) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "decision-update-test-"));
  try { await operation(root); } finally { await fs.rm(root, { recursive: true }); }
}

async function profileFixture(root, loaded = control.version) {
  const id = `${control.publisher}.${control.name}`;
  const extensions = path.join(root, "extensions");
  const user = path.join(root, "User");
  const profile = path.join(user, "profiles", "example");
  const context = profileRoot => ({
    extensionUri: { fsPath: path.join(extensions, `${id}-${loaded}`) },
    globalStorageUri: { fsPath: path.join(profileRoot, "globalStorage", id) },
  });
  const entry = version => ({ identifier: { id }, version, relativeLocation: `${id}-${version}` });
  async function writeJson(filename, value) {
    await fs.mkdir(path.dirname(filename), { recursive: true });
    await fs.writeFile(filename, JSON.stringify(value));
  }
  const manifest = (version, overrides = {}) => writeJson(path.join(extensions, entry(version).relativeLocation, "package.json"),
    { publisher: control.publisher, name: control.name, version, ...overrides });
  const registry = (directory, entries) => writeJson(path.join(directory, "extensions.json"), entries);
  await fs.mkdir(context(user).globalStorageUri.fsPath, { recursive: true });
  await manifest(loaded);
  return { extensions, user, profile, context, entry, manifest, registry };
}

test("the selected Decision VSIX follows the active profile registration and ignores orphaned versions", async t => fixture(async root => {
  const f = await profileFixture(root);
  await f.manifest("55.1.0");
  await f.manifest("56.0.0");
  await f.manifest("99.0.0");
  await f.registry(f.extensions, [f.entry("55.1.0")]);
  const opens = t.mock.method(fs, "open");
  assert.equal(await registeredControlVersion(f.context(f.user)), "55.1.0");
  assert.deepEqual(opens.mock.calls.map(call => call.arguments[0]), [
    path.join(f.extensions, "extensions.json"), path.join(f.extensions, f.entry("55.1.0").relativeLocation, "package.json"),
  ], "only the selected registry and its referenced manifest are read");
  opens.mock.restore();

  await fs.mkdir(f.context(f.profile).globalStorageUri.fsPath, { recursive: true });
  await f.registry(f.profile, [f.entry("56.0.0")]);
  assert.equal(await registeredControlVersion(f.context(f.profile)), "56.0.0");
  assert.equal(await registeredControlVersion(f.context(f.user)), null,
    "shared default global storage cannot identify the profile when named profiles exist");
  await f.registry(f.profile, []);
  assert.equal(await registeredControlVersion(f.context(f.profile)), null,
    "a named profile does not inherit another profile's registration");
}));

test("the selected Decision VSIX requires an exact registration and matching package manifest", async () => fixture(async root => {
  const f = await profileFixture(root);
  const context = f.context(f.user);
  const selected = { ...f.entry("55.1.0"), location: { fsPath: path.join(f.extensions, f.entry("55.1.0").relativeLocation) } };
  await f.registry(f.extensions, [selected]);
  assert.equal(await registeredControlVersion(context), null, "removed package");
  for (const fields of [{ name: "unrelated" }, { publisher: "elsewhere" }, { version: "55.2.0" }]) {
    await f.manifest(selected.version, fields);
    assert.equal(await registeredControlVersion(context), null, JSON.stringify(fields));
  }
  await f.manifest(selected.version);
  for (const entries of [[], [{ ...selected, identifier: { id: "another.extension" } }],
    [{ ...selected, relativeLocation: "../extensions/" + selected.relativeLocation }],
    [{ ...selected, relativeLocation: f.entry(control.version).relativeLocation }],
    [{ ...selected, location: { fsPath: path.join(root, "unrelated") } }],
    [{ ...selected, location: { path: path.join(root, "unrelated"), fsPath: selected.location.fsPath } }],
    [{ ...selected, location: { scheme: "https", path: selected.location.fsPath } }],
    [selected, { ...selected, identifier: { id: selected.identifier.id.toUpperCase() } }],
    [selected, f.entry(control.version)]]) {
    await f.registry(f.extensions, entries);
    assert.equal(await registeredControlVersion(context), null, JSON.stringify(entries));
  }
  await f.registry(f.extensions, [selected]);
  assert.equal(await registeredControlVersion(context), selected.version);
  const development = { ...context, extensionUri: { fsPath: path.join(root, "vscode-control") } };
  assert.equal(await registeredControlVersion(development), null, "development checkout");
}));

test("only a newer stable release with one exact digest-bound VSIX is selected", () => {
  assert.equal(releaseCandidate(release("0.15.1"), "0.15.1"), null);
  assert.equal(releaseCandidate(release("0.15.0"), "0.15.1"), null);
  assert.equal(releaseCandidate(release("0.16.0"), "0.15.10").version, "0.16.0");
  for (const modify of [
    value => { value.draft = true; }, value => { value.prerelease = true; },
    value => { value.tag_name = "v0.16.0-beta.1"; }, value => { value.tag_name = "v00.16.0"; },
    value => { value.tag_name = "0.16.0"; },
    value => { value.assets = []; }, value => { value.assets.push(value.assets[0]); },
    value => { value.repository_id = 999; }, value => { value.assets[0].state = "open"; },
    value => { value.assets[0].id = Number.MAX_SAFE_INTEGER + 1; }, value => { value.assets[0].id = 0; },
    value => { value.assets[0].digest = null; }, value => { value.assets[0].digest = "sha256:invalid"; },
    value => { value.assets[0].size = 50_000_001; }, value => { value.assets[0].size = -1; },
    value => { value.assets[0].browser_download_url = "https://github.com/another/repo/releases/download/v0.16.0/codex-decision-0.16.0.vsix"; },
    value => { value.assets[0].browser_download_url += "?download=1"; },
  ]) {
    const metadata = release(); modify(metadata);
    assert.throws(() => releaseCandidate(metadata, "0.15.1"));
  }
});

test("owner changes and reclaimed owner names cannot select a different release endpoint", async () => {
  const api = "https://api.github.com/repositories/1389646078/releases";
  assert.equal(RELEASE_API, api + "/latest");
  for (const owner of ["PhilippElhaus", "elhaus-tools", null]) {
    const metadata = release(), asset = metadata.assets[0];
    if (owner) asset.browser_download_url = asset.browser_download_url.replace("PhilippElhaus", owner);
    else delete asset.browser_download_url;
    assert.equal(releaseCandidate(metadata, "0.15.1").url, api + "/assets/76");
  }
  const calls = [];
  for (const url of [release().assets[0].browser_download_url, "https://api.github.com/repositories/2/releases/assets/76",
    "https://release-assets.githubusercontent.com/file", api + "/assets/76?owner=old", api + "/assets/0"]) {
    await assert.rejects(requestBytes(url, { asset: true, maxBytes: 100, get: transport({}, calls) }), /outside/);
  }
  assert.deepEqual(calls, []);
});

function transport(routes, calls = []) {
  return (url, _options, callback) => {
    calls.push(url.href);
    const request = new EventEmitter();
    request.destroy = () => {};
    setImmediate(() => {
      const route = routes[url.href];
      if (!route) { request.emit("error", new Error("private network diagnostic")); return; }
      const response = new PassThrough();
      response.statusCode = route.status || 200;
      response.headers = route.headers || {};
      callback(response);
      if (route.respond) route.respond(response);
      else response.end(route.body || "");
    });
    return request;
  };
}

test("HTTPS transport follows only bounded official release-asset redirects", async () => {
  const candidate = releaseCandidate(release(), "0.15.1");
  const target = "https://release-assets.githubusercontent.com/github-production-release-asset/123/file?signature=public";
  const calls = [];
  const get = transport({ [candidate.url]: { status: 302, headers: { location: target } }, [target]: { body: vsix } }, calls);
  assert.deepEqual(await requestBytes(candidate.url, { asset: true, maxBytes: vsix.length, get }), vsix);
  assert.deepEqual(calls, [candidate.url, target]);
  for (const location of ["http://release-assets.githubusercontent.com/file", "https://release-assets.githubusercontent.com.evil.test/file",
    "https://user:secret@release-assets.githubusercontent.com/file", "https://github.com/another/repo/file", "https://release-assets.githubusercontent.com:444/file"]) {
    const attempted = [];
    await assert.rejects(requestBytes(candidate.url, { asset: true, maxBytes: 100,
      get: transport({ [candidate.url]: { status: 302, headers: { location } } }, attempted) }), /outside its release download hosts/);
    assert.equal(attempted.length, 1);
  }
  await assert.rejects(requestBytes(RELEASE_API, { maxBytes: 100,
    get: transport({ [RELEASE_API]: { status: 302, headers: { location: target } } }) }), /outside its release download hosts/);
  await assert.rejects(requestBytes(candidate.url, { asset: true, maxBytes: 100,
    get: transport({ [candidate.url]: { status: 302, headers: { location: candidate.url } } }) }), /outside/);
  const loop = { status: 302, headers: { location: target } };
  await assert.rejects(requestBytes(candidate.url, { asset: true, maxBytes: 100,
    get: transport({ [candidate.url]: loop, [target]: loop }) }), /redirect limit/);
  await assert.rejects(requestBytes(candidate.url, { asset: true, maxBytes: 100,
    get: transport({ [candidate.url]: { headers: { "content-length": "9" }, body: "short" } }) }), /interrupted/);
});

test("HTTPS transport bounds bodies, wall-clock time, HTTP failures, and cancellation", async () => {
  for (const route of [{ body: "oversize" }, { headers: { "content-length": "100" } }]) {
    await assert.rejects(requestBytes(RELEASE_API, { maxBytes: 4, get: transport({ [RELEASE_API]: route }) }), /size limit/);
  }
  await assert.rejects(requestBytes(RELEASE_API, { maxBytes: 100,
    get: transport({ [RELEASE_API]: { status: 403 } }) }), /HTTP 403/);
  let timer;
  try {
    await assert.rejects(requestBytes(RELEASE_API, { maxBytes: 1000, timeoutMs: 35,
      get: transport({ [RELEASE_API]: { respond(response) { timer = setInterval(() => response.write("x"), 5); } } }) }), /timed out/);
  } finally { clearInterval(timer); }
  const controller = new AbortController();
  const pending = requestBytes(RELEASE_API, { maxBytes: 100, signal: controller.signal,
    get: transport({ [RELEASE_API]: { respond() { controller.abort(); } } }) });
  await assert.rejects(pending, /cancelled/);
});

test("downloads verify digest and exact size before creating a private temporary VSIX", async () => fixture(async root => {
  const candidate = releaseCandidate(release(), "0.15.1");
  const tampered = Buffer.from(vsix);
  tampered[3] ^= 1;
  for (const bytes of [tampered, vsix.subarray(0, -1)]) {
    await assert.rejects(downloadRelease(candidate, { tempRoot: root, request: async () => bytes }), /SHA-256 digest and size/);
    assert.deepEqual(await fs.readdir(root), []);
  }
  const download = await downloadRelease(candidate, { tempRoot: root, request: async (url, options) => {
    assert.equal(url, candidate.url); assert.equal(options.maxBytes, candidate.size); assert.equal(options.asset, true);
    return vsix;
  } });
  assert.deepEqual(await fs.readFile(download.filename), vsix);
  if (process.platform !== "win32") assert.equal((await fs.stat(download.filename)).mode & 0o777, 0o600);
  await download.cleanup();
  assert.deepEqual(await fs.readdir(root), []);
}));

test("even a matching digest cannot authorize a different or ambiguous VSIX identity", async () => fixture(async root => {
  const candidate = releaseCandidate(release(), "0.15.1");
  const inconsistent = Buffer.from(vsix);
  inconsistent[30] ^= 1;
  for (const bytes of [archive({ publisher: "elsewhere" }), archive({ version: "0.15.0" }),
    archive({ control: { publisher: "someone" } }), archive({ control: { name: "unrelated" } }),
    archive({ control: { codexDecisionHookVersion: "0.15.0" } }), archive({ plugin: { name: "other" } }),
    archive({ extra: [["extension/PACKAGE.json", "{}"]] }), archive({ extra: [["../file", "other"]] }),
    archive({ control: { padding: "x".repeat(256_000) } }), inconsistent, vsix.subarray(0, -1)]) {
    const changed = { ...candidate, size: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
    await assert.rejects(downloadRelease(changed, { tempRoot: root, request: async () => bytes }), /invalid publisher/);
    assert.deepEqual(await fs.readdir(root), []);
  }
}));

test("temporary paths reject drive D and links, and cleanup preserves unknown content", async () => fixture(async root => {
  for (const target of ["D:\\Temp", "/mnt/d/tmp"]) await assert.rejects(temporaryRoot(target), /outside D:/);
  if (process.platform !== "win32") {
    const linked = path.join(root, "linked");
    await fs.symlink(root, linked);
    await assert.rejects(temporaryRoot(linked), /contains a link/);
  }
  const downloaded = await downloadRelease(releaseCandidate(release(), "0.15.1"), { tempRoot: root, request: async () => vsix });
  const unknown = path.join(path.dirname(downloaded.filename), "unknown.txt");
  await fs.writeFile(unknown, "preserve");
  await assert.rejects(downloaded.cleanup(), /unknown files/);
  assert.equal(await fs.readFile(unknown, "utf8"), "preserve");
  await fs.unlink(unknown);
  const changed = Buffer.from(vsix);
  changed[0] ^= 1;
  await fs.writeFile(downloaded.filename, changed);
  await assert.rejects(downloaded.cleanup(), /VSIX changed/);
  assert.deepEqual(await fs.readFile(downloaded.filename), changed, "cleanup must preserve changed same-name content");
  await fs.writeFile(downloaded.filename, vsix);
  await downloaded.cleanup();
}));

function activation(options = {}) {
  const commands = new Map(), calls = [], notifications = [], log = [], values = new Map();
  const config = { autoUpdate: true };
  let configListener;
  const context = { extensionMode: 1, subscriptions: [], globalState: { get: key => values.get(key), update: async (key, value) => values.set(key, value) } };
  const vscode = {
    ExtensionMode: { Production: 1, Development: 2 }, Uri: { file: filename => ({ scheme: "file", fsPath: filename }) },
    commands: { registerCommand(name, handler) { commands.set(name, handler); return { dispose() {} }; },
      async executeCommand(...args) { calls.push(args); } },
    window: { createOutputChannel: () => ({ appendLine: line => log.push(line), dispose() {} }),
      showInformationMessage: async (...args) => { notifications.push(args); },
      showWarningMessage: async (...args) => { notifications.push(args); } },
    workspace: { getConfiguration: () => ({ get: (key, fallback) => config[key] ?? fallback }),
      onDidChangeConfiguration(listener) { configListener = listener; return { dispose() {} }; } },
  };
  const cleanup = [];
  const updater = activateUpdates(vscode, context, { delayMs: 60_000, currentVersion: "0.15.1",
    installedControlVersion: async () => calls.some(([cmd]) => cmd === "workbench.extensions.installExtension") ? "0.16.0" : "0.15.1",
    request: async () => Buffer.from(JSON.stringify(release())),
    download: async () => ({ filename: "/synthetic/codex-decision-0.16.0.vsix", verify: async () => () => {},
      cleanup: async () => cleanup.push(true) }), ...options });
  return { updater, context, vscode, commands, calls, notifications, log, values, config, cleanup,
    changeConfig() { configListener({ affectsConfiguration: name => name === "codexDecision.autoUpdate" }); },
    dispose() { for (const item of context.subscriptions.reverse()) item.dispose(); } };
}

test("automatic updates use the VSIX URI and offer reload without blocking or reinstalling", async () => {
  const setup = activation();
  setup.vscode.window.showInformationMessage = (...args) => { setup.notifications.push(args); return new Promise(() => {}); };
  try {
    assert.deepEqual(await setup.updater.check(), { status: "installed", version: "0.16.0" });
    assert.deepEqual(setup.calls, [["workbench.extensions.installExtension", { scheme: "file", fsPath: "/synthetic/codex-decision-0.16.0.vsix" }]]);
    assert.deepEqual(setup.cleanup, [true]);
    assert.equal(setup.notifications[0][1], "Reload Window");
    assert.equal((await setup.commands.get("codexDecision.checkForUpdates")()).status, "current");
    assert.equal(setup.calls.length, 1, "the loaded old version must not trigger another install before reload");
    assert.match(setup.notifications.at(-1)[0], /Reload VS Code/);
  } finally { setup.dispose(); }
});

// Exercise the real registry, archive verifier and temporary file guards.
// Only GitHub and the VS Code install command are synthetic.
async function profileUpdate(root, { named = false, during, after, swap } = {}) {
  const f = await profileFixture(root, "1.0.0");
  const registry = named ? f.profile : f.extensions;
  const select = async version => {
    await f.manifest(version);
    await f.registry(registry, [f.entry(version)]);
  };
  await select("1.0.0");
  const bytes = archive({ version: "1.1.0" }), metadata = release("1.1.0");
  Object.assign(metadata.assets[0], { size: bytes.length, digest: "sha256:" + createHash("sha256").update(bytes).digest("hex") });
  let requests = 0, downloads = 0, filename;
  const setup = activation({ currentVersion: "1.0.0", installedControlVersion: undefined, tempRoot: root,
    request: async url => {
      requests++;
      if (url === RELEASE_API) return Buffer.from(JSON.stringify(metadata));
      downloads++;
      await during?.(select, f, registry);
      return bytes;
    },
    download: async (...args) => {
      const file = await downloadRelease(...args);
      filename = file.filename;
      await swap?.(file.filename, bytes);
      return file;
    } });
  Object.assign(setup.context, f.context(named ? f.profile : f.user));
  setup.vscode.extensions = { getExtension: () => ({ packageJSON: { version: "1.0.0" } }) };
  setup.vscode.commands.executeCommand = async (command, uri) => {
    setup.calls.push([command, uri]);
    assert.deepEqual(await fs.readFile(uri.fsPath), bytes);
    await after?.(select, f, registry);
  };
  return { ...setup, select, f, registry, counts: () => [requests, downloads, setup.calls.length], file: () => filename };
}

test("a stale window never downgrades the active default or named profile", async () => {
  for (const named of [false, true]) for (const peer of ["before", "during"]) await fixture(async root => {
    const setup = await profileUpdate(root, { named, during: select => select("1.2.0") });
    try {
      if (peer === "before") await setup.select("1.2.0");
      assert.deepEqual(await setup.updater.check(), { status: "current", version: "1.2.0" });
      assert.deepEqual(setup.counts(), peer === "before" ? [1, 0, 0] : [2, 1, 0]);
      if (setup.file()) await assert.rejects(fs.stat(setup.file()), { code: "ENOENT" });
    } finally { setup.dispose(); }
  });
});

test("unknown selection blocks lookup and a registration lost during download blocks install", async () => {
  for (const missing of ["before", "during"]) await fixture(async root => {
    const setup = await profileUpdate(root, { during: (_, f, registry) => f.registry(registry, []) });
    try {
      if (missing === "before") await setup.f.registry(setup.registry, [setup.f.entry("1.0.0"), setup.f.entry("1.2.0")]);
      assert.equal((await setup.updater.check()).status, "failed");
      assert.deepEqual(setup.counts(), missing === "before" ? [0, 0, 0] : [2, 1, 0]);
    } finally { setup.dispose(); }
  });
});

test("install success requires the selected matching manifest after the command resolves", async () => {
  for (const installed of ["1.0.0", "1.1.0", "1.2.0", "mismatch"]) await fixture(async root => {
    const setup = await profileUpdate(root, { named: true, after: async (select, f) => {
      if (installed !== "mismatch") return select(installed);
      await select("1.1.0");
      await f.manifest("1.1.0", { publisher: "other" });
    } });
    try {
      assert.equal((await setup.updater.check()).status, installed === "1.1.0" ? "installed" : "failed");
      assert.deepEqual(setup.counts(), [2, 1, 1]);
      assert.equal(setup.notifications.length, Number(installed === "1.1.0"));
      await assert.rejects(fs.stat(setup.file()), { code: "ENOENT" });
    } finally { setup.dispose(); }
  });
});

test("a replaced, truncated or modified verified VSIX never reaches the install command", async () => {
  for (const swap of [
    async (file, bytes) => fs.writeFile(file, Buffer.alloc(bytes.length)),
    async file => fs.truncate(file, 1),
    async (file, bytes) => { await fs.rename(file, file + ".moved"); await fs.writeFile(file, bytes); },
  ]) await fixture(async root => {
    const setup = await profileUpdate(root, { swap });
    try {
      assert.equal((await setup.updater.check()).status, "failed");
      assert.deepEqual(setup.counts(), [2, 1, 0]);
      assert.ok((await fs.lstat(setup.file())).isFile(), "keep unverified files");
    } finally { setup.dispose(); }
  });
});

test("the last install boundary rejects an identical replacement after the digest check", async () => fixture(async root => {
  const setup = await profileUpdate(root);
  const native = require("node:fs");
  let replaced = false;
  setup.vscode.Uri.file = file => {
    native.renameSync(file, file + ".moved");
    native.copyFileSync(file + ".moved", file);
    replaced = true;
    return { scheme: "file", fsPath: file };
  };
  try {
    assert.equal((await setup.updater.check()).status, "failed");
    assert.equal(replaced, true);
    assert.deepEqual(setup.counts(), [2, 1, 0]);
  } finally { setup.dispose(); }
}));

test("a registry replaced while opening its selected manifest cannot authorize an installation", async t => fixture(async root => {
  const setup = await profileUpdate(root);
  const open = fs.open;
  let changed = false;
  const hook = t.mock.method(fs, "open", async (file, ...args) => {
    if (!changed && path.basename(file) === "package.json") {
      changed = true;
      await setup.select("1.2.0");
    }
    return open(file, ...args);
  });
  try {
    assert.equal((await setup.updater.check()).status, "failed");
    assert.equal(changed, true);
    assert.deepEqual(setup.counts(), [0, 0, 0]);
  } finally { hook.mock.restore(); setup.dispose(); }
}));

test("an externally selected VSIX prevents duplicate downloads and downgrades", async () => {
  for (const external of ["0.16.0", "0.17.0"]) {
    let downloads = 0;
    const setup = activation({ installedControlVersion: async () => external, download: async () => { downloads++; } });
    try {
      assert.deepEqual(await setup.updater.check({ manual: true }), { status: "current", version: external });
      assert.equal(downloads, 0);
      assert.deepEqual(setup.calls, []);
      assert.equal(setup.notifications.at(-1)?.[1], "Reload Window");
    } finally { setup.dispose(); }
  }
});

test("the updater rechecks external selection after downloading and cleans up a superseded VSIX", async () => {
  for (const external of ["0.16.0", "0.17.0"]) {
    let selected = "0.15.1", downloads = 0, cleanups = 0;
    const setup = activation({ installedControlVersion: async () => selected,
      download: async () => {
        downloads++;
        selected = external;
        return { filename: "/synthetic/codex-decision-0.16.0.vsix", verify: async () => () => {}, cleanup: async () => { cleanups++; } };
      } });
    try {
      assert.deepEqual(await setup.updater.check(), { status: "current", version: external });
      assert.equal(downloads, 1);
      assert.equal(cleanups, 1);
      assert.deepEqual(setup.calls, []);
    } finally { setup.dispose(); }
  }
});

test("automatic checks respect production mode, settings, and daily cadence; manual checks remain available", async () => {
  let time = 1_000_000;
  let requests = 0;
  const setup = activation({ now: () => time, request: async () => { requests += 1; return Buffer.from(JSON.stringify(release("0.15.1"))); } });
  try {
    setup.config.autoUpdate = false;
    assert.equal((await setup.updater.check()).status, "skipped");
    assert.equal((await setup.commands.get("codexDecision.checkForUpdates")()).status, "current");
    setup.config.autoUpdate = true;
    assert.equal((await setup.updater.check()).status, "skipped");
    time += 24 * 60 * 60 * 1000;
    assert.equal((await setup.updater.check()).status, "current");
    assert.equal(requests, 2);
  } finally { setup.dispose(); }
  const dev = activation();
  // Production mode is captured at activation, as it is immutable in VS Code.
  dev.dispose();
  const context = { ...dev.context, extensionMode: 2, subscriptions: [] };
  const updater = activateUpdates(dev.vscode, context, { delayMs: 60_000, currentVersion: "0.15.1",
    installedControlVersion: async () => "0.15.1",
    request: async () => Buffer.from(JSON.stringify(release("0.15.1"))) });
  try {
    assert.equal((await updater.check()).status, "skipped");
    assert.equal((await updater.check({ manual: true })).status, "current");
  } finally { for (const item of context.subscriptions.reverse()) item.dispose(); }
});

test("disable and disposal abort pending automatic checks, and disabled installation is rechecked", async () => {
  for (const operation of ["disable", "dispose"]) {
    let started;
    const begun = new Promise(resolve => { started = resolve; });
    const setup = activation({ request: async (_url, { signal }) => {
      started();
      return new Promise((_resolve, reject) => signal.addEventListener("abort", () => reject(new Error("private cancellation details")), { once: true }));
    } });
    try {
      const pending = setup.updater.check();
      await begun;
      if (operation === "disable") { setup.config.autoUpdate = false; setup.changeConfig(); }
      else setup.updater.dispose();
      assert.equal((await pending).status, "cancelled");
      assert.deepEqual(setup.calls, []);
      assert.deepEqual(setup.notifications, []);
    } finally { setup.dispose(); }
  }
  const setup = activation({ download: async () => {
    setup.config.autoUpdate = false;
    return { filename: "/synthetic/update.vsix", cleanup: async () => setup.cleanup.push(true) };
  } });
  try {
    assert.equal((await setup.updater.check()).status, "cancelled");
    assert.deepEqual(setup.calls, []);
    assert.deepEqual(setup.cleanup, [true]);
  } finally { setup.dispose(); }
});

test("a newly unsupported Codex host gets one immediate automatic release check", async () => {
  let time = 3_600_000, requests = 0;
  const setup = activation({ now: () => time, request: async () => {
    requests++;
    return Buffer.from(JSON.stringify(release("0.15.1")));
  } });
  try {
    // The last check from a previously installed control used the legacy numeric format.
    setup.values.set("codexDecision.updates.lastCheck", time);
    assert.equal((await setup.updater.check()).status, "skipped");
    const changed = { hostVersion: "26.1201.100" };
    setup.config.autoUpdate = false;
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    setup.config.autoUpdate = true;
    assert.equal((await setup.updater.check(changed)).status, "current");
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    assert.equal((await setup.updater.check({ hostVersion: "26.1202.100" })).status, "current");
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    time += 24 * 3_600_000;
    assert.equal((await setup.updater.check(changed)).status, "current");
    assert.equal(requests, 3);
  } finally { setup.dispose(); }
});

test("failed compatibility lookups retry on the next hourly tick", async () => {
  let time = 1_000_000, requests = 0;
  const setup = activation({ now: () => time, request: async () => {
    if (++requests === 1) throw new Error("offline");
    return Buffer.from(JSON.stringify(release("0.15.1")));
  } });
  try {
    const changed = { hostVersion: "26.1201.100" };
    assert.equal((await setup.updater.check(changed)).status, "failed");
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    time += 3_600_000;
    assert.equal((await setup.updater.check()).status, "current");
    time += 3_600_000;
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    assert.equal(requests, 2);
  } finally { setup.dispose(); }
});

test("digest failures prevent installation and automatic failures stay quiet with safe diagnostics", async () => fixture(async root => {
  const setup = activation({ tempRoot: root, download: downloadRelease, request: async url => url === RELEASE_API
    ? Buffer.from(JSON.stringify(release())) : Buffer.from("corrupt") });
  try {
    assert.equal((await setup.updater.check()).status, "failed");
    assert.deepEqual(setup.calls, []);
    assert.deepEqual(setup.notifications, []);
    assert.match(setup.log.at(-1), /SHA-256 digest/);
    await setup.updater.check({ manual: true });
    assert.match(setup.notifications[0][0], /SHA-256 digest/);
  } finally { setup.dispose(); }
  const unsafe = activation({ request: async () => { throw new Error("private signed URL and private credentials"); } });
  try {
    await unsafe.updater.check({ manual: true });
    assert.equal(JSON.stringify([unsafe.notifications, unsafe.log]).includes("private"), false);
  } finally { unsafe.dispose(); }
}));

test("concurrent commands share one check and reload runs only after the user's action", async () => {
  let releaseRequest, started;
  const begun = new Promise(resolve => { started = resolve; });
  let requests = 0;
  const setup = activation({ request: async () => {
    requests += 1; started();
    return new Promise(resolve => { releaseRequest = resolve; });
  } });
  let choose;
  setup.vscode.window.showInformationMessage = () => new Promise(resolve => { choose = resolve; });
  try {
    const first = setup.updater.check({ manual: true });
    await begun;
    const changed = { hostVersion: "26.1201.100" };
    const second = setup.updater.check(changed);
    releaseRequest(Buffer.from(JSON.stringify(release())));
    assert.equal((await first).status, "installed");
    assert.equal((await second).status, "installed");
    assert.equal((await setup.updater.check(changed)).status, "skipped");
    assert.equal(requests, 1);
    assert.equal(setup.calls.length, 1);
    choose("Reload Window");
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(setup.calls[1][0], "workbench.action.reloadWindow");
  } finally { setup.dispose(); }
});

test("an immediate reload selection waits until the update's temporary cleanup completes", async () => {
  let finishCleanup, cleanupStarted;
  const cleaning = new Promise(resolve => { cleanupStarted = resolve; });
  const setup = activation({ download: async () => ({ filename: "/synthetic/update.vsix", verify: async () => () => {}, cleanup: async () => {
    cleanupStarted();
    await new Promise(resolve => { finishCleanup = resolve; });
  } }) });
  setup.vscode.window.showInformationMessage = async () => "Reload Window";
  try {
    const pending = setup.updater.check({ manual: true });
    await cleaning;
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(setup.calls.length, 1, "reload must not interrupt cleanup");
    finishCleanup();
    assert.equal((await pending).status, "installed");
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(setup.calls[1][0], "workbench.action.reloadWindow");
  } finally { setup.dispose(); }
});
