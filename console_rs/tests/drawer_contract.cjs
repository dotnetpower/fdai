// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Reads the open detail panel of a page and lists what a reader would stumble over.
// Works for all three kinds: the shared drawer, the floating drawer and the inline inspector.
//
//   const { drawerProblems } = require("./drawer_contract.cjs");
//   await page.click(row);
//   check("row opens a complete panel", (await drawerProblems(page)).length === 0, ...);
//
// options: { lang: "ko" | "en", needsNext, expect: ["text of the clicked row", ...] }
//   needsNext: the panel must say what to do now, or that nothing has to be done.
//   expect: the name, number and time of the clicked row; the panel must show the same values.
const LOADING = '[aria-busy="true"], .cs-skeleton, .ov-dr-skeleton';

function readPanel({ loading }) {
  const visible = (el) => Boolean(el && el.getClientRects().length && el.checkVisibility());
  const shared = document.getElementById("fdaiDrawerBackdrop");
  const float = document.getElementById("fdaiFloatDrawer");
  const inline = document.querySelector(".is-float-open");
  const panel = [shared && !shared.hidden ? shared.querySelector(".drawer-panel") : null, float && !float.hidden ? float : null, inline].find(visible);
  if (!panel) return null;
  const words = (el) => (el.innerText || "").replace(/\s+/g, " ").trim();
  const heading = Array.from(panel.querySelectorAll("#fdaiDrawerTitle, [id*='Title'], h2, h3, h4")).find((el) => visible(el) && words(el));
  // What a person typed or a machine named is data; it may hold any letters or codes.
  const copy = panel.cloneNode(true);
  copy.querySelectorAll("details:not([open]) > :not(summary), code, pre, [data-fact-value], script, style").forEach((n) => n.remove());
  copy.style.cssText = "position:absolute;left:-9999px;display:block";
  document.body.append(copy);
  const prose = copy.innerText || "";
  copy.remove();
  const sections = Array.from(panel.querySelectorAll(".ov-dr-section")).filter(visible).map((sec) => {
    const title = sec.querySelector(".ov-dr-sec-title");
    const head = title ? words(title.closest(".ov-dr-sec-head") || title) : "";
    return { title: title ? words(title) : "", body: words(sec).replace(head, "").trim() };
  });
  return {
    title: heading ? words(heading) : "",
    prose,
    loading: Array.from(panel.querySelectorAll(loading)).filter(visible).length,
    sections,
    next: Boolean(panel.querySelector('[data-drawer-block="actions"] .ov-dr-steps, [data-drawer-block="actions"] .ov-dr-text, [data-drawer-block="actions"] .ov-dr-action, .drawer-next-actions:not([hidden]) *')),
    deadLinks: Array.from(panel.querySelectorAll("a")).filter((a) => visible(a) && !a.getAttribute("href")).map(words),
    small: Array.from(panel.querySelectorAll("*")).filter((el) => visible(el) && Array.from(el.childNodes).some((n) => n.nodeType === 3 && n.data.trim()) && parseFloat(getComputedStyle(el).fontSize) < 12).map(words).slice(0, 3),
    overflow: Array.from(panel.querySelectorAll(".drawer-body, .drawer-foot, .drawer-head")).some((el) => el.scrollWidth > el.clientWidth + 1),
  };
}

const RAW_TEXT = [
  [/\bundefined\b|\bnull\b|\bNaN\b|\[object Object\]/, "a programming value"],
  [/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/i, "a full machine identifier"],
  [/\/subscriptions\/\S+/i, "a full resource path"],
  [/\bHTTP \d{3}\b/, "a server code"],
  [/\b[a-z]+(?:_[a-z0-9]+)+\b/, "a code name"],
];

function problemsIn(panel, { lang = "ko", needsNext = false, expect = [] } = {}) {
  if (!panel) return ["no detail panel is open"];
  const out = [];
  if (!panel.title || /^(상세 보기|상세 내용|Details)$/.test(panel.title)) out.push("the title does not name the item");
  if (panel.loading) out.push("still loading");
  if (panel.prose.replace(/\s+/g, "").length < panel.title.replace(/\s+/g, "").length + 20) out.push("almost empty");
  RAW_TEXT.forEach(([re, what]) => {
    const hit = panel.prose.match(re);
    if (hit) out.push(`shows ${what}: ${hit[0].slice(0, 60)}`);
  });
  panel.sections.forEach((s) => {
    if (!s.title) out.push("a section without a heading");
    else if (/[?？]$/.test(s.title)) out.push(`a question as heading: ${s.title}`);
    if (!s.body) out.push(`an empty section: ${s.title}`);
  });
  const names = panel.sections.map((s) => s.title);
  names.filter((n, i) => names.indexOf(n) !== i).forEach((n) => out.push(`the same section twice: ${n}`));
  const flat = panel.prose.replace(/\s+/g, " ");
  expect.filter((v) => !flat.includes(String(v).replace(/\s+/g, " ").trim())).forEach((v) => out.push(`does not show the clicked value: ${v}`));
  if (needsNext && !panel.next) out.push("no next step");
  panel.deadLinks.forEach((t) => out.push(`a link that goes nowhere: ${t}`));
  if (panel.small.length) out.push(`text under 12px: ${panel.small.join(" | ")}`);
  if (panel.overflow) out.push("content is wider than the panel");
  if (lang === "en") {
    const korean = panel.prose.match(/[가-힣][가-힣 ]*/);
    if (korean) out.push(`Korean text on the English screen: ${korean[0].trim().slice(0, 40)}`);
  }
  return out;
}

async function drawerProblems(page, options = {}) {
  await page.waitForFunction((sel) => {
    const open = document.querySelector("#fdaiDrawerBackdrop:not([hidden]), #fdaiFloatDrawer:not([hidden]), .is-float-open");
    return open && !Array.from(open.querySelectorAll(sel)).some((el) => el.checkVisibility());
  }, LOADING, { timeout: options.timeout || 8000 }).catch(() => {});
  return problemsIn(await page.evaluate(readPanel, { loading: LOADING }), options);
}

module.exports = { drawerProblems, problemsIn };
