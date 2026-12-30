// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// The text rules of the chat's conversation list: readable titles, date headings, and conversations
// kept apart from operations records.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "..", "assets/js/shell/02a-chat-side-panes.js"), "utf8");
const block = source.match(/\/\/ <fdai-chat-side-text>([\s\S]*?)\/\/ <\/fdai-chat-side-text>/)[1];
const load = (english = false) => vm.runInNewContext(
  `${block}; ({ chatTitleText, chatTimeGroup, groupChatThreads })`,
  { tUi: (ko, en) => (english ? en : ko) });
const plain = (v) => JSON.parse(JSON.stringify(v));

// 2026-12-26 00:30 in Korea is still 25 December in UTC.
const NOW = Date.parse("2026-12-25T15:30:00Z");

test("a title drops the command and the screen prefix, and never becomes empty", () => {
  const { chatTitleText } = load();
  assert.equal(chatTitleText("/risks 현재 화면 리스크 요약"), "현재 화면 리스크 요약");
  assert.equal(chatTitleText("[전체 현황 · 대시보드] '관측 중인 Azu…"), "관측 중인 Azu…");
  assert.equal(chatTitleText("'app-01'  상태를\n알려줘"), "'app-01' 상태를 알려줘");
  assert.equal(chatTitleText("/risks"), "/risks");
  assert.equal(chatTitleText("[초안]"), "[초안]");
  assert.equal(chatTitleText(null), "");
});

test("date headings follow the Korean calendar day, not UTC and not 24 hours", () => {
  const { chatTimeGroup } = load();
  const at = (iso) => plain(chatTimeGroup(iso, NOW));
  assert.deepEqual(at("2026-12-25T15:05:00Z"), { key: "today", label: "오늘", stamp: "00:05" });
  assert.deepEqual(at("2026-12-25T14:59:00Z"), { key: "yesterday", label: "어제", stamp: "23:59" });
  assert.deepEqual(at("2026-12-20T03:00:00Z"), { key: "week", label: "지난 7일", stamp: "12.20" });
  assert.deepEqual(at("2026-12-11T03:00:00Z"), { key: "month", label: "이번 달", stamp: "12.11" });
  assert.deepEqual(at("2026-11-30T03:00:00Z"), { key: "2026-11", label: "11월", stamp: "11.30" });
  assert.deepEqual(at("2025-11-30T03:00:00Z"), { key: "2025-11", label: "2025년 11월", stamp: "11.30" });
  assert.equal(at("").key, "undated");
  assert.equal(at("not a date").key, "undated");
  // A clock that runs a little ahead must not produce an odd heading.
  assert.equal(at("2026-12-25T16:00:00Z").key, "today");
  const en = load(true).chatTimeGroup("2025-11-30T03:00:00Z", NOW);
  assert.deepEqual(plain(en), { key: "2025-11", label: "Nov 2025", stamp: "Nov 30" });
});

const THREADS = [
  { id: "a", kind: "chat", title: "새 질문", sub: "", ts: "2026-12-25T15:10:00Z" },
  { id: "b", kind: "chat", title: "VM 목록", sub: "", ts: "2026-12-14T03:00:00Z" },
  { id: "c", kind: "chat", title: "오래된 질문", sub: "", ts: "2026-12-13T03:00:00Z" },
  { id: "i1", kind: "incident", open: true, title: "INC-1 · vm-a", sub: "진행 중" },
  { id: "i2", kind: "incident", open: false, title: "INC-2 · vm-b", sub: "해결됨" },
  { id: "d1", kind: "delivery", open: true, title: "Slack · 운영 안내", sub: "" },
];
const shape = (groups) => plain(groups).map((g) => [g.label, g.items.map((t) => t.id)]);

test("incidents never appear among the conversations or as starred ones", () => {
  const { groupChatThreads } = load();
  const chats = groupChatThreads(THREADS, { tab: "chats", query: "", pins: ["c", "i1"], now: NOW });
  assert.deepEqual(shape(chats), [["즐겨찾기", ["c"]], ["오늘", ["a"]], ["이번 달", ["b"]]]);
  const records = groupChatThreads(THREADS, { tab: "records", query: "", pins: ["c", "i1"], now: NOW });
  assert.deepEqual(shape(records), [["진행 중인 인시던트", ["i1"]], ["해결 · 종료된 인시던트", ["i2"]], ["전달 기록", ["d1"]]]);
});

test("search looks inside the open list only, ignoring case", () => {
  const { groupChatThreads } = load();
  assert.deepEqual(shape(groupChatThreads(THREADS, { tab: "chats", query: " vm ", pins: [], now: NOW })), [["이번 달", ["b"]]]);
  assert.deepEqual(shape(groupChatThreads(THREADS, { tab: "records", query: "vm-B", pins: [], now: NOW })), [["해결 · 종료된 인시던트", ["i2"]]]);
  assert.deepEqual(shape(groupChatThreads(THREADS, { tab: "chats", query: "없는 말", pins: [], now: NOW })), []);
});
