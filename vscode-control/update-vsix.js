"use strict";

// Inspect only the three release identities. Nothing in an update is executed
// or extracted here. The release builder emits ordinary, single-volume VSIXs.
const { inflateRawSync } = require("node:zlib");
const { TextDecoder } = require("node:util");
const utf8 = new TextDecoder("utf-8", { fatal: true });
const identities = ["extension/package.json", "extension/plugin/.codex-plugin/plugin.json", "extension.vsixmanifest"];

function check(valid) {
  if (!valid) throw new Error("Unsupported Decision VSIX");
}

function readEntries(bytes) {
  const end = bytes.length - 22;
  const u16 = at => bytes.readUInt16LE(at);
  const u32 = at => bytes.readUInt32LE(at);
  check(end >= 0 && u32(end) === 0x06054b50 && !u32(end + 4) && !u16(end + 20));
  const count = u16(end + 10);
  const central = u32(end + 16);
  check(count >= 3 && count <= 512 && count === u16(end + 8) && central + u32(end + 12) === end);
  const names = new Set(), values = new Map(), extents = [];
  let at = central, remaining = 100_000_000;
  for (let index = 0; index < count; index += 1) {
    check(at + 46 <= end && u32(at) === 0x02014b50 && !u16(at + 34));
    const flags = u16(at + 8), method = u16(at + 10), compressed = u32(at + 20), size = u32(at + 24);
    const length = u16(at + 28), local = u32(at + 42), kind = u16(at + 40) & 0xf000;
    const next = at + 46 + length + u16(at + 30) + u16(at + 32);
    remaining -= size;
    check(next <= end && length > 0 && length <= 512 && remaining >= 0 && (!kind || kind === 0x8000));
    const filename = bytes.subarray(at + 46, at + 46 + length);
    const name = utf8.decode(filename);
    check(!names.has(name.toLowerCase()) && !/[\\:\x00-\x1f]/.test(name) &&
      !name.split("/").some(part => !part || /[. ]$/.test(part)));
    names.add(name.toLowerCase());
    check(!(flags & ~0x808) && [0, 8].includes(method) && local + 30 <= central &&
      u32(local) === 0x04034b50 && u16(local + 6) === flags && u16(local + 8) === method &&
      u16(local + 26) === length && bytes.subarray(local + 30, local + 30 + length).equals(filename));
    const start = local + 30 + length + u16(local + 28);
    let finish = start + compressed, header = local + 14;
    if (flags & 8) {
      // VSCE streams package files with a data descriptor after the body.
      header = finish + (u32(finish) === 0x08074b50 ? 4 : 0);
      finish = header + 12;
    }
    check(finish <= central && bytes.subarray(header, header + 12).equals(bytes.subarray(at + 16, at + 28)));
    extents.push([local, finish]);
    if (identities.includes(name)) {
      check(size > 0 && size <= 256_000);
      const source = bytes.subarray(start, start + compressed);
      const body = method === 8 ? inflateRawSync(source, { maxOutputLength: size }) : source;
      check(body.length === size);
      values.set(name, utf8.decode(body));
    }
    at = next;
  }
  extents.sort((a, b) => a[0] - b[0]);
  check(at === end && values.size === 3 && extents.every(([start], i) => !i || extents[i - 1][1] <= start));
  return identities.map(name => values.get(name));
}

function vsixIdentity(xml) {
  check(!xml.includes("<!") && xml.split("<Identity").length === 2);
  const match = xml.match(/<Metadata>\s*<Identity\s+([^<>]+)\/>/);
  check(match);
  const attributes = new Map();
  let rest = match[1];
  while (rest.trim()) {
    const field = rest.match(/^\s*([A-Za-z]+)\s*=\s*"([A-Za-z0-9._-]+)"(?=\s|$)/);
    check(field && !attributes.has(field[1]));
    attributes.set(field[1], field[2]);
    rest = rest.slice(field[0].length);
  }
  return attributes;
}

function matchesRelease(bytes, version) {
  try {
    const [control, plugin, manifest] = readEntries(bytes);
    const pkg = JSON.parse(control), hook = JSON.parse(plugin), identity = vsixIdentity(manifest);
    return pkg.name === "codex-decision-control" && pkg.publisher === "elhaus-labs" &&
      pkg.version === version && pkg.codexDecisionHookVersion === version &&
      hook.name === "codex-decision" && hook.version === version &&
      identity.get("Id") === pkg.name && identity.get("Publisher") === pkg.publisher &&
      identity.get("Version") === version;
  } catch { return false; }
}

module.exports = { matchesRelease };
