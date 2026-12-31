// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* One word for one thing, on every screen. Words that FDAI avoids everywhere are in config/plain-terms.json;
   this list is about names that are fine alone, but differed from screen to screen.

   node console_rs/tests/screen_words.cjs --fix   writes the chosen word everywhere, also after a merge
   screen_words.test.cjs                          refuses a new difference */

const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");

const WORDS = [
  // Buttons
  [/새로 고침(?! 전용)/g, "새로고침"],
  [/더보기/g, "더 보기"],
  [/(?<=[})"] )컬럼 표시(?=[`$"])/g, "열 표시"],
  [/(?:표시할 열|표시 컬럼|컬럼|열) (?:선택|표시 옵션|표시 설정|표시)(?![가-힣])|컬럼(?= ▾)/g, (found, at, all) => (/^열 표시$/.test(found) ? found : "열 고르기")],
  [/컬럼명/g, "열 이름"],
  [/컬럼/g, "열"],
  [/체크리스트 추가(?=[^가-힣]|됨|$)/g, "체크리스트에 추가"],
  [/점검 항목에 추가/g, "체크리스트에 추가"],
  [/다운로드했/g, "내려받았"], [/다운로드합니다/g, "내려받습니다"], [/다운로드할/g, "내려받을"], [/다운로드해/g, "내려받아"], [/다운로드한/g, "내려받은"], [/다운로드하고/g, "내려받고"], [/다운로드하세요/g, "내려받으세요"],
  [/다운로드/g, "내려받기"],
  [/ · 추천(?=["`<])/g, " · 권장"],
  // A screen that cannot get its data. A file that cannot be read stays "읽지 못했습니다".
  [/(?<!(?:파일|이미지|패키지|내용|답|사본|패키지 목록|프로그램 목록|일부)[을를] )(?<=[을를] )읽지 못했/g, "불러오지 못했"],
  // Trying again
  [/잠시 뒤(?=[에 ])/g, "잠시 후"],
  [/(?:잠시 후에?|연결을 확인한 뒤) 다시 (?:시도)?하세요/g, "잠시 후 다시 시도해 주세요"],
  // Severity: 긴급, 높음, 보통, 낮음
  [/(?<!조)치명(?!적)/g, "긴급"],
  [/(?<=["`>])중간(?=["`<])/g, "보통"],
];

const SKIP = /templates\/(?:teams|setup)\/|\/i18n\//;
// Old names stay as a key of a translation, because a record or the server can still send them.
const KEEPS_KEYS = /i18n|work-copy/;

function files(dir = ROOT) {
  const found = [];
  const walk = (at) => {
    for (const entry of fs.readdirSync(at, { withFileTypes: true })) {
      const file = path.join(at, entry.name);
      if (entry.isDirectory()) walk(file);
      else if (/\.(?:js|html)$/.test(entry.name) && !SKIP.test(file)) found.push(file);
    }
  };
  walk(path.join(dir, "templates"));
  walk(path.join(dir, "assets/js"));
  return found;
}

const oneWord = (text) => WORDS.reduce((now, [find, word]) => now.replace(find, word), text);

/** Lines with an old name: [line number, line, line with the chosen name]. */
const differences = (text) => text.split("\n").map((line, i) => [i + 1, line, oneWord(line)]).filter(([, line, now]) => line !== now);

module.exports = { WORDS, KEEPS_KEYS, files, oneWord, differences };

if (require.main === module) {
  const isFix = process.argv.includes("--fix");
  let count = 0;
  for (const file of files()) {
    if (KEEPS_KEYS.test(file)) continue;
    const text = fs.readFileSync(file, "utf8");
    const found = differences(text);
    if (!found.length) continue;
    count += found.length;
    if (isFix) fs.writeFileSync(file, oneWord(text));
    else found.forEach(([no, , now]) => console.log(`${path.relative(ROOT, file)}:${no} ${now.trim().slice(0, 160)}`));
  }
  console.log(`${count} lines${isFix ? " changed" : ""}`);
}
