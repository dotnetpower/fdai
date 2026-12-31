// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Rules that compare a detail panel with the row that was clicked to open it. Pure functions, so
// `lite_drawers_rules.test.cjs` can check them without a browser.
//
// The rules know nothing about single screens. They look for facts that contradict the row
// (another row's number, another date) and for text an operator cannot read (codes, wrong language).

const clean = (text) => String(text || "").replace(/\s+/g, " ").trim();
const pad = (n) => String(n).padStart(2, "0");
const unique = (list) => [...new Set(list)];

// "2026-11-07 09:14:03", "11/07 09:14", "11. 7. 09:14" and "11월 7일 09:14" name the same minute.
const MOMENT = /(?:\d{4}\s*[-./년]\s*)?(\d{1,2})\s*[-./월]\s*(\d{1,2})(?:\s*일|\.)?[,T\s]+(?:(오전|오후)\s*)?(\d{1,2}):(\d{2})(?::\d{2})?(?:\s*(AM|PM))?/gi;

function moments(text) {
  const found = [];
  for (const [, month, day, ko, hour, minute, en] of clean(text).matchAll(MOMENT)) {
    let h = Number(hour);
    const half = ko === "오후" || /pm/i.test(en || "") ? 12 : ko || en ? 0 : null;
    if (half !== null) h = (h % 12) + half;
    if (Number(month) <= 12 && Number(day) <= 31) found.push(`${pad(month)}/${pad(day)} ${pad(h)}:${minute}`);
  }
  return unique(found);
}

// Only numbers long enough to belong to one row: 1,234 or 1234.5 or 12.34%.
function figures(text) {
  return unique([...clean(text).matchAll(/(?<![\w.,/:-])(\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+\.\d{2,}(?=\s*%))(?![\w:/-])/g)].map((m) => m[1]));
}

const SHAPES = { "time": moments, "number": figures };

const RAW_CODES = [
  ["resource path", /\/subscriptions\/[^\s]+/i],
  ["id", /\b[0-9a-f]{8}[- ][0-9a-f]{4}[- ][0-9a-f]{4}\b/i],
  ["internal code", /(?<![\w./@(-])[a-z][a-z0-9]*(?:_[a-z0-9]+)+(?![\w./@-])/],
  ["event code", /(?<![\w./@-])(?:object|incident|action|finding|policy|event|approval|alert|audit|chat|resource)\.[a-z_]+(?:\.[a-z_]+)*(?![\w/@-])/],
  ["template leftover", /\bundefined\b|\[object Object\]|\bNaN\b|\{\{|\$\{/],
];

// Labels that name the time of the clicked item itself, unlike "first seen" or "next check".
const OWN_TIME = /^(?:근거|관측|발생|기록|탐지|감지)?\s*시각$|^(?:observed|occurred|recorded|detected|evidence)?\s*(?:at|time)$/i;

const ENGLISH_WORDS = /\b(?:the|is|are|was|were|this|that|of|to|for|with|within|no|not|has|have|from|by|when|which)\b/gi;

// Where the Console keeps what a person wrote or a conversation said. It stays in the words of its author.
const WRITTEN = [
  [/\/chat\/sessions/, /(^|\.)(display_)?title$|_message$|_answer$/],
  [/\/chat\/memory$/, /\.content$/],
  [/\/settings\/memory$/, /\.body$/],
  [/\/evidence\/conversations/, /\.summary$/],
  [/\/agents\/handover$/, /\.stewards\[\]\.id$|\.steward_overrides\.\w+\.(primary|backup)$/],
  [/\/advisor\//, /\.service_health_events\[\]\.title$/],
  [/\/governance\/(documents|knowledge)/, /\.(documents|files)\[\]\./],
];
const HANGUL = /[가-힣]{2,}/;
const LETTERS = /[A-Za-z가-힣]{2,}/;
const bare = (text) => String(text).replace(/[#*_`>|"'“”‘’]|^\s*(?:-|\d+\.)\s+/g, " ").replace(/\s+/g, " ").trim();

/** The lines that a person or Azure wrote, in one answer of the server. */
function writtenLines(address, answer) {
  const rule = WRITTEN.find(([path]) => path.test(address.split("?")[0]));
  const found = [];
  const walk = (value, at) => {
    if (Array.isArray(value)) value.forEach((entry) => walk(entry, `${at}[]`));
    else if (value && typeof value === "object") Object.entries(value).forEach(([key, entry]) => walk(entry, `${at}.${key}`));
    else if (typeof value === "string" && LETTERS.test(value) && rule[1].test(at)) {
      const lines = value.split("\n").map(bare).filter(Boolean);
      // The Console shows the lines of one paragraph after each other, so the whole text counts too.
      found.push(...lines.filter((line) => LETTERS.test(line)), ...(lines.length > 1 ? [lines.join(" ")] : []));
    }
  };
  if (rule) walk(answer, "");
  return found;
}

/** The names of Azure resources, resource groups and tags in one answer. They may look like internal codes. */
function azureNames(answer) {
  const names = new Set();
  const walk = (value, key) => {
    if (Array.isArray(value)) value.forEach((entry) => walk(entry, key));
    else if (value && typeof value === "object") Object.entries(value).forEach(([name, entry]) => walk(entry, name));
    else if (typeof value === "string") {
      if (/^(?:resource_group|resource_name|rg|tag_name)$/.test(key)) names.add(value.toLowerCase());
      const [, own] = value.split(/resource-?groups?\//i);
      if (own) own.split(/[\s/?&#]/).forEach((part) => part && names.add(part.toLowerCase()));
    }
  };
  walk(answer, "");
  return names;
}

/** Whether this place of the text is a name, or a part of one. A name may contain an ID that Azure made. */
function partOfName(code, index, input, names) {
  const [line, end] = [input.toLowerCase(), index + code.length];
  return [...names].some((name) => {
    if (!name.includes(code.toLowerCase())) return false;
    for (let at = line.indexOf(name); at >= 0 && at <= index; at = line.indexOf(name, at + 1)) if (at + name.length >= end) return true;
    return false;
  });
}

const quoted = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Whether a line only repeats what a person wrote: a whole line of it, a long part of it, its shortened
 * start, or such text as a word of our own English sentence, as the name of a person is.
 */
function isWritten(line, written) {
  const parts = (text) => text.split(/ · |: /).filter((part) => HANGUL.test(part));
  const known = (text) => {
    const start = bare(text).replace(/(?:…|\.\.\.)$/, "").trim();
    return written.some((own) => own === start || (start.length >= 10 && own.includes(start)));
  };
  if (known(line) || parts(line).every(known)) return true;
  return !HANGUL.test(written.reduce((left, own) => left.replace(new RegExp(`(?<![가-힣])${quoted(own)}(?![가-힣])`, "g"), " "), bare(line)));
}

function wrongLanguage(text, lang, written = []) {
  if (lang === "en") {
    const lines = String(text).split("\n").filter((line) => line.trim());
    return lines.find((line) => HANGUL.test(line) && !isWritten(line, written)) || "";
  }
  for (const run of String(text).match(/[A-Za-z][A-Za-z0-9 ,.'’()/:-]{24,}/g) || []) {
    if (!written.some((own) => own.includes(bare(run))) && run.trim().split(/\s+/).length >= 5 && (run.match(ENGLISH_WORDS) || []).length >= 2) return run.trim();
  }
  return "";
}

// A row is named in the panel when the panel repeats one of its lines, one of its long words, one of
// its numbers or moments, or most words of one line.
function named(row, panel) {
  const body = clean(panel).toLowerCase();
  const lines = String(row).split(/\n|\t/).map((line) => clean(line).toLowerCase()).filter((line) => /[a-z가-힣]{2,}/.test(line));
  if (!lines.length || [figures, moments].some((read) => read(row).some((value) => read(panel).includes(value)))) return true;
  // A row that is one short word, such as the name of a package.
  if (lines.length === 1 && /^[a-z][a-z0-9.+-]*$/.test(lines[0]) && new RegExp(`(?<![\\w가-힣-])${quoted(lines[0])}(?![\\w가-힣-])`).test(body)) return true;
  return lines.some((line) => {
    if (line.length >= 4 && body.includes(line)) return true;
    const words = line.split(/[\s·,()]+/).filter((word) => /[a-z가-힣]/.test(word) && word.length >= 2);
    if (words.some((word) => word.length >= (/[가-힣]/.test(word) ? 4 : 6) && body.includes(word))) return true;
    return words.length >= 2 && words.filter((word) => body.includes(word)).length >= words.length / 2;
  });
}

/**
 * @param {{row: string, siblings: string[], panel: string, readable?: string, facts?: string[][], lang?: string}} item
 *   `panel` is all visible text of the panel, `readable` leaves out folded and code blocks,
 *   `facts` are the label and value pairs of the panel, `written` are the lines of writtenLines() and the
 *   parts of the panel that hold a conversation, `names` are those of azureNames().
 * @returns {{rule: string, detail: string}[]}
 */
function comparePanel({ row, siblings = [], panel, readable = panel, facts = [], lang = "ko", written = [], names = new Set() }) {
  const findings = [];
  const add = (rule, text) => {
    const detail = clean(text).slice(0, 160);
    if (!findings.some((f) => f.rule === rule && f.detail === detail)) findings.push({ rule, detail });
  };
  if (clean(panel).length < 30) {
    add("empty", `the panel only says "${clean(panel)}"`);
    return findings;
  }
  if (!named(row, panel)) add("other-subject", `nothing in the panel names the row "${clean(row).slice(0, 80)}"`);
  for (const [shape, read] of Object.entries(SHAPES)) {
    const own = read(row);
    const shown = read(panel);
    if (!own.length || !shown.length || own.some((value) => shown.includes(value))) continue;
    const others = siblings.filter((text) => text !== row).flatMap(read);
    const foreign = shown.find((value) => others.includes(value));
    if (foreign) add("other-row-value", `${shape} ${foreign} belongs to another row; this row says ${own.join(", ")}`);
    else add("row-value-missing", `the row says ${shape} ${own.join(", ")}, the panel says ${shown.slice(0, 3).join(", ")}`);
  }
  // The right value somewhere in the panel does not excuse a wrong one next to a label.
  for (const [label, value] of facts) {
    const ownFigures = figures(row);
    const foreign = figures(value).filter((n) => !ownFigures.includes(n) && siblings.some((text) => text !== row && figures(text).includes(n)));
    if (ownFigures.length && foreign.length && !figures(value).some((n) => ownFigures.includes(n))) {
      add("other-row-value", `"${label}" says ${value}, which belongs to another row; this row says ${ownFigures.join(", ")}`);
    }
    const [own, shown] = [moments(row), moments(value)];
    if (OWN_TIME.test(label) && own.length === 1 && shown.length === 1 && own[0] !== shown[0]) {
      add("other-time", `"${label}" says ${value}, the row says ${own[0]}`);
    }
  }
  for (const [what, pattern] of RAW_CODES) {
    // The name of a tag stands next to the word tag.
    const hit = [...String(readable).matchAll(new RegExp(pattern, `g${pattern.flags}`))].find(({ 0: code, index, input }) => !partOfName(code, index, input, names)
      && !/(?:태그|\btags?)\s*['"]?$/i.test(input.slice(0, index)) && !/^['"]?\s*(?:태그|tags?\b)/i.test(input.slice(index + code.length)));
    if (hit) add("raw-code", `${what}: ${hit[0]}`);
  }
  const foreignText = wrongLanguage(readable, lang, written);
  if (foreignText) add("wrong-language", foreignText);
  return findings;
}

/** Different rows that open word for word the same panel. */
function samePanels(items) {
  const findings = [];
  const seen = new Map();
  const subject = (row) => clean(row).replace(/[\d.,:%]+/g, "#").slice(0, 16);
  for (const item of items) {
    const body = `${item.kind}|${clean(item.panel)}`;
    if (!clean(item.panel)) continue;
    const first = seen.get(body);
    if (first && subject(first.row) !== subject(item.row)) findings.push({ item, rule: "same-panel", detail: `same text as for "${clean(first.row).slice(0, 80)}"` });
    else if (!first) seen.set(body, item);
  }
  return findings;
}

module.exports = { RAW_CODES, clean, moments, figures, named, wrongLanguage, writtenLines, azureNames, comparePanel, samePanels };
