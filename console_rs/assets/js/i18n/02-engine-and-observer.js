// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Stage 2: Dynamic pattern translators for parameterized live/runtime strings.
  const MONTHS_EN = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  const PATTERN_RULES = [
    [/^([0-9,]+)단계\s*기록됨\s*·\s*실패\s*([0-9,]+)$/, (_, n, f) => `${n} steps recorded · ${f} failed`],
    [/^([0-9,]+)단계\s*기록됨$/, (_, n) => `${n} steps recorded`],
    [/^응답\s*연결\s*오류\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Connection error · ${n} recorded steps`],
    [/^중단됨\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Aborted · ${n} recorded steps`],
    [/^([0-9,]+)단계\s*중\s*([0-9,]+)단계\s*완료$/, (_, t, d) => `${d} of ${t} steps completed`],
    [/^([0-9,]+)단계\s*완료\s*·\s*전체\s*단계\s*수\s*알\s*수\s*없음$/, (_, d) => `${d} steps completed · Total unknown`],
    [/^조회\s*([0-9,]+)건$/, (_, n) => `${n} queries`],
    [/^인용\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} citations`],
    [/^인용\s*([0-9,]+)건?$/, (_, n) => `${n} citations`],
    [/^참고\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} references`],
    [/^기록된\s*소요의\s*([0-9.]+)%\s*·\s*기록\s*순서\s*기준\s*배치\(시작\s*시각\s*미측정\)$/, (_, p) => `${p}% of recorded duration · Ordered by log sequence (start time unmeasured)`],
    [/^기록된\s*소요의\s*([0-9.]+)%$/, (_, p) => `${p}% of recorded duration`],
    [/^([0-9,]+)자$/, (_, n) => `${n} chars`],
    [/^([0-9,]+)행$/, (_, n) => `${n} rows`],
    [/^지원\s*종료\s*(\d+)일\s*지남$/, (_, n) => `Support ended ${n} days ago`],
    [/^은퇴\s*D-(\d+)$/, (_, n) => `Retirement D-${n}`],
    [/^추정\s*연\s*(\$[0-9,.]+)$/, (_, v) => `Est. ${v}/yr`],
    [/^추정\s*입력\s*~([0-9,]+)$/, (_, n) => `Est. input ~${n}`],
    [/^입력\s*([0-9,]+)\s*·\s*출력\s*([0-9,]+)$/, (_, i, o) => `In ${i} · Out ${o}`],
    [/^의도:\s*(.+)$/, (_, v) => `Intent: ${translateKoToEn(v)}`],
    [/^이\s*출처를\s*인용한\s*답변\s*문장\s*\(([0-9,]+)\)$/, (_, n) => `Answer sentences citing this source (${n})`],
    [/^주장\s*([0-9,]+)$/, (_, n) => `Claim ${n}`],
    [/^출처\s*([0-9,]+)$/, (_, n) => `Source ${n}`],
    [/^검사\s*([0-9,]+)\/([0-9,]+)$/, (_, d, t) => `Checks ${d}/${t}`],
    [/^전환\s*([0-9,]+)건$/, (_, n) => `${n} transitions`],
    [/^규칙\s*([0-9,]+)종$/, (_, n) => `${n} rules`],
    [/^커버리지\s*([0-9,]+)$/, (_, n) => `Coverage ${n}`],
    [/^(.+?)\s*\(([0-9,]+)개\s*리소스\)$/, (_, label, n) => `${label} (${n} resources)`],
    [/^([▸▾])\s*세부\s*메뉴\s*\((\d+)\)$/, (_, arrow, n) => `${arrow} More menus (${n})`],
    [/^전체\s*메뉴\s*\((\d+)\)$/, (_, n) => `All menus (${n})`],
    [/^([0-9,]+)\s*\/\s*([0-9,]+)개\s*표시\s*중$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d{1,2}\/\d{1,2})\s+([일월화수목금토])$/, (_, md, dow) => `${md} ${{ 일: "Sun", 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat" }[dow] || dow}`],
    [/^·\s*Live DB\s*([0-9,]+)\s*instances\s*\/\s*([0-9,]+)\s*links\s*·\s*중심\s*(\d+)\s*\+\s*직접\s*연결\s*([0-9,]+)건\s*전체\s*표시$/, (_, inst, lnk, c, d) => `· Live DB ${inst} instances / ${lnk} links · Center ${c} + all ${d} direct links shown`],
    [/^템플릿\s*·\s*(.+?)\s*저장된\s*정의\s*로드\s*완료\s*·\s*Shadow\s*잠금\s*유지$/, (_, tpl) => `Template · ${translateKoToEn(tpl)} saved definition loaded · Shadow lock preserved`],
    [/^\((\d{1,2})월\s*(\d{1,2})일\s*([0-9:]+)\)$/, (_, m, d, t) => `(${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*([0-9:]+)$/, (_, m, d, t) => `${MONTHS_EN[Number(m)] || m} ${d} ${t}`],
    [/^최근\s+([A-Z][a-z]{2}\s+\d{1,2}\s+[0-9:]+)$/, (_, ts) => `Last ${ts}`],
    [/^\(미연동\)$/, () => "(Not connected)"],
    [/^실제\s*운영\s*데이터\s*\(읽기\s*전용\s*·\s*(.+)\)$/, (_, sc) => `Live operational data (Read-only · ${translateKoToEn(sc)})`],
    [/^FDAI\s*운영\s*콘솔\s*[—–\-·]\s*(.+)$/, (_, rest) => `FDAI Operations Console · ${translateKoToEn(rest)}`],
    [/^(.+?)\s+하위\s*메뉴\s*열기$/, (_, name) => `Open ${translateKoToEn(name)} submenu`],
    [/^(.+?)\s+메뉴\s*열기$/, (_, name) => `Open ${translateKoToEn(name)} menu`],
    [/^(.+?)\s+열기$/, (_, name) => `Open ${translateKoToEn(name)}`],
    [/^최근\s*안내\s*\((\d+)\)$/, (_, n) => `Recent notices (${n})`],
    [/^최근\s*운영\s*안내\s*(\d+)건?$/, (_, n) => `Recent ${n} operations notices`],
    [/^운영\s*안내\s*티커\s*\(마우스를\s*올리면\s*최근\s*(\d+)건\s*표시·일시정지\)$/, (_, n) => `Operations notice ticker (hover to pause and show last ${n})`],
    [/^(\d+)초\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}s ago`],
    [/^(\d+)분\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}m ago`],
    [/^(\d+)시간\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}h ago`],
    [/^최근\s*(\d+)초\s*SSE\s*(\d+)건\s*\(연결\s*핑\s*([^)]+)\)$/, (_, s, c, st) => `Last ${s}s SSE ${c} (ping ${translateKoToEn(st)})`],
    [/^최근\s*(\d+)초\s*SSE\s*(\d+)건?$/, (_, s, c) => `Last ${s}s SSE ${c}`],
    [/^리소스\s*([0-9,]+)개?$/, (_, n) => `${n} resources`],
    [/^관측\s*리소스\s*([0-9,]+)건?$/, (_, n) => `${n} observed resources`],
    [/^응답\s*(\d+)ms$/, (_, n) => `Latency ${n}ms`],
    [/^동기화\s*(\d{2}:\d{2}:\d{2})\s*\(KST\)$/, (_, t) => `Synced ${t} (KST)`],
    [/^승인된\s*모델\s*카탈로그\s*\((\d+)종\)\s*·\s*실\s*LLM\s*호출\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, c, n, cost) => `Approved Model Catalog (${c}) · ${n} Live LLM calls (${cost})`],
    [/^승인된\s*모델\s*카탈로그\s*\(수집된\s*배포\s*0종\s*·\s*실\s*LLM\s*호출\s*([0-9,]+)건\)$/, (_, n) => `Approved Model Catalog (0 deployments · ${n} Live LLM calls)`],
    [/^수집기\s*·\s*준비\s*점검\s*상태\s*\((\d+)건\s*·\s*실측\)$/, (_, n) => `Collectors & Readiness Probes (${n} · Live)`],
    [/^(.+?)\s*\(사용\s*가능\)$/, (_, name) => `${name} (Available)`],
    [/^(.+?)\s*\(실측\)$/, (_, name) => `${translateKoToEn(name)} (Live)`],
    [/^(.+?)\s*\((\d+)건\)$/, (_, name, n) => `${translateKoToEn(name)} (${n})`],
    [/^\$([0-9.,]+)\s*\((\d+)회\)$/, (_, amt, n) => `$${amt} (${n} calls)`],
    [/^(\d+)회\s*·\s*\$([0-9.,]+)$/, (_, n, amt) => `${n} calls · $${amt}`],
    [/^(\d+)회\s*\(비활성\)$/, (_, n) => `${n} calls (Inactive)`],
    [/^(\d+)회$/, (_, n) => `${n} calls`],
    [/^(\d+)일$/, (_, n) => `${n}d`],
    [/^(\d+)년\s*\(([^)]+)\)$/, (_, n, code) => `${n}y (${code})`],
    [/^(\d+)단계$/, (_, n) => `Stage ${n}`],
    [/^(\d+)종$/, (_, n) => `${n}`],
    [/^(\d+)턴$/, (_, n) => `${n} turns`],
    [/^(\d+)\s*렌즈$/, (_, n) => `${n} lenses`],
    [/^(\d+)분\s*(\d+)초$/, (_, m, s) => `${m}m ${s}s`],
    [/^([0-9.]+)초$/, (_, s) => `${s}s`],
    [/^(\d+)개\s*\((\d+)그룹\)$/, (_, a, b) => `${a} (${b} groups)`],
    [/^\(유형별\s*(\d+)개\s*묶음\)$/, (_, n) => `(grouped by ${n} per type)`],
    [/^(\d+)개\s*묶음$/, (_, n) => `Group of ${n}`],
    [/^(\d{1,2}\/\d{1,2})\s+(\d{2}:\d{2}:\d{2})\s*\((\d+)(초|분|시간|일)\s*전\)$/, (_, d, t, n, u) => `${d} ${t} (${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago)`],
    [/^SSE\s*확인\s*(\d{2}:\d{2}:\d{2})\s*\(방금\s*전\s*확인\)$/, (_, t) => `SSE checked ${t} (just now)`],
    [/^최신:\s*(.+)$/, (_, r) => `Latest: ${translateKoToEn(r)}`],
    [/^컨테이너\s*앱\s*작업:\s*운영\s*제어\s*루프\s*관측\s*완료$/, () => "Container App Job: Operations control-loop observation completed"],
    [/^(.+?):\s*Azure\s*리소스\s*인벤토리\s*관측$/, (_, id) => `${id}: Azure resource inventory observed`],
    [/^(.+?):\s*삭제\s*리소스\s*툼스톤\s*기록$/, (_, id) => `${id}: Deleted resource tombstone recorded`],
    [/^(.+?):\s*온톨로지\s*리소스\s*그래프\s*반영$/, (_, id) => `${id}: Reflected in ontology resource graph`],
    [/^(.+?):\s*콘솔\s*운영\s*설정\s*변경\s*기록$/, (_, id) => `${id}: Console settings change recorded`],
    [/^(.+?)의\s*가용성\s*상태가\s*'([^']+)'에서\s*'([^']+)'\s*상태로\s*관측되었습니다\.$/, (_, id, a, b) => `${id} availability changed from '${translateKoToEn(a)}' to '${translateKoToEn(b)}'.`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})에\s*동시\s*관측된\s*상태\s*전이이나\s*이\s*사건과의\s*직접\s*인과\s*경로가\s*입증되지\s*않아\s*원인에서\s*분리했습니다\.$/, (_, m, d, t) => `Concurrent state transition at ${MONTHS_EN[Number(m)] || m} ${d} ${t} without a proven direct causal path; excluded from root cause.`],
    [/^기준\s*(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})(?:\s*\(KST\))?$/, (_, m, d, t) => `As of ${MONTHS_EN[Number(m)] || m} ${d} ${t} (KST)`],
    [/^단위:\s*개$/, () => "Unit: count"],
    [/^시간별\s*상태\s*·\s*감사\s*타임라인\s*\(최신\s*관측:\s*(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})\)$/, (_, m, d, t) => `Hourly State & Audit Timeline (Latest: ${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^반복\s*운영\s*판단\s*([0-9.]+%)가\s*AI\s*호출\s*없이\s*규칙·정책\(T0\+T1\)으로\s*즉시\s*처리되었습니다$/, (_, p) => `${p} of repeatable decisions resolved deterministically (T0+T1) with zero AI calls`],
    [/^동기화\s*(\d{2}:\d{2}:\d{2})\s*KST$/, (_, t) => `Synced ${t} KST`],
    [/^RBAC\s*역할\s*할당$/, () => "RBAC Role Assignment"],
    [/^대화\s*#(\d+)$/, (_, n) => `Conversation #${n}`],
    [/^(\d+)시간마다\s*정각$/, (_, n) => `Every ${n}h (:00)`],
    [/^임베딩\s*사전\s*분류\s*#(\d+)$/, (_, n) => `Embedding pre-classification #${n}`],
    [/^고급\s*추론\s*분석\s*#(\d+)$/, (_, n) => `Deep reasoning analysis #${n}`],
    [/^제어\s*평면\s*\((\d+)\s*토큰\)$/, (_, n) => `Control plane (${n} tokens)`],
    [/^검증\s*(\d{2}:\d{2}:\d{2})\s*\(KST\)$/, (_, t) => `Verified ${t} (KST)`],
    [/^표시\s*(\d+)\s*\/\s*전체\s*(\d+)건$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^표시:\s*(\d+)\s*\/\s*(\d+)\s*executed$/, (_, a, b) => `Showing: ${a} / ${b} executed`],
    [/^결손\s*(\d+)건?$/, (_, n) => `${n} gaps`],
    [/^배치\s*(\d+)$/, (_, n) => `Batch ${n}`],
    [/^필요한 승인 수\s*(\d+)$/, (_, n) => `Quorum ${n}`],
    [/^유입\s*리소스\s*\((\d+)\)$/, (_, n) => `Inbound resources (${n})`],
    [/^유출\s*리소스\s*\((\d+)\)$/, (_, n) => `Outbound resources (${n})`],
    [/^규칙\s*(\d+)종$/, (_, n) => `${n} rules`],
    [/^활성\s*탐지\s*(\d+)건$/, (_, n) => `${n} active detections`],
    [/^제어루프\s*측정\s*(\d+)건$/, (_, n) => `${n} control-loop measurements`],
    [/^측정\s*(\d+)건$/, (_, n) => `${n} measurements`],
    [/^전환\s*(\d+)건$/, (_, n) => `${n} transitions`],
    [/^전환\s*배치\s*(\d+)건$/, (_, n) => `${n} transition batches`],
    [/^벤치마크\s*(\d+\/\d+)$/, (_, r) => `Benchmark ${r}`],
    [/^실측\s*(\d+)건$/, (_, n) => `${n} live`],
    [/^평가표\s*(\d+)건$/, (_, n) => `${n} rubrics`],
    [/^위반\s*(\d+)건$/, (_, n) => `${n} violations`],
    [/^은퇴\s*(\d+)건$/, (_, n) => `${n} retirements`],
    [/^포스처\s*([0-9.]+%)$/, (_, p) => `Posture ${p}`],
    [/^관찰\s*모드\s*([0-9.]+%)$/, (_, p) => `Shadow mode ${p}`],
    [/^최근7일\s*(\d+)호출$/, (_, n) => `7d ${n} calls`],
    [/^참여\s*에이전트\s*(\d+)명$/, (_, n) => `${n} participating agent(s)`],
    [/^·\s*단독\s*관측\s*(\d+)건\s*포함$/, (_, n) => `· includes ${n} standalone observations`],
    [/^·\s*실DB\s*전체\s*([0-9,]+)인스턴스\s*\/\s*([0-9,]+)링크$/, (_, a, b) => `· Live DB ${a} instances / ${b} links`],
    [/^중심\s*(\d+)\s*\+\s*연결\s*리소스\s*(\d+)개$/, (_, a, b) => `Focus ${a} + ${b} linked resources`],
    [/^평가\s*(\d+)건$/, (_, n) => `${n} evaluated`],
    [/^준수\s*(\d+)건$/, (_, n) => `${n} compliant`],
    [/^보류\s*(\d+)건$/, (_, n) => `${n} held`],
    [/^임베딩\s*(\d+)$/, (_, n) => `Embeddings ${n}`],
    [/^추론\s*(\d+)$/, (_, n) => `Reasoning ${n}`],
    [/^관계\s*(\d+)건?$/, (_, n) => `${n} relations`],
    [/^보정\s*영수증\s*(\d+)건$/, (_, n) => `${n} calibration receipts`],
    [/^보관\s*(?:아티팩트|자료)\s*(\d+)건$/, (_, n) => `${n} stored materials`],
    [/^갱신\s+(.+)$/, (_, ts) => `Updated ${ts}`],
    [/^마지막\s*갱신\s+(.+)$/, (_, ts) => `Last updated ${ts}`],
    [/^최종\s*프로브\s+(.+)$/, (_, ts) => `Last probe ${ts}`],
    [/^프로브\s*실패\s+(.+)$/, (_, ts) => `Probe failed ${ts}`],
    [/^실패\s*([0-9,]+)\s*·\s*중지\s*([0-9,]+)\s*·\s*미수집\s*([0-9,]+)$/, (_, f, s, u) => `Failed ${f} · Stopped ${s} · Uncollected ${u}`],
    [/^장애\s*([0-9,]+)\s*·\s*주의\s*([0-9,]+)$/, (_, i, w) => `Incidents ${i} · Warnings ${w}`],
    [/^만료\/지연\s*소스\s*([0-9,]+)\/([0-9,]+)개\s*\(0\s*대체\s*금지\)$/, (_, d, t) => `Stale/delayed sources ${d}/${t} (no zero substitution)`],
    [/^활성\s*([0-9,]+)구간$/, (_, n) => `${n} active slots`],
    [/^([0-9.]+%)\s*·\s*활성\s*([0-9,]+)건\s*·\s*(.+)$/, (_, pct, a, cost) => `${pct} · ${a} active · ${cost}`],
    [/^실시간\s*관제\s*흐름\s*·\s*(.+?)\s*·\s*실시간\s*연결\s*신호\s*([0-9,]+)건\s*·\s*(.+)$/, (_, mid, sig, tail) => `Live Operations Stream · ${mid} · ${sig} live signals · ${tail}`],
    [/^관측\s+([A-Za-z]{3}\s+\d{1,2}\s+[0-9:]+)\s*·\s*(.+)$/, (_, ts, rest) => `Observed ${ts} · ${translateKoToEn(rest)}`],
    [/^검증\s+(.+?)\s*·\s*표시\s*([0-9,]+)건\s*\(반복\s*([0-9,]+)건\s*접힘\)\s*\/\s*([0-9,]+)\s*total\s*·\s*([0-9,]+)\s*gaps$/, (_, ts, s, c, tot, g) => `Verified ${ts} · Showing ${s} (${c} repeated collapsed) / ${tot} total · ${g} gaps`],
    [/^표시\s*([0-9,]+)건\s*\(반복\s*관측\s*([0-9,]+)건\s*접힘\)\s*\/\s*([0-9,]+)\s*loaded\s*·\s*(.+)$/, (_, s, c, tot, tail) => `Showing ${s} (${c} repeated collapsed) / ${tot} loaded · ${tail}`],
    [/^Executed\s*·\s*롤백$/, () => "Executed · Rollback"],
    [/^로컬\s*스토리지\s*([0-9,]+)개\s*키\s*\(([^)]+)\)\s*·\s*세션\s*([0-9,]+)개\s*키$/, (_, lk, lb, sk) => `Local storage ${lk} keys (${lb}) · Session ${sk} keys`],
    [/^Live\s*observation\s*connected\s*·\s*최신\s*동기화\s*완료$/, () => "Live observation connected · Latest sync complete"],
    [/^실시간\s*관측\s*연결됨\s*·\s*최신\s*동기화\s*완료$/, () => "Live observation connected · Latest sync complete"],
    [/^탐지\s*([0-9,]+)건$/, (_, n) => `${n} detections`],
    [/^카탈로그\s*([0-9,]+)\s*·\s*감사\s*([0-9,]+)$/, (_, c, a) => `Catalog ${c} · Audit ${a}`],
    [/^온톨로지\s*([0-9,]+)\s*·\s*활성\s*([0-9,]+)$/, (_, o, a) => `Ontology ${o} · Active ${a}`],
    [/^기준선\s*#([0-9,]+)\(리소스\s*([0-9,]+)개\s*·\s*온톨로지\s*([0-9,]+)건\)과\s*정책\s*규칙\s*([0-9,]+)종\s*기준으로\s*변경\s*영향을\s*사전\s*점검합니다\.$/, (_, b, r, o, rules) => `Pre-validates change impact against baseline #${b} (${r} resources · ${o} ontology nodes) and ${rules} policy rules.`],
    [/^MCP·A2A\s*카탈로그\s*([0-9,]+)건과\s*해시체인\s*감사\s*이력\s*([0-9,]+)건을\s*격리\s*경계에서\s*검증합니다\.$/, (_, c, a) => `Verifies ${c} MCP/A2A catalog entries and ${a} hash-chained audit records inside an isolated boundary.`],
    [/^온톨로지\s*보안\s*탐지\s*([0-9,]+)건과\s*활성\s*분석\s*탐지\s*([0-9,]+)건을\s*2D\/3D\s*WebGL2\s*지도로\s*관측합니다\.$/, (_, o, a) => `Observes ${o} ontology security detections and ${a} active analysis detections on a 2D/3D WebGL2 map.`],
    [/^MCSB\s*\(클라우드\s*보안\s*(?:Standard|기준)\)\s*·\s*CAF\s*\(클라우드\s*도입\s*(?:Standard|기준)\)\s*·\s*WARA\s*\(신뢰성\s*평가\)\s*·\s*MSRC\s*CSAF\s*\(취약점\s*권장 사항\)\s*·\s*KEV\s*\(악용\s*확인\s*(?:Vulnerability|취약점)\)\s*·\s*Shadow\s*→\s*Enforce.*$/, () => "MCSB (Cloud Security Benchmark) · CAF (Cloud Adoption Framework) · WARA (Reliability Assessment) · MSRC CSAF (Security Advisories) · KEV (Known Exploited Vulnerabilities) · Shadow → Enforce"],
    [/^설정\s*(\d+)$/, (_, n) => `Config ${n}`],
    [/^비용\s*(\d+)$/, (_, n) => `Cost ${n}`],
    [/^(\d+)건\s*기록$/, (_, n) => `${n} recorded`],
    [/^(\d+)건\s*통합$/, (_, n) => `${n} consolidated`],
    [/^(\d+)개\s*실측\s*규칙$/, (_, n) => `${n} live rules`],
    [/^30일\s*주요\s*위반·승인\s*요청\s*상위\s*항목$/, () => "Top 30d violations & approval requests"],
    [/^실제 적용 전환\s*준비\s*완료\s*(\d+\/\d+)\s*기능$/, (_, r) => `${r} capabilities ready for promotion`],
    [/^심사\s*차단\s*(\d+)기능$/, (_, n) => `${n} blocked in review`],
    [/^관측\s*리소스\s*그룹\s*분포\s*\((\d+)개\s*스코프\s*·\s*([0-9,]+)개\s*리소스\)$/, (_, s, r) => `Observed Resource Group Distribution (${s} scopes · ${r} resources)`],
    [/^전체\s*실측\s*스코프\s*\(([0-9,]+)건\)$/, (_, n) => `All Live Scopes (${n})`],
    [/^관측\s*리소스\s*([0-9,]+)개와\s*상태\s*전환\s*배치\s*([0-9,]+)건을\s*격리\s*경계\(([^)]+)\)에서\s*확인합니다\.$/, (_, r, b, s) => `Inspect ${r} observed resources and ${b} state-transition batches inside the isolated ${s} boundary.`],
    [/^관측\s*범위\s*([0-9,]+)건과\s*벤치마크\s*검증\s*([0-9,]+)건의\s*예측\s*정확도와\s*시간대\s*분포를\s*분석합니다\.$/, (_, o, b) => `Analyze forecast accuracy and hourly distribution across ${o} observations and ${b} benchmark checks.`],
    [/^예측\s*정확도\s*&\s*벤치마크\s*검증\s*곡선\s*\(실측\s*원장\s*·\s*([0-9,]+)건\)$/, (_, n) => `Forecast Accuracy & Benchmark Calibration Curve (Live Ledger · ${n})`],
    [/^온톨로지\s*리비전\s*(\d+)\s*실측\s*원장을\s*([^\s]+)\s*격리\s*경계에서\s*읽기\s*전용으로\s*검증합니다\.$/, (_, rev, b) => `Verify live ontology revision ${rev} in read-only mode inside the ${b} isolated boundary.`],
    [/^기준선\s*#(\d+)\s*보안·정책\s*상태\s*점검$/, (_, n) => `Baseline #${n} Security & Policy Check`],
    [/^기준선\s*#(\d+)\(리소스\s*([0-9,]+)개\)과\s*정책\s*규칙\s*(\d+)종\s*기준으로\s*변경\s*영향을\s*사전\s*점검합니다\.$/, (_, n, r, rules) => `Pre-verify change impact against baseline #${n} (${r} resources) and ${rules} policy rules.`],
    [/^규칙·AI\s*단계별\s*제어루프\s*측정\s*(\d+)건,\s*보정\s*영수증\s*(\d+)건\s*기준\s*참조\s*효율을\s*비교합니다\.$/, (_, m, c) => `Compare context efficiency across ${m} control-loop measurements and ${c} calibration receipts.`],
    [/^승인\s*대기\s*([0-9,]+)건?$/, (_, n) => `${n} pending approval`],
    [/^◀\s*마지막\s*기록\s*구간\s*보기\s*\(([^·]+)\s*·\s*([0-9,]+)건\)$/, (_, t, n) => `◀ View latest recorded window (${t.trim()} · ${n})`],
    [/^실시간\s*([0-9]+[smhd])\s*\(로컬\s*시각\):\s*누적\s*감사\s*([0-9,]+)건$/, (_, w, n) => `Live ${w} (local time): ${n} total audit records`],
    [/^준수\s*([0-9,]+)$/, (_, n) => `Compliant ${n}`],
    [/^승인\s*([0-9,]+)$/, (_, n) => `Approved ${n}`],
    [/^보류\s*([0-9,]+)$/, (_, n) => `Held ${n}`],
    [/^정책위반\s*([0-9,]+)$/, (_, n) => `Policy violations ${n}`],
    [/^WebGL\s*실시간\s*관제\s*흐름$/, () => "WebGL Live Telemetry Stream"],
    [/^(\d+)분\s*실측\s*이벤트\s*([0-9,]+)건$/, (_, m, n) => `${m}m live events: ${n}`],
    [/^실시간\s*SSE\s*핑\s*([0-9,]+)건$/, (_, n) => `${n} live SSE pings`],
    [/^Ctrl\+스크롤로\s*초·0\.1초\s*단위\s*세분화\s*확대$/, () => "Ctrl+scroll to zoom down to 0.1s resolution"],
    [/^점\s*클릭\s*시\s*상세\s*근거\s*열림$/, () => "Click any point to inspect evidence"],
    [/^요청\s*([0-9,]+)건?$/, (_, n) => `${n} requests`],
    [/^관찰\s*([0-9.]+%)$/, (_, p) => `Shadow ${p}`],
    [/^실행\s*([0-9.]+%)$/, (_, p) => `Executed ${p}`],
    [/^규칙\s*([0-9,]+)개$/, (_, n) => `${n} rules`],
    [/^감사\s*([0-9,]+)건$/, (_, n) => `${n} audit records`],
    [/^최근\s*(\d+)일\s*모델\s*호출\s*(\d+)회\s*\(임베딩\s*(\d+)\s*·\s*추론\s*(\d+)\)$/, (_, d, t, e, r) => `Last ${d}d ${t} model calls (Embeddings ${e} · Reasoning ${r})`],
    [/^최근\s*(\d+)일\s*모델\s*호출\s*(\d+)회,\s*대화\s*평가\s*턴\s*(\d+)건,\s*평가\s*원장\s*(\d+)건을\s*점검합니다\.$/, (_, d, m, t, l) => `Inspect ${m} model calls, ${t} evaluated turns, and ${l} evaluation records over the last ${d} days.`],
    [/^대상\s*유형\s*(\d+)$/, (_, n) => `${n} object types`],
    [/^([0-9,]+)인스턴스$/, (_, n) => `${n} instances`],
    [/^연결률\s*([0-9.]+%)$/, (_, p) => `${p} linked`],
    [/^의미\s*검증\s*전용$/, () => "Semantic validation only"],
    [/^중심\s*리소스:\s*(.+?)\s*\(([^)]+)\)\s*·\s*개별\s*리소스를\s*클릭해\s*상세\s*속성을\s*확인하고\s*더블클릭으로\s*중심을\s*이동하세요\.$/, (_, id, meta) => `Focus resource: ${id} (${translateKoToEn(meta)}) · Click a resource for details or double-click to refocus.`],
    [/^중심\s*리소스$/, () => "Focus resource"],
    [/^Source:\s*운영\s*이력\s*(\d+)건$/, (_, n) => `Source: ${n} operations history`],
    [/^경로\s*(.+)$/, (_, p) => `Route ${p}`],
    [/^연결\s*(Sub\s+[0-9a-f]+…)\s*\(실측\)$/, (_, s) => `Connected ${s} (Live)`],
    [/^코드\s*보안\s*스캔$/, () => "Code Security Scan"],
    [/^Azure\s*인벤토리\s*고속\s*동기화\s*완료\s*\(([^,]+),\s*관측\s*([0-9,]+)건\s*\/\s*누적\s*([0-9,]+)건\)$/, (_, mode, o, t) => `Azure fast inventory sync completed (${mode}, ${o} observed / ${t} total)`],
    [/^FOCUS\s*분석\s*실행\s*검증$/, () => "FOCUS Analysis Verification"],
    [/^(.+?):\s*Azure\s*인벤토리\s*고속\s*동기화$/, (_, k) => `${k}: Azure fast inventory sync`],
    [/^리소스\s*그룹:\s*(.+)$/, (_, r) => `Resource Group: ${translateKoToEn(r)}`],
    [/^현재\((\d{2}\/\d{2})\s+[월화수목금토일]\s+(\d{2}:\d{2})\)\s*기준\s*롤링\s*(\d+)일\((\d+)칸\)\s*·\s*우하단\s*마지막\s*칸이\s*현재\s*구간입니다\.$/, (_, dt, tm, d, cells) => `Rolling ${d}d (${cells} buckets) as of ${dt} ${tm} · Bottom-right cell is the current window.`],
    [/^현재\s*(\d{2}:\d{2})$/, (_, t) => `Now ${t}`],
    [/^현재\s*구간\s*(\d{2}:\d{2})$/, (_, t) => `Current window ${t}`],
    [/^주요\s*대상:\s*(.+)$/, (_, r) => `Top target: ${r}`],
    [/^(\d+)분\s*단위\((\d+)칸\)$/, (_, m, c) => `${m}m buckets (${c} cells)`],
    [/^활성\s*(\d+)칸$/, (_, n) => `${n} active cells`],
    [/^마지막\s*칸\s*현재\s*(.+)$/, (_, r) => `Latest bucket ${r}`],
    [/^-\s*위반\s*기준:\s*(.+)$/, (_, r) => `- Violation: ${r}`],
    [/^-\s*대상\s*리소스:\s*(.+)$/, (_, r) => `- Target resource: ${r}`],
    [/^\+\s*제안\s*조치:\s*(.+)$/, (_, r) => `+ Proposed action: ${translateKoToEn(r)}`],
    [/^\+\s*롤백\s*기준:\s*(.+)$/, (_, r) => `+ Rollback reference: ${r}`],
    [/^연결\s*(.+?)\s*\(Live\)$/, (_, s) => `Connected ${s} (Live)`],
    [/^([A-Za-z]+)\s+관할$/, (_, a) => `${a} owned`],
    [/^전담\s*영역\s*(\d+)종$/, (_, n) => `${n} owned scope(s)`],
    [/^전체\s*실측\s*스코프\s*\(([0-9,]+)\)$/, (_, n) => `All Live Scopes (${n})`],
    [/^Live:\s*실측\s*연결\s*\(([^)]+)\)$/, (_, s) => `Live: Connected (${s})`],
    [/^Live:\s*로컬\s*DB\s*실측\s*\(([^)]+)\)$/, (_, s) => `Live: Local DB (${s})`],
    [/^코드\s*보안\s*이슈\s*번들\s*\((\d+)건\)$/, (_, n) => `Code Security Issue Bundle (${n})`],
    [/^관측\s*리소스\s*([0-9,]+)개$/, (_, n) => `${n} observed resources`],
    [/^실측\s*주요\s*관측\s*항목\s*및\s*감사\s*드릴다운\s*\(([0-9,]+)\)$/, (_, n) => `Key Live Observations & Audit Drill-Down (${n})`],
    [/^상위\s*(\d+)\s*\/\s*(\d+)건\s*표시$/, (_, a, b) => `Showing top ${a} / ${b}`],
    [/^더보기\s*\(\+(\d+)건\)$/, (_, n) => `Show more (+${n})`],
    [/^더 보기\s*\(\+(\d+)건\)$/, (_, n) => `Show more (+${n})`],
    [/^\+(\d+)건\s*더\s*보기\s*\(남은\s*([0-9,]+)건\)$/, (_, a, b) => `Load +${a} more (${b} remaining)`],
    [/^(복원력|변경\s*안전|비용\s*거버넌스|보안)\s+(긴급|높음|보통|낮음)\s+장애\s*#(\d+)$/, (_, pil, sev, id) => `${translateKoToEn(pil)} ${translateKoToEn(sev)} Incident #${id}`],
    [/^최근\s*감지\s*·\s*(.+)$/, (_, rest) => `Latest detection · ${translateKoToEn(rest)}`],
    [/^(.+?):\s*(복원력|변경\s*안전|비용\s*거버넌스|보안)\s*영역에서\s*'([^']+)'\s*수준\s*장애가\s*'([^']+)'\s*상태로\s*추적\s*중입니다\s*\(기록\s*(\d+)건\)\.$/, (_, title, pil, sev, st, n) => `${translateKoToEn(title)}: ${translateKoToEn(sev)}-severity ${translateKoToEn(pil)} incident tracked as '${translateKoToEn(st)}' (${n} record${n === "1" ? "" : "s"}).`],
    [/^기준\s*([0-9,]+)건$/, (_, n) => `${n} controls`],
    [/^규칙\s*([0-9,]+)건\s*연계$/, (_, n) => `${n} linked rule(s)`],
    [/^표시\s*([0-9,]+)\s*\/\s*([0-9,]+)개\s*기준$/, (_, a, b) => `Showing ${a} / ${b} controls`],
    [/^표시\s*([0-9,]+)\s*\/\s*선택\s*분류\s*([0-9,]+)건$/, (_, a, b) => `Showing ${a} / ${b} in category`],
    [/^표시\s*([0-9,]+)[–-]([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건$/, (_, a, b, c) => `Showing ${a}–${b} / ${c}`],
    [/^표시\s*([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, a, b, note) => `Showing ${a} / ${b} (${translateKoToEn(note)})`],
    [/^로드됨\s*([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*·\s*스크롤하면\s*자동으로\s*이어서\s*로드됩니다$/, (_, a, b) => `Loaded ${a} / ${b} · Scroll to load more automatically`],
    [/^에이전트\s*인터뷰\s*\((\d+)건\s*미식별\)$/, (_, n) => `Agent Interview (${n} unidentified)`],
    [/^자동\s*관측\s*(\d+)\s*·\s*반자동\s*(\d+)\s*·\s*조직\/수동\s*(\d+)\s*\|\s*인터뷰\s*완료\s*(\d+)\s*·\s*미식별\(인터뷰\s*필요\)\s*(\d+)$/, (_, a, b, c, d, e) => `Auto-observed ${a} · Semi-auto ${b} · Org/Manual ${c} | Interviewed ${d} · Unidentified (Interview needed) ${e}`],
    [/^(자동\s*관측|반자동\s*관측|수동\s*증적)\s*·\s*선택지\s*(\d+)개$/, (_, mode, n) => `${translateKoToEn(mode)} · ${n} options`],
    [/^힌트\s*(\d+)\s*·\s*quorum\s*(\d+)$/, (_, a, b) => `Hint ${a} · quorum ${b}`],
    [/^(ap|inv)\s+(\d+)\s+기준$/, (_, p, n) => `${p.toUpperCase()}-${n} control`],
    [/^v([0-9.]+)\s*·\s*(\d+)항목$/, (_, v, n) => `v${v} · ${n} items`],
    [/^은퇴\s*D-(\d+)$/, (_, n) => `Retirement D-${n}`],
    [/^연\s*\$([0-9,]+)$/, (_, n) => `$${n}/yr`],
    [/^감사일\(KST\)\s*(\d{4}-\d{2}-\d{2})$/, (_, d) => `Audit Date (KST) ${d}`],
    [/^현재\s*\((\d{2}:\d{2}\s*KST)\)$/, (_, t) => `Now (${t})`],
    [/^\((\d{1,2}\/\d{1,2}\s+\d{2}:\d{2}:\d{2})\s*·\s*(\d+)(초|분|시간|일)\s*전\s*이후\s*DB\s*신규\s*유입\s*없음\s*·\s*새\s*이벤트\s*발생\s*시\s*자동\s*갱신\)$/, (_, ts, n, u) => `(${ts} · No new DB events in the last ${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} · Auto-updates on new events)`],
    [/^원본\s*케이스\s*ID:\s*(.+)$/, (_, id) => `Source case ID: ${id}`],
    [/^통합\s*방식:\s*([^\s·]+)\s*·\s*라이선스:\s*(.+)$/, (_, m, lic) => `Integration: ${m} · License: ${translateKoToEn(lic)}`],
    [/^사내\s*정책\s*(.+)$/, (_, p) => `Internal policy ${p}`],
    [/^(.+?)\s+취약\s*종속성\s*보안\s*취약점\s*\(([^)]+)\)$/, (_, pkg, meta) => `${pkg} vulnerable dependency (${meta})`],
    [/^탐지\s*규칙\s*카탈로그\s*·\s*(.+)$/, (_, rest) => `Detection Rule Catalog · ${translateKoToEn(rest)}`],
    [/^보안\s*규칙\s*전용\s*\(([0-9,]+)건\)$/, (_, n) => `Security Rules Only (${n})`],
    [/^수집\s*코퍼스\s*\(([0-9,]+)건\)$/, (_, n) => `Collected Corpus (${n})`],
    [/^구독\s*보안\s*가드\s*\((\d+)건\s*·\s*절대\s*잠금\s*(\d+)종\)$/, (_, a, b) => `Subscription Security Guard (${a} · ${b} locked)`],
    [/^전체\s*규칙\s*([0-9,]+)건\s*중\s*보안\s*규칙\s*([0-9,]+)건\s*\(([0-9.]+%)\)\s*·\s*감사일자\(KST\)\s*(\d{4}-\d{2}-\d{2})$/, (_, a, b, p, d) => `${b} of ${a} rules are security rules (${p}) · Audit Date (KST) ${d}`],
    [/^전체\s*([0-9,]+)건\s*중\s*([0-9.]+%)$/, (_, a, p) => `${p} of ${a} total`],
    [/^(.+?)\s*·\s*(\d+)문항$/, (_, name, n) => `${translateKoToEn(name)} · ${n} questions`],
    [/^리소스\s*유형:\s*전체\s*\((\d+)\)$/, (_, n) => `Resource Type: All (${n})`],
    [/^필러:\s*전체\s*\((\d+)대\)$/, (_, n) => `Pillar: All (${n})`],
    [/^정책\s*(\d+)종\s*·\s*런타임\s*(\d+)\s*CVE$/, (_, a, b) => `${a} policies · ${b} runtime CVEs`],
    [/^실측\s*([0-9,]+)\s*\/\s*([0-9,]+)\s*CVE$/, (_, a, b) => `Live ${a} / ${b} CVEs`],
    [/^필요한 승인 수\s*quorum=(\d+)\s*·\s*(\d+)개\s*언어$/, (_, q, l) => `Quorum=${q} · ${l} languages`],
    [/^비용\s*파급:\s*(.+)$/, (_, v) => `Cost impact: ${v}`],
    [/^분류:\s*(.+?)\s*×$/, (_, c) => `Category: ${translateKoToEn(c)} ×`],
    [/^런타임\s*실측\s*CVE\s*\((\d+)\)$/, (_, n) => `Live Runtime CVEs (${n})`],
    [/^✓\s*저장됨\s*·\s*([^\s(]+)\s*\(([^)]+)\)$/, (_, t, v) => `✓ Saved · ${t} (${v})`],
    [/^✓\s*저장됨\s*·\s*(.+)$/, (_, t) => `✓ Saved · ${t}`],
    [/^✓\s*저장된\s*수신자:\s*(.+)$/, (_, v) => `✓ Saved recipient: ${v}`],
    [/^이메일\s*수신자가\s*저장되었습니다\s*\(([^)]+)\)\s*·\s*(.+)$/, (_, v, t) => `Email recipient saved (${v}) · ${t}`],
    [/^외부\s*연동\s*설정이\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `Integration settings saved · ${t}`],
    [/^일반\s*설정이\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `General settings saved · ${t}`],
    [/^AI\s*모델\s*선호가\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `AI model preferences saved · ${t}`],
    [/^자동\s*저장됨\s*·\s*(.+)$/, (_, t) => `Auto-saved · ${t}`],
    [/^(.+?)\s+자동\s*저장\s*완료\s*·\s*(.+)$/, (_, lbl, t) => `${translateKoToEn(lbl)} auto-saved · ${t}`],
    [/^예상\s*실행:\s*매일\s*(\d{1,2}:\d{2})\s*\(([^)]+)\)$/, (_, t, tz) => `Next run: Daily ${t} (${tz})`],
    [/^총괄\s*조정\s*\((\d+)\)$/, (_, n) => `Orchestration (${n})`],
    [/^진행\s*장애\s*(\d+)건?$/, (_, n) => `${n} active incidents`],
    [/^보안\s*이슈\s*(\d+)건?$/, (_, n) => `${n} security issues`],
    [/^자동\s*준수\s*(\d+)건?$/, (_, n) => `${n} auto-compliant`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}(?::\d{2})?)$/, (_, m, d, t) => `${MONTHS_EN[Number(m)] || m} ${d} ${t}`],
    [/^웹\s*콘솔\s*·\s*운영\s*안내\s*\((\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2})\)$/, (_, m, d, t) => `Web Console · Operations Guide (${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^유효한\s*표준\s*시간대입니다\s*\(([^)]+)\)\.?$/, (_, tz) => `Valid IANA timezone (${tz}).`],
    [/^커버리지\s*([0-9.]+%?)$/, (_, pct) => `Coverage ${pct}`],
    [/^FDAI 에이전트\s*\((\d+)\)$/, (_, n) => `Pantheon (${n})`],
    [/^분석\s*([0-9,]+)건?$/, (_, n) => `Analyzed ${n}`],
    [/^보안\s*([0-9,]+)건?$/, (_, n) => `Security ${n}`],
    [/^상태\s*미수집\s*([0-9,]+)개?$/, (_, n) => `${n} status uncollected`],
    [/^개시\s*(\d+)(초|분|시간|일)\s*전$/, (_, n, u) => `Opened ${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago`],
    [/^보안\s*이슈\s*(\d+)$/, (_, n) => `${n} security issues`],
    [/^진행\s*장애\s*(\d+)$/, (_, n) => `${n} active incidents`],
    [/^대기\s*(\d+)$/, (_, n) => `${n} pending`],
    [/^만료\s*(\d+)$/, (_, n) => `${n} expired`],
    [/^자동\s*준수\s*(\d+)$/, (_, n) => `${n} auto-compliant`],
    [/^결손\s*(\d+)$/, (_, n) => `${n} gaps`],
    [/^(\d+)\s*실행$/, (_, n) => `${n} executed`],
    [/^필수\s*잠금\s*(\d+)$/, (_, n) => `Required locked ${n}`],
    [/^선택\s*활성\s*(\d+)$/, (_, n) => `Optional active ${n}`],
    [/^비활성\s*(\d+)$/, (_, n) => `Inactive ${n}`],
    [/^심각도\s*(긴급|높음|보통|낮음)$/, (_, lv) => `Severity ${translateKoToEn(lv)}`],
    [/^검증\s*시각\s*(.+)$/, (_, t) => `Verified at ${t}`],
    [/^최근\s*갱신:\s*(.+)$/, (_, r) => `Updated: ${r}`],
    [/^최근\s*DB\s*유입\s*(.+)$/, (_, r) => `Latest DB ingest ${translateKoToEn(r)}`],
    [/^(\d+)시간\s*([0-9,]+)건$/, (_, h, c) => `${h}h ${c}`],
    [/^([0-9,]+)\s*\(링크\s*([0-9,]+)\)$/, (_, a, b) => `${a} (${b} links)`],
    [/^(\d+)\s*\(수신\s*#(\d+)\)$/, (_, a, b) => `${a} (received #${b})`],
    [/^심볼\s*(\d+)$/, (_, n) => `${n} symbols`],
    [/^콤보박스\s*(\d+)곳$/, (_, n) => `${n} comboboxes`],
    [/^(\d+)개\s*모듈$/, (_, n) => `${n} modules`],
    [/^(\d+)개\s*파일$/, (_, n) => `${n} files`],
    [/^표시:\s*(\d+)\s*\/\s*(\d+)건$/, (_, a, b) => `Showing: ${a} / ${b}`],
    [/^구독:\s*전체\s*Azure\s*구독\s*\((\d+)\)$/, (_, n) => `Subscription: All Azure Subscriptions (${n})`],
    [/^구독:\s*전체\s*연결\s*구독\s*\((\d+)\s*·\s*실DB\)$/, (_, n) => `Subscription: All connected (${n} · Live DB)`],
    [/^구독:\s*실측\s*구독\s*조회\s*중\.\.\.$/, () => "Subscription: Loading live subscriptions..."],
    [/^구독:\s*연결된\s*실측\s*구독\s*없음\s*\(미측정\)$/, () => "Subscription: No live subscription connected (not measured)"],
    [/^구독:\s*(.+)$/, (_, s) => `Subscription: ${translateKoToEn(s)}`],
    [/^범위:\s*구독\s*\(([^)]+)\)$/, (_, s) => `Scope: Subscription (${s})`],
    [/^범위:\s*리소스 그룹\s*\(([^)]+)\)$/, (_, s) => `Scope: Resource Group (${s})`],
    [/^범위:\s*리소스\s*\(([^)]+)\)$/, (_, s) => `Scope: Resource (${s})`],
    [/^범위:\s*(.+)$/, (_, s) => `Scope: ${translateKoToEn(s)}`],
    [/^수신 대상:\s*(.+?)\s*\(로그인 계정\)$/, (_, s) => `Recipient: ${s} (Signed-in account)`],
    [/^수신 대상:\s*(.+?)\s*\(직접 지정\)$/, (_, s) => `Recipient: ${s} (Custom)`],
    [/^수신 대상:\s*(.+)$/, (_, s) => `Recipient: ${translateKoToEn(s)}`],
    [/^하위 메뉴\s*(\d+)개$/, (_, n) => `${n} sub-items`],
    [/^전체\s*\((\d+)(?:건|개)?\)$/, (_, n) => `All (${n})`],
    [/^상태:\s*전체\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Status: All (${n})`],
    [/^상태:\s*(.+)$/, (_, s) => `Status: ${translateKoToEn(s)}`],
    [/^정상\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Healthy (${n})`],
    [/^미수집\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Uncollected (${n})`],
    [/^주의\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Warning (${n})`],
    [/^오류\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Error (${n})`],
    [/^만료\s*(\d+)일\s*남음\s*\(임박\)$/, (_, d) => `Expires in ${d}d (soon)`],
    [/^만료\s*(\d+)일\s*남음$/, (_, d) => `Expires in ${d}d`],
    [/^(\d+)일\s*(\d+)시간$/, (_, d, h) => `${d}d ${h}h`],
    [/^(\d+)시간\s*(\d+)분$/, (_, h, m) => `${h}h ${m}m`],
    [/^최근\s*(\d+)시간$/, (_, n) => `Last ${n}h`],
    [/^최근\s*(\d+)일$/, (_, n) => `Last ${n}d`],
    [/^최근\s*(\d+)분$/, (_, n) => `Last ${n}m`],
    [/^최근\s*(\d+)초$/, (_, n) => `Last ${n}s`],
    [/^(\d+)초\s*전$/, (_, n) => `${n}s ago`],
    [/^(\d+)분\s*전$/, (_, n) => `${n}m ago`],
    [/^(\d+)시간\s*전$/, (_, n) => `${n}h ago`],
    [/^(\d+)일\s*전$/, (_, n) => `${n}d ago`],
    [/^매일\s*(\d{1,2}:\d{2})\s*\(UTC\)$/, (_, t) => `Daily ${t} (UTC)`],
    [/^평일\s*(\d{1,2}:\d{2})\s*\(UTC\)$/, (_, t) => `Weekdays ${t} (UTC)`],
    [/^리비전\s*#?(\d+)$/, (_, n) => `Revision ${n}`],
    [/^리전\s*(.+)$/, (_, r) => `Region ${translateKoToEn(r)}`],
    [/^(\d+)건\s*변경$/, (_, n) => `${n} changed`],
    [/^(\d+)건\s*활성$/, (_, n) => `${n} active`],
    [/^총\s*([0-9,]+)건$/, (_, n) => `Total ${n}`],
    [/^([0-9,]+)건$/, (_, n) => `${n}`],
    [/^([0-9,]+)개$/, (_, n) => `${n}`],
    [/^([0-9,]+)명$/, (_, n) => `${n}`],
    [/^최근\s*(\d+)초\s*SSE\s*([0-9,]+)건$/, (_, sec, n) => `Last ${sec}s SSE ${n}`],
    [/^최근\s*(\d+)초\s*SSE\s*0건\(연결\s*핑\s*정상\)$/, (_, sec) => `Last ${sec}s SSE 0 (ping Healthy)`],
    [/^실시간\s*연결됨\s*\(DB\s*응답\s*([0-9.]+ms)\s*·\s*([^)]+)\)$/, (_, lat, sz) => `Live connected (DB ${lat} · ${sz})`],
    // Dates, weekdays, Advisor posture tooltips, edge tooltips, live sync status
    [/^Forecast coverage heatmap\s*·\s*(월|화|수|목|금|토|일)\s+(\S+)$/, (_, d, h) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Forecast coverage heatmap · ${m[d] || d} ${h}`;
    }],
    [/^Pin\s+(.+?)\s+to\s+top$/, (_, title) => `Pin ${translateKoToEn(title)} to top`],
    [/^클릭하여\s*상세\s*보기$/, () => "Click for details"],
    [/^클릭하여\s*계약\s*확인$/, () => "Click to view contract"],
    [/^(\d{1,2}\/\d{1,2})\s+(월|화|수|목|금|토|일)\s+(.+)$/, (_, md, d, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${md} ${m[d] || d} ${translateKoToEn(rest)}`;
    }],
    [/^Rolling 7d \((\d+) buckets\) as of (\d{1,2}\/\d{1,2})\s+(월|화|수|목|금|토|일)\s+(.+)$/, (_, b, md, d, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Rolling 7d (${b} buckets) as of ${md} ${m[d] || d} ${translateKoToEn(rest)}`;
    }],
    [/^관측\s*(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)$/, (_, mo, day, t) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `Observed ${ms[Number(mo)] || mo} ${day} ${t}`;
    }],
    [/^(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)(.*)$/, (_, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `${ms[Number(mo)] || mo} ${day} ${t}${tail ? translateKoToEn(tail) : ""}`;
    }],
    [/^No anomalies\s*·\s*Observed\s*(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)\s*\(([^)]+)\)$/, (_, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `No anomalies · Observed ${ms[Number(mo)] || mo} ${day} ${t} (${tail})`;
    }],
    [/^SSE checked\s+([0-9:]+)\s*\(방금 전 확인\)$/, (_, t) => `SSE checked ${t} (checked just now)`],
    [/^Now\s*구간\s*([0-9:]+)$/, (_, t) => `Now window ${t}`],
    [/^종합\s*([0-9.]+%)$/, (_, p) => `Overall ${p}`],
    [/^활성\s*권장\s*([0-9,/]+)$/, (_, n) => `${n} active recommendations`],
    [/^서비스\s*은퇴\s*([0-9,]+)건$/, (_, n) => `${n} service retirement${n === "1" ? "" : "s"}`],
    [/^연\s*추정\s*절감\s*(.+)$/, (_, v) => `Est. annual savings ${v}`],
    [/^(.+?)\s+실측\s*포스처\s*점수\s*([0-9.]+%)$/, (_, p, s) => `${translateKoToEn(p)} live posture score ${s}`],
    [/^개선\s*권장\s*([0-9,]+)건$/, (_, n) => `${n} recommendation${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)\/([0-9,]+)\s*준수\s*\(([0-9.]+%)\)$/, (_, a, b, p) => `${a}/${b} compliant (${p})`],
    [/^누적\s*감사\s*([0-9,]+)건$/, (_, n) => `${n} total audit records`],
    [/^Type:\s*(\S+)\s*\(검증된\s*방향성\s*엣지\)$/, (_, t) => `Type: ${t} (verified directed edge)`],
    [/^관계\s*경로:\s*(.+)$/, (_, rest) => `Relationship path: ${translateKoToEn(rest)}`],
    [/^조직\s*보고\s*경로:\s*(.+)$/, (_, rest) => `Org reporting line: ${rest}`],
    [/^(기준선|현재)\s*([0-9].+)$/, (_, lbl, val) => `${lbl === "기준선" ? "Baseline" : "Current"} ${translateKoToEn(val)}`],
    [/^(.+?):\s*미측정\s*항목을\s*0으로\s*대체하지\s*않습니다\.?$/, (_, prefix) => `${translateKoToEn(prefix)}: Unmeasured items are never substituted with 0.`],
    [/^모델\s+([^\s·]+)$/, (_, m) => `Model ${m}`],
    [/^입력\s*([0-9,]+)\s*\/\s*출력\s*([0-9,]+)\s*토큰$/, (_, i, o) => `In ${i} / Out ${o} tokens`],
    [/^Last\s*(\d+)s\s*SSE\s*0\s*\(연결\s*핑\s*정상\)$/, (_, s) => `Last ${s}s SSE 0 (ping Healthy)`],
    [/^Latest:\s*(.+)$/, (_, r) => `Latest: ${translateKoToEn(r)}`],
    [/^Workflow\s+(.+)$/, (_, r) => `Workflow ${translateKoToEn(r)}`],
    [/^누적\s*([0-9,]+)$/, (_, n) => `${n} total`],
    [/^(.+?)\s+작업\s*이력\s*보기$/, (_, a) => `View ${a} activity history`],
    [/^신호:\s*(.+)$/, (_, s) => `Signals: ${s}`],
    [/^수신\s*대상:\s*(.+)$/, (_, r) => `Recipient: ${translateKoToEn(r)}`],
    [/^(.+?)\s*\(Signed-in account\)$/, (_, a) => `${translateKoToEn(a)} (Signed-in account)`],
    [/^보고\s*연결:\s*(.+)$/, (_, r) => `Reporting link: ${r}`],
    [/^Selected cell:\s*(월|화|수|목|금|토|일)\s+(\S+):\s*(.+)$/, (_, d, h, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Selected cell: ${m[d] || d} ${h}: ${translateKoToEn(rest)}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})$/, (_, d, md) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{2}h\+?|\+\d+h):\s*(.+)$/, (_, d, h, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${h}: ${translateKoToEn(rest)}`;
    }],
    [/^▼\s*([0-9,]+)건\s*→\s*([0-9,]+)$/, (_, a, b) => `▼ ${a} → ${b}`],
    [/^(\d+)개\s*운영\s*분기$/, (_, n) => `${n} operating branches`],
    [/^안전장치\s*(\d+)\s*\/\s*(\d+)\s*항목\s*확인$/, (_, a, b) => `${a} / ${b} safeguards verified`],
    [/^활성\s*규칙\s*([0-9,]+)개$/, (_, n) => `${n} active rules`],
    [/^정책\s*([0-9,]+)개$/, (_, n) => `${n} policies`],
    [/^([0-9,]+)\s*정책$/, (_, n) => `${n} policies`],
    [/^대화\s*전달\s*([0-9,]+)건$/, (_, n) => `${n} chat deliveries`],
    [/^전달\s*#([0-9,]+)$/, (_, n) => `Delivery #${n}`],
    [/^([0-9,]+)건\s*롤백$/, (_, n) => `${n} rollbacks`],
    [/^표본\s*([0-9,]+)건\s*로드$/, (_, n) => `${n} samples loaded`],
    [/^표본\s*전체\s*([0-9,]+)$/, (_, n) => `Sample total ${n}`],
    [/^전체\s*([0-9,]+)개\s*통합$/, (_, n) => `All ${n} unified`],
    [/^전체\s*([0-9,]+)개\s*리소스$/, (_, n) => `All ${n} resources`],
    [/^표시\s*([0-9,]+)개\s*·\s*(\d+)-Hop\s*누적\s*([0-9,]+)개$/, (_, a, h, b) => `Showing ${a} · ${h}-Hop cumulative ${b}`],
    [/^표시\s*([0-9,]+)\s*\/\s*실측\s*전체\s*([0-9,]+)개\s*리소스$/, (_, a, b) => `Showing ${a} / ${b} live resources`],
    [/^표시\s*([0-9,]+)\s*\/\s*([0-9,]+)개\s*실제 적용 전환\s*후보$/, (_, a, b) => `Showing ${a} / ${b} promotion candidates`],
    [/^표시\s*([0-9,]+)\s*\/\s*Sample\s*([0-9,]+)건$/, (_, a, b) => `Showing ${a} / ${b} samples`],
    [/^↓\s*연결\s*관계:\s*(.+)$/, (_, r) => `↓ Relationship: ${translateKoToEn(r)}`],
    [/^실측\s*연결\s*경로\s*확인\s*\(([^)]+)\)$/, (_, h) => `Verified live path (${h})`],
    [/^SSE\s*확인\s*([0-9:]+)\s*\(방금\s*전\s*확인\)$/, (_, t) => `SSE checked ${t} (just now)`],
    [/^([0-9:]+)\s*\((\d+)(초|분|시간|일)\s*전\)$/, (_, t, n, u) => `${t} (${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago)`],
    [/^분석\s*실행\s*이력\s*\((\d+)\)$/, (_, n) => `Analysis Runs (${n})`],
    [/^최적화\s*케이스\s*\((\d+)\)$/, (_, n) => `Optimization Cases (${n})`],
    [/^PostgreSQL\s+([^\s]+)\s+실측$/, (_, t) => `PostgreSQL ${t} live`],
    [/^PostgreSQL\s*실측\s*스코프$/, () => "PostgreSQL live scope"],
    [/^PostgreSQL\s*실측\s*커넥터\s*상태$/, () => "PostgreSQL live connector status"],
    [/^PostgreSQL\s*카탈로그\s*실측$/, () => "PostgreSQL catalog live"],
    [/^Azure\s*Resource\s*Graph\s*스냅샷\s*#(\d+)$/, (_, n) => `Azure Resource Graph snapshot #${n}`],
    [/^감지된\s*주의\s*항목\s*([0-9,]+)건$/, (_, n) => `${n} detected advisory items`],
    [/^모니터링\s*점검\s*완료율\s*([0-9.]+%)$/, (_, p) => `Monitoring check completion ${p}`],
    [/^자동\s*삭제\s*방지\s*보관\s*([0-9.]+%)$/, (_, p) => `Soft-delete retention ${p}`],
    [/^운영\s*이력\s*무결성\s*([0-9.]+%)$/, (_, p) => `Audit ledger integrity ${p}`],
    [/^전체\s*([0-9,]+)건\s*중\s*차지\s*비중$/, (_, n) => `Share of ${n} total`],
    [/^전체\s*([0-9,]+)건\s*중\s*관측\s*·\s*감시\s*비중입니다\.?$/, (_, n) => `Observe/shadow share out of ${n} total records.`],
    [/^PostgreSQL\s*운영\s*이력\s*실측\s*집계\s*\(전체\s*누적\s*([0-9,]+)건\)\.\s*클릭하면\s*전체\s*보기로\s*전환합니다\.?$/, (_, n) => `Live PostgreSQL audit ledger count (${n} total). Click to switch to full view.`],
    [/^포커스:\s*(.+)$/, (_, r) => `Focus: ${translateKoToEn(r)}`],
    [/^선택된\s*영역:\s*(.+?):\s*하단\s*세부\s*지표\s*및\s*비교표\s*행이\s*강조되었습니다\.?$/, (_, r) => `Selected vertical: ${translateKoToEn(r)} — detailed metrics and comparison row highlighted below.`],
    [/^관측\s*이벤트\s*([0-9,]+)건$/, (_, n) => `${n} observed events`],
    [/^구간\s*전체\s*([0-9,]+)건\s*\(자동\s*(\d+)\s*·\s*SRE\s*(\d+)\s*·\s*위험관문\s*(\d+)\s*·\s*승인\s*(\d+)\)$/, (_, t, a, b, c, d) => `Bucket total ${t} (Auto ${a} · SRE ${b} · Risk Gate ${c} · Approval ${d})`],
    [/^Azure\s*리소스\s*중\s*([0-9.]+%)\s*차지$/, (_, p) => `${p} of Azure resources`],
    [/^클릭\s*시\s*리소스\s*맵\s*필터$/, () => "Click to filter resource map"],
    [/^복원력\s*([0-9,]+)건$/, (_, n) => `Resilience ${n}`],
    [/^변경\s*([0-9,]+)건$/, (_, n) => `Change ${n}`],
    [/^비용\s*([0-9,]+)건$/, (_, n) => `Cost ${n}`],
    [/^미귀속\s*([0-9,]+)건$/, (_, n) => `Unattributed ${n}`],
    [/^T1\s*경량\s*([0-9,]+)토큰\s*\((\d+)회\)$/, (_, tok, n) => `T1 light ${tok} tokens (${n} calls)`],
    [/^T2\s*심층\s*([0-9,]+)토큰\s*\((\d+)회\)$/, (_, tok, n) => `T2 deep ${tok} tokens (${n} calls)`],
    [/^추정\s*비용\s*(.+)$/, (_, c) => `Est. cost ${c}`],
    [/^AI\s*호출\s*([0-9,]+)건$/, (_, n) => `${n} AI calls`],
    [/^AI\s*호출\s*현황$/, () => "AI call status"],
    [/^Copy\s+(.+)\s+code$/, (_, inner) => `Copy ${translateKoToEn(inner)} code`],
    [/^Open\s+2\.\s*AI\s*모델\s*라우팅\s*·\s*예산\s*설정$/, () => "2. Open AI model routing & budget settings"],
    [/^(\d+)d\s*실측\s*집계$/, (_, d) => `${d}d live aggregate`],
    [/^1\.\s*상태\s*미수집\s*([0-9,]+)개\s*리소스만\s*필터링해\s*원인\s*확인$/, (_, n) => `1. Filter ${n} uncollected-state resources to inspect root cause`],
    [/^전체\s*장애\s*([0-9,]+)건\s*중\s*진행\s*([0-9,]+)건,\s*규칙\s*위반\s*([0-9,]+)건이\s*기록되었습니다\.?$/, (_, a, b, c) => `${b} active out of ${a} total incidents, with ${c} rule violations recorded.`],
    [/^(\d+)일\s*주요\s*위반·승인\s*요청\s*상위\s*항목$/, (_, d) => `Top ${d}d violations & approval requests`],
    [/^(\d+)일\s*규칙별\s*탐지\s*vs\s*위반·승인\s*요청$/, (_, d) => `${d}d detections vs violations & approvals by rule`],
    [/^([A-Za-z]+)\s+([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, k, a, b, inner) => `${k} ${a} / ${b} total (${translateKoToEn(inner)})`],
    [/^(.+?)\s+평가\s*([0-9,]+)건\s*중\s*위반·승인\s*([0-9,]+)건$/, (_, k, a, b) => `${b} violations/approvals out of ${a} ${translateKoToEn(k)} evaluations`],
    [/^◀\s*마지막\s*기록\s*구간\s*보기\s*\(([^)]+)\)$/, (_, meta) => `◀ Jump to latest recorded window (${translateKoToEn(meta)})`],
    [/^Lens:\s*(.+)$/, (_, l) => `Lens: ${translateKoToEn(l)}`],
    [/^-\s*(.+?)\s*\(기존\s*기준\s*유지\)$/, (_, name) => `- ${translateKoToEn(name)} (keep current baseline)`],
    [/^\+\s*(.+?)\s*→\s*(.+?)\s*\(모의\s*실행\s*검토\s*초안\)$/, (_, name, val) => `+ ${translateKoToEn(name)} → ${translateKoToEn(val)} (Shadow review draft)`],
    [/^규칙\s*준수\s*([0-9,]+)건$/, (_, n) => `${n} compliant`],
    [/^비용\s*([0-9,]+)$/, (_, n) => `Cost ${n}`],
    [/^(월|화|수|목|금|토|일)\s+(오늘|어제)\s+(\d{1,2}\/\d{1,2})$/, (_, d, rel, md) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${rel === "오늘" ? "Today" : "Yesterday"} ${md}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})\s+(\d{2})시\s*에이전트\s*활동$/, (_, d, md, h) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md} ${h}:00 Agent Activity`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})\s+(\d{2})시\s*구간\s*\(KST\):\s*실측\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, d, md, h, n, note) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md} ${h}:00 window (KST): ${n} live events (${translateKoToEn(note)})`;
    }],
    [/^해당\s*(\d+)시간\s*구간에\s*기록된\s*에이전트\s*이벤트\s*없음$/, (_, h) => `no agent events recorded in this ${h}h window`],
    [/^전담\s*영역:\s*(.+)$/, (_, r) => `Owns: ${translateKoToEn(r)}`],
    [/^실DB\s*전체\s*([0-9,]+)인스턴스$/, (_, n) => `Live DB ${n} instances`],
    [/^(.+?)\s+대상에서\s+'([^']+)'\s+규칙과\s+관련해\s+(.+?)\s+작업이\s+정책\s+심의\s+엔진에\s+의해\s+기록되었습니다\.\s*\(([^)]+)\)$/, (_, t, rule, act, meta) => `Policy review engine recorded ${translateKoToEn(act)} for rule '${rule}' on ${t} (${translateKoToEn(meta)}).`],
    [/^운영\s*활동\s*기록$/, () => "operations activity"],
    [/^심각도\s*(긴급|높음|보통|낮음)$/, (_, lv) => `Severity ${translateKoToEn(lv)}`],
    [/^시간별\s*상태\s*·\s*감사\s*타임라인\s*\(최신\s*관측:\s*([^)]+)\)$/, (_, ts) => `Hourly Status & Audit Timeline (Latest: ${translateKoToEn(ts)})`],
    [/^(.+?)\s+기준\s*1~3홉\s*실측$/, (_, scope) => `Live 1–3 hop scope from ${scope}`],
    [/^리소스\s*그룹\s*'([^']+)'\s*변경\s*시\s*1~3홉\s*파급\s*영향\s*분석\s*대상입니다\.?$/, (_, rg) => `1–3 hop blast-radius analysis target when modifying resource group '${rg}'.`],
    [/^관찰\s*기간\s*미달\s*\(([0-9.]+)\/(\d+)일\),\s*검토\s*표본\s*부족\s*\((\d+)\/(\d+)건\)$/, (_, a, b, c, d) => `Observation period unmet (${a}/${b}d), insufficient review samples (${c}/${d})`],
    [/^Safely held in observe-only mode due to unmet criteria \((.+)\)\.?$/, (_, inner) => {
      const fixed = inner
        .replace(/관찰\s*기간\s*미달\s*\(([0-9.]+)\/(\d+)일\)/g, "observation period unmet ($1/$2d)")
        .replace(/검토\s*표본\s*부족\s*\((\d+)\/(\d+)건\)/g, "insufficient review samples ($1/$2)")
        .replace(/운영자\s*검토\s*판정\s*없음/g, "no operator review verdict");
      return `Safely held in observe-only mode due to unmet criteria (${fixed}).`;
    }],
    [/^Before modifying (.+?), all 7 safeguards \([^)]+\) and Approval Queue verification are required\.?$/, (_, target) => `Before modifying ${target}, all 7 safeguards (stop condition, tested rollback, blast radius, dry-run, lock, idempotency key, two-phase audit) and Approval Queue verification are required.`],
    [/^Handling ([0-9.]+%) of total Pantheon activity \(([^)]+)\)\.\s*(.+)$/, (_, pct, cnt, rest) => `Handling ${pct} of total Pantheon activity (${cnt}). ${translateKoToEn(rest)}`],
    [/^Live coverage for (.+?): (.+?) latest (\d{1,2})월 (\d{1,2})일 ([0-9:]+)\s*·\s*(.+)$/, (_, head, mid, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `Live coverage for ${head}: ${mid} latest ${ms[Number(mo)] || mo} ${day} ${t} · ${translateKoToEn(tail)}`;
    }],
    [/^DB\s*응답\s*(\d+)ms$/, (_, n) => `DB latency ${n}ms`],
    [/^보존 정책\s*(\d+)건$/, (_, n) => `${n} retention policies`],
    [/^AI 모델 호출\s*([0-9,]+)건$/, (_, n) => `${n} AI model calls`],
    [/^LLM 호출\s*([0-9,]+)건$/, (_, n) => `${n} LLM calls`],
    [/^감사 기록\s*([0-9,]+)건$/, (_, n) => `${n} audit records`],
    [/^메모\s*([0-9,]+)건$/, (_, n) => `${n} memories`],
    [/^보존\s*([0-9,]+)건$/, (_, n) => `${n} policies`],
    [/^브리핑\s*([0-9,]+)건$/, (_, n) => `${n} briefings`],
    [/^수집기\s*([0-9,]+)건$/, (_, n) => `${n} collectors`],
    [/^미수집\s*([0-9,]+)건$/, (_, n) => `${n} uncollected`],
    [/^정책 항목\s*([0-9,]+)건$/, (_, n) => `${n} policy items`],
    [/^연결\s*([0-9,]+)건$/, (_, n) => `${n} linked`],
    [/^대기\s*([0-9,]+)건$/, (_, n) => `${n} pending`],
    [/^충분\s*(\d+)\s*·\s*단일\s*(\d+)\s*·\s*미배정\s*(\d+)$/, (_, a, b, c) => `Covered ${a} · Single ${b} · Unassigned ${c}`],
    [/^저장된 메모:\s*(.+)$/, (_, s) => `Saved memories: ${translateKoToEn(s)}`],
    [/^표시 언어가\s*(.+?)(?:으로|로)\s*브라우저에 저장되었습니다\.?$/, (_, l) => `Display language saved to this browser as ${l}.`],
    [/^표시 언어가\s*(.+?)(?:으로|로)\s*선택되었습니다\.?$/, (_, l) => `Display language set to ${l}.`],
    [/^화면 테마가\s*(다크|라이트)\s*모드로 즉시 적용되었습니다\.?$/, (_, m) => `Theme switched to ${m === "다크" ? "Dark" : "Light"} mode.`],
    [/^테마가\s*(다크|라이트)\s*모드로 즉시 적용되었습니다\.?$/, (_, m) => `Theme switched to ${m === "다크" ? "Dark" : "Light"} mode.`],
    [/^모션 축소가\s*(활성화|해제)되어 이 브라우저에 즉시 적용되었습니다\.?$/, (_, m) => `Reduced motion ${m === "활성화" ? "enabled" : "disabled"} for this browser.`],
    [/^저장되지 않은\s*(.*?)\s*변경\s*(\d+)건이 있습니다\.?$/, (_, area, n) => `${n} unsaved ${area ? translateKoToEn(area) + " " : ""}change(s).`],
    [/^제목:\s*(.+)$/, (_, s) => `Subject: ${translateKoToEn(s)}`],
    [/^근거:\s*(.+)$/, (_, s) => `Evidence: ${translateKoToEn(s)}`],
    [/^원인:\s*(.+)$/, (_, s) => `Cause: ${translateKoToEn(s)}`],
    [/^대상:\s*(.+)$/, (_, s) => `Target: ${translateKoToEn(s)}`],
    [/^출처:\s*(.+)$/, (_, s) => `Source: ${translateKoToEn(s)}`],
    [/^실측 연결됨$/, () => "Live connected"],
    [/^PostgreSQL 실측$/, () => "PostgreSQL live"],
    [/^실시간 연결됨\s*\(([^)]+)\)$/, (_, meta) => `Live connected (${translateKoToEn(meta)})`],
    [/^실시간 연결됨$/, () => "Live connected"],
    [/^실측\s*\(([^)]+)\)$/, (_, meta) => `Measured (${translateKoToEn(meta)})`],
    [/^미측정\s*\(([^)]+)\)$/, (_, meta) => `Not measured (${translateKoToEn(meta)})`],
    [/^Live\s*·\s*미측정\s*\(([^)]+)\)$/, (_, meta) => `Live · Not measured (${translateKoToEn(meta)})`],
    [/^Azure\s*리소스\s*([0-9,]+)개$/, (_, n) => `${n} Azure resources`],
    [/^Azure\s*리소스\s*미측정$/, () => "Azure resources not measured"],
    [/^HTTP\s*(\d{3})\s*·\s*실측\s*데이터\s*미측정$/, (_, code) => `HTTP ${code} · Live data not measured`],
    [/^인증\s*필요\s*\(HTTP\s*(\d{3})\)$/, (_, code) => `Auth required (HTTP ${code})`],
    [/^실측\s*원장\(([^)]+)\):\s*(.+)$/, (_, win, rest) => `Live ledger (${win}): ${translateKoToEn(rest)}`],
    [/^실측\s*주요\s*관측\s*항목\s*및\s*감사\s*드릴다운\s*\(([^)]+)\)$/, (_, st) => `Key Live Observations & Audit Drill-Down (${translateKoToEn(st)})`],
    [/^\+(\d+)(?:건|개)\s*더\s*보기\s*\(남은\s*([0-9,]+)(?:건|개)\)$/, (_, a, b) => `Show +${a} more (${b} remaining)`],
    [/^(.+?)\s+갱신$/, (_, age) => `Updated ${translateKoToEn(age)}`],
    // Chat engine & shared dynamic patterns
    [/^참고\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} reference${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)단계\s*기록됨$/, (_, n) => `${n} step${n === "1" ? "" : "s"} recorded`],
    [/^([0-9,]+)단계\s*기록됨\s*·\s*실패\s*([0-9,]+)$/, (_, n, f) => `${n} steps recorded · ${f} failed`],
    [/^응답\s*연결\s*오류\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Connection error · ${n} steps recorded`],
    [/^중단됨\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Stopped · ${n} steps recorded`],
    [/^([0-9,]+)단계\s*중\s*([0-9,]+)단계\s*완료$/, (_, tot, done) => `${done} of ${tot} steps completed`],
    [/^([0-9,]+)단계\s*완료\s*·\s*전체\s*단계\s*수\s*알\s*수\s*없음$/, (_, done) => `${done} steps completed · total unknown`],
    [/^조회\s*([0-9,]+)건$/, (_, n) => `${n} quer${n === "1" ? "y" : "ies"}`],
    [/^인용\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} cited source${n === "1" ? "" : "s"}`],
    [/^인용\s*([0-9,]+)건$/, (_, n) => `${n} citation${n === "1" ? "" : "s"}`],
    [/^인용\s*([0-9,]+)$/, (_, n) => `Citation ${n}`],
    [/^출처\s*([0-9,]+)$/, (_, n) => `Source ${n}`],
    [/^주장\s*([0-9,]+)$/, (_, n) => `Claim ${n}`],
    [/^검사\s*([0-9,]+)\/([0-9,]+)$/, (_, d, t) => `Checks ${d}/${t}`],
    [/^([0-9,]+)행$/, (_, n) => `${n} row${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)자$/, (_, n) => `${n} chars`],
    [/^추정\s*입력\s*~([0-9,]+)$/, (_, n) => `Est. input ~${n}`],
    [/^입력\s*([0-9,]+)\s*·\s*출력\s*([0-9,]+)$/, (_, i, o) => `In ${i} · Out ${o}`],
    [/^의도:\s*(.+)$/, (_, v) => `Intent: ${translateKoToEn(v)}`],
    [/^티어:\s*(.+)$/, (_, v) => `Tier: ${translateKoToEn(v)}`],
    [/^모드:\s*(.+)$/, (_, v) => `Mode: ${translateKoToEn(v)}`],
    [/^키워드:\s*(.+)$/, (_, v) => `Keywords: ${v}`],
    [/^참고\s*출처\s*([0-9,]+)\s*보기$/, (_, n) => `View reference ${n}`],
    [/^추정\s*~([0-9,]+)\s*토큰$/, (_, n) => `Est. ~${n} tokens`],
    [/^이전\s*대화\s*([0-9,]+)턴$/, (_, n) => `${n} prior turn${n === "1" ? "" : "s"}`],
    [/^(.+?)\s*코드\s*복사$/, (_, lbl) => `Copy ${lbl} code`],
    [/^이\s*출처를\s*인용한\s*답변\s*문장\s*\(([0-9,]+)\)$/, (_, n) => `Answer sentences citing this source (${n})`],
    [/^기록된\s*소요의\s*([0-9.]+)%$/, (_, p) => `${p}% of recorded duration`],
    [/^기록된\s*소요의\s*([0-9.]+)%\s*·\s*기록\s*순서\s*기준\s*배치\(시작\s*시각\s*미측정\)$/, (_, p) => `${p}% of recorded duration · ordered by trace sequence (start time not measured)`],
    [/^([0-9,]+)개\s*표준\s*리소스\s*유형\s*·\s*([0-9,]+)개\s*구독$/, (_, a, b) => `${a} standard resource types · ${b} subscriptions`],
    [/^기술\s*상세\s*\((\d+)개\s*항목\)$/, (_, n) => `Technical details (${n} items)`],
    [/^(.+?)에\s*갱신되었습니다$/, (_, age) => `Updated ${translateKoToEn(age)}`],
    [/^새\s*기록\s*\+([0-9,]+)건$/, (_, n) => `New records +${n}`],
    [/^승인\s*대기\s*([0-9,—-]+)건$/, (_, n) => `${n} pending approval`],
    [/^관측\s*리소스\s*([0-9,—-]+)개$/, (_, n) => `${n} observed resources`],
    [/^최근\s*관측:\s*(.+)$/, (_, target) => `Latest observation: ${translateKoToEn(target)}`],
    [/^원장\s*#([0-9,]+)$/, (_, n) => `Ledger #${n}`],
    [/^DB\s*응답\s*(.+)$/, (_, lat) => `DB latency ${lat}`],
    [/^실시간\s*새\s*이벤트\s*감지:\s*(.+)$/, (_, rest) => `New live event: ${translateKoToEn(rest)}`],
    [/^(.+?)\s+대상\s*7대\s*안전장치\s*사전\s*검증\s*및\s*IaC\s*Fix\s*PR\s*초안을\s*생성하고\s*있습니다\s*\(실제\s*리소스\s*미변경\)…$/, (_, t) => `Running 7-safeguard dry-run and drafting IaC Fix PR for ${t} (no live resource changes)…`],
    [/^([가-힣][가-힣\s/·-]{0,24})\s*\(([A-Za-z][A-Za-z0-9\s./+-]{1,36})\)$/, (_, _ko, en) => en],
  ];

  // Domain-registered dictionaries and regex rules (loaded safely regardless of script order).
  const DOMAIN_CATALOG_MAP = new Map();
  const DOMAIN_RULES = [];

  // Korean and English of one text, as a screen script gave them to t() (bounded).
  const PAIR_MAP = new Map();
  const MAX_PAIRS = 4000;

  // Cache for translated strings (bounded to avoid unbounded memory growth).
  const TRANSLATION_CACHE = new Map();
  const MAX_CACHE_ENTRIES = 12000;

  function cacheSet(k, v) {
    if (TRANSLATION_CACHE.size >= MAX_CACHE_ENTRIES) {
      TRANSLATION_CACHE.clear();
    }
    TRANSLATION_CACHE.set(k, v);
    return v;
  }

  function lookupExact(norm) {
    if (DOMAIN_CATALOG_MAP.has(norm)) {
      return DOMAIN_CATALOG_MAP.get(norm);
    }
    const ext = window.__FDAI_I18N_CATALOG__;
    if (ext && Object.prototype.hasOwnProperty.call(ext, norm)) {
      return ext[norm];
    }
    return EXACT_MAP.has(norm) ? EXACT_MAP.get(norm) : PAIR_MAP.get(norm);
  }

  function preserveEdgeSpace(orig, translated) {
    const lead = (orig.match(/^\s*/) || [""])[0];
    const trail = (orig.match(/\s*$/) || [""])[0];
    return `${lead}${translated}${trail}`;
  }

  function translateSegment(seg) {
    const norm = seg.replace(/\s+/g, " ").trim();
    if (!norm || !KO_RE.test(norm)) return seg;
    if (TRANSLATION_CACHE.has(norm)) {
      return preserveEdgeSpace(seg, TRANSLATION_CACHE.get(norm));
    }

    const exact = lookupExact(norm);
    if (exact !== undefined) {
      return preserveEdgeSpace(seg, cacheSet(norm, exact));
    }

    for (let i = 0; i < DOMAIN_RULES.length; i += 1) {
      const [re, fn] = DOMAIN_RULES[i];
      const m = norm.match(re);
      if (m) {
        let res = fn(...m);
        if (res && res !== norm) {
          if (KO_RE.test(res)) {
            const refined = translateSegment(res);
            if (refined && refined !== res) res = refined;
          }
          return preserveEdgeSpace(seg, cacheSet(norm, res));
        }
      }
    }

    for (let i = 0; i < PATTERN_RULES.length; i += 1) {
      const [re, fn] = PATTERN_RULES[i];
      const m = norm.match(re);
      if (m) {
        const res = fn(...m);
        if (res && res !== norm) {
          return preserveEdgeSpace(seg, cacheSet(norm, res));
        }
      }
    }

    // Prioritize exact-label "A: B" before middle-dot splitting so labels containing " · " stay intact.
    const exactColonIdx = norm.indexOf(": ");
    if (exactColonIdx > 0 && !norm.includes("://")) {
      const lhs = norm.slice(0, exactColonIdx).trim();
      const rhs = norm.slice(exactColonIdx + 2).trim();
      if (lhs && rhs && lookupExact(lhs) !== undefined) {
        const lhsTr = lookupExact(lhs);
        const rhsTr = translateSegment(rhs).trim();
        return preserveEdgeSpace(seg, cacheSet(norm, `${lhsTr}: ${rhsTr}`));
      }
    }

    // Strip stray leading/trailing middle-dot separators when translating fragments
    if (norm.startsWith("· ")) {
      const rest = norm.slice(2).trim();
      const restTr = translateSegment(rest).trim();
      if (restTr !== rest) {
        return preserveEdgeSpace(seg, cacheSet(norm, `· ${restTr}`));
      }
    }
    if (norm.endsWith(" ·")) {
      const base = norm.slice(0, -2).trim();
      const baseTr = translateSegment(base).trim();
      if (baseTr !== base) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${baseTr} ·`));
      }
    }

    // Split compound middle-dot or arrow badges/subtitles: "A · B · C" or "A →"
    if (norm.endsWith("→")) {
      const base = norm.slice(0, -1).trim();
      const baseTr = translateSegment(base).trim();
      if (baseTr !== base && !KO_RE.test(baseTr)) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${baseTr} →`));
      }
    }
    if (norm.includes(" | ")) {
      const parts = norm.split(" | ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" | ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" → ")) {
      const parts = norm.split(" → ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" → ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" ↔ ")) {
      const parts = norm.split(" ↔ ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" ↔ ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" — ")) {
      const parts = norm.split(" — ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" — ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" · ")) {
      const parts = norm.split(" · ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" · ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" / ")) {
      const parts = norm.split(" / ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" / ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    // Split label: value pairs such as "사람 확인 필요: 미측정" (avoid URLs)
    const colonIdx = norm.indexOf(": ");
    if (colonIdx > 0 && !norm.includes("://")) {
      const lhs = norm.slice(0, colonIdx).trim();
      const rhs = norm.slice(colonIdx + 2).trim();
      if (lhs && rhs) {
        const lhsTr = translateSegment(lhs).trim();
        const rhsTr = translateSegment(rhs).trim();
        if (lhsTr !== lhs || rhsTr !== rhs) {
          const combined = `${lhsTr}: ${rhsTr}`;
          return preserveEdgeSpace(seg, cacheSet(norm, combined));
        }
      }
    }
    // Translate "Prefix (Inner)" when both segments resolve cleanly without leftover Korean.
    const parenMatch = norm.match(/^(.+?)\s*\(([^()]+)\)$/);
    if (parenMatch) {
      const head = parenMatch[1].trim();
      const inner = parenMatch[2].trim();
      const headTr = translateSegment(head).trim();
      const innerTr = translateSegment(inner).trim();
      if ((headTr !== head || innerTr !== inner) && !KO_RE.test(headTr) && !KO_RE.test(innerTr)) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${headTr} (${innerTr})`));
      }
    }

    // Never perform partial-word substitution that creates broken mixed Korean-English text.
    // Remember that this text has no English: a long text asks for the same pieces so often that
    // the page stops answering. The cache is emptied when a catalog adds texts.
    cacheSet(norm, norm);
    return seg;
  }

  function translateKoToEn(raw) {
    const s = String(raw ?? "");
    if (!s || !KO_RE.test(s)) return s;
    const norm = s.replace(/\s+/g, " ").trim();
    const exact = lookupExact(norm);
    if (exact !== undefined) {
      return preserveEdgeSpace(s, exact);
    }
    return translateSegment(s);
  }

  function readStoredLang() {
    try {
      const qpLang = new URLSearchParams(window.location.search || "").get("lang");
      if (qpLang === "en" || qpLang === "ko") {
        return qpLang;
      }
    } catch (_e) { /* ignore malformed URL */ }
    try {
      const parsed = JSON.parse(localStorage.getItem(BROWSER_PREFS_KEY) || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) {
        return parsed.lang;
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
    // Nobody chose a language here yet, so follow what this browser asks for.
    const asked = String(window.navigator?.languages?.[0] || window.navigator?.language || "").toLowerCase();
    if (/^(en|ko)\b/.test(asked)) return asked.slice(0, 2);
    const docLang = String(document.documentElement.lang || "ko").trim().toLowerCase();
    return docLang === "en" || docLang.startsWith("en-") ? "en" : "ko";
  }

  const origTextMap = new WeakMap();
  const origAttrMap = new WeakMap();
  // What this engine last wrote into a node. Text that still equals it is our own output, so the
  // kept original is translated again. A first pass runs before the English catalog has loaded and
  // can leave part of a sentence in Korean.
  const shownTextMap = new WeakMap();
  const shownAttrMap = new WeakMap();
  let origDocTitle = "";
  let currentLang = readStoredLang();
  let isApplying = false;
  let observer = null;
  let pendingRoots = new Set();
  let flushScheduled = false;

  const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEXTAREA", "PRE"]);

  function shouldSkipTextNode(node) {
    const parent = node.parentElement;
    if (!parent) return true;
    if (SKIP_TAGS.has(parent.tagName)) return true;
    // Code stays as it is, except the before and after notes, which the console writes.
    if (!parent.closest("[data-i18n-notes]") && parent.closest("[data-i18n-skip], pre, .cs-code-pre, .ed-hl:not(.diff-line-del, .diff-line-add), .sl-url-code")) {
      return true;
    }
    // Skip inline <code> unless it holds Korean operator prose (e.g., drawer-tech-row values).
    if (parent.tagName === "CODE" && !KO_RE.test(node.nodeValue || "") && !origTextMap.has(node)) {
      return true;
    }
    // Preserve language selector option names ("한국어" / "English") as endonyms.
    if (parent.tagName === "OPTION" && parent.parentElement?.id === "slLocaleSelect") {
      return true;
    }
    if (parent.hasAttribute("data-so-locale") || parent.hasAttribute("data-so-live-lang")) {
      return true;
    }
    return false;
  }

  /** The wording a template gives its own element. Icons and notes that the console adds later do not count. */
  function givenText(parent, attr) {
    const text = parent && parent.getAttribute(attr);
    return text && Array.from(parent.children).every((c) => c.matches(".cs-act-ico, .cs-act-sr-only, .cs-act-write-dot")) ? text : null;
  }

  function applyTextNode(node, lang) {
    if (shouldSkipTextNode(node)) return;
    const parent = node.parentElement;
    const explicitEn = givenText(parent, "data-i18n-en");
    const explicitKo = givenText(parent, "data-i18n-ko");
    const cur = node.nodeValue || "";
    if (!cur.trim()) return;

    if (lang === "en") {
      if (explicitEn) {
        if (!origTextMap.has(node)) {
          origTextMap.set(node, explicitKo || cur);
        }
        const next = preserveEdgeSpace(cur, explicitEn);
        if (cur !== next) node.nodeValue = next;
        return;
      }
      if (KO_RE.test(cur)) {
        const own = origTextMap.has(node) && shownTextMap.get(node) === cur;
        if (!own) origTextMap.set(node, cur);
        const next = translateWhole(origTextMap.get(node));
        shownTextMap.set(node, next);
        if (next !== cur) node.nodeValue = next;
      } else if (origTextMap.has(node)) {
        const orig = origTextMap.get(node);
        const expected = translateKoToEn(orig);
        if (cur !== expected && !KO_RE.test(cur)) {
          // External JS replaced text with non-Korean string; keep it.
          origTextMap.delete(node);
        }
      }
    } else {
      if (explicitKo) {
        if (!origTextMap.has(node)) {
          origTextMap.set(node, explicitKo);
        }
        const next = preserveEdgeSpace(cur, explicitKo);
        if (cur !== next) node.nodeValue = next;
        return;
      }
      if (origTextMap.has(node)) {
        const orig = origTextMap.get(node);
        if (cur !== orig) node.nodeValue = orig;
      }
    }
  }

  /** The text of an element, part by part, in Korean as the script wrote it and in English. */
  function ownText(el) {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, null);
    let ko = "";
    const en = [];
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (n.parentElement && n.parentElement.closest(".fdai-text-ko")) continue;
      const own = origTextMap.has(n) && shownTextMap.get(n) === n.nodeValue;
      const raw = String((own ? origTextMap.get(n) : n.nodeValue) || "");
      const part = raw.replace(/\s+/g, " ").trim();
      ko += raw;
      if (part) en.push(shouldSkipTextNode(n) ? part : givenText(n.parentElement, "data-i18n-en") || translateWhole(part));
    }
    return { ko: ko.replace(/\s+/g, ""), en: en.join(" ").replace(/\s*\(opens in new tab\)/gi, "") };
  }

  /** A tooltip that only repeats the text of its element has no catalog entry when that text comes from
   * several parts, so it follows the parts. A script that copies the text names the attributes in
   * `data-own-text`, because the copy can hold text that is already half English. */
  function translateAttr(el, attr, orig) {
    const named = (el.getAttribute("data-own-text") || "").split(" ").includes(attr);
    const next = named ? "" : translateWhole(orig);
    if (!named && (!KO_RE.test(next) || el.childElementCount === 0)) return next;
    const own = ownText(el);
    return own.en && (named || own.ko === orig.replace(/\s+/g, "")) ? own.en : next || translateWhole(orig);
  }

  function applyElementAttrs(el, lang) {
    if (!(el instanceof Element)) return;
    // `data-i18n-skip="text"` keeps only the content, such as subscription names in a list. The label is still translated.
    if (el.hasAttribute("data-i18n-skip") && el.getAttribute("data-i18n-skip") !== "text") return;
    let map = origAttrMap.get(el);
    for (let i = 0; i < TRANSLATABLE_ATTRS.length; i += 1) {
      const attr = TRANSLATABLE_ATTRS[i];
      if (!el.hasAttribute(attr)) continue;
      const cur = el.getAttribute(attr) || "";
      if (!cur.trim()) continue;
      if (lang === "en") {
        if (KO_RE.test(cur)) {
          if (!map) {
            map = new Map();
            origAttrMap.set(el, map);
          }
          let shown = shownAttrMap.get(el);
          if (!shown) {
            shown = new Map();
            shownAttrMap.set(el, shown);
          }
          if (!(map.has(attr) && shown.get(attr) === cur)) map.set(attr, cur);
          const next = translateAttr(el, attr, map.get(attr));
          shown.set(attr, next);
          if (next !== cur) el.setAttribute(attr, next);
        }
      } else if (map && map.has(attr)) {
        const orig = map.get(attr);
        if (cur !== orig) el.setAttribute(attr, orig);
      }
    }
  }

  function applyDocumentTitle(lang) {
    const cur = document.title || "";
    if (lang === "en") {
      if (KO_RE.test(cur)) {
        origDocTitle = cur;
        document.title = translateKoToEn(cur);
      } else if (origDocTitle) {
        const next = translateKoToEn(origDocTitle);
        if (cur !== next && !cur.startsWith("FDAI Operations Console")) {
          origDocTitle = "";
        }
      }
    } else if (origDocTitle && cur !== origDocTitle) {
      document.title = origDocTitle;
    }
  }

  function walkAndApply(root, lang) {
    if (!root) return;
    if (root.nodeType === Node.TEXT_NODE) {
      applyTextNode(root, lang);
      return;
    }
    if (root instanceof Element) {
      applyElementAttrs(root, lang);
    }
    const base = root === document ? document.body : root;
    if (!base) return;
    const walker = document.createTreeWalker(
      base,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
      null
    );
    let cur = walker.currentNode;
    while (cur) {
      if (cur.nodeType === Node.TEXT_NODE) {
        applyTextNode(cur, lang);
      } else if (cur.nodeType === Node.ELEMENT_NODE) {
        applyElementAttrs(cur, lang);
      }
      cur = walker.nextNode();
    }
  }

  function flushPendingMutations() {
    flushScheduled = false;
    if (currentLang !== "en" || pendingRoots.size === 0) {
      pendingRoots.clear();
      return;
    }
    const roots = Array.from(pendingRoots);
    pendingRoots.clear();
    beginApplying();
    try {
      applyDocumentTitle("en");
      roots.forEach((r) => {
        if (r === document || document.contains(r)) {
          walkAndApply(r, "en");
        }
      });
    } finally {
      if (observer) observer.takeRecords();
      isApplying = false;
    }
  }

  function scheduleMutationFlush(node) {
    if (!node) return;
    pendingRoots.add(node);
    if (!flushScheduled) {
      flushScheduled = true;
      window.requestAnimationFrame(flushPendingMutations);
    }
  }

  function queueRecords(records) {
    if (isApplying || currentLang !== "en") return;
    for (let i = 0; i < records.length; i += 1) {
      const rec = records[i];
      if (rec.type === "characterData") {
        scheduleMutationFlush(rec.target);
      } else if (rec.type === "attributes") {
        scheduleMutationFlush(rec.target);
      } else if (rec.type === "childList" && rec.addedNodes.length > 0) {
        rec.addedNodes.forEach((n) => scheduleMutationFlush(n));
      }
    }
  }

  // Each pass drops the records of its own writes. A page script may have rendered new text just
  // before the pass in the same task, so keep those records first.
  function beginApplying() {
    if (observer) queueRecords(observer.takeRecords());
    isApplying = true;
  }

  function ensureObserver(lang) {
    if (lang !== "en") {
      if (observer) {
        observer.disconnect();
      }
      pendingRoots.clear();
      return;
    }
    if (!document.body) return;
    if (!observer) {
      observer = new MutationObserver(queueRecords);
    }
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: TRANSLATABLE_ATTRS,
    });
  }

  // Intercept HTML5 Canvas 2D text drawing so chart/timeline/forecast labels also switch ko <-> en.
  (function installCanvasI18nHooks() {
    if (typeof CanvasRenderingContext2D === "undefined") return;
    const proto = CanvasRenderingContext2D.prototype;
    if (proto.__fdaiI18nHooked) return;
    proto.__fdaiI18nHooked = true;
    const origFillText = proto.fillText;
    const origStrokeText = proto.strokeText;
    const origMeasureText = proto.measureText;
    proto.fillText = function fdaiI18nFillText(text, x, y, maxWidth) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return maxWidth === undefined
        ? origFillText.call(this, out, x, y)
        : origFillText.call(this, out, x, y, maxWidth);
    };
    proto.strokeText = function fdaiI18nStrokeText(text, x, y, maxWidth) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return maxWidth === undefined
        ? origStrokeText.call(this, out, x, y)
        : origStrokeText.call(this, out, x, y, maxWidth);
    };
    proto.measureText = function fdaiI18nMeasureText(text) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return origMeasureText.call(this, out);
    };
  })();

  let enCatalogLoadPromise = null;
  function ensureEnglishCatalogLoaded() {
    if (window.__FDAI_I18N_CATALOG__ && typeof window.__FDAI_I18N_CATALOG__ === "object") {
      return Promise.resolve(true);
    }
    if (enCatalogLoadPromise) return enCatalogLoadPromise;
    enCatalogLoadPromise = new Promise((resolve) => {
      const ver = window.__FDAI_V1_BOOTSTRAP__?.assetVersions?.i18nCatalog;
      const s = document.createElement("script");
      s.src = ver ? `/assets/fdai-console-i18n-catalog.js?v=${encodeURIComponent(ver)}` : "/assets/fdai-console-i18n-catalog.js";
      s.async = true;
      s.onload = () => {
        TRANSLATION_CACHE.clear();
        if (currentLang === "en" && document.body) {
          applyLocale("en", document);
          window.dispatchEvent(new Event("fdai:i18n-ready"));
          // Charts painted before the catalog came still show Korean labels; they repaint on resize.
          window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
        }
        resolve(true);
      };
      s.onerror = () => {
        enCatalogLoadPromise = null;
        resolve(false);
      };
      (document.head || document.documentElement).appendChild(s);
    });
    return enCatalogLoadPromise;
  }

  function applyLocale(lang, root) {
    const resolved = lang === "en" || lang === "ko" ? lang : readStoredLang();
    const prevLang = currentLang;
    currentLang = resolved;
    document.documentElement.lang = resolved;
    document.documentElement.setAttribute("data-locale", resolved);
    if (resolved === "en" && !window.__FDAI_I18N_CATALOG__) {
      ensureEnglishCatalogLoaded();
    }

    if (!document.body) return resolved;

    beginApplying();
    try {
      applyDocumentTitle(resolved);
      walkAndApply(root || document, resolved);
    } finally {
      if (observer) observer.takeRecords();
      isApplying = false;
    }
    ensureObserver(resolved);

    if (prevLang !== resolved) {
      window.dispatchEvent(
        new CustomEvent("fdai:locale-change", { detail: { lang: resolved } })
      );
      // Trigger canvas charts (dashboard telemetry, heatmaps, timelines) to repaint in the new locale.
      window.requestAnimationFrame(() => {
        try { window.dispatchEvent(new Event("resize")); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
      });
    }
    return resolved;
  }

  function setLang(lang) {
    const resolved = lang === "en" ? "en" : "ko";
    if (window.fdaiV1Prefs && typeof window.fdaiV1Prefs.set === "function") {
      window.fdaiV1Prefs.set({ lang: resolved });
    } else {
      try {
        const cur = JSON.parse(localStorage.getItem(BROWSER_PREFS_KEY) || "{}");
        cur.lang = resolved;
        localStorage.setItem(BROWSER_PREFS_KEY, JSON.stringify(cur));
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
    }
    // A language in the address would win over this choice when the page is read again.
    try {
      const here = new URL(window.location.href);
      if (here.searchParams.has("lang")) {
        here.searchParams.delete("lang");
        window.history.replaceState(window.history.state, "", here);
      }
    } catch (_e) { /* The address then keeps its language. */ }
    return applyLocale(resolved, document);
  }

  // Before the catalog has loaded a sentence can come back half translated. Keep the Korean text then,
  // on the screen too, because a script can copy it into a tooltip: the observer translates it as a
  // whole when the catalog arrives.
  function translateWhole(raw) {
    const out = translateKoToEn(raw);
    return !window.__FDAI_I18N_CATALOG__ && KO_RE.test(out) ? String(raw ?? "") : out;
  }

  // A screen that is painted in Korean is not painted again when English is chosen. Its own English
  // text is kept here, so the observer shows the same words as a screen painted in English.
  function rememberPair(koText, en) {
    if (typeof en !== "string" || en.length === 0) return;
    const norm = String(koText ?? "").replace(/\s+/g, " ").trim();
    if (!KO_RE.test(norm) || KO_RE.test(en) || PAIR_MAP.get(norm) === en) return;
    if (PAIR_MAP.size >= MAX_PAIRS) PAIR_MAP.delete(PAIR_MAP.keys().next().value);
    PAIR_MAP.set(norm, en);
    TRANSLATION_CACHE.delete(norm);
  }

  function t(koText, enOverride) {
    if (currentLang !== "en") {
      rememberPair(koText, enOverride);
      return String(koText ?? "");
    }
    if (typeof enOverride === "string" && enOverride.length > 0) return enOverride;
    return translateWhole(koText);
  }

  function registerCatalog(entries) {
    if (!entries || typeof entries !== "object") return 0;
    let added = 0;
    Object.keys(entries).forEach((k) => {
      const v = entries[k];
      if (typeof v !== "string") return;
      const norm = String(k).replace(/\s+/g, " ").trim();
      if (!norm) return;
      DOMAIN_CATALOG_MAP.set(norm, v);
      added += 1;
    });
    if (added > 0) {
      TRANSLATION_CACHE.clear();
      if (currentLang === "en" && document.body) {
        scheduleMutationFlush(document);
      }
    }
    return added;
  }

  /** `first` puts the rules ahead of the registered ones, for whole sentences that a broad rule would cut up. */
  function registerRules(rules, first) {
    if (!Array.isArray(rules) || rules.length === 0) return 0;
    const valid = rules.filter((entry) => Array.isArray(entry) && entry[0] instanceof RegExp && typeof entry[1] === "function");
    const added = valid.length;
    if (first) DOMAIN_RULES.unshift(...valid);
    else DOMAIN_RULES.push(...valid);
    if (added > 0) {
      TRANSLATION_CACHE.clear();
      if (currentLang === "en" && document.body) {
        scheduleMutationFlush(document);
      }
    }
    return added;
  }

  function drainQueuedDomainI18n() {
    if (Array.isArray(window.__FDAI_I18N_DOMAIN_CATALOGS__)) {
      const queued = window.__FDAI_I18N_DOMAIN_CATALOGS__.splice(0);
      queued.forEach((dict) => registerCatalog(dict));
    }
    if (Array.isArray(window.__FDAI_I18N_DOMAIN_RULES__)) {
      const queued = window.__FDAI_I18N_DOMAIN_RULES__.splice(0);
      queued.forEach((rules) => registerRules(rules));
    }
  }

  window.fdaiV1I18n = {
    getLang: () => currentLang,
    isEn: () => currentLang === "en",
    setLang,
    apply: applyLocale,
    t,
    translate: translateWhole,
    registerCatalog,
    registerRules,
  };

  drainQueuedDomainI18n();

  window.addEventListener("fdai:browser-prefs-change", (ev) => {
    const nextLang = ev?.detail?.lang;
    if (nextLang === "en" || nextLang === "ko") {
      applyLocale(nextLang, document);
    }
  });

  window.addEventListener("storage", (ev) => {
    if (ev.key === BROWSER_PREFS_KEY) {
      applyLocale(readStoredLang(), document);
    }
  });

  // Re-sweep dynamically revealed/swapped Sample/Tab/Drawer subtrees in English mode.
  let i18nClickSweepTimer = 0;
  document.addEventListener("click", (ev) => {
    if (currentLang !== "en") return;
    const t = ev.target && ev.target.closest
      ? ev.target.closest('[role="tab"], .subtab-btn, .tab-btn, .seg-btn, [data-rules-tab], [data-cost-tab], [data-onto-tab], [data-drawer-title]')
      : null;
    if (!t) return;
    if (i18nClickSweepTimer) window.clearTimeout(i18nClickSweepTimer);
    i18nClickSweepTimer = window.setTimeout(() => {
      i18nClickSweepTimer = 0;
      if (currentLang === "en") {
        const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        applyLocale("en", activePanel || document.body);
      }
    }, 120);
  }, true);

  function bootI18n() {
    const lang = readStoredLang();
    applyLocale(lang, document);
    // Second pass after deferred shell/domain scripts finish mounting topbar, rail, panels, and canvases.
    if (lang === "en") {
      const applyAgain = () => {
        // The language can change before this runs. That choice stays.
        if (currentLang !== "en") return;
        applyLocale("en", document);
        try { window.dispatchEvent(new Event("resize")); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
      };
      window.setTimeout(applyAgain, 80);
      window.setTimeout(applyAgain, 320);
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", bootI18n);
  } else {
    bootI18n();
  }
})();
