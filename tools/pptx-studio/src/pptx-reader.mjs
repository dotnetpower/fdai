/**
 * Zero-dependency, zero-RAM-bloat Random-Access PPTX ZIP archive reader.
 * Supports multi-hundred-MB OOXML files (including ZIP64) by reading only EOCD,
 * Central Directory, and explicitly requested XML/thumbnail entries via file handles.
 */
import { open } from "node:fs/promises";
import { inflateRawSync } from "node:zlib";

const SIG_EOCD = 0x06054b50;
const SIG_ZIP64_LOCATOR = 0x07064b50;
const SIG_ZIP64_EOCD = 0x06064b50;
const SIG_CD_HEADER = 0x02014b50;
const SIG_LOCAL_HEADER = 0x04034b50;

const SIG_PK_BYTES = Buffer.from([0x50, 0x4b, 0x03, 0x04]);
const SIG_OLE2_BYTES = Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);

function readUInt64LEAsNumber(buf, offset) {
  const lo = buf.readUInt32LE(offset);
  const hi = buf.readUInt32LE(offset + 4);
  return hi * 4294967296 + lo;
}

function parseZip64Extra(extraBuf, needUncomp, needComp, needOffset) {
  const out = {};
  let pos = 0;
  while (pos + 4 <= extraBuf.length) {
    const headerId = extraBuf.readUInt16LE(pos);
    const dataSize = extraBuf.readUInt16LE(pos + 2);
    pos += 4;
    if (headerId === 0x0001) {
      let cur = pos;
      if (needUncomp && cur + 8 <= pos + dataSize) {
        out.uncompSize = readUInt64LEAsNumber(extraBuf, cur);
        cur += 8;
      }
      if (needComp && cur + 8 <= pos + dataSize) {
        out.compSize = readUInt64LEAsNumber(extraBuf, cur);
        cur += 8;
      }
      if (needOffset && cur + 8 <= pos + dataSize) {
        out.localOffset = readUInt64LEAsNumber(extraBuf, cur);
      }
      break;
    }
    pos += dataSize;
  }
  return out;
}

function parseCentralDirectory(cdBuf, expectedCount) {
  const entries = new Map();
  let cursor = 0;
  let parsed = 0;
  while (cursor + 46 <= cdBuf.length && parsed < expectedCount) {
    if (cdBuf.readUInt32LE(cursor) !== SIG_CD_HEADER) {
      break;
    }
    const method = cdBuf.readUInt16LE(cursor + 10);
    let compSize = cdBuf.readUInt32LE(cursor + 20);
    let uncompSize = cdBuf.readUInt32LE(cursor + 24);
    const nameLen = cdBuf.readUInt16LE(cursor + 28);
    const extraLen = cdBuf.readUInt16LE(cursor + 30);
    const commentLen = cdBuf.readUInt16LE(cursor + 32);
    let localOffset = cdBuf.readUInt32LE(cursor + 42);
    const name = cdBuf.subarray(cursor + 46, cursor + 46 + nameLen).toString("utf8");

    if (
      extraLen > 0 &&
      (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff)
    ) {
      const extraBuf = cdBuf.subarray(cursor + 46 + nameLen, cursor + 46 + nameLen + extraLen);
      const z64 = parseZip64Extra(
        extraBuf,
        uncompSize === 0xffffffff,
        compSize === 0xffffffff,
        localOffset === 0xffffffff,
      );
      if (z64.compSize !== undefined) compSize = z64.compSize;
      if (z64.uncompSize !== undefined) uncompSize = z64.uncompSize;
      if (z64.localOffset !== undefined) localOffset = z64.localOffset;
    }

    entries.set(name, { method, compSize, uncompSize, localOffset });
    cursor += 46 + nameLen + extraLen + commentLen;
    parsed += 1;
  }
  return entries;
}

function locateEocd(tailBuf) {
  for (let i = tailBuf.length - 22; i >= 0; i -= 1) {
    if (tailBuf.readUInt32LE(i) === SIG_EOCD) {
      return i;
    }
  }
  return -1;
}

/**
 * Inspect the first 8 bytes of a PPTX file to classify readability without loading the file.
 * @param {string} filePath
 * @returns {Promise<{ status: "ready"|"protected"|"unavailable", sizeBytes: number, reason?: string }>}
 */
export async function inspectPptxFileHeader(filePath) {
  let fh;
  try {
    fh = await open(filePath, "r");
    const st = await fh.stat();
    if (st.size < 22) {
      return { status: "unavailable", sizeBytes: st.size, reason: "File is too small to be a PPTX archive." };
    }
    const header = Buffer.alloc(8);
    const { bytesRead } = await fh.read(header, 0, 8, 0);
    if (bytesRead < 4) {
      return { status: "unavailable", sizeBytes: st.size, reason: "Unable to read file header." };
    }
    if (header.subarray(0, 4).equals(SIG_PK_BYTES)) {
      return { status: "ready", sizeBytes: st.size };
    }
    if (bytesRead >= 8 && header.subarray(0, 8).equals(SIG_OLE2_BYTES)) {
      return {
        status: "protected",
        sizeBytes: st.size,
        reason: "Protected or RMS/DRM-encrypted Office container (OLE2).",
      };
    }
    return {
      status: "unavailable",
      sizeBytes: st.size,
      reason: `Unsupported file signature (0x${header.subarray(0, 4).toString("hex")}).`,
    };
  } catch (err) {
    return {
      status: "unavailable",
      sizeBytes: 0,
      reason: err?.code ? `File unavailable (${err.code})` : (err?.message ?? "File unavailable"),
    };
  } finally {
    if (fh) {
      await fh.close().catch(() => {});
    }
  }
}

/**
 * Open a PPTX file from disk with Random-Access ZIP reading (supports 640MB+ decks with minimal RAM).
 * Always call `archive.close()` in a `finally` block.
 * @param {string} filePath
 */
export async function openPptxArchiveFromFile(filePath) {
  const fh = await open(filePath, "r");
  try {
    const st = await fh.stat();
    const fileSize = st.size;
    if (fileSize < 22) {
      throw new Error("Invalid PPTX archive: file smaller than ZIP EOCD.");
    }

    const tailLen = Math.min(fileSize, 65557);
    const tailStart = fileSize - tailLen;
    const tailBuf = Buffer.alloc(tailLen);
    await fh.read(tailBuf, 0, tailLen, tailStart);

    const relEocd = locateEocd(tailBuf);
    if (relEocd < 0) {
      throw new Error("Invalid PPTX archive: ZIP EOCD signature not found.");
    }

    let cdCount = tailBuf.readUInt16LE(relEocd + 10);
    let cdSize = tailBuf.readUInt32LE(relEocd + 12);
    let cdOffset = tailBuf.readUInt32LE(relEocd + 16);

    // Handle ZIP64 if any EOCD field is saturated
    if (cdCount === 0xffff || cdSize === 0xffffffff || cdOffset === 0xffffffff) {
      const locatorPos = relEocd - 20;
      if (locatorPos >= 0 && tailBuf.readUInt32LE(locatorPos) === SIG_ZIP64_LOCATOR) {
        const z64EocdOffset = readUInt64LEAsNumber(tailBuf, locatorPos + 8);
        const z64Buf = Buffer.alloc(56);
        await fh.read(z64Buf, 0, 56, z64EocdOffset);
        if (z64Buf.readUInt32LE(0) === SIG_ZIP64_EOCD) {
          cdCount = readUInt64LEAsNumber(z64Buf, 32);
          cdSize = readUInt64LEAsNumber(z64Buf, 40);
          cdOffset = readUInt64LEAsNumber(z64Buf, 48);
        }
      }
    }

    const cdBuf = Buffer.alloc(cdSize);
    await fh.read(cdBuf, 0, cdSize, cdOffset);
    const entries = parseCentralDirectory(cdBuf, cdCount);

    async function readBuffer(name) {
      const meta = entries.get(name);
      if (!meta) return null;
      const lh = Buffer.alloc(30);
      await fh.read(lh, 0, 30, meta.localOffset);
      if (lh.readUInt32LE(0) !== SIG_LOCAL_HEADER) {
        return null;
      }
      const ln = lh.readUInt16LE(26);
      const ex = lh.readUInt16LE(28);
      const dataStart = meta.localOffset + 30 + ln + ex;
      const compBuf = Buffer.alloc(meta.compSize);
      await fh.read(compBuf, 0, meta.compSize, dataStart);
      if (meta.method === 0) return compBuf;
      if (meta.method === 8) return inflateRawSync(compBuf);
      throw new Error(`Unsupported ZIP compression method ${meta.method} for entry ${name}`);
    }

    async function readText(name) {
      const raw = await readBuffer(name);
      return raw ? raw.toString("utf8") : null;
    }

    return {
      sourceKind: "file",
      sourcePath: filePath,
      sizeBytes: fileSize,
      names: [...entries.keys()],
      has(name) {
        return entries.has(name);
      },
      entryMeta(name) {
        return entries.get(name) ?? null;
      },
      readBuffer,
      readText,
      async close() {
        await fh.close().catch(() => {});
      },
    };
  } catch (err) {
    await fh.close().catch(() => {});
    throw err;
  }
}

/**
 * Synchronous in-memory Buffer reader (preserves synchronous compatibility for small buffers and CLI tests).
 * @param {Buffer|Uint8Array} buffer
 */
export function openPptxArchiveFromBufferSync(buffer) {
  const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
  const tailLen = Math.min(buf.length, 65557);
  const tailStart = buf.length - tailLen;
  const tailBuf = buf.subarray(tailStart);
  const relEocd = locateEocd(tailBuf);
  if (relEocd < 0) {
    throw new Error("Invalid PPTX archive: EOCD signature not found.");
  }

  let cdCount = tailBuf.readUInt16LE(relEocd + 10);
  let cdSize = tailBuf.readUInt32LE(relEocd + 12);
  let cdOffset = tailBuf.readUInt32LE(relEocd + 16);

  if (cdCount === 0xffff || cdSize === 0xffffffff || cdOffset === 0xffffffff) {
    const locatorPos = relEocd - 20;
    if (locatorPos >= 0 && tailBuf.readUInt32LE(locatorPos) === SIG_ZIP64_LOCATOR) {
      const z64Offset = readUInt64LEAsNumber(tailBuf, locatorPos + 8);
      if (z64Offset + 56 <= buf.length && buf.readUInt32LE(z64Offset) === SIG_ZIP64_EOCD) {
        cdCount = readUInt64LEAsNumber(buf, z64Offset + 32);
        cdSize = readUInt64LEAsNumber(buf, z64Offset + 40);
        cdOffset = readUInt64LEAsNumber(buf, z64Offset + 48);
      }
    }
  }

  const cdBuf = buf.subarray(cdOffset, cdOffset + cdSize);
  const entries = parseCentralDirectory(cdBuf, cdCount);

  function readBufferSync(name) {
    const meta = entries.get(name);
    if (!meta) return null;
    const off = meta.localOffset;
    if (off + 30 > buf.length || buf.readUInt32LE(off) !== SIG_LOCAL_HEADER) {
      return null;
    }
    const ln = buf.readUInt16LE(off + 26);
    const ex = buf.readUInt16LE(off + 28);
    const dataStart = off + 30 + ln + ex;
    const compData = buf.subarray(dataStart, dataStart + meta.compSize);
    if (meta.method === 0) return Buffer.from(compData);
    if (meta.method === 8) return inflateRawSync(compData);
    throw new Error(`Unsupported ZIP compression method ${meta.method} for entry ${name}`);
  }

  function readTextSync(name) {
    const raw = readBufferSync(name);
    return raw ? raw.toString("utf8") : null;
  }

  return {
    sourceKind: "buffer",
    sizeBytes: buf.length,
    names: [...entries.keys()],
    has(name) {
      return entries.has(name);
    },
    entryMeta(name) {
      return entries.get(name) ?? null;
    },
    readBufferSync,
    readTextSync,
    async readBuffer(name) {
      return readBufferSync(name);
    },
    async readText(name) {
      return readTextSync(name);
    },
    async close() {},
  };
}

/**
 * Wrap a lightweight browser File.slice()-extracted XML packet into the same archive interface.
 * @param {{ entries?: Record<string, string>, binaryEntries?: Record<string, string>, sizeBytes?: number }} packet
 */
export function openPptxArchiveFromPacket(packet = {}) {
  const textMap = new Map(Object.entries(packet.entries ?? {}));
  const binMap = new Map();
  for (const [k, b64] of Object.entries(packet.binaryEntries ?? {})) {
    if (typeof b64 === "string" && b64.length > 0) {
      binMap.set(k, Buffer.from(b64, "base64"));
    }
  }
  const allNames = [...new Set([...textMap.keys(), ...binMap.keys()])];

  return {
    sourceKind: "packet",
    sizeBytes: Number(packet.sizeBytes ?? 0),
    names: allNames,
    has(name) {
      return textMap.has(name) || binMap.has(name);
    },
    entryMeta() {
      return null;
    },
    async readBuffer(name) {
      if (binMap.has(name)) return binMap.get(name);
      if (textMap.has(name)) return Buffer.from(textMap.get(name), "utf8");
      return null;
    },
    async readText(name) {
      if (textMap.has(name)) return textMap.get(name);
      if (binMap.has(name)) return binMap.get(name).toString("utf8");
      return null;
    },
    async close() {},
  };
}
