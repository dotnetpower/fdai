/* FDAI Console v1 — Unified streaming chat engine, live reference track, run record and XSS-safe Markdown renderer.
   Shared by the dedicated /chat Command Deck and the global right chat sidebar across all panels.
   Invariants:
   - Zero innerHTML / outerHTML for untrusted/API content (pure createElement + textContent).
   - User questions: subtle neutral fill; agent replies: transparent editorial column (no card/box background).
   - Zero colored left/top accent borders/rails. Motion is one-shot; looping affordances exist only inside a
     live turn (`data-live`), pause while the tab is hidden and are absent under reduced motion.
   - requestAnimationFrame runs only while streamed characters are pending; a settled turn schedules none.
   - Every figure is a recorded SSE field (meta, status, trajectory, delta, evidence, done, error) or the
     explicit unknown / not-measured label. Nothing is inferred, defaulted to zero or shown as success.
   - Read-only: only public trace fields are rendered; hidden reasoning and credentials are never shown. */
(function () {
  "use strict";

  function tUi(ko, en) {
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
      return window.fdaiV1I18n.t(ko, en);
    }
    let lang = "";
    try {
      const parsed = JSON.parse(localStorage.getItem("fdai-console-browser-prefs") || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) lang = parsed.lang;
    } catch (_e) { /* ignore storage restrictions */ }
    if (!lang) {
      lang = (window.fdaiV1Prefs && window.fdaiV1Prefs.lang) ||
        (document.documentElement && document.documentElement.lang) || "ko";
    }
    return String(lang).toLowerCase().startsWith("en") ? en : ko;
  }

  const MAX_PROMPT_CHARS = 4096;
  const MAX_SSE_BUFFER_CHARS = 512 * 1024;

  function safeInternalHref(raw, fallback) {
    const fb = fallback || "/overview/dashboard";
    const s = String(raw || "").trim();
    if (!s || !s.startsWith("/") || /^\/[\t\r\n]*[\\/]/.test(s) || /[\u0000-\u001f\u007f]/.test(s)) {
      return fb;
    }
    return s;
  }

  function safeAssetSrc(raw, fallback) {
    const fb = fallback || "/agent-icons/bragi.svg";
    const s = String(raw || "").trim();
    if (
      !s ||
      s.includes("..") ||
      /[\u0000-\u001f\u007f]/.test(s) ||
      (!s.startsWith("/agent-icons/") && !s.startsWith("/azure-icons/")) ||
      (!s.endsWith(".svg") && !s.endsWith(".png"))
    ) {
      return fb;
    }
    return s;
  }

  function preferReducedMotion() {
    if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
    return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function el(tag, attrs, children) {
    const node = document.createElement(tag);
    if (attrs && typeof attrs === "object") {
      Object.entries(attrs).forEach(([k, v]) => {
        if (v === null || v === undefined || v === false) return;
        if (k === "className") node.className = String(v);
        else if (k === "hidden") node.hidden = Boolean(v);
        else if (k === "open") node.open = Boolean(v);
        else if (k === "value") node.value = String(v);
        else if (k === "textContent") node.textContent = String(v);
        else if (k === "style" && typeof v === "string") node.setAttribute("style", v);
        else if (v === true) node.setAttribute(k, "");
        else node.setAttribute(k, String(v));
      });
    }
    if (children !== undefined && children !== null) {
      const list = Array.isArray(children) ? children : [children];
      list.forEach((child) => {
        if (child === null || child === undefined || child === false) return;
        if (child instanceof Node) node.appendChild(child);
        else node.appendChild(document.createTextNode(String(child)));
      });
    }
    return node;
  }

  function makeBadge(toneClass, text, withDot, extraAttrs) {
    const attrs = Object.assign({ className: `cs-badge ${toneClass || "tone-neutral"}` }, extraAttrs || {});
    return el("span", attrs, [withDot !== false ? el("span", { className: "cs-dot" }) : null, String(text ?? "")]);
  }

  function setBadge(badgeEl, toneClass, text, withDot) {
    if (!badgeEl) return;
    const wantDot = withDot !== false;
    const streaming = badgeEl.classList.contains("fdai-live-streaming");
    badgeEl.className = `cs-badge ${toneClass || "tone-neutral"}${streaming ? " fdai-live-streaming" : ""}`;
    const nodes = [];
    if (wantDot) nodes.push(el("span", { className: "cs-dot" }));
    const rawText = String(text ?? "");
    const displayText =
      window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(rawText)
        : rawText;
    nodes.push(document.createTextNode(displayText));
    badgeEl.replaceChildren(...nodes);
  }

  function buildDeepLink(panelId, itemId) {
    const cleanItem = itemId == null ? "" : String(itemId).trim();
    if (panelId && window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
      return safeInternalHref(window.fdaiV1Selection.buildItemUrl(panelId, cleanItem), "/overview/dashboard");
    }
    if (panelId && typeof window.fdaiPanelUrl === "function") {
      const resolved = safeInternalHref(window.fdaiPanelUrl(panelId), "/overview/dashboard");
      return cleanItem ? safeInternalHref(`${resolved}?item=${encodeURIComponent(cleanItem)}`, resolved) : resolved;
    }
    const map = {
      dashboard: "/overview/dashboard",
      resources: "/overview/resources",
      "dashboard-v2": "/overview/resources",
      "operating-outcomes": "/overview/operating-outcomes",
      "control-assurance": "/overview/control-assurance",
      verticals: "/overview/verticals",
      "cost-governance": "/overview/cost-governance",
      "llm-cost": "/overview/llm-cost",
      live: "/operations/live",
      gpu: "/operations/gpu",
      incidents: "/operations/incidents",
      "code-security": "/operations/code-security",
      "vulnerability-risk": "/operations/vulnerability-risk",
      "configuration-baselines": "/operations/configuration-baselines",
      "threat-map": "/labs/threat-map",
      "hil-queue": "/operations/hil-queue",
      "alert-quality": "/operations/alert-quality",
      "detection-readiness": "/operations/detection-readiness",
      "conversation-delivery": "/settings/integrations?tab=delivery",
      "workflow-apps": "/operations/workflow-apps",
      "automation-blueprints": "/governance/automation-blueprints",
      processes: "/operations/processes",
      "scheduler-runs": "/operations/scheduler-runs",
      "background-tasks": "/operations/background-tasks",
      "scheduled-continuations": "/operations/workflow-apps",
      provision: "/settings/provision",
      "settings-provision": "/settings/provision",
      "settings-scope": "/settings/scope",
      "change-requests": "/operations/change-requests",
      "change-calendar": "/operations/change-calendar",
      onboarding: "/settings/scope",
      agents: "/agents",
      pantheon: "/agents/pantheon",
      handover: "/agents/handover",
      "agent-activity": "/agents/agent-activity",
      skills: "/agents/skills",
      capabilities: "/agents/capabilities",
      rules: "/governance/rules",
      "trust-routing": "/governance/trust-routing",
      ontology: "/governance/ontology",
      scope: "/governance/scope",
      architecture: "/governance/architecture",
      "blast-radius": "/governance/blast-radius",
      "change-policies": "/governance/change-policies",
      "promotion-gates": "/governance/promotion-gates",
      "workflow-builder": "/governance/workflow-builder",
      knowledge: "/governance/knowledge",
      github: "/governance/github",
      gitlab: "/governance/gitlab",
      "azure-devops": "/governance/azure-devops",
      documents: "/governance/documents",
      audit: "/evidence/audit",
      trace: "/evidence/trace",
      rca: "/evidence/rca",
      "browser-evidence": "/evidence/browser-evidence",
      "conversation-search": "/evidence/conversation-search",
      reports: "/evidence/reports",
      "command-deck-chat": "/chat",
      labs: "/labs",
      "aks-commerce": "/labs/aks-commerce",
      "assurance-twin": "/labs/assurance-twin",
      "forecast-learning": "/labs/forecast-learning",
      "conversation-assurance": "/labs/conversation-assurance",
      "context-selection-comparisons": "/labs/context-selection-comparisons",
      "agent-gateway": "/labs/agent-gateway",
      "settings-general": "/settings/general",
      "settings-environment": "/settings/environment",
      "settings-models": "/settings/models",
      "settings-runtime": "/settings/runtime",
      "settings-iam": "/settings/iam",
      "settings-integrations": "/settings/integrations",
      "settings-diagnostics": "/settings/diagnostics",
      "settings-memory": "/settings/memory",
    };
    const base = map[panelId] || "/overview/dashboard";
    return cleanItem ? safeInternalHref(`${base}?item=${encodeURIComponent(cleanItem)}`, base) : base;
  }

  function localClockShort(isoOrMs) {
    if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.localClock === "function") {
      return window.fdaiV1Humanize.localClock(isoOrMs || Date.now()).slice(0, 5);
    }
    const d = isoOrMs ? new Date(isoOrMs) : new Date();
    if (Number.isNaN(d.getTime())) return "--:--";
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function copyWithFeedback(text, btn, defaultLabel) {
    const reset = () => {
      window.setTimeout(() => {
        if (btn) btn.textContent = defaultLabel;
      }, 1300);
    };
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      navigator.clipboard
        .writeText(String(text || ""))
        .then(() => {
          if (btn) btn.textContent = tUi("복사됨", "Copied");
          reset();
        })
        .catch(() => {
          if (btn) btn.textContent = tUi("복사 불가", "Copy failed");
          reset();
        });
    } else if (btn) {
      btn.textContent = tUi("복사 불가", "Copy failed");
      reset();
    }
  }

  /* 0. Syntax highlighting (IQL, SQL, JSON, public prompts).
     Source text is split into typed tokens by sticky, linear scanners and painted as
     span + textContent only; no markup is ever parsed from the source. Concatenating the
     token values always reproduces the source exactly, so copy and screen readers see the
     original text. Unknown languages and oversized documents fall back to plain text. */
  const HL_MAX_CHARS = 24000;
  const HL_WORD = /[\w\uAC00-\uD7A3]/;
  const IQL_KEYWORDS = new Set(["sort", "where", "limit", "project", "and", "or", "not", "in", "by"]);
  const SQL_LITERALS = new Set(["TRUE", "FALSE", "NULL"]);
  const SQL_KEYWORDS = new Set(
    (
      "SELECT FROM WHERE AND OR NOT IN IS AS ON JOIN LEFT RIGHT INNER OUTER FULL CROSS GROUP BY ORDER HAVING " +
      "LIMIT OFFSET ASC DESC DISTINCT CASE WHEN THEN ELSE END LIKE ILIKE ESCAPE BETWEEN EXISTS UNION ALL WITH " +
      "FILTER OVER PARTITION AT TIME ZONE INTERVAL NULLS FIRST LAST LATERAL USING VALUES"
    ).split(" ")
  );

  function scanTokens(text, rules) {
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

  const IQL_RULES = [
    [/\s+/y, ""],
    [/(?:#|\/\/|--)[^\n]*/y, "com"],
    [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
    [
      /[A-Za-z_][\w.]*/y,
      (m) => {
        const w = m[0].toLowerCase();
        if (IQL_KEYWORDS.has(w)) return "kw";
        if (w === "asc" || w === "desc") return "dir";
        if (w === "true" || w === "false" || w === "null") return "bool";
        return "field";
      },
    ],
    [/\d+(?:\.\d+)?/y, "num"],
    [/\|/y, "pipe"],
    [/==|!=|>=|<=|=~|!~|~|>|<|=/y, "op"],
    [/[(),*]/y, "punct"],
  ];

  const SQL_RULES = [
    [/\s+/y, ""],
    [/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
    [/'(?:[^']|'')*'?/y, "str"],
    [/"(?:[^"]|"")*"?/y, "ident"],
    [
      /[A-Za-z_][\w$]*/y,
      (m, text, pos) => {
        const up = m[0].toUpperCase();
        if (SQL_LITERALS.has(up)) return "bool";
        if (SQL_KEYWORDS.has(up)) return "kw";
        return text[pos + m[0].length] === "(" ? "fn" : "ident";
      },
    ],
    [/\d+(?:\.\d+)?/y, "num"],
    [/->>|->|::|<>|!=|>=|<=|\|\||[=<>+\-*\/%]/y, "op"],
    [/[(),.;]/y, "punct"],
  ];

  const JSON_RULES = [
    [/\s+/y, ""],
    [
      /"(?:[^"\\\n]|\\.)*"?/y,
      (m, text, pos) => {
        const end = pos + m[0].length;
        return /^\s*:/.test(text.slice(end, end + 16)) ? "key" : "str";
      },
    ],
    [/-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/y, "num"],
    [/(?:true|false|null)\b/y, "bool"],
    [/[{}\[\]:,]/y, "punct"],
  ];

  const notMidWord = (type) => (m, text, pos) => (pos > 0 && HL_WORD.test(text[pos - 1]) ? null : type);
  const PROMPT_INLINE_RULES = [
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

  /* Public prompts are line documents: `[section]` and `#` headers, `-` / `1.` items, a short
     `label:` lead, then inline key=value pairs, paths, identifiers, quotes and numbers. */
  function tokenizePrompt(text) {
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
        scanTokens(rest, PROMPT_INLINE_RULES).forEach((tok) => out.push(tok));
      }
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  const HL_TOKENIZERS = {
    iql: (text) => scanTokens(text, IQL_RULES),
    sql: (text) => scanTokens(text, SQL_RULES),
    json: (text) => scanTokens(text, JSON_RULES),
    prompt: tokenizePrompt,
  };

  /* Maps a fence label or an explicit hint to a highlighter. An unlabeled block is sniffed
     from its first characters; anything unrecognized stays plain with its own label. */
  function resolveCodeLang(hint, text) {
    if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.resolveLang === "function") {
      return window.fdaiCodeHighlight.resolveLang(hint, text);
    }
    const h = String(hint || "").trim().toLowerCase();
    if (h === "iql" || h === "kql") return { key: "iql", label: h.toUpperCase() };
    if (/^(sql|psql|pgsql|postgres|postgresql)$/.test(h)) return { key: "sql", label: "SQL" };
    if (/^(json|jsonc|json5)$/.test(h)) return { key: "json", label: "JSON" };
    if (h === "prompt") return { key: "prompt", label: "PROMPT" };
    if (h && h !== "code" && h !== "text" && h !== "txt" && h !== "plain") {
      return { key: "plain", label: h.slice(0, 14).toUpperCase() };
    }
    const head = String(text || "").trimStart().slice(0, 400);
    if (/^[{\[]/.test(head) && /"\s*:|^\[\s*[\[{"\d\]]/.test(head)) return { key: "json", label: "JSON" };
    if (/^(select|with|explain)\b/i.test(head)) return { key: "sql", label: "SQL" };
    if (/(==|!=)\s*['"\w]|\|\s*sort\b/.test(head)) return { key: "iql", label: "IQL" };
    return { key: "plain", label: "TEXT" };
  }

  function paintHighlight(codeEl, text, langKey) {
    if (!codeEl) return;
    if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.paint === "function") {
      window.fdaiCodeHighlight.paint(codeEl, text, langKey);
      return;
    }
    const src = String(text || "");
    const tokenizer = HL_TOKENIZERS[langKey];
    if (!tokenizer || src.length > HL_MAX_CHARS) {
      codeEl.textContent = src;
      return;
    }
    const tokens = tokenizer(src);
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
  }

  /* Read-only IQL rendering of a recorded ontology SELECT. Only what the statement states is
     carried over: the source table (verbatim), simple predicates, simple sort keys and the
     limit. Ranking expressions and projections are left to the recorded SQL shown beneath. */
  function deriveIqlFromSql(sqlText, stage) {
    const unquote = (s) => {
      const q = s[0];
      if (q !== "'" && q !== '"') return s;
      const body = s.length > 1 && s[s.length - 1] === q ? s.slice(1, -1) : s.slice(1);
      return body.split(q + q).join(q);
    };
    const lit = (tok) => {
      if (tok[0] === "num") return tok[1];
      const v = unquote(tok[1]);
      return v.includes("'") ? `"${v}"` : `'${v}'`;
    };
    const toks = scanTokens(String(sqlText || ""), SQL_RULES).filter((t) => t[0] && t[0] !== "com");
    const kwAt = (i, word) => toks[i] && toks[i][0] === "kw" && toks[i][1].toUpperCase() === word;
    const clause = {};
    let depth = 0;
    toks.forEach((t, i) => {
      if (t[0] === "punct" && t[1] === "(") depth += 1;
      else if (t[0] === "punct" && t[1] === ")") depth = Math.max(0, depth - 1);
      else if (depth === 0 && t[0] === "kw") {
        const up = t[1].toUpperCase();
        if ((up === "FROM" || up === "WHERE" || up === "GROUP" || up === "ORDER" || up === "LIMIT") && clause[up] === undefined) {
          clause[up] = i;
        }
      }
    });
    const endOf = (start) =>
      [clause.WHERE, clause.GROUP, clause.ORDER, clause.LIMIT, toks.length]
        .filter((i) => i !== undefined && i > start)
        .reduce((a, b) => Math.min(a, b), toks.length);

    const sourceTok = clause.FROM !== undefined ? toks[clause.FROM + 1] : null;
    const source = sourceTok && sourceTok[0] === "ident" ? unquote(sourceTok[1]) : publicText(stage);

    const fieldBefore = (arr, j) => {
      const t = arr[j];
      if (!t) return "";
      if (t[0] === "ident") return unquote(t[1]);
      if (t[0] === "str" && arr[j - 1] && arr[j - 1][0] === "op" && arr[j - 1][1].startsWith("->")) return unquote(t[1]);
      if (t[0] === "punct" && t[1] === ")") {
        let d = 0;
        let open = -1;
        for (let k = j; k >= 0; k -= 1) {
          if (arr[k][0] === "punct" && arr[k][1] === ")") d += 1;
          else if (arr[k][0] === "punct" && arr[k][1] === "(") {
            d -= 1;
            if (d === 0) {
              open = k;
              break;
            }
          }
        }
        if (open < 0) return "";
        for (let k = open + 1; k < j; k += 1) {
          if (arr[k][0] === "op" && arr[k][1] === "->>" && arr[k + 1] && arr[k + 1][0] === "str") return unquote(arr[k + 1][1]);
        }
        for (let k = open + 1; k < j; k += 1) {
          if (arr[k][0] === "ident") return unquote(arr[k][1]);
        }
      }
      return "";
    };

    const preds = [];
    const seen = new Set();
    if (clause.WHERE !== undefined) {
      const w = toks.slice(clause.WHERE + 1, endOf(clause.WHERE));
      const CMP = { "=": "==", "!=": "!=", "<>": "!=", ">=": ">=", "<=": "<=", ">": ">", "<": "<" };
      let joiner = "and";
      const add = (expr) => {
        if (seen.has(expr)) return;
        seen.add(expr);
        preds.push({ expr, joiner: preds.length ? joiner : "" });
        joiner = "and";
      };
      for (let i = 0; i < w.length; i += 1) {
        const t = w[i];
        const next = w[i + 1];
        const up = t[0] === "kw" ? t[1].toUpperCase() : "";
        if (up === "AND" || up === "OR") {
          joiner = up.toLowerCase();
        } else if ((up === "ILIKE" || up === "LIKE") && next && next[0] === "str") {
          const negated = w[i - 1] && w[i - 1][0] === "kw" && w[i - 1][1].toUpperCase() === "NOT";
          const field = fieldBefore(w, negated ? i - 2 : i - 1);
          const needle = unquote(next[1]).replace(/^%+|%+$/g, "");
          if (field && needle) add(`${field} ${negated ? "!~" : "~"} ${needle.includes("'") ? `"${needle}"` : `'${needle}'`}`);
        } else if (up === "IN" && next && next[0] === "punct" && next[1] === "(") {
          const field = fieldBefore(w, i - 1);
          const values = [];
          let k = i + 2;
          let literalOnly = true;
          for (; k < w.length && !(w[k][0] === "punct" && w[k][1] === ")"); k += 1) {
            if (w[k][0] === "str" || w[k][0] === "num") values.push(lit(w[k]));
            else if (!(w[k][0] === "punct" && w[k][1] === ",")) literalOnly = false;
          }
          if (field && literalOnly && values.length) add(`${field} in (${values.join(", ")})`);
          i = k;
        } else if (t[0] === "op" && CMP[t[1]] && next && (next[0] === "str" || next[0] === "num")) {
          const field = fieldBefore(w, i - 1);
          if (field) add(`${field} ${CMP[t[1]]} ${lit(next)}`);
        }
      }
    }

    const sorts = [];
    if (clause.ORDER !== undefined && kwAt(clause.ORDER + 1, "BY")) {
      const o = toks.slice(clause.ORDER + 2, endOf(clause.ORDER));
      let seg = [];
      let d = 0;
      const close = () => {
        const dir = seg[1] && seg[1][0] === "kw" ? seg[1][1].toLowerCase() : "";
        if (seg[0] && seg[0][0] === "ident" && (seg.length === 1 || (seg.length === 2 && (dir === "asc" || dir === "desc")))) {
          sorts.push(`${unquote(seg[0][1])} ${dir || "asc"}`);
        }
        seg = [];
      };
      o.forEach((t) => {
        if (t[0] === "punct" && t[1] === "(") d += 1;
        else if (t[0] === "punct" && t[1] === ")") d = Math.max(0, d - 1);
        if (d === 0 && t[0] === "punct" && t[1] === ",") close();
        else seg.push(t);
      });
      close();
    }

    const limitTok = clause.LIMIT !== undefined ? toks[clause.LIMIT + 1] : null;
    const lines = [`# 온톨로지 조회${source ? ` · ${source}` : ""}`];
    if (!preds.length) lines.push("*");
    else {
      const wrap = preds.length > 3;
      lines.push(preds.map((p, i) => (i === 0 ? p.expr : `${wrap ? "\n  " : " "}${p.joiner} ${p.expr}`)).join(""));
    }
    if (sorts.length) lines.push(`| sort ${sorts.join(", ")}`);
    if (limitTok && limitTok[0] === "num") lines.push(`| limit ${limitTok[1]}`);
    return lines.join("\n");
  }

  /* Display-layer wording for server-recorded step titles, summaries and route labels. Only
     these fixed phrases are reworded; identifiers, counts and every other value pass through
     unchanged, and the recorded payload itself is never modified. */
  const SOFT_COPY_RULES = [
    [/근거 정리 · 답변 설계/g, "자료 정리 · 답변 설계"],
    [/근거 검증 · 실시간 답변 출력/g, "내용 확인 · 실시간 답변 출력"],
    [/근거 출처 (\d[\d,]*)건/g, "참고 출처 $1건"],
    [/결정적 근거 분석/g, "결정적 데이터 분석"],
    [/자동 \(근거 우선\)/g, "자동 (자료 우선)"],
    [/감사 이력 근거 요약/g, "감사 이력 요약"],
    [/실측 근거/g, "실측 자료"],
    [/근거 출처/g, "참고 출처"],
    [/근거 검증/g, "내용 확인"],
    [/근거 정리/g, "자료 정리"],
    [/근거 수집/g, "자료 수집"],
    [/근거 조회/g, "자료 조회"],
  ];

  function softenCopy(value) {
    if (typeof value !== "string" || !value.includes("근거")) return value;
    return SOFT_COPY_RULES.reduce((out, rule) => out.replace(rule[0], rule[1]), value);
  }

  const CONSOLE_ROUTE_LABELS = {
    "/overview/dashboard": ["대시보드", "Dashboard"],
    "/overview/resources": ["리소스 현황", "Resources"],
    "/overview/operating-outcomes": ["운영 성과", "Operating Outcomes"],
    "/overview/control-assurance": ["안전 통제", "Control Assurance"],
    "/overview/verticals": ["영역별 현황", "Verticals"],
    "/overview/cost-governance": ["비용 거버넌스", "Cost Governance"],
    "/overview/llm-cost": ["AI 모델 비용", "LLM Cost"],
    "/operations/live": ["실시간 모니터링", "Live Monitor"],
    "/operations/gpu": ["GPU 현황", "GPU Status"],
    "/operations/incidents": ["인시던트", "Incidents"],
    "/operations/code-security": ["코드 보안", "Code Security"],
    "/operations/vulnerability-risk": ["취약점 · 노출 위험", "Vulnerability & Risk"],
    "/operations/configuration-baselines": ["구성 기준선", "Config Baselines"],
    "/operations/hil-queue": ["승인 대기열", "Approval Queue"],
    "/operations/alert-quality": ["경보 품질", "Alert Quality"],
    "/operations/detection-readiness": ["탐지 준비도", "Detection Readiness"],
    "/operations/workflow-apps": ["워크플로 앱", "Workflow Apps"],
    "/operations/processes": ["프로세스", "Processes"],
    "/operations/scheduler-runs": ["스케줄러 실행", "Scheduler Runs"],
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
    "/governance/promotion-gates": ["승격 게이트", "Promotion Gates"],
    "/governance/change-policies": ["변경 정책", "Change Policies"],
    "/governance/workflow-builder": ["워크플로 빌더", "Workflow Builder"],
    "/governance/automation-blueprints": ["자동화 블루프린트", "Automation Blueprints"],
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

  const CONSOLE_ROUTE_DOMAINS = new Set([
    "overview", "operations", "agents", "governance", "evidence", "labs", "settings", "chat",
  ]);

  function parseConsoleInternalRoute(raw) {
    const clean = String(raw || "").trim();
    if (!clean.startsWith("/") || /^\/[\t\r\n]*[\\/]/.test(clean) || clean.includes("..")) {
      return null;
    }
    const qIdx = clean.indexOf("?");
    const pathPart = qIdx >= 0 ? clean.slice(0, qIdx) : clean;
    const queryPart = qIdx >= 0 ? clean.slice(qIdx + 1) : "";
    const segs = pathPart.split("/").filter(Boolean);
    if (segs.length < 1 || segs.length > 2) return null;
    if (!CONSOLE_ROUTE_DOMAINS.has(segs[0])) return null;
    if (segs.length === 2 && !/^[a-z0-9-]+$/.test(segs[1])) return null;
    if (queryPart && !/^[a-zA-Z0-9_=&%.-]+$/.test(queryPart)) return null;
    const href = safeInternalHref(clean, "");
    if (!href) return null;
    const basePath = "/" + segs.join("/");
    const pair = CONSOLE_ROUTE_LABELS[basePath];
    const isEn = window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function" && window.fdaiV1I18n.getLang() === "en";
    const label = pair
      ? (isEn ? pair[1] : pair[0])
      : segs.join(" · ");
    return { href, label, ko: pair ? pair[0] : "", en: pair ? pair[1] : "" };
  }

  function createConsoleRouteButton(href, label) {
    return el(
      "a",
      {
        className: "chat-route-btn",
        href,
        "data-action-surface": "navigate",
      },
      [
        el("span", null, label),
        el("span", { className: "chat-route-btn-arrow", "aria-hidden": "true" }, "→"),
      ]
    );
  }

  function trimDuplicateRoutePrefix(precedingText, routeInfo) {
    if (!precedingText || !routeInfo) return precedingText;
    const candidates = [
      routeInfo.label,
      routeInfo.ko,
      routeInfo.en,
      routeInfo.ko === "거버넌스 온톨로지" ? "온톨로지" : "",
      routeInfo.ko === "승격 게이트" ? "거버넌스 승격 게이트" : "",
      routeInfo.ko === "관측 범위 · 동기화" ? "거버넌스 스코프" : "",
      routeInfo.ko === "연동 설정" ? "설정" : "",
    ].filter(Boolean);
    const rtrimmed = precedingText.replace(/\s+$/, "");
    for (const cand of candidates) {
      if (rtrimmed.endsWith(cand)) {
        return rtrimmed.slice(0, rtrimmed.length - cand.length);
      }
    }
    return precedingText;
  }

  /* 1. XSS-Safe Inline & Block Markdown Renderer (DOM APIs only, linear scan) */
  function appendInlineMarkdown(parent, text, onCitationClick, depth) {
    const src = String(text || "");
    const d = depth || 0;
    const n = src.length;
    let pos = 0;
    let textStart = 0;

    const flushText = (endIdx, trimForRoute) => {
      if (endIdx <= textStart) return;
      let chunk = src.slice(textStart, endIdx);
      if (trimForRoute) chunk = trimDuplicateRoutePrefix(chunk, trimForRoute);
      if (chunk) parent.appendChild(document.createTextNode(chunk));
    };

    while (pos < n) {
      const ch = src[pos];

      // 1) Bold: **...**
      if (ch === "*" && src[pos + 1] === "*") {
        const close = src.indexOf("**", pos + 2);
        if (close > pos + 2) {
          flushText(pos, null);
          const inner = src.slice(pos + 2, close);
          const strong = el("strong");
          if (d < 3 && (inner.includes("`") || inner.includes("[") || inner.includes("(/"))) {
            appendInlineMarkdown(strong, inner, onCitationClick, d + 1);
          } else {
            strong.textContent = inner;
          }
          parent.appendChild(strong);
          pos = close + 2;
          textStart = pos;
          continue;
        }
      }

      // 2) Parenthesized console route: (`/governance/ontology`) or (/operations/hil-queue)
      if (ch === "(") {
        const closeP = src.indexOf(")", pos + 1);
        if (closeP > pos + 2 && closeP - pos <= 96) {
          let innerP = src.slice(pos + 1, closeP).trim();
          if (innerP.startsWith("`") && innerP.endsWith("`")) {
            innerP = innerP.slice(1, -1).trim();
          }
          const routeInfo = parseConsoleInternalRoute(innerP);
          if (routeInfo) {
            flushText(pos, routeInfo);
            parent.appendChild(createConsoleRouteButton(routeInfo.href, routeInfo.label));
            pos = closeP + 1;
            textStart = pos;
            continue;
          }
        }
      }

      // 3) Markdown route link [Label](/domain/panel) OR citation chip [1]
      if (ch === "[") {
        const closeB = src.indexOf("]", pos + 1);
        if (closeB > pos + 1 && closeB - pos <= 72) {
          const bracketText = src.slice(pos + 1, closeB);
          if (src[closeB + 1] === "(") {
            const closeP = src.indexOf(")", closeB + 2);
            if (closeP > closeB + 2 && closeP - closeB <= 96) {
              const routeInfo = parseConsoleInternalRoute(src.slice(closeB + 2, closeP));
              if (routeInfo) {
                flushText(pos, null);
                parent.appendChild(createConsoleRouteButton(routeInfo.href, bracketText.trim() || routeInfo.label));
                pos = closeP + 1;
                textStart = pos;
                continue;
              }
            }
          }
          if (/^\d+$/.test(bracketText)) {
            flushText(pos, null);
            const citeSeq = (window.__fdaiCiteAriaSeq = (window.__fdaiCiteAriaSeq || 0) + 1);
            const chip = el("button", {
              type: "button",
              className: "cite-chip",
              "data-cite-ref": bracketText,
              "aria-label": `참고 출처 ${bracketText} 보기 (#${citeSeq})`,
            }, src.slice(pos, closeB + 1));
            if (typeof onCitationClick === "function") {
              chip.addEventListener("click", () => onCitationClick(bracketText));
            }
            parent.appendChild(chip);
            pos = closeB + 1;
            textStart = pos;
            continue;
          }
        }
      }

      // 4) Backtick inline code OR internal console route button
      if (ch === "`") {
        const closeC = src.indexOf("`", pos + 1);
        if (closeC > pos + 1) {
          flushText(pos, null);
          const innerCode = src.slice(pos + 1, closeC);
          const routeInfo = parseConsoleInternalRoute(innerCode);
          if (routeInfo) {
            parent.appendChild(createConsoleRouteButton(routeInfo.href, routeInfo.label));
          } else {
            parent.appendChild(el("code", { className: "chat-inline-code" }, innerCode));
          }
          pos = closeC + 1;
          textStart = pos;
          continue;
        }
      }

      // 5) Bare unquoted internal console route (e.g. "확인: /governance/ontology")
      if (ch === "/" && (pos === 0 || !/[A-Za-z0-9_.:/]/.test(src[pos - 1]))) {
        let end = pos + 1;
        while (end < n && /[a-zA-Z0-9_/?=&%.-]/.test(src[end])) {
          end += 1;
        }
        while (end > pos + 1 && /[.,;:!?]/.test(src[end - 1])) {
          end -= 1;
        }
        const candidate = src.slice(pos, end);
        if (candidate.includes("/", 1) || candidate === "/chat") {
          const routeInfo = parseConsoleInternalRoute(candidate);
          if (routeInfo) {
            flushText(pos, routeInfo);
            parent.appendChild(createConsoleRouteButton(routeInfo.href, routeInfo.label));
            pos = end;
            textStart = pos;
            continue;
          }
        }
      }

      pos += 1;
    }
    flushText(n, null);
  }

  const markdownBlockCache = typeof WeakMap === "function" ? new WeakMap() : null;

  function parseMarkdownBlocks(raw) {
    const lines = raw.split("\n");
    const blocks = [];
    let i = 0;

    const isTableStartAt = (idx) =>
      idx < lines.length &&
      lines[idx].trim().startsWith("|") &&
      idx + 1 < lines.length &&
      /^\|\s*[-:]+/.test(lines[idx + 1].trim());

    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed) {
        i += 1;
        continue;
      }

      const startIdx = i;

      // Fenced code block ```
      if (trimmed.startsWith("```")) {
        const lang = trimmed.slice(3).trim() || "code";
        const codeLines = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        const codeText = codeLines.join("\n");
        const key = `code:${lines.slice(startIdx, i).join("\n")}`;
        blocks.push({
          key,
          build: () => {
            const langInfo = resolveCodeLang(lang, codeText);
            const copyBtn = el(
              "button",
              { type: "button", className: "cs-btn cs-btn-sm chat-code-copy", "aria-label": tUi(`${langInfo.label} 코드 복사`, `Copy ${langInfo.label} code`) },
              tUi("복사", "Copy")
            );
            copyBtn.addEventListener("click", () => copyWithFeedback(codeText, copyBtn, tUi("복사", "Copy")));
            const codeEl = el("code", null, codeText);
            paintHighlight(codeEl, codeText, langInfo.key);
            return el("div", { className: "chat-code-block", "data-lang": langInfo.key }, [
              el("div", { className: "chat-code-head" }, [
                el("span", { className: "cell-mono ed-lang", "data-lang": langInfo.key }, langInfo.label),
                copyBtn,
              ]),
              el("pre", { className: "ed-hl", "data-lang": langInfo.key }, codeEl),
            ]);
          },
        });
        continue;
      }

      // Horizontal rule --- / ***
      if (/^([-*_])\1{2,}$/.test(trimmed)) {
        i += 1;
        blocks.push({
          key: `hr:${trimmed}`,
          build: () => el("hr", { className: "chat-md-hr" }),
        });
        continue;
      }

      // Blockquote >
      if (trimmed.startsWith("> ")) {
        const bqLines = [];
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          bqLines.push(lines[i].trim().replace(/^>\s?/, ""));
          i += 1;
        }
        const bqText = bqLines.join(" ");
        blocks.push({
          key: `bq:${bqText}`,
          build: (onCitationClick) => {
            const bq = el("blockquote", { className: "chat-md-quote" });
            appendInlineMarkdown(bq, bqText, onCitationClick);
            return bq;
          },
        });
        continue;
      }

      // Headings # / ## / ### / ####
      const headMatch = trimmed.match(/^(#{1,4})\s+(.+)$/);
      if (headMatch) {
        const level = Math.min(4, Math.max(1, headMatch[1].length));
        const headText = headMatch[2];
        i += 1;
        blocks.push({
          key: `h${level}:${headText}`,
          build: (onCitationClick) => {
            const hEl = el(`h${Math.min(5, level + 1)}`, { className: `chat-md-h chat-md-h${level}` });
            appendInlineMarkdown(hEl, headText, onCitationClick);
            return hEl;
          },
        });
        continue;
      }

      // Markdown table
      if (isTableStartAt(i)) {
        const parseRow = (r) =>
          r
            .trim()
            .replace(/^\|/, "")
            .replace(/\|$/, "")
            .split("|")
            .map((c) => c.trim());
        const headers = parseRow(trimmed);
        i += 2; // skip header + separator
        const bodyRows = [];
        while (i < lines.length && lines[i].trim().startsWith("|")) {
          bodyRows.push(parseRow(lines[i]));
          i += 1;
        }
        const key = `tbl:${lines.slice(startIdx, i).join("\n")}`;
        blocks.push({
          key,
          build: (onCitationClick) => {
            const thead = el(
              "thead",
              null,
              el(
                "tr",
                null,
                headers.map((h) => {
                  const th = el("th");
                  appendInlineMarkdown(th, h, onCitationClick);
                  return th;
                })
              )
            );
            const tbody = el(
              "tbody",
              null,
              bodyRows.map((row) =>
                el(
                  "tr",
                  null,
                  headers.map((hText, colIdx) => {
                    const value = el("span", { className: "chat-md-cell" });
                    appendInlineMarkdown(value, row[colIdx] || "—", onCitationClick);
                    return el("td", { "data-label": String(hText || "") }, value);
                  })
                )
              )
            );
            return el("div", { className: "chat-md-table-wrap" }, el("table", { className: "chat-md-table" }, [thead, tbody]));
          },
        });
        continue;
      }

      // Unordered list
      if (/^[-*]\s+/.test(trimmed)) {
        const items = [];
        while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
          items.push(lines[i].trim().replace(/^[-*]\s+/, ""));
          i += 1;
        }
        const key = `ul:${items.join("\n")}`;
        blocks.push({
          key,
          build: (onCitationClick) => {
            const ul = el("ul", { className: "chat-md-list" });
            for (let k = 0; k < items.length; k += 1) {
              const li = el("li");
              appendInlineMarkdown(li, items[k], onCitationClick);
              ul.appendChild(li);
            }
            return ul;
          },
        });
        continue;
      }

      // Ordered list
      if (/^\d+\.\s+/.test(trimmed)) {
        const items = [];
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          items.push(lines[i].trim().replace(/^\d+\.\s+/, ""));
          i += 1;
        }
        const key = `ol:${items.join("\n")}`;
        blocks.push({
          key,
          build: (onCitationClick) => {
            const ol = el("ol", { className: "chat-md-list" });
            for (let k = 0; k < items.length; k += 1) {
              const li = el("li");
              appendInlineMarkdown(li, items[k], onCitationClick);
              ol.appendChild(li);
            }
            return ol;
          },
        });
        continue;
      }

      // Paragraph (accumulate consecutive plain lines; guaranteed to consume at least 1 line even on partial streaming tokens)
      const paraLines = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !lines[i].trim().startsWith("```") &&
        !/^([-*_])\1{2,}$/.test(lines[i].trim()) &&
        !lines[i].trim().startsWith("> ") &&
        !/^(#{1,4})\s+/.test(lines[i].trim()) &&
        !/^[-*]\s+/.test(lines[i].trim()) &&
        !/^\d+\.\s+/.test(lines[i].trim()) &&
        !isTableStartAt(i)
      ) {
        paraLines.push(lines[i].trim());
        i += 1;
      }
      if (!paraLines.length && i < lines.length) {
        paraLines.push(lines[i].trim());
        i += 1;
      }
      const paraText = paraLines.join(" ");
      blocks.push({
        key: `p:${paraText}`,
        build: (onCitationClick) => {
          const p = el("p");
          appendInlineMarkdown(p, paraText, onCitationClick);
          return p;
        },
      });
    }

    return blocks;
  }

  function attachStreamCaret(targetParent, caretNode) {
    const lastBlock = targetParent.lastElementChild;
    if (lastBlock && (lastBlock.tagName === "P" || lastBlock.classList.contains("chat-md-h"))) {
      lastBlock.appendChild(caretNode);
    } else {
      targetParent.appendChild(caretNode);
    }
  }

  function renderMarkdownToNode(container, markdownText, opts) {
    if (!container) return;
    const o = opts || {};
    const raw = String(markdownText || "").replace(/\r\n/g, "\n");
    const blocks = parseMarkdownBlocks(raw);
    const prev = markdownBlockCache ? markdownBlockCache.get(container) : null;

    if (prev && prev.caret && prev.caret.parentNode) {
      prev.caret.remove();
    }

    // Incremental block-cached path: freeze unchanged prefix blocks in-place and patch only the trailing block(s).
    if (prev && prev.blocks.length > 0 && container.childNodes.length === prev.blocks.length) {
      let common = 0;
      const limit = Math.min(prev.blocks.length, blocks.length);
      while (
        common < limit &&
        prev.blocks[common].key === blocks[common].key &&
        container.childNodes[common] === prev.blocks[common].node
      ) {
        common += 1;
      }
      // Verify the retained prefix matches live children before patching in place.
      if (common > 0) {
        while (container.childNodes.length > common) {
          container.lastChild.remove();
        }
        const nextBlocks = prev.blocks.slice(0, common);
        if (common < blocks.length) {
          const tailFrag = document.createDocumentFragment();
          for (let k = common; k < blocks.length; k += 1) {
            const node = blocks[k].build(o.onCitationClick);
            nextBlocks.push({ key: blocks[k].key, node });
            tailFrag.appendChild(node);
          }
          container.appendChild(tailFrag);
        }
        if (o.streaming) {
          const caret = prev.caret || el("span", { className: "ed-caret", "aria-hidden": "true" });
          attachStreamCaret(container, caret);
          if (markdownBlockCache) markdownBlockCache.set(container, { blocks: nextBlocks, caret });
        } else if (markdownBlockCache) {
          markdownBlockCache.delete(container);
        }
        return;
      }
    }

    // Full render path (initial paint, stored turns, or non-prefix replacement)
    const frag = document.createDocumentFragment();
    const builtBlocks = [];
    for (let k = 0; k < blocks.length; k += 1) {
      const node = blocks[k].build(o.onCitationClick);
      builtBlocks.push({ key: blocks[k].key, node });
      frag.appendChild(node);
    }

    let caret = null;
    if (o.streaming) {
      caret = (prev && prev.caret) || el("span", { className: "ed-caret", "aria-hidden": "true" });
      attachStreamCaret(frag, caret);
    }

    container.replaceChildren(frag);
    if (markdownBlockCache) {
      if (o.streaming) {
        markdownBlockCache.set(container, { blocks: builtBlocks, caret });
      } else {
        markdownBlockCache.delete(container);
      }
    }
  }

  /* 2. Answer skeleton before the first token. It exists only inside a live turn and is removed
     on the first delta, done or error, so no shimmer survives a settled turn. */
  function createAnswerSkeleton() {
    return el("div", { className: "ed-skel", "aria-label": tUi("응답 준비 중", "Preparing response"), role: "status", "aria-busy": "true" }, [
      el("span", { className: "ed-skel-line", style: "--w:86%;--i:0", "aria-hidden": "true" }),
      el("span", { className: "ed-skel-line", style: "--w:97%;--i:1", "aria-hidden": "true" }),
      el("span", { className: "ed-skel-line", style: "--w:64%;--i:2", "aria-hidden": "true" }),
    ]);
  }

  /* 3. Low-latency rAF-coalesced stream buffer.
     - Incremental SSE tokens paint on the very next animation frame with zero artificial typewriter lag.
     - Single-shot synthetic bursts (>= 240 chars on first chunk) glide smoothly over <= 220ms using elapsed time (dt),
       never stalling on low-FPS displays. */
  const liveStreamBuffers = new Set();
  document.addEventListener("visibilitychange", () => {
    liveStreamBuffers.forEach((buf) => buf.onVisibility());
  });

  function createSmoothStreamBuffer(proseNode, scrollerNode, onCitationClick) {
    let targetText = "";
    let displayedLen = 0;
    let rafId = null;
    let active = true;
    let aborted = false;
    let firstChunkReceived = false;
    let syntheticBurst = false;
    let burstDeadlineTs = 0;
    let lastFrameTs = 0;
    let drainResolvers = [];
    let api = null;

    const nowMs = () =>
      window.performance && typeof window.performance.now === "function"
        ? window.performance.now()
        : Date.now();

    const release = () => {
      if (api) liveStreamBuffers.delete(api);
    };
    const resolveDrainers = () => {
      const list = drainResolvers;
      drainResolvers = [];
      list.forEach((fn) => {
        try { fn(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
      });
    };

    const scrollIfNearBottom = () => {
      if (!scrollerNode) return;
      const nearBottom = scrollerNode.scrollHeight - scrollerNode.scrollTop - scrollerNode.clientHeight < 180;
      if (nearBottom) scrollerNode.scrollTop = scrollerNode.scrollHeight;
    };

    const stopFrame = () => {
      if (!rafId) return;
      window.cancelAnimationFrame(rafId);
      rafId = null;
    };
    const paintAll = (streaming) => {
      displayedLen = targetText.length;
      renderMarkdownToNode(proseNode, targetText, { streaming, onCitationClick });
      scrollIfNearBottom();
    };

    const renderFrame = (ts) => {
      rafId = null;
      if (aborted) {
        resolveDrainers();
        release();
        return;
      }
      const remaining = targetText.length - displayedLen;
      if (remaining > 0) {
        if (syntheticBurst && !preferReducedMotion() && active && ts < burstDeadlineTs) {
          const dt = lastFrameTs ? Math.max(8, Math.min(80, ts - lastFrameTs)) : 16;
          const timeLeft = Math.max(16, burstDeadlineTs - ts);
          let step = Math.ceil((remaining * dt) / timeLeft);
          step = Math.min(remaining, Math.max(24, step));
          const endPos = displayedLen + step;
          if (endPos < targetText.length) {
            const look = targetText.slice(endPos, endPos + 6);
            const ws = look.search(/[\s\n.,·]/);
            if (ws > 0 && ws <= 5) step += ws;
          }
          displayedLen = Math.min(targetText.length, displayedLen + step);
        } else {
          // Real live SSE streaming: flush everything received so far on this frame (zero artificial lag)
          syntheticBurst = false;
          displayedLen = targetText.length;
        }
        lastFrameTs = ts;
        const doneNow = !active && displayedLen >= targetText.length;
        renderMarkdownToNode(
          proseNode,
          displayedLen >= targetText.length ? targetText : targetText.slice(0, displayedLen),
          {
            streaming: !doneNow,
            onCitationClick,
          }
        );
        scrollIfNearBottom();
        if (displayedLen < targetText.length) {
          rafId = window.requestAnimationFrame(renderFrame);
        } else if (!active) {
          resolveDrainers();
          release();
        }
      } else if (!active) {
        if (firstChunkReceived || targetText.length > 0) paintAll(false);
        resolveDrainers();
        release();
      }
    };

    const schedule = () => {
      if (!rafId && !document.hidden) rafId = window.requestAnimationFrame(renderFrame);
    };

    api = {
      push(chunk) {
        if (aborted) return;
        const s = String(chunk || "");
        if (!s) return;
        if (!firstChunkReceived && s.length >= 240 && !preferReducedMotion()) {
          syntheticBurst = true;
          burstDeadlineTs = nowMs() + 220;
        } else if (firstChunkReceived && syntheticBurst) {
          // Second incremental chunk proves live streaming; switch immediately to 0-lag flush
          syntheticBurst = false;
        }
        firstChunkReceived = true;
        targetText += s;
        schedule();
      },
      finish(finalAnswer, opts) {
        active = false;
        syntheticBurst = false;
        if (aborted) return Promise.resolve();
        const forceReplace = Boolean(opts && opts.forceReplace);
        const hasFinal = typeof finalAnswer === "string" && finalAnswer.length > 0;
        const contentReplaced = hasFinal && (forceReplace || finalAnswer !== targetText);
        if (contentReplaced) {
          targetText = finalAnswer;
          firstChunkReceived = true;
        }
        stopFrame();
        if (firstChunkReceived || targetText.length > 0) {
          paintAll(false);
        }
        resolveDrainers();
        release();
        return Promise.resolve();
      },
      abort(fallbackMsg) {
        aborted = true;
        active = false;
        stopFrame();
        const shown = targetText.slice(0, displayedLen) || fallbackMsg || "";
        renderMarkdownToNode(proseNode, shown, { streaming: false, onCitationClick });
        resolveDrainers();
        release();
      },
      /* Hidden tab: stop the frame loop. Visible again: show what arrived at once, then resume. */
      onVisibility() {
        if (aborted) return;
        if (document.hidden) {
          stopFrame();
          if (!active) {
            paintAll(false);
            resolveDrainers();
            release();
          }
          return;
        }
        if (targetText.length > displayedLen && firstChunkReceived) paintAll(active);
      },
      getText() {
        return targetText;
      },
      hasContent() {
        return firstChunkReceived;
      },
    };
    liveStreamBuffers.add(api);
    return api;
  }

  /* 4. Run-record step documents (ontology IQL lookups, ledger SQL, public prompts).
     Each document carries a language badge and a copy button. Tokens are painted on first
     open, so a collapsed document costs one text node. */
  function buildCodeDisclosure(label, codeText, metaText, opts) {
    const o = opts || {};
    const text = String(codeText || "");
    const info = resolveCodeLang(o.lang || "", text);
    const copyBtn = el("button", { type: "button", className: "ed-copy", "aria-label": tUi(`${info.label} 복사`, `Copy ${info.label}`) }, tUi("복사", "Copy"));
    copyBtn.addEventListener("click", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      copyWithFeedback(text, copyBtn, tUi("복사", "Copy"));
    });
    const codeEl = el("code", null, text);
    const details = el(
      "details",
      { className: `ed-code${o.sub ? " ed-code-sub" : ""}`, "data-lang": info.key, open: Boolean(o.open) },
      [
        el("summary", null, [
          el("span", { className: "ed-chev", "aria-hidden": "true" }),
          el("span", { className: "ed-lang", "data-lang": info.key }, info.label),
          el("span", { className: "ed-code-label" }, label),
          o.note ? el("span", { className: "ed-code-note" }, o.note) : null,
          metaText ? el("span", { className: "ed-code-meta" }, metaText) : null,
          copyBtn,
        ]),
        el("pre", { className: "ed-code-pre ed-hl", "data-lang": info.key }, codeEl),
        o.after instanceof Node ? o.after : null,
      ]
    );
    let painted = false;
    const paint = () => {
      if (painted || !details.open) return;
      painted = true;
      paintHighlight(codeEl, text, info.key);
    };
    details.addEventListener("toggle", paint);
    paint();
    return details;
  }

  /* Ontology lookups are IQL in FDAI. A step in the ontology phase, or a query whose stage is
     in the ontology family, renders with the IQL badge. A stage that names another ledger
     (incidents, audit) keeps SQL even inside an ontology step. */
  function isOntologyQuery(q, phase) {
    const stage = String((q && q.stage) || "").trim().toLowerCase();
    if (stage.startsWith("ontology")) return true;
    if (stage && STAGE_FAMILY[stage] && STAGE_FAMILY[stage] !== "ontology") return false;
    const ph = String(phase || "").trim().toLowerCase();
    return ph === "ontology_query" || ph === "ontology";
  }

  /* `q.iql` is shown verbatim. When the server recorded only `q.sql`, the IQL shown is a
     read-only rendering derived from that statement and labelled as such; the recorded SQL
     stays one fold below it, unmodified. */
  function buildQueryDisclosure(q, phase, metaText, label) {
    if (!q || typeof q !== "object") return null;
    const sql = publicText(q.sql);
    const iql = publicText(q.iql);
    const name = String(label || q.title || q.stage || "조회");
    if (!isOntologyQuery(q, phase)) {
      if (sql) return buildCodeDisclosure(name, sql, metaText, { lang: "sql" });
      return iql ? buildCodeDisclosure(name, iql, metaText, { lang: "iql", note: "읽기 전용" }) : null;
    }
    if (iql) {
      return buildCodeDisclosure(name, iql, metaText, {
        lang: "iql",
        note: "읽기 전용",
        after: sql ? buildCodeDisclosure("원문 SQL (서버 실행문)", sql, "", { lang: "sql", sub: true }) : null,
      });
    }
    if (!sql) return null;
    return buildCodeDisclosure(name, deriveIqlFromSql(sql, q.stage), metaText, {
      lang: "iql",
      note: "읽기 전용 · SQL 기준 표현",
      after: buildCodeDisclosure("원문 SQL (서버 실행문)", sql, "", { lang: "sql", sub: true }),
    });
  }

  /* Shared step body (summary, pills, SQL, prompt). `strict` renders a missing row count or
     duration as the explicit unknown label instead of a zero default. Only public fields of
     the recorded step are shown; nothing else is stringified. */
  function buildTrajectoryStepBodyNodes(step, strict) {
    const summary = softenCopy(String(step.summary || ""));
    const bodyNodes = [];
    const pillRow = (pills) =>
      el(
        "div",
        { className: "ed-pills" },
        pills.map((text) => el("span", { className: "ed-pill" }, text))
      );
    if (summary) {
      bodyNodes.push(el("p", { className: "ed-rr-step-sum" }, summary));
    }

    // Intent & scope details
    if (step.details && typeof step.details === "object") {
      const d = step.details;
      const pills = [];
      if (d.intent) pills.push(`의도: ${d.intent}`);
      if (d.tier) pills.push(`티어: ${String(d.tier).toUpperCase()}`);
      if (d.mode) pills.push(`모드: ${d.mode === "discussion" ? "에이전트 토론" : "운영자"}`);
      if (Array.isArray(d.keywords) && d.keywords.length) {
        pills.push(`키워드: ${d.keywords.join(", ")}`);
      }
      if (d.policy_guard) {
        pills.push(d.policy_guard === "read_only_mutation_blocked" ? "정책 가드: 변경 차단" : "정책 가드: 조회 전용");
      }
      if (pills.length) bodyNodes.push(pillRow(pills));
    }

    // Ontology lookups read as IQL; policy / incident / audit ledger lookups stay SQL.
    if (Array.isArray(step.queries) && step.queries.length) {
      step.queries.forEach((q) => {
        if (!q || typeof q !== "object") return;
        const meta = strict
          ? `${formatCount(q.row_count)} · ${formatDurationMs(q.duration_ms)}`
          : `${q.row_count ?? 0}건 · ${q.duration_ms ?? 0}ms`;
        const doc = buildQueryDisclosure(q, step.phase, meta, q.title || q.stage || "온톨로지 조회");
        if (doc) bodyNodes.push(doc);
      });
    }

    // Prompt assembly (system prompt + grounding context + user prompt)
    if (step.prompt && typeof step.prompt === "object") {
      const pr = step.prompt;
      const pills = [];
      if (pr.model_route) pills.push(softenCopy(String(pr.model_route)));
      if (pr.history_turns != null) pills.push(`이전 대화 ${pr.history_turns}턴`);
      if (pills.length) bodyNodes.push(pillRow(pills));
      if (pr.system_prompt) {
        bodyNodes.push(
          buildCodeDisclosure("System Prompt (안전 경계 · 그라운딩 규칙)", pr.system_prompt, "system", { lang: "prompt" })
        );
      }
      if (pr.grounding_context) {
        bodyNodes.push(
          buildCodeDisclosure("Grounding Context (온톨로지 · 인시던트 실측 주입)", pr.grounding_context, "context", {
            lang: "prompt",
          })
        );
      }
      if (pr.user_prompt) {
        bodyNodes.push(buildCodeDisclosure("User Prompt (입력 질의)", pr.user_prompt, "user", { lang: "prompt" }));
      }
    }

    return bodyNodes;
  }

  /* 4b. Typed presentation model shared by the run record and the live reference rail.
     Every label renders a recorded event field. A missing field renders the explicit unknown
     label; nothing is defaulted to zero or inferred. Text is written with textContent only. */
  const UI_TEXT = {
    en: {
      unknown: "Unknown",
      stateDone: "Done",
      stateRunning: "In progress",
      stateFailed: "Failed",
      stateWaiting: "Waiting",
      stateUnknown: "Unknown",
      countItems: "{n}",
      countRows: "{n} rows",
      runRecord: "Run record",
      rrPreparing: "Preparing evidence lookup",
      rrSettled: "{n} steps recorded",
      rrSettledFailed: "{n} steps recorded · {f} failed",
      rrFailed: "Response connection error · {n} steps recorded",
      rrAborted: "Stopped · {n} steps recorded",
      rrProgress: "Step progress",
      rrProgressText: "{done} of {total} steps done",
      rrProgressTextOpen: "{done} steps done · total step count unknown",
      refsCount: "{n} lookups",
      factSteps: "Steps done",
      factDuration: "Recorded duration",
      factReads: "Reference lookups",
      factTokens: "Actual tokens",
      factModels: "Models used",
      factRoute: "Response route",
      noLlmCall: "No LLM call",
      share: "{p}% of recorded duration",
      refsLive: "Referencing now",
      refsDone: "Referenced content",
      refsIncomplete: "Referenced content (response incomplete)",
      refsPreparing: "Preparing lookup",
      refsCited: "{n} cited sources",
      refsEmpty: "No reference lookup was recorded for this answer.",
      stage_ontology_resources: "Ontology resources",
      stage_ontology_links: "Ontology links",
      stage_incidents: "Incidents",
      stage_audit_log: "Audit ledger",
      panel_ontology: "Ontology",
      panel_rules: "Rules",
      panel_audit: "Audit ledger",
      "panel_code-security": "Code security",
      panel_incidents: "Incidents",
      panel_live: "Live observation",
      "panel_hil-queue": "Approvals",
      panel_trace: "Trace",
      "panel_blast-radius": "Blast radius",
    },
    ko: {
      unknown: "알 수 없음",
      stateDone: "완료",
      stateRunning: "진행 중",
      stateFailed: "실패",
      stateWaiting: "대기",
      stateUnknown: "알 수 없음",
      countItems: "{n}건",
      countRows: "{n}건",
      runRecord: "실행 기록",
      rrPreparing: "자료 조회 준비 중",
      rrSettled: "{n}단계 기록됨",
      rrSettledFailed: "{n}단계 기록됨 · 실패 {f}",
      rrFailed: "응답 연결 오류 · 기록된 단계 {n}개",
      rrAborted: "중단됨 · 기록된 단계 {n}개",
      rrProgress: "단계 진행",
      rrProgressText: "{total}단계 중 {done}단계 완료",
      rrProgressTextOpen: "{done}단계 완료 · 전체 단계 수 알 수 없음",
      refsCount: "조회 {n}건",
      factSteps: "완료 단계",
      factDuration: "소요 시간",
      factReads: "참조 조회",
      factTokens: "실측 토큰",
      factModels: "사용 모델",
      factRoute: "응답 경로",
      noLlmCall: "LLM 미호출",
      share: "기록된 소요의 {p}%",
      refsLive: "참조 중인 내용",
      refsDone: "참조한 내용",
      refsIncomplete: "참조한 내용 (응답 미완료)",
      refsPreparing: "조회 준비 중",
      refsCited: "인용 출처 {n}건",
      refsEmpty: "이 답변에 기록된 참조 조회가 없습니다.",
      stage_ontology_resources: "연결 자산",
      stage_ontology_links: "자산 관계",
      stage_incidents: "장애 현황",
      stage_audit_log: "운영 이력",
      panel_ontology: "자산 관계",
      panel_rules: "운영 규칙",
      panel_audit: "운영 이력",
      "panel_code-security": "코드 보안",
      panel_incidents: "인시던트",
      panel_live: "실시간 관측",
      "panel_hil-queue": "승인 요청",
      panel_trace: "추적",
      "panel_blast-radius": "영향 반경",
    },
  };

  /* Judgment-flow, step-record, and evidence-detail labels. Absent data reads as not measured. */
  Object.assign(UI_TEXT.en, {
    notMeasured: "Not measured",
    notRecorded: "Not recorded",
    shareOrder: "{p}% of recorded duration · placed in recorded order (start time not measured)",
    flowLabel: "Judgment flow",
    flowGather: "Evidence",
    flowJudge: "Judgment",
    flowRespond: "Response",
    flowVerify: "Verification",
    flowLookups: "{n} lookups",
    flowChars: "{n} chars",
    flowMeasured: "Evidence measured",
    flowCited: "{n} cited",
    flowInterrupted: "Interrupted",
    flowNoExec: "Read-only · nothing executed",
    flowBlocked: "Change blocked · nothing executed",
    flowExecUnknown: "Execution result not measured",
    flowVerifyHint: "Answer evidence check only. It does not mean an action ran or succeeded.",
    factExecution: "Execution",
    ioSummary: "Step record",
    ioKeys: "Input · References · Model call · Response · Duration · Tokens · Error",
    ioInput: "Input",
    ioRefs: "References",
    ioModel: "Model call",
    ioResponse: "Response",
    ioTime: "Duration",
    ioTokens: "Tokens",
    ioError: "Error",
    ioNoError: "No error recorded",
    ioErrorMissing: "Failed · error detail not recorded",
    ioTokensEst: "~{n} (estimated input)",
    ioTokensInOut: "in {i} · out {o}",
    ioPromptBelow: "User prompt (full text below)",
    ioIntent: "Intent: {v}",
    evDetail: "Evidence detail",
    evKind: "Type",
    evRef: "Reference ID",
    evState: "Measurement",
    evMeasured: "Measured",
    evBody: "Evidence content",
    evBodyMissing: "No evidence body was recorded with this citation. Open the original to read it.",
    evClaims: "Answer claims using this evidence ({n})",
    evNoClaims: "No sentence in the answer cites this evidence.",
    evClaimCount: "{n} claims",
    evF_screen: "Screen",
    evF_resource_id: "Resource",
    evF_rule_id: "Rule",
    evF_policy_id: "Policy",
    evF_observed_at: "Observed at",
    evF_recorded_at: "Recorded at",
    evF_source: "Source",
  });
  Object.assign(UI_TEXT.ko, {
    notMeasured: "미측정",
    notRecorded: "미기록",
    shareOrder: "기록된 소요의 {p}% · 기록 순서 기준 배치(시작 시각 미측정)",
    flowLabel: "판단 흐름",
    flowGather: "자료 수집",
    flowJudge: "판단",
    flowRespond: "응답",
    flowVerify: "검증",
    flowLookups: "조회 {n}건",
    flowChars: "{n}자",
    flowMeasured: "실측 확인",
    flowCited: "인용 {n}건",
    flowInterrupted: "중단됨",
    flowNoExec: "조회 전용 · 실행 없음",
    flowBlocked: "변경 차단 · 실행 없음",
    flowExecUnknown: "실행 결과 미측정",
    flowVerifyHint: "답변 내용을 출처와 대조해 확인한 상태입니다. 실제 실행 성공을 뜻하지 않습니다.",
    factExecution: "실행",
    ioSummary: "단계 기록",
    ioKeys: "입력 · 참조 · 모델 호출 · 응답 · 시간 · 토큰 · 오류",
    ioInput: "입력",
    ioRefs: "참조",
    ioModel: "모델 호출",
    ioResponse: "응답",
    ioTime: "시간",
    ioTokens: "토큰",
    ioError: "오류",
    ioNoError: "기록된 오류 없음",
    ioErrorMissing: "실패 · 오류 내용 미기록",
    ioTokensEst: "추정 입력 ~{n}",
    ioTokensInOut: "입력 {i} · 출력 {o}",
    ioPromptBelow: "User Prompt (아래 전문)",
    ioIntent: "의도: {v}",
    evDetail: "출처 상세",
    evKind: "자료 종류",
    evRef: "참조 ID",
    evState: "측정 상태",
    evMeasured: "실측",
    evBody: "자료 내용",
    evBodyMissing: "이 인용에는 자료 본문이 기록되지 않았습니다. 원본 보기에서 확인하세요.",
    evClaims: "이 출처를 인용한 답변 문장 ({n})",
    evNoClaims: "답변 본문에 이 출처를 인용한 문장이 없습니다.",
    evClaimCount: "주장 {n}",
    evF_screen: "화면",
    evF_resource_id: "리소스",
    evF_rule_id: "규칙",
    evF_policy_id: "정책",
    evF_observed_at: "관측 시각",
    evF_recorded_at: "기록 시각",
    evF_source: "출처",
  });

  /* Reference track, sources, verification badge and run-record bar labels. */
  Object.assign(UI_TEXT.en, {
    fam_ontology: "Ontology",
    fam_rules: "Rules",
    fam_incidents: "Incidents",
    fam_audit: "Audit ledger",
    fam_code_security: "Code security",
    fam_live: "Live observation",
    fam_approvals: "Approvals",
    fam_other: "Other lookups",
    famCited: "cited {n}",
    refsRows: "{n} rows",
    refRows: "Result rows",
    refStep: "Recorded step",
    refState: "Step status",
    srcTitle: "Sources",
    refQuery: "Read-only query",
    srcCount: "{n}",
    srcOpen: "Open original",
    followTitle: "Continue with",
    vfVerified: "Verified",
    vfPassed: "Verified",
    vfRetriedPassed: "Reviewed & verified",
    vfSafeSummary: "Showing confirmed data only",
    vfL0Offline: "Built-in docs · live offline",
    vfSoftNoteBadge: "Verified · note added",
    vfEpObserved: "Observed data",
    vfEpAbsence: "Verified absent",
    vfEpInference: "Data-based inference",
    vfEpForecast: "Trend forecast",
    vfEpUnmeasured: "Uncollected scope",
    vfReasonPassed: "Confirmed against current operational data",
    vfReasonSoft: "Confirmed with an automatic inference or forecast note",
    vfReasonRetried: "Confirmed after one automatic review",
    vfReasonFallback: "Some details could not be confirmed; showing confirmed data only",
    vfTechDetails: "Technical details",
    vfDenied: "Change blocked · read-only",
    vfMeasured: "Evidence measured",
    vfClaims: "{n} claims",
    vfSources: "{n} sources",
    vfChecks: "checks {d}/{t}",
    vfChecksLabel: "Checks",
    vfStatus: "Answer check",
    vfAuthority: "Authority",
    vfReason: "Details",
    vfRefs: "Evidence references",
    vfFailed: "Failed claims",
    vfNoRecord: "No verification record was delivered with this answer.",
    vfMeasuredSummary: "Grounded in live read-only operational ledger records.",
    rrTraceOff:
      "Model call tracing is off, so this record shows step summaries only. Turn it on in Settings > Display to see per-step IQL/SQL, public prompts, inputs and outputs.",
    mDuration: "recorded",
    mReads: "lookups",
    mSteps: "steps",
    mTokens: "tokens",
    offsetOrder: "Relative position by cumulative recorded duration (start time not measured)",
  });
  Object.assign(UI_TEXT.ko, {
    fam_ontology: "자산 관계",
    fam_rules: "운영 규칙",
    fam_incidents: "장애 현황",
    fam_audit: "운영 이력",
    fam_code_security: "코드 보안",
    fam_live: "실시간 관측",
    fam_approvals: "승인 요청",
    fam_other: "기타 조회",
    famCited: "인용 {n}",
    refsRows: "{n}행",
    refRows: "결과 행",
    refStep: "기록 단계",
    refState: "단계 상태",
    srcTitle: "참고 출처",
    refQuery: "읽기 전용 조회문",
    srcCount: "{n}건",
    srcOpen: "원본 보기",
    followTitle: "이어서 묻기",
    vfVerified: "근거 확인됨",
    vfPassed: "근거 확인됨",
    vfRetriedPassed: "자동 보완 완료",
    vfSafeSummary: "확인된 데이터만 표시",
    vfL0Offline: "내장 문서 기준 · 실시간 미연결",
    vfSoftNoteBadge: "근거 확인됨 · 안내 보완",
    vfEpObserved: "운영 데이터",
    vfEpAbsence: "미구성 확인",
    vfEpInference: "운영 데이터 추론",
    vfEpForecast: "추세 전망",
    vfEpUnmeasured: "미수집 경계",
    vfReasonPassed: "현재 운영 데이터와 대조해 확인했습니다",
    vfReasonSoft: "추론·전망 안내 문구를 자동 보완해 확인했습니다",
    vfReasonRetried: "1회 자동 보완 후 운영 데이터와 일치함을 확인했습니다",
    vfReasonFallback: "일부 내용을 바로 확인할 수 없어 확인된 데이터만 표시했습니다",
    vfTechDetails: "기술 상세",
    vfDenied: "변경 차단 · 조회 전용",
    vfMeasured: "실측 확인",
    vfClaims: "주장 {n}",
    vfSources: "출처 {n}",
    vfChecks: "검사 {d}/{t}",
    vfChecksLabel: "검사",
    vfStatus: "답변 확인 상태",
    vfAuthority: "검증 주체",
    vfReason: "확인 사유",
    vfRefs: "참고 자료",
    vfFailed: "실패한 주장",
    vfNoRecord: "이 응답에는 검증 기록이 전달되지 않았습니다.",
    vfMeasuredSummary: "실측 운영 원장 및 조회 전용 경계 기준으로 응답을 구성했습니다.",
    rrTraceOff:
      "모델 호출 추적이 꺼져 있어 단계 요약만 표시합니다. 설정 > 표시에서 켜면 단계별 IQL/SQL · 공개 프롬프트 · 입력/출력을 볼 수 있습니다.",
    mDuration: "기록 소요",
    mReads: "조회",
    mSteps: "단계",
    mTokens: "토큰",
    offsetOrder: "기록 순서 누적 소요 기준 상대 위치(시작 시각 미측정)",
  });

  function uiLocale() {
    return String(document.documentElement.lang || "").toLowerCase().startsWith("en") ? "en" : "ko";
  }

  function hasText(key) {
    return Object.prototype.hasOwnProperty.call(UI_TEXT.en, key);
  }

  function tx(key, vars) {
    const table = UI_TEXT[uiLocale()] || UI_TEXT.en;
    let out = Object.prototype.hasOwnProperty.call(table, key) ? table[key] : hasText(key) ? UI_TEXT.en[key] : String(key);
    if (vars && typeof vars === "object") {
      Object.keys(vars).forEach((name) => {
        out = out.split(`{${name}}`).join(String(vars[name]));
      });
    }
    return out;
  }

  const STATUS_ALIASES = {
    done: ["done", "complete", "completed", "ok", "success", "succeeded"],
    running: ["running", "active", "in_progress", "in-progress", "streaming", "started"],
    failed: ["failed", "failure", "error", "errored", "timeout", "timed_out"],
    waiting: ["pending", "queued", "waiting"],
  };
  const STATE_LABEL_KEYS = {
    done: "stateDone",
    running: "stateRunning",
    failed: "stateFailed",
    waiting: "stateWaiting",
    unknown: "stateUnknown",
  };

  /* Closed state model for a recorded step: done | running | failed | waiting | unknown.
     Exact machine values only; an absent or unrecognized status is unknown, never done. */
  function normalizeStatus(raw) {
    const value = raw == null ? "" : String(raw).trim().toLowerCase();
    if (!value) return "unknown";
    const found = Object.keys(STATUS_ALIASES).find((state) => STATUS_ALIASES[state].includes(value));
    return found || "unknown";
  }

  function stateLabel(state, raw) {
    const label = tx(STATE_LABEL_KEYS[state] || "stateUnknown");
    const rawText = raw == null ? "" : String(raw).trim();
    return state === "unknown" && rawText ? `${label} · ${rawText}` : label;
  }

  function finiteOrNull(value) {
    if (typeof value === "number") return Number.isFinite(value) ? value : null;
    if (typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value))) return Number(value);
    return null;
  }

  function textOrUnknown(value) {
    const text = value == null ? "" : String(value).trim();
    return text || tx("unknown");
  }

  function formatDurationMs(value) {
    const n = finiteOrNull(value);
    if (n === null || n < 0) return tx("unknown");
    return n >= 1000 ? `${(n / 1000).toFixed(2)}s` : `${Math.round(n)}ms`;
  }

  function formatCount(value) {
    const n = finiteOrNull(value);
    return n === null || n < 0 ? tx("unknown") : tx("countRows", { n });
  }

  function catalogLabel(prefix, raw) {
    const value = raw == null ? "" : String(raw).trim();
    if (!value) return tx("unknown");
    const key = `${prefix}_${value}`;
    return hasText(key) ? tx(key) : value;
  }

  function readTracePrefs() {
    let prefs = {};
    try {
      prefs = (window.fdaiV1Prefs && typeof window.fdaiV1Prefs.get === "function" && window.fdaiV1Prefs.get()) || {};
    } catch (_e) {
      prefs = {};
    }
    // Same default rule as the Settings switches: an explicit browser preference wins, otherwise on.
    return {
      runRecord: prefs.captureModelTrace !== false,
      collapsed: prefs.collapseChatTrace !== false,
      showTokens: prefs.showTokenUsage !== false,
    };
  }

  const SVG_NS = "http://www.w3.org/2000/svg";
  function svgNode(tag, className, attrs) {
    const node = document.createElementNS(SVG_NS, tag);
    if (className) node.setAttribute("class", className);
    Object.keys(attrs || {}).forEach((name) => node.setAttribute(name, String(attrs[name])));
    return node;
  }

  /* One decorative glyph for every state; CSS morphs ring -> arc -> check/cross by data-state. */
  function createStateGlyph(state) {
    const svg = svgNode("svg", "", { viewBox: "0 0 16 16", width: 16, height: 16, focusable: "false" });
    svg.append(
      svgNode("circle", "ed-glyph-ring", { cx: 8, cy: 8, r: 6.25 }),
      svgNode("circle", "ed-glyph-arc", { cx: 8, cy: 8, r: 6.25 }),
      svgNode("path", "ed-glyph-check", { d: "M5 8.3l2.1 2.1L11.2 6" }),
      svgNode("path", "ed-glyph-cross", { d: "M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8" }),
      svgNode("circle", "ed-glyph-dot", { cx: 8, cy: 8, r: 1.6 })
    );
    return el("span", { className: "ed-glyph", "data-state": state || "unknown", "aria-hidden": "true" }, svg);
  }

  function stepSignature(value) {
    try {
      return JSON.stringify(value);
    } catch (_e) {
      return crypto.getRandomValues(new Uint32Array(2)).join("-");
    }
  }

  /* Motion stops while the tab is hidden; CSS pauses every chat animation on this attribute.
     Stamp already-mounted turns with data-fx-done before resuming so one-shot entrance
     animations never replay from opacity: 0 and flash blank when returning to the tab. */
  const markExistingTurnsFxDone = () => {
    document.querySelectorAll(".ed-turn, .ed-user").forEach((node) => {
      if (!node.hasAttribute("data-live")) {
        node.classList.remove("is-entering");
        node.setAttribute("data-fx-done", "true");
      }
    });
  };
  const syncMotionPause = () => {
    if (document.hidden === true) {
      document.documentElement.setAttribute("data-fx-paused", "");
      markExistingTurnsFxDone();
    } else {
      markExistingTurnsFxDone();
      document.documentElement.removeAttribute("data-fx-paused");
    }
  };
  document.addEventListener("visibilitychange", syncMotionPause);
  syncMotionPause();

  /* Only plain public text is rendered; objects and unknown shapes are never stringified. */
  function publicText(value) {
    if (typeof value === "string") return value.trim();
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
    return "";
  }

