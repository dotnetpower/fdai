  function initCrispSvgScaleGuard() {
    const chartSvgs = new Set();
    const bindSvg = (svg) => {
      if (!(svg instanceof SVGSVGElement)) return;
      if (svg.classList.contains("kpi-spark")) {
        svg.querySelectorAll("path, polyline, line").forEach((el) => el.setAttribute("vector-effect", "non-scaling-stroke"));
        return;
      }
      const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
      if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
      if (isReflowableChartSvg(svg)) {
        if (!chartSvgs.has(svg)) {
          chartSvgs.add(svg);
          const mo = new MutationObserver(() => {
            if (svg._reflowing) return;
            window.requestAnimationFrame(() => reflowChartSvg1to1(svg));
          });
          mo.observe(svg, { childList: true });
        }
        reflowChartSvg1to1(svg);
      } else if (svg.querySelector("text")) {
        capDiagramSvgScale(svg);
      }
    };

    const scanAll = () => {
      document.querySelectorAll("svg").forEach(bindSvg);
    };
    scanAll();
    const main = document.getElementById("fdaiMain") || document.body;
    let svgScanTimer = 0;
    const scheduleSvgScan = () => {
      if (svgScanTimer) return;
      svgScanTimer = window.setTimeout(() => {
        svgScanTimer = 0;
        window.requestAnimationFrame(scanAll);
      }, 60);
    };
    const domObs = new MutationObserver((records) => {
      for (let i = 0; i < records.length; i += 1) {
        const rec = records[i];
        const tEl = rec.target instanceof Element ? rec.target : rec.target && rec.target.parentElement;
        if (tEl && tEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) continue;
        const added = rec.addedNodes;
        for (let j = 0; j < added.length; j += 1) {
          const n = added[j];
          if (n instanceof SVGSVGElement || (n instanceof Element && n.querySelector("svg"))) {
            scheduleSvgScan();
            return;
          }
        }
      }
    });
    domObs.observe(main, { childList: true, subtree: true });
    let chartResizeRaf = 0;
    window.addEventListener("resize", () => {
      if (chartResizeRaf) return;
      chartResizeRaf = window.requestAnimationFrame(() => {
        chartResizeRaf = 0;
        chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
      });
    }, { passive: true });
    const refreshCharts = () => {
      window.requestAnimationFrame(() => {
        scanAll();
        chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
      });
    };
    window.addEventListener("hashchange", refreshCharts);
    window.addEventListener("popstate", refreshCharts);
    window.addEventListener("fdai:panelchange", refreshCharts);
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && e.target.closest(".seg-btn, .hub-tab, [data-graph-view-btn], [data-mode-switch-btn], [data-rail-collapse], [data-rail-restore], [data-float-pin]")) {
        window.requestAnimationFrame(() => {
          scanAll();
          chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
        });
      }
    });
  }

  /* ==========================================================================
     Component-First Ultra-Fast Tooltip Engine (initUltraFastTooltips + fdaiTip)
     - 0ms open latency, singleton GPU translate3d layer, smart viewport clamp
     - First-class SVG chart crosshair/bar/scatter/donut/graph support
     - HTML heatmap/waterfall/bar/hex-tile/badge/icon/KPI/auto-truncation coverage
     ========================================================================== */
  function initUltraFastTooltips() {
    if (window.__fdaiUltraTipReady) return;
    window.__fdaiUltraTipReady = true;
    document.documentElement.classList.add("has-ut-engine");

    const SVG_NS = "http://www.w3.org/2000/svg";
    let tipEl = document.getElementById("fdaiUltraTip");
    if (!tipEl) {
      tipEl = document.createElement("div");
      tipEl.id = "fdaiUltraTip";
      tipEl.className = "cs-ut-tip";
      tipEl.setAttribute("role", "tooltip");
      tipEl.setAttribute("aria-hidden", "true");
      document.body.appendChild(tipEl);
    }

    const escTip = (v) => String(v == null ? "" : v)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");

    const GLOSSARY = [
      { re: /\bT0\b/, title: "T0 결정론적 규칙 계층", body: "LLM 호출 없이 검증된 규칙·정책으로 즉시 처리하는 0ms 경로입니다.", tone: "live" },
      { re: /\bT1\b/, title: "T1 경량 분류·요약 계층", body: "저지연 경량 모델로 분류·정규화를 수행하며 위험 변경 권한은 없습니다.", tone: "auto" },
      { re: /\bT2\b/, title: "T2 심층 추론 계층", body: "잔여 모호성 해소에 한해 혼합 모델·검증기·승인 관문을 거쳐 실행됩니다.", tone: "human" },
      { re: /\bA4\b/, title: "A4 금지/즉시 차단 등급", body: "정책 위반 또는 비가역 위험으로 자동 실행이 전면 차단되는 등급입니다.", tone: "sec" },
      { re: /\bA3-H\b|\bA3\b/, title: "A3 고위험 승인 필수 등급", body: "운영자의 명시적 승인 없이는 절대 실행되지 않습니다(미응답 시 자동 거부).", tone: "human" },
      { re: /\bA2\b/, title: "A2 제한적 자동 복구 등급", body: "7대 안전장치와 롤백 검증이 통과된 범위에서만 제한 자동 실행됩니다.", tone: "live" },
      { re: /\bA1\b/, title: "A1 조회·진단 전용 등급", body: "상태 변경 없이 원천 지표·로그·토폴로지만 읽기 전용으로 조사합니다.", tone: "auto" },
      { re: /\bShadow\b|모의 검증/, title: "Shadow (관찰·모의 검증 모드)", body: "실제 인프라 변경 없이 판단·계획만 시뮬레이션하고 감사 기록으로 축적합니다.", tone: "sre" },
      { re: /\bEnforce\b|실제 적용/, title: "Enforce (실제 적용 모드)", body: "승격 심사를 통과한 작업만 7대 안전장치와 독립 효과 검증을 거쳐 적용합니다.", tone: "live" },
      { re: /\bHIL\b|승인 대기|승인 요청/, title: "사람 확인·승인 관문 (HIL)", body: "고위험 조치는 승인자와 실행자 분리 원칙에 따라 명시적 승인이 필요합니다.", tone: "human" },
      { re: /\bEWMA\b/, title: "EWMA 지수 가중 이동 평균", body: "최근 관측값에 높은 가중치를 부여해 +5분 임계치 도달을 선행 예측합니다.", tone: "sre" },
      { re: /\bMTTR\b/, title: "MTTR (평균 복구 시간)", body: "장애 탐지 시점부터 독립 관측으로 서비스 정상 회복이 검증될 때까지의 시간입니다.", tone: "live" },
      { re: /\bECE\b/, title: "ECE (예측 보정 오차)", body: "예측 확률과 실제 발생 빈도의 평균 차이로 0.05 이하를 양호 기준으로 봅니다.", tone: "live" },
      { re: /\bMCSB\b/, title: "MCSB (Microsoft Cloud Security Benchmark)", body: "Azure 보안 통제 표준 프레임워크 기준입니다.", tone: "auto" },
      { re: /\bCAF\b/, title: "CAF (Cloud Adoption Framework)", body: "클라우드 거버넌스·아키텍처 운영 모범 사례 기준입니다.", tone: "auto" },
      { re: /\bWARA\b/, title: "WARA (Well-Architected Reliability)", body: "복원력·가용성·장애 격리 검증 기준입니다.", tone: "auto" },
      { re: /\bMSRC\b/, title: "MSRC 보안 권고", body: "취약점·CVE 대응 보안 패치 및 완화 기준입니다.", tone: "sec" },
      { re: /\bSLO\b/, title: "SLO (서비스 수준 목표)", body: "가용성·응답 지연·오류 예산의 정량적 운영 목표입니다.", tone: "live" },
      { re: /\bRCA\b/, title: "RCA (원인 분석)", body: "검증된 시간·관계 근거를 연결해 근본 원인과 무관 이벤트를 분리합니다.", tone: "sre" },
      { re: /\bFOCUS\b/, title: "FOCUS 원가 표준 스키마", body: "클라우드 비용 귀속·구독별 원가 정산을 위한 표준 데이터 포맷입니다.", tone: "auto" },
      { re: /SHA-256|원장|봉인/, title: "SHA-256 해시 체인 감사 봉인", body: "변조 방지를 위해 이전 기록 해시와 연결된 2단계 감사 증적입니다.", tone: "live" },
      { re: /미수집|데이터 없음|미연결/, title: "미측정 · 데이터 없음 보존 원칙", body: "수집되지 않은 값은 0이나 정상으로 대체하지 않고 미수집 상태로 명시합니다.", tone: "neutral" },
      { re: /조회 전용|읽기 전용|READ-ONLY/i, title: "조회 전용 안전 경계", body: "이 경로는 어떠한 인프라 상태 변경도 수행하지 않는 읽기 전용 관측입니다.", tone: "auto" }
    ];

    const AGENT_ROLES = {
      Odin: ["총괄 오케스트레이터", "전체 제어 루프 조율 및 우선순위 중재", "live"],
      Heimdall: ["실시간 이상 탐지", "메트릭·로그 스트림 감시 및 초기 경보 분류", "live"],
      Huginn: ["원천 관측·수집", "Azure/K8s/비용 원천 텔레메트리 수집", "auto"],
      Freyr: ["예측·용량 선행 추정", "EWMA 포화 예측 및 시계열 보정", "sre"],
      Forseti: ["정책·위험 거버넌스", "Rego/OPA 정책 검증 및 A1~A4 위험 판정", "sre"],
      Njord: ["비용 거버넌스 (FinOps)", "구독 원가·유휴 자원·예산 이상 감시", "auto"],
      Loki: ["카오스·내성 리허설", "격리 실험 환경 장애 주입 및 복원력 검증", "sec"],
      Var: ["승인 관문 관리 (HIL)", "고위험 조치 사람 승인 요청 및 만료·거부 통제", "human"],
      Thor: ["격리 실행기", "승인·7대 안전장치 통과 작업의 멱등 실행 및 롤백", "human"],
      Vidar: ["독립 효과 검증", "실행 후 독립 관측 지표로 실제 회복 여부 확인", "live"],
      Bragi: ["운영 설명·대화", "근거 기반 한국어·영어 자연어 브리핑 생성", "auto"],
      Saga: ["운영 이력·증적", "2단계 SHA-256 해시 체인 감사 기록 및 리플레이", "live"],
      Mimir: ["온톨로지·원인 추론", "관계 그래프 탐색 및 근본 원인(RCA) 상관 분석", "auto"],
      Tyr: ["보안·취약점 통제", "보안 기준선·키 볼트·네트워크 노출 차단", "sec"],
      Freya: ["승격·품질 보증", "Shadow→Enforce 승격 심사 및 회귀 강등 감시", "live"]
    };

    let visible = false;
    let lastPayloadKey = "";
    let tipWidth = 220;
    let tipHeight = 48;

    function parseUtRows(raw) {
      if (!raw) return [];
      return String(raw).split(";").map((pair) => {
        const idx = pair.indexOf("|");
        if (idx < 0) return null;
        const k = pair.slice(0, idx).trim();
        const v = pair.slice(idx + 1).trim();
        return k && v ? { k, v } : null;
      }).filter(Boolean);
    }

    function enrichChartTooltipPayload(el, base) {
      const p = Object.assign({}, base);
      let rows = Array.isArray(p.rows) ? [...p.rows] : [];
      if (!rows.length && el instanceof Element) {
        const attrRows = el.getAttribute("data-ut-rows")
          || el.getAttribute("data-drawer-facts")
          || el.closest(".forecast-marker[data-drawer-facts]")?.getAttribute("data-drawer-facts");
        if (attrRows) rows = parseUtRows(attrRows);
      }

      // Auto-enrich legacy scatter plot points ONLY when structured data-ut-title / data-ut-rows are absent
      const rawTip = (el instanceof Element ? (el.getAttribute("data-tip-text") || "") : "") || p.body || "";
      const hasStructuredUt = el instanceof Element && Boolean(el.getAttribute("data-ut-title")) && (rows.length > 0 || Boolean(el.getAttribute("data-ut-body")));
      if (el instanceof Element && el.classList.contains("scatter-pt") && rawTip && !hasStructuredUt) {
        const parts = rawTip.split("·").map((s) => s.trim()).filter(Boolean);
        const ts = parts[0] || "";
        const cat = parts[1] || "관측 이벤트";
        const detailRaw = parts.slice(2).join(" · ");
        const riskM = detailRaw.match(/\(위험도\s*(\d+)\)/);
        const riskScore = riskM ? riskM[1] : "";
        const detail = detailRaw.replace(/\s*\(위험도\s*\d+\)\s*/, "").trim();
        const resM = detail.match(/([a-z0-9]+-[a-z0-9-]+|HIL-\d+|CVE-\d+-\d+)/i);
        const targetRes = resM ? resM[1] : "구독 전체";
        const isHuman = /사람|HIL|승인/.test(cat);
        const isSec = /보안|취약|CVE|만료/.test(cat);
        const isSre = /SRE|이상|포화|지연/.test(cat);
        const tone = isHuman ? "human" : isSec ? "sec" : isSre ? "sre" : "live";
        const agent = isHuman ? "Var (승인 관문)" : isSec ? "Tyr · Forseti" : isSre ? "Heimdall · Freyr" : "Heimdall (자동 감시)";
        const auth = isHuman ? "승인 후 조치 (HIL)" : isSec ? "감시 · 승인 검토" : isSre ? "감시 전용 · 사전 예측" : "자동 조치 · 알림 억제";
        p.title = `${cat} · ${targetRes}`;
        p.val = riskScore ? `위험도 ${riskScore}` : (p.val || "");
        p.body = detail || rawTip;
        p.tone = tone;
        rows = [
          { k: "관측 시각", v: ts || "실시간" },
          { k: "대상 리소스", v: targetRes },
          { k: "담당 에이전트", v: agent },
          { k: "조치 권한", v: auth, tone }
        ];
        p.meta = "클릭 시 우측 상세 드로어에서 감사 근거와 이동 링크를 확인합니다";
      } else if (el instanceof Element && el.tagName.toLowerCase() === "rect" && el.closest("svg") && !rows.length) {
        const utTitle = el.getAttribute("data-ut-title") || p.title || "";
        const utVal = el.getAttribute("data-ut-val") || p.val || "";
        const utMeta = el.getAttribute("data-ut-meta") || p.meta || "";
        const segParts = utTitle.split("·").map((s) => s.trim());
        const bucket = segParts[0] || "구간";
        const series = segParts[1] || seriesNameFromTone(p.tone);
        const totalM = utMeta.match(/구간 총\s*([\d,]+건)\s*중\s*([\d.]+%)/);
        const suppressM = utMeta.match(/사람 핵심 알림\s*(\d+건)\s*·\s*억제\s*(\d+건)/);
        if (totalM) {
          rows = [
            { k: "시간 구간", v: bucket },
            { k: "이벤트 분류", v: series, tone: p.tone || "auto" },
            { k: "건수 / 점유율", v: `${utVal} (${totalM[2]})` },
            { k: "구간 전체 합계", v: totalM[1] }
          ];
          p.meta = "클릭 시 해당 구간의 상세 분석 드로어를 엽니다";
        } else if (suppressM) {
          rows = [
            { k: "기간 구간", v: bucket },
            { k: "규칙 탐지 문제", v: utVal, tone: "live" },
            { k: "사람 핵심 알림", v: suppressM[1], tone: "human" },
            { k: "노이즈 억제", v: suppressM[2] }
          ];
          p.meta = "클릭 시 해당 기간의 규칙별 상세 드로어를 엽니다";
        }
      } else if (el instanceof Element && el.closest(".domain-bar-row") && !rows.length) {
        const dRow = el.closest(".domain-bar-row");
        const spans = dRow.querySelectorAll(":scope > span");
        const name = spans[0]?.textContent?.trim() || p.title || "운영 영역";
        const total = spans[spans.length - 1]?.textContent?.trim() || "";
        const segs = Array.from(dRow.querySelectorAll(".bar-track > span"));
        p.title = `${name} 이벤트 분해`;
        p.val = total ? (total.endsWith("건") ? `총 ${total}` : `총 ${total}건`) : "";
        rows = segs.map((s) => {
          const t = toneFromColorStr(s.style.background || "");
          return { k: seriesNameFromTone(t), v: s.style.width || "-", tone: t };
        });
        p.meta = "클릭 시 해당 영역 상세 드로어를 엽니다";
      }

      if (rows.length) p.rows = rows;
      return p;
    }

    function normalizePayload(raw) {
      if (!raw) return null;
      if (typeof raw === "string") {
        const s = raw.trim();
        if (!s) return null;
        return { title: s };
      }
      if (!raw.title && !raw.body && !raw.meta && !(raw.rows && raw.rows.length)) return null;
      return raw;
    }

    function renderTipContent(p) {
      const lang = window.fdaiV1I18n?.getLang?.() || document.documentElement.lang || "ko";
      const tTip = (v) =>
        v && window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
          ? window.fdaiV1I18n.t(String(v))
          : String(v ?? "");
      const key = `${lang}|${JSON.stringify(p)}`;
      if (key === lastPayloadKey) return;
      lastPayloadKey = key;
      const parts = [];
      if (p.title || p.val || p.value || p.kbd) {
        const dot = p.tone ? `<span class="cs-ut-dot" data-tone="${escTip(p.tone)}"></span>` : "";
        const val = p.val || p.value ? `<span class="cs-ut-val">${escTip(tTip(p.val || p.value))}</span>` : "";
        const kbd = p.kbd ? `<kbd class="cs-ut-kbd">${escTip(p.kbd)}</kbd>` : "";
        parts.push(
          `<div class="cs-ut-head"><span class="cs-ut-title-wrap">${dot}<span class="cs-ut-title">${escTip(tTip(p.title || ""))}</span></span>${val}${kbd}</div>`
        );
      }
      if (p.body) parts.push(`<div class="cs-ut-body">${escTip(tTip(p.body))}</div>`);
      if (p.rows && p.rows.length) {
        parts.push(
          `<div class="cs-ut-rows">${p.rows.map((r) => {
            const rd = r.tone ? `<span class="cs-ut-dot" data-tone="${escTip(r.tone)}"></span>` : "";
            return `<div class="cs-ut-row"><span class="cs-ut-row-k">${rd}${escTip(tTip(r.k))}</span><span class="cs-ut-row-v">${escTip(tTip(r.v))}</span></div>`;
          }).join("")}</div>`
        );
      }
      if (p.meta) parts.push(`<div class="cs-ut-meta">${escTip(tTip(p.meta))}</div>`);
      tipEl.innerHTML = parts.join("");
      const rect = tipEl.getBoundingClientRect();
      tipWidth = rect.width || 220;
      tipHeight = rect.height || 44;
    }

    function positionTip(x, y, preferAbove = true) {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const pad = 10;
      const offset = 14;
      let tx = x + offset;
      let ty = preferAbove ? y - tipHeight - offset : y + offset;
      if (tx + tipWidth + pad > vw) tx = x - tipWidth - offset;
      if (tx < pad) tx = Math.max(pad, Math.min(vw - tipWidth - pad, x - tipWidth / 2));
      if (ty < pad) ty = y + offset + 4;
      if (ty + tipHeight + pad > vh) ty = Math.max(pad, y - tipHeight - offset);
      tipEl.style.transform = `translate3d(${Math.round(tx)}px, ${Math.round(ty)}px, 0)`;
    }

    function showTip(payload, anchor) {
      const p = normalizePayload(payload);
      if (!p) return hideTip();
      renderTipContent(p);
      if (!visible) {
        visible = true;
        tipEl.classList.add("is-visible");
        tipEl.setAttribute("aria-hidden", "false");
        const r = tipEl.getBoundingClientRect();
        tipWidth = r.width || tipWidth;
        tipHeight = r.height || tipHeight;
      }
      if (anchor && typeof anchor.x === "number" && typeof anchor.y === "number") {
        positionTip(anchor.x, anchor.y, true);
      } else if (anchor instanceof Element) {
        const r = anchor.getBoundingClientRect();
        positionTip(r.left + r.width / 2, r.top, true);
      } else if (anchor && typeof anchor.left === "number") {
        positionTip(anchor.left + (anchor.width || 0) / 2, anchor.top, true);
      }
    }

    function moveTip(x, y) {
      if (!visible) return;
      positionTip(x, y, true);
    }

    function hideTip() {
      if (!visible) return;
      visible = false;
      tipEl.classList.remove("is-visible");
      tipEl.setAttribute("aria-hidden", "true");
    }

    function toneFromColorStr(c) {
      const s = (c || "").toLowerCase();
      if (s.includes("sec") || s.includes("a63446") || s.includes("ef4444")) return "sec";
      if (s.includes("sre") || s.includes("c86d18") || s.includes("f59e0b") || s.includes("d97706")) return "sre";
      if (s.includes("human") || s.includes("4a2574") || s.includes("7c3aed")) return "human";
      if (s.includes("live") || s.includes("0f766e") || s.includes("14b8a6")) return "live";
      if (s.includes("auto") || s.includes("5a9a92")) return "auto";
      return "neutral";
    }

    function seriesNameFromTone(t) {
      if (t === "live") return "정상·자동 처리";
      if (t === "auto") return "자동 억제·경량(T1)";
      if (t === "sre") return "SRE 주의·예측";
      if (t === "sec") return "보안·차단";
      if (t === "human") return "사람 확인·심층(T2)";
      return "측정 항목";
    }

    function parsePointsAttr(str) {
      if (!str) return [];
      return str.trim().split(/\s+/).map((pair) => {
        const [x, y] = pair.split(",").map(Number);
        return (Number.isFinite(x) && Number.isFinite(y)) ? { x, y } : null;
      }).filter(Boolean);
    }

    function parseLinePathPoints(d) {
      if (!d) return [];
      const pts = [];
      const re = /([ML])\s*(-?[\d.]+)[,\s]+(-?[\d.]+)/gi;
      let m;
      while ((m = re.exec(d)) !== null) {
        const x = parseFloat(m[2]), y = parseFloat(m[3]);
        if (Number.isFinite(x) && Number.isFinite(y)) pts.push({ x, y });
      }
      return pts;
    }

    function findNearestAxisLabel(svg, targetX) {
      const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
      const vbH = vb[3] || 200;
      let best = null;
      let bestDist = Infinity;
      svg.querySelectorAll("text").forEach((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        const x = parseFloat(t.getAttribute("x") || "0");
        if (y < vbH * 0.72) return;
        const txt = (t.textContent || "").trim();
        if (!txt || txt.length > 20) return;
        const dist = Math.abs(x - targetX);
        if (dist < bestDist) { bestDist = dist; best = txt; }
      });
      return bestDist < 120 ? best : null;
    }

    function inferYValue(svg, yVal) {
      const ticks = [];
      svg.querySelectorAll("text").forEach((t) => {
        const anchor = t.getAttribute("text-anchor") || "";
        const x = parseFloat(t.getAttribute("x") || "999");
        if (anchor === "end" || x < 64) {
          const raw = (t.textContent || "").trim();
          const num = parseFloat(raw.replace(/[^0-9.\-]/g, ""));
          const ty = parseFloat(t.getAttribute("y") || "0");
          if (Number.isFinite(num) && Number.isFinite(ty)) {
            ticks.push({ y: ty, val: num, unit: raw.replace(/[-0-9.,\s]/g, "") });
          }
        }
      });
      if (ticks.length < 2) return null;
      ticks.sort((a, b) => a.y - b.y);
      const top = ticks[0], bot = ticks[ticks.length - 1];
      if (Math.abs(bot.y - top.y) < 10) return null;
      const ratio = (bot.y - yVal) / (bot.y - top.y);
      const est = bot.val + ratio * (top.val - bot.val);
      if (!Number.isFinite(est)) return null;
      const decimals = Math.abs(top.val - bot.val) <= 2 ? 2 : Math.abs(top.val - bot.val) <= 20 ? 1 : 0;
      const formatted = est.toFixed(decimals);
      return top.unit === "$" ? `$${formatted}` : `${formatted}${top.unit || ""}`;
    }

    function bindLineSparkCrosshair(svg) {
      if (svg.dataset.utCrosshairBound === "1") return;
      svg.dataset.utCrosshairBound = "1";
      svg.classList.add("cs-ut-interactive-svg");

      const ensureOverlay = () => {
        let line = svg.querySelector("line[data-ut-overlay='1']");
        let halo = svg.querySelector("circle[data-ut-overlay='1']");
        if (!line) {
          line = document.createElementNS(SVG_NS, "line");
          line.setAttribute("data-ut-overlay", "1");
          line.setAttribute("class", "cs-ut-crosshair");
          line.style.display = "none";
          svg.appendChild(line);
        }
        if (!halo) {
          halo = document.createElementNS(SVG_NS, "circle");
          halo.setAttribute("data-ut-overlay", "1");
          halo.setAttribute("class", "cs-ut-halo");
          halo.setAttribute("r", svg.classList.contains("kpi-spark") ? "3.2" : "5.2");
          halo.style.display = "none";
          svg.appendChild(halo);
        }
        return { line, halo };
      };

      const collectPoints = () => {
        const circles = Array.from(svg.querySelectorAll("circle:not([data-ut-overlay])")).filter((c) => {
          const r = parseFloat(c.getAttribute("r") || "0");
          return r >= 2.5 && r <= 9;
        });
        if (circles.length >= 2) {
          return circles.map((c, idx) => ({
            el: c,
            x: parseFloat(c.getAttribute("cx") || "0"),
            y: parseFloat(c.getAttribute("cy") || "0"),
            idx,
            tone: toneFromColorStr(c.getAttribute("fill") || c.getAttribute("stroke") || "live"),
            tip: c.getAttribute("data-ut-tip") || c.getAttribute("data-cal-tip") || c.getAttribute("data-tip-text") || "",
            title: c.getAttribute("data-ut-title") || "",
            val: c.getAttribute("data-ut-val") || "",
            meta: c.getAttribute("data-ut-meta") || ""
          }));
        }
        const poly = svg.querySelector("polyline:not([data-ut-overlay])");
        if (poly) {
          const tone = toneFromColorStr(poly.getAttribute("stroke") || "live");
          return parsePointsAttr(poly.getAttribute("points")).map((pt, idx) => ({ ...pt, idx, tone }));
        }
        const paths = Array.from(svg.querySelectorAll("path:not([data-ut-overlay])")).filter((p) => {
          const f = (p.getAttribute("fill") || "").toLowerCase();
          return f === "none" || !f;
        });
        if (paths.length) {
          const tone = toneFromColorStr(paths[0].getAttribute("stroke") || "live");
          return parseLinePathPoints(paths[0].getAttribute("d")).map((pt, idx) => ({ ...pt, idx, tone }));
        }
        return [];
      };

      svg.addEventListener("pointermove", (e) => {
        const pts = collectPoints();
        if (!pts.length) return;
        const rect = svg.getBoundingClientRect();
        if (rect.width < 10) return;
        const vb = (svg.getAttribute("viewBox") || `0 0 ${rect.width} ${rect.height}`).trim().split(/[\s,]+/).map(Number);
        const vbW = vb[2] || rect.width;
        const vbH = vb[3] || rect.height;
        const svgX = ((e.clientX - rect.left) / rect.width) * vbW;

        let nearest = pts[0];
        let minDx = Math.abs(pts[0].x - svgX);
        for (let i = 1; i < pts.length; i++) {
          const dx = Math.abs(pts[i].x - svgX);
          if (dx < minDx) { minDx = dx; nearest = pts[i]; }
        }

        const { line, halo } = ensureOverlay();
        line.setAttribute("x1", nearest.x.toFixed(1));
        line.setAttribute("x2", nearest.x.toFixed(1));
        line.setAttribute("y1", "4");
        line.setAttribute("y2", String(Math.max(8, vbH - 18)));
        line.style.display = "";
        halo.setAttribute("cx", nearest.x.toFixed(1));
        halo.setAttribute("cy", nearest.y.toFixed(1));
        halo.style.display = "";

        const card = svg.closest(".kpi-card, .cs-kpi, .surface-card, .specimen-box, .card");
        const chartTitle = svg.getAttribute("data-ut-chart-title")
          || card?.querySelector(".kpi-label, .card-title, .specimen-title span:first-child, h3")?.textContent?.trim()
          || svg.getAttribute("aria-label")
          || "시계열 추이";

        if (nearest.el && (nearest.tip || nearest.title || nearest.val)) {
          const enriched = enrichChartTooltipPayload(nearest.el, {
            title: nearest.title || chartTitle,
            body: nearest.tip || "",
            val: nearest.val,
            meta: nearest.meta,
            tone: nearest.tone
          });
          showTip(enriched, { x: e.clientX, y: e.clientY });
          return;
        }
        if (nearest.tip) {
          showTip({ title: nearest.title || chartTitle, body: nearest.tip, val: nearest.val, meta: nearest.meta, tone: nearest.tone }, { x: e.clientX, y: e.clientY });
          return;
        }
        if (nearest.title || nearest.val) {
          showTip({ title: nearest.title || chartTitle, val: nearest.val, meta: nearest.meta, tone: nearest.tone }, { x: e.clientX, y: e.clientY });
          return;
        }

        const axisLabel = findNearestAxisLabel(svg, nearest.x);
        const yEst = inferYValue(svg, nearest.y);
        if (svg.classList.contains("kpi-spark") || vbH <= 70) {
          const kpiVal = card?.querySelector(".kpi-val, .kpi-value, .cs-kpi-val")?.textContent?.trim() || "";
          const kpiFootSpans = card ? Array.from(card.querySelectorAll(".kpi-foot > span")).map((s) => s.textContent.trim()).filter(Boolean) : [];
          const kpiSub = kpiFootSpans.length ? kpiFootSpans.join(" · ") : (card?.querySelector(".kpi-sub, .kpi-delta, .kpi-meta")?.textContent?.trim() || "");
          const relPct = Math.round(((vbH - nearest.y) / Math.max(1, vbH)) * 100);
          const stepLabel = `구간 ${nearest.idx + 1} / ${pts.length}`;
          const prevY = nearest.idx > 0 ? pts[nearest.idx - 1].y : nearest.y;
          const deltaDir = nearest.y < prevY - 1 ? "상승 추세" : nearest.y > prevY + 1 ? "완화 추세" : "안정 유지";
          showTip({
            title: chartTitle,
            val: kpiVal || `지수 ${relPct}%`,
            tone: nearest.tone,
            rows: [
              { k: "관측 구간", v: stepLabel },
              { k: "상대 강도", v: `${relPct}%`, tone: nearest.tone },
              { k: "직전 대비", v: deltaDir },
              { k: "요약 지표", v: kpiSub || "실시간 집계" }
            ],
            meta: "클릭 시 KPI 상세 드로어에서 근거와 연관 화면으로 이동합니다"
          }, { x: e.clientX, y: e.clientY });
        } else {
          showTip({
            title: axisLabel ? `${chartTitle} · ${axisLabel}` : `${chartTitle} · #${nearest.idx + 1}`,
            val: yEst || "",
            tone: nearest.tone,
            rows: [
              { k: "관측 시점", v: axisLabel || `지점 ${nearest.idx + 1} / ${pts.length}` },
              { k: "측정값", v: yEst || "-", tone: nearest.tone }
            ],
            meta: nearest.meta || "클릭 시 해당 차트의 상세 분석 드로어를 엽니다"
          }, { x: e.clientX, y: e.clientY });
        }
      });

      svg.addEventListener("pointerleave", () => {
        svg.querySelectorAll("[data-ut-overlay='1']").forEach((el) => { el.style.display = "none"; });
        hideTip();
      });
    }

    function enhanceSvgChartsAndGraphs(root) {
      root.querySelectorAll("svg").forEach((svg) => {
        if (svg.closest(".topbar, .icon-rail, .rail-btn, .icon-btn, button.cs-btn, .fdai-heartbeat-indicator, .fdai-live-pulse-pill")) return;
        const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
        const vbW = vb[2] || 0;
        const vbH = vb[3] || 0;
        if (vbW < 80 && vbH < 30) return;

        // 1. Donut / ring SVG (100x100)
        if (vbW === 100 && vbH === 100) {
          const wrap = svg.closest(".ov-ring-wrap");
          if (wrap && !wrap.hasAttribute("data-ut-title")) {
            const lbl = wrap.getAttribute("aria-label") || "자동 해결률 링 차트";
            const val = wrap.querySelector(".ov-ring-val")?.textContent?.trim() || "72%";
            wrap.setAttribute("data-ut-title", "자동 해결률 · 기준선 대비");
            wrap.setAttribute("data-ut-val", val);
            wrap.setAttribute("data-ut-body", lbl);
            wrap.setAttribute("data-ut-meta", "검정 눈금선: 기준선 48% · Shadow 62.0% · 정책 위반 0건");
            wrap.setAttribute("data-ut-tone", "live");
          }
          return;
        }

        // 2. Interactive Graph / Topology / Constellation / Org-Tree / Lineage / Schema / Blast-Radius / DAG / RCA
        const isGraph = svg.classList.contains("graph-canvas-svg")
          || svg.classList.contains("ag-svg-stage")
          || svg.classList.contains("ag-org-svg")
          || svg.classList.contains("ev-rca-svg");
        if (isGraph) {
          svg.querySelectorAll("g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node").forEach((node) => {
            if (node.hasAttribute("data-ut-title")) return;
            const agName = node.getAttribute("data-ag-node") || node.getAttribute("data-org-node");
            if (agName) {
              const info = AGENT_ROLES[agName] || ["전담 에이전트", "이벤트 버스 기반 자율 운영 에이전트", "live"];
              node.setAttribute("data-ut-title", `${agName} · ${info[0]}`);
              node.setAttribute("data-ut-body", info[1]);
              node.setAttribute("data-ut-meta", "클릭하여 우측 에이전트 상세·계약 열기");
              node.setAttribute("data-ut-tone", info[2]);
              return;
            }
            const gName = node.getAttribute("data-gnode-name");
            if (gName) {
              const gType = node.getAttribute("data-gnode-type") || "";
              const gStatus = node.getAttribute("data-gnode-status") || "";
              const gLineage = node.getAttribute("data-gnode-lineage") || "";
              const gNote = node.getAttribute("data-gnode-note") || "";
              const tone = /위험|장애|차단|초과|경고/.test(gStatus) ? "sec" : /주의|예측|승인|A3|Shadow/.test(gStatus) ? "sre" : "live";
              node.setAttribute("data-ut-title", gName);
              if (gStatus) node.setAttribute("data-ut-val", gStatus);
              node.setAttribute("data-ut-body", [gType, gNote].filter(Boolean).join(" — "));
              node.setAttribute("data-ut-meta", gLineage ? `${gLineage} · 클릭하여 상세 보기` : "클릭하여 우측 상세 인스펙터 열기");
              node.setAttribute("data-ut-tone", tone);
              return;
            }
            const texts = Array.from(node.querySelectorAll("text")).map((t) => (t.textContent || "").trim()).filter(Boolean);
            if (texts.length) {
              node.setAttribute("data-ut-title", texts[0]);
              if (texts.length > 1) node.setAttribute("data-ut-body", texts.slice(1).join(" · "));
              node.setAttribute("data-ut-meta", "클릭하여 상세 근거 확인");
              node.setAttribute("data-ut-tone", "live");
            }
          });
          svg.querySelectorAll("g.svg-edge-group, line[data-edge], path[data-org-edge]").forEach((edge) => {
            if (edge.hasAttribute("data-ut-title")) return;
            const kind = edge.getAttribute("data-edge-kind");
            const src = edge.getAttribute("data-edge-src");
            const dst = edge.getAttribute("data-edge-dst");
            const pair = edge.getAttribute("data-edge") || edge.getAttribute("data-org-edge");
            if (src && dst) {
              edge.style.cursor = "pointer";
              edge.setAttribute("data-ut-title", `관계 경로: ${src} → ${dst}`);
              edge.setAttribute("data-ut-body", `유형: ${kind || "dependency"} (검증된 방향성 엣지)`);
              edge.setAttribute("data-ut-tone", kind === "alert" ? "sre" : kind === "access" ? "auto" : "live");
            } else if (pair) {
              const [a, b] = pair.split(",");
              edge.style.cursor = "pointer";
              edge.setAttribute("data-ut-title", `협력 버스: ${a} ↔ ${b}`);
              edge.setAttribute("data-ut-body", "스키마 검증 이벤트 버스 pub/sub 경계 (직접 호출 없음)");
              edge.setAttribute("data-ut-tone", "auto");
            }
          });
          return;
        }

        // 3. Scatter Plot SVGs
        const aria = svg.getAttribute("aria-label") || "";
        if (svg.id === "ovScatterSvg" || aria.includes("산점도")) {
          svg.querySelectorAll("circle").forEach((c, idx) => {
            if (c.hasAttribute("data-ut-title") || c.hasAttribute("data-ut-tip") || c.closest("[data-ut-title], [data-ut-tip]")) return;
            const raw = c.getAttribute("data-tip-text");
            const tone = toneFromColorStr(c.getAttribute("fill") || c.getAttribute("stroke") || "");
            c.classList.add("cs-ut-chart-pt");
            if (raw) {
              const segs = raw.split(" · ");
              c.setAttribute("data-ut-title", segs.slice(0, 2).join(" · "));
              c.setAttribute("data-ut-body", segs.slice(2).join(" · ") || raw);
              c.setAttribute("data-ut-tone", tone);
              c.setAttribute("data-ut-meta", "산점도 이벤트 지점");
            } else {
              const r = parseFloat(c.getAttribute("r") || "3");
              if (r >= 8) {
                c.setAttribute("data-ut-title", "SRE 포화 예측 구간 (+5분)");
                c.setAttribute("data-ut-body", "EWMA 신뢰 반경 내 임계치 도달 가능성 표시");
                c.setAttribute("data-ut-tone", "sre");
              } else {
                c.setAttribute("data-ut-title", `${seriesNameFromTone(tone)} #${idx + 1}`);
                c.setAttribute("data-ut-body", "실시간 위험도 분포 관측 지점");
                c.setAttribute("data-ut-tone", tone);
              }
            }
          });
          svg.querySelectorAll("g.forecast-marker, polygon").forEach((el) => {
            if (el.hasAttribute("data-ut-title") || el.closest("[data-ut-title], [data-ut-tip]")) return;
            const lbl = el.getAttribute("aria-label") || "SRE 포화 예측 마커 (+5분)";
            el.setAttribute("data-ut-title", "SRE 선행 예측 마커");
            el.setAttribute("data-ut-body", lbl);
            el.setAttribute("data-ut-tone", "sre");
            el.setAttribute("data-ut-meta", "클릭하여 예측 상세 및 대응 조치 열기");
          });
          return;
        }

        // 4. Stacked Bar / Column Bar SVGs
        const dataRects = Array.from(svg.querySelectorAll("rect:not([data-ut-overlay])")).filter((r) => {
          const w = parseFloat(r.getAttribute("width") || "0");
          const h = parseFloat(r.getAttribute("height") || "0");
          return w >= 8 && w <= 120 && h >= 4 && !r.getAttribute("stroke-dasharray");
        });
        if (dataRects.length >= 4 && (aria.includes("막대") || aria.includes("스택") || aria.includes("알림 노이즈") || svg.id === "ovLlmTrendSvg")) {
          const chartTitle = aria || "막대 차트";
          dataRects.forEach((r) => {
            // A bar inside a measured group already has its real numbers on that group.
            if (r.hasAttribute("data-ut-title") || r.closest("g[data-ut-title]")) return;
            r.classList.add("cs-ut-chart-bar");
            const rx = parseFloat(r.getAttribute("x") || "0") + parseFloat(r.getAttribute("width") || "0") / 2;
            const ry = parseFloat(r.getAttribute("y") || "0");
            const rh = parseFloat(r.getAttribute("height") || "0");
            const bucket = findNearestAxisLabel(svg, rx) || "구간";
            const tone = toneFromColorStr(r.getAttribute("fill") || "");
            let series = seriesNameFromTone(tone);
            let valueStr = "";
            if (svg.id === "ovLlmTrendSvg") {
              series = tone === "human" ? "T2 심층 추론 토큰" : "T1 경량 모델 토큰";
              valueStr = `${Math.max(1, Math.round(rh * 1.4))}k 토큰`;
            } else if (aria.includes("알림 노이즈")) {
              series = tone === "human" ? "사람 알림 전달" : "자동 노이즈 억제";
              valueStr = `${Math.max(1, Math.round(rh * 2))}건`;
            } else {
              const est = inferYValue(svg, ry);
              valueStr = est || `${Math.max(1, Math.round(rh * 0.85))}건`;
            }
            r.setAttribute("data-ut-title", `${bucket} · ${series}`);
            r.setAttribute("data-ut-val", valueStr);
            r.setAttribute("data-ut-meta", chartTitle);
            r.setAttribute("data-ut-tone", tone);
          });
          svg.querySelectorAll("circle:not([data-ut-overlay])").forEach((c) => {
            if (c.hasAttribute("data-ut-title")) return;
            c.classList.add("cs-ut-chart-pt");
            const cx = parseFloat(c.getAttribute("cx") || "0");
            const bucket = findNearestAxisLabel(svg, cx) || "현재";
            c.setAttribute("data-ut-title", `${bucket} · 사람 알림 추이선`);
            c.setAttribute("data-ut-tone", "human");
            c.setAttribute("data-ut-meta", chartTitle);
          });
          return;
        }

        // 5. Line / Area / Calibration / Sparkline SVGs → Crosshair Engine
        const hasLineOrCurve = Boolean(svg.querySelector("polyline, path, circle[data-cal-tip]"));
        if (hasLineOrCurve) {
          bindLineSparkCrosshair(svg);
        }
      });
    }

    /* Tooltip necessity policy (single decision point for the whole console).
       A tooltip must ADD information. It is shown only for:
         1. text that is actually clipped (ellipsis / line clamp)  -> [data-ut-trunc] or auto overflow detection,
         2. icon-only controls (no visible text, aria-label)       -> icon-only branch,
         3. supplementary content the screen does not already show -> structured data-ut-title/body/val/meta,
            or a plain tip whose text differs from the visible text (abbreviated code, hash, id).
       A plain tip / native title that only repeats the visible text is suppressed unless that text is clipped. */
    function utNormText(s) {
      return String(s == null ? "" : s).replace(/\s+/g, " ").trim().toLowerCase();
    }

    function utIsClipped(node) {
      if (!(node instanceof Element)) return false;
      const clipX = node.scrollWidth > node.clientWidth + 1 && node.clientWidth > 8;
      const clipY = node.scrollHeight > node.clientHeight + 1 && node.clientHeight > 8;
      if (!clipX && !clipY) return false;
      const cs = window.getComputedStyle(node);
      if (clipX && (cs.overflowX === "hidden" || cs.overflowX === "clip" || cs.textOverflow === "ellipsis")) return true;
      const clamp = cs.webkitLineClamp || cs.getPropertyValue("-webkit-line-clamp");
      return clipY && Boolean(clamp) && clamp !== "none" && (cs.overflowY === "hidden" || cs.overflowY === "clip");
    }

    // Returns the element whose text is clipped: the host itself or one of its first descendants.
    function utFindClipped(host) {
      if (!(host instanceof Element)) return null;
      if (utIsClipped(host)) return host;
      const kids = host.querySelectorAll("*");
      const max = Math.min(kids.length, 24);
      for (let i = 0; i < max; i++) {
        if (utIsClipped(kids[i])) return kids[i];
      }
      return null;
    }

    // True when `tip` only repeats what the element already shows in full.
    function utTipIsRedundant(el, tip) {
      if (!(el instanceof Element) || el.closest("svg")) return false;
      const shown = utNormText(el.textContent);
      if (!shown) return false; // icon-only / graphic element: the tip is the only label
      const t = utNormText(tip);
      if (!t) return true;
      if (!shown.includes(t)) return false; // supplementary information (full id, hash, description)
      return !utFindClipped(el);
    }

    // Full text of a [data-ut-trunc] element (explicit value wins over rendered text).
    function utTruncText(el) {
      return (el.getAttribute("data-ut-trunc") || "").trim() || (el.textContent || "").replace(/\s+/g, " ").trim();
    }

    function upgradeNativeTitles(root) {
      root.querySelectorAll("[title]").forEach((el) => {
        const t = (el.getAttribute("title") || "").trim();
        if (t && !el.hasAttribute("data-ut-tip") && !el.hasAttribute("data-ut-title")) {
          const shown = utNormText(el.textContent);
          if (shown && shown.includes(utNormText(t)) && !el.closest("svg")) {
            // The title repeats visible text: keep it only as a truncation-conditional marker.
            if (!el.hasAttribute("data-ut-trunc")) el.setAttribute("data-ut-trunc", "");
          } else {
            el.setAttribute("data-ut-tip", t);
          }
        }
        el.removeAttribute("title");
      });
    }

    function enhanceHtmlVisuals(root) {
      // Heatmaps
      root.querySelectorAll(".hm-cell-btn, .sl-hm-btn, .hm-cell, .heatmap-cell, .ag-hm-cell").forEach((el) => {
        if (el.hasAttribute("data-ut-title")) return;
        const lbl = el.getAttribute("data-hm-label") || el.getAttribute("aria-label") || "";
        const peak = el.getAttribute("data-hm-peak") || "";
        if (!lbl) return;
        const cls = el.className || "";
        const tone = cls.includes("hm-4") ? "sec" : cls.includes("hm-3") || cls.includes("hm-fc") ? "sre" : cls.includes("unmeasured") ? "neutral" : "live";
        const parts = lbl.split(/\s*[—·]\s*/);
        el.setAttribute("data-ut-title", parts[0] || "활동 히트맵 셀");
        el.setAttribute("data-ut-body", parts.slice(1).join(" · ") || lbl);
        if (peak) el.setAttribute("data-ut-meta", `주요 대상: ${peak}`);
        el.setAttribute("data-ut-tone", tone);
      });

      // Waterfall rows
      root.querySelectorAll(".wf-row, .ev-wf-row").forEach((row) => {
        if (row.hasAttribute("data-ut-title")) return;
        const lbl = row.querySelector(".ev-wf-label, strong")?.textContent?.trim() || "";
        const time = row.querySelector(".ev-wf-time")?.textContent?.trim() || "";
        const bar = row.querySelector(".wf-bar");
        if (!lbl) return;
        row.setAttribute("data-ut-title", lbl);
        if (time) row.setAttribute("data-ut-val", time);
        row.setAttribute("data-ut-meta", "분산 실행 워터폴 스팬 · 클릭하여 상세 근거 확인");
        row.setAttribute("data-ut-tone", toneFromColorStr(bar?.style.background || ""));
      });

      // Horizontal / stacked / distribution / token / domain bars
      root.querySelectorAll(".ov-bar-row, .domain-bar-row, .sl-token-bar-wrap").forEach((row) => {
        if (row.hasAttribute("data-ut-title")) return;
        const txt = (row.innerText || "").replace(/\s+/g, " ").trim();
        if (!txt) return;
        const parts = txt.split(/\s{2,}|\n/).filter(Boolean);
        row.setAttribute("data-ut-title", parts[0] || txt.slice(0, 48));
        if (parts.length > 1) row.setAttribute("data-ut-body", parts.slice(1).join(" · "));
        row.setAttribute("data-ut-tone", "live");
      });

      root.querySelectorAll(".gov-stack-seg, .dist-bar > span").forEach((seg) => {
        if (seg.hasAttribute("data-ut-title")) return;
        const w = seg.style.width || "";
        const cls = seg.className || "";
        const tone = cls.includes("t0") ? "live" : cls.includes("t1") ? "auto" : cls.includes("t2") ? "human" : toneFromColorStr(seg.style.background || "");
        const label = cls.includes("t0") ? "T0 규칙 자동 처리" : cls.includes("t1") ? "T1 경량 분류" : cls.includes("t2") ? "T2 심층 추론" : seriesNameFromTone(tone);
        seg.setAttribute("data-ut-title", label);
        if (w) seg.setAttribute("data-ut-val", w);
        seg.setAttribute("data-ut-tone", tone);
      });

      root.querySelectorAll(".bar-track").forEach((track) => {
        if (track.hasAttribute("data-ut-title")) return;
        const parentRow = track.closest("tr, .card, .surface-card, .ov-bar-row, div");
        const fill = track.querySelector(".bar-fill, [style*='width']");
        const pct = fill?.style?.width || "";
        const lbl = parentRow?.querySelector("strong, .card-title, td:first-child, span:first-child")?.textContent?.trim() || "진행률 지표";
        track.setAttribute("data-ut-title", lbl);
        if (pct) track.setAttribute("data-ut-val", pct);
        track.setAttribute("data-ut-tone", toneFromColorStr(fill?.style?.background || "live"));
      });

      // Hex tiles & resource tiles
      root.querySelectorAll(".ov-hex-tile").forEach((tile) => {
        if (tile.hasAttribute("data-ut-title")) return;
        const name = tile.querySelector(".ov-hex-tile-name")?.textContent?.trim() || "";
        const rawMeta = tile.querySelector(".ov-hex-tile-sub, .ov-hex-tile-meta")?.textContent?.trim() || tile.getAttribute("aria-label") || "";
        const meta = rawMeta.replace(new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}[,\\s·-]*`), "").trim();
        if (!name) return;
        tile.setAttribute("data-ut-title", name);
        if (meta && meta !== name) tile.setAttribute("data-ut-body", meta);
        tile.setAttribute("data-ut-meta", "클릭하여 리소스 상세 사이드바 열기");
        tile.setAttribute("data-ut-tone", /보안|취약|차단/.test(meta) ? "sec" : /주의|예측/.test(meta) ? "sre" : /승인|사람/.test(meta) ? "human" : "live");
      });

      // ? inline help buttons (.ov-tip-btn)
      root.querySelectorAll(".ov-tip-btn").forEach((btn) => {
        if (btn.hasAttribute("data-ut-title")) return;
        const pop = btn.parentElement?.querySelector(".ov-tip-pop")?.textContent?.trim() || "";
        const aria = btn.getAttribute("aria-label") || "용어 설명";
        btn.setAttribute("data-ut-title", aria.replace(/\s*뜻 보기$/, ""));
        if (pop) btn.setAttribute("data-ut-body", pop);
        btn.setAttribute("data-ut-tone", "auto");
      });

      // KPI cards
      root.querySelectorAll(".kpi-card, .cs-kpi").forEach((card) => {
        if (card.hasAttribute("data-ut-kpi-ready")) return;
        card.setAttribute("data-ut-kpi-ready", "1");
        const head = card.querySelector(".kpi-head, .kpi-label, .cs-kpi-label");
        if (head && !head.hasAttribute("data-ut-title")) {
          const lbl = card.querySelector(".kpi-label, .cs-kpi-label")?.textContent?.trim() || "";
          const val = card.querySelector(".kpi-val, .kpi-value, .cs-kpi-val")?.textContent?.trim() || "";
          const sub = card.querySelector(".kpi-sub, .kpi-delta, .kpi-meta")?.textContent?.trim() || "";
          if (lbl) {
            head.setAttribute("data-ut-title", lbl);
            if (val) head.setAttribute("data-ut-val", val);
            if (sub) head.setAttribute("data-ut-body", sub);
            head.setAttribute("data-ut-meta", "실시간 집계 KPI · 클릭 또는 스파크라인 호버로 추이 확인");
            head.setAttribute("data-ut-tone", "live");
          }
        }
      });

      // Topbar & Chrome icon controls shortcut hints
      const shortcutMap = [
        ["#fdaiThemeToggle", "라이트 / 다크 테마 전환", "순수 무채색 라이트·다크 테마 즉시 전환", ""],
        ["#fdaiChatTrigger", "AI 운영 어시스턴트 채팅", "현재 화면 컨텍스트와 연동된 우측 AI 채팅 패널 토글", "Ctrl+J"],
        ["#fdaiQuickJumpBtn", "통합 검색", "리소스(아이콘 자동완성)·메뉴·규칙·액션을 즉시 검색", "Ctrl+K"],
        ["#railLabsBtn", "실험실 · 격리 검증", "개발 전용 카오스·예측 학습·대화 품질 실험실", ""],
        ["#railSettingsBtn", "시스템 설정 오버레이", "일반·실행 환경·모델·권한·연동·진단·메모 설정", ""],
        ["[data-data-mode='live']", "Live 실시간 데이터 모드", "실제 수집기·권위 소스 기준 관측 상태를 표시합니다.", ""],
        ["[data-data-mode='sample']", "Sample 시연 데이터 모드", "데모·교육용 경계 배너를 표시하고 샘플 시나리오를 확인합니다.", ""]
      ];
      shortcutMap.forEach(([sel, title, body, kbd]) => {
        const el = document.querySelector(sel);
        if (el && !el.hasAttribute("data-ut-title")) {
          el.setAttribute("data-ut-title", title);
          if (body) el.setAttribute("data-ut-body", body);
          if (kbd) el.setAttribute("data-ut-kbd", kbd);
          el.setAttribute("data-ut-tone", "auto");
        }
      });
    }

    function resolveTooltipForTarget(startEl) {
      let el = startEl;
      for (let depth = 0; el && el !== document.body && depth < 6; depth++, el = el.parentElement) {
        if (!(el instanceof Element)) break;
        if (el.id === "fdaiUltraTip") return null;

        // Truncation-conditional text: shown only while the text is actually clipped.
        if (el.hasAttribute("data-ut-trunc")) {
          if (utFindClipped(el)) {
            return { el, payload: { title: utTruncText(el), meta: "전체 원문" } };
          }
        } else if (depth === 0 && el.matches("a, button, [role='button'], [tabindex]")) {
          // Keyboard focus lands on the row, not on its clipped label.
          const marked = Array.from(el.querySelectorAll("[data-ut-trunc]")).find((n) => utFindClipped(n));
          if (marked) {
            return { el: marked, payload: { title: utTruncText(marked), meta: "전체 원문" } };
          }
        }

        // Explicit structured attributes (with rich multi-row chart enrichment)
        const utTitle = el.getAttribute("data-ut-title");
        const utTipRaw = el.getAttribute("data-ut-tip") || el.getAttribute("data-tip") || el.getAttribute("data-tip-text") || el.getAttribute("data-cal-tip");
        const utStructured = Boolean(utTitle) || el.classList.contains("domain-bar-row")
          || el.hasAttribute("data-ut-val") || el.hasAttribute("data-ut-meta") || el.hasAttribute("data-ut-body");
        // A plain tip that only repeats fully visible text is not a tooltip.
        const utTip = utTipRaw && !utStructured && utTipIsRedundant(el, utTipRaw) ? "" : utTipRaw;
        if (utTitle || utTip || el.classList.contains("domain-bar-row")) {
          const base = {
            title: utTitle || utTip || "",
            val: el.getAttribute("data-ut-val") || "",
            body: utTitle ? (el.getAttribute("data-ut-body") || utTip || "") : (el.getAttribute("data-ut-body") || ""),
            meta: el.getAttribute("data-ut-meta") || "",
            kbd: el.getAttribute("data-ut-kbd") || "",
            tone: el.getAttribute("data-ut-tone") || ""
          };
          return {
            el,
            payload: enrichChartTooltipPayload(el, base)
          };
        }

        // Icon-only buttons or controls with aria-label
        if ((el.tagName === "BUTTON" || el.tagName === "A") && !el.closest("svg")) {
          const txt = (el.textContent || "").trim();
          const aria = (el.getAttribute("aria-label") || "").trim();
          if (aria && (txt.length <= 2 || el.classList.contains("icon-btn") || el.classList.contains("topbar-icon-btn") || el.classList.contains("page-help-btn") || el.classList.contains("cs-rail-collapse-btn"))) {
            const kbdMatch = aria.match(/\((Ctrl\+[A-Z]|Esc)\)/i);
            return {
              el,
              payload: {
                title: aria.replace(/\s*\((Ctrl\+[A-Z]|Esc)\)/i, "").trim(),
                kbd: kbdMatch ? kbdMatch[1] : "",
                tone: "auto"
              }
            };
          }
        }

        // Immediate upgrade of native title attribute (covers dynamically portaled right sidebars/drawers outside #fdaiMain)
        const rawNativeTitle = el.getAttribute("title");
        if (rawNativeTitle && rawNativeTitle.trim()) {
          const cleanTitle = rawNativeTitle.trim();
          el.removeAttribute("title");
          if (!utTipIsRedundant(el, cleanTitle)) {
            el.setAttribute("data-ut-tip", cleanTitle);
            return { el, payload: { title: cleanTitle } };
          }
          // Redundant with visible text: no browser tooltip either. Keep it truncation-conditional for later resizes.
          if (!el.hasAttribute("data-ut-trunc")) el.setAttribute("data-ut-trunc", "");
        }

        // Domain glossary badges / pills
        if (el.matches(".cs-badge, .badge, .pill, .tag, .tier-pill, .status-pill")) {
          const txt = (el.textContent || "").trim();
          for (const g of GLOSSARY) {
            if (g.re.test(txt)) {
              return { el, payload: { title: g.title, body: g.body, tone: g.tone } };
            }
          }
        }

        // Automatic overflow / ellipsis truncation detection on hovered element or its clipped descendant (buttons, inspector KV rows, tree items)
        if (depth <= 2) {
          const isOverflowClipped = (node) => {
            if (!(node instanceof Element) || node.children.length > 0) return false;
            const t = (node.textContent || "").trim();
            if (t.length <= 4) return false;
            if (node.scrollWidth > node.clientWidth + 1 && node.clientWidth > 8) {
              const cs = window.getComputedStyle(node);
              return cs.overflowX === "hidden" || cs.textOverflow === "ellipsis" || cs.whiteSpace === "nowrap";
            }
            return false;
          };
          if (isOverflowClipped(el)) {
            return { el, payload: { title: (el.textContent || "").trim(), meta: "전체 원문" } };
          }
          if (el.matches("button, a, .insp-kv, .tree-node-btn, .cs-ac-item, td, li")) {
            const clippedLeaf = Array.from(el.querySelectorAll("span, strong, code, p, div")).find(isOverflowClipped);
            if (clippedLeaf) {
              return { el: clippedLeaf, payload: { title: (clippedLeaf.textContent || "").trim(), meta: "전체 원문" } };
            }
          }
        }
      }
      return null;
    }

    let activeHoverEl = null;
    let tipSuppressUntil = 0;

    document.addEventListener("pointerover", (e) => {
      if (Date.now() < tipSuppressUntil) return;
      if (!(e.target instanceof Element)) return;
      if (e.target.closest("canvas#fdaiOntologyKgCanvas")) return;
      if (e.target.closest("svg.cs-ut-interactive-svg") && !e.target.closest("[data-ut-title], [data-ut-tip], [data-tip-text]")) return;
      const found = resolveTooltipForTarget(e.target);
      if (found) {
        activeHoverEl = found.el;
        showTip(found.payload, { x: e.clientX, y: e.clientY });
      } else if (activeHoverEl) {
        activeHoverEl = null;
        hideTip();
      }
    }, true);

    document.addEventListener("pointermove", (e) => {
      if (!activeHoverEl || !visible) return;
      if (e.target instanceof Element && e.target.closest("canvas#fdaiOntologyKgCanvas")) return;
      if (e.target instanceof Element && e.target.closest("svg.cs-ut-interactive-svg") && !e.target.closest("[data-ut-title], [data-ut-tip], [data-tip-text]")) return;
      moveTip(e.clientX, e.clientY);
    }, { passive: true });

    document.addEventListener("pointerout", (e) => {
      if (!activeHoverEl) return;
      const rel = e.relatedTarget;
      if (rel instanceof Node && activeHoverEl.contains(rel)) return;
      activeHoverEl = null;
      hideTip();
    }, true);

    // Focus tooltips are a keyboard affordance. Programmatic focus (a panel moving focus to its close
    // button) and pointer focus must not pop a tooltip over the content.
    let tipKeyNavAt = 0;
    document.addEventListener("keydown", (e) => {
      if (e.key === "Tab" || String(e.key || "").startsWith("Arrow")) tipKeyNavAt = Date.now();
    }, true);
    document.addEventListener("focusin", (e) => {
      if (!(e.target instanceof Element)) return;
      if (Date.now() - tipKeyNavAt > 600) return;
      const found = resolveTooltipForTarget(e.target);
      if (found) {
        activeHoverEl = found.el;
        showTip(found.payload, found.el);
      }
    }, true);

    document.addEventListener("focusout", () => {
      activeHoverEl = null;
      hideTip();
    }, true);

    const dismissTipNow = (suppressMs = 0) => {
      activeHoverEl = null;
      if (suppressMs > 0) tipSuppressUntil = Date.now() + suppressMs;
      hideTip();
    };
    document.addEventListener("pointerdown", () => dismissTipNow(750), true);
    document.addEventListener("click", () => dismissTipNow(750), true);
    window.addEventListener("blur", () => dismissTipNow(0));
    window.addEventListener("scroll", () => dismissTipNow(0), { capture: true, passive: true });
    window.addEventListener("keydown", (e) => { if (e.key === "Escape") dismissTipNow(400); });

    // Global SVG Edge-Behind-Node Invariant: ensure all graph node groups always paint ABOVE edges/lines
    // and every node card background rect uses an opaque surface fill so connecting lines never cross over text.
    const enforceSvgEdgeBehindNode = (root = document) => {
      if (!root || typeof root.querySelectorAll !== "function") return;
      const svgs = root.querySelectorAll("svg.graph-canvas-svg, svg[data-graph-svg], svg.ag-constellation-svg, svg.ev-rca-svg");
      svgs.forEach((svg) => {
        const nodeGroups = Array.from(svg.querySelectorAll("g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node"));
        if (!nodeGroups.length) return;
        const parentMap = new Map();
        nodeGroups.forEach((ng) => {
          const p = ng.parentNode;
          if (!p) return;
          if (!parentMap.has(p)) parentMap.set(p, []);
          parentMap.get(p).push(ng);
          const bgRect = ng.querySelector(":scope > rect");
          if (bgRect) {
            const fill = (bgRect.getAttribute("fill") || "").trim().toLowerCase();
            if (!fill || fill === "none" || fill === "transparent") {
              bgRect.setAttribute("fill", "var(--cs-card, #ffffff)");
            }
          }
        });
        parentMap.forEach((groups, parent) => {
          const kids = Array.from(parent.children);
          let lastNodeIdx = -1;
          let hasEdgeAfterNode = false;
          kids.forEach((c, idx) => {
            if (groups.includes(c)) {
              lastNodeIdx = idx;
            } else if (lastNodeIdx !== -1 && c.matches("line, path, polyline, g.svg-edge-group, g.graph-edge, g.cs-graph-layer-edges")) {
              hasEdgeAfterNode = true;
            }
          });
          if (hasEdgeAfterNode) {
            groups.forEach((ng) => parent.appendChild(ng));
          }
        });
      });
    };
    window.fdaiEnforceSvgEdgeBehindNode = enforceSvgEdgeBehindNode;

    let enhanceScheduled = false;
    const runEnhance = (root = document) => {
      upgradeNativeTitles(root);
      enhanceSvgChartsAndGraphs(root);
      enforceSvgEdgeBehindNode(root);
      enhanceHtmlVisuals(root);
    };
    const scheduleEnhance = () => {
      if (enhanceScheduled) return;
      enhanceScheduled = true;
      window.requestAnimationFrame(() => {
        enhanceScheduled = false;
        runEnhance(document);
      });
    };

    runEnhance(document);
    const obsRoot = document.getElementById("fdaiMain") || document.body;
    const utObs = new MutationObserver((muts) => {
      for (const m of muts) {
        if (m.target instanceof Element && (m.target.id === "fdaiUltraTip" || m.target.hasAttribute("data-ut-overlay"))) continue;
        if (m.addedNodes && m.addedNodes.length) {
          scheduleEnhance();
          return;
        }
      }
    });
    utObs.observe(obsRoot, { childList: true, subtree: true });
    window.addEventListener("hashchange", scheduleEnhance);
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && e.target.closest(".seg-btn, .hub-tab, [data-graph-view-btn], [data-mode-switch-btn], [data-subtab], [data-ont-view], [data-view-tab]")) {
        scheduleEnhance();
      }
    });

    function refreshTipForElement(el) {
      if (!visible || !activeHoverEl || !(el instanceof Element)) return;
      if (activeHoverEl !== el && !el.contains(activeHoverEl)) return;
      const found = resolveTooltipForTarget(activeHoverEl);
      if (found) renderTipContent(found.payload);
    }

    window.fdaiTip = {
      show: showTip,
      move: moveTip,
      hide: hideTip,
      refresh: refreshTipForElement,
      enhance: runEnhance
    };
  }

  /* ==========================================================================
     Component-First Diagram Canvas UX (Google Maps Ctrl+Scroll Zoom & Deselect)
     ========================================================================== */
  const zoomHintTimers = new WeakMap();
  const isMacPlatform = typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "");

  function showCanvasZoomHint(host) {
    if (!(host instanceof Element)) return;
    host.classList.add("cs-zoom-host");
    let layer = host.querySelector(":scope > .cs-zoom-hint-layer");
    if (!layer) {
      layer = document.createElement("div");
      layer.className = "cs-zoom-hint-layer";
      layer.setAttribute("role", "status");
      layer.setAttribute("aria-live", "polite");
      const keyLbl = isMacPlatform ? "⌘" : "Ctrl";
      layer.innerHTML = `<div class="cs-zoom-hint-pill"><kbd>${keyLbl}</kbd> + 스크롤로 다이어그램을 확대 · 축소할 수 있습니다</div>`;
      host.appendChild(layer);
    }
    layer.classList.add("is-visible");
    const prev = zoomHintTimers.get(host);
    if (prev) window.clearTimeout(prev);
    const tid = window.setTimeout(() => {
      layer?.classList.remove("is-visible");
    }, 1700);
    zoomHintTimers.set(host, tid);
  }

  function hideCanvasZoomHint(host) {
    if (!(host instanceof Element)) return;
    const prev = zoomHintTimers.get(host);
    if (prev) window.clearTimeout(prev);
    host.querySelector(":scope > .cs-zoom-hint-layer")?.classList.remove("is-visible");
  }
  window.fdaiShowCanvasZoomHint = showCanvasZoomHint;
  window.fdaiHideCanvasZoomHint = hideCanvasZoomHint;

  function releaseDiagramSelection(container, skipDrawerClose) {
    const scope = container instanceof Element ? container : document;
    scope.querySelectorAll(".graph-node.is-selected, [data-ag-node].is-selected, [data-org-node].is-selected, .ev-rca-node.is-selected").forEach((el) => {
      el.classList.remove("is-selected");
      if (el.hasAttribute("aria-pressed")) el.setAttribute("aria-pressed", "false");
    });
    scope.querySelectorAll(".is-connected, .is-dimmed, .is-highlighted").forEach((el) => {
      el.classList.remove("is-connected", "is-dimmed", "is-highlighted");
    });
    scope.querySelectorAll(".svg-graph-stage.has-focus").forEach((st) => st.classList.remove("has-focus"));
    if (scope.classList?.contains("svg-graph-stage")) scope.classList.remove("has-focus");
    if (!skipDrawerClose && !(drawerPinned && canDockInspector())) closeFloatingDrawer(true);
    window.fdaiTip?.hide?.();
  }

  function initDiagramCanvasUx() {
    if (window.__fdaiDiagramCanvasUxReady) return;
    window.__fdaiDiagramCanvasUxReady = true;

    const NODE_INTERACTIVE_SEL = "g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node, .svg-edge-group, button, a, input, select, textarea, details, summary, .svg-graph-controls, .graph-toolbar, .inst-timeline, .inst-coverage, .cs-zoom-badge, .cs-canvas-hud, .cs-canvas-popover, .onto-inst-overlay-top, .onto-kg-toolbar, .lin-stage-bar, #ontoSchemaControlBar";

    const applySvgTransform = (host, svg) => {
      const z = parseFloat(svg.getAttribute("data-zoom") || "1");
      const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
      const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
      svg.classList.add("cs-pan-target");
      if (Math.abs(z - 1) < 0.005 && Math.abs(px) < 0.5 && Math.abs(py) < 0.5) {
        svg.style.transform = "";
      } else {
        svg.style.transform = `translate3d(${px.toFixed(1)}px, ${py.toFixed(1)}px, 0) scale(${z.toFixed(4)})`;
      }
      updateZoomBadge(host, svg);
    };

    const resetSvgView = (host, svg) => {
      svg.setAttribute("data-zoom", "1");
      svg.setAttribute("data-pan-x", "0");
      svg.setAttribute("data-pan-y", "0");
      applySvgTransform(host, svg);
    };

    const updateZoomBadge = (host, svg) => {
      const z = parseFloat(svg.getAttribute("data-zoom") || "1");
      const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
      const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
      let badge = host.querySelector(":scope > .cs-zoom-badge");
      if (Math.abs(z - 1) < 0.03 && Math.abs(px) < 4 && Math.abs(py) < 4) {
        if (badge) badge.hidden = true;
        return;
      }
      if (!badge) {
        badge = document.createElement("button");
        badge.type = "button";
        badge.className = "cs-zoom-badge";
        badge.setAttribute("data-ut-tip", "클릭하여 위치·배율 100%로 초기화");
        badge.addEventListener("click", (ev) => {
          ev.stopPropagation();
          resetSvgView(host, svg);
        });
        host.appendChild(badge);
      }
      badge.hidden = false;
      badge.textContent = `${Math.round(z * 100)}% · 위치 초기화`;
    };

    const bindDiagramSvg = (svg) => {
      if (!(svg instanceof SVGSVGElement) || svg.dataset.utCanvasUx === "1") return;
      const isDiagram = svg.classList.contains("graph-canvas-svg")
        || svg.classList.contains("ag-svg-stage")
        || svg.classList.contains("ag-org-svg")
        || svg.classList.contains("ev-rca-svg");
      if (!isDiagram) return;
      svg.dataset.utCanvasUx = "1";
      if (!svg.hasAttribute("data-zoom")) svg.setAttribute("data-zoom", "1");
      if (!svg.hasAttribute("data-pan-x")) svg.setAttribute("data-pan-x", "0");
      if (!svg.hasAttribute("data-pan-y")) svg.setAttribute("data-pan-y", "0");

      const host = svg.closest(".svg-graph-scroll, .ag-org-svg-wrap, #evRcaSvgWrap, .graph-canvas-stage") || svg.parentElement;
      if (!host) return;
      host.classList.add("cs-zoom-host");

      let panState = null;
      host.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        if (e.target instanceof Element && e.target.closest("button, a, input, select, textarea, .svg-graph-controls, .graph-toolbar, .inst-timeline, .inst-coverage, .cs-zoom-badge")) return;
        const onNode = e.target instanceof Element && Boolean(e.target.closest("g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node, .svg-edge-group"));
        const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
        const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
        panState = { pointerId: e.pointerId, x: e.clientX, y: e.clientY, px, py, moved: false, onNode };
      });
      host.addEventListener("pointermove", (e) => {
        if (!panState) return;
        const dx = e.clientX - panState.x;
        const dy = e.clientY - panState.y;
        if (!panState.moved && Math.hypot(dx, dy) > 4) {
          panState.moved = true;
          host.classList.add("is-panning");
          window.fdaiTip?.hide?.();
          try { host.setPointerCapture(panState.pointerId); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _err); }
        }
        if (panState.moved) {
          svg.setAttribute("data-pan-x", String(+(panState.px + dx).toFixed(1)));
          svg.setAttribute("data-pan-y", String(+(panState.py + dy).toFixed(1)));
          applySvgTransform(host, svg);
        }
      });
      const endPan = () => {
        if (!panState) return;
        const wasMoved = panState.moved;
        const pid = panState.pointerId;
        panState = null;
        host.classList.remove("is-panning");
        try { if (host.hasPointerCapture(pid)) host.releasePointerCapture(pid); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _err); }
        if (wasMoved) host.dataset.recentPan = String(Date.now());
      };
      host.addEventListener("pointerup", endPan);
      host.addEventListener("pointercancel", endPan);

      // Prevent accidental node click immediately after drag-pan
      host.addEventListener("click", (e) => {
        if (e.target instanceof Element && e.target.closest(".cs-zoom-badge")) return;
        const recentPan = Number(host.dataset.recentPan || "0");
        if (Date.now() - recentPan < 180) {
          e.stopPropagation();
          e.preventDefault();
          return;
        }
        if (e.target instanceof Element && e.target.closest(NODE_INTERACTIVE_SEL)) return;
        const stage = svg.closest(".svg-graph-stage, .graph-canvas-wrap, .panel-view") || host;
        releaseDiagramSelection(stage, false);
      }, true);

      host.addEventListener("dblclick", (e) => {
        if (e.target instanceof Element && e.target.closest(NODE_INTERACTIVE_SEL)) return;
        resetSvgView(host, svg);
      });

      host.addEventListener("wheel", (e) => {
        if (!(e.ctrlKey || e.metaKey)) {
          showCanvasZoomHint(host);
          return;
        }
        e.preventDefault();
        hideCanvasZoomHint(host);
        const curZ = parseFloat(svg.getAttribute("data-zoom") || "1");
        const curPx = parseFloat(svg.getAttribute("data-pan-x") || "0");
        const curPy = parseFloat(svg.getAttribute("data-pan-y") || "0");
        const factor = e.deltaY < 0 ? 1.14 : 0.88;
        const nextZ = Math.max(0.5, Math.min(2.8, +(curZ * factor).toFixed(4)));
        // Anchor zoom around cursor position relative to SVG's unscaled origin
        const svgRect = svg.getBoundingClientRect();
        const originX = svgRect.left - curPx;
        const originY = svgRect.top - curPy;
        const cursorRelX = e.clientX - originX;
        const cursorRelY = e.clientY - originY;
        const ratio = nextZ / curZ;
        const nextPx = cursorRelX - (cursorRelX - curPx) * ratio;
        const nextPy = cursorRelY - (cursorRelY - curPy) * ratio;
        svg.setAttribute("data-zoom", String(nextZ));
        svg.setAttribute("data-pan-x", String(+nextPx.toFixed(1)));
        svg.setAttribute("data-pan-y", String(+nextPy.toFixed(1)));
        applySvgTransform(host, svg);
      }, { passive: false });
    };

    const scanDiagrams = () => {
      document.querySelectorAll("svg").forEach(bindDiagramSvg);
    };
    scanDiagrams();
    const obsRoot = document.getElementById("fdaiMain") || document.body;
    let diagScanTimer = 0;
    const scheduleDiagScan = () => {
      if (diagScanTimer) return;
      diagScanTimer = window.setTimeout(() => {
        diagScanTimer = 0;
        window.requestAnimationFrame(scanDiagrams);
      }, 80);
    };
    const obs = new MutationObserver((records) => {
      for (let i = 0; i < records.length; i += 1) {
        const rec = records[i];
        const tEl = rec.target instanceof Element ? rec.target : rec.target && rec.target.parentElement;
        if (tEl && tEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) continue;
        const added = rec.addedNodes;
        for (let j = 0; j < added.length; j += 1) {
          const n = added[j];
          if (n instanceof SVGSVGElement || (n instanceof Element && n.querySelector("svg"))) {
            scheduleDiagScan();
            return;
          }
        }
      }
    });
    obs.observe(obsRoot, { childList: true, subtree: true });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        const active = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        if (active) releaseDiagramSelection(active);
      }
    });

    window.fdaiReleaseDiagramSelection = releaseDiagramSelection;

    // Collapsible Ontology Instance Timeline (default collapsed to maximize canvas height)
    document.querySelectorAll(".inst-timeline").forEach((tl) => {
      if (tl.dataset.tlEnhanced === "1") return;
      tl.dataset.tlEnhanced = "1";
      tl.classList.add("is-collapsed");
      const head = tl.firstElementChild;
      if (head) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "inst-timeline-toggle";
        btn.setAttribute("aria-expanded", "false");
        btn.textContent = "타임라인 펼치기 ▾";
        btn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          const nextCollapsed = !tl.classList.contains("is-collapsed");
          tl.classList.toggle("is-collapsed", nextCollapsed);
          btn.setAttribute("aria-expanded", String(!nextCollapsed));
          btn.textContent = nextCollapsed ? "타임라인 펼치기 ▾" : "타임라인 접기 ▴";
          window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
        });
        head.appendChild(btn);
      }
    });

    // Enhance Semantic Map with top flow summary + clickable concept badges -> Right Detail Drawer
    document.querySelectorAll('[data-graph-view-pane="semantic"]').forEach((pane) => {
      if (pane.dataset.semEnhanced === "1") return;
      pane.dataset.semEnhanced = "1";
      const flow = document.createElement("div");
      flow.className = "semantic-flow-strip";
      flow.innerHTML = `
        <div class="semantic-flow-step"><span>1. 비즈니스 · 운영 맥락</span><span>4개 개념 →</span></div>
        <div class="semantic-flow-step"><span>2. 인프라 · 런타임 리소스</span><span>6개 개념 →</span></div>
        <div class="semantic-flow-step"><span>3. 관측 · 데이터 계통</span><span>4개 개념 →</span></div>
        <div class="semantic-flow-step"><span>4. 정책 · 안전 · 감사</span><span>4개 개념</span></div>
      `;
      pane.prepend(flow);
      pane.querySelectorAll(".semantic-pills .cs-badge").forEach((badge) => {
        badge.setAttribute("role", "button");
        badge.setAttribute("tabindex", "0");
        const openConcept = () => {
          const concept = (badge.textContent || "").trim();
          const bandTitle = badge.closest(".semantic-band")?.querySelector(".semantic-band-head span:first-child")?.textContent?.trim() || "시맨틱 계층";
          openFloatingDrawer({
            title: concept,
            meta: `${bandTitle} · FDAI 정규 운영 온톨로지`,
            body: `${concept} 개념은 온톨로지 의미 계층에 등록되어 리소스·관측·정책·감사 근거를 정규화합니다. 온톨로지는 의미와 관계만 검증하며 실행 권한을 부여하지 않습니다.`,
            facts: [
              ["소속 계층", bandTitle],
              ["정규 개념", concept],
              ["권한 경계", "의미 검증 전용 (권한 부여 불가)"],
              ["연계 근거", "데이터 계통 · 2단계 SHA-256 운영 이력"]
            ],
            href: panelUrl("rules"),
            hrefLabel: "연계 운영 규칙 보기 →"
          }, badge);
        };
        badge.addEventListener("click", openConcept);
        badge.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); openConcept(); }
        });
      });
    });
  }

  /* ==========================================================================
     Component-First Universal Chart Click -> Right Detail Drawer & Drilldown
     ========================================================================== */
  function initChartDrilldown() {
    if (window.__fdaiChartDrilldownReady) return;
    window.__fdaiChartDrilldownReady = true;

    const drilldownForContext = (svgOrEl, titleText) => {
      const id = svgOrEl?.id || "";
      // A Labs chart shows an experiment, so a screen guessed from its words would be unrelated.
      if (/^\/labs(\/|$)/.test(location.pathname)) return { href: "", label: "" };
      const txt = (titleText || "").toLowerCase();
      if (id === "ovLlmTrendSvg" || txt.includes("토큰") || txt.includes("t1") || txt.includes("t2")) {
        return { href: panelUrl("settings-models"), label: "AI 모델 바인딩 설정 →" };
      }
      if (id === "ovCostTrendSvg" || txt.includes("비용") || txt.includes("예산")) {
        return { href: panelUrl("cost-governance"), label: "비용 거버넌스 상세 →" };
      }
      if (id === "ovOutcomeTrendSvg" || txt.includes("해결률") || txt.includes("mttr") || txt.includes("성과")) {
        return { href: panelUrl("audit"), label: "운영 이력 근거 보기 →" };
      }
      if (txt.includes("보안") || txt.includes("security") || txt.includes("cve") || txt.includes("취약점")) {
        return { href: panelUrl("code-security"), label: tUi("코드 보안 화면 열기 →", "Open Code Security →") };
      }
      if (txt.includes("승인") || txt.includes("approval") || txt.includes("hil") || txt.includes("사람")) {
        return { href: panelUrl("hil-queue"), label: tUi("승인 요청 검토하기 →", "Review Approvals →") };
      }
      if (txt.includes("알림") || txt.includes("alert") || txt.includes("억제") || txt.includes("노이즈")) {
        return { href: panelUrl("rules"), label: tUi("관련 운영 규칙 보기 →", "View Operating Rules →") };
      }
      if (txt.includes("보정") || txt.includes("예측") || txt.includes("sre") || txt.includes("위험") || txt.includes("risk")) {
        return { href: panelUrl("incidents"), label: tUi("장애 대응 화면 열기 →", "Open Incidents →") };
      }
      return { href: panelUrl("live"), label: tUi("실시간 모니터링 열기 →", "Open Live Monitoring →") };
    };

    /* The chart name is said once: as the source of the value, not again as subtitle and criteria. */
    const chartFacts = (val, chartName, meta) => {
      const facts = [];
      if (val) facts.push(["측정값", val]);
      if (chartName) facts.push(["차트", chartName]);
      if (meta && meta !== chartName && meta !== "실시간 관측 차트" && meta !== "시계열 차트") facts.push(["상세 기준", meta]);
      return facts;
    };

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      if (e.target.closest("a, [data-drawer-title], [data-jump-panel], [data-gnode-name], [data-ag-node], [data-org-node], .ev-rca-node, .cs-zoom-badge")) return;

      // 1. Direct clickable SVG chart points/bars/segments (scatter, stacked bar, LLM stack, alert quality, calibration)
      const shape = e.target.closest("svg g.ov-llm-bar") || e.target.closest("svg circle[data-ut-title], svg circle[data-tip-text], svg circle[data-cal-tip], svg rect[data-ut-title], svg g.ov-llm-bar");
      if (shape) {
        const svg = shape.closest("svg");
        const title = shape.getAttribute("data-ut-title")
          || shape.getAttribute("data-tip-text")
          || shape.getAttribute("data-cal-tip")
          || shape.getAttribute("data-llm-msg")
          || svg?.getAttribute("aria-label")
          || "차트 항목 상세";
        const val = shape.getAttribute("data-ut-val") || "";
        const body = shape.getAttribute("data-ut-body")
          || shape.getAttribute("data-tip-text")
          || shape.getAttribute("data-cal-tip")
          || shape.getAttribute("data-llm-msg")
          || "";
        const meta = shape.getAttribute("data-ut-meta") || svg?.getAttribute("aria-label") || "실시간 관측 차트";
        const dd = drilldownForContext(svg, `${title} ${body} ${meta}`);
        openFloatingDrawer({
          title,
          meta: "",
          body,
          facts: chartFacts(val, svg?.getAttribute("aria-label") || "", meta),
          href: dd.href,
          hrefLabel: dd.label
        }, shape);
        return;
      }

      // 2. Interactive Line / Area / Calibration SVG click (snap to nearest data point on crosshair chart)
      const lineSvg = e.target.closest("svg.cs-ut-interactive-svg:not(.kpi-spark)");
      if (lineSvg) {
        const circles = Array.from(lineSvg.querySelectorAll("circle:not([data-ut-overlay])")).filter((c) => {
          const r = parseFloat(c.getAttribute("r") || "0");
          return r >= 2.5 && r <= 9;
        });
        if (circles.length) {
          const rect = lineSvg.getBoundingClientRect();
          const vb = (lineSvg.getAttribute("viewBox") || `0 0 ${rect.width} ${rect.height}`).trim().split(/[\s,]+/).map(Number);
          const svgX = ((e.clientX - rect.left) / Math.max(1, rect.width)) * (vb[2] || rect.width);
          let nearest = circles[0];
          let minD = Math.abs(parseFloat(nearest.getAttribute("cx") || "0") - svgX);
          circles.forEach((c) => {
            const d = Math.abs(parseFloat(c.getAttribute("cx") || "0") - svgX);
            if (d < minD) { minD = d; nearest = c; }
          });
          const title = nearest.getAttribute("data-ut-title") || lineSvg.getAttribute("aria-label") || "시계열 지점";
          const val = nearest.getAttribute("data-ut-val") || "";
          const body = nearest.getAttribute("data-ut-body") || nearest.getAttribute("data-cal-tip") || nearest.getAttribute("data-ut-meta") || "선택한 시계열 지점의 실측·예측 상세 정보입니다.";
          const meta = nearest.getAttribute("data-ut-meta") || lineSvg.getAttribute("aria-label") || "시계열 차트";
          const dd = drilldownForContext(lineSvg, `${title} ${body} ${meta}`);
          openFloatingDrawer({ title, meta: "", body, facts: chartFacts(val, lineSvg.getAttribute("aria-label") || "", meta), href: dd.href, hrefLabel: dd.label }, lineSvg);
          return;
        }
      }

      // 3. Posture Donut Ring (.ov-ring-wrap) & HTML Bar/Distribution Charts
      const htmlChart = e.target.closest(".ov-ring-wrap, .ov-bar-row, .domain-bar-row, .gov-stack-seg, .dist-bar > span");
      if (htmlChart) {
        const title = htmlChart.getAttribute("data-ut-title") || htmlChart.getAttribute("aria-label") || "지표 상세";
        const val = htmlChart.getAttribute("data-ut-val") || "";
        const body = htmlChart.getAttribute("data-ut-body") || (htmlChart.textContent || "").replace(/\s+/g, " ").trim();
        const meta = htmlChart.getAttribute("data-ut-meta") || "운영 분포 · 비율 지표";
        const dd = drilldownForContext(htmlChart, `${title} ${body}`);
        const facts = [];
        if (val) facts.push(["값/비율", val]);
        if (meta) facts.push(["근거", meta]);
        openFloatingDrawer({ title, meta, body, facts, href: dd.href, hrefLabel: dd.label }, htmlChart);
      }
    });
  }

  /* ==========================================================================
     UX Auto-Close Drawers/Sidebars on Navigation + WCAG 2.1 AA Invariants
     ========================================================================== */
  function closeSidebarAndDrawersOnNav() {
    if (window.__fdaiAutoCloseNavWired) return;
    window.__fdaiAutoCloseNavWired = true;
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const link = e.target.closest("#fdaiDrawerBackdrop a[href], #fdaiFloatDrawer a[href], [data-float-inspector='panel'] a[href], #fdaiChatSidebar a[href], #evAuditDrawer a[href]");
      if (!link) return;
      const rawHref = (link.getAttribute("href") || "").trim();
      closeDrawer();
      closeFloatingDrawer(false);
      document.getElementById("evAuditDrawer")?.classList.remove("is-open");
      if (chatOpen) toggleChatSidebar(false);
      if (!rawHref || rawHref.startsWith("http") || rawHref.startsWith("mailto:")) return;
      let targetPanel = "";
      const hm = rawHref.match(/#tab=([a-z0-9-]+)/i);
      if (hm) {
        targetPanel = hm[1];
      } else if (rawHref.startsWith("/")) {
        const clean = rawHref.replace(/\/+$/, "");
        if (clean.startsWith("/settings/")) targetPanel = `settings-${clean.slice("/settings/".length)}`;
        else if (clean.startsWith("/labs/")) targetPanel = clean.slice("/labs/".length);
        else if (!clean.slice(1).includes("/")) targetPanel = clean.slice(1);
      }
      if (targetPanel && document.querySelector(`.panel-view[data-panel-id="${targetPanel}"]`)) {
        e.preventDefault();
        navigatePanel(targetPanel, false);
      }
    }, true);
  }

  function ensureAccessibilityInvariants() {
    // 1. WCAG 2.4.1 Skip-to-main-content link
    const root = document.getElementById("fdaiShellRoot") || document.body;
    const main = document.getElementById("fdaiMain") || document.querySelector("main");
    if (main && !main.hasAttribute("tabindex")) main.setAttribute("tabindex", "-1");
    if (root && main && !document.querySelector("a.skip-link")) {
      const skip = document.createElement("a");
      skip.className = "skip-link";
      skip.href = `#${main.id || "fdaiMain"}`;
      skip.textContent = "본문으로 바로가기";
      root.prepend(skip);
    }

    // 2. WCAG 1.3.1 / 2.4.6 Semantic <h1> landmark (promote .page-breadcrumb h2 -> h1, zero visual change)
    if (!document.querySelector("h1")) {
      const bc = document.querySelector("h2.page-breadcrumb");
      if (bc && bc.parentElement) {
        const h1 = document.createElement("h1");
        Array.from(bc.attributes).forEach((attr) => h1.setAttribute(attr.name, attr.value));
        while (bc.firstChild) h1.appendChild(bc.firstChild);
        bc.parentElement.replaceChild(h1, bc);
      }
    }

    // 3. WCAG 2.1.1 Keyboard access on clickable table rows & visual chart bars
    const enhanceKeyboard = (scope = document) => {
      scope.querySelectorAll("tr.row-active, tr[data-rule-id], tr[data-doc-id], tr[data-vuln-id], tr[data-code-id], tr[data-base-id], tr[data-conv-id], .gov-stack-seg, .ov-ring-wrap, .ov-bar-row, .domain-bar-row").forEach((el) => {
        if (el.dataset.a11yKb === "1") return;
        el.dataset.a11yKb = "1";
        if (!el.hasAttribute("tabindex")) el.setAttribute("tabindex", "0");
        if (!el.hasAttribute("role") && el.tagName !== "TR") el.setAttribute("role", "button");
        el.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            if (ev.target instanceof Element && ev.target.closest("button, a, input, select, textarea")) return;
            ev.preventDefault();
            el.click();
          }
        });
      });
    };
    enhanceKeyboard(document);
    if (!window.__fdaiA11yObs && main) {
      let a11yTimer = 0;
      const a11yQueue = new Set();
      window.__fdaiA11yObs = new MutationObserver((records) => {
        for (let i = 0; i < records.length; i += 1) {
          const rec = records[i];
          const tEl = rec.target instanceof Element ? rec.target : rec.target && rec.target.parentElement;
          if (tEl && tEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) continue;
          const added = rec.addedNodes;
          for (let j = 0; j < added.length; j += 1) {
            if (added[j] instanceof Element) a11yQueue.add(added[j]);
          }
        }
        if (a11yQueue.size > 0 && !a11yTimer) {
          a11yTimer = window.setTimeout(() => {
            a11yTimer = 0;
            window.requestAnimationFrame(() => {
              const items = Array.from(a11yQueue);
              a11yQueue.clear();
              if (items.length > 20) {
                enhanceKeyboard(main);
              } else {
                for (let k = 0; k < items.length; k += 1) {
                  if (items[k].isConnected) enhanceKeyboard(items[k]);
                }
              }
            });
          }, 80);
        }
      });
      window.__fdaiA11yObs.observe(main, { childList: true, subtree: true });
    }
  }

  function initViewportFitDisclosures() {
    const sync = () => {
      document.querySelectorAll("details[data-auto-fit-disclosure]").forEach((el) => {
        if (el.dataset.afWired !== "1") {
          el.dataset.afWired = "1";
          const sum = el.querySelector(":scope > summary");
          sum?.addEventListener("click", () => { el.dataset.userToggled = "1"; });
        }
        const panel = el.closest(".panel-view");
        if (panel && panel.hidden) return;
        const scroller = el.closest(".main-canvas") || document.documentElement;
        const bentoMin = parseInt(el.getAttribute("data-auto-fit-bento") || "0", 10) || 0;
        const mainW = scroller === document.documentElement ? window.innerWidth : scroller.clientWidth;
        const inBentoSide = bentoMin > 0 && mainW >= bentoMin;
        if (el.dataset.lastBentoSide !== String(inBentoSide)) {
          el.dataset.lastBentoSide = String(inBentoSide);
          delete el.dataset.userToggled;
        }
        if (el.dataset.userToggled === "1") return;
        if (inBentoSide) {
          el.open = true;
          return;
        }
        const sRect = scroller === document.documentElement ? { top: 0 } : scroller.getBoundingClientRect();
        const viewH = scroller === document.documentElement ? window.innerHeight : scroller.clientHeight;
        const scrollTop = scroller === document.documentElement ? window.scrollY : scroller.scrollTop;
        const topInFlow = el.getBoundingClientRect().top - sRect.top + scrollTop;
        const remaining = Math.round(viewH - topInFlow);
        const minSpace = parseInt(el.getAttribute("data-auto-fit-disclosure") || "220", 10) || 220;
        el.open = remaining >= minSpace;
      });
    };
    let rafId = 0;
    const schedule = () => {
      if (rafId) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => { rafId = 0; sync(); });
    };
    schedule();
    window.setTimeout(sync, 120);
    window.addEventListener("resize", schedule, { passive: true });
    if (typeof window.ResizeObserver === "function") {
      const main = document.getElementById("fdaiMain");
      if (main) new ResizeObserver(schedule).observe(main);
    }
    window.addEventListener("fdai:panelchange", () => {
      document.querySelectorAll("details[data-auto-fit-disclosure]").forEach((el) => {
        delete el.dataset.userToggled;
      });
      schedule();
    });
  }

  /* ==========================================================================
     Component-First Skeleton Pre-Render & Container ResizeObserver Chart Engine
     ========================================================================== */
  const prefersReducedMotion = () =>
    typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

