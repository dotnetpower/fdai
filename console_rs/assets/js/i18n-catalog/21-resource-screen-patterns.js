// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// English sentences with live values for the screens in 20-page-text-resource-screens.js.
(function () {
  "use strict";

  const tr = (s) => window.fdaiV1I18n.translate(String(s ?? "").trim());
  const korean = (s) => /[가-힣]/.test(s);
  const count = (n, one) => `${n} ${n === "1" ? one : `${one}s`}`;
  const whole = (parts, build) => {
    const en = parts.map(tr);
    return en.some(korean) ? "" : build(...en);
  };
  const re = (src) => new RegExp(`^${src.replace(/#/g, "([\\d,]+)")}$`);
  const VERB = { 생성: "created", 수정: "updated", 삭제: "deleted" };
  const CLICK = {
    "상세 정보를 엽니다": "Select to open the details",
    "이 리소스를 가운데에 놓고 상세 정보를 엽니다": "Select to put it in the center and open the details",
    "이 리소스를 가운데에 놓습니다": "Select to put it in the center",
    "이 개념을 가운데에 놓습니다": "Select to put it in the center",
  };

  const RULES = [
    [/^(\S+) \(활동 로그로 추정, (.+)\)$/, (_, who, at) => `${who} (probable, from the activity log, ${at})`],
    [/^([\w.-]+) (생성|수정|삭제)$/, (_, name, verb) => `${name} ${VERB[verb]}`],
    [/^변경 기록 (\S+)$/, (_, id) => `Change record ${id}`],
    [/^(.+) · 누르면 (상세 정보를 엽니다|이 리소스를 가운데에 놓고 상세 정보를 엽니다|이 리소스를 가운데에 놓습니다|이 개념을 가운데에 놓습니다)$/,
      (_, what, act) => whole([what], (w) => `${w}. ${CLICK[act]}`)],
    [/^가운데 리소스 · (.+)$/, (_, name) => whole([name], (w) => `Center resource: ${w}`)],
    [/^(\S+) \((.+)\)에 들어오는 연결 ([\d,]+)건, 나가는 연결 ([\d,]+)건입니다\.( 연결이 많아 중요한 유형부터 150건까지만 읽었습니다\.)? 전체 기록은 ([\d,]+|-)건, 관계는 ([\d,]+|-)건입니다\. 리소스를 누르면 그 리소스가 가운데로 옵니다\.$/,
      (_, name, kind, a, b, part, all, links) => whole([kind], (k) =>
        `${name} (${k}) has ${count(a, "incoming link")} and ${count(b, "outgoing link")}.${part ? " There are many links, so only 150 were read, important types first." : ""} All records: ${all}, relations: ${links}. Select a resource to move it to the center.`)],
    [re("들어오는 연결 #건 · 나가는 연결 #건(?: · (.+))?"), (_, a, b, rg) => `${count(a, "incoming link")}, ${count(b, "outgoing link")}${rg ? `, ${rg}` : ""}`],
    [re("(.+) — (.+) · 들어오는 연결 #건 · 나가는 연결 #건(?: · (.+))?"), (_, kind, what, a, b, rg) => whole([kind, what], (k, w) =>
      `${k}: ${w}, ${count(a, "incoming link")}, ${count(b, "outgoing link")}${rg ? `, ${rg}` : ""}`)],
    [re("전체 지도 보기 \\(#\\)"), (_, n) => `Show the whole map (${n})`],
    [re("(◀ )?(들어오는|나가는) 연결 \\(#건\\)( ▶)?"), (_, l, way, n, r) => `${l || ""}${way === "나가는" ? "Outgoing" : "Incoming"} links (${n})${r || ""}`],
    [re("(◀ )?(들어오는|나가는) 연결 \\(#/#건\\)( ▶)?"), (_, l, way, n, all, r) => `${l || ""}${way === "나가는" ? "Outgoing" : "Incoming"} links (${n} of ${all})${r || ""}`],
    [re("(.+) \\((\\w+)\\) · ([①-⑥] .+?) · 들어오는 연결 #건 · 나가는 연결 #건"), (_, name, id, group, a, b) => whole([name, group], (w, g) =>
      `${w} (${id}). ${g}. ${count(a, "incoming link")}, ${count(b, "outgoing link")}`)],
    [re("5\\. 개념 사이의 관계 \\(#건\\)"), (_, n) => `5. Relations between concepts (${n})`],
    [re("(.+) \\(연결 #건\\)"), (_, what, n) => whole([what], (w) => `${w} (${count(n, "link")})`)],
    [re("(개념|유형|리소스) 단위 · 확대 #% · #개 표시"), (_, unit, z, n) => `By ${{ 개념: "concept", 유형: "type", 리소스: "resource" }[unit]}, zoom ${z}%, ${n} shown`],
    [re("#개 연결됨(?: \\(전체 #건 중\\))?"), (_, n, all) => `${n} linked${all ? ` (of ${all})` : ""}`],
    [re("전체 #개 보기"), (_, n) => `Show all ${n}`],
    [re("연결 #건"), (_, n) => count(n, "link")],
    [re("(들어오는|나가는) 연결 \\(#\\)"), (_, way, n) => `${way === "나가는" ? "Outgoing" : "Incoming"} links (${n})`],
    [re("(처음 보여 주는 리소스|다른 리소스|구독과 리소스 그룹) \\(#건\\)"), (_, what, n) => `${tr(what)} (${n})`],
    [re("(· )?#건 중 #건"), (_, dot, all, n) => `${dot || ""}${n} of ${all}`],
    [re("(· )?#건 모두"), (_, dot, n) => `${dot || ""}all ${n}`],
    [re("할 수 있는 조치 #개"), (_, n) => `${count(n, "action")} possible`],
    [re("위반한 규칙이 #건 있습니다\\. 규칙 탭에서 먼저 확인하세요\\."), (_, n) => `${count(n, "rule")} not met. Check the Rules tab first.`],
    [re("찾은 리소스\\((.+)\\)는 지금 기록에 없습니다\\. 삭제되었을 수 있어 (상위 리소스 그룹|주요 리소스)\\((.+)\\)를 대신 표시합니다\\."),
      (_, id, kind, name) => `The resource (${id}) is not in the current records. It may be deleted, so the ${kind === "주요 리소스" ? "main resource" : "parent resource group"} (${name}) is shown instead.`],
    [re("전체 리소스 \\(#개\\)"), (_, n) => `All resources (${n})`],
    [re("#개 중 #개 표시"), (_, all, n) => `${n} of ${all} shown`],
    [re("#개 중 #개"), (_, all, n) => `${n} of ${all}`],
    [re("리소스 #개 모두 표시"), (_, n) => `All ${count(n, "resource")} shown`],
    [re("전체 #개 중 주요 리소스 #개를 그렸습니다\\. 다른 리소스는 검색하거나 범위를 고르면 보입니다\\."),
      (_, all, n) => `${n} main resources of ${all} are drawn. Search or pick a scope to see the others.`],
    [re("리소스 #개와 연결 #개를 모두 그렸습니다\\."), (_, a, b) => `All ${count(a, "resource")} and ${count(b, "link")} are drawn.`],
    [re("#개 더 보기"), (_, n) => `Show ${n} more`],
    [re("리소스 검색 \\(#건\\)"), (_, n) => `Resource search (${n})`],
    [re("(.+) #명 승인 · #분 안에"), (_, who, n, min) => whole([who], (w) => `${n} ${w} approval${n === "1" ? "" : "s"}, within ${min} min`)],
    [re("1\\. 시작 조건"), () => "1. Start condition"],
  ];

  window.fdaiV1I18n.registerRules(RULES.map(([pattern, fn]) => [pattern, (...m) => fn(...m) || m[0]]), true);
})();
