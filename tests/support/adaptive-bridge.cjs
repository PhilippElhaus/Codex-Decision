"use strict";

// Only the synthetic modules produced by repacked_tests.rs enter this harness.
const { readFileSync } = require("node:fs");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const { host, route, image } = JSON.parse(readFileSync(0, "utf8"));

async function main() {
  const commands = [], replies = [], acks = [];
  let receive, marked = 0, ready = 0;
  const view = {
    onDidReceiveMessage(fn) { receive = fn; },
    postMessage(data) { replies.push(data); },
  };
  vm.runInNewContext(host, {
    u: view,
    workerBusMessageHandler: { registerWebview(item) { assert.equal(item, view); } },
    chunkedMessageSender: { acknowledge(...args) { acks.push(args); } },
    meter: { markMessageReceived() { marked++; } },
    validator: { safeParse(data) { return { success: true, data }; } },
    nativeReady() { ready++; },
    require(name) {
      if (name === "node:crypto") return { randomUUID: () => "synthetic" };
      assert.equal(name, "vscode");
      return { commands: { executeCommand(id, args) { commands.push([id, args.action]); return {}; } } };
    },
  });
  receive({ type: "ready" });
  receive({ type: "chunked-message-ack", transferId: 31, sequence: 17 });
  receive({ type: "codex-decision", action: "status", id: 8 });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(ready, 1);
  assert.equal(marked, 2);
  assert.deepEqual(acks, [[view, 31, 17]]);
  assert.deepEqual(commands, [["codexDecision.bridge", "status"]]);
  assert.equal(replies[0].id, 8);

  const location = { pathname: "/local/my-thread", search: "?keep=1", state: { flags: 3 } };
  const dataset = {}, context = {};
  const code = route.replaceAll("export const", "const").trimEnd();
  assert.ok(code.endsWith("}}"));
  const where = vm.runInNewContext(code.slice(0, -2) + "return where; }}; __webpack_modules__.route()", {
    document: { documentElement: { dataset } }, location$: context,
    validate(ok) { assert.equal(ok, true); },
    UI: { useContext(key) { assert.equal(key, context); return { location }; } },
    queueMicrotask() {},
  });
  assert.equal(where(), location);
  assert.equal(dataset.codexDecisionSessionId, "my-thread");
  location.pathname = "/remote/another";
  assert.equal(where(), location);
  assert.equal(dataset.codexDecisionSessionId, undefined);
  assert.equal(dataset.codexDecisionRouteKind, "remote");
  assert.deepEqual(location.state, { flags: 3 });

  const requests = [];
  const file = "/home/o.test/plugins/codex-decision/icon.png";
  const run = vm.runInNewContext(image.replaceAll("export const", "const") + "; __webpack_modules__.image", {
    input: file, files: { normalize: v => v }, h: "host", c: "conversation", env: "environment", extra: 7,
    api: { fetchQuery(request) { requests.push({ ...request }); } }, load: request => request,
  });
  await run();
  assert.deepEqual(requests, [{ path: "\\\\wsl.localhost\\Ubuntu" + file.replaceAll("/", "\\"),
    hostId: "host", conversationId: "conversation", environmentId: "environment" }]);
}
main().catch(error => { console.error(error); process.exitCode = 1; });
