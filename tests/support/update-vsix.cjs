"use strict";

const { crc32, deflateRawSync } = require("node:zlib");

// Mirror VSCE's buffered manifest and streamed package files in memory.
module.exports = function vsix({ version = "0.16.0", control = {}, plugin = {}, publisher = "elhaus-labs", extra = [] } = {}) {
  const members = [
    ["extension.vsixmanifest", '<PackageManifest><Metadata><Identity Language="en-US" Id="codex-decision-control" Version="' +
      version + '" Publisher="' + publisher + '" /></Metadata></PackageManifest>'],
    ["extension/package.json", JSON.stringify({ name: "codex-decision-control", publisher: "elhaus-labs",
      version, codexDecisionHookVersion: version, ...control })],
    ["extension/plugin/.codex-plugin/plugin.json", JSON.stringify({ name: "codex-decision", version, ...plugin })],
    ...extra,
  ];
  const entries = [], central = [];
  let offset = 0;
  for (const [file, text] of members) {
    const name = Buffer.from(file), raw = Buffer.from(text), body = deflateRawSync(raw);
    const header = Buffer.alloc(30), index = Buffer.alloc(46), trailer = Buffer.alloc(16);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(offset ? 2056 : 2048, 6);
    header.writeUInt16LE(8, 8);
    trailer.writeUInt32LE(0x08074b50);
    trailer.writeUInt32LE(crc32(raw), 4);
    trailer.writeUInt32LE(body.length, 8);
    trailer.writeUInt32LE(raw.length, 12);
    if (!offset) trailer.copy(header, 14, 4);
    header.writeUInt16LE(name.length, 26);
    index.writeUInt32LE(0x02014b50);
    header.copy(index, 6, 4, 30);
    trailer.copy(index, 16, 4);
    index.writeUInt32LE(offset, 42);
    entries.push(header, name, body);
    if (offset) entries.push(trailer);
    central.push(index, name);
    offset += header.length + name.length + body.length + (offset ? trailer.length : 0);
  }
  const end = Buffer.alloc(22), directory = Buffer.concat(central);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(members.length, 8);
  end.writeUInt16LE(members.length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...entries, directory, end]);
};
