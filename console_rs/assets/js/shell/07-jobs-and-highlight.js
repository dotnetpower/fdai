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
    };

    const STEP_ICON = {
      completed: "✓",
      running: "",
      pending: "○",
      skipped: "–",
      needs_attention: "!",
      failed: "✕",
      cancelled: "■",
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
        link.href = "/operations/provision";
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
        const res = await fetch("/api/v4/operations/jobs/active", { credentials: "same-origin" });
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
  initGlobalAsyncJobMonitor();
  renderRailAndExplorer();
  renderChatSidebar();
  wirePageInteractions();
  initFloatingInspectors();
  initCollapsibleLeftRails();
  window.fdaiV4Table.initAll();
  initCrispSvgScaleGuard();
  initDiagramCanvasUx();
  initUltraFastTooltips();
  initChartDrilldown();
  closeSidebarAndDrawersOnNav();
  ensureAccessibilityInvariants();
  initViewportFitDisclosures();
  initResponsiveChartEngine();
  initOntologyInstanceSearch();
  initArchitectureResourceSearch();
  initForensicDataLineage();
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
  const FDAI_BASH_KW = new Set(
    "if then else elif fi for do done while case esac function export local set unset echo printf return exit true false".split(" ")
  );
  const FDAI_CODE_KW = new Set(
    "fn pub struct enum impl trait match let mut const use mod async await return if else for while loop in true false None Some Ok Err function var class import from export def pass raise try except finally with as yield lambda".split(" ")
  );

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
      [/[A-Za-z_][\w.]*/y, (m, text, pos) => {
        if (FDAI_REGO_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        if (text[pos + m[0].length] === "(") return "fn";
        return "field";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/:=|==|!=|>=|<=|[=<>+\-*\/]/y, "op"],
      [/[{}\[\](),.;]/y, "punct"],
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
    const h = String(hint || "").trim().toLowerCase();
    if (h === "iql" || h === "kql") return { key: "iql", label: h.toUpperCase() };
    if (/^(sql|psql|pgsql|postgres|postgresql)$/.test(h)) return { key: "sql", label: "SQL" };
    if (/^(json|jsonc|json5)$/.test(h)) return { key: "json", label: "JSON" };
    if (/^(toml|cargo)$/.test(h)) return { key: "toml", label: "TOML" };
    if (h === "prompt") return { key: "prompt", label: "PROMPT" };
    if (h === "bicep") return { key: "bicep", label: "BICEP" };
    if (/^(tf|hcl|terraform)$/.test(h)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(yml|yaml)$/.test(h)) return { key: "yaml", label: "YAML" };
    if (/^(sh|bash|zsh|shell|cli|az)$/.test(h)) return { key: "bash", label: "BASH" };
    if (h === "rego") return { key: "rego", label: "REGO" };
    if (h === "diff" || h === "patch") return { key: "diff", label: "DIFF" };
    if (/^(rs|rust)$/.test(h)) return { key: "rust", label: "RUST" };
    if (/^(js|ts|jsx|tsx|javascript|typescript)$/.test(h)) return { key: "js", label: h.toUpperCase() };
    if (/^(py|python)$/.test(h)) return { key: "py", label: "PYTHON" };
    if (h && h !== "code" && h !== "text" && h !== "txt" && h !== "plain") {
      return { key: "plain", label: h.slice(0, 14).toUpperCase() };
    }
    const head = String(text || "").trimStart().slice(0, 4000);
    const body = head.replace(/^(?:\s*(?:#|\/\/)[^\n]*(?:\n|$))+/u, "").trimStart();
    const probe = body || head;
    if (/^(?:\+\+\+|---|@@\s)/m.test(head)) return { key: "diff", label: "DIFF" };
    if (/^[{\[]/.test(probe) && /"\s*:|^\[\s*[\[{"\d\]]/.test(probe)) return { key: "json", label: "JSON" };
    if (/^\s*#\s*METADATA\b/m.test(head) && (/^\s*package\s+[a-z0-9_.]+/m.test(head) || /^\s*import\s+rego\.v1\b/m.test(head))) return { key: "rego", label: "REGO" };
    if (/^\s*package\s+[a-z0-9_.]+/m.test(head) && (/\b(?:allow|deny|violation|findings?|default|import\s+rego\.v1|contains|if)\b/.test(head) || /:=/m.test(probe))) return { key: "rego", label: "REGO" };
    if (/^\s*(?:resource|param|targetScope)\s+[A-Za-z_][\w]*\s+'/m.test(probe)) return { key: "bicep", label: "BICEP" };
    if (/^\s*(?:resource|data|variable|terraform|provider|module)\s+"[^"]+"/m.test(probe)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(?:select|with|explain)\b/i.test(probe)) return { key: "sql", label: "SQL" };
    if (/(?:^|\n)\s*(?:\$\s+)?(?:az|kubectl|helm|terraform|curl|gh|cargo)\s+/m.test(probe)) return { key: "bash", label: "BASH" };
    if (/(==|!=)\s*['"\w]|\|\s*sort\b/.test(probe)) return { key: "iql", label: "IQL" };
    if (/^[A-Za-z0-9_.-]+:\s*(?:\S|\n\s+)/m.test(probe) && !/[{};]/.test(probe.slice(0, 220))) return { key: "yaml", label: "YAML" };
    if (/^\s*(?:pub\s+)?(?:fn|struct|enum|impl)\b/m.test(probe)) return { key: "rust", label: "RUST" };
    if (/(?:^|\n)\s*[A-Za-z_][\w.-]*=\S+/.test(probe) || /^(?:NAME\s+READY|namespace\/|serviceaccount\/|Success!)/m.test(probe)) return { key: "prompt", label: "LOG" };
    return { key: "plain", label: "CODE" };
  }

  function fdaiTokenizeByLang(text, langKey) {
    if (langKey === "diff") return fdaiTokenizeDiff(text);
    if (langKey === "prompt") return fdaiTokenizePrompt(text);
    if (langKey === "rust" || langKey === "js" || langKey === "py") return fdaiScanTokens(text, FDAI_HL_RULES.code);
    const rules = FDAI_HL_RULES[langKey];
    if (!rules) return null;
    return fdaiScanTokens(text, rules);
  }

  function fdaiPaintHighlight(codeEl, text, langHint) {
    if (!codeEl) return { key: "plain", label: "CODE" };
    const src = String(text ?? "");
    const resolved = fdaiResolveCodeLang(langHint, src);
    if (src.length > FDAI_HL_MAX_CHARS) {
      codeEl.textContent = src;
      return resolved;
    }
    const tokens = fdaiTokenizeByLang(src, resolved.key);
    if (!tokens) {
      codeEl.textContent = src;
      return resolved;
    }
    const frag = document.createDocumentFragment();
    let plain = "";
    const flush = () => {
      if (!plain) return;
      frag.appendChild(document.createTextNode(plain));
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
      frag.appendChild(span);
    });
    flush();
    codeEl.replaceChildren(frag);
    return resolved;
  }

  function fdaiCreateCodeBlock(text, langHint, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(text ?? "");
    const resolved = fdaiResolveCodeLang(langHint, src);

    const wrap = document.createElement("div");
    wrap.className = "cs-code-block";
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
    head.appendChild(left);

    if (o.copyable !== false) {
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "cs-btn cs-btn-sm cs-code-copy";
      copyBtn.textContent = "복사";
      copyBtn.setAttribute("aria-label", `${o.title || resolved.label} 코드 복사`);
      copyBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(src);
          }
          copyBtn.textContent = "복사됨 ✓";
          window.setTimeout(() => { copyBtn.textContent = "복사"; }, 1400);
        } catch (_e) {
          copyBtn.textContent = "복사 실패";
          window.setTimeout(() => { copyBtn.textContent = "복사"; }, 1400);
        }
      });
      head.appendChild(copyBtn);
    }

    const pre = document.createElement("pre");
    pre.className = "cs-code-pre ed-hl";
    if (o.maxHeight) pre.style.maxHeight = String(o.maxHeight);
    const code = document.createElement("code");
    fdaiPaintHighlight(code, src, resolved.key);
    pre.appendChild(code);

    wrap.append(head, pre);
    return wrap;
  }

  function fdaiEnhanceCodeBlocks(root) {
    const scope = root instanceof Element || root instanceof Document ? root : document;
    scope.querySelectorAll("pre.adv-code-box, pre[data-code-lang], pre.cs-code-enhance").forEach((pre) => {
      if (pre.dataset.hlDone === "1") return;
      const src = pre.textContent || "";
      if (!src.trim()) return;
      const hint = pre.getAttribute("data-code-lang") || "";
      const title = pre.getAttribute("data-code-title") || "";
      const block = fdaiCreateCodeBlock(src, hint, { title });
      block.querySelector("pre").dataset.hlDone = "1";
      pre.replaceWith(block);
    });
  }

