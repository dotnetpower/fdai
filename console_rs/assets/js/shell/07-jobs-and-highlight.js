// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  function initGlobalAsyncJobMonitor() {
    const pill = document.getElementById("fdaiGlobalJobPill");
    if (!pill) return;
    const spinner = document.getElementById("fdaiGlobalJobSpinner");
    const dot = document.getElementById("fdaiGlobalJobDot");
    const labelEl = document.getElementById("fdaiGlobalJobLabel");
    const metaEl = document.getElementById("fdaiGlobalJobMeta");
    const barFill = document.getElementById("fdaiGlobalJobBarFill");

    const STATUS_KO = {
      running: ["실행 중", "tone-sre"],
      cancelling: ["중지 중", "tone-sre"],
      completed_verified: ["완료 · 동작 확인됨", "tone-live"],
      completed_dry_run: ["사전 검증 완료", "tone-live"],
      completed_needs_attention: ["완료 · 확인 필요", "tone-sre"],
      needs_attention: ["사전 조치 필요", "tone-sre"],
      failed: ["실행 실패", "tone-sec"],
      cancelled: ["작업 중지됨", "tone-neutral"],
      interrupted: ["결과 확인 필요", "tone-sre"],
    };

    const STEP_ICON = {
      completed: "✓",
      running: "",
      pending: "○",
      skipped: "–",
      needs_attention: "!",
      failed: "✕",
      cancelled: "■",
      interrupted: "!",
    };

    let latestJobs = [];
    let pollTimer = null;
    let tickTimer = null;
    let drawerOpenForJobs = false;
    const prevStatusById = new Map();
    let toastTimer = null;

    function fmtElapsed(startedUnixS, finishedUnixS) {
      if (!startedUnixS) return "";
      const endS = finishedUnixS || Math.floor(Date.now() / 1000);
      const diff = Math.max(0, endS - startedUnixS);
      const mm = String(Math.floor(diff / 60)).padStart(2, "0");
      const ss = String(diff % 60).padStart(2, "0");
      return `${mm}:${ss}`;
    }

    function isActiveStatus(st) {
      return st === "running" || st === "cancelling";
    }

    function mkEl(tag, cls, txt) {
      const n = document.createElement(tag);
      if (cls) n.className = cls;
      if (txt !== undefined) n.textContent = txt;
      return n;
    }

    function showCompletionToast(job) {
      let toast = document.getElementById("fdaiGlobalJobToast");
      if (!toast) {
        toast = mkEl("div", "cs-job-toast");
        toast.id = "fdaiGlobalJobToast";
        toast.setAttribute("role", "status");
        toast.setAttribute("aria-live", "polite");
        document.body.appendChild(toast);
      }
      toast.textContent = "";
      const [stText, tone] = STATUS_KO[job.status] || [job.status, "tone-neutral"];
      const dotSpan = mkEl("span", `cs-badge ${tone}`);
      const d = mkEl("span", "cs-dot");
      dotSpan.appendChild(d);
      dotSpan.appendChild(document.createTextNode(stText));
      const body = mkEl("div", "cs-job-toast-body");
      body.appendChild(mkEl("strong", "", job.title || job.cluster_name || "백그라운드 작업"));
      body.appendChild(mkEl("span", "", job.verification_summary || "작업이 종료되었습니다."));
      const openBtn = mkEl("button", "cs-btn cs-btn-sm", "상세 보기");
      openBtn.type = "button";
      openBtn.addEventListener("click", () => {
        toast.hidden = true;
        openJobMonitorDrawer();
      });
      const closeBtn = mkEl("button", "cs-btn cs-btn-sm", "닫기");
      closeBtn.type = "button";
      closeBtn.addEventListener("click", () => { toast.hidden = true; });
      toast.appendChild(dotSpan);
      toast.appendChild(body);
      toast.appendChild(openBtn);
      toast.appendChild(closeBtn);
      toast.hidden = false;
      if (toastTimer) clearTimeout(toastTimer);
      toastTimer = setTimeout(() => { toast.hidden = true; }, 12000);
    }

    function renderPill() {
      const nowS = Math.floor(Date.now() / 1000);
      const visibleJobs = latestJobs.filter((j) => {
        if (isActiveStatus(j.status)) return true;
        const fin = j.finished_unix_s || j.updated_unix_s || 0;
        return fin > 0 && (nowS - fin) <= 1800;
      });
      if (visibleJobs.length === 0) {
        pill.hidden = true;
        return;
      }
      const primary = visibleJobs[0];
      const active = isActiveStatus(primary.status);
      const pct = typeof primary.progress_pct === "number" ? primary.progress_pct : (active ? 10 : 100);
      const [stText, tone] = STATUS_KO[primary.status] || [primary.status, "tone-neutral"];
      const elapsed = fmtElapsed(primary.started_unix_s, active ? 0 : primary.finished_unix_s);

      pill.hidden = false;
      if (spinner) spinner.hidden = !active;
      if (dot) {
        dot.hidden = active;
        dot.className = "cs-dot";
        dot.style.background = tone === "tone-live"
          ? "var(--sig-live)"
          : tone === "tone-sec"
            ? "var(--sig-sec)"
            : tone === "tone-sre"
              ? "var(--sig-sre)"
              : "var(--cs-text-soft)";
      }
      if (labelEl) {
        const prefix = primary.title || primary.cluster_name || "백그라운드 작업";
        labelEl.textContent = active
          ? `${prefix} · ${primary.current_step || 1}/${primary.total_steps || 5}단계`
          : `${prefix} · ${stText}`;
      }
      if (metaEl) {
        metaEl.textContent = active
          ? `${pct}% · ${elapsed}`
          : (elapsed ? `${pct}% · ${elapsed}` : `${pct}%`);
      }
      if (barFill) {
        barFill.style.width = `${Math.max(4, Math.min(100, pct))}%`;
        barFill.classList.toggle("is-running", active);
      }
    }

    function renderJobDrawerContents() {
      const drawer = document.getElementById("fdaiFloatDrawer");
      if (!drawer || drawer.hidden || !drawerOpenForJobs) return;
      const bodyEl = document.getElementById("fdaiFloatDrawerBody");
      const footEl = document.getElementById("fdaiFloatDrawerFoot");
      const titleEl = document.getElementById("fdaiFloatDrawerTitle");
      const subEl = document.getElementById("fdaiFloatDrawerSub");
      if (!bodyEl) return;

      if (titleEl) titleEl.textContent = "실시간 백그라운드 작업";
      const activeCnt = latestJobs.filter((j) => isActiveStatus(j.status)).length;
      if (subEl) {
        subEl.textContent = activeCnt > 0
          ? `현재 ${activeCnt}건이 서버에서 실행 중입니다 · 새로고침하거나 다른 화면으로 이동해도 유지됩니다.`
          : "최근 실행된 자동화 작업 이력과 검증 결과입니다.";
      }

      bodyEl.textContent = "";
      if (latestJobs.length === 0) {
        bodyEl.appendChild(mkEl("p", "ops-muted", "실행 중이거나 최근 완료된 백그라운드 작업이 없습니다."));
      } else {
        latestJobs.forEach((job, idx) => {
          const card = mkEl("div");
          card.style.display = "grid";
          card.style.gap = "10px";
          if (idx > 0) {
            card.style.borderTop = "1px solid var(--cs-hairline)";
            card.style.paddingTop = "14px";
            card.style.marginTop = "14px";
          }

          const active = isActiveStatus(job.status);
          const pct = typeof job.progress_pct === "number" ? job.progress_pct : (active ? 10 : 100);
          const [stText, tone] = STATUS_KO[job.status] || [job.status, "tone-neutral"];
          const elapsed = fmtElapsed(job.started_unix_s, active ? 0 : job.finished_unix_s);

          const head = mkEl("div", "card-head");
          head.style.flexWrap = "wrap";
          head.style.gap = "6px 8px";
          head.appendChild(mkEl("strong", "", job.title || job.cluster_name || "백그라운드 작업"));
          const badge = mkEl("span", `cs-badge ${tone}`, `${stText} · ${pct}%`);
          head.appendChild(badge);
          card.appendChild(head);

          const track = mkEl("div", "ops-meter-track");
          const fill = mkEl("div", active ? "ops-meter-fill is-running" : "ops-meter-fill");
          fill.style.width = `${Math.max(4, Math.min(100, pct))}%`;
          track.appendChild(fill);
          card.appendChild(track);

          if (active) {
            const reass = mkEl("div", "cs-job-reassure");
            reass.appendChild(mkEl("span", "cs-spinner"));
            const msg = mkEl("span");
            msg.appendChild(mkEl("strong", "", "서버 백그라운드 실행 중"));
            msg.appendChild(document.createTextNode(` · 새로고침·화면 이동해도 유지됩니다 · 경과 ${elapsed}`));
            reass.appendChild(msg);
            card.appendChild(reass);
          } else if (job.status === "interrupted") {
            card.appendChild(mkEl("p", "ops-muted", tUi("작업하던 콘솔이 멈춰 결과를 알 수 없습니다. Azure에서 클러스터 상태를 확인한 뒤 다시 실행하세요.", "The Console that did this stopped, so the result is unknown. Check the cluster in Azure before you run it again.")));
          } else if (job.verification_summary) {
            card.appendChild(mkEl("p", "ops-muted", `${job.verification_summary}${elapsed ? ` (총 ${elapsed})` : ""}`));
          }

          const steps = Array.isArray(job.steps) ? job.steps : [];
          if (steps.length > 0) {
            const list = mkEl("div");
            list.style.display = "grid";
            list.style.gap = "6px";
            steps.forEach((s) => {
              const sRunning = s.status === "running";
              const row = mkEl("div", sRunning ? "cs-step-row is-running" : "cs-step-row");
              const top = mkEl("div");
              top.style.display = "flex";
              top.style.justifyContent = "space-between";
              top.style.alignItems = "center";
              top.style.gap = "8px";
              const left = mkEl("span");
              left.style.display = "inline-flex";
              left.style.alignItems = "center";
              left.style.gap = "6px";
              if (sRunning) {
                left.appendChild(mkEl("span", "cs-spinner"));
              } else {
                left.appendChild(mkEl("span", "", STEP_ICON[s.status] || "○"));
              }
              left.appendChild(mkEl("strong", "", s.title || s.id));
              top.appendChild(left);
              const metaTxt = s.duration_ms != null
                ? `${(s.duration_ms / 1000).toFixed(1)}초`
                : (sRunning ? "진행 중" : s.status === "pending" ? "대기" : "");
              if (metaTxt) top.appendChild(mkEl("span", "ops-mono", metaTxt));
              row.appendChild(top);
              if (s.summary) row.appendChild(mkEl("span", "ops-muted", s.summary));
              if (s.detail_log) {
                const det = document.createElement("details");
                const sum = mkEl("summary", "ops-muted", "실행 로그 보기");
                sum.style.cursor = "pointer";
                const pre = mkEl("pre", "ops-mono", s.detail_log);
                pre.style.fontSize = "11px";
                pre.style.whiteSpace = "pre-wrap";
                pre.style.margin = "4px 0 0";
                det.appendChild(sum);
                det.appendChild(pre);
                row.appendChild(det);
              }
              list.appendChild(row);
            });
            card.appendChild(list);
          }

          if (active && job.cancel_url) {
            const act = mkEl("div", "toolbar-inline");
            act.style.gap = "8px";
            const cancelBtn = mkEl("button", "cs-btn cs-btn-sm", "작업 중지");
            cancelBtn.type = "button";
            cancelBtn.addEventListener("click", async () => {
              cancelBtn.disabled = true;
              try {
                await fetch(job.cancel_url, { method: "POST", credentials: "same-origin" });
                await pollJobs();
              } finally {
                cancelBtn.disabled = false;
              }
            });
            act.appendChild(cancelBtn);
            card.appendChild(act);
          }
          bodyEl.appendChild(card);
        });
      }

      if (footEl) {
        footEl.textContent = "";
        const link = mkEl("a", "cs-btn cs-btn-sm", "운영 · 배포 관리에서 보기 →");
        link.href = "/settings/provision";
        footEl.appendChild(link);
      }
    }

    function openJobMonitorDrawer() {
      const { scrim, drawer } = ensureFloatDrawer();
      drawerOpenForJobs = true;
      if (scrim) scrim.hidden = false;
      drawer.hidden = false;
      renderJobDrawerContents();
      const closeBtn = document.getElementById("fdaiFloatDrawerClose");
      if (closeBtn) {
        closeBtn.addEventListener("click", () => { drawerOpenForJobs = false; }, { once: true });
      }
      if (scrim) {
        scrim.addEventListener("click", () => { drawerOpenForJobs = false; }, { once: true });
      }
    }

    function syncTickTimer() {
      const hasActive = latestJobs.some((j) => isActiveStatus(j.status));
      if (hasActive && !tickTimer) {
        tickTimer = setInterval(() => {
          renderPill();
          if (drawerOpenForJobs) renderJobDrawerContents();
        }, 1000);
      } else if (!hasActive && tickTimer) {
        clearInterval(tickTimer);
        tickTimer = null;
      }
    }

    async function pollJobs() {
      if (pollTimer) { clearTimeout(pollTimer); pollTimer = null; }
      try {
        const res = await fetch("/api/v1/operations/jobs/active", { credentials: "same-origin" });
        if (res.ok) {
          const data = await res.json();
          const jobs = Array.isArray(data.jobs) ? data.jobs : [];
          jobs.forEach((j) => {
            const key = j.job_id || j.cluster_ref;
            if (!key) return;
            const prev = prevStatusById.get(key);
            if (prev && isActiveStatus(prev) && !isActiveStatus(j.status)) {
              showCompletionToast(j);
            }
            prevStatusById.set(key, j.status);
          });
          latestJobs = jobs;
          renderPill();
          renderJobDrawerContents();
          syncTickTimer();
        }
      } catch (_e) {
        // silent retry on transient network error
      }
      const nextDelay = latestJobs.some((j) => isActiveStatus(j.status)) ? 2000 : 15000;
      pollTimer = setTimeout(pollJobs, nextDelay);
    }

    pill.addEventListener("click", openJobMonitorDrawer);
    window.fdaiOpenJobDrawer = openJobMonitorDrawer;
    window.addEventListener("fdai:job-started", () => { pollJobs(); });
    pollJobs();
  }

  renderTopbar();
  initAccountMenu();
  initFirstDiscovery();
  initOutboundPaths();
  initAccessGaps();
  initInbox();
  initAnswerReady();
  initGlobalAsyncJobMonitor();
  renderRailAndExplorer();
  renderChatSidebar();
  wirePageInteractions();
  initFloatingInspectors();
  initCollapsibleLeftRails();
  window.fdaiV1Table.initAll();
  initCrispSvgScaleGuard();
  initDiagramCanvasUx();
  initUltraFastTooltips();
  initChartDrilldown();
  closeSidebarAndDrawersOnNav();
  ensureAccessibilityInvariants();
  initViewportFitDisclosures();
  initResponsiveChartEngine();
  // Raise clicked SVG graph nodes or scatter points AFTER click dispatch completes.
  // Doing appendChild during pointerdown detaches the node before mousedown and swallows the click!
  document.addEventListener("click", (ev) => {
    if (!(ev.target instanceof Element)) return;
    const svgTarget = ev.target.closest("g.graph-node, circle.scatter-pt");
    if (!svgTarget) return;
    window.requestAnimationFrame(() => {
      if (svgTarget.isConnected && svgTarget.parentNode && svgTarget.parentNode.lastElementChild !== svgTarget) {
        try { svgTarget.parentNode.appendChild(svgTarget); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      }
    });
  });
  /* ==========================================================================
     Shared Calm Slate Syntax Highlighter & Code Block Component (Component-First)
     Pure DOM API (createElement + textContent only; zero innerHTML).
     ========================================================================== */
  const FDAI_HL_MAX_CHARS = 32000;
  const FDAI_HL_WORD = /[\w\uAC00-\uD7A3]/;

  function fdaiScanTokens(text, rules) {
    const out = [];
    const push = (type, value) => {
      if (!value) return;
      const last = out[out.length - 1];
      if (!type && last && !last[0]) last[1] += value;
      else out.push([type, value]);
    };
    const len = text.length;
    let pos = 0;
    while (pos < len) {
      let consumed = 0;
      for (let r = 0; r < rules.length && !consumed; r += 1) {
        const re = rules[r][0];
        re.lastIndex = pos;
        const m = re.exec(text);
        if (!m || !m[0]) continue;
        const kind = rules[r][1];
        const res = typeof kind === "function" ? kind(m, text, pos) : kind;
        if (res === null) continue;
        if (Array.isArray(res)) res.forEach((part) => push(part[0], part[1]));
        else push(res, m[0]);
        consumed = m[0].length;
      }
      if (!consumed) {
        push("", text[pos]);
        consumed = 1;
      }
      pos += consumed;
    }
    return out;
  }

  const FDAI_IQL_KW = new Set(["sort", "where", "limit", "project", "and", "or", "not", "in", "by"]);
  const FDAI_SQL_LIT = new Set(["TRUE", "FALSE", "NULL"]);
  const FDAI_SQL_KW = new Set(
    (
      "SELECT FROM WHERE AND OR NOT IN IS AS ON JOIN LEFT RIGHT INNER OUTER FULL CROSS GROUP BY ORDER HAVING " +
      "LIMIT OFFSET ASC DESC DISTINCT CASE WHEN THEN ELSE END LIKE ILIKE ESCAPE BETWEEN EXISTS UNION ALL WITH " +
      "FILTER OVER PARTITION AT TIME ZONE INTERVAL NULLS FIRST LAST LATERAL USING VALUES"
    ).split(" ")
  );
  const FDAI_BICEP_KW = new Set(
    "param var resource module output targetScope existing metadata type import func for in if true false null".split(" ")
  );
  const FDAI_HCL_KW = new Set(
    "resource data variable output locals module provider terraform backend lifecycle dynamic for_each count depends_on true false null".split(" ")
  );
  const FDAI_REGO_KW = new Set(
    "package import default allow deny violation warn if contains in every some as with not else true false null".split(" ")
  );
  const FDAI_KQL_KW = new Set(
    "let where project summarize extend parse join union order sort top take limit distinct by on kind asc desc and or not in contains has startswith endswith datatable print range evaluate render mv-expand".split(" ")
  );
  const FDAI_KQL_FN = new Set(
    "ago bin iff iif tostring toint tolong todouble todatetime count countif dcount sum avg min max percentile strcat split extract replace_string tolower toupper isnull isnotnull isempty isnotempty now".split(" ")
  );
  const FDAI_BASH_KW = new Set(
    "if then else elif fi for do done while case esac function export local set unset echo printf return exit true false".split(" ")
  );
  const FDAI_CODE_KW = new Set(
    "fn pub struct enum impl trait match let mut const use mod async await return if else for while loop in true false None Some Ok Err function var class import from export def pass raise try except finally with as yield lambda".split(" ")
  );
  const FDAI_DOCKER_KW = new Set(
    "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL HEALTHCHECK SHELL AS".split(" ")
  );

  function fdaiHlT(ko, en) {
    const lang = (document.documentElement && document.documentElement.lang || "ko").toLowerCase();
    return lang.startsWith("en") ? en : ko;
  }

  function fdaiUnwrapCodeFence(rawText) {
    const raw = String(rawText ?? "");
    const trimmed = raw.trim();
    const m = trimmed.match(/^(```|~~~)([A-Za-z0-9_+.-]*)[ \t]*\r?\n([\s\S]*?)\r?\n\1[ \t]*$/);
    if (m) {
      return { fenced: true, lang: (m[2] || "").trim(), body: m[3] };
    }
    const emptyM = trimmed.match(/^(```|~~~)([A-Za-z0-9_+.-]*)[ \t]*\r?\n\1[ \t]*$/);
    if (emptyM) {
      return { fenced: true, lang: (emptyM[2] || "").trim(), body: "" };
    }
    return { fenced: false, lang: "", body: raw };
  }

  const FDAI_HL_RULES = {
    iql: [
      [/\s+/y, ""],
      [/(?:#|\/\/|--)[^\n]*/y, "com"],
      [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w.]*/y, (m) => {
        const w = m[0].toLowerCase();
        if (FDAI_IQL_KW.has(w)) return "kw";
        if (w === "asc" || w === "desc") return "dir";
        if (w === "true" || w === "false" || w === "null") return "bool";
        return "field";
      }],
      [/\d+(?:\.\d+)?/y, "num"],
      [/\|/y, "pipe"],
      [/==|!=|>=|<=|=~|!~|~|>|<|=/y, "op"],
      [/[(),*]/y, "punct"],
    ],
    sql: [
      [/\s+/y, ""],
      [/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/'(?:[^']|'')*'?/y, "str"],
      [/"(?:[^"]|"")*"?/y, "ident"],
      [/[A-Za-z_][\w$]*/y, (m, text, pos) => {
        const up = m[0].toUpperCase();
        if (FDAI_SQL_LIT.has(up)) return "bool";
        if (FDAI_SQL_KW.has(up)) return "kw";
        return text[pos + m[0].length] === "(" ? "fn" : "ident";
      }],
      [/\d+(?:\.\d+)?/y, "num"],
      [/->>|->|::|<>|!=|>=|<=|\|\||[=<>+\-*\/%]/y, "op"],
      [/[(),.;]/y, "punct"],
    ],
    json: [
      [/\s+/y, ""],
      [/"(?:[^"\\\n]|\\.)*"?/y, (m, text, pos) => (/^\s*:/.test(text.slice(pos + m[0].length, pos + m[0].length + 16)) ? "key" : "str")],
      [/-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/y, "num"],
      [/(?:true|false|null)\b/y, "bool"],
      [/[{}\[\]:,]/y, "punct"],
    ],
    toml: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"""[\s\S]*?(?:"""|$)|'''[\s\S]*?(?:'''|$)/y, "str"],
      [/"(?:[^"\\\n]|\\.)*"?|'[^'\n]*'?/y, (m, text, pos) =>
        (/^\s*=/.test(text.slice(pos + m[0].length)) ? "key" : "str")],
      [/^\[\[?[^\]\n]+\]\]?/my, "head"],
      [/[A-Za-z0-9_.-]+(?=\s*=)/y, "key"],
      [/(?:true|false)\b/y, "bool"],
      [/[+-]?\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)?/y, "num"],
      [/=/y, "op"],
      [/[{}[\],.]/y, "punct"],
    ],
    bicep: [
      [/\s+/y, ""],
      [/\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/@[A-Za-z_][\w.]*/y, "fn"],
      [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w-]*/y, (m, text, pos) => {
        if (FDAI_BICEP_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        const after = text.slice(pos + m[0].length, pos + m[0].length + 12);
        if (/^\s*:/.test(after)) return "field";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|==|!=|>=|<=|[=?:+\-*]/y, "op"],
      [/[{}\[\](),.:]/y, "punct"],
    ],
    hcl: [
      [/\s+/y, ""],
      [/(?:#|\/\/)[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w-]*/y, (m, text, pos) => {
        if (FDAI_HCL_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        const after = text.slice(pos + m[0].length, pos + m[0].length + 12);
        if (/^\s*=/.test(after)) return "field";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|==|!=|>=|<=|[=?:+\-*]/y, "op"],
      [/[{}\[\](),.:]/y, "punct"],
    ],
    yaml: [
      [/[ \t]+|\n/y, ""],
      [/#[^\n]*/y, "com"],
      [/^(\s*)(-\s+)/my, (m) => [["", m[1]], ["bullet", m[2]]]],
      [/([A-Za-z0-9_.\-/]+)(:)([ \t]|$)/y, (m) => [["key", m[1]], ["punct", m[2]], ["", m[3]]]],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\b(?:true|false|null|yes|no)\b/yi, "bool"],
      [/-?\d+(?:\.\d+)?%?/y, "num"],
      [/[{}\[\],|>]/y, "punct"],
    ],
    bash: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\$\{[^}\n]+\}|\$[A-Za-z_]\w*/y, "field"],
      [/--?[A-Za-z0-9][\w-]*/y, "op"],
      [/\b(?:az|kubectl|helm|terraform|bicep|curl|jq|git|cargo|docker|gh)\b/y, "fn"],
      [/[A-Za-z_][\w-]*/y, (m) => (FDAI_BASH_KW.has(m[0]) ? "kw" : "ident")],
      [/\d+(?:\.\d+)?/y, "num"],
      [/&&|\|\||>>|>|<|\||=/y, "op"],
      [/[();\[\]{}\\]/y, "punct"],
    ],
    rego: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|`[^`\n]*`?/y, "str"],
      [/\b(?:input|data)\b(?=\.|\[|\s|$)/y, "fn"],
      [/[A-Za-z_][\w.]*/y, (m, text, pos) => {
        if (FDAI_REGO_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        if (text[pos + m[0].length] === "(") return "fn";
        return "field";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/:=|==|!=|>=|<=|[=<>+\-*\/]/y, "op"],
      [/[{}\[\](),.;]/y, "punct"],
    ],
    kql: [
      [/\s+/y, ""],
      [/\/\/[^\n]*/y, "com"],
      [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w.-]*/y, (m, text, pos) => {
        const low = m[0].toLowerCase();
        if (low === "true" || low === "false" || low === "null") return "bool";
        if (FDAI_KQL_KW.has(low)) return "kw";
        if (FDAI_KQL_FN.has(low) || text[pos + m[0].length] === "(") return "fn";
        return "field";
      }],
      [/-?\d+(?:\.\d+)?(?:ms|s|m|h|d)?/y, "num"],
      [/\|/y, "pipe"],
      [/==|!=|>=|<=|=~|!~|[=<>+\-*\/]/y, "op"],
      [/[(),.;\[\]{}]/y, "punct"],
    ],
    dockerfile: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\$\{[^}\n]+\}|\$[A-Za-z_]\w*/y, "field"],
      [/--[A-Za-z0-9_-]+(?:=\S+)?/y, "op"],
      [/[A-Za-z_][\w.-]*/y, (m) => (FDAI_DOCKER_KW.has(m[0].toUpperCase()) ? "kw" : "ident")],
      [/\d+(?:\.\d+)?/y, "num"],
      [/[=:\/\\]/y, "punct"],
    ],
    xml: [
      [/\s+/y, ""],
      [/<!--[\s\S]*?(?:-->|$)/y, "com"],
      [/(<\/?)([A-Za-z_][\w:.-]*)/y, (m) => [["punct", m[1]], ["kw", m[2]]]],
      [/\/?>/y, "punct"],
      [/([A-Za-z_][\w:.-]*)(=)/y, (m) => [["field", m[1]], ["op", m[2]]]],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
    ],
    ini: [
      [/[ \t]+|\n/y, ""],
      [/[;#][^\n]*/y, "com"],
      [/^\[[^\]\n]+\]/my, "head"],
      [/([A-Za-z0-9_.-]+)(\s*=\s*)/y, (m) => [["key", m[1]], ["op", m[2]]]],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\b(?:true|false|yes|no|on|off)\b/yi, "bool"],
      [/-?\d+(?:\.\d+)?/y, "num"],
    ],
    code: [
      [/\s+/y, ""],
      [/(?:\/\/|#)[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?|`(?:[^`\\\n]|\\.)*`?/y, "str"],
      [/[A-Za-z_]\w*/y, (m, text, pos) => {
        if (FDAI_CODE_KW.has(m[0])) return "kw";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|->|::|==|!=|>=|<=|&&|\|\||[=<>+\-*\/!&|]/y, "op"],
      [/[{}\[\](),.;:]/y, "punct"],
    ],
  };

  function fdaiTokenizeEmail(text) {
    const out = [];
    const lines = String(text || "").split("\n");
    let inHeaders = true;
    lines.forEach((line, idx) => {
      if (inHeaders && !line.trim()) {
        inHeaders = false;
      } else if (inHeaders) {
        const hm = line.match(/^([A-Za-z][A-Za-z0-9-]{1,28})(:)(\s*)(.*)$/);
        if (hm) {
          out.push(["key", hm[1]]);
          out.push(["punct", hm[2]]);
          if (hm[3]) out.push(["", hm[3]]);
          out.push([hm[1].toLowerCase() === "subject" ? "head" : "str", hm[4]]);
        } else {
          inHeaders = false;
          out.push(["", line]);
        }
      } else {
        const bodyRules = [
          [/\s+/y, ""],
          [/https?:\/\/[^\s)>"']+/y, "path"],
          [/`[^`\n]+`/y, "code"],
          [/\[[^\]\n]{1,40}\]/y, "kw"],
          [/([A-Za-z가-힣0-9_.-]{1,24})(:)(?=\s)/y, (m) => [["field", m[1]], ["punct", m[2]]]],
          [/\d+(?:[.,]\d+)*%?/y, "num"],
          [/[^\s`\[\]:]+/y, ""],
        ];
        fdaiScanTokens(line, bodyRules).forEach((tok) => out.push(tok));
      }
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  function fdaiTokenizeMarkdownCode(text) {
    const out = [];
    const lines = String(text || "").split("\n");
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      const fenceOpen = line.match(/^(\s*)(```|~~~)([A-Za-z0-9_+.-]*)[ \t]*$/);
      if (fenceOpen) {
        const fence = fenceOpen[2];
        const fenceLang = fenceOpen[3] || "";
        out.push(["kw", line]);
        if (i < lines.length - 1) out.push(["", "\n"]);
        const buf = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith(fence)) {
          buf.push(lines[i]);
          i += 1;
        }
        if (buf.length > 0) {
          const innerSrc = buf.join("\n");
          const resolved = fdaiResolveCodeLang(fenceLang, innerSrc);
          const innerToks = resolved.key !== "markdown" ? fdaiTokenizeByLang(innerSrc, resolved.key) : null;
          if (innerToks && innerToks.length) {
            innerToks.forEach((tok) => out.push(tok));
          } else {
            out.push(["", innerSrc]);
          }
          if (i < lines.length) out.push(["", "\n"]);
        }
        if (i < lines.length) {
          out.push(["kw", lines[i]]);
          if (i < lines.length - 1) out.push(["", "\n"]);
          i += 1;
        }
        continue;
      }

      let m;
      if ((m = line.match(/^(\s*)(#{1,6}\s+.*)$/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["head", m[2]]);
      } else if ((m = line.match(/^(\s*)(>\s?)(.*)$/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["op", m[2]]);
        out.push(["com", m[3]]);
      } else if (/^\s*\|.+\|\s*$/.test(line)) {
        const tblRules = [
          [/\s+/y, ""],
          [/\|/y, "punct"],
          [/`[^`\n]+`/y, "code"],
          [/\*\*[^*\n]+\*\*/y, "key"],
          [/:?-{3,}:?/y, "op"],
          [/[^\s|`*]+/y, ""],
        ];
        fdaiScanTokens(line, tblRules).forEach((tok) => out.push(tok));
      } else {
        let rest = line;
        if ((m = rest.match(/^(\s*)([-*•]|\d{1,2}[.)])(\s+)/))) {
          if (m[1]) out.push(["", m[1]]);
          out.push(["bullet", m[2]]);
          out.push(["", m[3]]);
          rest = rest.slice(m[0].length);
        }
        const mdInline = [
          [/\s+/y, ""],
          [/\[[ xX]\]/y, "kw"],
          [/`[^`\n]+`/y, "code"],
          [/\*\*[^*\n]+\*\*/y, "key"],
          [/~~[^~\n]+~~/y, "com"],
          [/\[[^\]\n]+\]\([^)\n]+\)/y, "path"],
          [/[^\s`*\[\~]+/y, ""],
        ];
        fdaiScanTokens(rest, mdInline).forEach((tok) => out.push(tok));
      }
      if (i < lines.length - 1) out.push(["", "\n"]);
      i += 1;
    }
    return out;
  }

  function fdaiTokenizeDiff(text) {
    const out = [];
    const lines = text.split("\n");
    lines.forEach((line, idx) => {
      if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("@@")) out.push(["head", line]);
      else if (line.startsWith("+")) out.push(["add", line]);
      else if (line.startsWith("-")) out.push(["del", line]);
      else out.push(["", line]);
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  function fdaiTokenizePrompt(text) {
    const notMidWord = (type) => (m, src, pos) => (pos > 0 && FDAI_HL_WORD.test(src[pos - 1]) ? null : type);
    const inlineRules = [
      [/\s+/y, ""],
      [/`[^`\n]+`/y, "code"],
      [/\[\d{1,3}\]/y, "num"],
      [/"[^"\n]{1,160}"|'[^'\n]{1,160}'/y, notMidWord("str")],
      [/([A-Za-z_][\w.\-]*)(=)([^\s,;)\]]*)/y, (m) => [["key", m[1]], ["op", m[2]], ["val", m[3]]]],
      [/\/[A-Za-z][\w.\-]*(?:\/[\w.\-{}:]+)*\/?/y, notMidWord("path")],
      [/[A-Za-z][A-Za-z0-9]*(?:[_.][A-Za-z0-9]+)+/y, "code"],
      [/\d+(?:[.,]\d+)*%?/y, "num"],
      [/[A-Za-z0-9_\uAC00-\uD7A3]+/y, ""],
    ];
    const out = [];
    const lines = text.split("\n");
    lines.forEach((line, idx) => {
      let rest = line;
      let m = rest.match(/^(\s*)(\[(?!\d+\])[^\]\n]{1,80}\])/);
      if (m) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["head", m[2]]);
        rest = rest.slice(m[0].length);
      } else if ((m = rest.match(/^(\s*)(#{1,6}\s.*)$/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["head", m[2]]);
        rest = "";
      } else if ((m = rest.match(/^(\s*)([-*\u2022]|\d{1,2}[.)])(\s+)/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["bullet", m[2]]);
        out.push(["", m[3]]);
        rest = rest.slice(m[0].length);
      }
      if (rest) {
        const lead = rest.match(/^([^\s:=\[`'"\/][^:=\n]{0,27}):(?=\s|$)/);
        if (lead) {
          out.push(["key", lead[1]]);
          out.push(["punct", ":"]);
          rest = rest.slice(lead[0].length);
        }
        fdaiScanTokens(rest, inlineRules).forEach((tok) => out.push(tok));
      }
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  function fdaiResolveCodeLang(hint, text) {
    const unwrapped = fdaiUnwrapCodeFence(text);
    const h = String(hint || unwrapped.lang || "").trim().toLowerCase();
    if (h === "iql") return { key: "iql", label: "IQL" };
    if (h === "kql") return { key: "kql", label: "KQL" };
    if (/^(sql|psql|pgsql|postgres|postgresql)$/.test(h)) return { key: "sql", label: "SQL" };
    if (/^(json|jsonc|json5)$/.test(h)) return { key: "json", label: "JSON" };
    if (/^(toml|cargo)$/.test(h)) return { key: "toml", label: "TOML" };
    if (h === "prompt") return { key: "prompt", label: "PROMPT" };
    if (h === "log" || h === "logs") return { key: "prompt", label: "LOG" };
    if (h === "email" || h === "eml" || h === "mail") return { key: "email", label: "EMAIL" };
    if (/^(md|markdown)$/.test(h)) return { key: "markdown", label: "MARKDOWN" };
    if (h === "bicep") return { key: "bicep", label: "BICEP" };
    if (/^(tf|hcl|terraform|tfvars)$/.test(h)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(yml|yaml)$/.test(h)) return { key: "yaml", label: "YAML" };
    if (/^(sh|bash|zsh|shell|cli|az)$/.test(h)) return { key: "bash", label: "BASH" };
    if (h === "rego") return { key: "rego", label: "REGO" };
    if (h === "diff" || h === "patch") return { key: "diff", label: "DIFF" };
    if (/^(rs|rust)$/.test(h)) return { key: "rust", label: "RUST" };
    if (/^(js|ts|jsx|tsx|javascript|typescript)$/.test(h)) return { key: "js", label: h.toUpperCase() };
    if (/^(py|python)$/.test(h)) return { key: "py", label: "PYTHON" };
    if (/^(dockerfile|docker)$/.test(h)) return { key: "dockerfile", label: "DOCKERFILE" };
    if (/^(xml|html|svg)$/.test(h)) return { key: "xml", label: h.toUpperCase() };
    if (/^(ini|env|dotenv|conf|cfg)$/.test(h)) return { key: "ini", label: h.toUpperCase() };
    if (h && h !== "code" && h !== "text" && h !== "txt" && h !== "plain") {
      return { key: "plain", label: h.slice(0, 14).toUpperCase() };
    }
    const head = String(unwrapped.body || "").trimStart().slice(0, 4000);
    const body = head.replace(/^(?:\s*(?:#(?!#)|\/\/)[^\n]*(?:\n|$))+/u, "").trimStart();
    const probe = body || head;
    const looksMdHeader = /^#{2,4}\s+\S/m.test(head);
    if (/^(?:\+\+\+|---|@@\s)/m.test(head)) return { key: "diff", label: "DIFF" };
    if (/^(?:Subject|From|To|Date):\s+\S/m.test(head) && /^(?:Subject|From|To):/m.test(head.split("\n")[0] || "")) return { key: "email", label: "EMAIL" };
    if (/^[{\[]/.test(probe) && /"\s*:|^\[\s*[\[{"\d\]]/.test(probe)) return { key: "json", label: "JSON" };
    if (/^\s*#\s*METADATA\b/m.test(head) && (/^\s*package\s+[a-z0-9_.]+/m.test(head) || /^\s*import\s+rego\.v1\b/m.test(head))) return { key: "rego", label: "REGO" };
    if (/^\s*package\s+[a-z0-9_.]+/m.test(head) && (/\b(?:allow|deny|violation|findings?|default|import\s+rego\.v1|contains|if)\b/.test(head) || /:=/m.test(probe))) return { key: "rego", label: "REGO" };
    if (/^\s*(?:resource|param|targetScope)\s+[A-Za-z_][\w]*\s+'/m.test(probe)) return { key: "bicep", label: "BICEP" };
    if (/^\s*(?:resource|data|variable|terraform|provider|module)\s+"[^"]+"/m.test(probe)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(?:select|with|explain)\b/i.test(probe)) return { key: "sql", label: "SQL" };
    if (/^\s*(?:\$\w+\s*=\s*)?(?:Get|Set|New|Add|Remove|Connect|Invoke|Grant|Update)-[A-Z]\w+/m.test(probe)) return { key: "bash", label: "POWERSHELL" };
    if (/\|\s*(?:where|summarize|project|extend|order\s+by|top|take)\b/i.test(probe)) return { key: "kql", label: "KQL" };
    if (/(?:^|\n)\s*(?:\$\s+)?(?:az|kubectl|helm|terraform|curl|gh|cargo)\s+/m.test(probe)) return { key: "bash", label: "BASH" };
    if (/^\s*FROM\s+\S+/m.test(probe) && /^\s*(?:RUN|WORKDIR|COPY|CMD|ENTRYPOINT)\s+/m.test(probe)) return { key: "dockerfile", label: "DOCKERFILE" };
    if (/^\s*<\?xml\b|^\s*<[A-Za-z][\w:-]*[\s>]/.test(probe)) return { key: "xml", label: "XML" };
    if (!looksMdHeader && (/(==|!=)\s*['"\w]|\|\s*sort\b/.test(probe))) return { key: "iql", label: "IQL" };
    if (!looksMdHeader && !/^\s*[-*•]\s+\*\*/m.test(head) && /^[A-Za-z0-9_.-]+:\s*(?:\S|\n\s+)/m.test(probe) && !/[{};]/.test(probe.slice(0, 220))) return { key: "yaml", label: "YAML" };
    if (/^\s*(?:pub\s+)?(?:fn|struct|enum|impl)\b/m.test(probe)) return { key: "rust", label: "RUST" };
    if (/(?:^|\n)\s*[A-Za-z_][\w.-]*=\S+/.test(probe) || /^(?:NAME\s+READY|namespace\/|serviceaccount\/|Success!)/m.test(probe)) return { key: "prompt", label: "LOG" };
    return { key: "plain", label: "CODE" };
  }

  function fdaiTokenizeByLang(text, langKey) {
    if (langKey === "diff") return fdaiTokenizeDiff(text);
    if (langKey === "prompt") return fdaiTokenizePrompt(text);
    if (langKey === "email") return fdaiTokenizeEmail(text);
    if (langKey === "markdown") return fdaiTokenizeMarkdownCode(text);
    if (langKey === "rust" || langKey === "js" || langKey === "py") return fdaiScanTokens(text, FDAI_HL_RULES.code);
    const rules = FDAI_HL_RULES[langKey];
    if (!rules) return null;
    return fdaiScanTokens(text, rules);
  }

  function fdaiAppendTokensToFrag(tokens, targetFrag) {
    let plain = "";
    const flush = () => {
      if (!plain) return;
      targetFrag.appendChild(document.createTextNode(plain));
      plain = "";
    };
    tokens.forEach((tok) => {
      if (!tok[0]) {
        plain += tok[1];
        return;
      }
      flush();
      const span = document.createElement("span");
      span.className = `hl-${tok[0]}`;
      span.textContent = tok[1];
      targetFrag.appendChild(span);
    });
    flush();
  }

  function fdaiPaintCodeLines(codeEl, src, tokens, showLineNumbers) {
    if (!showLineNumbers) {
      if (!tokens) {
        codeEl.textContent = src;
        return;
      }
      const frag = document.createDocumentFragment();
      fdaiAppendTokensToFrag(tokens, frag);
      codeEl.replaceChildren(frag);
      return;
    }
    const lineBuckets = [[]];
    const pushPart = (type, val) => {
      if (!val) return;
      const parts = val.split("\n");
      parts.forEach((seg, i) => {
        if (i > 0) lineBuckets.push([]);
        if (seg) lineBuckets[lineBuckets.length - 1].push([type, seg]);
      });
    };
    if (tokens) {
      tokens.forEach((tok) => pushPart(tok[0], tok[1]));
    } else {
      pushPart("", src);
    }
    const frag = document.createDocumentFragment();
    lineBuckets.forEach((lineTokens, idx) => {
      const lineSpan = document.createElement("span");
      lineSpan.className = "cs-code-line";
      lineSpan.setAttribute("data-ln", String(idx + 1));
      if (lineTokens.length === 1 && (lineTokens[0][0] === "add" || lineTokens[0][0] === "del")) {
        lineSpan.classList.add(lineTokens[0][0] === "add" ? "is-add" : "is-del");
      }
      if (lineTokens.length > 0) {
        fdaiAppendTokensToFrag(lineTokens, lineSpan);
      }
      frag.appendChild(lineSpan);
      if (idx < lineBuckets.length - 1) {
        frag.appendChild(document.createTextNode("\n"));
      }
    });
    codeEl.replaceChildren(frag);
  }

  function fdaiPaintHighlight(codeEl, text, langHint, opts) {
    if (!codeEl) return { key: "plain", label: "CODE" };
    const o = opts && typeof opts === "object" ? opts : {};
    const unwrapped = fdaiUnwrapCodeFence(text);
    const src = unwrapped.fenced ? unwrapped.body : String(text ?? "");
    const resolved = fdaiResolveCodeLang(langHint || unwrapped.lang, src);
    const lineCount = src ? src.split("\n").length : 0;
    const showLineNumbers = Boolean(o.lineNumbers);
    if (src.length > FDAI_HL_MAX_CHARS) {
      fdaiPaintCodeLines(codeEl, src, null, showLineNumbers);
      return resolved;
    }
    const tokens = fdaiTokenizeByLang(src, resolved.key);
    fdaiPaintCodeLines(codeEl, src, tokens, showLineNumbers);
    return Object.assign({}, resolved, { lineCount, unwrapped: unwrapped.fenced });
  }

  function fdaiBuildCodeFootBar(pre, lineCount, initialWrapped) {
    const foot = document.createElement("div");
    foot.className = "cs-code-foot";

    const info = document.createElement("span");
    info.className = "cs-code-foot-meta";
    const renderInfo = (wrapped) => {
      const modeLbl = wrapped
        ? fdaiHlT("자동 줄바꿈", "Soft wrap")
        : fdaiHlT("가로 스크롤", "Horizontal scroll");
      info.textContent = lineCount > 1
        ? `${fdaiHlT(`${lineCount}줄`, `${lineCount} lines`)} · ${modeLbl}`
        : modeLbl;
    };
    renderInfo(Boolean(initialWrapped));

    const wrapBtn = document.createElement("button");
    wrapBtn.type = "button";
    wrapBtn.className = `cs-btn cs-btn-sm cs-code-action${initialWrapped ? " is-active" : ""}`;
    wrapBtn.setAttribute("aria-pressed", String(Boolean(initialWrapped)));
    wrapBtn.textContent = fdaiHlT("줄바꿈", "Wrap");
    wrapBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const next = pre.classList.toggle("is-wrapped");
      wrapBtn.classList.toggle("is-active", next);
      wrapBtn.setAttribute("aria-pressed", String(next));
      renderInfo(next);
    });

    foot.append(info, wrapBtn);
    return foot;
  }

  // The translator skips code. A block of `key: value` lines that the console itself wrote sets
  // `prose: true`, so its Korean values are translated line by line and painted again on a switch.
  const fdaiProsePainters = new WeakMap();

  function fdaiTranslateProse(src) {
    const t = window.fdaiV1I18n?.t;
    if (typeof t !== "function") return src;
    return src.split("\n").map((line) => {
      const quoted = line.match(/^(\s*[\w.-]+: ")(.*)(")$/);
      return quoted ? quoted[1] + t(quoted[2]) + quoted[3] : t(line);
    }).join("\n");
  }

  function fdaiRepaintProse() {
    document.querySelectorAll("code[data-code-prose]").forEach((code) => fdaiProsePainters.get(code)?.());
  }
  window.addEventListener?.("fdai:locale-change", fdaiRepaintProse);
  window.addEventListener?.("fdai:i18n-ready", fdaiRepaintProse);

  function fdaiCreateCodeBlock(text, langHint, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const unwrapped = fdaiUnwrapCodeFence(text);
    const src = unwrapped.fenced ? unwrapped.body : String(text ?? "");
    const effectiveHint = String(langHint || unwrapped.lang || "");
    const resolved = fdaiResolveCodeLang(effectiveHint, src);
    const lineCount = src ? src.split("\n").length : 0;
    const showLineNumbers = o.lineNumbers === true || (o.lineNumbers !== false && lineCount >= 3);

    const wrap = document.createElement("div");
    wrap.className = `cs-code-block${o.compact ? " is-compact" : ""}`;
    wrap.setAttribute("data-lang", resolved.key);

    const head = document.createElement("div");
    head.className = "cs-code-head";
    const left = document.createElement("div");
    left.className = "cs-code-head-left";

    const badge = document.createElement("span");
    badge.className = "ed-lang";
    badge.setAttribute("data-lang", resolved.key);
    badge.textContent = resolved.label;
    left.appendChild(badge);

    if (o.title) {
      const title = document.createElement("span");
      title.className = "cs-code-title";
      title.textContent = String(o.title);
      left.appendChild(title);
    }

    const showFoot = o.wrapToggle !== false && (src.length > 64 || lineCount > 1);
    if (!showFoot && lineCount > 1 && o.showLineCount !== false) {
      const meta = document.createElement("span");
      meta.className = "cs-code-meta";
      meta.textContent = fdaiHlT(`${lineCount}줄`, `${lineCount} lines`);
      left.appendChild(meta);
    }
    head.appendChild(left);

    const actions = document.createElement("div");
    actions.className = "cs-code-head-actions";

    const initialWrapped = o.wrap !== false;
    const pre = document.createElement("pre");
    pre.className = `cs-code-pre ed-hl${showLineNumbers ? " has-lines" : ""}${initialWrapped ? " is-wrapped" : ""}`;
    pre.setAttribute("data-lang", resolved.key);
    if (o.preId) pre.id = String(o.preId);
    if (o.maxHeight) pre.style.maxHeight = String(o.maxHeight);

    if (o.copyable !== false) {
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "cs-btn cs-btn-sm cs-code-copy";
      const lblCopy = fdaiHlT("복사", "Copy");
      const lblCopied = fdaiHlT("복사됨 ✓", "Copied ✓");
      const lblFailed = fdaiHlT("복사 실패", "Copy failed");
      copyBtn.textContent = lblCopy;
      copyBtn.setAttribute("aria-label", `${o.title || resolved.label} 복사`);
      copyBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(src);
          }
          copyBtn.textContent = lblCopied;
          window.setTimeout(() => { copyBtn.textContent = lblCopy; }, 1400);
        } catch (_e) {
          copyBtn.textContent = lblFailed;
          window.setTimeout(() => { copyBtn.textContent = lblCopy; }, 1400);
        }
      });
      actions.appendChild(copyBtn);
    }

    if (actions.childNodes.length > 0) head.appendChild(actions);

    const code = document.createElement("code");
    const paint = () => fdaiPaintHighlight(code, o.prose ? fdaiTranslateProse(src) : src, resolved.key, { lineNumbers: showLineNumbers });
    if (o.prose) {
      code.setAttribute("data-code-prose", "");
      fdaiProsePainters.set(code, paint);
    }
    paint();
    pre.appendChild(code);

    wrap.append(head, pre);
    if (showFoot) {
      wrap.appendChild(fdaiBuildCodeFootBar(pre, lineCount, initialWrapped));
    }
    return wrap;
  }

  const FDAI_SHARED_ROUTE_LABELS = {
    "/overview/dashboard": ["대시보드", "Dashboard"],
    "/overview/resources": ["리소스 현황", "Resources"],
    "/overview/operating-outcomes": ["운영 성과", "Operating Outcomes"],
    "/overview/control-assurance": ["안전 통제", "Control Assurance"],
    "/overview/verticals": ["영역별 현황", "Verticals"],
    "/overview/cost-governance": ["비용 거버넌스", "Cost Governance"],
    "/overview/llm-cost": ["AI 모델 비용", "LLM Cost"],
    "/operations/live": ["실시간 모니터링", "Live Monitor"],
    "/operations/gpu": ["GPU 현황", "GPU Status"],
    "/operations/change-history": ["변경 기록", "Change history"],
    "/operations/incidents": ["인시던트", "Incidents"],
    "/operations/code-security": ["코드 보안", "Code Security"],
    "/operations/vulnerability-risk": ["취약점 · 노출 위험", "Vulnerability & Risk"],
    "/operations/configuration-baselines": ["기준 설정", "Config Baselines"],
    "/operations/hil-queue": ["승인 대기열", "Approval Queue"],
    "/operations/alert-quality": ["경보 품질", "Alert Quality"],
    "/operations/detection-readiness": ["탐지 준비도", "Detection Readiness"],
    "/operations/workflow-apps": ["자동화 실행", "Automation runs"],
    "/operations/processes": ["실행 중인 작업", "Running work"],
    "/operations/scheduler-runs": ["정기 작업 이력", "Regular jobs"],
    "/operations/background-tasks": ["백그라운드 작업", "Background Tasks"],
    "/operations/change-requests": ["변경 요청", "Change Requests"],
    "/operations/change-calendar": ["변경 일정", "Change Calendar"],
    "/agents": ["에이전트 목록", "Agents"],
    "/agents/agents": ["에이전트 목록", "Agents"],
    "/agents/pantheon": ["에이전트 편대", "Agent Pantheon"],
    "/agents/handover": ["교대 핸드오버", "Shift Handover"],
    "/agents/agent-activity": ["에이전트 활동", "Agent Activity"],
    "/agents/skills": ["도구 카탈로그", "Skills"],
    "/agents/capabilities": ["지원 기능 목록", "Capabilities"],
    "/governance/rules": ["운영 규칙", "Governance Rules"],
    "/governance/trust-routing": ["신뢰 라우팅", "Trust Routing"],
    "/governance/ontology": ["거버넌스 온톨로지", "Governance Ontology"],
    "/governance/scope": ["관측 범위 · 동기화", "Scope & Sync"],
    "/governance/architecture": ["아키텍처 토폴로지", "Architecture"],
    "/governance/blast-radius": ["영향 범위", "Blast Radius"],
    "/governance/promotion-gates": ["실제 적용 조건", "Promotion Gates"],
    "/governance/change-policies": ["변경 정책", "Change Policies"],
    "/governance/workflow-builder": ["자동화 편집기", "Automation editor"],
    "/governance/automation-blueprints": ["자동화 템플릿", "Automation Blueprints"],
    "/governance/knowledge": ["지식 베이스", "Knowledge Base"],
    "/governance/documents": ["거버넌스 문서", "Documents"],
    "/evidence/audit": ["운영 이력", "Audit Trail"],
    "/evidence/trace": ["분산 추적", "Distributed Trace"],
    "/evidence/rca": ["원인 분석", "Root Cause Analysis"],
    "/evidence/browser-evidence": ["수집 증적", "Browser Evidence"],
    "/evidence/conversation-search": ["대화 검색", "Conversation Search"],
    "/evidence/reports": ["증적 보고서", "Reports"],
    "/labs": ["실험실", "Labs"],
    "/labs/aks-commerce": ["AKS 커머스", "AKS Commerce"],
    "/labs/assurance-twin": ["보증 트윈", "Assurance Twin"],
    "/labs/forecast-learning": ["예측 학습", "Forecast Learning"],
    "/labs/conversation-assurance": ["대화 검증", "Conversation Assurance"],
    "/labs/agent-gateway": ["에이전트 게이트웨이", "Agent Gateway"],
    "/settings/general": ["일반 설정", "General Settings"],
    "/settings/environment": ["환경 설정", "Environment"],
    "/settings/provision": ["프로비저닝 설정", "Provisioning"],
    "/settings/models": ["모델 설정", "Model Settings"],
    "/settings/runtime": ["런타임 설정", "Runtime Settings"],
    "/settings/iam": ["권한 설정", "IAM Settings"],
    "/settings/integrations": ["연동 설정", "Integrations"],
    "/settings/diagnostics": ["진단 설정", "Diagnostics"],
    "/settings/memory": ["메모리 설정", "Memory Settings"],
    "/chat": ["AI 채팅", "AI Chat"],
  };
  const FDAI_SHARED_ROUTE_DOMAINS = new Set([
    "overview", "operations", "agents", "governance", "evidence", "labs", "settings", "chat",
  ]);

  function fdaiParseConsoleRoute(raw) {
    const clean = String(raw || "").trim();
    if (!clean.startsWith("/") || /^\/[\t\r\n]*[\\/]/.test(clean) || clean.includes("..")) return null;
    const qIdx = clean.indexOf("?");
    const pathPart = qIdx >= 0 ? clean.slice(0, qIdx) : clean;
    const queryPart = qIdx >= 0 ? clean.slice(qIdx + 1) : "";
    const segs = pathPart.split("/").filter(Boolean);
    if (segs.length < 1 || segs.length > 2) return null;
    if (!FDAI_SHARED_ROUTE_DOMAINS.has(segs[0])) return null;
    if (segs.length === 2 && !/^[a-z0-9-]+$/.test(segs[1])) return null;
    if (queryPart && !/^[a-zA-Z0-9_=&%.-]+$/.test(queryPart)) return null;
    const basePath = "/" + segs.join("/");
    const pair = FDAI_SHARED_ROUTE_LABELS[basePath];
    const isEn = window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function" && window.fdaiV1I18n.getLang() === "en";
    const label = pair ? (isEn ? pair[1] : pair[0]) : segs.join(" · ");
    return { href: clean, label, ko: pair ? pair[0] : "", en: pair ? pair[1] : "" };
  }

  function fdaiCreateConsoleRouteButton(href, label) {
    const a = document.createElement("a");
    a.className = "chat-route-btn";
    a.href = href;
    a.setAttribute("data-action-surface", "navigate");
    const txt = document.createElement("span");
    txt.textContent = label;
    const arr = document.createElement("span");
    arr.className = "chat-route-btn-arrow";
    arr.setAttribute("aria-hidden", "true");
    arr.textContent = "→";
    a.append(txt, arr);
    return a;
  }

  function fdaiTrimDuplicateRouteLabel(precedingText, routeInfo) {
    if (!precedingText || !routeInfo) return precedingText;
    const cands = [
      routeInfo.label,
      routeInfo.ko,
      routeInfo.en,
      routeInfo.ko === "거버넌스 온톨로지" ? "온톨로지" : "",
      routeInfo.ko === "실제 적용 조건" ? "거버넌스 실제 적용 조건" : "",
      routeInfo.ko === "관측 범위 · 동기화" ? "거버넌스 스코프" : "",
      routeInfo.ko === "연동 설정" ? "설정" : "",
    ].filter(Boolean);
    const rtrimmed = precedingText.replace(/\s+$/, "");
    for (const c of cands) {
      if (rtrimmed.endsWith(c)) return rtrimmed.slice(0, rtrimmed.length - c.length);
    }
    return precedingText;
  }

  function fdaiScanBareRouteAt(src, pos) {
    if (src[pos] !== "/") return null;
    if (pos > 0 && /[A-Za-z0-9_.:/]/.test(src[pos - 1])) return null;
    let end = pos + 1;
    while (end < src.length && /[a-zA-Z0-9_/?=&%.-]/.test(src[end])) {
      end += 1;
    }
    while (end > pos + 1 && /[.,;:!?]/.test(src[end - 1])) {
      end -= 1;
    }
    const candidate = src.slice(pos, end);
    if (!candidate.includes("/", 1) && candidate !== "/chat") return null;
    const info = fdaiParseConsoleRoute(candidate);
    return info ? { info, end } : null;
  }

  function fdaiAppendPlainTextWithRouteButtons(parent, rawChunk) {
    const src = String(rawChunk || "");
    const n = src.length;
    let pos = 0;
    let textStart = 0;
    const flush = (endIdx, trimInfo) => {
      if (endIdx <= textStart) return;
      let piece = src.slice(textStart, endIdx);
      if (trimInfo) piece = fdaiTrimDuplicateRouteLabel(piece, trimInfo);
      if (piece) parent.appendChild(document.createTextNode(piece));
    };
    while (pos < n) {
      const ch = src[pos];
      if (ch === "(") {
        const closeP = src.indexOf(")", pos + 1);
        if (closeP > pos + 2 && closeP - pos <= 96) {
          let inner = src.slice(pos + 1, closeP).trim();
          if (inner.startsWith("`") && inner.endsWith("`")) inner = inner.slice(1, -1).trim();
          const info = fdaiParseConsoleRoute(inner);
          if (info) {
            flush(pos, info);
            parent.appendChild(fdaiCreateConsoleRouteButton(info.href, info.label));
            pos = closeP + 1;
            textStart = pos;
            continue;
          }
        }
      }
      if (ch === "/") {
        const bare = fdaiScanBareRouteAt(src, pos);
        if (bare) {
          flush(pos, bare.info);
          parent.appendChild(fdaiCreateConsoleRouteButton(bare.info.href, bare.info.label));
          pos = bare.end;
          textStart = pos;
          continue;
        }
      }
      pos += 1;
    }
    flush(n, null);
  }

  function fdaiUpgradeElementConsoleRoutes(rootEl) {
    if (!(rootEl instanceof Element)) return;
    const skipTags = new Set(["A", "BUTTON", "PRE", "SCRIPT", "STYLE", "TEXTAREA", "INPUT"]);
    const walker = document.createTreeWalker(rootEl, NodeFilter.SHOW_TEXT);
    const textNodes = [];
    let cur = walker.nextNode();
    while (cur) {
      const p = cur.parentElement;
      if (p && !skipTags.has(p.tagName) && !p.closest("a, button, pre")) {
        const val = cur.nodeValue || "";
        if (val.includes("/")) textNodes.push(cur);
      }
      cur = walker.nextNode();
    }
    for (const tn of textNodes) {
      const val = tn.nodeValue || "";
      const testFrag = document.createDocumentFragment();
      fdaiAppendPlainTextWithRouteButtons(testFrag, val);
      if (testFrag.querySelector("a.chat-route-btn")) {
        tn.parentNode.replaceChild(testFrag, tn);
      }
    }
    rootEl.querySelectorAll("code.cs-inline-code, code.chat-inline-code, code.inline-code").forEach((codeEl) => {
      if (codeEl.closest("pre, a, button")) return;
      const info = fdaiParseConsoleRoute(codeEl.textContent || "");
      if (info) {
        codeEl.replaceWith(fdaiCreateConsoleRouteButton(info.href, info.label));
      }
    });
  }

  window.fdaiConsoleRouteButtons = {
    parse: fdaiParseConsoleRoute,
    createButton: fdaiCreateConsoleRouteButton,
    appendTextWithRoutes: fdaiAppendPlainTextWithRouteButtons,
    upgradeElement: fdaiUpgradeElementConsoleRoutes,
  };

  function fdaiRenderInlineMarkdown(targetEl, rawText) {
    if (!(targetEl instanceof Element)) return;
    const text = String(rawText ?? "");
    const frag = document.createDocumentFragment();
    const re = /(`[^`\n]+`|\*\*[^*\n]+\*\*|~~[^~\n]+~~|\*(?!\s)[^*\n]+?(?<!\s)\*|\[[^\]\n]+\]\((?:https?:\/\/|\/)[^)\s]+\))/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) {
        fdaiAppendPlainTextWithRouteButtons(frag, text.slice(last, m.index));
      }
      const tok = m[0];
      if (tok.startsWith("`") && tok.endsWith("`")) {
        const inner = tok.slice(1, -1);
        const routeInfo = fdaiParseConsoleRoute(inner);
        if (routeInfo) {
          frag.appendChild(fdaiCreateConsoleRouteButton(routeInfo.href, routeInfo.label));
        } else {
          const code = document.createElement("code");
          code.className = "cs-inline-code";
          code.textContent = inner;
          frag.appendChild(code);
        }
      } else if (tok.startsWith("**") && tok.endsWith("**")) {
        const strong = document.createElement("strong");
        strong.className = "cs-md-strong";
        fdaiRenderInlineMarkdown(strong, tok.slice(2, -2));
        frag.appendChild(strong);
      } else if (tok.startsWith("~~") && tok.endsWith("~~")) {
        const del = document.createElement("del");
        del.className = "cs-md-del";
        fdaiRenderInlineMarkdown(del, tok.slice(2, -2));
        frag.appendChild(del);
      } else if (tok.startsWith("*") && tok.endsWith("*") && tok.length > 2) {
        const em = document.createElement("em");
        em.className = "cs-md-em";
        fdaiRenderInlineMarkdown(em, tok.slice(1, -1));
        frag.appendChild(em);
      } else {
        const lm = tok.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
        if (lm) {
          const routeInfo = fdaiParseConsoleRoute(lm[2]);
          if (routeInfo) {
            frag.appendChild(fdaiCreateConsoleRouteButton(routeInfo.href, lm[1].trim() || routeInfo.label));
          } else {
            const a = document.createElement("a");
            a.className = "cs-md-link";
            a.href = lm[2];
            if (/^https?:\/\//i.test(lm[2])) {
              a.target = "_blank";
              a.rel = "noopener noreferrer";
            }
            a.textContent = lm[1];
            frag.appendChild(a);
          }
        } else {
          fdaiAppendPlainTextWithRouteButtons(frag, tok);
        }
      }
      last = m.index + tok.length;
    }
    if (last < text.length) {
      fdaiAppendPlainTextWithRouteButtons(frag, text.slice(last));
    }
    targetEl.replaceChildren(frag);
  }

  function fdaiPopulateListItem(li, text) {
    const taskM = text.match(/^\[( |x|X)\]\s+(.*)$/);
    if (taskM) {
      const checked = taskM[1].toLowerCase() === "x";
      const box = document.createElement("span");
      box.className = `cs-md-check${checked ? " is-checked" : ""}`;
      box.setAttribute("aria-label", checked ? fdaiHlT("완료됨", "Checked") : fdaiHlT("미완료", "Unchecked"));
      box.textContent = checked ? "✓" : "";
      const body = document.createElement("span");
      fdaiRenderInlineMarkdown(body, taskM[2]);
      li.classList.add("is-task");
      li.append(box, body);
      return;
    }
    const body = document.createElement("span");
    fdaiRenderInlineMarkdown(body, text);
    li.appendChild(body);
  }

  function fdaiParseTableCells(rowLine) {
    let s = String(rowLine || "").trim();
    if (s.startsWith("|")) s = s.slice(1);
    if (s.endsWith("|")) s = s.slice(0, -1);
    return s.split("|").map((cell) => cell.trim());
  }

  function fdaiRenderMarkdownSnippet(rawText, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(rawText ?? "").replace(/\r\n?/g, "\n").trim();
    const doc = document.createElement("div");
    doc.className = `cs-md-doc${o.compact ? " is-compact" : ""}`;
    if (o.maxHeight) doc.style.maxHeight = String(o.maxHeight);
    if (!src) return doc;

    const lines = src.split("\n");
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      const trim = line.trim();
      if (!trim) { i += 1; continue; }

      const fenceOpen = trim.match(/^(```|~~~)([A-Za-z0-9_+.-]*)[ \t]*$/);
      if (fenceOpen) {
        const fence = fenceOpen[1];
        const fenceLang = fenceOpen[2] || "";
        const buf = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith(fence)) {
          buf.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        const codeBlock = fdaiCreateCodeBlock(buf.join("\n"), fenceLang, {
          compact: true,
          copyable: o.copyable !== false,
          lineNumbers: o.lineNumbers,
          maxHeight: o.codeMaxHeight || "300px",
        });
        codeBlock.classList.add("is-embedded");
        doc.appendChild(codeBlock);
        continue;
      }

      const hMatch = trim.match(/^(#{1,4})\s+(.+)$/);
      if (hMatch) {
        const lvl = Math.min(4, hMatch[1].length);
        const heading = document.createElement("div");
        heading.className = "cs-md-h";
        heading.setAttribute("role", "heading");
        heading.setAttribute("aria-level", String(Math.min(6, lvl + 2)));
        heading.setAttribute("data-level", String(lvl));
        fdaiRenderInlineMarkdown(heading, hMatch[2].trim());
        doc.appendChild(heading);
        i += 1;
        continue;
      }

      if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(trim)) {
        const hr = document.createElement("hr");
        hr.className = "cs-md-hr";
        doc.appendChild(hr);
        i += 1;
        continue;
      }

      if (
        trim.includes("|") &&
        i + 1 < lines.length &&
        /^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?\s*$/.test(lines[i + 1])
      ) {
        const headers = fdaiParseTableCells(line);
        i += 2;
        const wrap = document.createElement("div");
        wrap.className = "cs-md-table-wrap";
        const tbl = document.createElement("table");
        tbl.className = "cs-md-table";
        const thead = document.createElement("thead");
        const htr = document.createElement("tr");
        headers.forEach((h) => {
          const th = document.createElement("th");
          fdaiRenderInlineMarkdown(th, h);
          htr.appendChild(th);
        });
        thead.appendChild(htr);
        tbl.appendChild(thead);
        const tbody = document.createElement("tbody");
        while (i < lines.length && lines[i].trim() && lines[i].includes("|")) {
          const cells = fdaiParseTableCells(lines[i]);
          const tr = document.createElement("tr");
          headers.forEach((_h, idx) => {
            const td = document.createElement("td");
            fdaiRenderInlineMarkdown(td, cells[idx] || "");
            tr.appendChild(td);
          });
          tbody.appendChild(tr);
          i += 1;
        }
        tbl.appendChild(tbody);
        wrap.appendChild(tbl);
        doc.appendChild(wrap);
        continue;
      }

      if (trim.startsWith(">")) {
        const qLines = [];
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          qLines.push(lines[i].trim().replace(/^>\s?/, ""));
          i += 1;
        }
        const quote = document.createElement("blockquote");
        quote.className = "cs-md-quote";
        fdaiRenderInlineMarkdown(quote, qLines.join(" "));
        doc.appendChild(quote);
        continue;
      }

      const ulStart = line.match(/^(\s*)([-*•])\s+(.+)$/);
      if (ulStart) {
        const baseIndent = ulStart[1].length;
        const ul = document.createElement("ul");
        ul.className = "cs-md-list";
        let lastLi = null;
        while (i < lines.length) {
          if (!lines[i].trim()) {
            let peek = i + 1;
            while (peek < lines.length && !lines[peek].trim()) peek += 1;
            if (peek < lines.length && /^\s*[-*•]\s+/.test(lines[peek])) {
              i = peek;
              continue;
            }
            break;
          }
          const subM = lines[i].match(/^(\s*)([-*•]|\d{1,2}[.)])\s+(.+)$/);
          if (!subM) break;
          const ind = subM[1].length;
          if (ind > baseIndent && lastLi) {
            let subList = lastLi.querySelector(":scope > ul.cs-md-sublist");
            if (!subList) {
              subList = document.createElement("ul");
              subList.className = "cs-md-sublist";
              lastLi.appendChild(subList);
            }
            const subLi = document.createElement("li");
            fdaiPopulateListItem(subLi, subM[3].trim());
            subList.appendChild(subLi);
          } else if (/^[-*•]$/.test(subM[2])) {
            const li = document.createElement("li");
            fdaiPopulateListItem(li, subM[3].trim());
            ul.appendChild(li);
            lastLi = li;
          } else {
            break;
          }
          i += 1;
        }
        doc.appendChild(ul);
        continue;
      }

      const olStart = line.match(/^(\s*)(\d{1,2})[.)]\s+(.+)$/);
      if (olStart) {
        const baseIndent = olStart[1].length;
        const startNum = Number(olStart[2]);
        const ol = document.createElement("ol");
        ol.className = "cs-md-ol";
        if (Number.isFinite(startNum) && startNum > 1) ol.setAttribute("start", String(startNum));
        let lastLi = null;
        while (i < lines.length) {
          if (!lines[i].trim()) {
            let peek = i + 1;
            while (peek < lines.length && !lines[peek].trim()) peek += 1;
            if (peek < lines.length) {
              const nextOl = lines[peek].match(/^(\s*)(\d{1,2})[.)]\s+/);
              const nextSub = lines[peek].match(/^(\s*)[-*•]\s+/);
              if ((nextOl && nextOl[1].length <= baseIndent) || (nextSub && nextSub[1].length > baseIndent && lastLi)) {
                i = peek;
                continue;
              }
            }
            break;
          }
          const subBullet = lines[i].match(/^(\s*)[-*•]\s+(.+)$/);
          if (subBullet && subBullet[1].length > baseIndent && lastLi) {
            let subList = lastLi.querySelector(":scope > ul.cs-md-sublist");
            if (!subList) {
              subList = document.createElement("ul");
              subList.className = "cs-md-sublist";
              lastLi.appendChild(subList);
            }
            const subLi = document.createElement("li");
            fdaiPopulateListItem(subLi, subBullet[2].trim());
            subList.appendChild(subLi);
            i += 1;
            continue;
          }
          const itemM = lines[i].match(/^(\s*)(\d{1,2})[.)]\s+(.+)$/);
          if (!itemM) break;
          if (itemM[1].length > baseIndent && lastLi) {
            let subList = lastLi.querySelector(":scope > ol.cs-md-sublist");
            if (!subList) {
              subList = document.createElement("ol");
              subList.className = "cs-md-sublist";
              lastLi.appendChild(subList);
            }
            const subLi = document.createElement("li");
            fdaiPopulateListItem(subLi, itemM[3].trim());
            subList.appendChild(subLi);
          } else {
            const li = document.createElement("li");
            fdaiPopulateListItem(li, itemM[3].trim());
            ol.appendChild(li);
            lastLi = li;
          }
          i += 1;
        }
        doc.appendChild(ol);
        continue;
      }

      const pLines = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !/^\s*(?:```|~~~|#{1,4}\s|[-*•]\s|\d{1,2}[.)]\s|>|-{3,}$|\*{3,}$)/.test(lines[i])
      ) {
        pLines.push(lines[i].trim());
        i += 1;
      }
      const p = document.createElement("p");
      p.className = "cs-md-p";
      fdaiRenderInlineMarkdown(p, pLines.join(" "));
      doc.appendChild(p);
    }

    return doc;
  }

  function fdaiExtractEmbeddedFenceLangs(rawText) {
    const found = [];
    const seen = new Set();
    const re = /^\s*(?:```|~~~)([A-Za-z0-9_+.-]+)/gm;
    let m;
    while ((m = re.exec(String(rawText || ""))) !== null) {
      const info = fdaiResolveCodeLang(m[1], "");
      if (info && info.label && info.key !== "plain" && !seen.has(info.label)) {
        seen.add(info.label);
        found.push(info.label);
      }
    }
    return found;
  }

  const FDAI_DEFINITE_CODE_LANGS = new Set([
    "rego", "json", "hcl", "bicep", "sql", "kql", "iql", "bash", "diff",
    "yaml", "toml", "rust", "js", "py", "dockerfile", "xml", "email",
  ]);

  function fdaiLooksLikeRichMarkdown(rawText) {
    const src = String(rawText ?? "").trim();
    if (!src) return false;
    const unwrapped = fdaiUnwrapCodeFence(src);
    if (unwrapped.fenced) return false;
    const hasEmbeddedFence = /(?:^|\n)\s*(?:```|~~~)[A-Za-z0-9_+.-]*/.test(src);
    if (hasEmbeddedFence) return true;
    const hasSubHeading = /^#{2,4}\s+\S/m.test(src);
    if (hasSubHeading) return true;
    const detected = fdaiResolveCodeLang("", src);
    if (detected && FDAI_DEFINITE_CODE_LANGS.has(detected.key)) {
      return false;
    }
    const hasH1Heading = /^#\s+\S/m.test(src) && !/^\s*(?:package|import|resource|param|def|fn|FROM|SELECT|#!\/)/m.test(src);
    const hasBullet = /^\s*[-*•]\s+\S/m.test(src);
    const hasOrdered = /^\s*\d{1,2}[.)]\s+\S/m.test(src);
    const hasBold = /\*\*[^*\n]{2,}\*\*/.test(src);
    const hasTable = /^\s*\|.+\|\s*\n\s*\|?\s*:?-{3,}:?/m.test(src);
    const hasInlineCode = /`[^`\n]+`/.test(src);
    if (hasTable) return true;
    if (hasH1Heading && (hasBullet || hasOrdered || hasBold || hasInlineCode)) return true;
    if ((hasBullet || hasOrdered) && (hasBold || hasInlineCode)) return true;
    return false;
  }

  function fdaiCreateRichMarkdownBlock(rawText, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(rawText ?? "").replace(/\r\n?/g, "\n").trim();
    const lineCount = src ? src.split("\n").length : 0;
    const embeddedLangs = fdaiExtractEmbeddedFenceLangs(src);
    const badgeLabel = embeddedLangs.length > 0
      ? `MARKDOWN · ${embeddedLangs.slice(0, 2).join(" · ")}`
      : "MARKDOWN";

    const wrap = document.createElement("div");
    wrap.className = `cs-code-block cs-rich-block${o.compact ? " is-compact" : ""}`;
    wrap.setAttribute("data-lang", "markdown");

    const head = document.createElement("div");
    head.className = "cs-code-head";
    const left = document.createElement("div");
    left.className = "cs-code-head-left";

    const badge = document.createElement("span");
    badge.className = "ed-lang";
    badge.setAttribute("data-lang", "markdown");
    badge.textContent = badgeLabel;
    left.appendChild(badge);

    if (o.title) {
      const title = document.createElement("span");
      title.className = "cs-code-title";
      title.textContent = String(o.title);
      left.appendChild(title);
    }

    if (lineCount > 1 && o.showLineCount !== false) {
      const meta = document.createElement("span");
      meta.className = "cs-code-meta";
      meta.textContent = fdaiHlT(`${lineCount}줄`, `${lineCount} lines`);
      left.appendChild(meta);
    }
    head.appendChild(left);

    const actions = document.createElement("div");
    actions.className = "cs-code-head-actions";

    const previewPane = fdaiRenderMarkdownSnippet(src, Object.assign({}, o, { maxHeight: o.maxHeight || "360px" }));
    const sourcePane = document.createElement("div");
    sourcePane.className = "cs-code-source-pane";
    const initialWrapped = o.wrap !== false;
    const sourcePre = document.createElement("pre");
    sourcePre.className = `cs-code-pre ed-hl has-lines${initialWrapped ? " is-wrapped" : ""}`;
    sourcePre.setAttribute("data-lang", "markdown");
    if (o.maxHeight) sourcePre.style.maxHeight = String(o.maxHeight);
    let sourcePainted = false;
    const ensureSourcePainted = () => {
      if (sourcePainted) return;
      const codeEl = document.createElement("code");
      fdaiPaintHighlight(codeEl, src, "markdown", { lineNumbers: true });
      sourcePre.replaceChildren(codeEl);
      sourcePainted = true;
    };
    sourcePane.appendChild(sourcePre);
    if (o.wrapToggle !== false) {
      sourcePane.appendChild(fdaiBuildCodeFootBar(sourcePre, lineCount, initialWrapped));
    }

    const initialMode = o.defaultView === "source" ? "source" : "preview";
    if (o.showViewToggle !== false) {
      const seg = document.createElement("div");
      seg.className = "cs-code-seg";
      seg.setAttribute("role", "tablist");
      seg.setAttribute("aria-label", fdaiHlT("표시 모드 전환", "Switch display mode"));

      const btnPreview = document.createElement("button");
      btnPreview.type = "button";
      btnPreview.className = "cs-code-seg-btn";
      btnPreview.setAttribute("role", "tab");
      btnPreview.setAttribute("data-rich-mode", "preview");
      btnPreview.textContent = fdaiHlT("미리보기", "Preview");

      const btnSource = document.createElement("button");
      btnSource.type = "button";
      btnSource.className = "cs-code-seg-btn";
      btnSource.setAttribute("role", "tab");
      btnSource.setAttribute("data-rich-mode", "source");
      btnSource.textContent = fdaiHlT("코드 보기", "Source");

      const applyMode = (mode) => {
        const isSource = mode === "source";
        if (isSource) ensureSourcePainted();
        previewPane.hidden = isSource;
        sourcePane.hidden = !isSource;
        btnPreview.classList.toggle("is-active", !isSource);
        btnPreview.setAttribute("aria-selected", String(!isSource));
        btnSource.classList.toggle("is-active", isSource);
        btnSource.setAttribute("aria-selected", String(isSource));
        wrap.setAttribute("data-rich-active-mode", isSource ? "source" : "preview");
      };

      btnPreview.addEventListener("click", (ev) => { ev.stopPropagation(); applyMode("preview"); });
      btnSource.addEventListener("click", (ev) => { ev.stopPropagation(); applyMode("source"); });
      seg.append(btnPreview, btnSource);
      actions.appendChild(seg);
      applyMode(initialMode);
    } else {
      sourcePane.hidden = true;
    }

    if (o.copyable !== false) {
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "cs-btn cs-btn-sm cs-code-copy";
      const lblCopy = fdaiHlT("복사", "Copy");
      const lblCopied = fdaiHlT("복사됨 ✓", "Copied ✓");
      const lblFailed = fdaiHlT("복사 실패", "Copy failed");
      copyBtn.textContent = lblCopy;
      copyBtn.setAttribute("aria-label", `${o.title || badgeLabel} 복사`);
      copyBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(src);
          }
          copyBtn.textContent = lblCopied;
          window.setTimeout(() => { copyBtn.textContent = lblCopy; }, 1400);
        } catch (_e) {
          copyBtn.textContent = lblFailed;
          window.setTimeout(() => { copyBtn.textContent = lblCopy; }, 1400);
        }
      });
      actions.appendChild(copyBtn);
    }

    if (actions.childNodes.length > 0) head.appendChild(actions);
    wrap.append(head, previewPane, sourcePane);
    return wrap;
  }

  function fdaiRenderRichContent(rawText, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(rawText ?? "").trim();
    if (!src) return null;
    const unwrapped = fdaiUnwrapCodeFence(src);
    if (unwrapped.fenced) {
      return fdaiCreateCodeBlock(unwrapped.body, o.lang || unwrapped.lang || "", o);
    }
    const forcedLang = String(o.lang || "").trim().toLowerCase();
    if (forcedLang === "md" || forcedLang === "markdown" || (!forcedLang && fdaiLooksLikeRichMarkdown(src))) {
      return fdaiCreateRichMarkdownBlock(src, o);
    }
    return fdaiCreateCodeBlock(src, forcedLang, o);
  }

  function fdaiHighlightElement(targetEl, langHint, opts) {
    if (!(targetEl instanceof Element)) return null;
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(o.text ?? targetEl.textContent ?? "");
    if (!src.trim()) return null;
    const hint = String(
      langHint
      || targetEl.getAttribute("data-code-lang")
      || targetEl.getAttribute("data-ops-code-lang")
      || targetEl.getAttribute("data-settings-code-lang")
      || targetEl.getAttribute("data-gov-code-lang")
      || targetEl.getAttribute("data-lang")
      || ""
    );
    const title = String(
      o.title
      || targetEl.getAttribute("data-code-title")
      || targetEl.getAttribute("data-settings-code-title")
      || ""
    );
    if (o.rich === true || targetEl.hasAttribute("data-code-rich") || targetEl.hasAttribute("data-code-md")) {
      const rich = fdaiRenderRichContent(src, Object.assign({}, o, { lang: hint, title }));
      if (rich) {
        if (targetEl.tagName === "PRE") {
          targetEl.replaceWith(rich);
        } else {
          targetEl.replaceChildren(rich);
        }
        return rich;
      }
    }
    if (targetEl.tagName === "PRE" && (o.inline === true || !targetEl.parentNode)) {
      let code = targetEl.querySelector(":scope > code");
      if (!code) {
        code = document.createElement("code");
        targetEl.replaceChildren(code);
      }
      const unwrapped = fdaiUnwrapCodeFence(src);
      const bodySrc = unwrapped.fenced ? unwrapped.body : src;
      const lineCount = bodySrc.split("\n").length;
      const showLines = o.lineNumbers === true || (o.lineNumbers !== false && lineCount >= 3);
      const res = fdaiPaintHighlight(code, bodySrc, hint || unwrapped.lang, { lineNumbers: showLines });
      targetEl.classList.add("cs-code-pre", "ed-hl");
      if (showLines) targetEl.classList.add("has-lines");
      targetEl.setAttribute("data-lang", res.key);
      targetEl.dataset.hlDone = "1";
      return targetEl;
    }
    const block = fdaiCreateCodeBlock(src, hint, Object.assign({}, o, { title, preId: o.preId || (targetEl.tagName === "PRE" && targetEl.id ? targetEl.id : "") }));
    const innerPre = block.querySelector("pre");
    if (innerPre) innerPre.dataset.hlDone = "1";
    if (targetEl.tagName === "PRE") {
      if (targetEl.id && innerPre && innerPre.id === targetEl.id) targetEl.removeAttribute("id");
      targetEl.replaceWith(block);
    } else {
      targetEl.replaceChildren(block);
    }
    return block;
  }

  function fdaiEnhanceCodeBlocks(root) {
    const scope = root instanceof Element || root instanceof Document ? root : document;
    scope.querySelectorAll("[data-code-rich], [data-code-md]").forEach((node) => {
      if (node.dataset.hlDone === "1") return;
      const src = node.textContent || "";
      if (!src.trim()) return;
      const hint = node.getAttribute("data-code-lang") || "";
      const title = node.getAttribute("data-code-title") || "";
      const rendered = fdaiRenderRichContent(src, { lang: hint, title });
      if (!rendered) return;
      node.dataset.hlDone = "1";
      if (node.tagName === "PRE") node.replaceWith(rendered);
      else node.replaceChildren(rendered);
    });
    scope.querySelectorAll(
      "pre.adv-code-box, pre[data-code-lang], pre[data-ops-code-lang], pre[data-settings-code-lang], pre[data-gov-code-lang], pre.cs-code-enhance"
    ).forEach((pre) => {
      if (pre.dataset.hlDone === "1" || pre.closest(".cs-code-block")) return;
      const src = pre.textContent || "";
      if (!src.trim()) return;
      const hint = pre.getAttribute("data-code-lang")
        || pre.getAttribute("data-ops-code-lang")
        || pre.getAttribute("data-settings-code-lang")
        || pre.getAttribute("data-gov-code-lang")
        || "";
      const title = pre.getAttribute("data-code-title") || pre.getAttribute("data-settings-code-title") || "";
      const block = fdaiCreateCodeBlock(src, hint, { title, preId: pre.id || "" });
      const innerPre = block.querySelector("pre");
      if (innerPre) innerPre.dataset.hlDone = "1";
      // A sample whose comments the console wrote itself keeps its mark, so they show in the chosen language.
      if (innerPre && pre.hasAttribute("data-i18n-notes")) innerPre.setAttribute("data-i18n-notes", "");
      if (pre.id && innerPre && innerPre.id === pre.id) pre.removeAttribute("id");
      pre.replaceWith(block);
    });
  }

