// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
/* What a calculation may use besides the language itself. */
const num = (value) => {
  if (typeof value === "number") return value;
  const text = String(value ?? "").replace(/\u2212/g, "-").replace(/,/g, "").trim();
  const found = /^[^\d.+-]{0,4}([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)\s*[^\d]*$/i.exec(text);
  return found ? Number(found[1]) : NaN;
};
/* Seconds since 1970. A time without a zone is taken as UTC, so differences stay right. */
const time = (value) => {
  const found = /^(\d{4})[-/.](\d{2})[-/.](\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2}(?:\.\d+)?))?)?\s*(Z|UTC|[+-]\d{2}:?\d{2})?$/.exec(String(value ?? "").trim());
  if (!found) return NaN;
  const [, y, mo, d, h = 0, mi = 0, s = 0, zone = ""] = found;
  const away = /^([+-])(\d{2}):?(\d{2})$/.exec(zone);
  const shift = away ? (away[1] === "-" ? -1 : 1) * (Number(away[2]) * 3600 + Number(away[3]) * 60) : 0;
  return Date.UTC(Number(y), Number(mo) - 1, Number(d), Number(h), Number(mi)) / 1000 + Number(s) - shift;
};
const day = (seconds) => new Date(seconds * 1000).toISOString().slice(0, 10);
const round = (value, digits = 2) => { const by = 10 ** digits; return Math.round((value + Number.EPSILON) * by) / by; };
const sum = (values) => values.reduce((all, one) => all + one, 0);
const mean = (values) => sum(values) / values.length;
const quantile = (values, part) => {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (sorted.length - 1) * part, low = Math.floor(at);
  return sorted[low] + (sorted[Math.min(low + 1, sorted.length - 1)] - sorted[low]) * (at - low);
};
/* A straight line through the points: y = base + slope * x, and how well it fits (1 is perfect). */
const line = (xs, ys) => {
  const mx = mean(xs), my = mean(ys);
  const over = sum(xs.map((x, i) => (x - mx) * (ys[i] - my))), under = sum(xs.map((x) => (x - mx) ** 2)), all = sum(ys.map((y) => (y - my) ** 2));
  const slope = over / under;
  return { base: my - slope * mx, slope, fit: all === 0 ? 1 : over ** 2 / (under * all) };
};
const groups = (rows, by) => {
  const found = new Map();
  rows.forEach((row) => { const key = by(row); found.set(key, [...(found.get(key) || []), row]); });
  return [...found.entries()];
};
/* The rows of a table as objects with the names of its columns. */
const rowsOf = (table) => table.rows.map((row) => Object.fromEntries(table.columns.map((name, i) => [name, row[i] ?? ""])));
Math.random = () => { throw new Error("a calculation gives the same result every time, so there is no Math.random"); };
