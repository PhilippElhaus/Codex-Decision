"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const fsp = require("node:fs/promises");
const https = require("node:https");
const os = require("node:os");
const path = require("node:path");
const { validateCustomProvider } = require("../../vscode-control/providers");
const { runProcess } = require("../../vscode-control/assistance-client");
const { providerProbe } = require("../../vscode-control/native-command");
const { checkHealth, customCredentialIdentity, saveProviderSettings, readGlobalSettings, readApiKey } = require("../../vscode-control/core");
const readFixture = name => fs.readFileSync(path.join(__dirname, "../fixtures", name), "utf8");
const certificate = readFixture("custom-provider-server.pem");
const key = readFixture("custom-provider-server-key.pem");
const wrongName = readFixture("custom-provider-wrong-name.pem");
const otherCA = readFixture("custom-provider-ca.pem");
const custom = (changes = {}) => ({ name: "Synthetic TLS provider", protocol: "openai",
  endpoint: "https://127.0.0.1/v1/decisions", model: "team/decision-alias", response_model: "resolved-model-v2",
  auth: "none", ca_certificate: certificate, ...changes });
const healthBody = model => JSON.stringify({ model, answers: [{ name: "ready", type: "predicate", probability: .95 }] });
const nativeHook = path.join(process.env.CARGO_TARGET_DIR || path.join(__dirname, "../../.cache/cargo"),
  "debug", process.platform === "win32" ? "decision-hook.exe" : "decision-hook");

async function serve(t, handler, cert = certificate) {
  const server = https.createServer({ key, cert }, handler);
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise(resolve => { server.closeAllConnections(); server.close(resolve); }));
  return `https://127.0.0.1:${server.address().port}/v1/decisions`;
}

test("custom certificates accept public PEM only and response models remain explicit", () => {
  assert.equal(validateCustomProvider(custom()).ca_certificate, certificate);
  assert.equal(validateCustomProvider(custom({ ca_certificate: "", response_model: "" })).ca_certificate, undefined);
  for (const ca_certificate of [null, 1, " ", `${certificate}\v`, `${certificate}\u00a0`, "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----", `${certificate}secret text`,
    "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----", certificate.repeat(20)]) {
    assert.throws(() => validateCustomProvider(custom({ ca_certificate })));
  }
  for (const response_model of [null, "model with spaces", "injected\nmodel", "m".repeat(129)])
    assert.throws(() => validateCustomProvider(custom({ response_model })));
  assert.throws(() => validateCustomProvider(custom({ endpoint: "http://127.0.0.1:8080/v1/decisions" })), /HTTPS/);
  assert.doesNotThrow(() => validateCustomProvider(custom({ endpoint: "http://127.0.0.1:8080/v1/decisions", ca_certificate: "" })));
  const plain = custom({ ca_certificate: "", response_model: "" });
  assert.equal(customCredentialIdentity(plain), customCredentialIdentity({ ...plain, ca_certificate: undefined }));
  assert.notEqual(customCredentialIdentity(plain), customCredentialIdentity(custom()));
  assert.notEqual(customCredentialIdentity(custom()), customCredentialIdentity(custom({ ca_certificate: otherCA })));
  assert.equal(customCredentialIdentity(custom()), customCredentialIdentity(custom({ response_model: "other-model" })));
});

test("real custom health transport verifies scoped trust and the configured response model", async t => {
  const requests = [];
  let model = "resolved-model-v2";
  const endpoint = await serve(t, async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    requests.push({ headers: request.headers, body: JSON.parse(body) });
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(healthBody(model));
  });
  const spec = custom({ endpoint });
  const invoke = changes => checkHealth(os.tmpdir(), undefined, null, "custom", { customProvider: { ...spec, ...changes } });
  assert.deepEqual(await invoke(), { ok: true, model: "resolved-model-v2" });
  assert.equal(requests[0].body.model, "team/decision-alias");
  assert.equal(requests[0].headers.authorization, undefined);
  assert.equal((await invoke({ ca_certificate: otherCA })).reason, "DECISION_NETWORK_ERROR");
  assert.equal((await invoke({ ca_certificate: "" })).reason, "DECISION_NETWORK_ERROR");
  assert.equal(requests.length, 1, "untrusted connections must not deliver the request");
  assert.equal((await invoke({ response_model: "" })).reason, "DECISION_INVALID_RESPONSE");
  model = "another-model";
  assert.equal((await invoke()).reason, "DECISION_INVALID_RESPONSE");
  let injected = 0;
  assert.equal((await checkHealth(os.tmpdir(), async () => {
    injected += 1;
    return { ok: true, text: async () => healthBody("resolved-model-v2") };
  }, null, "custom", { customProvider: spec })).ok, true);
  assert.equal(injected, 1, "explicit test transports must remain injectable");
});

test("custom trust still rejects a valid certificate for another hostname", async t => {
  let requests = 0;
  const endpoint = await serve(t, (_request, response) => { requests += 1; response.end(healthBody("resolved-model-v2")); }, wrongName);
  const result = await checkHealth(os.tmpdir(), undefined, null, "custom", { customProvider: custom({ endpoint, ca_certificate: wrongName }) });
  assert.equal(result.reason, "DECISION_NETWORK_ERROR");
  assert.equal(requests, 0);
});

test("the native draft probe uses hook trust and keeps the draft ephemeral", { skip: !fs.existsSync(nativeHook) }, async t => {
  let requests = 0;
  let status = 200;
  const endpoint = await serve(t, async (request, response) => {
    requests += 1;
    assert.equal(request.headers["x-api-key"], "synthetic-draft-key");
    let body = "";
    for await (const chunk of request) body += chunk;
    assert.equal(JSON.parse(body).model, "team/decision-alias");
    response.writeHead(status, { "Content-Type": "application/json" });
    response.end(status === 200 ? healthBody("resolved-model-v2") : '{"error":{"code":"expired"}}');
  });
  const data = await fsp.mkdtemp(path.join(os.tmpdir(), "decision-native-probe-"));
  t.after(() => fsp.rm(data, { recursive: true, force: true }));
  const invoke = async changes => JSON.parse(await runProcess(nativeHook, ["--probe-provider"], {
    env: { ...process.env, PLUGIN_DATA: data },
    input: JSON.stringify({ provider: "custom", credential: "synthetic-draft-key", timeout_ms: 1000,
      custom_provider: custom({ endpoint, auth: "header", header_name: "X-API-Key", ...changes }) }),
  }));
  assert.deepEqual(await invoke(), { ok: true, model: "resolved-model-v2" });
  assert.equal((await invoke({ ca_certificate: otherCA })).reason, "DECISION_NETWORK_ERROR");
  assert.equal(requests, 1);
  assert.equal((await invoke({ response_model: "" })).reason, "DECISION_INVALID_RESPONSE");
  status = 401;
  assert.equal((await invoke()).reason, "DECISION_KEY_EXPIRED");
  assert.deepEqual(await fsp.readdir(data), []);

  const check = providerProbe(async (_tool, scope, args, options) =>
    JSON.parse(await runProcess(nativeHook, args(scope), options)), data);
  const draft = { provider: "custom", credential: "synthetic-draft-key", timeout_ms: 1000,
    custom_provider: custom({ endpoint, auth: "header", header_name: "X-API-Key" }) };
  const signal = AbortSignal.timeout(6000);
  assert.equal((await check(draft, signal)).reason, "DECISION_KEY_EXPIRED");
  status = 200;
  assert.equal((await check(draft, signal)).ok, true);
  assert.equal((await check({ ...draft, credential: "" }, signal)).reason, "DECISION_KEY_INVALID");
  const saved = await fsp.readFile(path.join(data, "assistance", "logs", "hook-health.json"), "utf8");
  const health = JSON.parse(saved);
  assert.deepEqual(health.workflow_requests, { connection_check: 2 });
  assert.equal(health.api_requests, 2);
  assert.equal(health.responses_received, 2);
  assert.equal(health.responses_validated, 1);
  assert.doesNotMatch(saved, /synthetic-draft-key|127\.0\.0\.1|team\/decision-alias/);
  assert.deepEqual(await fsp.readdir(data), ["assistance"]);
});

test("custom TLS requests reject redirects and bound streamed responses", async t => {
  let mode = "redirect";
  let redirects = 0;
  const endpoint = await serve(t, (request, response) => {
    if (request.url !== "/v1/decisions") { redirects += 1; response.end(healthBody("resolved-model-v2")); return; }
    if (mode === "redirect") { response.writeHead(307, { Location: "/redirected" }); response.end(); return; }
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end("x".repeat(262145));
  });
  const invoke = () => checkHealth(os.tmpdir(), undefined, null, "custom", { customProvider: custom({ endpoint }) });
  assert.equal((await invoke()).reason, "DECISION_NETWORK_ERROR");
  assert.equal(redirects, 0);
  mode = "oversize";
  assert.equal((await invoke()).reason, "DECISION_INVALID_RESPONSE");
});

test("custom TLS response reads respect the shared deadline and cancellation", async t => {
  const endpoint = await serve(t, (_request, response) => {
    response.writeHead(200, { "Content-Type": "application/json" });
    response.write("{");
  });
  const spec = custom({ endpoint });
  const started = performance.now();
  const result = await checkHealth(os.tmpdir(), undefined, null, "custom", { customProvider: spec, timeoutMs: 100 });
  assert.equal(result.reason, "DECISION_TIMEOUT");
  assert.ok(performance.now() - started < 1000);
  const controller = new AbortController();
  const pending = checkHealth(os.tmpdir(), undefined, null, "custom", { customProvider: spec, signal: controller.signal });
  controller.abort();
  assert.equal((await pending).reason, "DECISION_CANCELLED");
});

test("large public CA settings round trip and changed trust requires fresh credentials", async t => {
  const directory = await fsp.mkdtemp(path.join(os.tmpdir(), "decision-custom-tls-"));
  t.after(() => fsp.rm(directory, { recursive: true, force: true }));
  const spec = custom({ auth: "bearer", ca_certificate: certificate.repeat(10) });
  await saveProviderSettings(directory, { provider: "custom", custom_provider: spec }, { key: "synthetic-custom-key" });
  assert.ok((await fsp.stat(path.join(directory, "settings.json"))).size > 8192);
  assert.deepEqual((await readGlobalSettings(directory)).custom_provider.ca_certificate, spec.ca_certificate);
  assert.equal(await readApiKey(directory, "custom"), "synthetic-custom-key");
  await assert.rejects(saveProviderSettings(directory, { provider: "custom", custom_provider: { ...spec, ca_certificate: otherCA } }), /Enter credentials/);
  assert.equal(await readApiKey(directory, "custom"), "synthetic-custom-key");
});
