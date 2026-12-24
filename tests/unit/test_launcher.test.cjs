"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const launcher = require.resolve("../../scripts/test.cjs");
const source = fs.readFileSync(launcher, "utf8");

// Run the real argument parser and dispatch with no Git, builds or live gates.
async function affected(comparison, ...options) {
  const calls = [];
  const childProcess = {
    execFileSync(_command, args) {
      if (args[0] === comparison) throw new Error("comparison unavailable");
      if (args[0] === "rev-parse") return (args.at(-1).startsWith("main") ? "a" : "b").repeat(40);
      return Buffer.from(comparison === "empty" ? "" : "vscode-control/providers.js\0");
    },
    spawn(command, args) {
      calls.push([command, ...args]);
      const child = new EventEmitter();
      queueMicrotask(() => child.emit("close", 0));
      return child;
    },
  };
  const runtime = { argv: ["node", launcher, "--affected", ...options], env: { PYTHON: "python" } };
  const modules = { "node:child_process": childProcess, "node:path": path };
  await vm.runInNewContext(source, {
    __dirname: path.dirname(launcher), process: runtime, console: { log() {}, error: assert.fail },
    require: name => modules[name],
  });
  assert.equal(runtime.exitCode, undefined);
  return calls;
}

const native = (...flags) => ["node", "python", "rust"].map(family =>
  ["python", "scripts/tia/run.py", family, ...flags]);

test("unavailable revisions and failed diffs force full suites and keep all affected gates", async () => {
  for (const failure of ["rev-parse", "diff"]) {
    assert.deepEqual(await affected(failure), [
      ["cargo", "test", "--locked", "-p", "codex-decision", "--no-run"],
      ...native("--full"),
      ["python", "scripts/tia/gates.py", "browser"],
      ["python", "scripts/tia/gates.py", "quality"],
      ["python", "-m", "unittest", "tests.smoke.test_packages"],
    ]);
  }
});

test("affected plans distinguish failed, changed and empty comparisons without running gates", async () => {
  assert.deepEqual(await affected("diff", "--plan"), native("--full", "--plan"));
  assert.deepEqual(await affected("changed", "--plan"), native("--plan"));
  assert.deepEqual(await affected("empty"), []);
});

test("Verify runs all native suites unconditionally without exchanging local coverage", () => {
  const workflow = fs.readFileSync(path.resolve(__dirname, "../../.github/workflows/verify.yml"), "utf8");
  const runs = [...workflow.matchAll(/^ +(?:run: )?python scripts\/tia\/run\.py (.+)$/gm)].map(match => match[1]);
  assert.deepEqual(runs.sort(), ["node --full", "python --full", "rust --full"]);
  assert.doesNotMatch(workflow, /\.cache\/tia/);
});
