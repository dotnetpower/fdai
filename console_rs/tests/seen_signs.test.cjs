// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const source = fs.readFileSync(path.join(__dirname, "../assets/js/live/01-hydration-and-pulse.js"), "utf8");
const start = source.indexOf("  const SEEN_SIGNS = [");
const seenSigns = new Function(`${source.slice(start, source.indexOf("  const PLAIN_KO_RULES", start))}\nreturn seenSigns;`)();

test("a detection names only the signs that were seen", () => {
  assert.equal(
    seenSigns("AOAI 사용량 이상 탐지 (토큰급증=true, 요청급증=false, 401/429=0/0, 새IP=false, 새호출자=false)."),
    "AOAI 사용량 이상 탐지 (토큰 급증).",
  );
  assert.equal(
    seenSigns("Unusual AOAI usage was detected (token spike=false, request spike=true, 401/429=3/0, new IP=true, new caller=false)."),
    "Unusual AOAI usage was detected (request spike, 3 sign-in errors (401), new IP).",
  );
  assert.equal(seenSigns("AOAI 키 조회·재발급 탐지 (비허용=true, 새IP=false, 10분내=4회, 가중점수=70)."), "AOAI 키 조회·재발급 탐지 (허용하지 않은 호출자, 10분 안에 4회).");
});

test("a sentence without any seen sign loses the brackets and others stay as they are", () => {
  assert.equal(seenSigns("로그인했습니다 (MI=false)"), "로그인했습니다");
  assert.equal(seenSigns("외부 IP(10.0.0.1)로 로그인했습니다 (MI=true)."), "외부 IP(10.0.0.1)로 로그인했습니다 (관리 ID).");
  assert.equal(seenSigns("정책 할당 (enforcementMode=Default)."), "정책 할당 (enforcementMode=Default).");
});
