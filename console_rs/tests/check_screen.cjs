// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Every check a redesigned Console Web screen has to pass, in one command.
//
// Run: node console_rs/tests/check_screen.cjs <screen>[,<screen>] [--data URL] [--out DIR]
//   <screen>     the last part of its address, for example workflow-builder
//   --data URL   also click the items of a running console, for example http://127.0.0.1:5290.
//                Only GET leaves the browser, so that console stays unchanged. Its answers are
//                private: never commit or publish the pictures.
//   --out DIR    where the pictures go (default: a new folder in the temporary directory)
//
// It runs: shared parts and text contracts, no function lost, detail panels (Korean, English and
// phone width), the one look (sizes, header, dates), and both themes in both languages and widths with a picture of each.
// Exit codes: 0 = everything passed, 1 = something failed, 2 = a check could not run, which is no pass.
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { liteScreens, SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");

const PARALLEL = 3;
const TESTS = __dirname;

function plan(argv) {
  const read = (name) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] || "" : "");
  const names = (argv[0] && !argv[0].startsWith("--") ? argv[0] : read("--screen")).split(",").filter(Boolean).map((n) => n.split("/").pop());
  const [lite, second] = [liteScreens(), SECOND_ROUND.screens()].map((screens) => names.filter((n) => screens.some((p) => p.endsWith(`/${n}`))));
  const unknown = names.filter((n) => !lite.includes(n) && !second.includes(n));
  const data = read("--data");
  const out = read("--out") || fs.mkdtempSync(path.join(os.tmpdir(), "fdai-screen-"));
  const steps = [["shared parts and text contracts", ["--test", ...fs.readdirSync(TESTS).filter((f) => f.endsWith(".test.cjs")).map((f) => path.join(TESTS, f))]]];
  for (const [round, own] of [["lite", lite], ["round_two", second]]) {
    if (!own.length) continue;
    const add = (what, file, ...more) => steps.push([`${what}: ${own.join(", ")}`, [path.join(TESTS, file), "--screen", own.join(","), ...more]]);
    add("no function lost", `${round}_features_browser.check.cjs`);
    add("detail panels, Korean", `${round}_drawers_browser.check.cjs`);
    add("detail panels, English", `${round}_drawers_browser.check.cjs`, "--lang", "en");
    add("detail panels, phone width", `${round}_drawers_browser.check.cjs`, "--width", "390");
    if (data) add("detail panels, real data", `${round}_drawers_browser.check.cjs`, "--data", data, "--per-kind", "10");
  }
  const standard = [...lite, ...second].filter((n) => n !== "chat" && !n.startsWith("components-"));
  if (standard.length) steps.push([`the one look: ${standard.join(", ")}`, [path.join(TESTS, "screen_standard_browser.check.cjs"), "--screen", standard.join(","), ...(data ? ["--data", data] : [])]]);
  steps.push([`themes, languages and widths: ${names.join(", ")}`, [path.join(TESTS, "screen_look.cjs"), "--screen", names.join(","), "--out", out]]);
  return { names, unknown, data, out, steps };
}

function start([what, args]) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, args, { stdio: ["ignore", "pipe", "pipe"] });
    let text = "";
    for (const stream of [child.stdout, child.stderr]) stream.on("data", (d) => { text += d; });
    child.on("close", (code) => resolve({ what, code: code ?? 2, text }));
  });
}

async function run(argv) {
  const { names, unknown, data, out, steps } = plan(argv);
  if (!names.length || unknown.length) {
    console.error(names.length ? `not a screen of the menu: ${unknown.join(", ")}` : "name a screen, for example: check_screen.cjs workflow-builder");
    return 2;
  }
  const queue = [...steps];
  const results = [];
  await Promise.all(Array.from({ length: PARALLEL }, async () => {
    while (queue.length) results.push(await start(queue.shift()));
  }));
  results.sort((a, b) => steps.findIndex(([w]) => w === a.what) - steps.findIndex(([w]) => w === b.what));
  for (const { what, code, text } of results) {
    console.log(`${code === 0 ? "ok" : code === 2 ? "could not run" : "not ok"} - ${what}`);
    if (code) console.log(text.split("\n").filter((l) => l.trim() && !/^ok |^ok$|^# |^TAP|^\s+(---|\.\.\.|duration_ms|type:)/.test(l)).slice(0, 60).map((l) => `    ${l}`).join("\n"));
  }
  console.log(`\nPictures to look at: ${out}`);
  if (!data) console.log("Not checked: real data. Run again with --data http://127.0.0.1:5290.");
  console.log("Not checked by any script: saving actions, role differences, the chat, and whether a first-time reader understands the screen.");
  return results.some((r) => r.code === 1) ? 1 : results.some((r) => r.code) ? 2 : 0;
}

module.exports = { plan };

if (require.main === module) run(process.argv.slice(2)).then((code) => process.exit(code));
