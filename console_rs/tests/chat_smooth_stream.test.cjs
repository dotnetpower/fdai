// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Pace of streamed answer text and the Markdown that is shown while a line is unfinished.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "..", "assets/js/chat-engine/01b-smooth-stream.js"), "utf8");
const block = source.split("// <stream-pacing>")[1]?.split("// </stream-pacing>")[0];
assert.ok(block, "stream-pacing block missing");
const { createStreamPacer, streamCutIndex, healStreamingMarkdown } = vm.runInNewContext(
  `(() => { ${block}; return { createStreamPacer, streamCutIndex, healStreamingMarkdown }; })()`,
);

/* Plays arrivals [ms, characters] at 60 frames per second and returns what each frame added. */
function play(arrivals, endMs) {
  const pacer = createStreamPacer();
  const frames = [];
  let received = 0;
  let shown = 0;
  let next = 0;
  for (let now = arrivals[0][0]; shown < received || next < arrivals.length; now += 16) {
    while (next < arrivals.length && arrivals[next][0] <= now) {
      received += arrivals[next][1];
      pacer.arrive(now);
      next += 1;
      if (next === arrivals.length && endMs !== undefined) pacer.drain(now, received - shown);
    }
    const added = pacer.step(now, 16, received - shown);
    shown += added;
    if (received - shown < 0.01) shown = received;
    frames.push({ now, added, shown });
    assert.ok(frames.length < 5000, "the text never finished");
  }
  return frames;
}

test("blocks of 150 characters every half second are shown without a stall or a jump", () => {
  const arrivals = Array.from({ length: 8 }, (_, i) => [i * 500, 150]);
  const frames = play(arrivals, true);
  let idle = 0;
  let longestIdle = 0;
  for (const f of frames) {
    idle = f.added > 0 ? 0 : idle + 16;
    longestIdle = Math.max(longestIdle, idle);
  }
  assert.ok(longestIdle <= 100, `text stood still for ${longestIdle} ms`);
  assert.ok(Math.max(...frames.map((f) => f.added)) <= 15, "a frame added a visible jump");
  assert.ok(frames.at(-1).now <= 3500 + 700 + 16, "the end lags behind the last block");
});

test("tokens that arrive one by one stay close to the stream", () => {
  const frames = play(Array.from({ length: 200 }, (_, i) => [i * 20, 4]), true);
  assert.ok(frames.at(-1).now <= 200 * 20 + 716);
  const middle = frames.find((f) => f.now >= 2000);
  assert.ok((middle.now / 20) * 4 - middle.shown <= 80, "more than 80 characters are held back");
});

test("an answer that arrives at once is complete within 0.7 seconds", () => {
  for (const length of [30, 255, 6000]) {
    assert.ok(play([[0, length]], true).at(-1).now <= 716);
  }
});

test("a cut never splits an emoji", () => {
  const text = "가👨‍👩‍👧나👍🏽다";
  for (let i = 0; i <= text.length; i += 1) {
    const part = text.slice(0, streamCutIndex(text, i));
    assert.ok(["", "가", "가👨‍👩‍👧", "가👨‍👩‍👧나", "가👨‍👩‍👧나👍🏽", text].includes(part), JSON.stringify(part));
  }
});

test("unfinished markers are closed or held back", () => {
  const cases = [
    ["**열린 인시", "**열린 인시**"],
    ["값은 **", "값은 "],
    ["값은 *", "값은 "],
    ["규칙 `net.vnet", "규칙 `net.vnet`"],
    ["**규칙 `net", "**규칙 `net`**"],
    ["화면 `/governance/onto", "화면 "],
    ["화면 (/governance/onto", "화면 "],
    ["확인: /governance/onto", "확인: "],
    ["근거 [1", "근거 "],
    ["근거 [열기](/gov", "근거 "],
    ["첫 줄\n## ", "첫 줄\n"],
    ["첫 줄\n- ", "첫 줄\n"],
    ["첫 줄\n2.", "첫 줄\n"],
    ["첫 줄\n---", "첫 줄\n"],
    ["완성된 [1] 문장", "완성된 [1] 문장"],
  ];
  for (const [raw, shown] of cases) assert.equal(healStreamingMarkdown(raw), shown, raw);
});

test("a table appears with its separator and its last row grows", () => {
  const head = "표:\n| 규칙 | 건수 |\n";
  assert.equal(healStreamingMarkdown("표:\n| 규칙 | 건"), "표:\n");
  assert.equal(healStreamingMarkdown(head), "표:\n");
  assert.equal(healStreamingMarkdown(`${head}|--`), "표:\n");
  assert.equal(healStreamingMarkdown(`${head}|---|---|\n`), `${head}|---|---|\n`);
  const table = `${head}|---|---|\n`;
  assert.equal(healStreamingMarkdown(`${table}|`), table);
  assert.equal(healStreamingMarkdown(`${table}| a`), `${table}| a| \u200b |`);
  assert.equal(healStreamingMarkdown(`${table}| a | \`ne`), `${table}| a | \`ne\`|`);
  assert.equal(healStreamingMarkdown(`${table}| a | 1 |`), `${table}| a | 1 |`);
  assert.equal(healStreamingMarkdown(`${head}|---|---|\n| a | 1 |\n다음`), `${head}|---|---|\n| a | 1 |\n다음`);
});

test("code in an open fence is shown as written", () => {
  assert.equal(healStreamingMarkdown("```sql\nselect **"), "```sql\nselect **");
  assert.equal(healStreamingMarkdown("```sql\nselect 1\n``"), "```sql\nselect 1\n");
});
