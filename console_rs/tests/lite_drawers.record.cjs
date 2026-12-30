// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Writes the invented answers of the lite drawer check from the shape of a running console.
//
// Run: node console_rs/tests/lite_drawers.record.cjs http://localhost:5290 [--add /governance/rules,...]
//   --add   open only these addresses ("?tab=" is allowed) and keep every answer that is already in the file
// Only GET is used. Nothing private may reach the file: a word stays only when the tracked sources
// of this repository already contain it. Every other word, id, address, number of three or more
// digits and moment is replaced, always by the same substitute, so rows and panels still agree.
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { execFileSync } = require("node:child_process");

const ROOT = path.join(__dirname, "../..");
const LITE_FILE = path.join(__dirname, "lite_drawers.fixtures.json");
const SOURCES = ["console_rs/src", "console_rs/templates", "console_rs/assets", "config", "rule-catalog", "crates"];
const KEEP_ROWS = 4;
// The recorded moment becomes this one, and every other moment keeps its distance from it.
const FIXED_NOW = Date.parse("2026-11-04T03:00:00Z");
// A word with inner marks is one name: "vm-example-01" is not three known words.
// Being in the sources is not enough for names of people, machines and places.
const PRIVATE = (word) => /@/.test(word)
  || word.toLowerCase().includes(os.userInfo().username.toLowerCase())
  || (/-/.test(word) && (/\d/.test(word) || /(?:korea|japan|asia|europe|us)(?:central|south|north|east|west)|(?:central|south|north|east|west)(?:us|europe)/i.test(word)))
  || /\.(?:io|com|net|app|local)$/i.test(word);
const WORD = /[\p{L}\p{N}]+(?:[-_.@+][\p{L}\p{N}]+)*/gu;
const UNIT = "(?:건|개|종|회|명|대|곳|행|초|분|일|배)[가-힣]{0,2}";
const COUNT = new RegExp(`(?<![\\p{L}\\p{N}._-])(\\d{1,3}(?:,\\d{3})+)(${UNIT})?(?![\\p{L}\\p{N}_-])`, "gu");
const COUNTED = new RegExp(`^(\\d+)(${UNIT})$`, "u");
const ISO = /\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?/g;
const DAY = /\b20\d{2}-\d{2}-\d{2}\b/g;
const KST = /(20\d{2})\. ?(\d{1,2})\. ?(\d{1,2})\. (\d{2}):(\d{2}):(\d{2})( KST)?/g;
const two = (n) => String(n).padStart(2, "0");

function knownWords() {
  const text = execFileSync("git", ["grep", "-hI", "", "--", ...SOURCES], { cwd: ROOT, maxBuffer: 1 << 30, encoding: "utf8" });
  return new Set((text.match(WORD) || []).map((w) => w.toLowerCase()));
}

function invent(known, recordedAt) {
  const shift = FIXED_NOW - recordedAt;
  const names = new Map();
  const numbers = new Map();
  const moved = (ms) => new Date(ms + shift);
  const name = (word) => {
    const key = word.toLowerCase();
    if (!names.has(key)) names.set(key, /@/.test(word) ? `person${names.size + 1}@example.com` : `sample-${names.size + 1}`);
    return names.get(key);
  };
  const number = (digits) => {
    if (!numbers.has(digits)) {
      // Same length and never the recorded value; the step keeps different numbers different.
      const low = 10 ** (digits.length - 1);
      numbers.set(digits, String(low + ((Number(digits) * 7 + 13 + numbers.size) % (9 * low))));
    }
    return numbers.get(digits);
  };
  const text = (value) => {
    const kept = [];
    const keep = (s) => `\u0001${String.fromCharCode(0xe000 + kept.push(s) - 1)}\u0001`;
    return value
      .replace(ISO, (m) => {
        const at = Date.parse(/Z|[+-]\d{2}:?\d{2}$/.test(m) ? m : `${m.replace(" ", "T")}Z`);
        return Number.isNaN(at) ? m : keep(moved(at).toISOString());
      })
      .replace(DAY, (m) => keep(moved(Date.parse(`${m}T12:00:00Z`)).toISOString().slice(0, 10)))
      .replace(KST, (_, y, mo, d, h, mi, s, zone) => {
        const at = new Date(moved(Date.UTC(y, mo - 1, d, h, mi, s)));
        return keep(`${at.getUTCFullYear()}. ${two(at.getUTCMonth() + 1)}. ${two(at.getUTCDate())}. ${two(at.getUTCHours())}:${two(at.getUTCMinutes())}:${two(at.getUTCSeconds())}${zone || ""}`);
      })
      .replace(/\b[0-9a-f]{8}([- ])[0-9a-f]{4}\1[0-9a-f]{4}\1[0-9a-f]{4}\1[0-9a-f]{12}\b/gi, (m, gap) => {
        const key = `id:${m.replace(/ /g, "-").toLowerCase()}`;
        if (!names.has(key)) names.set(key, names.size + 1);
        return keep(`00000000-0000-0000-0000-${String(names.get(key)).padStart(12, "0")}`.replace(/-/g, gap));
      })
      .replace(/\b\d{1,3}(?:\.\d{1,3}){3}\b/g, () => keep("192.0.2.10"))
      .replace(COUNT, (_, digits, unit = "") => keep(Number(number(digits.replace(/,/g, ""))).toLocaleString("en-US") + unit))
      .replace(WORD, (m) => {
        if (/^\d+$/.test(m)) return m.length < 3 ? m : number(m);
        if (/^\d+\.\d+$/.test(m)) return m;
        // A count with its Korean unit ("335건을") is a number, not a name: as a name it would no longer be translated.
        const counted = m.match(COUNTED);
        if (counted) return `${counted[1].length < 3 ? counted[1] : number(counted[1])}${counted[2]}`;
        return known.has(m.toLowerCase()) && !PRIVATE(m) ? m : name(m);
      })
      .replace(/\u0001(.)\u0001/gu, (_, c) => kept[c.charCodeAt(0) - 0xe000]);
  };
  const walk = (value) => {
    if (typeof value === "string") return text(value);
    if (typeof value === "number") {
      const n = Math.abs(value);
      if (Number.isInteger(value) && n > 1e12) return value + shift;
      if (Number.isInteger(value) && n >= 100) return Math.sign(value) * Number(number(String(n)));
      return Number.isInteger(value) ? value : Number(value.toFixed(4));
    }
    if (Array.isArray(value)) return value.slice(0, KEEP_ROWS).map(walk);
    if (value && typeof value === "object") {
      const keys = Object.keys(value);
      // An object used as a map by id is a list too.
      const listed = keys.length > 40 ? keys.slice(0, KEEP_ROWS) : keys;
      return Object.fromEntries(listed.map((key) => [known.has(key.toLowerCase()) && !PRIVATE(key) ? key : text(key), walk(value[key])]));
    }
    return value;
  };
  return walk;
}

async function record(source, added, FILE = LITE_FILE) {
  const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
  const { liteScreens } = require("./lite_drawers_browser.check.cjs");
  const server = await startServer({ runtimeAssets: true });
  const browser = await loadPlaywright().chromium.launch();
  const recorded = {};
  const recordedAt = Date.now();
  const queue = added || liteScreens();
  await Promise.all(Array.from({ length: 5 }, async () => {
    while (queue.length) {
      const screen = queue.shift();
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: "ko-KR" });
      await context.route("**/api/**", async (route) => {
        if (route.request().method() !== "GET") return route.abort();
        const url = new URL(route.request().url());
        const key = url.pathname + url.search;
        if (/\/stream|\/pulse$/.test(url.pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
        const reply = await fetch(source + key);
        const body = await reply.text();
        try {
          if (reply.ok) recorded[key] = JSON.parse(body);
        } catch (_) {
          // Not JSON: the check answers it with 503 like any unknown address.
        }
        return route.fulfill({ status: reply.status, contentType: "application/json", body }).catch(() => {});
      });
      const page = await context.newPage();
      await page.goto(`http://127.0.0.1:${server.address().port}${screen}`);
      await page.waitForTimeout(6000);
      await context.close();
    }
  }));
  await browser.close();
  server.closeAllConnections();
  server.close();
  const walk = invent(knownWords(), recordedAt);
  const kept = added && fs.existsSync(FILE) ? JSON.parse(fs.readFileSync(FILE, "utf8")) : {};
  const invented = Object.fromEntries(Object.keys(recorded).sort().map((key) => [key, walk(recorded[key])]));
  const all = { ...invented, ...kept };
  const answers = Object.fromEntries(Object.keys(all).sort().map((key) => [key, all[key]]));
  fs.writeFileSync(FILE, `{\n${Object.entries(answers).map(([key, value]) => `${JSON.stringify(key)}: ${JSON.stringify(value)}`).join(",\n")}\n}\n`);
  console.log(`${Object.keys(answers).length} answers, ${Math.round(fs.statSync(FILE).size / 1024)} KiB`);
}

module.exports = { invent, knownWords, FIXED_NOW, FILE: LITE_FILE, record };

if (require.main === module) record(process.argv[2], process.argv[3] === "--add" ? process.argv[4].split(",") : null).then(() => process.exit(0));
