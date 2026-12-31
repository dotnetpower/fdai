// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the screen text that a chat question carries (shell/02c-screen-text.js).
// Run: node console_rs/tests/chat_screen_text_browser.check.cjs
// Exit codes: 0 = passed, 1 = an assertion failed, 2 = needs-infrastructure (no Playwright or Chromium).
// All text is synthetic. It does not check a deployed server or a model.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const SCRIPT = fs.readFileSync(path.join(__dirname, "../assets/js/shell/02c-screen-text.js"), "utf8");
const PAGE = `<main>
  <h1>Alerts</h1><div style="display:none">hidden panel</div>
  <section><h2>Small part</h2><section><button id="inPart">Ask</button> inner</section></section>
  <table><tr><td>vm-a</td><td>open</td></tr></table>
</main>
<div id="fdaiDrawerBackdrop"><aside id="fdaiDrawerPanel">
  <button class="cs-btn cs-pin-btn">Pin</button>
  <section><h2>Drift of app-a</h2><p>Seen <b>13</b> times<script>secret()</script></p></section>
  <dl><dt>State</dt><dd>open</dd></dl>
  <button><b>vm-b</b><span>rg-b</span></button>
  <details><summary>Record</summary><p>caller-x</p></details>
  <input value="typed-secret"><p hidden>not shown</p>
  <section><button id="ask">Ask in chat</button></section>
  <div class="drawer-foot"><button id="fdaiDrawerAskChat">Ask about this item</button><button id="fdaiDrawerDismiss">Close</button></div>
</aside></div>
<div id="fdaiChatSidebar"><aside><button id="send">Send</button> earlier answer</aside></div>`;

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.log("needs-infrastructure: Playwright is not installed"); process.exit(2); }
  const browser = await playwright.chromium.launch().catch((error) => { console.log(`needs-infrastructure: ${error.message}`); process.exit(2); });
  try {
    const page = await browser.newPage();
    await page.setContent(PAGE);
    await page.addScriptTag({ content: SCRIPT });
    // The panel closes before the question is prepared, as in the console.
    const first = await page.evaluate(() => {
      document.getElementById("ask").click();
      document.getElementById("fdaiDrawerPanel").remove();
      window.fdaiScreenText.keep();
      document.getElementById("send").click();
      return window.fdaiScreenText.take();
    });
    assert.equal(first.item, true);
    assert.equal(first.cut, false);
    assert.deepEqual(first.text.split("\n"), ["Drift of app-a", "Seen 13 times", "State: open", "vm-b rg-b", "Record", "caller-x", "Ask in chat"]);

    const later = await page.evaluate(() => window.fdaiScreenText.take());
    assert.equal(later.item, false, "a later question may be about something else");
    assert.ok(later.text.includes("Drift of app-a") && later.text.includes("vm-a | open"));
    assert.ok(!/hidden panel|earlier answer|secret/.test(later.text));

    const forgotten = await page.evaluate(() => { window.fdaiScreenText.forget(); return window.fdaiScreenText.take(); });
    assert.ok(!forgotten.text.includes("Drift"), "a new conversation starts without the item of the last one");

    const part = await page.evaluate(() => { document.getElementById("inPart").click(); window.fdaiScreenText.keep(); return window.fdaiScreenText.take(); });
    assert.ok(part.item && part.text.startsWith("Small part"), "a small part of a screen brings what surrounds it");

    const long = await page.evaluate(() => {
      document.querySelector("main").innerHTML = "<p>row</p><p>other</p>".repeat(3000);
      window.fdaiScreenText.keep(true);
      return window.fdaiScreenText.take();
    });
    assert.ok(long.item && long.cut && long.text.length <= 6000);
    console.log("chat screen text: passed");
  } finally {
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exit(1); });
