"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { bindingState, reconcile } = require("../../vscode-control/mcp-binding");

const root = "/test/cache/personal/codex-decision";
const data = "/data";
const hook = version => `${root}/${version}/hooks/bin/linux-x86_64/decision-hook`;
const installation = { pluginRoot: root + "/1.10.0", version: "1.10.0", backend: "linux", dataDirectory: data,
  decisionctl: root + "/1.10.0/hooks/bin/linux-x86_64/decisionctl" };
const managed = { command: hook("1.9.9"), args: ["--mcp"], env: { PLUGIN_DATA: data } };

test("MCP adoption requires the same cache, platform, data and opt-in and only moves forward", () => {
  for (const edit of [{ enabled: false }, { command: hook("1.11.0") },
    { command: hook("1.0.0").replace("personal", "other") }, { command: hook("1.0.0").replace("linux-", "windows-") },
    { command: "/custom/hook" }, { args: ["--assist"] }, { env: { PLUGIN_DATA: "/elsewhere" } },
    { env: { ...managed.env, CUSTOM: "yes" } }, { cwd: "/different" }]) {
    assert.equal(bindingState({ ...managed, ...edit }, installation), "unmanaged");
  }
  assert.equal(bindingState(managed, installation), "outdated");
  assert.equal(bindingState(undefined, installation), "unregistered");
  assert.equal(bindingState({ ...managed, command: hook("1.10.0") }, installation), "current");
});

test("MCP migration conditionally writes one user key and verifies the effective command", async () => {
  const config = row => ({ mcp_servers: { "codex-decision": row } });
  const user = { name: { type: "user", file: "/test/config.toml" }, version: "sha256:example", config: config(managed) };
  const calls = [];
  const updated = config({ ...managed, command: hook("1.10.0") });
  const request = async (method, params) => {
    calls.push({ method, params });
    if (method === "config/value/write") return { status: "ok" };
    return params.includeLayers ? { config: config(managed), layers: [user] } : { config: updated };
  };
  assert.equal(await reconcile(installation, request), "updated");
  assert.deepEqual(calls[1].params, { keyPath: "mcp_servers.codex-decision.command", value: hook("1.10.0"),
    mergeStrategy: "replace", filePath: "/test/config.toml", expectedVersion: "sha256:example" });
  assert.equal(await reconcile(installation, async () => ({ config: config(managed), layers: [
    { name: { type: "project" }, config: config(managed) }, user] })), "unmanaged");
  let concurrent = false;
  assert.equal(await reconcile(installation, async method => {
    if (method === "config/read") return { config: concurrent ? updated : config(managed), layers: [user] };
    assert.equal(concurrent, false);
    concurrent = true;
    throw new Error("Another window already refreshed this binding");
  }), "current");
  await assert.rejects(reconcile(installation, async (method, params) => params.includeLayers ? request(method, params)
    : method === "config/value/write" ? { status: "ok" } : { config: config(managed) }), /not updated/);
});
