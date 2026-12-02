/* FDAI Console v4 — Unified streaming chat engine, live reference track, run record and XSS-safe Markdown renderer.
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

  const MAX_PROMPT_CHARS = 4096;
  const MAX_SSE_BUFFER_CHARS = 512 * 1024;

  function safeInternalHref(raw, fallback) {
    const fb = fallback || "/overview/dashboard";
    const s = String(raw || "").trim();
    if (!s || !s.startsWith("/") || s.startsWith("//") || /[\u0000-\u001f\u007f]/.test(s)) {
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
      window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(rawText)
        : rawText;
    nodes.push(document.createTextNode(displayText));
    badgeEl.replaceChildren(...nodes);
  }

  function buildDeepLink(panelId, itemId) {
    const cleanItem = itemId == null ? "" : String(itemId).trim();
    if (panelId && window.fdaiV4Selection && typeof window.fdaiV4Selection.buildItemUrl === "function") {
      return safeInternalHref(window.fdaiV4Selection.buildItemUrl(panelId, cleanItem), "/overview/dashboard");
    }
    if (panelId && typeof window.fdaiPanelUrl === "function") {
      const resolved = safeInternalHref(window.fdaiPanelUrl(panelId), "/overview/dashboard");
      return cleanItem ? safeInternalHref(`${resolved}?item=${encodeURIComponent(cleanItem)}`, resolved) : resolved;
    }
    const map = {
      dashboard: "/overview/dashboard",
      "dashboard-v2": "/overview/dashboard-v2",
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
      "change-requests": "/operations/change-requests",
      "change-calendar": "/operations/change-calendar",
      onboarding: "/settings/provision?view=onboarding",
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
    if (window.fdaiV4Humanize && typeof window.fdaiV4Humanize.localClock === "function") {
      return window.fdaiV4Humanize.localClock(isoOrMs || Date.now()).slice(0, 5);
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
          if (btn) btn.textContent = "복사됨";
          reset();
        })
        .catch(() => {
          if (btn) btn.textContent = "복사 불가";
          reset();
        });
    } else if (btn) {
      btn.textContent = "복사 불가";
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

  /* 1. XSS-Safe Inline & Block Markdown Renderer (DOM APIs only) */
  function appendInlineMarkdown(parent, text, onCitationClick, depth) {
    const src = String(text || "");
    const d = depth || 0;
    const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`|\[\d+\])/g;
    let lastIdx = 0;
    let match;
    while ((match = tokenRe.exec(src)) !== null) {
      if (match.index > lastIdx) {
        parent.appendChild(document.createTextNode(src.slice(lastIdx, match.index)));
      }
      const tok = match[0];
      if (tok.startsWith("**") && tok.endsWith("**")) {
        const inner = tok.slice(2, -2);
        const strong = el("strong");
        if (d < 3 && (inner.includes("`") || /\[\d+\]/.test(inner))) {
          appendInlineMarkdown(strong, inner, onCitationClick, d + 1);
        } else {
          strong.textContent = inner;
        }
        parent.appendChild(strong);
      } else if (tok.startsWith("`") && tok.endsWith("`")) {
        parent.appendChild(el("code", { className: "chat-inline-code" }, tok.slice(1, -1)));
      } else if (tok.startsWith("[") && tok.endsWith("]")) {
        const num = tok.slice(1, -1);
        const chip = el("button", {
          type: "button",
          className: "cite-chip",
          "data-cite-ref": num,
          "aria-label": `참고 출처 ${num} 보기`,
        }, tok);
        if (typeof onCitationClick === "function") {
          chip.addEventListener("click", () => onCitationClick(num));
        }
        parent.appendChild(chip);
      }
      lastIdx = tokenRe.lastIndex;
    }
    if (lastIdx < src.length) {
      parent.appendChild(document.createTextNode(src.slice(lastIdx)));
    }
  }

  function renderMarkdownToNode(container, markdownText, opts) {
    if (!container) return;
    const o = opts || {};
    const raw = String(markdownText || "").replace(/\r\n/g, "\n");
    const lines = raw.split("\n");
    const frag = document.createDocumentFragment();
    let i = 0;

    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed) {
        i += 1;
        continue;
      }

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
        const langInfo = resolveCodeLang(lang, codeText);
        const copyBtn = el(
          "button",
          { type: "button", className: "cs-btn cs-btn-sm chat-code-copy", "aria-label": `${langInfo.label} 코드 복사` },
          "복사"
        );
        copyBtn.addEventListener("click", () => copyWithFeedback(codeText, copyBtn, "복사"));
        const codeEl = el("code", null, codeText);
        paintHighlight(codeEl, codeText, langInfo.key);
        frag.appendChild(
          el("div", { className: "chat-code-block", "data-lang": langInfo.key }, [
            el("div", { className: "chat-code-head" }, [
              el("span", { className: "cell-mono ed-lang", "data-lang": langInfo.key }, langInfo.label),
              copyBtn,
            ]),
            el("pre", { className: "ed-hl", "data-lang": langInfo.key }, codeEl),
          ])
        );
        continue;
      }

      // Horizontal rule --- / ***
      if (/^([-*_])\1{2,}$/.test(trimmed)) {
        frag.appendChild(el("hr", { className: "chat-md-hr" }));
        i += 1;
        continue;
      }

      // Blockquote >
      if (trimmed.startsWith("> ")) {
        const bqLines = [];
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          bqLines.push(lines[i].trim().replace(/^>\s?/, ""));
          i += 1;
        }
        const bq = el("blockquote", { className: "chat-md-quote" });
        appendInlineMarkdown(bq, bqLines.join(" "), o.onCitationClick);
        frag.appendChild(bq);
        continue;
      }

      // Headings # / ## / ### / ####
      const headMatch = trimmed.match(/^(#{1,4})\s+(.+)$/);
      if (headMatch) {
        const level = Math.min(4, Math.max(1, headMatch[1].length));
        const hEl = el(`h${Math.min(5, level + 1)}`, { className: `chat-md-h chat-md-h${level}` });
        appendInlineMarkdown(hEl, headMatch[2], o.onCitationClick);
        frag.appendChild(hEl);
        i += 1;
        continue;
      }

      // Markdown table
      if (trimmed.startsWith("|") && i + 1 < lines.length && /^\|\s*[-:]+/.test(lines[i + 1].trim())) {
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
        const thead = el(
          "thead",
          null,
          el(
            "tr",
            null,
            headers.map((h) => {
              const th = el("th");
              appendInlineMarkdown(th, h, o.onCitationClick);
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
                const td = el("td", { "data-label": String(hText || "") });
                appendInlineMarkdown(td, row[colIdx] || "—", o.onCitationClick);
                return td;
              })
            )
          )
        );
        frag.appendChild(el("div", { className: "chat-md-table-wrap" }, el("table", { className: "chat-md-table" }, [thead, tbody])));
        continue;
      }

      // Unordered list
      if (/^[-*]\s+/.test(trimmed)) {
        const ul = el("ul", { className: "chat-md-list" });
        while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
          const li = el("li");
          appendInlineMarkdown(li, lines[i].trim().replace(/^[-*]\s+/, ""), o.onCitationClick);
          ul.appendChild(li);
          i += 1;
        }
        frag.appendChild(ul);
        continue;
      }

      // Ordered list
      if (/^\d+\.\s+/.test(trimmed)) {
        const ol = el("ol", { className: "chat-md-list" });
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          const li = el("li");
          appendInlineMarkdown(li, lines[i].trim().replace(/^\d+\.\s+/, ""), o.onCitationClick);
          ol.appendChild(li);
          i += 1;
        }
        frag.appendChild(ol);
        continue;
      }

      // Paragraph (accumulate consecutive plain lines; guaranteed to consume at least 1 line even on partial streaming tokens)
      const isTableStartAt = (idx) =>
        idx < lines.length &&
        lines[idx].trim().startsWith("|") &&
        idx + 1 < lines.length &&
        /^\|\s*[-:]+/.test(lines[idx + 1].trim());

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
      const p = el("p");
      appendInlineMarkdown(p, paraLines.join(" "), o.onCitationClick);
      frag.appendChild(p);
    }

    if (o.streaming) {
      const caret = el("span", { className: "ed-caret", "aria-hidden": "true" });
      const lastBlock = frag.lastElementChild;
      if (lastBlock && (lastBlock.tagName === "P" || lastBlock.classList.contains("chat-md-h"))) {
        lastBlock.appendChild(caret);
      } else {
        frag.appendChild(caret);
      }
    }

    container.replaceChildren(frag);
  }

  /* 2. Answer skeleton before the first token. It exists only inside a live turn and is removed
     on the first delta, done or error, so no shimmer survives a settled turn. */
  function createAnswerSkeleton() {
    return el("div", { className: "ed-skel", "aria-label": "응답 준비 중", role: "status", "aria-busy": "true" }, [
      el("span", { className: "ed-skel-line", style: "--w:86%;--i:0", "aria-hidden": "true" }),
      el("span", { className: "ed-skel-line", style: "--w:97%;--i:1", "aria-hidden": "true" }),
      el("span", { className: "ed-skel-line", style: "--w:64%;--i:2", "aria-hidden": "true" }),
    ]);
  }

  /* 3. Smooth token stream buffer. requestAnimationFrame runs only while characters are pending:
     a settled turn schedules no frame, and a hidden tab stops the loop and catches up on return. */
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
    let lastRenderTs = 0;
    let drainResolvers = [];
    let api = null;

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

    const advanceStep = (remaining, finishing) => {
      if (preferReducedMotion()) return remaining;
      // Fast, even cadence (~700-1300 chars/sec at 60fps): never sluggish and never an instant pop
      const minStep = finishing ? 10 : 6;
      const maxStep = finishing ? 24 : 18;
      const proportional = Math.ceil(remaining * (finishing ? 0.14 : 0.18));
      let step = Math.min(remaining, Math.max(minStep, Math.min(maxStep, proportional)));
      // Snap forward 1-3 chars to complete a word boundary when near whitespace
      const endPos = displayedLen + step;
      if (endPos < targetText.length) {
        const look = targetText.slice(endPos, endPos + 4);
        const ws = look.search(/[\s\n.,·]/);
        if (ws > 0 && ws <= 3) step += ws;
      }
      return Math.min(remaining, step);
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
        displayedLen += advanceStep(remaining, !active);
        const doneNow = !active && displayedLen >= targetText.length;
        if (!lastRenderTs || ts - lastRenderTs >= 22 || doneNow) {
          lastRenderTs = ts;
          renderMarkdownToNode(proseNode, targetText.slice(0, displayedLen), {
            streaming: !doneNow,
            onCitationClick,
          });
          scrollIfNearBottom();
        }
        if (displayedLen < targetText.length) {
          rafId = window.requestAnimationFrame(renderFrame);
        } else if (!active) {
          paintAll(false);
          resolveDrainers();
          release();
        } else if (lastRenderTs !== ts) {
          // Caught up while still streaming: paint the throttled tail, then idle until the next chunk
          lastRenderTs = ts;
          paintAll(true);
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
        firstChunkReceived = true;
        targetText += s;
        schedule();
      },
      finish(finalAnswer) {
        active = false;
        if (aborted) return Promise.resolve();
        if (typeof finalAnswer === "string" && finalAnswer.length >= targetText.length) {
          targetText = finalAnswer;
          if (finalAnswer.length > 0) firstChunkReceived = true;
        }
        if (preferReducedMotion() || document.hidden || displayedLen >= targetText.length) {
          stopFrame();
          paintAll(false);
          resolveDrainers();
          release();
          return Promise.resolve();
        }
        return new Promise((resolve) => {
          drainResolvers.push(resolve);
          schedule();
        });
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
    const copyBtn = el("button", { type: "button", className: "ed-copy", "aria-label": `${info.label} 복사` }, "복사");
    copyBtn.addEventListener("click", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      copyWithFeedback(text, copyBtn, "복사");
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
      prefs = (window.fdaiV4Prefs && typeof window.fdaiV4Prefs.get === "function" && window.fdaiV4Prefs.get()) || {};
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
      return String(Math.random());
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

  function guardLabel(guard) {
    const value = publicText(guard);
    if (!value) return tx("flowExecUnknown");
    if (value === "read_only_mutation_blocked") return tx("flowBlocked");
    if (value.startsWith("read_only")) return tx("flowNoExec");
    return value;
  }

  /* One-shot emphasis that ties a selected control to the region it reveals. */
  function flashContext(node) {
    if (!node || preferReducedMotion() || document.hidden) return;
    node.classList.remove("ed-flash");
    void node.offsetWidth;
    node.classList.add("ed-flash");
    const clear = (ev) => {
      if (ev.target !== node) return;
      node.classList.remove("ed-flash");
      node.removeEventListener("animationend", clear);
    };
    node.addEventListener("animationend", clear);
  }

  function revealNode(node) {
    if (!node || typeof node.scrollIntoView !== "function") return;
    node.scrollIntoView({ block: "nearest", behavior: preferReducedMotion() ? "auto" : "smooth" });
  }

  function carryOpenState(fromNode, toNode) {
    const before = fromNode.querySelectorAll("details");
    const after = toNode.querySelectorAll("details");
    if (before.length !== after.length) return;
    before.forEach((d, idx) => {
      if (d.open) after[idx].open = true;
    });
  }

  /* Extract normalized actual LLM token usage from a recorded trajectory step or usage object. */
  function extractStepUsage(src) {
    if (!src || typeof src !== "object") return null;
    const u = src.usage && typeof src.usage === "object" ? src.usage : src;
    const tin = finiteOrNull(
      u.input_tokens != null ? u.input_tokens : (u.prompt_tokens != null ? u.prompt_tokens : src.input_tokens)
    );
    const tout = finiteOrNull(
      u.output_tokens != null ? u.output_tokens : (u.completion_tokens != null ? u.completion_tokens : src.output_tokens)
    );
    const cached = finiteOrNull(u.cached_tokens);
    const reasoning = finiteOrNull(u.reasoning_tokens);
    const rawTotal = finiteOrNull(u.total_tokens != null ? u.total_tokens : src.tokens);
    const total = rawTotal !== null ? rawTotal : (tin !== null && tout !== null ? tin + tout : null);
    if (tin === null && tout === null && total === null) return null;
    return {
      input: tin,
      output: tout,
      cached,
      reasoning,
      total,
      tier: publicText(u.tier),
    };
  }

  function formatUsageLine(u) {
    if (!u) return "";
    const nm = tx("notMeasured");
    const isEn = uiLocale() === "en";
    const fmt = (n) => (n === null ? nm : Math.round(n).toLocaleString(isEn ? "en-US" : "ko-KR"));
    if (u.tier === "t0" && u.total === 0) {
      return isEn ? "0 (No LLM call)" : "0 (LLM 미호출)";
    }
    const parts = [];
    if (u.input !== null || u.output !== null) {
      parts.push(tx("ioTokensInOut", { i: fmt(u.input), o: fmt(u.output) }));
    } else if (u.total !== null) {
      parts.push(fmt(u.total));
    }
    if (u.cached !== null && u.cached > 0) {
      parts.push(isEn ? `cached ${fmt(u.cached)}` : `캐시 ${fmt(u.cached)}`);
    }
    if (u.reasoning !== null && u.reasoning > 0) {
      parts.push(isEn ? `reasoning ${fmt(u.reasoning)}` : `추론 ${fmt(u.reasoning)}`);
    }
    if (u.total !== null && (u.input !== null || u.output !== null)) {
      parts.push(isEn ? `total ${fmt(u.total)}` : `합계 ${fmt(u.total)}`);
    }
    return parts.join(" · ");
  }

  function formatLiveDurationMs(ms) {
    const n = finiteOrNull(ms);
    if (n === null || n < 0) return tx("unknown");
    if (n < 1000) return `${Math.round(n)}ms`;
    return `${(n / 1000).toFixed(1)}s`;
  }

  function isRealModelId(raw) {
    const s = publicText(raw);
    if (!s) return false;
    return !/^(운영 AI 서비스|결정적 데이터 분석|안전 정책 가드|조회 전용 안전 안내|Bragi 로컬)/.test(s);
  }

  /* Run-record step fields. Every row is a recorded public value or an explicit not-measured label
     for fields that actually apply to that phase (avoid flooding non-LLM/non-query steps with N/A). */
  function buildStepIoNode(step, state) {
    const nm = tx("notMeasured");
    const pr = step.prompt && typeof step.prompt === "object" ? step.prompt : null;
    const d = step.details && typeof step.details === "object" ? step.details : null;
    const phase = String(step.phase || "").toLowerCase();
    const isQueryPhase = phase === "ontology_query" || phase === "policy_audit" || phase === "retrieval" || phase === "query";
    const isModelPhase = phase === "generation" || phase === "prompt_assembly" || phase === "llm" || phase === "reasoning";
    const stepUsage = extractStepUsage(step);
    const rows = [];
    const add = (id, label, value, required) => {
      if (!value && !required) return;
      rows.push(
        el("div", { className: "ed-kv-row", "data-io": id, "data-measured": value ? "true" : "false" }, [
          el("dt", null, label),
          el("dd", null, value || nm),
        ])
      );
    };
    const inputVal =
      publicText(step.input) ||
      (d && publicText(d.intent) ? tx("ioIntent", { v: publicText(d.intent) }) : "") ||
      (d && publicText(d.context) ? publicText(d.context) : "") ||
      (pr && publicText(pr.user_prompt) ? tx("ioPromptBelow") : "");
    add("input", tx("ioInput"), inputVal, true);

    const refsVal = Array.isArray(step.queries) && step.queries.length > 0
      ? tx("flowLookups", { n: step.queries.length })
      : (Array.isArray(step.queries) && isQueryPhase ? tx("flowLookups", { n: 0 }) : "");
    add("refs", tx("ioRefs"), refsVal, isQueryPhase);

    const realModel = isRealModelId(step.model) ? publicText(step.model) : "";
    const routeText = softenCopy(publicText(step.model_route) || (pr ? publicText(pr.model_route) : ""));
    const modelVal = realModel || routeText || (isModelPhase && phase === "prompt_assembly" ? tx("noLlmCall") : "");
    add("model", tx("ioModel"), modelVal, isModelPhase || Boolean(realModel));

    const respVal =
      publicText(step.response) ||
      publicText(step.output) ||
      publicText(step.result) ||
      publicText(step.summary);
    add("response", tx("ioResponse"), respVal, true);

    const ms = finiteOrNull(step.duration_ms);
    add("time", tx("ioTime"), ms !== null && ms >= 0 ? formatDurationMs(ms) : "", true);

    if (readTracePrefs().showTokens) {
      const tokens = formatUsageLine(stepUsage);
      add("tokens", tx("ioTokens"), tokens, Boolean(stepUsage || realModel));
    }
    const errorText = publicText(step.error) || publicText(step.error_message);
    if (errorText) add("error", tx("ioError"), errorText, true);
    else if (state === "failed") add("error", tx("ioError"), tx("ioErrorMissing"), true);
    else if (state === "done") add("error", tx("ioError"), tx("ioNoError"), true);
    else add("error", tx("ioError"), "", true);
    return el("dl", { className: "ed-kv ed-rr-io", "aria-label": tx("ioSummary") }, rows);
  }

  /* 4a. Judgment flow: evidence -> judgment -> response -> verification. Each stage reads only
     recorded events of this turn; a stage with no record is waiting (live) or not recorded.
     Verification reports the answer's evidence state and never an execution result. */
  function createStageFlow(options) {
    const o = options || {};
    const live = Boolean(o.live);
    const targets = o.targets || {};
    const data = {
      steps: [],
      respond: live ? "waiting" : "unknown",
      chars: null,
      verify: null,
      settled: live ? "" : "complete",
    };
    const ids = ["gather", "judge", "respond", "verify"];
    const names = { gather: "flowGather", judge: "flowJudge", respond: "flowRespond", verify: "flowVerify" };
    const nodes = {};
    const root = el("ol", { className: "ed-flow", "data-chat-flow": "", "aria-label": tx("flowLabel") });
    const targetOf = (id) => {
      const node = typeof targets[id] === "function" ? targets[id]() : null;
      return node && !node.hidden ? node : null;
    };
    ids.forEach((id, idx) => {
      const glyph = createStateGlyph("waiting");
      const valueEl = el("span", { className: "ed-flow-value" });
      const noteEl = el("span", { className: "ed-flow-note", hidden: true });
      const stateEl = el("span", { className: "ed-sr" });
      const btn = el("button", { type: "button", className: "ed-flow-btn" }, [
        glyph,
        el("span", { className: "ed-flow-text" }, [
          el("span", { className: "ed-flow-name" }, tx(names[id])),
          valueEl,
          noteEl,
        ]),
        stateEl,
      ]);
      if (id === "verify") btn.setAttribute("title", tx("flowVerifyHint"));
      btn.addEventListener("click", () => {
        const target = targetOf(id);
        if (!target) return;
        if (target.tagName === "DETAILS") target.open = true;
        ids.forEach((other) => nodes[other].btn.removeAttribute("aria-current"));
        btn.setAttribute("aria-current", "true");
        revealNode(target);
        flashContext(target);
      });
      const li = el(
        "li",
        { className: `ed-flow-stage${live && !preferReducedMotion() ? " is-entering" : ""}`, "data-flow-stage": id },
        btn
      );
      if (live) li.style.setProperty("--e", String(idx));
      nodes[id] = { li, btn, glyph, valueEl, noteEl, stateEl, sig: "" };
      root.appendChild(li);
    });

    const aggregate = (list) => {
      const states = list.map((s) => normalizeStatus(s.status));
      if (states.includes("failed")) return "failed";
      if (states.includes("running")) return "running";
      if (states.every((s) => s === "done")) return "done";
      if (states.includes("waiting")) return "waiting";
      return "unknown";
    };

    const compute = () => {
      const idle = data.settled ? "unknown" : "waiting";
      const idleValue = data.settled ? tx("notRecorded") : tx("stateWaiting");
      const out = {};
      const gatherSteps = data.steps.filter((s) => s && Array.isArray(s.queries) && s.queries.length);
      const judgeSteps = data.steps.filter(
        (s) => s && ((s.details && typeof s.details === "object") || (s.prompt && typeof s.prompt === "object"))
      );
      if (gatherSteps.length) {
        const lookups = gatherSteps.reduce((acc, s) => acc + s.queries.length, 0);
        out.gather = { state: aggregate(gatherSteps), value: tx("flowLookups", { n: lookups }) };
      } else out.gather = { state: idle, value: idleValue };
      if (judgeSteps.length) {
        const state = aggregate(judgeSteps);
        const parts = [];
        judgeSteps.forEach((s) => {
          const tier = s.details ? publicText(s.details.tier).toUpperCase() : "";
          const route = softenCopy(s.prompt ? publicText(s.prompt.model_route) : "");
          if (tier && !parts.includes(tier)) parts.push(tier);
          if (route && !parts.includes(route)) parts.push(route);
        });
        out.judge = { state, value: parts.join(" · ") || stateLabel(state) };
      } else out.judge = { state: idle, value: idleValue };
      if (data.respond === "done") {
        out.respond = {
          state: "done",
          value: data.chars === null ? stateLabel("done") : tx("flowChars", { n: data.chars }),
        };
      } else if (data.respond === "running" || data.respond === "failed") {
        out.respond = { state: data.respond, value: stateLabel(data.respond) };
      } else if (data.respond === "aborted") {
        out.respond = { state: "unknown", value: tx("flowInterrupted") };
      } else out.respond = { state: idle, value: idleValue };
      if (data.verify) {
        const measured = data.verify.measurement === "measured";
        const cited = finiteOrNull(data.verify.citations);
        const parts = measured ? [tx("flowMeasured")] : [tx("notMeasured")];
        if (cited !== null) parts.push(tx("flowCited", { n: cited }));
        out.verify = {
          state: measured ? "done" : "unknown",
          value: parts.join(" · "),
          note: guardLabel(data.verify.guard),
        };
      } else out.verify = { state: idle, value: data.settled ? tx("notMeasured") : tx("stateWaiting") };
      return out;
    };

    const render = () => {
      const next = compute();
      ids.forEach((id) => {
        const rec = nodes[id];
        const stage = next[id];
        const enabled = Boolean(targetOf(id));
        const note = stage.note || "";
        const sig = `${stage.state}|${stage.value}|${note}|${enabled ? 1 : 0}`;
        if (rec.sig === sig) return;
        const first = rec.sig === "";
        rec.sig = sig;
        rec.li.setAttribute("data-state", stage.state);
        rec.glyph.setAttribute("data-state", stage.state);
        rec.btn.disabled = !enabled;
        rec.noteEl.textContent = note;
        rec.noteEl.hidden = !note;
        rec.stateEl.textContent = stateLabel(stage.state);
        if (rec.valueEl.textContent !== stage.value) {
          rec.valueEl.textContent = stage.value;
          rec.valueEl.classList.remove("ed-swap");
          if (!first && rec.valueEl.isConnected && !preferReducedMotion() && !document.hidden) {
            void rec.valueEl.offsetWidth;
            rec.valueEl.classList.add("ed-swap");
          }
        }
      });
    };
    render();

    return {
      el: root,
      setSteps(steps) {
        data.steps = Array.isArray(steps) ? steps.slice() : [];
        render();
      },
      setRespond(state, chars) {
        data.respond = String(state || "unknown");
        data.chars = finiteOrNull(chars);
        render();
      },
      setVerify(info) {
        data.verify = info && typeof info === "object" ? info : null;
        render();
      },
      settle(state) {
        data.settled = state === "failed" || state === "aborted" ? state : "complete";
        if (data.settled !== "complete" && (data.respond === "waiting" || data.respond === "running")) {
          data.respond = data.settled;
        }
        render();
      },
      refresh: render,
    };
  }

  /* 4b. Shared presentation atoms for the reference track, sources and run record. */
  const STAGE_FAMILY = {
    ontology_resources: "ontology",
    ontology_links: "ontology",
    incidents: "incidents",
    audit_log: "audit",
  };
  const PANEL_FAMILY = {
    ontology: "ontology",
    "blast-radius": "ontology",
    rules: "rules",
    incidents: "incidents",
    audit: "audit",
    trace: "audit",
    "code-security": "code_security",
    live: "live",
    "hil-queue": "approvals",
  };
  const KIND_SHAPES = {
    ontology: [
      ["circle", { cx: 3.6, cy: 4, r: 1.6 }],
      ["circle", { cx: 12.4, cy: 4, r: 1.6 }],
      ["circle", { cx: 8, cy: 12, r: 1.6 }],
      ["path", { d: "M5.2 4h5.6M4.4 5.4l2.8 5.2M11.6 5.4l-2.8 5.2" }],
    ],
    rules: [["path", { d: "M8 1.8 13 3.6v3.9c0 3.1-2.2 5.4-5 6.7-2.8-1.3-5-3.6-5-6.7V3.6zM5.8 8l1.6 1.6 2.9-3" }]],
    incidents: [["path", { d: "M8 2.2 14.2 13H1.8zM8 6.4v3.1M8 11.3v.01" }]],
    audit: [["path", { d: "M4 1.8h8v12.4l-2-1.1-2 1.1-2-1.1-2 1.1zM6.2 5.4h3.6M6.2 8.2h3.6" }]],
    code_security: [["path", { d: "M8 1.8 13 3.6v3.9c0 3.1-2.2 5.4-5 6.7-2.8-1.3-5-3.6-5-6.7V3.6zM8 5.4v3.2M8 10.6v.01" }]],
    live: [["path", { d: "M1.8 8h2.6l1.6-4 2.6 8 1.7-4h3.9" }]],
    approvals: [
      ["circle", { cx: 6, cy: 5, r: 2.3 }],
      ["path", { d: "M1.8 13.6c0-2.3 1.9-3.8 4.2-3.8 1.3 0 2.4.5 3.1 1.3M10.4 12.4l1.4 1.4 2.6-2.8" }],
    ],
    other: [
      ["ellipse", { cx: 8, cy: 4.2, rx: 4.8, ry: 1.9 }],
      ["path", { d: "M3.2 4.2v7.6c0 1 2.1 1.9 4.8 1.9s4.8-.9 4.8-1.9V4.2M3.2 8c0 1 2.1 1.9 4.8 1.9s4.8-.9 4.8-1.9" }],
    ],
  };

  function kindIcon(family) {
    const name = Object.prototype.hasOwnProperty.call(KIND_SHAPES, family) ? family : "other";
    const svg = svgNode("svg", "", { viewBox: "0 0 16 16", width: 14, height: 14, focusable: "false" });
    KIND_SHAPES[name].forEach(([tag, attrs]) => svg.appendChild(svgNode(tag, "", attrs)));
    return el("span", { className: "ed-kind", "data-family": name, "aria-hidden": "true" }, svg);
  }

  /* One-shot value swap: the text changes, then a finite CSS animation plays once. */
  function swapText(node, text) {
    if (!node) return false;
    const next = String(text == null ? "" : text);
    if (node.textContent === next) return false;
    const first = node.textContent === "";
    node.textContent = next;
    node.classList.remove("ed-swap");
    if (!first && next && node.isConnected && !preferReducedMotion() && !document.hidden) {
      void node.offsetWidth;
      node.classList.add("ed-swap");
    }
    return true;
  }

  /* Entrance stagger: items arriving within 600ms of each other take consecutive delays. */
  function makeStagger() {
    let at = 0;
    let idx = 0;
    return (node) => {
      const now = window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now();
      if (now - at > 600) idx = 0;
      at = now;
      node.style.setProperty("--e", String(idx));
      idx += 1;
    };
  }

  /* 4c. Claim <-> evidence linker. Hovering or focusing a citation chip spotlights its source
     row and every answer block that cites it (and the reverse from a source row); selecting one
     opens the exact recorded evidence detail. The verification badge renders only the recorded
     verification and measurement fields; it never implies that an action ran or succeeded. */
  const CITE_BODY_KEYS = ["excerpt", "snippet", "quote", "content", "summary", "detail"];
  const CITE_FACT_KEYS = ["screen", "resource_id", "rule_id", "policy_id", "observed_at", "recorded_at", "source"];
  const CLAIM_SELECTOR = "p, li, td, th, blockquote, h1, h2, h3, h4, h5, h6";

  function createEvidenceLinker(proseWrap, evidenceWrap) {
    let citations = [];
    let measurement = "";
    let verification = null;
    let selected = "";
    let spotted = "";
    let verifyOpen = false;

    const citeId = (c) => (c && typeof c === "object" ? String(c.id != null ? c.id : "") : "");
    const chipsOf = (num) =>
      Array.from(proseWrap.querySelectorAll("[data-cite-ref]")).filter((chip) => chip.getAttribute("data-cite-ref") === num);
    const claimBlocks = (num) => {
      const out = [];
      chipsOf(num).forEach((chip) => {
        const block = chip.closest(CLAIM_SELECTOR) || chip.parentElement;
        if (block && !out.includes(block)) out.push(block);
      });
      return out;
    };
    const rows = () => Array.from(evidenceWrap.querySelectorAll("[data-cite-item]"));
    const rowOf = (num) => rows().find((r) => r.getAttribute("data-cite-item") === num) || null;
    /* Answer blocks that cite at least one delivered source. */
    const linkedClaimCount = () => {
      const ids = new Set(citations.map(citeId).filter(Boolean));
      const blocks = new Set();
      proseWrap.querySelectorAll("[data-cite-ref]").forEach((chip) => {
        if (!ids.has(chip.getAttribute("data-cite-ref"))) return;
        const block = chip.closest(CLAIM_SELECTOR) || chip.parentElement;
        if (block) blocks.add(block);
      });
      return blocks.size;
    };

    const buildDetail = (num) => {
      const c = citations.find((x) => citeId(x) === num) || {};
      const facts = [
        [tx("evKind"), catalogLabel("panel", c.panel_id)],
        [tx("evRef"), textOrUnknown(c.ref_id)],
        [tx("evState"), measurement === "measured" ? tx("evMeasured") : tx("notMeasured")],
      ];
      CITE_FACT_KEYS.forEach((key) => {
        const value = publicText(c[key]);
        if (value) facts.push([tx(`evF_${key}`), value]);
      });
      const bodies = [];
      CITE_BODY_KEYS.forEach((key) => {
        const value = publicText(c[key]);
        if (value && !bodies.includes(value)) bodies.push(value);
      });
      const blocks = claimBlocks(num);
      const children = [
        el(
          "dl",
          { className: "ed-kv" },
          facts.map(([k, v]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, v)]))
        ),
        el("div", { className: "ed-eyebrow" }, tx("evBody")),
      ];
      if (bodies.length) bodies.forEach((b) => children.push(el("blockquote", { className: "ed-src-quote" }, b)));
      else children.push(el("p", { className: "ed-src-empty" }, tx("evBodyMissing")));
      children.push(el("div", { className: "ed-eyebrow" }, tx("evClaims", { n: blocks.length })));
      if (blocks.length) {
        children.push(
          el(
            "ol",
            { className: "ed-src-claim-list" },
            blocks.map((block) => {
              const btn = el(
                "button",
                { type: "button", className: "ed-src-claim" },
                String(block.textContent || "").replace(/\s+/g, " ").trim()
              );
              btn.addEventListener("click", () => {
                revealNode(block);
                flashContext(block);
              });
              return el("li", null, btn);
            })
          )
        );
      } else children.push(el("p", { className: "ed-src-empty" }, tx("evNoClaims")));
      return el("div", { className: "ed-src-detail-inner" }, children);
    };

    const humanizeVerifyStatus = (rawStatus) => {
      if (rawStatus === "v_claim_passed" || rawStatus === "verified") return tx("vfPassed");
      if (rawStatus === "v_claim_retried_passed") return tx("vfRetriedPassed");
      if (rawStatus === "fail_closed_verified_evidence") return tx("vfSafeSummary");
      if (rawStatus === "denied_read_only") return tx("vfDenied");
      if (rawStatus === "not-measured" || rawStatus === "not_measured") return tx("notMeasured");
      if (rawStatus === "l0_meta_grounded_ops_unavailable") return tx("vfL0Offline");
      return rawStatus ? tx("vfMeasured") : tx("notRecorded");
    };

    const humanizeVerifyAuthority = (rawAuth) => {
      const a = String(rawAuth || "").trim().toLowerCase();
      const isEn = uiLocale() === "en";
      if (!a) return tx("notRecorded");
      if (a === "azure-openai-keyless" || a === "azure-openai") {
        return isEn ? "Azure OpenAI (keyless auth)" : "Azure OpenAI (키리스 인증)";
      }
      if (a === "fdai-t0-self-knowledge" || a === "fdai-l0-meta-self-knowledge") {
        return isEn ? "FDAI built-in knowledge (T0)" : "FDAI 내장 지식 (T0)";
      }
      if (a === "rust-axum-runtime" || a === "server-clock") {
        return isEn ? "FDAI operations runtime" : "FDAI 운영 런타임";
      }
      if (a === "postgres-direct") {
        return isEn ? "Local operational ledger" : "로컬 운영 원장";
      }
      return isEn ? "FDAI verification service" : "FDAI 검증 서비스";
    };

    const humanizeVerifyReason = (rawStatus, rawReason, violations) => {
      if (rawReason === "soft_disclosure_annotated") return tx("vfReasonSoft");
      if (
        rawStatus === "v_claim_retried_passed"
        || rawReason === "v_claim_repaired_on_retry"
        || rawReason === "v_claim_repaired_with_soft_annotation"
        || rawReason === "console_secondary_v_claim_repaired"
      ) {
        return tx("vfReasonRetried");
      }
      if (rawStatus === "fail_closed_verified_evidence") {
        if (Array.isArray(violations) && violations.length) {
          const isEn = uiLocale() === "en";
          const first = String(violations[0] || "");
          const extra = violations.length > 1
            ? (isEn ? ` (+${violations.length - 1} more)` : ` 외 ${violations.length - 1}건`)
            : "";
          if (first.startsWith("hallucinated_identifier:")) {
            const id = first.slice("hallucinated_identifier:".length).trim();
            return isEn
              ? `Excluded an unconfirmed reference (${id})${extra} and showed confirmed data only`
              : `현재 환경에서 확인되지 않은 항목(${id})${extra}이 있어 확인된 데이터만 표시했습니다`;
          }
          if (first.startsWith("numeric_") && first.includes("_mismatch")) {
            return isEn
              ? `Aligned counts to the latest observed summary${extra}`
              : `최신 운영 집계 수치와 다른 표기${extra}가 있어 확인된 수치만 표시했습니다`;
          }
          if (first.startsWith("unmeasured_zero_fabrication")) {
            return isEn
              ? `Avoided showing uncollected cost or metrics as zero${extra}`
              : `아직 수집되지 않은 비용·지표가 0으로 표시되지 않도록 보호했습니다${extra}`;
          }
          if (first.startsWith("absence_contradiction")) {
            return isEn
              ? `Corrected a contradiction about an absent resource${extra} and showed confirmed data only`
              : `현재 환경에 없는 항목을 존재하는 것으로 표현한 부분${extra}이 있어 확인된 데이터만 표시했습니다`;
          }
          if (first.includes("refusal_not_allowed")) {
            return isEn
              ? `Replaced an ungrounded refusal${extra} with confirmed operational data`
              : `확인된 데이터를 인용하지 않은 응답 보류${extra}를 확인된 데이터 요약으로 대체했습니다`;
          }
          if (first === "empty_answer") {
            return isEn
              ? `Replaced an empty draft${extra} with confirmed operational data`
              : `비어 있는 응답 초안${extra}을 확인된 데이터 요약으로 대체했습니다`;
          }
        }
        return tx("vfReasonFallback");
      }
      if (rawStatus === "l0_meta_grounded_ops_unavailable") {
        return uiLocale() === "en"
          ? "Answered from built-in documentation while live operational data is offline"
          : "실시간 운영 데이터가 연결되지 않아 내장 문서 기준으로 안내했습니다";
      }
      if (
        rawStatus === "v_claim_passed"
        || rawStatus === "verified"
        || rawReason === "deterministic_v_claim_verified"
        || rawReason === "azure_openai_grounded"
      ) {
        return tx("vfReasonPassed");
      }
      return rawReason ? tx("vfReasonPassed") : tx("notRecorded");
    };

    const renderBadge = () => {
      const badge = evidenceWrap.querySelector("[data-verify-badge]");
      if (!badge) return;
      const v = verification && typeof verification === "object" ? verification : null;
      const status = v ? publicText(v.status) : "";
      const epistemic = v ? publicText(v.epistemic_mode) : "";
      const reasonCode = v ? publicText(v.reason_code) : "";
      const violations = v && Array.isArray(v.violations_caught) ? v.violations_caught : [];
      const epistemicLabels = {
        observed_fact: tx("vfEpObserved"),
        verified_absence: tx("vfEpAbsence"),
        ontology_inference: tx("vfEpInference"),
        ontology_forecast: tx("vfEpForecast"),
        unmeasured_boundary: tx("vfEpUnmeasured"),
      };
      let tone = "neutral";
      let glyphState = "unknown";
      let label = tx("notMeasured");
      if (status === "v_claim_passed") {
        tone = "verified";
        glyphState = "done";
        const basePassed = reasonCode === "soft_disclosure_annotated" ? tx("vfSoftNoteBadge") : tx("vfPassed");
        label = epistemic && epistemicLabels[epistemic]
          ? `${basePassed} · ${epistemicLabels[epistemic]}`
          : basePassed;
      } else if (status === "v_claim_retried_passed") {
        tone = "verified";
        glyphState = "done";
        label = epistemic && epistemicLabels[epistemic]
          ? `${tx("vfRetriedPassed")} · ${epistemicLabels[epistemic]}`
          : tx("vfRetriedPassed");
      } else if (status === "fail_closed_verified_evidence") {
        tone = "guard";
        glyphState = "done";
        label = tx("vfSafeSummary");
      } else if (status === "l0_meta_grounded_ops_unavailable") {
        tone = "neutral";
        glyphState = "done";
        label = tx("vfL0Offline");
      } else if (status === "verified") {
        tone = "verified";
        glyphState = "done";
        label = tx("vfVerified");
      } else if (status === "denied_read_only") {
        tone = "guard";
        label = tx("vfDenied");
      } else if (status === "not-measured" || status === "not_measured") {
        label = tx("notMeasured");
      } else if (status) {
        label = humanizeVerifyStatus(status);
      } else if (measurement === "measured") {
        tone = "measured";
        label = tx("vfMeasured");
      }
      const parts = [tx("vfClaims", { n: linkedClaimCount() }), tx("vfSources", { n: citations.length })];
      const done = v ? finiteOrNull(v.checks_completed) : null;
      const total = v ? finiteOrNull(v.checks_total) : null;
      if (done !== null && total !== null) parts.push(tx("vfChecks", { d: done, t: total }));
      badge.setAttribute("data-tone", tone);
      badge.setAttribute("aria-expanded", verifyOpen ? "true" : "false");
      const glyph = badge.querySelector(".ed-glyph");
      if (glyph) glyph.setAttribute("data-state", glyphState);
      swapText(badge.querySelector("[data-verify-label]"), label);
      const subEl = badge.querySelector("[data-verify-sub]");
      if (subEl) subEl.textContent = parts.join(" · ");

      const panel = evidenceWrap.querySelector("[data-verify-panel]");
      const inner = panel ? panel.firstElementChild : null;
      if (!panel || !inner) return;
      const facts = [[tx("evState"), measurement === "measured" ? tx("evMeasured") : tx("notMeasured")]];
      const nodes = [];
      if (v) {
        facts.unshift([tx("vfStatus"), humanizeVerifyStatus(status)]);
        facts.push([tx("vfAuthority"), humanizeVerifyAuthority(v.authority)]);
        if (done !== null && total !== null) facts.push([tx("vfChecksLabel"), `${done}/${total}`]);
        facts.push([tx("vfReason"), humanizeVerifyReason(status, reasonCode, violations)]);
        if (Array.isArray(v.failed_claim_ids) && v.failed_claim_ids.length) {
          facts.push([tx("vfFailed"), String(v.failed_claim_ids.length)]);
        }
      }
      nodes.push(
        el(
          "dl",
          { className: "ed-kv" },
          facts.map(([k, val]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, val)]))
        )
      );
      const refs = v && Array.isArray(v.evidence_refs) ? v.evidence_refs.map(publicText).filter(Boolean) : [];
      if (v || refs.length) {
        const techChildren = [];
        if (status) techChildren.push(el("li", null, el("code", null, `status=${status}`)));
        if (reasonCode) techChildren.push(el("li", null, el("code", null, `reason=${reasonCode}`)));
        if (v && publicText(v.authority)) {
          techChildren.push(el("li", null, el("code", null, `authority=${publicText(v.authority)}`)));
        }
        if (violations.length) {
          techChildren.push(el("li", null, el("code", null, `checks=${violations.join(", ")}`)));
        }
        refs.forEach((r) => techChildren.push(el("li", null, el("code", null, r))));
        if (techChildren.length) {
          nodes.push(
            el("details", { className: "ed-verify-tech" }, [
              el("summary", { className: "ed-eyebrow" }, tx("vfTechDetails")),
              el("ul", { className: "ed-verify-refs" }, techChildren),
            ])
          );
        }
      }
      if (!v) {
        nodes.push(el("p", { className: "ed-src-empty" }, measurement === "measured" ? tx("vfMeasuredSummary") : tx("vfNoRecord")));
      }
      nodes.push(el("p", { className: "ed-verify-hint" }, tx("flowVerifyHint")));
      inner.replaceChildren(...nodes);
      panel.inert = !verifyOpen;
      panel.classList.toggle("is-open", verifyOpen);
    };

    const applySpot = () => {
      proseWrap.querySelectorAll(".is-spot, .is-claim-spot").forEach((n) => n.classList.remove("is-spot", "is-claim-spot"));
      rows().forEach((r) => r.classList.remove("is-spot"));
      proseWrap.toggleAttribute("data-spotting", spotted !== "");
      evidenceWrap.toggleAttribute("data-spotting", spotted !== "");
      if (!spotted) return;
      chipsOf(spotted).forEach((chip) => chip.classList.add("is-spot"));
      claimBlocks(spotted).forEach((block) => block.classList.add("is-claim-spot"));
      const row = rowOf(spotted);
      if (row) row.classList.add("is-spot");
    };
    const spot = (num) => {
      const next = String(num == null ? "" : num);
      if (!next && !spotted) return;
      spotted = next;
      applySpot();
    };

    const apply = () => {
      proseWrap.querySelectorAll("[data-cite-ref]").forEach((chip) => {
        const on = selected !== "" && chip.getAttribute("data-cite-ref") === selected;
        chip.classList.toggle("is-selected", on);
        chip.setAttribute("aria-pressed", on ? "true" : "false");
      });
      proseWrap.querySelectorAll(".is-claim-linked").forEach((n) => n.classList.remove("is-claim-linked"));
      if (selected) claimBlocks(selected).forEach((b) => b.classList.add("is-claim-linked"));
      rows().forEach((row) => {
        const num = row.getAttribute("data-cite-item");
        const on = selected !== "" && num === selected;
        row.classList.toggle("is-open", on);
        const toggle = row.querySelector("[data-cite-toggle]");
        if (toggle) toggle.setAttribute("aria-expanded", on ? "true" : "false");
        const countEl = row.querySelector("[data-cite-claims]");
        if (countEl) countEl.textContent = tx("evClaimCount", { n: claimBlocks(num).length });
        const detail = row.querySelector(".ed-src-detail");
        if (!detail) return;
        detail.inert = !on;
        if (on) {
          detail.replaceChildren(buildDetail(num));
          void detail.offsetHeight;
          detail.classList.add("is-open");
        } else detail.classList.remove("is-open");
      });
      renderBadge();
      if (spotted) applySpot();
    };

    const select = (num, origin) => {
      const next = String(num == null ? "" : num);
      selected = origin === "row" && selected === next ? "" : next;
      apply();
      if (!selected) return;
      const row = rowOf(selected);
      if (origin === "row") {
        claimBlocks(selected).forEach(flashContext);
      } else if (row && !evidenceWrap.hidden) {
        revealNode(row);
        flashContext(row);
      }
    };

    const hoverNum = (target) => {
      if (!target || !target.closest) return "";
      const chip = target.closest("[data-cite-ref]");
      if (chip && proseWrap.contains(chip)) return chip.getAttribute("data-cite-ref") || "";
      const row = target.closest("[data-cite-item]");
      if (row && evidenceWrap.contains(row)) return row.getAttribute("data-cite-item") || "";
      return "";
    };
    [proseWrap, evidenceWrap].forEach((host) => {
      host.addEventListener("pointerover", (ev) => spot(hoverNum(ev.target)));
      host.addEventListener("pointerleave", () => spot(""));
      host.addEventListener("focusin", (ev) => spot(hoverNum(ev.target)));
      host.addEventListener("focusout", () => spot(""));
    });

    evidenceWrap.addEventListener("click", (ev) => {
      const target = ev.target && ev.target.closest ? ev.target : null;
      if (!target) return;
      const verifyToggle = target.closest("[data-verify-toggle]");
      if (verifyToggle && evidenceWrap.contains(verifyToggle)) {
        ev.preventDefault();
        verifyOpen = !verifyOpen;
        renderBadge();
        return;
      }
      const toggle = target.closest("[data-cite-toggle]");
      if (!toggle || !evidenceWrap.contains(toggle)) return;
      const row = toggle.closest("[data-cite-item]");
      if (!row) return;
      ev.preventDefault();
      select(row.getAttribute("data-cite-item"), "row");
    });

    return {
      select,
      setData(nextCitations, nextMeasurement) {
        citations = Array.isArray(nextCitations) ? nextCitations : [];
        measurement = String(nextMeasurement || "");
        if (selected && !citations.some((x) => citeId(x) === selected)) selected = "";
        apply();
      },
      /* Recorded `verification` object of the done event (or stored turn); absent stays absent. */
      setVerification(next) {
        verification = next && typeof next === "object" && !Array.isArray(next) ? next : null;
        renderBadge();
      },
      refresh: apply,
      getSelected() {
        return selected;
      },
    };
  }


  const trajectoryWidgetRefs = new Set();
  window.addEventListener("fdai:browser-prefs-change", () => {
    trajectoryWidgetRefs.forEach((ref) => {
      const node = ref.deref();
      if (!node || !node.isConnected || !node.__fdaiTrajectory) {
        trajectoryWidgetRefs.delete(ref);
        return;
      }
      node.__fdaiTrajectory.syncMode();
    });
  });

  /* Run record. One recorded-step model, two presentations chosen by Settings > model call trace:
     - summary (captureModelTrace off): a single-row bar with a mini waterfall and key figures
       that unfolds into per-step summaries.
     - record (captureModelTrace on): the full trajectory timeline with a relative waterfall and
       per-step SQL, public prompt, input/output, model, token and duration panels.
     Bars are placed in recorded order because the events carry durations, not start times. */
  function createTrajectoryWidget(options) {
    const opts = options || {};
    const live = Boolean(opts.live);
    const nowPerf = () => (window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now());
    const turnStartedPerf = live ? nowPerf() : 0;
    const stepStartedPerf = new Map();
    const stepsMap = new Map();
    const stepNodes = new Map();
    const detailsEl = el("details", { className: "ed-rr", "data-chat-run-record": "", open: false });
    const stagger = makeStagger();
    let settled = live ? "" : "complete";
    let mode = "";
    let view = null;
    let flowNode = null;
    let liveRafId = 0;
    let lastLivePaintMs = 0;

    const orderedEntries = () =>
      Array.from(stepsMap.entries()).sort((a, b) => (a[1].step || 0) - (b[1].step || 0));
    const orderedSteps = () => orderedEntries().map((entry) => entry[1]);

    const measure = () => {
      const steps = orderedSteps();
      const out = {
        steps,
        total: null,
        knownMs: 0,
        hasMs: false,
        reads: 0,
        done: 0,
        failed: 0,
        prompt: null,
        actualIn: 0,
        actualOut: 0,
        actualCached: 0,
        actualReasoning: 0,
        actualTotal: 0,
        hasActualUsage: false,
        hasT0Only: false,
        models: [],
      };
      steps.forEach((s) => {
        const declared = finiteOrNull(s.total);
        if (declared !== null && declared > 0) out.total = Math.max(out.total || 0, declared);
        const ms = finiteOrNull(s.duration_ms);
        if (ms !== null && ms >= 0) {
          out.knownMs += ms;
          out.hasMs = true;
        }
        if (Array.isArray(s.queries)) out.reads += s.queries.length;
        const state = normalizeStatus(s.status);
        if (state === "done") out.done += 1;
        if (state === "failed") out.failed += 1;
        if (s.prompt && typeof s.prompt === "object") out.prompt = s.prompt;
        if (isRealModelId(s.model)) {
          const mName = publicText(s.model);
          if (mName && !out.models.includes(mName)) out.models.push(mName);
        }
        const u = extractStepUsage(s);
        if (u) {
          out.hasActualUsage = true;
          if (u.input !== null) out.actualIn += u.input;
          if (u.output !== null) out.actualOut += u.output;
          if (u.cached !== null) out.actualCached += u.cached;
          if (u.reasoning !== null) out.actualReasoning += u.reasoning;
          if (u.total !== null) out.actualTotal += u.total;
          else if (u.input !== null || u.output !== null) out.actualTotal += (u.input || 0) + (u.output || 0);
          if (u.tier === "t0" && u.total === 0) out.hasT0Only = true;
        }
      });
      if (out.actualTotal > 0) out.hasT0Only = false;
      return out;
    };

    const stopLiveClock = () => {
      if (liveRafId) {
        window.cancelAnimationFrame(liveRafId);
        liveRafId = 0;
      }
    };

    const buildView = (record) => {
      const glyph = createStateGlyph(settled ? "done" : "running");
      const titleEl = el("span", { className: "ed-rr-title" });
      const sparkEl = el("span", { className: "ed-rr-spark", "aria-hidden": "true" });
      const metricsEl = el("span", { className: "ed-rr-metrics" });
      const factsEl = el("dl", { className: "ed-rr-facts" });
      const flowSlot = record ? el("div", { className: "ed-rr-flow" }) : null;
      const axisEl = record ? el("div", { className: "ed-rr-axis", "aria-hidden": "true", hidden: true }) : null;
      const listEl = el("ol", { className: "ed-rr-steps" });
      const noteEl = record ? null : el("p", { className: "ed-rr-note" }, tx("rrTraceOff"));
      let sparkSig = "";
      let metricSig = "";
      let factSig = "";
      let durationValEl = null;
      let durationFactValEl = null;
      stepNodes.clear();
      if (flowSlot && flowNode) flowSlot.appendChild(flowNode);
      detailsEl.replaceChildren(
        el("summary", { className: "ed-rr-bar" }, [
          glyph,
          el("span", { className: "ed-eyebrow ed-rr-eyebrow" }, tx("runRecord")),
          titleEl,
          sparkEl,
          metricsEl,
          el("span", { className: "ed-chev", "aria-hidden": "true" }),
        ]),
        el("div", { className: "ed-rr-body" }, [factsEl, flowSlot, axisEl, listEl, noteEl])
      );

      const renderStep = (step, animate) => {
        const state = normalizeStatus(step.status);
        const stepNo = finiteOrNull(step.step);
        const fill = el("span", { className: "ed-wf-fill" });
        const wf = el("span", { className: "ed-wf", "aria-hidden": "true" }, fill);
        const durInit =
          state === "running" && live
            ? formatLiveDurationMs(Math.max(0, nowPerf() - (stepStartedPerf.get(String(step.phase || step.step || "")) || turnStartedPerf)))
            : formatDurationMs(step.duration_ms);
        const durEl = el("span", { className: "ed-rr-dur" }, durInit);
        const offEl = el("span", { className: "ed-rr-off", title: tx("offsetOrder") });
        const stepModel = isRealModelId(step.model) ? publicText(step.model) : "";
        const stepUsage = extractStepUsage(step);
        const modelParts = [];
        if (stepModel) modelParts.push(stepModel);
        if (readTracePrefs().showTokens && stepUsage) {
          const isEn = uiLocale() === "en";
          const fmt = (n) => Math.round(n).toLocaleString(isEn ? "en-US" : "ko-KR");
          if (stepUsage.tier === "t0" && stepUsage.total === 0) {
            modelParts.push(tx("noLlmCall"));
          } else if (stepUsage.input !== null || stepUsage.output !== null) {
            modelParts.push(
              isEn
                ? `${stepUsage.input != null ? fmt(stepUsage.input) : "–"}→${stepUsage.output != null ? fmt(stepUsage.output) : "–"} tok`
                : `입력 ${stepUsage.input != null ? fmt(stepUsage.input) : "–"} · 출력 ${stepUsage.output != null ? fmt(stepUsage.output) : "–"}`
            );
          } else if (stepUsage.total !== null) {
            modelParts.push(`${fmt(stepUsage.total)} tok`);
          }
        }
        const modelBadge = modelParts.length
          ? el("span", { className: "ed-rr-step-model", title: modelParts.join(" · ") }, modelParts.join(" · "))
          : null;
        const head = [
          el("span", { className: "ed-rr-num" }, stepNo === null ? "–" : String(stepNo).padStart(2, "0")),
          el("span", { className: "ed-rr-step-title" }, textOrUnknown(softenCopy(step.title) || step.phase)),
          modelBadge,
          el("span", { className: "ed-rr-state", "data-state": state }, stateLabel(state, step.status)),
          offEl,
          durEl,
        ].filter(Boolean);
        let main;
        if (record) {
          main = el("details", { className: "ed-rr-stepd", open: state === "failed" }, [
            el("summary", { className: "ed-rr-step-head" }, head.concat([el("span", { className: "ed-chev", "aria-hidden": "true" }), wf])),
            el("div", { className: "ed-rr-panel" }, [
              buildStepIoNode(step, state),
              el("div", { className: "ed-rr-docs" }, buildTrajectoryStepBodyNodes(step, true)),
            ]),
          ]);
        } else {
          const summary = softenCopy(publicText(step.summary));
          main = el("div", { className: "ed-rr-stepd" }, [
            el("div", { className: "ed-rr-step-head" }, head.concat([wf])),
            summary ? el("p", { className: "ed-rr-step-sum" }, summary) : null,
          ]);
        }
        const node = el(
          "li",
          {
            className: `ed-rr-step${animate ? " is-entering" : ""}`,
            "data-state": state,
            "data-traj-phase": String(step.phase || ""),
          },
          [el("span", { className: "ed-rr-node" }, createStateGlyph(state)), main]
        );
        if (animate) stagger(node);
        return { node, wf, fill, durEl, offEl, state, phaseKey: String(step.phase || step.step || "") };
      };

      /* Mini waterfall (header) and per-step waterfall (body) share one ordered layout. */
      const applyShares = (m) => {
        let offset = 0;
        const segs = [];
        const isLiveStreaming = live && !settled;
        const liveTotalMs = isLiveStreaming ? Math.max(m.knownMs, nowPerf() - turnStartedPerf, 1) : m.knownMs;
        orderedEntries().forEach(([key, step]) => {
          const rec = stepNodes.get(key);
          const ms = finiteOrNull(step.duration_ms);
          const state = normalizeStatus(step.status);
          const known = ms !== null && ms >= 0 && liveTotalMs > 0;
          if (!known) {
            segs.push([state, state === "running" ? "r" : "u", state === "running" ? 18 : 0]);
            if (rec) {
              rec.wf.setAttribute("data-share", state === "running" ? "running" : "unknown");
              rec.fill.style.left = "0%";
              rec.fill.style.width = state === "running" ? "100%" : "0%";
              rec.offEl.textContent = "";
              rec.durEl.removeAttribute("title");
            }
            return;
          }
          const pct = (ms / liveTotalMs) * 100;
          const start = Math.min(98.5, (offset / liveTotalMs) * 100);
          segs.push([state, "k", Math.round(pct * 10) / 10]);
          if (rec) {
            rec.wf.setAttribute("data-share", String(Math.round(pct)));
            rec.fill.style.left = `${start.toFixed(2)}%`;
            rec.fill.style.width = `${Math.min(100 - start, Math.max(1.5, pct)).toFixed(2)}%`;
            rec.offEl.textContent = `+${formatDurationMs(offset)}`;
            rec.durEl.setAttribute("title", tx("shareOrder", { p: Math.round(pct) }));
          }
          offset += ms;
        });
        if (isLiveStreaming) {
          const declaredTotal = m.total && m.total > segs.length ? m.total : Math.max(segs.length + 1, 2);
          const hasRunningSeg = segs.some(([st]) => st === "running");
          const missing = Math.max(0, declaredTotal - segs.length);
          for (let i = 0; i < missing; i += 1) {
            segs.push([!hasRunningSeg && i === 0 ? "running" : "waiting", "p", 16]);
          }
        }
        const sig = stepSignature(segs);
        if (sig !== sparkSig) {
          sparkSig = sig;
          sparkEl.replaceChildren(
            ...segs.map(([state, kind, pct], idx) => {
              const shareAttr = kind === "k" ? "known" : kind === "r" ? "running" : kind === "p" ? "pending" : "unknown";
              const seg = el("span", { className: "ed-rr-spark-seg", "data-state": state, "data-share": shareAttr });
              seg.style.flexGrow = String(kind === "k" ? Math.max(pct, 6) : kind === "r" ? 18 : 10);
              seg.style.setProperty("--i", String(idx));
              return seg;
            })
          );
          sparkEl.hidden = segs.length === 0;
        }
        if (axisEl) {
          axisEl.hidden = !m.hasMs || m.knownMs <= 0;
          if (!axisEl.hidden) {
            const labels = [formatDurationMs(0), formatDurationMs(m.knownMs / 2), formatDurationMs(m.knownMs)];
            if (axisEl.childElementCount !== 3) axisEl.replaceChildren(...labels.map((t) => el("span", null, t)));
            else labels.forEach((t, i) => { axisEl.children[i].textContent = t; });
            axisEl.setAttribute("title", tx("offsetOrder"));
          }
        }
      };

      const paintLiveTick = () => {
        if (!live || settled) {
          stopLiveClock();
          return;
        }
        const now = nowPerf();
        const elapsed = Math.max(0, now - turnStartedPerf);
        const liveLabel = formatLiveDurationMs(elapsed);
        if (durationValEl) durationValEl.textContent = liveLabel;
        if (durationFactValEl) durationFactValEl.textContent = liveLabel;
        stepNodes.forEach((rec) => {
          if (rec.state === "running" && rec.durEl) {
            const st = stepStartedPerf.get(rec.phaseKey) || turnStartedPerf;
            rec.durEl.textContent = formatLiveDurationMs(Math.max(0, now - st));
          }
        });
      };

      const ensureLiveClock = () => {
        if (!live || settled || liveRafId || document.hidden) return;
        const loop = (ts) => {
          liveRafId = 0;
          if (!live || settled || document.hidden || !detailsEl.isConnected) return;
          if (!lastLivePaintMs || ts - lastLivePaintMs >= 80) {
            lastLivePaintMs = ts;
            paintLiveTick();
          }
          liveRafId = window.requestAnimationFrame(loop);
        };
        liveRafId = window.requestAnimationFrame(loop);
      };

      return {
        paintLiveTick,
        ensureLiveClock,
        render(animateNew) {
          const entries = orderedEntries();
          const prefs = readTracePrefs();
          const canAnimate = Boolean(animateNew) && !preferReducedMotion() && !document.hidden;
          const liveKeys = new Set();
          entries.forEach(([key, step], idx) => {
            liveKeys.add(key);
            const sig = `${stepSignature(step)}|${prefs.showTokens ? 1 : 0}`;
            const prev = stepNodes.get(key);
            if (prev && prev.sig === sig) {
              prev.node.style.setProperty("--i", String(idx));
              return;
            }
            const rec = renderStep(step, canAnimate && !prev);
            rec.sig = sig;
            rec.node.style.setProperty("--i", String(idx));
            if (prev) {
              carryOpenState(prev.node, rec.node);
              prev.node.replaceWith(rec.node);
            } else listEl.insertBefore(rec.node, listEl.children[idx] || null);
            stepNodes.set(key, rec);
          });
          Array.from(stepNodes.keys()).forEach((key) => {
            if (liveKeys.has(key)) return;
            stepNodes.get(key).node.remove();
            stepNodes.delete(key);
          });

          const m = measure();
          const count = m.steps.length;
          let state = "running";
          let title = "";
          if (settled === "complete") {
            state = m.failed ? "failed" : "done";
            title = m.failed ? tx("rrSettledFailed", { n: count, f: m.failed }) : tx("rrSettled", { n: count });
          } else if (settled === "failed") {
            state = "failed";
            title = tx("rrFailed", { n: count });
          } else if (settled === "aborted") {
            state = "unknown";
            title = tx("rrAborted", { n: count });
          } else {
            const latest = m.steps[count - 1];
            title = latest ? textOrUnknown(softenCopy(latest.title) || latest.phase) : tx("rrPreparing");
          }
          detailsEl.setAttribute("data-traj-state", state);
          detailsEl.classList.toggle("is-complete", settled === "complete");
          glyph.setAttribute("data-state", state);
          swapText(titleEl, title);

          const isEn = uiLocale() === "en";
          const numLoc = isEn ? "en-US" : "ko-KR";
          const totalLabel = m.total === null ? tx("unknown") : String(m.total);
          const durationLabel = live && !settled
            ? formatLiveDurationMs(Math.max(0, nowPerf() - turnStartedPerf))
            : (m.hasMs ? formatDurationMs(m.knownMs) : tx("unknown"));
          const metrics = [
            ["duration", durationLabel, tx("mDuration")],
            ["reads", String(m.reads), tx("mReads")],
            ["steps", `${m.done}/${totalLabel}`, tx("mSteps")],
          ];
          if (record && prefs.showTokens && m.hasActualUsage) {
            const tokChip = m.hasT0Only ? "0" : Math.round(m.actualTotal).toLocaleString(numLoc);
            metrics.push(["tokens", tokChip, tx("mTokens")]);
          }
          // When live clock is active, avoid rebuilding metricsEl on duration-only changes.
          const structuralSig = stepSignature(metrics.map(([id, v, l]) => [id, id === "duration" && live && !settled ? "__live__" : v, l]));
          if (structuralSig !== metricSig) {
            metricSig = structuralSig;
            durationValEl = null;
            metricsEl.replaceChildren(
              ...metrics.map(([id, value, label]) => {
                const bEl = el("b", null, value);
                if (id === "duration") durationValEl = bEl;
                return el("span", { className: "ed-rr-metric", "data-metric": id }, [bEl, el("small", null, label)]);
              })
            );
          } else if (durationValEl) {
            durationValEl.textContent = durationLabel;
          }

          if (factsEl) {
            const actualTokLabel = m.hasActualUsage
              ? (m.hasT0Only
                  ? (isEn ? "0 (No LLM call)" : "0 (LLM 미호출)")
                  : formatUsageLine({
                      input: m.actualIn,
                      output: m.actualOut,
                      cached: m.actualCached > 0 ? m.actualCached : null,
                      reasoning: m.actualReasoning > 0 ? m.actualReasoning : null,
                      total: m.actualTotal,
                      tier: "",
                    }))
              : tx("notMeasured");
            const modelsLabel = m.models.length
              ? m.models.join(" · ")
              : (m.hasT0Only ? tx("noLlmCall") : textOrUnknown(softenCopy(m.prompt ? m.prompt.model_route : "")));
            const facts = [
              ["steps", tx("factSteps"), `${m.done}/${totalLabel}`],
              ["duration", tx("factDuration"), durationLabel],
              ["reads", tx("factReads"), tx("countItems", { n: m.reads })],
            ];
            if (record) {
              if (prefs.showTokens) facts.push(["tokens", tx("factTokens"), actualTokLabel]);
              facts.push(["models", tx("factModels"), modelsLabel]);
              const guardStep = m.steps.find((s) => s.details && typeof s.details === "object" && s.details.policy_guard);
              facts.push(["exec", tx("factExecution"), guardLabel(guardStep ? guardStep.details.policy_guard : "")]);
            }
            const nextFactSig = stepSignature(facts.map(([id, l, v]) => [id, l, id === "duration" && live && !settled ? "__live__" : v]));
            if (nextFactSig !== factSig) {
              factSig = nextFactSig;
              durationFactValEl = null;
              factsEl.replaceChildren(
                ...facts.map(([id, label, value], idx) => {
                  const ddEl = el("dd", null, value);
                  if (id === "duration") durationFactValEl = ddEl;
                  const fact = el("div", { className: "ed-rr-fact" }, [el("dt", null, label), ddEl]);
                  fact.style.setProperty("--i", String(idx));
                  return fact;
                })
              );
            } else if (durationFactValEl) {
              durationFactValEl.textContent = durationLabel;
            }
          }

          applyShares(m);
          if (live && !settled) ensureLiveClock();
          else stopLiveClock();
        },
      };
    };

    /* Settings toggle: the same recorded steps re-render in the other presentation at once. */
    const applyMode = () => {
      const prefs = readTracePrefs();
      const next = prefs.runRecord ? "record" : "summary";
      if (next !== mode) {
        const switching = mode !== "";
        mode = next;
        detailsEl.setAttribute("data-traj-mode", mode);
        view = buildView(mode === "record");
        if (!switching) detailsEl.open = mode === "record" ? !prefs.collapsed : false;
        else if (mode === "record" && !prefs.collapsed) detailsEl.open = true;
        if (switching && detailsEl.isConnected && !preferReducedMotion() && !document.hidden) {
          detailsEl.classList.remove("ed-mode-swap");
          void detailsEl.offsetWidth;
          detailsEl.classList.add("ed-mode-swap");
        }
      }
      view.render(false);
    };
    applyMode();

    const onVisibility = () => {
      if (!live || settled) return;
      if (document.hidden) stopLiveClock();
      else if (view) {
        view.paintLiveTick();
        view.ensureLiveClock();
      }
    };
    if (live) {
      document.addEventListener("visibilitychange", onVisibility);
    }

    const cleanupLive = () => {
      stopLiveClock();
      if (live) document.removeEventListener("visibilitychange", onVisibility);
    };

    const widget = {
      el: detailsEl,
      upsertStep(step) {
        if (!step || typeof step !== "object") return;
        const key = String(step.phase || step.step || stepsMap.size);
        if (normalizeStatus(step.status) === "running" && !stepStartedPerf.has(key)) {
          stepStartedPerf.set(key, nowPerf());
        }
        stepsMap.set(key, step);
        view.render(true);
      },
      setAll(steps, completed) {
        if (!Array.isArray(steps) || !steps.length) return;
        stepsMap.clear();
        steps.forEach((s, idx) => {
          if (!s || typeof s !== "object") return;
          stepsMap.set(String(s.phase || s.step || idx), s);
        });
        if (completed) {
          settled = "complete";
          cleanupLive();
        }
        view.render(false);
      },
      complete() {
        settled = "complete";
        cleanupLive();
        view.render(false);
      },
      /* Terminal state for an interrupted turn. */
      settle(state) {
        settled = state === "failed" || state === "aborted" ? state : "complete";
        cleanupLive();
        view.render(false);
      },
      getSteps() {
        return orderedSteps();
      },
      /* The judgment-flow strip lives inside the full record; the summary bar stays one row. */
      setFlow(node) {
        flowNode = node instanceof Node ? node : null;
        const slot = detailsEl.querySelector(".ed-rr-flow");
        if (slot && flowNode) slot.replaceChildren(flowNode);
      },
      syncMode: applyMode,
    };
    detailsEl.__fdaiTrajectory = widget;
    if (typeof window.WeakRef === "function") trajectoryWidgetRefs.add(new window.WeakRef(detailsEl));
    return widget;
  }

  /* 4c. Live reference track: what the answer is reading, as each recorded lookup arrives.
     Chips come from the `queries` of trajectory events and family tallies from those lookups
     plus the recorded citations. A lookup has no status of its own, so it shows the recorded
     status of the step that ran it. Nothing here is inferred or defaulted. */
  function createReferenceRail(options) {
    const live = Boolean(options && options.live);
    const items = new Map();
    const famOrder = [];
    const famNodes = new Map();
    const cited = new Map();
    const stagger = makeStagger();
    let state = live ? "streaming" : "complete";
    let activity = "";
    let activityFromStepEvent = false;
    let citedCount = null;
    let selectedKey = "";
    let focusFamily = "";
    let collapsed = !live;
    let userToggled = false;

    const glyph = createStateGlyph(live ? "running" : "done");
    const titleEl = el("span", { className: "ed-refs-title" });
    const activityEl = el("span", { className: "ed-refs-activity" });
    const tallyEl = el("span", { className: "ed-refs-tally" });
    const toggleBtn = el("button", { type: "button", className: "ed-refs-toggle", "aria-expanded": String(!collapsed) }, [
      glyph,
      titleEl,
      activityEl,
      tallyEl,
      el("span", { className: "ed-chev", "aria-hidden": "true" }),
    ]);
    const famsEl = el("div", { className: "ed-refs-fams", role: "group", hidden: true });
    const chipsEl = el("ul", { className: "ed-refs-chips" });
    const cardEl = el("div", { className: "ed-refs-card" });
    const drawerEl = el("div", { className: "ed-refs-drawer" }, cardEl);
    const emptyEl = el("p", { className: "ed-refs-empty", hidden: true });
    const bodyEl = el("div", { className: "ed-refs-body" }, el("div", { className: "ed-refs-body-inner" }, [chipsEl, drawerEl, emptyEl]));
    const root = el("section", { className: "ed-refs", "data-chat-refs": "" }, [toggleBtn, famsEl, bodyEl]);

    const GLYPH_BY_STATE = { streaming: "running", complete: "done", failed: "failed", aborted: "unknown" };
    const canAnimate = () => live && state === "streaming" && !preferReducedMotion() && !document.hidden;

    const renderFams = () => {
      famOrder.forEach((family) => {
        let rec = famNodes.get(family);
        if (!rec) {
          const countEl = el("span", { className: "ed-fam-count" });
          const citeEl = el("span", { className: "ed-fam-cited", hidden: true });
          const node = el(
            "button",
            { type: "button", className: `ed-fam${canAnimate() ? " is-entering" : ""}`, "data-family": family, "aria-pressed": "false" },
            [kindIcon(family), el("span", { className: "ed-fam-name" }, tx(`fam_${family}`)), countEl, citeEl]
          );
          stagger(node);
          rec = { node, countEl, citeEl };
          famNodes.set(family, rec);
          famsEl.appendChild(node);
        }
        let lookups = 0;
        items.forEach((it) => {
          if (it.family === family) lookups += 1;
        });
        const citedHere = cited.get(family) || 0;
        rec.countEl.hidden = lookups === 0;
        swapText(rec.countEl, lookups ? String(lookups) : "");
        rec.citeEl.hidden = citedHere === 0;
        swapText(rec.citeEl, citedHere ? tx("famCited", { n: citedHere }) : "");
        rec.node.setAttribute("aria-pressed", focusFamily === family ? "true" : "false");
      });
      famsEl.hidden = famOrder.length === 0;
      if (focusFamily) root.setAttribute("data-focus-family", focusFamily);
      else root.removeAttribute("data-focus-family");
      items.forEach((it) => {
        it.node.classList.toggle("is-dim", focusFamily !== "" && it.family !== focusFamily);
      });
    };

    const renderCard = () => {
      const it = selectedKey ? items.get(selectedKey) : null;
      items.forEach((entry, key) => {
        const btn = entry.node.querySelector("[data-ref-key]");
        if (btn) btn.setAttribute("aria-expanded", key === selectedKey ? "true" : "false");
      });
      if (!it) {
        drawerEl.classList.remove("is-open");
        return;
      }
      const q = it.q;
      const summary = softenCopy(publicText(q.summary));
      const facts = [
        [tx("refRows"), formatCount(q.row_count)],
        [tx("ioTime"), formatDurationMs(q.duration_ms)],
        [tx("refStep"), textOrUnknown(it.stepTitle)],
        [tx("refState"), stateLabel(it.state, it.rawStatus)],
      ];
      cardEl.replaceChildren(
        ...[
          el("div", { className: "ed-refs-card-head" }, [
            kindIcon(it.family),
            el("span", { className: "ed-eyebrow" }, catalogLabel("stage", q.stage)),
            el("strong", { className: "ed-refs-card-title" }, textOrUnknown(q.title)),
          ]),
          summary ? el("p", { className: "ed-refs-card-sum" }, summary) : null,
          el(
            "dl",
            { className: "ed-kv" },
            facts.map(([k, v]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, v)]))
          ),
          buildQueryDisclosure(q, it.phase, formatCount(q.row_count), tx("refQuery")),
        ].filter(Boolean)
      );
      void drawerEl.offsetHeight;
      drawerEl.classList.add("is-open");
    };

    const refresh = () => {
      const count = items.size;
      root.setAttribute("data-state", state);
      root.setAttribute("data-collapsed", collapsed ? "true" : "false");
      toggleBtn.setAttribute("aria-expanded", String(!collapsed));
      bodyEl.inert = collapsed;
      glyph.setAttribute("data-state", GLYPH_BY_STATE[state] || "unknown");
      const title = state === "streaming" ? tx("refsLive") : state === "complete" ? tx("refsDone") : tx("refsIncomplete");
      titleEl.textContent = title;
      root.setAttribute("aria-label", title);
      activityEl.hidden = state !== "streaming";
      if (state === "streaming") swapText(activityEl, activity || tx("refsPreparing"));
      else activityEl.textContent = "";
      let rowsTotal = 0;
      let rowsKnown = false;
      items.forEach((it) => {
        if (it.rows === null) return;
        rowsTotal += it.rows;
        rowsKnown = true;
      });
      const parts = [tx("refsCount", { n: count })];
      if (rowsKnown) parts.push(tx("refsRows", { n: rowsTotal }));
      if (citedCount !== null) parts.push(tx("refsCited", { n: citedCount }));
      swapText(tallyEl, parts.join(" · "));
      emptyEl.textContent = tx("refsEmpty");
      emptyEl.hidden = !(count === 0 && state !== "streaming");
      root.hidden = state !== "streaming" && count === 0 && famOrder.length === 0 && !citedCount;
      renderFams();
    };

    const ingestStep = (step) => {
      if (!step || typeof step !== "object") return;
      // Until a `step`/`status` event supplies its own label, show the recorded title of the latest step.
      const stepTitle = step.title == null ? "" : softenCopy(String(step.title).trim());
      if (stepTitle && !activityFromStepEvent) activity = stepTitle;
      if (!Array.isArray(step.queries)) {
        refresh();
        return;
      }
      const stepState = normalizeStatus(step.status);
      step.queries.forEach((q, idx) => {
        if (!q || typeof q !== "object") return;
        const key = `${String(step.phase || step.step || "")}#${idx}`;
        const sig = stepSignature([q.stage, q.title, q.row_count, q.duration_ms, q.summary, q.sql, q.iql, stepState]);
        const prev = items.get(key);
        if (prev && prev.sig === sig) return;
        const family = STAGE_FAMILY[String(q.stage || "")] || "other";
        if (!famOrder.includes(family)) famOrder.push(family);
        const rowCount = finiteOrNull(q.row_count);
        const animate = !prev && canAnimate();
        const node = el(
          "li",
          { className: `ed-ref${animate ? " is-entering" : ""}`, "data-ref-state": stepState, "data-family": family },
          el("button", { type: "button", className: "ed-ref-chip", "data-ref-key": key, "aria-expanded": "false" }, [
            kindIcon(family),
            el("span", { className: "ed-ref-kind" }, catalogLabel("stage", q.stage)),
            el("span", { className: "ed-ref-title" }, textOrUnknown(q.title)),
            el("span", { className: "ed-ref-meta" }, `${formatCount(q.row_count)} · ${formatDurationMs(q.duration_ms)}`),
            createStateGlyph(stepState),
            el("span", { className: "ed-sr" }, stateLabel(stepState, step.status)),
          ])
        );
        if (animate) stagger(node);
        if (prev) prev.node.replaceWith(node);
        else chipsEl.appendChild(node);
        items.set(key, {
          node,
          sig,
          family,
          q,
          rows: rowCount !== null && rowCount >= 0 ? rowCount : null,
          state: stepState,
          rawStatus: step.status,
          stepTitle,
          phase: step.phase,
        });
      });
      refresh();
      if (selectedKey) renderCard();
    };

    toggleBtn.addEventListener("click", () => {
      collapsed = !collapsed;
      userToggled = true;
      refresh();
    });
    famsEl.addEventListener("click", (ev) => {
      const pill = ev.target && ev.target.closest ? ev.target.closest("[data-family]") : null;
      if (!pill || !famsEl.contains(pill)) return;
      const family = pill.getAttribute("data-family") || "";
      focusFamily = focusFamily === family ? "" : family;
      if (focusFamily) {
        collapsed = false;
        userToggled = true;
      }
      refresh();
    });
    chipsEl.addEventListener("click", (ev) => {
      const chip = ev.target && ev.target.closest ? ev.target.closest("[data-ref-key]") : null;
      if (!chip || !chipsEl.contains(chip)) return;
      const key = chip.getAttribute("data-ref-key") || "";
      selectedKey = selectedKey === key ? "" : key;
      userToggled = true;
      renderCard();
    });

    refresh();
    return {
      el: root,
      ingestStep,
      ingestAll(steps) {
        if (Array.isArray(steps)) steps.forEach(ingestStep);
      },
      /* Latest recorded `step`/`status` event label, shown only while the turn is streaming. */
      setActivity(label) {
        const next = label == null ? "" : String(label).trim();
        if (!next) return;
        activity = next;
        activityFromStepEvent = true;
        refresh();
      },
      setCitations(count) {
        citedCount = finiteOrNull(count);
        refresh();
      },
      /* Recorded citations join the family tallies by their panel; `null` means not delivered. */
      setCitationList(list) {
        cited.clear();
        if (!Array.isArray(list)) {
          citedCount = null;
          refresh();
          return;
        }
        citedCount = list.length;
        list.forEach((c) => {
          if (!c || typeof c !== "object") return;
          const family = PANEL_FAMILY[String(c.panel_id || "")] || "other";
          if (!famOrder.includes(family)) famOrder.push(family);
          cited.set(family, (cited.get(family) || 0) + 1);
        });
        refresh();
      },
      /* On completion the lookups fold into the family tallies unless the operator is reading them. */
      settle(next) {
        state = next === "failed" || next === "aborted" ? next : "complete";
        if (state === "complete" && !userToggled && !selectedKey) collapsed = true;
        refresh();
      },
      getCount() {
        return items.size;
      },
    };
  }


  /* 5. Evidence Block Builder (Discussion + Proposal + Citations + Followups) */
  function buildEvidenceFragment(payload, opts) {
    const o = opts || {};
    const frag = document.createDocumentFragment();
    if (!payload || typeof payload !== "object") return frag;

    if (Array.isArray(payload.agent_discussion) && payload.agent_discussion.length) {
      const grid = el("div", { className: "ed-discuss", role: "list", "aria-label": "멀티 에이전트 협력 검토" });
      payload.agent_discussion.forEach((d, idx) => {
        if (!d || typeof d !== "object") return;
        const item = el("div", { className: "ed-discuss-item", role: "listitem" }, [
          el("div", { className: "ed-discuss-head" }, [
            el("span", { className: "ed-discuss-agent" }, [
              el("img", { src: safeAssetSrc(d.icon, "/agent-icons/bragi.svg"), alt: "", width: "16", height: "16" }),
              String(d.agent || ""),
            ]),
            el("span", { className: "ed-discuss-role" }, String(d.role || "")),
          ]),
          el("p", { className: "ed-discuss-stance" }, String(d.stance || "")),
        ]);
        item.style.setProperty("--i", String(idx));
        grid.appendChild(item);
      });
      frag.appendChild(grid);
    }

    if (payload.proposal_draft && typeof payload.proposal_draft === "object") {
      const pr = payload.proposal_draft;
      const hilHref = pr.panel_id
        ? buildDeepLink(pr.panel_id, pr.item_id || pr.id)
        : safeInternalHref(pr.href, buildDeepLink("hil-queue", pr.item_id || pr.id));
      const ontHref = buildDeepLink("ontology", pr.target_id || o.selectedNode || "");
      const sgs = Array.isArray(pr.safeguards) ? pr.safeguards : [];
      const shortFn = window.fdaiV4Humanize && window.fdaiV4Humanize.shortResourceId;
      const cleanTitle = shortFn ? shortFn(pr.title || "조회 전용 검토 초안") : String(pr.title || "조회 전용 검토 초안");
      const sgDetails = sgs.length
        ? el("details", { className: "ed-proposal-sg" }, [
            el("summary", null, [
              el("span", null, `안전장치 ${sgs.length} / ${sgs.length} 항목 확인`),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el(
              "ul",
              { className: "ed-proposal-sg-list" },
              sgs.map((sg, idx) => {
                const li = el("li", { className: "ed-safeguard" }, [createStateGlyph("done"), el("span", null, String(sg))]);
                li.style.setProperty("--i", String(idx));
                return li;
              })
            ),
          ])
        : null;
      frag.appendChild(
        el("section", { className: "ed-proposal", "aria-label": "조회 전용 검토 초안" }, [
          el("div", { className: "ed-proposal-head" }, [
            el("span", { className: "ed-eyebrow" }, "검토 초안"),
            el("span", { className: "ed-proposal-title", title: String(pr.title || "") }, cleanTitle),
            makeBadge("tone-human", `조회 전용 · ${pr.risk_class || "A3"}`, true),
          ]),
          pr.read_only_notice ? el("p", { className: "ed-proposal-note" }, String(pr.read_only_notice)) : null,
          sgDetails,
          el("div", { className: "ed-proposal-foot" }, [
            el(
              "span",
              { className: "ed-proposal-id" },
              pr.id ? `검토 번호 ${shortFn ? shortFn(pr.id) : pr.id}` : "승인 워크플로 연계"
            ),
            el("div", { className: "ed-proposal-actions" }, [
              el("a", { className: "ed-link-btn is-primary", href: hilHref }, "승인 검토 →"),
              el("a", { className: "ed-link-btn", href: ontHref }, "계통 →"),
            ]),
          ]),
        ])
      );
    }

    if (Array.isArray(payload.citations) && payload.citations.length) {
      const listEl = el("ol", { className: "ed-src-list" });
      payload.citations.forEach((c, idx) => {
        if (!c || typeof c !== "object") return;
        const id = String(c.id ?? "");
        const href = c.panel_id
          ? buildDeepLink(c.panel_id, c.item_id)
          : safeInternalHref(c.href, buildDeepLink("audit", c.item_id));
        const family = PANEL_FAMILY[String(c.panel_id || "")] || "other";
        const row = el("li", { className: "ed-src-row", "data-cite-item": id, "data-family": family }, [
          el("div", { className: "ed-src-line" }, [
            el("button", { type: "button", className: "ed-src-main", "data-cite-toggle": "", "aria-expanded": "false" }, [
              el("span", { className: "ed-src-num" }, id || "–"),
              el("span", { className: "ed-src-text" }, [
                el("span", { className: "ed-src-label" }, textOrUnknown(c.label)),
                el("span", { className: "ed-src-ref" }, [
                  kindIcon(family),
                  el("span", { className: "ed-src-kind" }, catalogLabel("panel", c.panel_id)),
                  el("code", { className: "ed-src-id" }, textOrUnknown(c.ref_id)),
                ]),
              ]),
              el("span", { className: "ed-src-claims", "data-cite-claims": "" }),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el("a", { className: "ed-src-open", href, "aria-label": `${tx("srcOpen")} [${id}]` }, `${tx("srcOpen")} →`),
          ]),
          el("div", { className: "ed-src-detail" }),
        ]);
        row.style.setProperty("--i", String(idx));
        listEl.appendChild(row);
      });
      /* The badge text is filled by the evidence linker from the recorded verification and
         measurement fields only; until then it shows the explicit not-measured label. */
      const verifyBadge = el(
        "button",
        {
          type: "button",
          className: "ed-verify",
          "data-verify-badge": "",
          "data-verify-toggle": "",
          "data-tone": "neutral",
          "aria-expanded": "false",
          title: tx("flowVerifyHint"),
        },
        [
          createStateGlyph("unknown"),
          el("span", { className: "ed-verify-label", "data-verify-label": "" }, tx("notMeasured")),
          el("span", { className: "ed-verify-sub", "data-verify-sub": "" }),
          el("span", { className: "ed-chev", "aria-hidden": "true" }),
        ]
      );
      frag.appendChild(
        el("section", { className: "ed-src", "data-citations-box": "1", "aria-label": tx("srcTitle") }, [
          el("header", { className: "ed-src-head" }, [
            el("span", { className: "ed-eyebrow" }, tx("srcTitle")),
            el("span", { className: "ed-src-count" }, tx("srcCount", { n: payload.citations.length })),
            verifyBadge,
          ]),
          el("div", { className: "ed-verify-panel", "data-verify-panel": "" }, el("div", { className: "ed-verify-panel-inner" })),
          listEl,
        ])
      );
    }

    if (Array.isArray(payload.followups) && payload.followups.length) {
      const fw = el("div", { className: "chat-followups ed-follow" }, el("span", { className: "ed-eyebrow" }, tx("followTitle")));
      let shown = 0;
      payload.followups.forEach((q) => {
        const txt = String(q || "").trim();
        if (!txt) return;
        const followTextEl = el("span", { className: "ed-follow-text" });
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(followTextEl, txt);
        } else {
          followTextEl.textContent = txt.replace(/`([^`\n]+)`/g, "$1");
        }
        const chip = el("button", { type: "button", className: "ed-follow-chip", "data-quick-ask": txt }, [
          followTextEl,
          el("span", { className: "ed-follow-arrow", "aria-hidden": "true" }, "↗"),
        ]);
        chip.style.setProperty("--i", String(shown));
        shown += 1;
        if (typeof o.onQuickAsk === "function") {
          chip.addEventListener("click", (ev) => {
            ev.preventDefault();
            ev.stopImmediatePropagation();
            o.onQuickAsk(txt);
          });
        }
        fw.appendChild(chip);
      });
      if (shown) frag.appendChild(fw);
    }

    return frag;
  }

  function buildTurnActionBar(opts) {
    const o = opts || {};
    const copyBtn = el("button", { type: "button", className: "chat-ghost-action sse-copy-btn" }, "복사");
    copyBtn.addEventListener("click", () => copyWithFeedback(o.answer || "", copyBtn, "복사"));

    const upBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: "답변이 도움이 되었음" }, "도움됨");
    const downBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: "출처·정확도 보완 필요" }, "보완 필요");
    const setVote = (dir) => {
      const nextUp = dir === "up" && upBtn.getAttribute("aria-pressed") !== "true";
      const nextDown = dir === "down" && downBtn.getAttribute("aria-pressed") !== "true";
      upBtn.setAttribute("aria-pressed", String(nextUp));
      upBtn.classList.toggle("is-active", nextUp);
      downBtn.setAttribute("aria-pressed", String(nextDown));
      downBtn.classList.toggle("is-active", nextDown);
      if (typeof window.fdaiShowToast === "function") {
        window.fdaiShowToast(nextUp ? "긍정 피드백을 기록했습니다." : nextDown ? "보완 요청 피드백을 기록했습니다." : "피드백 선택을 해제했습니다.");
      }
    };
    upBtn.addEventListener("click", () => setVote("up"));
    downBtn.addEventListener("click", () => setVote("down"));

    const reaskBtn = el("button", { type: "button", className: "chat-ghost-action" }, "다시 질문");
    reaskBtn.addEventListener("click", () => {
      if (typeof o.onQuickAsk === "function" && o.userText) o.onQuickAsk(o.userText);
    });

    function sanitizeEngineSessionId(raw) {
      const clean = String(raw || "").trim();
      if (!clean || clean.length > 80 || clean.includes("..")) return "";
      return /^[A-Za-z0-9_.:-]+$/.test(clean) ? clean : "";
    }

    const linkBtn = el("button", { type: "button", className: "chat-ghost-action", "data-copy-msg-link": "" }, "링크 복사");
    linkBtn.addEventListener("click", async () => {
      try {
        const u = new URL(window.location.href);
        const sid = sanitizeEngineSessionId(o.sessionId);
        const tidx = Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0;
        if (window.location.pathname.startsWith("/chat")) {
          if (sid && sid !== "active") u.pathname = "/chat/sessions/" + encodeURIComponent(sid);
          u.searchParams.delete("item");
          u.searchParams.delete("session");
        } else if (sid && sid !== "active") {
          u.searchParams.set("chat", sid);
        }
        u.hash = "turn-" + tidx;
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(u.toString());
          linkBtn.textContent = "링크 복사됨";
          window.setTimeout(() => { linkBtn.textContent = "링크 복사"; }, 1400);
        }
      } catch (_e) {
        linkBtn.textContent = "복사 불가";
        window.setTimeout(() => { linkBtn.textContent = "링크 복사"; }, 1400);
      }
    });

    const hasAnswerText = Boolean(String(o.answer || "").trim());
    const reportBtn = hasAnswerText
      ? el("button", { type: "button", className: "chat-ghost-action", "data-save-live-report": "" }, "리포트 저장")
      : null;
    if (reportBtn) {
      reportBtn.addEventListener("click", async () => {
        if (reportBtn.disabled) return;
        reportBtn.disabled = true;
        reportBtn.textContent = "저장 중…";
        try {
          const resp = await fetch("/api/v4/chat/reports", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({
              title: String(o.userText || "채팅 실측 분석 리포트").slice(0, 120),
              content: String(o.answer || ""),
              session_id: sanitizeEngineSessionId(o.sessionId) || "active",
              turn_index: Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0,
              verification_status: o.verificationStatus || o.measurement || "verified",
            }),
          });
          const data = await resp.json().catch(() => null);
          if (resp.ok && data && data.saved) {
            reportBtn.textContent = "리포트 저장됨";
            const linkEl = el("a", { className: "chat-ghost-action", href: "/evidence/reports" }, "리포트 보기 →");
            reportBtn.replaceWith(linkEl);
          } else {
            reportBtn.disabled = false;
            reportBtn.textContent = "리포트 저장 실패";
            window.setTimeout(() => { reportBtn.textContent = "리포트 저장"; }, 1800);
          }
        } catch (_e) {
          reportBtn.disabled = false;
          reportBtn.textContent = "리포트 저장 실패";
          window.setTimeout(() => { reportBtn.textContent = "리포트 저장"; }, 1800);
        }
      });
    }

    const supportBtn = hasAnswerText
      ? el("button", { type: "button", className: "chat-ghost-action", "data-azure-support-draft": "1" }, "Azure 지원 요청")
      : null;
    if (supportBtn) {
      supportBtn.addEventListener("click", () => {
        openAzureSupportDraftModal({
          userText: String(o.userText || ""),
          answer: String(o.answer || ""),
          sessionId: sanitizeEngineSessionId(o.sessionId) || "active",
          turnIndex: Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0,
        });
      });
    }

    const usageSummary = formatUsageLine(extractStepUsage(o.usage));
    const modelCallLines = Array.isArray(o.modelCalls) && o.modelCalls.length
      ? o.modelCalls
          .map((mc) => {
            if (!mc || typeof mc !== "object") return "";
            const st = publicText(mc.title) || publicText(mc.stage) || publicText(mc.phase) || "step";
            const mod = publicText(mc.model) || tx("noLlmCall");
            const uTxt = formatUsageLine(extractStepUsage(mc));
            const msTxt = finiteOrNull(mc.duration_ms) !== null ? formatDurationMs(mc.duration_ms) : "";
            return [st, mod, uTxt, msTxt].filter(Boolean).join(" · ");
          })
          .filter(Boolean)
      : [];
    const techPanel = el("div", { className: "chat-tech-popover", hidden: true }, [
      el("div", { className: "drawer-tech-list" }, [
        el("div", { className: "drawer-tech-row" }, [el("span", null, "요청 ID"), el("code", null, o.reqId || "req-chat")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "세션 ID"), el("code", null, o.sessionId || "active")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "데이터 출처"), el("code", null, o.source || "console-v4-rust")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "측정 상태"), el("code", null, o.measurement || "measured")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "정책 경계"), el("code", null, o.policyGuard || "read_only_enforced")]),
        o.model ? el("div", { className: "drawer-tech-row" }, [el("span", null, "응답 모델"), el("code", null, String(o.model))]) : null,
        usageSummary ? el("div", { className: "drawer-tech-row" }, [el("span", null, "실측 토큰"), el("code", null, usageSummary)]) : null,
        modelCallLines.length
          ? el("div", { className: "drawer-tech-row" }, [el("span", null, "단계별 호출"), el("code", null, modelCallLines.join(" / "))])
          : null,
        o.timeLabel ? el("div", { className: "drawer-tech-row" }, [el("span", null, "기록 시각"), el("code", null, o.timeLabel)]) : null,
      ]),
    ]);

    const techBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-expanded": "false" }, "기술 상세 ⌄");
    techBtn.addEventListener("click", () => {
      techPanel.hidden = !techPanel.hidden;
      techBtn.setAttribute("aria-expanded", String(!techPanel.hidden));
    });

    const buttons = o.userText && typeof o.onQuickAsk === "function"
      ? [copyBtn, linkBtn, reportBtn, supportBtn, upBtn, downBtn, reaskBtn, techBtn]
      : [copyBtn, linkBtn, reportBtn, supportBtn, upBtn, downBtn, techBtn];
    return { bar: el("div", { className: "chat-action-bar" }, buttons), techPanel };
  }

  /* 6c. Phase 1 Read-Only 4-Step Azure Support Request Draft Modal (LLM-assisted) & Document PIP Helper */
  const SUPPORT_CONTACT_STORAGE_KEY = "fdai-support-contact-profile";
  function loadSavedSupportContact() {
    try {
      const raw = window.localStorage.getItem(SUPPORT_CONTACT_STORAGE_KEY);
      const obj = raw ? JSON.parse(raw) : null;
      return obj && typeof obj === "object" ? obj : {};
    } catch {
      return {};
    }
  }
  function saveSupportContact(contact) {
    try {
      window.localStorage.setItem(SUPPORT_CONTACT_STORAGE_KEY, JSON.stringify(contact || {}));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function clearSavedSupportContact() {
    try {
      window.localStorage.removeItem(SUPPORT_CONTACT_STORAGE_KEY);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function safeSvgPathD(raw) {
    const s = String(raw || "").trim();
    return /^[MLCQSTAHVZmlcqstahvz0-9.,\s-]+$/.test(s) ? s : "";
  }

  function downloadSupportBundleFile(draftState) {
    try {
      const c = draftState.contact || {};
      const md = [
        `# ${draftState.title || "Azure Support Request Draft"}`,
        "",
        `- **Ticket Draft Key**: ${draftState.ticket_name || "fdai-sup-draft"}`,
        `- **Category / Severity**: ${draftState.category || "technical"} / ${draftState.severity || "moderate"}`,
        `- **Azure Service**: ${draftState.service_display_name || ""} (${draftState.service_id || ""})`,
        `- **Problem Classification**: ${draftState.problem_classification_name || ""} (${draftState.problem_classification_id || ""})`,
        `- **Problem Start Time (UTC)**: ${draftState.problem_start_time || ""}`,
        `- **Advanced Diagnostic Consent**: ${draftState.advanced_diagnostic_consent || "Yes"}`,
        `- **Support Language / Availability**: ${draftState.preferred_support_language || "ko-KR"} / ${draftState.require_24x7_response ? "24x7" : "Business Hours"}`,
        `- **Target Resource ID**: ${draftState.resource_id || "(not specified)"}`,
        `- **Contact**: ${c.first_name || ""} ${c.last_name || ""} (${c.email || ""}) · ${c.country || "KOR"}`,
        "",
        "## Description & Grounded Evidence",
        "",
        String(draftState.description || ""),
      ].join("\n");
      const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${String(draftState.ticket_name || "fdai-azure-support").replace(/[^a-zA-Z0-9_-]/g, "_")}.md`;
      a.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1500);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }

  async function openSupportPipHelperWindow(draftState) {
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);
    const buildHelperDom = (doc) => {
      const mk = (tag, styleText, text) => {
        const n = doc.createElement(tag);
        if (styleText) n.setAttribute("style", styleText);
        if (text != null) n.textContent = String(text);
        return n;
      };
      const c = draftState.contact || {};
      doc.title = t("FDAI · Azure 지원 요청 4단계 PIP 도우미", "FDAI · Azure Support 4-Step PIP Helper");
      doc.body.setAttribute(
        "style",
        "margin:0;padding:14px;font-family:system-ui,-apple-system,sans-serif;font-size:12.5px;line-height:1.5;background:#f8fafc;color:#0f172a;display:grid;gap:10px;"
      );
      const head = mk("div", "display:flex;justify-content:space-between;align-items:center;gap:8px;border-bottom:1px solid #cbd5e1;padding-bottom:8px;");
      const progBadge = mk("span", "font-size:12px;font-weight:600;color:#334155;", "");
      progBadge.className = "ed-pip-progress";
      head.append(
        mk("strong", "font-size:13px;", t("Azure 지원 요청 4단계 PIP 도우미", "Azure Support 4-Step PIP Helper")),
        progBadge
      );
      doc.body.appendChild(head);

      let copyableTotal = 0;
      const copiedSet = new Set();
      const refreshPipProgress = () => {
        progBadge.textContent = t(`복사 완료 ${copiedSet.size}/${copyableTotal}`, `Copied ${copiedSet.size}/${copyableTotal}`);
      };

      const addStep = (stepTag, label, value, copyable) => {
        const box = mk("div", "background:#ffffff;border:1px solid #cbd5e1;border-radius:6px;padding:8px 10px;display:grid;gap:5px;");
        const top = mk("div", "display:flex;justify-content:space-between;align-items:center;gap:8px;");
        const titleEl = mk("strong", "font-size:12px;", `${stepTag} · ${label}`);
        top.appendChild(titleEl);
        if (copyable) {
          const stepKey = `${stepTag}:${label}`;
          copyableTotal += 1;
          const btn = mk(
            "button",
            "padding:4px 8px;font-size:12px;border:1px solid #94a3b8;border-radius:4px;background:#f1f5f9;color:#0f172a;cursor:pointer;",
            t("복사", "Copy")
          );
          btn.type = "button";
          btn.addEventListener("click", async () => {
            try {
              await navigator.clipboard.writeText(String(value || ""));
              btn.textContent = t("완료 ✓", "Copied ✓");
              box.style.borderColor = "#2f7d57";
              copiedSet.add(stepKey);
              refreshPipProgress();
            } catch {
              btn.textContent = t("복사 실패", "Failed");
            }
          });
          top.appendChild(btn);
        }
        box.appendChild(top);
        const preview = mk(
          "div",
          "font-size:12px;color:#334155;white-space:pre-wrap;word-break:break-word;max-height:76px;overflow:auto;",
          String(value || "(비어 있음)").slice(0, 360)
        );
        box.appendChild(preview);
        doc.body.appendChild(box);
        refreshPipProgress();
      };

      const sevKo = draftState.severity === "critical" ? "A - 심각 영향" : draftState.severity === "minimal" ? "C - 최소 영향" : "B - 보통 영향";
      addStep("Step 1", t("문제 유형 · 서비스 · 문제 분류", "Category · Service · Classification"), `${draftState.category || "technical"} / ${draftState.service_display_name || ""} > ${draftState.problem_classification_name || ""}`, true);
      addStep("Step 1", t("요약* (Summary / Title)", "Summary* (Title)"), draftState.title, true);
      addStep(
        "Step 2",
        t("지원 방법 선택 요약", "Support Method Summary"),
        `${t("심각도", "Severity")}: ${sevKo} · ${t("고급진단", "Diag Consent")}: ${draftState.advanced_diagnostic_consent || "Yes"} · ${t("연락", "Method")}: ${draftState.preferred_contact_method || "email"} · ${t("가용성", "Availability")}: ${draftState.require_24x7_response ? "24x7" : t("업무 시간", "Business Hours")} · ${t("언어", "Lang")}: ${draftState.preferred_support_language || "ko-KR"}`,
        false
      );
      addStep("Step 3", t("문제 시작 시각 (UTC / KST)", "Problem Start Time"), `${draftState.problem_start_time || ""} (${draftState.preferred_time_zone || "Korea Standard Time"})`, true);
      addStep("Step 3", t("상세 설명* (시크릿 마스킹됨)", "Description* (Secret-Redacted)"), draftState.description, true);
      if (draftState.resource_id) {
        addStep("Step 3", t("대상 리소스 ARM ID", "Target Resource ARM ID"), draftState.resource_id, true);
      }
      addStep(
        "Step 4",
        t("연락처 정보 (이름 · 성 · 이메일 · 국가)", "Contact Details"),
        `${c.first_name || ""} / ${c.last_name || ""} / ${c.email || ""}${c.phone ? ` / ${c.phone}` : ""} / ${c.country || "KOR"}`,
        true
      );
      if (c.email) {
        addStep("Step 4", t("이메일* 단독 복사", "Primary Email*"), c.email, true);
      }

      const foot = mk("div", "display:flex;flex-wrap:wrap;gap:8px;padding-top:4px;");
      const dlBtn = mk(
        "button",
        "padding:6px 10px;font-size:12px;border:1px solid #94a3b8;border-radius:4px;background:#ffffff;color:#0f172a;cursor:pointer;",
        t("Step 3 첨부용 진단 증적 (.md) 다운로드", "Download Step 3 Evidence (.md)")
      );
      dlBtn.type = "button";
      dlBtn.addEventListener("click", () => downloadSupportBundleFile(draftState));
      foot.appendChild(dlBtn);
      doc.body.appendChild(foot);
    };

    try {
      if (window.documentPictureInPicture && typeof window.documentPictureInPicture.requestWindow === "function") {
        const pipWin = await window.documentPictureInPicture.requestWindow({ width: 410, height: 600 });
        buildHelperDom(pipWin.document);
        return "document_pip";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    try {
      const pop = window.open("", "fdaiAzureSupportPip", "width=420,height=620,resizable=yes,scrollbars=yes");
      if (pop && pop.document) {
        pop.document.body.replaceChildren();
        buildHelperDom(pop.document);
        return "popup_fallback";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return "blocked";
  }

  function openAzureSupportDraftModal(ctx) {
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);

    const statusLine = el("div", { className: "ed-support-status" }, t("FDAI 에이전트가 LLM 및 Microsoft.Support 카탈로그로 4단계 지원 케이스 초안을 작성 중… (읽기 전용)", "FDAI agent is synthesizing a 4-step Microsoft.Support case draft… (read-only)"));
    const bodyEl = el("div", { className: "ed-support-body" }, [statusLine]);
    const closeBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("닫기 (Esc)", "Close (Esc)"));
    const modal = el("div", { className: "ed-support-modal ed-support-studio", role: "dialog", "aria-modal": "true", "aria-label": t("Azure 지원 요청 초안", "Azure Support Request Draft") }, [
      el("div", { className: "ed-support-head" }, [
        el("div", { className: "ed-agui-head-text" }, [
          el("span", { className: "ed-support-eyebrow" }, "MICROSOFT AZURE SUPPORT · CASE STUDIO"),
          el("span", { className: "ed-support-title" }, t("Azure 지원 요청(SR) AI 작성 스튜디오", "Azure Support Request (SR) AI Studio")),
          el("span", { className: "ed-agui-sub" }, t("기본 심각도 C(최소 영향) · LLM 맞춤 설명 보강 · 시크릿 자동 마스킹 · 2단계 승인 후 SR 생성", "Default Severity C (Minimal) · AI refinement · Auto secret redaction · 2-step HIL SR creation")),
        ]),
        el("div", { className: "ed-agui-tools" }, [closeBtn]),
      ]),
      bodyEl,
    ]);
    const backdrop = el("div", { className: "ed-agui-fs-backdrop" }, modal);
    const activeControllers = [];
    const closeModal = () => {
      document.removeEventListener("keydown", onEsc);
      activeControllers.forEach((c) => { try { c.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); } });
      backdrop.remove();
    };
    const onEsc = (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        closeModal();
      }
    };
    closeBtn.addEventListener("click", closeModal);
    backdrop.addEventListener("click", (ev) => {
      if (ev.target === backdrop) closeModal();
    });
    document.addEventListener("keydown", onEsc);
    document.body.appendChild(backdrop);

    const requestDraft = async (optsReq) => {
      const ro = optsReq || {};
      const savedContact = loadSavedSupportContact();
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      if (ctrl) activeControllers.push(ctrl);
      const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 18000) : null;
      try {
        const resp = await fetch("/api/v4/chat/support-tickets/draft", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({
            session_id: ctx.sessionId,
            turn_index: ctx.turnIndex,
            user_question: ctx.userText,
            assistant_answer: ctx.answer,
            severity: ro.severity || "minimal",
            category: ro.category || "technical",
            use_llm: ro.useLlm !== false,
            draft_language: ro.draftLang || (isEn ? "en" : "ko"),
            service_name: ro.serviceName || "",
            refinement_instruction: ro.refinementInstruction || "",
            current_description: ro.currentDescription || "",
            contact_first_name: savedContact.first_name || "",
            contact_last_name: savedContact.last_name || "",
            contact_email: savedContact.email || "",
            contact_phone: savedContact.phone || "",
            contact_country: savedContact.country || "KOR",
            additional_emails: Array.isArray(savedContact.additional_emails) ? savedContact.additional_emails : [],
          }),
        });
        const data = await resp.json().catch(() => null);
        return { ok: resp.ok, data };
      } catch {
        return { ok: false, data: null };
      } finally {
        if (timer) window.clearTimeout(timer);
      }
    };

    const renderDraftForm = (data) => {
      const draft = JSON.parse(JSON.stringify(data.draft || {}));
      if (!["minimal", "moderate", "critical"].includes(draft.severity)) draft.severity = "minimal";
      const pf = data.preflight || {};
      const prof = data.operator_profile || {};
      const svcs = Array.isArray(data.services_options) ? data.services_options : [];
      let pcs = Array.isArray(data.problem_classifications) ? data.problem_classifications : [];
      const savedContact = loadSavedSupportContact();
      let severityAConfirmed = false;

      // Top 4-Step Progress Bar
      const stepPills = [
        el("span", { className: "ed-sup-step-pill" }, t("1. 문제 설명", "1. Problem")),
        el("span", { className: "ed-sup-step-pill" }, t("2. 지원 방법", "2. Support")),
        el("span", { className: "ed-sup-step-pill" }, t("3. 상세 설명", "3. Details")),
        el("span", { className: "ed-sup-step-pill" }, t("4. 연락처", "4. Contact")),
      ];
      const stepNav = el("div", { className: "ed-sup-stepper" }, stepPills);

      // Step 1 controls
      const catSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "technical" }, t("기술 (Technical)", "Technical")),
        el("option", { value: "quota" }, t("서비스 및 구독 한도 (Quota)", "Quota")),
        el("option", { value: "billing" }, t("청구 (Billing)", "Billing")),
        el("option", { value: "subscription_management" }, t("구독 관리 (Subscription Management)", "Subscription Management")),
      ]);
      catSelect.value = draft.category || "technical";

      const subInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: prof.subscription_name || t("현재 로그인 활성 구독", "Active signed-in subscription"),
        readOnly: true,
      });

      const svcSelect = el(
        "select",
        { className: "ed-support-input" },
        svcs.length
          ? svcs.map((s) => {
              const opt = el("option", { value: s.id || "" }, s.display_name || s.name || "");
              opt.dataset.svcName = s.name || "";
              if (s.id === draft.service_id) opt.selected = true;
              return opt;
            })
          : [el("option", { value: draft.service_id || "" }, draft.service_display_name || "Azure Service")]
      );

      const pcSelect = el("select", { className: "ed-support-input" });
      const populatePcSelect = (list, selectedId) => {
        pcSelect.replaceChildren();
        if (!list.length) {
          pcSelect.appendChild(el("option", { value: selectedId || "" }, draft.problem_classification_name || "General Technical Issue"));
          return;
        }
        list.forEach((p) => {
          const opt = el("option", { value: p.id || "" }, p.display_name || p.name || "");
          if (p.id === selectedId) opt.selected = true;
          pcSelect.appendChild(opt);
        });
      };
      populatePcSelect(pcs, draft.problem_classification_id);

      svcSelect.addEventListener("change", async () => {
        const svcName = svcSelect.selectedOptions?.[0]?.dataset?.svcName || "";
        if (!svcName) { syncAll(); return; }
        pcSelect.disabled = true;
        try {
          const r = await fetch(`/api/v4/chat/support-tickets/classifications?service=${encodeURIComponent(svcName)}`, { headers: { Accept: "application/json" } });
          const j = await r.json().catch(() => null);
          if (r.ok && j && Array.isArray(j.problem_classifications)) {
            pcs = j.problem_classifications;
            populatePcSelect(pcs, pcs[0]?.id || "");
          }
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        pcSelect.disabled = false;
        syncAll();
      });

      const titleInput = el("input", { type: "text", className: "ed-support-input", value: draft.title || "" });

      // Step 2: Segmented Severity Cards (Default C = minimal; A triggers cost/severity 2-step confirmation!)
      const sevCards = [
        { val: "minimal", code: "C", title: t("최소 영향 (권장)", "Minimal (Default)"), desc: t("점검 확인 · 작업 자문 · 권한 문의", "Checks, guidance & permissions") },
        { val: "moderate", code: "B", title: t("보통 영향", "Moderate"), desc: t("비핵심 기능 저하 · 부분 오류", "Degraded non-critical workload") },
        { val: "critical", code: "A", title: t("심각 영향 (주의)", "Critical (Caution)"), desc: t("프로덕션 전면 장애 전용", "Production-wide outage only") },
      ];
      const sevBtnMap = new Map();
      const sevAGuard = el("div", { className: "ed-sev-a-guard", hidden: true });

      const renderSevAGuard = () => {
        sevAGuard.replaceChildren();
        if (draft.severity !== "critical") {
          sevAGuard.hidden = true;
          return;
        }
        sevAGuard.hidden = false;
        if (severityAConfirmed) {
          const undoBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("C(최소 영향)로 변경", "Switch to C (Minimal)"));
          undoBtn.addEventListener("click", () => selectSeverity("minimal"));
          sevAGuard.append(
            el("div", { className: "ed-sev-a-head" }, [
              el("strong", {}, t("심각도 A(Critical) 확인됨 — 프로덕션 전면 장애 기준", "Severity A (Critical) confirmed")),
              undoBtn,
            ])
          );
          return;
        }
        const toCBtn = el("button", { type: "button", className: "ed-agui-tool-btn ed-support-primary-btn" }, t("C (최소 영향)로 되돌리기 (권장)", "Revert to C (Recommended)"));
        const toBBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("B (보통 영향)로 변경", "Switch to B (Moderate)"));
        const keepABtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("실제 프로덕션 전면 장애임 — A 유지 확인", "Confirm production outage — keep A"));
        toCBtn.addEventListener("click", () => selectSeverity("minimal"));
        toBBtn.addEventListener("click", () => selectSeverity("moderate"));
        keepABtn.addEventListener("click", () => {
          severityAConfirmed = true;
          renderSevAGuard();
          syncAll();
        });
        sevAGuard.append(
          el("div", { className: "ed-sev-a-title" }, t("심각도 A (Critical) 선택 확인 — 비용 · SLA 에스컬레이션 안내", "Severity A (Critical) Confirmation — Cost & Escalation Notice")),
          el(
            "p",
            { className: "ed-insight-note" },
            t(
              "심각도 A는 실제 프로덕션 비즈니스 전면 중단 장애에만 사용해야 합니다. 24×7 긴급 에스컬레이션 및 지원 플랜 정책에 따라 비용·내부 심사 대상이 될 수 있으며, FDAI 점검 확인·작업 가이드·권한 문의는 심각도 C(최소 영향) 또는 B를 강력히 권장합니다.",
              "Severity A is reserved for critical production outages. It may trigger 24x7 escalation/support-plan cost review. For verification, guidance, or permission inquiries, Severity C or B is strongly recommended."
            )
          ),
          el("div", { className: "ed-agui-tools" }, [toCBtn, toBBtn, keepABtn])
        );
      };

      const selectSeverity = (val) => {
        draft.severity = val;
        if (val !== "critical") severityAConfirmed = false;
        sevBtnMap.forEach((b, k) => {
          const active = k === val;
          b.classList.toggle("is-active", active);
          b.setAttribute("aria-pressed", active ? "true" : "false");
        });
        renderSevAGuard();
        syncAll();
      };

      const sevGrid = el(
        "div",
        { className: "ed-sev-grid", role: "group", "aria-label": t("심각도 선택", "Severity") },
        sevCards.map((sc) => {
          const b = el("button", { type: "button", className: `ed-sev-card${draft.severity === sc.val ? " is-active" : ""}`, "aria-pressed": draft.severity === sc.val ? "true" : "false" }, [
            el("div", { className: "ed-sev-card-top" }, [
              el("span", { className: "ed-sev-code" }, sc.code),
              el("strong", {}, sc.title),
            ]),
            el("span", { className: "ed-sev-desc" }, sc.desc),
          ]);
          b.addEventListener("click", () => selectSeverity(sc.val));
          sevBtnMap.set(sc.val, b);
          return b;
        })
      );

      const consentSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "Yes" }, t("액세스 허용 (권장 · 읽기 전용)", "Allow access (Recommended)")),
        el("option", { value: "No" }, t("액세스 허용 안 함", "Do not allow")),
      ]);
      consentSelect.value = draft.advanced_diagnostic_consent || "Yes";

      const contactMethodSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "email" }, t("이메일 (Email)", "Email")),
        el("option", { value: "phone" }, t("전화 (Phone)", "Phone")),
      ]);
      contactMethodSelect.value = draft.preferred_contact_method || "email";

      const availSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "business" }, t("업무 시간 (Business Hours)", "Business Hours")),
        el("option", { value: "24x7" }, t("24x7 연중무휴 지원", "24x7 Support")),
      ]);
      availSelect.value = draft.require_24x7_response ? "24x7" : "business";

      const langSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "ko-KR" }, t("한국어 (ko-KR)", "Korean (ko-KR)")),
        el("option", { value: "en-US" }, t("English (채팅 지원 가능)", "English (Chat supported)")),
      ]);
      langSelect.value = draft.preferred_support_language || (data.draft_language === "en" ? "en-US" : "ko-KR");

      // Step 3 controls + Interactive AI Description Refinement Studio
      const toLocalDatetimeInput = (iso) => {
        const d = iso ? new Date(iso) : new Date();
        if (Number.isNaN(d.getTime())) return new Date().toISOString().slice(0, 16);
        const pad = (n) => String(n).padStart(2, "0");
        return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
      };
      const startTimeInput = el("input", { type: "datetime-local", className: "ed-support-input", value: toLocalDatetimeInput(draft.problem_start_time) });
      const useNowCheck = el("input", { type: "checkbox" });
      useNowCheck.addEventListener("change", () => {
        if (useNowCheck.checked) {
          startTimeInput.value = toLocalDatetimeInput(new Date().toISOString());
          syncAll();
        }
      });
      const tzSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "Korea Standard Time" }, "(UTC+09:00) 서울 (Korea Standard Time)"),
        el("option", { value: "UTC" }, "(UTC+00:00) 협정 세계시 (UTC)"),
        el("option", { value: "Pacific Standard Time" }, "(UTC-08:00) 태평양 표준시 (PST)"),
      ]);
      tzSelect.value = draft.preferred_time_zone || "Korea Standard Time";
      const resInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: draft.resource_id || "",
        placeholder: "/subscriptions/.../resourceGroups/.../providers/...",
      });
      const descArea = el("textarea", { className: "ed-support-textarea", rows: "9" });
      descArea.value = draft.description || "";

      // Interactive AI Refinement Bar right below Description
      const refineInput = el("input", {
        type: "text",
        className: "ed-support-input ed-support-refine-input",
        placeholder: t("AI에게 설명 보강 지시 (예: 이 작업을 수행하려면 어떤 권한이 있어야 하는지도 포함시켜줘)", "Ask AI to refine description (e.g., Include what RBAC permissions are needed for this change)"),
      });
      const refineBtn = el("button", { type: "button", className: "ed-agui-tool-btn ed-support-primary-btn" }, t("✨ AI 설명 재생성", "✨ AI Rewrite"));
      const refineStatus = el("span", { className: "ed-insight-note" }, "");

      const runDescriptionRefine = async (instructionText, langOverride) => {
        const inst = String(instructionText || refineInput.value || "").trim();
        const targetLang = langOverride || (langSelect.value === "en-US" ? "en" : "ko");
        refineBtn.disabled = true;
        refineStatus.textContent = t("AI가 Microsoft 지원 엔지니어용 설명을 다시 작성 중…", "AI is rewriting case description for Microsoft Support…");
        const res = await requestDraft({
          draftLang: targetLang,
          useLlm: true,
          severity: draft.severity,
          category: catSelect.value,
          serviceName: svcSelect.selectedOptions?.[0]?.dataset?.svcName || "",
          refinementInstruction: inst,
          currentDescription: descArea.value,
        });
        refineBtn.disabled = false;
        if (res.ok && res.data && res.data.draft) {
          if (res.data.draft.title) titleInput.value = res.data.draft.title;
          if (res.data.draft.description) descArea.value = res.data.draft.description;
          refineInput.value = "";
          refineStatus.textContent = res.data.llm_refined
            ? t("✓ AI가 요청 사항을 설명에 자연스럽게 반영했습니다.", "✓ AI updated the description with your request.")
            : t("✓ 요청 사항을 설명 섹션에 반영했습니다.", "✓ Added your request to the description.");
          syncAll();
        } else {
          refineStatus.textContent = t("재생성 실패 — 잠시 후 다시 시도하세요.", "Rewrite failed — please retry.");
        }
      };
      refineBtn.addEventListener("click", () => runDescriptionRefine(refineInput.value, null));
      refineInput.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          runDescriptionRefine(refineInput.value, null);
        }
      });

      const quickRefineChips = [
        [t("+ 필요 권한(RBAC) 문의 포함", "+ Ask required RBAC permissions"), t("이 작업을 수행하려면 어떤 Azure RBAC 권한이 필요한지도 엔지니어가 안내할 수 있도록 설명에 자연스럽게 포함시켜줘", "Include a clear question asking what minimum Azure RBAC permissions are required to perform this task.")],
        [t("+ 단계별 절차·롤백 안내 요청", "+ Ask step-by-step & rollback"), t("안전한 단계별 작업 절차와 문제 발생 시 롤백 방법도 함께 안내해 달라고 포함시켜줘", "Ask Microsoft Support for official step-by-step remediation steps and a safe rollback procedure.")],
        [t("+ 영문 엔지니어 톤으로 변환", "+ Rewrite in English"), t("Microsoft Support 엔지니어용 명확하고 정중한 영문 케이스로 전체 재작성해줘", "Rewrite the entire title and description in crisp professional English for Microsoft Support engineers."), "en"],
        [t("+ 핵심만 간결하게 요약", "+ Make concise"), t("불필요한 중복을 줄이고 핵심 사실과 질문 위주로 간결하게 재작성해줘", "Make the description more concise while preserving all technical facts and questions.")],
      ].map(([label, promptTxt, forcedLang]) => {
        const chip = el("button", { type: "button", className: "ed-refine-chip" }, label);
        chip.addEventListener("click", () => {
          if (forcedLang === "en") langSelect.value = "en-US";
          runDescriptionRefine(promptTxt, forcedLang || null);
        });
        return chip;
      });

      const aiRefineBox = el("div", { className: "ed-support-refine-box" }, [
        el("div", { className: "ed-support-refine-head" }, [
          el("strong", {}, t("✨ AI 설명 맞춤 보강", "✨ AI Case Description Refiner")),
          el("span", { className: "ed-insight-note" }, t("원하는 확인 사항을 입력하면 지원 엔지니어용 본문에 자연스럽게 녹여 다시 씁니다.", "Describe what else to ask and AI rewrites the engineer-ready case body.")),
        ]),
        el("div", { className: "ed-refine-chips" }, quickRefineChips),
        el("div", { className: "ed-support-refine-row" }, [refineInput, refineBtn]),
        refineStatus,
      ]);

      // Step 4 controls
      const cInit = draft.contact || {};
      const fnInput = el("input", { type: "text", className: "ed-support-input", value: cInit.first_name || savedContact.first_name || prof.first_name || "", placeholder: t("이름", "First name") });
      const lnInput = el("input", { type: "text", className: "ed-support-input", value: cInit.last_name || savedContact.last_name || prof.last_name || "", placeholder: t("성", "Last name") });
      const emailInput = el("input", { type: "email", className: "ed-support-input", value: cInit.email || savedContact.email || prof.email || "", placeholder: "name@company.com" });
      const phoneInput = el("input", { type: "tel", className: "ed-support-input", value: cInit.phone || savedContact.phone || "", placeholder: "+82-10-0000-0000" });
      const countrySelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "KOR" }, t("대한민국 (KOR)", "Korea (KOR)")),
        el("option", { value: "USA" }, t("미국 (USA)", "United States (USA)")),
        el("option", { value: "JPN" }, t("일본 (JPN)", "Japan (JPN)")),
        el("option", { value: "SGP" }, t("싱가포르 (SGP)", "Singapore (SGP)")),
      ]);
      countrySelect.value = cInit.country || savedContact.country || "KOR";
      const addEmailInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: Array.isArray(cInit.additional_emails) && cInit.additional_emails.length
          ? cInit.additional_emails.join(", ")
          : Array.isArray(savedContact.additional_emails)
          ? savedContact.additional_emails.join(", ")
          : "",
        placeholder: "teammate@company.com",
      });
      const saveContactCheck = el("input", { type: "checkbox" });
      saveContactCheck.checked = true;
      const clearContactBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("저장된 연락처 삭제", "Clear Saved Contact"));
      clearContactBtn.addEventListener("click", () => {
        clearSavedSupportContact();
        saveContactCheck.checked = false;
        fnInput.value = "";
        lnInput.value = "";
        emailInput.value = "";
        phoneInput.value = "";
        addEmailInput.value = "";
        syncAll();
      });

      // Right Sidebar: Live Readiness + Engineer Preview + Existing Tickets + API JSON
      const readinessText = el("div", { className: "ed-sup-readiness-txt" }, "");
      const readinessFill = el("div", { className: "ed-sup-progress-fill" });
      const checklistEl = el("div", { className: "ed-sup-checklist" });
      const engPreviewEl = el("div", { className: "ed-sup-eng-preview" });
      const previewPre = el("pre", { className: "ed-insight-code cs-code-block" }, "");

      const existingTickets = Array.isArray(pf.existing_tickets) ? pf.existing_tickets : [];
      const preflightCard = el("div", { className: "ed-sup-side-card" }, [
        el("div", { className: "ed-sup-side-title" }, t("Microsoft.Support 연결 현황", "Microsoft.Support Preflight")),
        el("div", { className: "ed-const-chips" }, [
          el("span", { className: "cs-badge tone-neutral" }, pf.provider_reachable ? t(`서비스 ${pf.services_catalog_count || 0}개 연결`, `${pf.services_catalog_count || 0} services`) : t("오프라인 폴백", "Offline")),
          el("span", { className: "cs-badge tone-neutral" }, t(`기존 티켓 ${pf.existing_tickets_count || 0}건`, `${pf.existing_tickets_count || 0} tickets`)),
          el("span", { className: "cs-badge tone-neutral" }, t(`시크릿 마스킹 ${draft.redacted_secret_count || 0}건`, `Redacted ${draft.redacted_secret_count || 0}`)),
        ]),
        existingTickets.length
          ? el(
              "div",
              { className: "ed-agui-tree" },
              existingTickets.slice(0, 3).map((tk) =>
                el("div", { className: "ed-agui-tree-row" }, [
                  el("span", {}, String(tk.title || tk.support_ticket_id || "Ticket").slice(0, 34)),
                  el("span", { className: "cs-badge tone-neutral" }, `${tk.status || "Open"} · ${tk.severity || ""}`),
                ])
              )
            )
          : null,
      ]);

      // Footer Sticky Action Bar + 2-step SR Creation Confirmation Panel
      const srConfirmWrap = el("div", { className: "ed-sup-confirm-panel adv-inline-confirm", hidden: true });
      const srResultEl = el("div", { className: "ed-sup-result", hidden: true });
      const pipStatus = el("span", { className: "ed-insight-note" }, "");

      const syncAll = () => {
        draft.category = catSelect.value;
        draft.service_id = svcSelect.value;
        draft.service_display_name = svcSelect.selectedOptions?.[0]?.textContent || draft.service_display_name;
        draft.problem_classification_id = pcSelect.value;
        draft.problem_classification_name = pcSelect.selectedOptions?.[0]?.textContent || draft.problem_classification_name;
        draft.title = titleInput.value.trim();
        draft.advanced_diagnostic_consent = consentSelect.value;
        draft.preferred_contact_method = contactMethodSelect.value;
        draft.require_24x7_response = availSelect.value === "24x7";
        draft.preferred_support_language = langSelect.value;
        const dtParsed = startTimeInput.value ? new Date(startTimeInput.value) : new Date();
        draft.problem_start_time = Number.isNaN(dtParsed.getTime()) ? new Date().toISOString() : dtParsed.toISOString();
        draft.preferred_time_zone = tzSelect.value;
        draft.resource_id = resInput.value.trim();
        draft.description = descArea.value;
        const addList = addEmailInput.value
          .split(",")
          .map((s) => s.trim())
          .filter((s) => s.includes("@"));
        draft.contact = {
          first_name: fnInput.value.trim(),
          last_name: lnInput.value.trim(),
          email: emailInput.value.trim(),
          phone: phoneInput.value.trim(),
          country: countrySelect.value,
          additional_emails: addList,
        };
        if (saveContactCheck.checked) saveSupportContact(draft.contact);
        else clearSavedSupportContact();

        const step1Ok = Boolean(draft.service_id && draft.problem_classification_id && draft.title);
        const step2Ok = draft.severity !== "critical" || severityAConfirmed;
        const step3Ok = Boolean(draft.description.trim());
        const step4Ok = Boolean(
          draft.contact.first_name &&
          draft.contact.last_name &&
          draft.contact.email.includes("@") &&
          (draft.preferred_contact_method !== "phone" || draft.contact.phone)
        );
        const stepStates = [step1Ok, step2Ok, step3Ok, step4Ok];
        const doneCount = stepStates.filter(Boolean).length;
        stepPills.forEach((pill, i) => pill.classList.toggle("is-done", stepStates[i]));
        readinessFill.style.width = `${Math.round((doneCount / 4) * 100)}%`;

        const missing = [];
        if (!draft.service_id) missing.push(t("Step 1 서비스*(Step 1 Service*)", "Step 1 Service*"));
        if (!draft.problem_classification_id) missing.push(t("Step 1 문제 분류*", "Step 1 Classification*"));
        if (!draft.title) missing.push(t("Step 1 요약*", "Step 1 Title*"));
        if (draft.severity === "critical" && !severityAConfirmed) missing.push(t("Step 2 심각도 A 확인*", "Step 2 Confirm Severity A*"));
        if (!draft.description.trim()) missing.push(t("Step 3 설명*", "Step 3 Description*"));
        if (!draft.contact.first_name) missing.push(t("Step 4 이름*", "Step 4 First Name*"));
        if (!draft.contact.last_name) missing.push(t("Step 4 성*", "Step 4 Last Name*"));
        if (!draft.contact.email.includes("@")) missing.push(t("Step 4 이메일*", "Step 4 Email*"));
        if (draft.preferred_contact_method === "phone" && !draft.contact.phone) missing.push(t("Step 4 전화번호*", "Step 4 Phone*"));

        readinessText.textContent = missing.length === 0
          ? t("✓ 4/4 단계 준비 완료 — SR 생성 또는 포털 PIP 도우미로 바로 진행할 수 있습니다.", "✓ 4/4 Steps Ready — click Create SR or open Portal + PIP Helper.")
          : t(`${doneCount}/4 단계 완료 · 누락: ${missing.join(" · ")}`, `${doneCount}/4 ready · Missing: ${missing.join(" · ")}`);

        checklistEl.replaceChildren(
          ...[
            [t("1단계 · 서비스 · 분류 · 요약", "Step 1 · Service & Summary"), step1Ok],
            [t("2단계 · 심각도 · 진단 허용", "Step 2 · Severity & Consent"), step2Ok],
            [t("3단계 · 발생 시각 · 상세 설명", "Step 3 · Time & Description"), step3Ok],
            [t("4단계 · 이름 · 성 · 이메일", "Step 4 · Operator Contact"), step4Ok],
          ].map(([lbl, ok]) =>
            el("div", { className: "ed-sup-check-item" }, [
              el("span", { className: `ed-sup-dot${ok ? " is-ok" : ""}` }),
              el("span", {}, lbl),
            ])
          )
        );

        const sevLabel = draft.severity === "critical" ? "A · Critical" : draft.severity === "moderate" ? "B · Moderate" : "C · Minimal";
        engPreviewEl.replaceChildren(
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("요약", "Summary")), el("span", { className: "ed-const-row-val" }, draft.title || "—")]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("서비스 경로", "Service")), el("span", { className: "ed-const-row-val" }, `${draft.service_display_name || "—"} › ${draft.problem_classification_name || "—"}`)]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("심각도 · 언어", "Severity · Lang")), el("span", { className: "ed-const-row-val" }, `${sevLabel} · ${draft.preferred_support_language}`)]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("연락처", "Contact")), el("span", { className: "ed-const-row-val" }, `${draft.contact.first_name} ${draft.contact.last_name} (${draft.contact.email || "—"})`)])
        );

        const putObj = JSON.parse(JSON.stringify(draft.api_put_preview || {}));
        if (putObj.body && putObj.body.properties) {
          const pr = putObj.body.properties;
          pr.title = draft.title;
          pr.description = draft.description;
          pr.severity = draft.severity;
          pr.serviceId = draft.service_id;
          pr.problemClassificationId = draft.problem_classification_id;
          pr.problemStartTime = draft.problem_start_time;
          pr.require24X7Response = draft.require_24x7_response;
          pr.advancedDiagnosticConsent = draft.advanced_diagnostic_consent;
          pr.contactDetails = {
            firstName: draft.contact.first_name || "<REQUIRED_FIRST_NAME>",
            lastName: draft.contact.last_name || "<REQUIRED_LAST_NAME>",
            preferredContactMethod: draft.preferred_contact_method,
            primaryEmailAddress: draft.contact.email || "<REQUIRED_EMAIL>",
            preferredTimeZone: draft.preferred_time_zone,
            country: draft.contact.country,
            preferredSupportLanguage: draft.preferred_support_language,
          };
          if (draft.contact.phone) pr.contactDetails.phoneNumber = draft.contact.phone;
          if (addList.length) pr.contactDetails.additionalEmailAddresses = addList;
          if (draft.resource_id && draft.category === "technical") {
            pr.technicalTicketDetails = { resourceId: draft.resource_id };
          } else {
            delete pr.technicalTicketDetails;
          }
        }
        previewPre.textContent = JSON.stringify(putObj, null, 2);
      };

      [
        catSelect, svcSelect, pcSelect, titleInput,
        consentSelect, contactMethodSelect, availSelect, langSelect,
        startTimeInput, tzSelect, resInput, descArea,
        fnInput, lnInput, emailInput, phoneInput, countrySelect, addEmailInput, saveContactCheck,
      ].forEach((n) => n.addEventListener("input", syncAll));
      renderSevAGuard();
      syncAll();

      // Side-by-Side Split Window + Always-on-Top Document PIP Helper (best-possible Page-in-Page under browser X-Frame-Options/CSP)
      const portalPipBtn = el(
        "button",
        {
          type: "button",
          className: "ed-agui-tool-btn",
          title: t(
            "브라우저 보안 정책(X-Frame-Options/CSP)으로 Azure Portal의 직접 iframe 임베드는 차단되므로, 화면 우측 나란히 창 + 항상 위에 떠 있는 Document PIP 도우미로 연결합니다.",
            "Azure Portal blocks iframe embedding via CSP/X-Frame-Options; opens a side-by-side Portal window + Always-on-Top Document PIP helper."
          ),
        },
        t("Azure Portal 나란히 열기 + PIP 도우미", "Open Portal Side-by-Side + PIP")
      );
      portalPipBtn.addEventListener("click", async () => {
        syncAll();
        const portalUrl = String(draft.portal_deeplink || "https://portal.azure.com/#create/Microsoft.Support");
        if (portalUrl.startsWith("https://portal.azure.com/")) {
          const sw = window.screen?.availWidth || 1440;
          const sh = window.screen?.availHeight || 900;
          const pw = Math.max(760, Math.round(sw * 0.54));
          const left = Math.max(0, sw - pw);
          window.open(
            portalUrl,
            "fdaiAzurePortalSplit",
            `left=${left},top=0,width=${pw},height=${sh},resizable=yes,scrollbars=yes`
          );
        }
        const mode = await openSupportPipHelperWindow(draft);
        pipStatus.textContent =
          mode === "document_pip"
            ? t("우측 Azure Portal 창과 항상 위 Document PIP 도우미가 열렸습니다.", "Side-by-side Portal + Always-on-Top PIP opened.")
            : mode === "popup_fallback"
            ? t("우측 Azure Portal 창과 도우미 팝업이 열렸습니다.", "Side-by-side Portal + helper popup opened.")
            : t("팝업 차단을 해제하거나 증적(.md)을 다운로드해 붙여넣으세요.", "Allow popups or download evidence (.md).");
      });

      const dlBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("증적 (.md)", "Evidence (.md)"));
      dlBtn.addEventListener("click", () => { syncAll(); downloadSupportBundleFile(draft); });

      // Primary SR Creation CTA with 2-step HIL confirmation (Constitution Principle 7)
      const createSrBtn = el(
        "button",
        { type: "button", className: "ed-sup-cta-btn", "data-create-azure-sr": "1" },
        t("SR 생성 (Azure 지원 요청)", "Create SR (Azure Support)")
      );
      createSrBtn.addEventListener("click", () => {
        syncAll();
        srResultEl.hidden = true;
        if (draft.severity === "critical" && !severityAConfirmed) {
          renderSevAGuard();
          sevAGuard.scrollIntoView({ behavior: "smooth", block: "center" });
          return;
        }
        srConfirmWrap.hidden = false;
        srConfirmWrap.replaceChildren();
        const cancelConfirmBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("취소", "Cancel"));
        const finalExecBtn = el("button", { type: "button", className: "ed-sup-cta-btn" }, t("최종 확인 · SR 생성 실행", "Confirm & Create SR"));
        cancelConfirmBtn.addEventListener("click", () => { srConfirmWrap.hidden = true; });
        finalExecBtn.addEventListener("click", async () => {
          finalExecBtn.disabled = true;
          finalExecBtn.textContent = t("Azure 사전 검증 · SR 처리 중…", "Verifying & creating SR…");
          try {
            const resp = await fetch("/api/v4/chat/support-tickets/submit", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({
                confirm_human_approval: true,
                confirm_severity_a: severityAConfirmed,
                session_id: ctx.sessionId,
                turn_index: ctx.turnIndex,
                title: draft.title,
                description: draft.description,
                severity: draft.severity,
                category: draft.category,
                resource_id: draft.resource_id,
                service_id: draft.service_id,
                service_display_name: draft.service_display_name,
                problem_classification_id: draft.problem_classification_id,
                problem_classification_name: draft.problem_classification_name,
                advanced_diagnostic_consent: draft.advanced_diagnostic_consent,
                preferred_contact_method: draft.preferred_contact_method,
                require_24x7_response: draft.require_24x7_response,
                preferred_support_language: draft.preferred_support_language,
                problem_start_time: draft.problem_start_time,
                preferred_time_zone: draft.preferred_time_zone,
                contact_first_name: draft.contact.first_name,
                contact_last_name: draft.contact.last_name,
                contact_email: draft.contact.email,
                contact_phone: draft.contact.phone,
                contact_country: draft.contact.country,
                additional_emails: draft.contact.additional_emails,
              }),
            });
            const resJson = await resp.json().catch(() => ({}));
            srResultEl.hidden = false;
            srConfirmWrap.hidden = true;
            if (resp.ok && resJson.ok && resJson.receipt) {
              const rc = resJson.receipt;
              if (rc.submitted) {
                srResultEl.textContent = t(
                  `✓ Azure Support Request 생성 완료 · 티켓 번호: ${rc.support_ticket_id || rc.ticket_name} (상태: ${rc.status || "Open"})`,
                  `✓ Azure Support Request created · Ticket ID: ${rc.support_ticket_id || rc.ticket_name}`
                );
              } else {
                const availTxt = rc.name_check?.checked
                  ? (rc.name_check.name_available ? t("티켓명 사용 가능 ✓", "Ticket name available ✓") : t("티켓명 중복", "Name unavailable"))
                  : t("로컬 사전 검증 완료", "Local precheck passed");
                srResultEl.textContent = `${availTxt} — ${isEn ? (rc.message_en || "") : (rc.message_ko || "")}`;
              }
            } else {
              const miss = Array.isArray(resJson.missing_fields) ? ` (${resJson.missing_fields.join(", ")})` : "";
              srResultEl.textContent = t(
                `SR 생성 보류: ${resJson.message || resJson.error || `HTTP ${resp.status}`}${miss}`,
                `SR creation blocked: ${resJson.message || resJson.error || `HTTP ${resp.status}`}${miss}`
              );
            }
          } catch {
            srResultEl.hidden = false;
            srResultEl.textContent = t("네트워크 오류로 SR 요청에 실패했습니다.", "Network error submitting SR.");
          } finally {
            finalExecBtn.disabled = false;
            finalExecBtn.textContent = t("최종 확인 · SR 생성 실행", "Confirm & Create SR");
          }
        });
        srConfirmWrap.append(
          el("div", { className: "ed-sup-confirm-msg" }, t(
            `최종 확인: [${draft.service_display_name || "Azure"}] · 심각도 ${draft.severity.toUpperCase()} · 담당자 ${draft.contact.email || "(미입력)"}로 Azure 지원 요청(SR)을 생성할까요? (시크릿 자동 마스킹 적용됨)`,
            `Final confirmation: Create Azure SR for [${draft.service_display_name || "Azure"}] (${draft.severity.toUpperCase()}) with contact ${draft.contact.email || "(missing)"}?`
          )),
          el("div", { className: "ed-agui-tools" }, [cancelConfirmBtn, finalExecBtn])
        );
      });

      const stepBox = (stepTitle, children) =>
        el("section", { className: "ed-support-step" }, [
          el("div", { className: "ed-support-step-title" }, stepTitle),
          ...children,
        ]);

      const leftCol = el("div", { className: "ed-sup-col-main" }, [
        stepBox(t("1단계 · 문제 설명", "Step 1 · Problem Description"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제 유형 *", "Issue Type *")), catSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("구독", "Subscription")), subInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("서비스 *", "Service *")), svcSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제 분류 *", "Problem Classification *")), pcSelect]),
          ]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("요약 * (Summary)", "Summary *")), titleInput]),
        ]),
        stepBox(t("2단계 · 지원 방법 선택", "Step 2 · Support Method"), [
          el("div", { className: "ed-support-field" }, [el("span", {}, t("심각도 * (기본 C 권장)", "Severity * (Default C recommended)")), sevGrid]),
          sevAGuard,
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("고급 진단 정보 수집 허용 *", "Advanced Diagnostic Consent *")), consentSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("기본 연락 방법 *", "Contact Method *")), contactMethodSelect]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("가용성 *", "Availability *")), availSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("지원 언어 *", "Support Language *")), langSelect]),
          ]),
          el("p", { className: "ed-insight-note" }, t("안내: Azure Portal 기준 채팅은 영어로만 지원됩니다. 영문 케이스가 필요하면 아래 'AI 설명 맞춤 보강'의 영문 변환 칩을 클릭하세요.", "Note: Azure Portal live chat is supported in English only. Use the English chip below to rewrite cleanly.")),
        ]),
        stepBox(t("3단계 · 상세 정보 추가 (엔지니어용 설명)", "Step 3 · Additional Details (Engineer-Ready)"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제가 언제 시작되었나요? *", "When did the problem start? *")), startTimeInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("시간대 *", "Time Zone *")), tzSelect]),
          ]),
          el("label", { className: "ed-support-check" }, [useNowCheck, el("span", {}, t("확실하지 않습니다. 현재 시간을 사용하세요.", "I'm not sure — use current time."))]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("대상 리소스 ARM ID (선택)", "Target ARM Resource ID (optional)")), resInput]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("설명 * (시크릿 자동 마스킹 완료)", "Description * (Secret-Redacted)")), descArea]),
          aiRefineBox,
        ]),
        stepBox(t("4단계 · 연락처 정보 확인", "Step 4 · Contact Information"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("이름 *", "First Name *")), fnInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("성 *", "Last Name *")), lnInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("이메일 *", "Email *")), emailInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("전화번호", "Phone Number")), phoneInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("국가/지역 *", "Country/Region *")), countrySelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("추가 알림 이메일 (쉼표 구분)", "Additional Emails")), addEmailInput]),
          ]),
          el("div", { className: "ed-agui-tools" }, [
            el("label", { className: "ed-support-check" }, [saveContactCheck, el("span", {}, t("이후 지원 요청을 위해 연락처 저장", "Save contact for future requests"))]),
            clearContactBtn,
          ]),
        ]),
      ]);

      const rightCol = el("aside", { className: "ed-sup-col-side" }, [
        el("div", { className: "ed-sup-side-card" }, [
          el("div", { className: "ed-sup-side-title" }, t("케이스 준비 상태", "Case Readiness")),
          el("div", { className: "ed-sup-progress-bar" }, readinessFill),
          readinessText,
          checklistEl,
        ]),
        el("div", { className: "ed-sup-side-card" }, [
          el("div", { className: "ed-sup-side-title" }, t("지원 엔지니어 수신 요약", "Support Engineer Preview")),
          el("div", { className: "ed-const-list" }, [engPreviewEl]),
        ]),
        preflightCard,
        el("details", { className: "ed-session-insight" }, [
          el("summary", { className: "ed-session-insight-head" }, [
            el("span", { className: "ed-eyebrow" }, "2024-04-01 PUT"),
            el("span", { className: "ed-session-insight-title" }, t(`API 페이로드 (${draft.ticket_name})`, `API Payload (${draft.ticket_name})`)),
            el("span", { className: "ed-chev", "aria-hidden": "true" }),
          ]),
          el("div", { className: "ed-session-insight-body" }, [previewPre]),
        ]),
      ]);

      const cancelFooterBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("취소", "Cancel"));
      cancelFooterBtn.addEventListener("click", closeModal);
      const stickyFoot = el("div", { className: "ed-sup-sticky-foot" }, [
        srConfirmWrap,
        srResultEl,
        el("div", { className: "ed-sup-foot-bar" }, [
          el("div", { className: "ed-agui-tools" }, [dlBtn, portalPipBtn, pipStatus]),
          el("div", { className: "ed-agui-tools" }, [
            cancelFooterBtn,
            createSrBtn,
          ]),
        ]),
      ]);

      const studioWrap = el("div", { className: "ed-sup-studio-shell" }, [
        stepNav,
        el("div", { className: "ed-sup-2col" }, [leftCol, rightCol]),
        stickyFoot,
      ]);
      bodyEl.replaceChildren(studioWrap);
    };

    requestDraft({ draftLang: isEn ? "en" : "ko", useLlm: true, severity: "minimal" }).then((res) => {
      if (!res.ok || !res.data || !res.data.draft) {
        statusLine.textContent = t("초안 생성 실패 — 잠시 후 다시 시도하세요.", "Failed to generate support draft.");
        return;
      }
      renderDraftForm(res.data);
    });
  }

  /* 5c. Session Insight & Inline Autonomous Tool Cards (Calm Slate, DOM API only, 0 accent rails). */
  function humanizeHeadlineTokens(raw, isEn) {
    const s = String(raw || "");
    if (!s) return "";
    return s
      .replace(/검증\s+v_claim_retried_passed/g, isEn ? "Verified after re-check" : "재확인 보완 통과")
      .replace(/검증\s+v_claim_passed/g, isEn ? "Evidence verified" : "근거 대조 통과")
      .replace(/검증\s+fail_closed_verified_evidence/g, isEn ? "Verified summary applied" : "확인된 자료 요약 적용")
      .replace(/검증\s+denied_read_only/g, isEn ? "Read-only blocked" : "조회 전용 차단")
      .replace(/검증\s+verified/g, isEn ? "Verified" : "근거 대조 통과")
      .replace(/\bv_claim_retried_passed\b/g, isEn ? "verified after re-check" : "재확인 보완 통과")
      .replace(/\bv_claim_passed\b/g, isEn ? "evidence verified" : "근거 대조 통과")
      .replace(/\bfail_closed_verified_evidence\b/g, isEn ? "verified summary" : "확인된 자료 요약");
  }

  function buildSessionInsightCard(insight) {
    if (!insight || typeof insight !== "object") return null;
    const isEn = uiLocale() === "en";
    const t = (ko, en) => (isEn ? en : ko);
    const headline = humanizeHeadlineTokens(publicText(insight.headline), isEn) || t("세션 실측 요약", "Session Insight");
    const findings = Array.isArray(insight.key_findings) ? insight.key_findings.map(publicText).filter(Boolean) : [];
    const tools = Array.isArray(insight.tools_executed) ? insight.tools_executed : [];
    const mem = insight.memory_status && typeof insight.memory_status === "object" ? insight.memory_status : null;
    const cov = publicText(insight.coverage_note);

    const bodyKids = [];
    if (findings.length) {
      bodyKids.push(
        el(
          "ul",
          { className: "ed-insight-list" },
          findings.map((f) => el("li", null, f))
        )
      );
    }
    if (tools.length) {
      const toolList = el("div", { className: "ed-insight-tool-list" });
      tools.forEach((tItem) => {
        if (!tItem || typeof tItem !== "object") return;
        const copyQBtn = el("button", { type: "button", className: "ed-btn ed-btn-sm" }, t("쿼리 복사", "Copy query"));
        copyQBtn.addEventListener("click", async (ev) => {
          ev.stopPropagation();
          try {
            if (navigator.clipboard && tItem.query) {
              await navigator.clipboard.writeText(String(tItem.query));
              copyQBtn.textContent = t("복사됨", "Copied");
              window.setTimeout(() => { copyQBtn.textContent = t("쿼리 복사", "Copy query"); }, 1200);
            }
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        });
        toolList.appendChild(
          el("details", { className: "ed-insight-tool" }, [
            el("summary", { className: "ed-insight-tool-head" }, [
              el("span", { className: "ed-insight-tool-title" }, publicText(tItem.title) || publicText(tItem.tool)),
              el("span", { className: "ed-insight-tool-meta" }, `${formatDurationMs(tItem.duration_ms)} · ${publicText(tItem.summary)}`),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el("div", { className: "ed-insight-tool-body" }, [
              tItem.query ? el("pre", { className: "ed-insight-code" }, el("code", null, String(tItem.query))) : null,
              tItem.query ? el("div", { className: "ed-const-actions" }, [copyQBtn]) : null,
            ]),
          ])
        );
      });
      bodyKids.push(toolList);
    }
    if (mem) {
      const memLine = mem.merged
        ? t(`안전 버전 메모리 v${mem.version} 병합 완료 (기존 항목 보존)`, `Safe versioned memory v${mem.version} merged (prior entries preserved)`)
        : t(`안전 버전 메모리 v${mem.version} 참조`, `Safe versioned memory v${mem.version} referenced`);
      bodyKids.push(el("p", { className: "ed-insight-note" }, memLine));
    }
    if (cov) {
      bodyKids.push(el("p", { className: "ed-insight-note" }, cov));
    }
    return el("details", { className: "ed-session-insight", "data-session-insight": "1" }, [
      el("summary", { className: "ed-session-insight-head" }, [
        createStateGlyph("done"),
        el("span", { className: "ed-eyebrow" }, t("세션 요약", "Session Insight")),
        el("span", { className: "ed-session-insight-title" }, headline),
        el("span", { className: "ed-chev", "aria-hidden": "true" }),
      ]),
      el("div", { className: "ed-session-insight-body" }, bodyKids),
    ]);
  }

  function buildConstitutionalCard(constData) {
    if (!constData || typeof constData !== "object") return null;
    if (constData.constitutional_scope_skipped) return null;
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);

    const ledger = constData.epistemic_ledger && typeof constData.epistemic_ledger === "object" ? constData.epistemic_ledger : null;
    const hotMon = constData.hot_monitor && typeof constData.hot_monitor === "object" ? constData.hot_monitor : null;
    const hotBind = hotMon && hotMon.binding && typeof hotMon.binding === "object" ? hotMon.binding : null;
    const hotDelib = hotMon && hotMon.deliberation && typeof hotMon.deliberation === "object" ? hotMon.deliberation : null;
    const accounting = constData.accounting && typeof constData.accounting === "object" ? constData.accounting : null;
    const causal = constData.causal_twin && typeof constData.causal_twin === "object" ? constData.causal_twin : null;
    const delib = constData.pantheon_deliberation && typeof constData.pantheon_deliberation === "object" ? constData.pantheon_deliberation : null;
    const proposal = constData.action_proposal && typeof constData.action_proposal === "object" ? constData.action_proposal : null;
    const norns = constData.norns_distill_candidate && typeof constData.norns_distill_candidate === "object" ? constData.norns_distill_candidate : null;
    const multihop = constData.multihop_graph && typeof constData.multihop_graph === "object" ? constData.multihop_graph : null;
    const bitemp = constData.bitemporal_diff && typeof constData.bitemporal_diff === "object" ? constData.bitemporal_diff : null;

    const summaryPieces = [];
    if (constData.t0_fast_path_used) summaryPieces.push(t("T0 결정론 0ms", "T0 Deterministic 0ms"));
    if (ledger && typeof ledger.folded_confidence === "number") {
      summaryPieces.push(`${t("하향보정 신뢰도", "Folded Confidence")} ${Math.round(ledger.folded_confidence * 100)}%`);
    }
    if (delib && Array.isArray(delib.agents)) {
      summaryPieces.push(`${t("판테온 심의", "Pantheon")} ${delib.agents.length}`);
    }
    if (proposal && proposal.risk_class) {
      summaryPieces.push(`${t("안전장치 7/7", "7/7 Safeguards")} · ${proposal.risk_class}`);
    }
    const headline = summaryPieces.join(" · ") || t("FDAI 헌법 제어평면 검증", "FDAI Constitutional Control Plane");

    const sections = [];

    // 1. Epistemic 7-Category + Subtractive Rubric + Exhaustive Accounting + Graph/Bitemporal
    if (ledger || accounting || multihop || bitemp) {
      const chipNodes = [];
      if (ledger && Array.isArray(ledger.claims)) {
        ledger.claims.forEach((c) => {
          const lbl = isEn ? (c.label_en || c.category_slug) : (c.label_ko || c.category_slug);
          chipNodes.push(
            el("span", { className: "cs-badge tone-neutral ed-const-chip" }, `R${c.authority_rank || 1} · ${lbl}`)
          );
        });
      }
      if (accounting) {
        const covTxt = accounting.exhaustive
          ? t(`전수 회계 ${accounting.processed_count}/${accounting.total_count} (누락 0)`, `Exhaustive ${accounting.processed_count}/${accounting.total_count}`)
          : t(`회계 ${accounting.processed_count}/${accounting.total_count} (잔여 ${accounting.omitted_count})`, `Accounted ${accounting.processed_count}/${accounting.total_count} (${accounting.omitted_count} remaining)`);
        chipNodes.push(el("span", { className: "cs-badge tone-neutral ed-const-chip" }, covTxt));
      }
      if (multihop && multihop.available) {
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, t(`3-hop 그래프 노드 ${multihop.node_count || 0} · 에지 ${multihop.edge_count || 0}`, `3-hop Graph ${multihop.node_count || 0} nodes · ${multihop.edge_count || 0} edges`))
        );
      }
      if (bitemp && bitemp.available) {
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, t(`이중시간 24h 변경 ${bitemp.changed_resource_count || 0}건`, `Bitemporal 24h Diff: ${bitemp.changed_resource_count || 0}`))
        );
      }
      const safeHotPct = (raw) => {
        const n = Number(raw);
        return Number.isFinite(n) ? Math.round(Math.max(0, Math.min(1, n)) * 100) : 0;
      };
      const safeHotFixed2 = (raw) => {
        const n = Number(raw);
        return Number.isFinite(n) ? n.toFixed(2) : "0.00";
      };
      if (hotBind) {
        const hotStateTxt = hotBind.misrepresentation_blocked
          ? t("HOT 오표상 차단", "HOT Misrep Blocked")
          : hotBind.tot_active
            ? t(`HOT ToT 스윕 ${Number.isFinite(Number(hotBind.recommended_sweeps)) ? Number(hotBind.recommended_sweeps) : 2}x`, `HOT ToT ${Number.isFinite(Number(hotBind.recommended_sweeps)) ? Number(hotBind.recommended_sweeps) : 2}x`)
            : t(`HOT S1-H2 드리프트 ${safeHotFixed2(hotBind.live_state_drift_linf)}`, `HOT S1-H2 Drift ${safeHotFixed2(hotBind.live_state_drift_linf)}`);
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, hotStateTxt)
        );
      }
      if (hotDelib && (hotDelib.hot_zombie_habit_veto || hotDelib.paradigm_shift_required)) {
        const delibBadgeTxt = hotDelib.hot_zombie_habit_veto
          ? t("HOT 숙의 좀비루프 차단", "HOT Zombie-Habit Veto")
          : t("HOT 대안 가설 전환 권고", "HOT Paradigm Shift");
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, delibBadgeTxt)
        );
      }
      const rubricLine = ledger
        ? t(
            `독립 판정기(${ledger.judge_publisher || "judge"}) Subtractive Rubric: 판정 ${ledger.rubric_decision || "allow"} · 원시 ${safeHotPct(ledger.aggregate_confidence)}% → 보정 ${safeHotPct(ledger.folded_confidence)}% (중복제거 ${ledger.suppressed_echo_duplicates || 0}건)`,
            `Independent Judge (${ledger.judge_publisher || "judge"}) Subtractive Rubric: ${ledger.rubric_decision || "allow"} · raw ${safeHotPct(ledger.aggregate_confidence)}% -> folded ${safeHotPct(ledger.folded_confidence)}%`
          )
        : "";
      const hotLine = hotBind
        ? t(
            `고차표상(HOT) 모니터: FoK ${safeHotPct(hotBind.fok_score)}% · 수렴도 ${safeHotPct(hotBind.recurrent_convergence)}% · 보정 신뢰도 ${safeHotPct(hotBind.calibrated_confidence)}% · 상태 ${hotBind.misrepresentation_blocked ? "차단(기권)" : hotBind.awareness_ignited ? "점화 완료" : "미점화"}`,
            `HOT Monitor: FoK ${safeHotPct(hotBind.fok_score)}% · Convergence ${safeHotPct(hotBind.recurrent_convergence)}% · Calibrated ${safeHotPct(hotBind.calibrated_confidence)}% · ${hotBind.misrepresentation_blocked ? "Blocked" : hotBind.awareness_ignited ? "Ignited" : "Unignited"}`
          )
        : "";
      const rawDetailLines = [rubricLine, hotLine].filter(Boolean);
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("1. 근거 등급 · 신뢰도 검증 · 관측 회계", "1. Evidence Grades · Confidence · Accounting")),
          el("div", { className: "ed-const-chips" }, chipNodes),
          rawDetailLines.length
            ? el("details", { className: "ed-verify-tech" }, [
                el("summary", { className: "ed-eyebrow" }, t("세부 검증 지표", "Detailed verification metrics")),
                ...rawDetailLines.map((ln) => el("p", { className: "ed-insight-note" }, ln)),
              ])
            : null,
        ])
      );
    }

    // 2. Pearl Rung 2/3 Causal SCM + Copy-on-Write Digital Twin
    if (causal) {
      const twin = causal.twin_simulation && typeof causal.twin_simulation === "object" ? causal.twin_simulation : null;
      const twinRows = [];
      if (twin && Array.isArray(twin.branches)) {
        twin.branches.forEach((b) => {
          const rec = twin.recommended_branch_id && b.branch_id === twin.recommended_branch_id;
          twinRows.push(
            el("div", { className: "ed-const-row" }, [
              el("span", { className: "ed-const-row-key" }, `${b.branch_id}${rec ? t(" (권장)", " (Recommended)") : ""}`),
              el("span", { className: "ed-const-row-val" }, `${t("예측 위험", "Risk")} ${b.predicted_outcome} [90%: ${b.conformal_lower}..${b.conformal_upper}]`),
            ])
          );
        });
      }
      const twinUncertain =
        twin &&
        Array.isArray(twin.branches) &&
        twin.branches.some((b) => Number(b.uncertain_edges || 0) > 0) &&
        !twin.recommended_branch_id;
      const causalTechSummary = t(
        `개입 대상 ${causal.treatment_node} → 결과 ${causal.outcome_node} · 절제 에지 ${causal.rung2_severed_edges}건 · 반사실 ${causal.rung3_factual_outcome} → ${causal.rung3_counterfactual_outcome} (ITE ${causal.rung3_individual_treatment_effect}, PN ${causal.probability_of_necessity_est}, PS ${causal.probability_of_sufficiency_est}) · 조회 전용`,
        `Treatment ${causal.treatment_node} -> ${causal.outcome_node} · Severed ${causal.rung2_severed_edges} · Counterfactual ${causal.rung3_factual_outcome} -> ${causal.rung3_counterfactual_outcome} (ITE ${causal.rung3_individual_treatment_effect}, PN ${causal.probability_of_necessity_est}, PS ${causal.probability_of_sufficiency_est}) · Read-only`
      );
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("2. 영향 시뮬레이션 · 시나리오 비교", "2. Causal & Scenario Simulation")),
          twinUncertain
            ? el(
                "p",
                { className: "ed-insight-note" },
                t(
                  "불확실한 보호 경계가 감지되어 자동 시나리오 추천을 보류했습니다.",
                  "Uncertain safeguard detected: automatic scenario recommendation abstained."
                )
              )
            : null,
          twinRows.length ? el("div", { className: "ed-const-list" }, twinRows) : null,
          el("details", { className: "ed-verify-tech" }, [
            el("summary", { className: "ed-eyebrow" }, t("인과 모델 세부 수치", "Causal model details")),
            el("p", { className: "ed-insight-note" }, causalTechSummary),
          ]),
        ])
      );
    }

    // 3. Real 6-Agent Pantheon Deliberation Matrix
    if (delib && Array.isArray(delib.agents) && delib.agents.length) {
      const voteCards = delib.agents.map((a) =>
        el("div", { className: "ed-const-vote" }, [
          el("div", { className: "ed-const-vote-head" }, [
            el("strong", {}, a.agent || "Agent"),
            el("span", { className: "cs-badge tone-neutral" }, `${a.stance || "review"} · ${a.confidence_pct || 0}%`),
          ]),
          el("p", { className: "ed-const-vote-desc" }, isEn ? (a.rationale_en || "") : (a.rationale_ko || "")),
        ])
      );
      const conflictTxt = isEn ? delib.conflict_summary_en : delib.conflict_summary_ko;
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("3. 15-판테온 6대 도메인 실엔진 병렬 심의", "3. Pantheon 6-Domain Engine Deliberation")),
          conflictTxt ? el("p", { className: "ed-insight-note" }, conflictTxt) : null,
          el("div", { className: "ed-const-vote-grid" }, voteCards),
        ])
      );
    }

    // 4. 7-Safeguard ActionProposal (execution_authority = false)
    if (proposal && proposal.safeguards) {
      const sg = proposal.safeguards;
      const sgItems = [
        [t("중단 조건", "Stop Condition"), sg.stop_condition],
        [t("검증 롤백", "Tested Rollback"), sg.tested_rollback],
        [t("영향 반경 제한", "Blast Radius Limit"), sg.blast_radius_limit],
        [t("드라이런 영수증", "Dry-Run Receipt"), sg.dry_run_receipt],
        [t("논리 타깃 잠금", "Logical Target Lock"), sg.logical_target_lock],
        [t("멱등성 키", "Idempotency Key"), sg.idempotency_key],
        [t("2단계 감사", "Two-Phase Audit"), sg.two_phase_audit],
      ];
      const sgRows = sgItems.map(([k, v]) => {
        const valEl = el("span", { className: "ed-const-row-val" });
        const rawVal = String(v || "");
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(valEl, rawVal);
        } else {
          valEl.textContent = rawVal.replace(/`([^`\n]+)`/g, "$1");
        }
        return el("div", { className: "ed-const-row" }, [
          el("span", { className: "ed-const-row-key" }, k),
          valEl,
        ]);
      });
      const pipe = Array.isArray(proposal.closed_loop_pipeline) ? proposal.closed_loop_pipeline.join(" → ") : "";
      const deniedTag = proposal.constitutional_denied
        ? t("A4 헌법적 거부(자동 차단)", "A4 Constitutional Deny")
        : t(`${proposal.risk_class || "A2"} · 담당자 승인`, `${proposal.risk_class || "A2"} · Approval Required`);
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, `${t("4. 7대 안전장치 조치 제안", "4. 7-Safeguard Action Proposal")} (${deniedTag} · ${t("조회 전용", "Read-only")})`),
          el("p", { className: "ed-insight-note" }, `${proposal.action_summary || ""}${pipe ? ` — ${pipe}` : ""}`),
          el("div", { className: "ed-const-list" }, sgRows),
        ])
      );
    }

    // 5. Norns T2->T0 OPA Rego Shadow Distillation (one-click persist with race & timeout guard)
    if (norns && norns.rego_source) {
      const saveBtn = el(
        "button",
        { type: "button", className: "ed-btn ed-const-distill-btn" },
        t("Norns T0 Shadow Rego 규칙으로 저장", "Save as Norns T0 Shadow Rego Rule")
      );
      const statusMsg = el("span", { className: "ed-insight-note" }, "");
      let nornsSaving = false;
      saveBtn.addEventListener("click", async () => {
        if (nornsSaving || saveBtn.dataset.saved === "1") return;
        nornsSaving = true;
        saveBtn.disabled = true;
        const liveEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
        const lt = (ko, en) => (liveEn ? en : ko);
        statusMsg.textContent = lt("Shadow Rego 저장 중…", "Saving Shadow Rego…");
        const ctrl = typeof AbortController === "function" ? new AbortController() : null;
        const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 10000) : null;
        try {
          const resp = await fetch("/api/v4/chat/distill-rule", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            signal: ctrl ? ctrl.signal : undefined,
            body: JSON.stringify({
              rule_slug: norns.rule_id || "ops_guard",
              finding_title: norns.finding_title || "Verified Finding",
              resource_kind: norns.resource_kind || "network-resource",
              condition_summary: norns.finding_title || "verified finding > 0",
              promotion_mode: "shadow",
              persist: true,
            }),
          });
          const data = await resp.json().catch(() => ({}));
          if (resp.ok && data.distilled) {
            saveBtn.dataset.saved = "1";
            statusMsg.textContent = data.saved
              ? lt(`Shadow 저장 완료 (${data.rule?.rule_id || norns.rule_id} · promotion_mode=shadow)`, `Saved in shadow mode (${data.rule?.rule_id || norns.rule_id})`)
              : lt(`Shadow Rego 합성 완료 (${data.rule?.rule_id || norns.rule_id})`, `Distilled (${data.rule?.rule_id || norns.rule_id})`);
            saveBtn.textContent = lt("Shadow 규칙 저장됨", "Saved in Shadow");
          } else {
            const errReason = data.error || data.reason || `HTTP ${resp.status}`;
            statusMsg.textContent = lt(`저장 거부 (${errReason})`, `Save rejected (${errReason})`);
            saveBtn.disabled = false;
          }
        } catch {
          statusMsg.textContent = lt("요청 시간 초과 또는 네트워크 오류", "Request timed out or network error");
          saveBtn.disabled = false;
        } finally {
          if (timer) window.clearTimeout(timer);
          nornsSaving = false;
        }
      });

      const codePre = el("pre", { className: "ed-insight-code cs-code-block" }, norns.rego_source);
      if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.highlightElement === "function") {
        try {
          window.fdaiCodeHighlight.highlightElement(codePre, "rego");
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
      }
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, `${t("5. Norns T2→T0 OPA Rego Shadow 자동 증류", "5. Norns T2->T0 OPA Rego Shadow Distillation")} (${norns.rule_id || "norns-t0"} · shadow)`),
          codePre,
          el("div", { className: "ed-const-actions" }, [saveBtn, statusMsg]),
        ])
      );
    }

    if (!sections.length) return null;
    return el("details", { className: "ed-constitutional-card", "data-constitutional-card": "1" }, [
      el("summary", { className: "ed-session-insight-head" }, [
        createStateGlyph("done"),
        el("span", { className: "ed-eyebrow" }, t("거버넌스 검증", "Governance Verification")),
        el("span", { className: "ed-session-insight-title" }, headline),
        el("span", { className: "ed-chev", "aria-hidden": "true" }),
      ]),
      el("div", { className: "ed-session-insight-body" }, sections),
    ]);
  }

  /* 6b. Zero-Dependency Declarative AG-UI Visuals Preference (Sidebar default OFF, Fullscreen default ON) + Pure-SVG/DOM Surface Renderer */
  const VISUALS_KEY_FULL = "fdai-chat-visuals-fullscreen";
  const VISUALS_KEY_SIDEBAR = "fdai-chat-visuals-sidebar";
  function detectVisualSurfaceMode() {
    try {
      const sidebar = document.getElementById("fdaiChatSidebar");
      if (sidebar && !sidebar.classList.contains("is-fullscreen")) {
        return "sidebar";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return "fullscreen";
  }
  function readVisualsEnabled(explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    const defaultVal = mode !== "sidebar";
    try {
      const v = window.localStorage.getItem(key);
      if (v === "0" || v === "false") return false;
      if (v === "1" || v === "true") return true;
      return defaultVal;
    } catch {
      return defaultVal;
    }
  }
  function syncVisualToggleButtons(enabled) {
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    document.querySelectorAll("[data-chat-visuals-toggle]").forEach((btn) => {
      btn.setAttribute("aria-checked", enabled ? "true" : "false");
      btn.classList.toggle("is-on", enabled);
      const lbl = btn.querySelector(".ed-visuals-toggle-lbl");
      if (lbl) lbl.textContent = enabled ? (isEn ? "On" : "켜짐") : (isEn ? "Off" : "꺼짐");
    });
  }
  function syncVisualsDomState(enabled) {
    try {
      document.documentElement.setAttribute("data-chat-visuals", enabled ? "on" : "off");
      syncVisualToggleButtons(enabled);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function setVisualsEnabled(enabled, explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    const flag = !!enabled;
    try {
      window.localStorage.setItem(key, flag ? "1" : "0");
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    syncVisualsDomState(flag);
    try {
      window.dispatchEvent(new CustomEvent("fdai:chat-visuals-change", { detail: { enabled: flag, mode } }));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return flag;
  }
  syncVisualsDomState(readVisualsEnabled());
  document.addEventListener("click", (ev) => {
    const btn = ev.target && typeof ev.target.closest === "function"
      ? ev.target.closest("[data-chat-visuals-toggle]")
      : null;
    if (!btn) return;
    ev.preventDefault();
    const mode = detectVisualSurfaceMode();
    setVisualsEnabled(!readVisualsEnabled(mode), mode);
  });
  window.addEventListener("fdai:locale-change", () => syncVisualToggleButtons(readVisualsEnabled()));
  window.fdaiChatVisuals = {
    detectMode: detectVisualSurfaceMode,
    isEnabled: readVisualsEnabled,
    setEnabled: setVisualsEnabled,
    sync: (explicitMode) => syncVisualsDomState(readVisualsEnabled(explicitMode)),
  };

  function safeAzureIconPath(rawIcon, kind) {
    const s = String(rawIcon || "").trim();
    if (s.startsWith("/azure-icons/") && s.endsWith(".svg") && !s.includes("..")) {
      return s;
    }
    const map = {
      vnet: "/azure-icons/virtual-network.svg",
      subnet: "/azure-icons/subnet.svg",
      nsg: "/azure-icons/network-security-group.svg",
      pe: "/azure-icons/private-endpoint.svg",
      firewall: "/azure-icons/firewall.svg",
      aks: "/azure-icons/kubernetes-services.svg",
      pod: "/azure-icons/kubernetes-services.svg",
      vm: "/azure-icons/virtual-machine.svg",
      vmss: "/azure-icons/vm-scale-sets.svg",
      nic: "/azure-icons/network-interface.svg",
      lb: "/azure-icons/load-balancer.svg",
      pip: "/azure-icons/public-ip.svg",
      rg: "/azure-icons/resource-groups.svg",
      keyvault: "/azure-icons/key-vault.svg",
      postgres: "/azure-icons/postgresql.svg",
      database: "/azure-icons/postgresql.svg",
      disk: "/azure-icons/storage-account.svg",
      run_command: "/azure-icons/resource-graph.svg",
      container_app: "/azure-icons/container-apps.svg",
      acr: "/azure-icons/container-registry.svg",
      identity: "/azure-icons/managed-identity.svg",
      dns: "/azure-icons/dns-zones.svg",
      apim: "/azure-icons/api-management-services.svg",
      openai: "/azure-icons/azure-openai.svg",
      storage: "/azure-icons/storage-account.svg",
      monitor: "/azure-icons/monitor.svg",
      policy: "/azure-icons/alerts.svg",
    };
    return map[String(kind || "").toLowerCase()] || "/azure-icons/resource-graph.svg";
  }

  function createAgUiSurfaceCard(surface, opts) {
    if (!surface || typeof surface !== "object" || !surface.kind) return null;
    const o = opts || {};
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);
    const title = isEn ? (surface.title_en || surface.title_ko || surface.kind) : (surface.title_ko || surface.title_en || surface.kind);
    const subtitle = isEn ? (surface.subtitle_en || surface.subtitle_ko || "") : (surface.subtitle_ko || surface.subtitle_en || "");
    const payload = surface.payload && typeof surface.payload === "object" ? surface.payload : {};

    const toolsWrap = el("div", { className: "ed-agui-tools" });
    if (surface.epistemic_rank) {
      toolsWrap.appendChild(el("span", { className: "cs-badge tone-neutral" }, `R${surface.epistemic_rank}`));
    }
    const bodyWrap = el("div", { className: "ed-agui-body" });
    const card = el(
      "section",
      {
        className: "ed-agui-card",
        "data-agui-surface": String(surface.surface_id || ""),
        "data-agui-kind": String(surface.kind || ""),
        "aria-label": title,
      },
      [
        el("div", { className: "ed-agui-head" }, [
          el("div", { className: "ed-agui-head-text" }, [
            el("span", { className: "ed-agui-title" }, title),
            subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
          ]),
          toolsWrap,
        ]),
        bodyWrap,
      ]
    );

    const dispatchUiAction = async (actionId, params) => {
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 10000) : null;
      try {
        const resp = await fetch("/api/v4/chat/ui-action", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({ action_id: actionId, params: params || {} }),
        });
        const data = await resp.json().catch(() => ({}));
        return { ok: resp.ok, status: resp.status, data };
      } catch {
        return { ok: false, status: 0, data: { error: "network_or_timeout" } };
      } finally {
        if (timer) window.clearTimeout(timer);
      }
    };

    if (surface.kind === "topology_graph") {
      let graphCleanupCtrl = null;
      let activeGraphRo = null;
      const renderGraphContent = (graphPayload) => {
        if (graphCleanupCtrl) {
          try { graphCleanupCtrl.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        }
        if (activeGraphRo) {
          try { activeGraphRo.disconnect(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
          activeGraphRo = null;
        }
        graphCleanupCtrl = typeof AbortController === "function" ? new AbortController() : null;
        const graphSig = graphCleanupCtrl ? graphCleanupCtrl.signal : undefined;
        bodyWrap.replaceChildren();
        const nodes = Array.isArray(graphPayload.nodes) ? graphPayload.nodes : [];
        const edges = Array.isArray(graphPayload.edges) ? graphPayload.edges : [];
        const columns = Array.isArray(graphPayload.columns) ? graphPayload.columns : [];
        const vb = graphPayload.view_box || { width: 760, height: 280 };
        const vbW = Math.max(360, Number(vb.width) || 760);
        const vbH = Math.max(200, Number(vb.height) || 280);
        let zoom = 1.0;

        const svg = svgNode("svg", "ed-agui-svg", {
          viewBox: `0 0 ${vbW} ${vbH}`,
          role: "img",
          "aria-label": title,
        });
        const defs = svgNode("defs", "");
        const markerId = `agui-arrow-${String(surface.surface_id || "g").replace(/[^a-zA-Z0-9_-]/g, "")}-${Math.floor(Math.random() * 10000)}`;
        const marker = svgNode("marker", "", {
          id: markerId,
          viewBox: "0 0 10 10",
          refX: "8",
          refY: "5",
          markerWidth: "6",
          markerHeight: "6",
          orient: "auto-start-reverse",
        });
        marker.appendChild(svgNode("path", "", { d: "M 0 1 L 10 5 L 0 9 z", fill: "currentColor" }));
        defs.appendChild(marker);
        svg.appendChild(defs);

        const laneLayer = svgNode("g", "ed-agui-lane-layer");
        const edgeLayer = svgNode("g", "ed-agui-edge-layer");
        const nodeLayer = svgNode("g", "ed-agui-node-layer");
        svg.append(laneLayer, edgeLayer, nodeLayer);

        // Structured hop column lane guides & headers
        columns.forEach((col) => {
          const cx = Number(col.x) || 0;
          const cw = Number(col.w) || 216;
          laneLayer.appendChild(
            svgNode("rect", "ed-agui-lane-bg", {
              x: String(cx - 8),
              y: "8",
              width: String(cw + 16),
              height: String(Math.max(120, vbH - 16)),
              rx: "6",
            })
          );
          const hdrTxt = svgNode("text", "ed-agui-lane-hdr", {
            x: String(cx + 4),
            y: "28",
          });
          const lbl = isEn ? (col.label_en || `Hop ${col.hop}`) : (col.label_ko || `Hop ${col.hop}`);
          hdrTxt.textContent = `${lbl} · ${col.count || 0}`;
          laneLayer.appendChild(hdrTxt);
        });

        const edgeDomRefs = [];
        edges.forEach((e) => {
          const safeD = safeSvgPathD(e.path_d);
          if (!safeD) return;
          const path = svgNode("path", "ed-agui-edge", {
            d: safeD,
            "marker-end": `url(#${markerId})`,
          });
          edgeLayer.appendChild(path);
          if ((e.label_ko || e.label_en || e.link_type) && Number.isFinite(e.mid_x) && Number.isFinite(e.mid_y)) {
            const rawLbl = String(isEn ? (e.label_en || e.link_type || "") : (e.label_ko || e.link_type || "")).slice(0, 18);
            const hasCjk = /[\u3130-\uD7AF]/.test(rawLbl);
            const pillW = Math.max(46, Math.round(rawLbl.length * (hasCjk ? 11.2 : 6.8) + 16));
            const pill = svgNode("rect", "ed-agui-edge-pill", {
              x: String(Number(e.mid_x) - pillW / 2),
              y: String(Number(e.mid_y) - 11),
              width: String(pillW),
              height: "18",
              rx: "9",
            });
            const lbl = svgNode("text", "ed-agui-edge-lbl", {
              x: String(e.mid_x),
              y: String(Number(e.mid_y) + 2),
              "text-anchor": "middle",
            });
            lbl.textContent = rawLbl;
            edgeLayer.append(pill, lbl);
          }
          edgeDomRefs.push({ edge: e, el: path });
        });

        const selLabel = el("span", {}, t("노드를 클릭해 3-hop 확장 또는 심층 질문을 실행하세요.", "Click any node to re-center 3-hop graph or ask a follow-up."));
        const expandBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("3-hop 재탐색", "Re-center 3-hop"));
        const askBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("이 리소스 질문", "Ask about node"));
        const selBar = el("div", { className: "ed-agui-selbar" }, [selLabel, el("div", { className: "ed-agui-tools" }, [expandBtn, askBtn])]);
        let selectedNode = null;
        const nodeDomMap = new Map();

        const selectNode = (n) => {
          selectedNode = n;
          nodeDomMap.forEach((g, id) => g.classList.toggle("is-selected", id === n.id));
          edgeDomRefs.forEach((ref) => {
            const linked = ref.edge.from === n.id || ref.edge.to === n.id;
            ref.el.classList.toggle("is-highlight", linked);
          });
          const kLbl = isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind);
          const zLbl = isEn ? (n.zone_label_en || `Hop ${n.hop}`) : (n.zone_label_ko || `Hop ${n.hop}`);
          selLabel.textContent = `${n.label} (${kLbl} · ${zLbl})`;
          expandBtn.hidden = false;
          askBtn.hidden = typeof o.onQuickAsk !== "function";
        };

        nodes.forEach((n) => {
          const g = svgNode("g", `ed-agui-node${n.is_seed ? " is-seed" : ""}`, {
            transform: `translate(${Number(n.x) || 0}, ${Number(n.y) || 0})`,
            tabindex: "0",
            role: "button",
            "aria-label": `${n.label} (${n.kind}, Hop ${n.hop})`,
          });
          const w = Number(n.w) || 216;
          const h = Number(n.h) || 52;
          const titleTag = svgNode("title", "");
          titleTag.textContent = `${n.label}\n${n.id}`;
          g.appendChild(titleTag);
          g.appendChild(svgNode("rect", "", { width: String(w), height: String(h) }));
          // Official local Azure SVG icon
          const iconHref = safeAzureIconPath(n.icon, n.kind);
          const iconImg = svgNode("image", "ed-agui-node-icon", {
            href: iconHref,
            x: "10",
            y: String(Math.round((h - 24) / 2)),
            width: "24",
            height: "24",
          });
          g.appendChild(iconImg);
          const tMain = svgNode("text", "ed-agui-node-title", { x: "42", y: "22" });
          const rawName = String(n.label || "");
          tMain.textContent = rawName.length > 24 ? `${rawName.slice(0, 23)}…` : rawName;
          const tSub = svgNode("text", "ed-agui-node-sub", { x: "42", y: "39" });
          const kLbl = isEn ? (n.kind_label_en || n.kind || "Resource") : (n.kind_label_ko || n.kind || "리소스");
          const zLbl = isEn ? (n.zone_label_en || `Hop ${Number(n.hop) || 0}`) : (n.zone_label_ko || `Hop ${Number(n.hop) || 0}`);
          tSub.textContent = `${kLbl} · ${zLbl}`;
          g.append(tMain, tSub);
          g.addEventListener("click", () => selectNode(n));
          g.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              selectNode(n);
            }
          });
          nodeLayer.appendChild(g);
          nodeDomMap.set(n.id, g);
        });

        expandBtn.addEventListener("click", async () => {
          if (!selectedNode) return;
          expandBtn.disabled = true;
          selLabel.textContent = t(`${selectedNode.label} 기준 3-hop 재탐색 중…`, `Re-centering 3-hop on ${selectedNode.label}…`);
          const res = await dispatchUiAction("expand_hop", { node_id: selectedNode.id, max_hops: 3 });
          expandBtn.disabled = false;
          if (res.ok && res.data && res.data.surface && res.data.surface.payload) {
            renderGraphContent(res.data.surface.payload);
          } else {
            selLabel.textContent = t("연결된 추가 3-hop 에지가 없거나 조회할 수 없습니다.", "No additional 3-hop edges found.");
          }
        });
        askBtn.addEventListener("click", () => {
          if (!selectedNode || typeof o.onQuickAsk !== "function") return;
          o.onQuickAsk(
            isEn
              ? `Analyze the dependencies, posture risks, and recent changes for ${selectedNode.label}`
              : `${selectedNode.label} 리소스의 연결 관계, 보안/운영 위험 및 최근 변경 이력을 심층 분석해줘`
          );
        });

        // Responsive narrow-viewport (<=480px) tree-list fallback with icons
        const treeFallback = el(
          "div",
          { className: "ed-agui-tree", hidden: true },
          nodes.map((n) => {
            const kLbl = isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind);
            const rowBtn = el("button", { type: "button", className: "ed-agui-tree-row" }, [
              el("span", { className: "ed-agui-tree-name" }, [
                el("img", { src: safeAzureIconPath(n.icon, n.kind), alt: "", width: "16", height: "16" }),
                el("strong", {}, String(n.label || "")),
              ]),
              el("span", { className: "cs-badge tone-neutral" }, `${kLbl} · Hop ${n.hop || 0}`),
            ]);
            rowBtn.addEventListener("click", () => selectNode(n));
            return rowBtn;
          })
        );

        // Canvas stage with Ctrl+Scroll zoom, drag pan, and translucent canvas-covering guidance overlay
        const svgWrap = el("div", { className: "ed-agui-svg-wrap ed-agui-canvas-scroll" }, svg);
        const zoomOverlay = el(
          "div",
          { className: "ed-agui-zoom-overlay", "aria-hidden": "true" },
          el("span", { className: "ed-agui-zoom-overlay-pill" }, t("Ctrl + 스크롤로 확대/축소 · 드래그로 이동", "Hold Ctrl + Scroll to zoom · Drag to pan"))
        );
        const cornerHint = el(
          "div",
          { className: "ed-agui-canvas-hint", "aria-hidden": "true" },
          t("Ctrl + 스크롤 확대/축소 · 드래그 이동", "Ctrl + Scroll zoom · Drag pan")
        );
        const canvasStage = el("div", { className: "ed-agui-canvas-stage" }, [svgWrap, zoomOverlay, cornerHint]);

        const zoomInBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("확대", "Zoom in") }, "+");
        const zoomOutBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("축소", "Zoom out") }, "−");
        const resetBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "100%");
        const fsBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("전체화면", "Fullscreen"));
        const exportBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "SVG");

        // True-pixel zoom: NEVER stretch viewBox > 1:1 on initial fit (keeps SVG fonts crisp 12px),
        // and apply explicit px width/height so global `svg { max-width: 100% }` can NEVER block zoom!
        const computeFitZoom = (containerEl) => {
          const cw = (containerEl && containerEl.clientWidth) ? containerEl.clientWidth - 20 : 720;
          if (cw <= 0) return 0.9;
          return Math.max(0.55, Math.min(1.0, cw / vbW));
        };
        const applyZoom = (anchorEvent) => {
          const prevW = parseFloat(svg.style.width) || (vbW * zoom);
          const prevH = parseFloat(svg.style.height) || (vbH * zoom);
          zoom = Math.max(0.45, Math.min(2.8, Math.round(zoom * 100) / 100));
          const nextW = Math.round(vbW * zoom);
          const nextH = Math.round(vbH * zoom);
          svg.setAttribute("width", String(nextW));
          svg.setAttribute("height", String(nextH));
          svg.style.width = `${nextW}px`;
          svg.style.height = `${nextH}px`;
          resetBtn.textContent = `${Math.round(zoom * 100)}%`;
          if (anchorEvent && prevW > 0 && prevH > 0) {
            const rect = svgWrap.getBoundingClientRect();
            const relX = (svgWrap.scrollLeft + (anchorEvent.clientX - rect.left)) / prevW;
            const relY = (svgWrap.scrollTop + (anchorEvent.clientY - rect.top)) / prevH;
            svgWrap.scrollLeft = Math.max(0, relX * nextW - (anchorEvent.clientX - rect.left));
            svgWrap.scrollTop = Math.max(0, relY * nextH - (anchorEvent.clientY - rect.top));
          }
        };

        let overlayTimer = null;
        const flashZoomOverlay = () => {
          zoomOverlay.classList.add("is-visible");
          if (overlayTimer) window.clearTimeout(overlayTimer);
          overlayTimer = window.setTimeout(() => zoomOverlay.classList.remove("is-visible"), 1800);
        };
        svgWrap.addEventListener(
          "wheel",
          (ev) => {
            if (ev.ctrlKey || ev.metaKey) {
              ev.preventDefault();
              ev.stopPropagation();
              zoom += ev.deltaY < 0 ? 0.18 : -0.18;
              applyZoom(ev);
            } else {
              flashZoomOverlay();
            }
          },
          { passive: false }
        );

        let dragState = null;
        svgWrap.addEventListener("mousedown", (ev) => {
          if (ev.button !== 0 || ev.target.closest(".ed-agui-node")) return;
          dragState = { x: ev.clientX, y: ev.clientY, sl: svgWrap.scrollLeft, st: svgWrap.scrollTop };
          svgWrap.classList.add("is-dragging");
        });
        window.addEventListener("mousemove", (ev) => {
          if (!dragState) return;
          svgWrap.scrollLeft = dragState.sl - (ev.clientX - dragState.x);
          svgWrap.scrollTop = dragState.st - (ev.clientY - dragState.y);
        }, graphSig ? { signal: graphSig } : undefined);
        window.addEventListener("mouseup", () => {
          if (!dragState) return;
          dragState = null;
          svgWrap.classList.remove("is-dragging");
        }, graphSig ? { signal: graphSig } : undefined);

        zoomInBtn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
        zoomOutBtn.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
        resetBtn.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
        exportBtn.addEventListener("click", () => {
          try {
            const xml = new XMLSerializer().serializeToString(svg);
            const blob = new Blob([xml], { type: "image/svg+xml;charset=utf-8" });
            const url = URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = url;
            a.download = `${String(surface.surface_id || "fdai-topology").replace(/[^a-zA-Z0-9_-]/g, "_")}.svg`;
            a.click();
            window.setTimeout(() => URL.revokeObjectURL(url), 1500);
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        });

        // Fullscreen Lightbox Modal for comfortable full-viewport graph exploration
        fsBtn.addEventListener("click", () => {
          const prevZoom = zoom;
          const fsZoomOut = el("button", { type: "button", className: "ed-agui-tool-btn" }, "−");
          const fsZoomFit = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("화면 맞춤", "Fit"));
          const fsZoomIn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "+");
          const fsCloseBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("닫기 (Esc)", "Close (Esc)"));
          const fsBody = el("div", { className: "ed-agui-fs-body" });
          const modal = el("div", { className: "ed-agui-fs-modal", role: "dialog", "aria-modal": "true", "aria-label": title }, [
            el("div", { className: "ed-agui-fs-head" }, [
              el("div", { className: "ed-agui-head-text" }, [
                el("span", { className: "ed-agui-title" }, title),
                subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
              ]),
              el("div", { className: "ed-agui-tools" }, [fsZoomOut, fsZoomFit, fsZoomIn, fsCloseBtn]),
            ]),
            fsBody,
          ]);
          const backdrop = el("div", { className: "ed-agui-fs-backdrop" }, modal);
          const closeFs = () => {
            document.removeEventListener("keydown", onEsc);
            canvasStage.classList.remove("is-fullscreen-stage");
            canvasStage.hidden = false;
            bodyWrap.prepend(canvasStage);
            bodyWrap.appendChild(selBar);
            zoom = prevZoom;
            applyZoom();
            backdrop.remove();
          };
          const onEsc = (ev) => {
            if (ev.key === "Escape") {
              ev.preventDefault();
              closeFs();
            }
          };
          fsCloseBtn.addEventListener("click", closeFs);
          backdrop.addEventListener("click", (ev) => {
            if (ev.target === backdrop) closeFs();
          });
          fsZoomIn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
          fsZoomOut.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
          fsZoomFit.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
          document.addEventListener("keydown", onEsc);
          canvasStage.hidden = false;
          canvasStage.classList.add("is-fullscreen-stage");
          fsBody.append(canvasStage, selBar);
          document.body.appendChild(backdrop);
          window.requestAnimationFrame(() => {
            zoom = Math.min(1.15, Math.max(0.85, computeFitZoom(svgWrap)));
            applyZoom();
          });
        });

        toolsWrap.querySelectorAll("[data-agui-zoom-ctl]").forEach((n) => n.remove());
        [zoomOutBtn, resetBtn, zoomInBtn, fsBtn, exportBtn].forEach((b) => {
          b.setAttribute("data-agui-zoom-ctl", "1");
          toolsWrap.appendChild(b);
        });

        bodyWrap.append(canvasStage, treeFallback, selBar);
        window.requestAnimationFrame(() => {
          zoom = computeFitZoom(svgWrap);
          applyZoom();
        });

        if (typeof ResizeObserver === "function") {
          activeGraphRo = new ResizeObserver((entries) => {
            if (canvasStage.classList.contains("is-fullscreen-stage")) return;
            const w = entries[0]?.contentRect?.width || 600;
            const narrow = w > 0 && w <= 440;
            canvasStage.hidden = narrow;
            treeFallback.hidden = !narrow;
          });
          activeGraphRo.observe(card);
        }
      };
      renderGraphContent(payload);
    } else if (surface.kind === "cidr_overlap_map") {
      const tracks = Array.isArray(payload.tracks) ? payload.tracks : [];
      // Clear Legend bar so users immediately understand Track A, Track B, and Collision Zone
      const legend = el("div", { className: "ed-agui-cidr-legend" }, [
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-a" }), el("span", {}, t("VNet A 주소 대역", "VNet A CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-b" }), el("span", {}, t("VNet B 주소 대역", "VNet B CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-ov" }), el("span", {}, t("겹침(충돌) IP 구간", "Overlapping IP Range"))]),
      ]);
      bodyWrap.appendChild(legend);

      const listWrap = el("div", { className: "ed-agui-cidr-list" });
      const INITIAL_SHOW = 5;
      const hiddenCards = [];

      tracks.forEach((tr, idx) => {
        const relLabel = isEn
          ? (tr.relation_en || tr.relation || "Overlap")
          : (tr.relation_ko || (tr.relation === "identical" ? "완전 동일 대역" : tr.relation === "contains" ? "A가 B 포함" : tr.relation === "contained_by" ? "B가 A 포함" : "부분 대역 충돌"));
        const ovLeft = Number(tr.overlap_left_pct) || 0;
        const ovWidth = Number(tr.overlap_width_pct) || 0;

        const buildLane = (vnetName, cidrText, ipCountFmt, leftPct, widthPct, segClass) =>
          el("div", { className: "ed-agui-cidr-lane" }, [
            el("div", { className: "ed-agui-cidr-lane-lbl" }, [
              el("img", { src: "/azure-icons/virtual-network.svg", alt: "", width: "14", height: "14" }),
              el("span", { className: "ed-agui-cidr-vnet" }, String(vnetName || "")),
              el("code", { className: "cs-inline-code" }, String(cidrText || "")),
              ipCountFmt ? el("span", { className: "ed-agui-cidr-ips" }, `${ipCountFmt} IPs`) : null,
            ]),
            el("div", { className: "ed-agui-cidr-rail" }, [
              el("div", { className: `ed-agui-cidr-seg ${segClass}`, style: `left:${Number(leftPct) || 0}%;width:${Math.max(4, Number(widthPct) || 4)}%` }),
              ovWidth > 0
                ? el("div", { className: "ed-agui-cidr-ov-band", style: `left:${ovLeft}%;width:${Math.max(4, ovWidth)}%`, "aria-hidden": "true" })
                : null,
            ]),
          ]);

        const ovCaption = tr.overlap_range
          ? t(
              `충돌 구간: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — VNet 피어링 시 라우팅 충돌 발생`,
              `Overlap: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — blocks direct VNet peering`
            )
          : t("동일/중첩 IPv4 대역으로 직접 VNet 피어링 불가", "Overlapping IPv4 address space blocks direct peering");

        const pairCard = el("div", { className: "ed-agui-cidr-track", hidden: idx >= INITIAL_SHOW }, [
          el("div", { className: "ed-agui-cidr-pair-head" }, [
            el("span", { className: "ed-agui-cidr-idx" }, `#${idx + 1}`),
            el("span", { className: "cs-badge tone-neutral" }, relLabel),
          ]),
          buildLane(tr.vnet_a, tr.cidr_a, tr.a_ip_count_fmt, tr.a_left_pct, tr.a_width_pct, "seg-a"),
          buildLane(tr.vnet_b, tr.cidr_b, tr.b_ip_count_fmt, tr.b_left_pct, tr.b_width_pct, "seg-b"),
          el("div", { className: "ed-agui-cidr-foot" }, ovCaption),
        ]);
        if (idx >= INITIAL_SHOW) hiddenCards.push(pairCard);
        listWrap.appendChild(pairCard);
      });
      bodyWrap.appendChild(listWrap);

      if (hiddenCards.length > 0) {
        let expanded = false;
        const moreBtn = el(
          "button",
          { type: "button", className: "ed-agui-tool-btn ed-agui-more-btn" },
          t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`)
        );
        moreBtn.addEventListener("click", () => {
          expanded = !expanded;
          hiddenCards.forEach((c) => { c.hidden = !expanded; });
          moreBtn.textContent = expanded
            ? t("상위 5쌍만 접기", "Collapse to top 5")
            : t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`);
        });
        bodyWrap.appendChild(moreBtn);
      }
    } else if (surface.kind === "twin_conformal_chart") {
      const branches = Array.isArray(payload.branches) ? payload.branches : [];
      if (payload.abstained_unknown) {
        bodyWrap.appendChild(
          el("p", { className: "ed-insight-note" }, t("3-valued 불확실 억제자(Unknown) 감지: 자동 추천을 안전 기권했습니다.", "3-valued Unknown inhibitor detected: automatic recommendation abstained safely."))
        );
      }
      const rowH = 38;
      const svgH = Math.max(84, branches.length * rowH + 28);
      const svg = svgNode("svg", "ed-agui-svg", { viewBox: `0 0 600 ${svgH}`, role: "img", "aria-label": title });
      const plotL = 185;
      const plotR = 560;
      const plotW = plotR - plotL;
      [0, 0.5, 1.0].forEach((tk) => {
        const x = plotL + tk * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge", { x1: String(x), y1: "8", x2: String(x), y2: String(svgH - 18) }));
        const tx = svgNode("text", "ed-agui-edge-lbl", { x: String(x), y: String(svgH - 4), "text-anchor": "middle" });
        tx.textContent = `${Math.round(tk * 100)}%`;
        svg.appendChild(tx);
      });
      branches.forEach((b, idx) => {
        const cy = 22 + idx * rowH;
        const lbl = svgNode("text", "", { x: "8", y: String(cy + 4), fill: "currentColor", "font-size": "12" });
        lbl.textContent = `${String(b.branch_id || "").slice(0, 22)}${b.recommended ? " ★" : ""}`;
        svg.appendChild(lbl);
        const xLow = plotL + Math.max(0, Math.min(1, Number(b.lower) || 0)) * plotW;
        const xPt = plotL + Math.max(0, Math.min(1, Number(b.point) || 0)) * plotW;
        const xHi = plotL + Math.max(0, Math.min(1, Number(b.upper) || 0)) * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge is-highlight", { x1: String(xLow), y1: String(cy), x2: String(xHi), y2: String(cy) }));
        svg.appendChild(svgNode("circle", "", { cx: String(xPt), cy: String(cy), r: b.recommended ? "5.5" : "4", fill: b.recommended ? "#2f7d57" : "#4b6f96" }));
        const valT = svgNode("text", "ed-agui-edge-lbl", { x: String(Math.min(592, xHi + 6)), y: String(cy + 4) });
        valT.textContent = `${Number(b.point).toFixed(2)}`;
        svg.appendChild(valT);
      });
      bodyWrap.appendChild(el("div", { className: "ed-agui-svg-wrap" }, svg));
    } else if (surface.kind === "metric_bar_chart") {
      const items = Array.isArray(payload.items) ? payload.items : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      items.forEach((it) => {
        const isMeasured = it.measured === true && typeof it.value === "number";
        const valText = isMeasured
          ? `${it.value}${it.unit || ""}${it.detail ? ` · ${it.detail}` : ""}`
          : t("미측정 (0 대체 금지)", "Not measured");
        const fillNode = isMeasured
          ? el("div", { className: `ed-agui-bar-fill tone-${it.tone || "neutral"}`, style: `width:${Math.max(2, Math.min(100, Number(it.pct) || 0))}%` })
          : el("div", { className: "ed-agui-bar-unmeasured", "aria-label": t("미측정", "Not measured") });
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("span", {}, String(it.label || "")),
              el("strong", {}, valText),
            ]),
            el("div", { className: "ed-agui-bar-track" }, fillNode),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "bitemporal_timeline") {
      const buckets = Array.isArray(payload.buckets) ? payload.buckets : [];
      if (buckets.length) {
        const bw = Math.max(18, Math.floor(540 / Math.max(1, buckets.length)) - 6);
        const svg = svgNode("svg", "ed-agui-svg", { viewBox: "0 0 580 110", role: "img", "aria-label": title });
        buckets.forEach((bk, i) => {
          const x = 16 + i * (bw + 6);
          const h = Math.max(8, Math.round(((Number(bk.pct) || 10) / 100) * 68));
          const y = 82 - h;
          svg.appendChild(svgNode("rect", "", { x: String(x), y: String(y), width: String(bw), height: String(h), rx: "2", fill: "#4b6f96", opacity: "0.85" }));
          const lbl = svgNode("text", "ed-agui-edge-lbl", { x: String(x + bw / 2), y: "98", "text-anchor": "middle" });
          lbl.textContent = String(bk.label || "").slice(0, 5);
          svg.appendChild(lbl);
        });
        bodyWrap.appendChild(el("div", { className: "ed-agui-svg-wrap" }, svg));
      }
      const evs = Array.isArray(payload.events) ? payload.events.slice(0, 6) : [];
      if (evs.length) {
        bodyWrap.appendChild(
          el(
            "div",
            { className: "ed-agui-tree" },
            evs.map((ev) =>
              el("div", { className: "ed-agui-tree-row" }, [
                el("span", {}, `${ev.name} (${ev.resource_type})`),
                el("span", { className: "cs-badge tone-neutral" }, `${ev.change_kind} · rev ${ev.revision || 1}`),
              ])
            )
          )
        );
      }
    } else if (surface.kind === "pantheon_tradeoff_matrix") {
      const agents = Array.isArray(payload.agents) ? payload.agents : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      agents.forEach((a) => {
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("strong", {}, `${a.agent} (${a.stance})`),
              el("span", {}, `${Number(a.confidence_pct) || 0}%`),
            ]),
            el("div", { className: "ed-agui-bar-track" }, el("div", { className: "ed-agui-bar-fill", style: `width:${Math.max(4, Math.min(100, Number(a.confidence_pct) || 0))}%` })),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "hil_proposal_surface") {
      const prop = payload.proposal && typeof payload.proposal === "object" ? payload.proposal : {};
      const steps = Array.isArray(prop.closed_loop_pipeline) ? prop.closed_loop_pipeline : [];
      bodyWrap.appendChild(
        el(
          "div",
          { className: "ed-agui-stepper" },
          steps.map((st, idx) => el("span", { className: "ed-agui-step-pill" }, `${idx + 1}. ${st}`))
        )
      );
    } else {
      return null;
    }

    return card;
  }

  function renderAgUiSurfaceDock(surfaces, opts) {
    if (!Array.isArray(surfaces) || !surfaces.length) return null;
    const dock = el("div", { className: "ed-agui-dock", "data-agui-dock": "1" });
    let count = 0;
    surfaces.forEach((s) => {
      const node = createAgUiSurfaceCard(s, opts);
      if (node) {
        dock.appendChild(node);
        count += 1;
      }
    });
    return count > 0 ? dock : null;
  }

  function mountInlineSurfaceAnchors(proseEl, surfaces, opts) {
    if (!proseEl || !Array.isArray(surfaces) || !surfaces.length) return surfaces || [];
    const byId = new Map();
    surfaces.forEach((s) => {
      if (s && s.surface_id) byId.set(String(s.surface_id), s);
    });
    const mounted = new Set();
    proseEl.querySelectorAll("p").forEach((pEl) => {
      const m = String(pEl.textContent || "").trim().match(/^\[\[surface:([a-zA-Z0-9_-]+)\]\]$/);
      if (!m) return;
      const spec = byId.get(m[1]);
      if (!spec) return;
      const card = createAgUiSurfaceCard(spec, opts);
      if (card) {
        pEl.replaceWith(card);
        mounted.add(m[1]);
      }
    });
    return surfaces.filter((s) => s && !mounted.has(String(s.surface_id || "")));
  }

  window.fdaiAgUiRenderer = {
    version: "fdai-ag-ui-v1",
    zeroExternalDeps: true,
    renderSurface: createAgUiSurfaceCard,
    renderDock: renderAgUiSurfaceDock,
    mountInlineAnchors: mountInlineSurfaceAnchors,
  };

  function focusHashedTurnIfPresent(container) {
    const m = String(window.location.hash || "").match(/^#turn-(\d+)$/);
    if (!m || !container) return;
    const node = document.getElementById("turn-" + m[1]);
    if (!node || !container.contains(node) || node.dataset.hashFocused === "1") return;
    node.dataset.hashFocused = "1";
    window.requestAnimationFrame(() => {
      node.scrollIntoView({ behavior: preferReducedMotion() ? "auto" : "smooth", block: "center" });
      node.classList.add("ed-turn-highlight");
      window.setTimeout(() => node.classList.remove("ed-turn-highlight"), 2200);
    });
  }

  /* 6. Turn scaffolding shared by stored and live turns. */
  function buildUserTurn(text, timeLabel, attachments, entering) {
    const kids = [
      el("div", { className: "chat-turn-meta ed-user-meta" }, [
        el("span", null, "운영자"),
        el("span", { className: "ed-time" }, `${timeLabel} KST`),
      ]),
    ];
    if (Array.isArray(attachments) && attachments.length) {
      kids.push(el("div", { className: "chat-turn-meta ed-attach" }, `첨부: ${attachments.join(", ")}`));
    }
    kids.push(el("div", { className: "chat-bubble-user" }, text));
    return el(
      "div",
      {
        className: `chat-turn-user ed-user${entering ? " is-entering" : ""}`,
        "data-sse-turn": "1",
        "data-fx-done": entering ? null : "true",
      },
      kids
    );
  }

  function buildAgentHead(badgeEl) {
    return el("div", { className: "chat-turn-meta ed-meta" }, [
      el("span", { className: "chat-agent-id ed-agent" }, [
        el("span", { className: "ed-avatar" }, el("img", { src: "/agent-icons/bragi.svg", alt: "", width: "16", height: "16" })),
        el("strong", null, "Bragi"),
      ]),
      badgeEl,
    ]);
  }

  /* Render a persisted turn (session reload / switching). Stored turns never animate in. */
  function renderStoredTurn(container, turn, opts) {
    if (!container || !turn) return;
    const o = opts || {};
    const timeLabel = localClockShort(turn.recorded_at || Date.now());
    container.appendChild(
      buildUserTurn(String(turn.user_message || ""), timeLabel, turn.attachments || null, false)
    );

    const steps = Array.isArray(turn.trajectory) ? turn.trajectory : [];
    const citations = Array.isArray(turn.citations) ? turn.citations : null;
    const measurement = turn.measurement_status || "not-measured";
    const traj = createTrajectoryWidget();
    const refs = createReferenceRail({ live: false });
    if (steps.length) {
      traj.setAll(steps, true);
      refs.ingestAll(steps);
    } else {
      traj.el.hidden = true;
    }
    refs.setCitationList(citations);

    const proseWrap = el("div", { className: "agent-prose chat-md ed-prose" });
    const evidenceWrap = el("div", { className: "ed-evidence", "data-sse-evidence": "" });
    const linker = createEvidenceLinker(proseWrap, evidenceWrap);
    const highlightCite = (num) => {
      linker.select(num, "chip");
      if (typeof o.onCitationClick === "function") o.onCitationClick(num);
    };
    renderMarkdownToNode(proseWrap, turn.assistant_answer || "", { streaming: false, onCitationClick: highlightCite });
    evidenceWrap.replaceChildren(
      buildEvidenceFragment(
        {
          measurement_state: measurement,
          citations: citations || [],
          proposal_draft: turn.proposal_draft || null,
          followups: turn.followups || [],
        },
        { selectedNode: turn.selected_node, onQuickAsk: o.onQuickAsk }
      )
    );
    linker.setVerification(turn.verification);
    linker.setData(citations || [], measurement);

    const flow = createStageFlow({
      live: false,
      targets: {
        gather: () => refs.el,
        judge: () => traj.el,
        respond: () => proseWrap,
        verify: () => evidenceWrap.querySelector("[data-citations-box]"),
      },
    });
    const storedAnswer = String(turn.assistant_answer || "");
    flow.setSteps(steps);
    flow.setRespond(storedAnswer.trim() ? "done" : "unknown", storedAnswer.trim() ? storedAnswer.length : null);
    flow.setVerify({
      measurement,
      citations: citations ? citations.length : null,
      guard: turn.policy_guard || "",
    });
    traj.setFlow(flow.el);

    const isMeasured = measurement === "measured";
    const isConv = turn.source === "console-v4-conversation";
    const srcLabel = isConv
      ? "일반 대화"
      : turn.source === "postgres-direct"
      ? "로컬 DB 실측"
      : isMeasured
      ? "운영 서비스 실측"
      : "미측정 · 조회 전용";
    const badgeTone = isConv ? "tone-neutral" : isMeasured ? "tone-live" : "tone-human";
    const turnIdx = Number.isFinite(Number(turn.turn_index)) ? Number(turn.turn_index) : 0;
    const actionUi = buildTurnActionBar({
      answer: turn.assistant_answer || "",
      userText: turn.user_message || "",
      reqId: turn.request_id || "stored-turn",
      sessionId: turn.session_id || o.sessionId || "active",
      turnIndex: turnIdx,
      source: turn.source || "console-v4-rust",
      measurement,
      policyGuard: turn.policy_guard || "read_only_enforced",
      model: publicText(turn.model),
      usage: turn.usage || null,
      modelCalls: Array.isArray(turn.model_calls) ? turn.model_calls : [],
      timeLabel: turn.recorded_at_kst || `${timeLabel} KST`,
      onQuickAsk: o.onQuickAsk,
    });

    const storedInsightCard = turn.session_insight ? buildSessionInsightCard(turn.session_insight) : null;
    const storedConstCard = turn.constitutional ? buildConstitutionalCard(turn.constitutional) : null;
    const remainingSurfaces = Array.isArray(turn.surfaces)
      ? mountInlineSurfaceAnchors(proseWrap, turn.surfaces, { onQuickAsk: o.onQuickAsk })
      : [];
    const storedSurfaceDock = remainingSurfaces.length
      ? renderAgUiSurfaceDock(remainingSurfaces, { onQuickAsk: o.onQuickAsk })
      : null;
    container.appendChild(
      el("div", { id: `turn-${turnIdx}`, className: "chat-turn-agent ed-turn", "data-sse-turn": "1", "data-fx-done": "true" }, [
        buildAgentHead(makeBadge(badgeTone, srcLabel, true)),
        refs.el,
        proseWrap,
        storedSurfaceDock,
        evidenceWrap,
        storedInsightCard,
        storedConstCard,
        traj.el,
        el("div", { className: "sse-turn-foot ed-foot" }, [actionUi.bar, actionUi.techPanel]),
      ])
    );
    focusHashedTurnIfPresent(container);
  }

  /* 7. Primary Unified Streaming Turn Executor (POST /api/v4/chat/stream) */
  async function streamTurn(params) {
    const p = params || {};
    const rawText = String(p.message || "").trim();
    if (!rawText) return { ok: false, reason: "empty" };
    const text = rawText.length > MAX_PROMPT_CHARS ? rawText.slice(0, MAX_PROMPT_CHARS) : rawText;

    const transcriptEl = p.transcriptEl || document.getElementById("chatTranscriptInner");
    const scrollerEl = p.scrollerEl || document.getElementById("chatTranscript");
    if (!transcriptEl) return { ok: false, reason: "missing_transcript" };

    // Remove welcome/empty placeholder when the first real message is sent
    transcriptEl.querySelectorAll("[data-chat-welcome], [data-chat-empty-state]").forEach((n) => n.remove());

    const animateIn = !preferReducedMotion() && !document.hidden;
    const userTurn = buildUserTurn(text, localClockShort(Date.now()), p.attachments, animateIn);
    transcriptEl.appendChild(userTurn);

    const badgeEl = makeBadge("tone-sre", "온톨로지 · 자료 조회 중…", true, { "data-sse-state-badge": "" });
    const trajWidget = createTrajectoryWidget({ live: true });
    const refsRail = createReferenceRail({ live: true });
    const proseWrap = el("div", { className: "agent-prose chat-md ed-prose", "data-sse-prose": "" });
    const skeletonEl = createAnswerSkeleton();
    proseWrap.appendChild(skeletonEl);

    const surfaceSlot = el("div", { className: "ed-surface-slot", "data-sse-surfaces": "", hidden: true });
    const evidenceEl = el("div", { className: "ed-evidence", "data-sse-evidence": "", hidden: true });
    const insightSlot = el("div", { className: "ed-insight-slot", hidden: true });
    const constitutionalSlot = el("div", { className: "ed-constitutional-slot", hidden: true });
    const footEl = el("div", { className: "sse-turn-foot ed-foot", "data-sse-foot": "", hidden: true });
    const flowUi = createStageFlow({
      live: true,
      targets: {
        gather: () => refsRail.el,
        judge: () => trajWidget.el,
        respond: () => proseWrap,
        verify: () => (evidenceEl.hidden ? null : evidenceEl.querySelector("[data-citations-box]")),
      },
    });
    trajWidget.setFlow(flowUi.el);
    const linker = createEvidenceLinker(proseWrap, evidenceEl);
    let lastCitations = null;

    const agentTurn = el(
      "div",
      {
        className: `chat-turn-agent ed-turn${animateIn ? " is-entering" : ""}`,
        "data-sse-turn": "1",
        "data-live": "true",
        "aria-busy": "true",
      },
      [buildAgentHead(badgeEl), refsRail.el, proseWrap, surfaceSlot, evidenceEl, insightSlot, constitutionalSlot, trajWidget.el, footEl]
    );
    transcriptEl.appendChild(agentTurn);
    if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;

    /* Every looping affordance (caret, skeleton, running glyph) is scoped to data-live, so a
       settled turn holds zero running animations whatever status its recorded steps carry. */
    const endLive = () => {
      agentTurn.removeAttribute("data-live");
      agentTurn.removeAttribute("aria-busy");
      window.setTimeout(() => {
        if (!agentTurn.hasAttribute("data-live")) {
          agentTurn.classList.remove("is-entering");
          agentTurn.setAttribute("data-fx-done", "true");
        }
        if (userTurn) {
          userTurn.classList.remove("is-entering");
          userTurn.setAttribute("data-fx-done", "true");
        }
      }, 650);
    };

    const highlightCitation = (num) => {
      linker.select(num, "chip");
      if (typeof p.onCitationClick === "function") p.onCitationClick(num);
    };

    const streamBuf = createSmoothStreamBuffer(proseWrap, scrollerEl, highlightCitation);
    const reqBody = {
      message: text,
      session_id: p.sessionId || "active",
      mode: p.mode || "operator",
      tier: p.tier || "auto",
      context: p.context || "AI 채팅",
      selected_node: p.selectedNode || "active-scope",
      busy_mode: p.busyMode || "queue",
      attachments: Array.isArray(p.attachments) ? p.attachments : [],
      include_visuals: p.includeVisuals !== undefined ? !!p.includeVisuals : readVisualsEnabled(),
      ...(p.focusContext && typeof p.focusContext === "object" ? { focus_context: p.focusContext } : {}),
    };

    let lastMeta = {};
    let lastMeasurement = "not-measured";
    let lastRequestId = "";
    let lastPolicyGuard = "read_only_enforced";
    let resolvedSessionId = reqBody.session_id;
    let firstDeltaSeen = false;
    let pendingDonePayload = null;
    let serverError = null;

    const dropSkeleton = () => {
      if (firstDeltaSeen) return;
      firstDeltaSeen = true;
      skeletonEl.remove();
    };

    if (p.signal && typeof p.signal.addEventListener === "function") {
      p.signal.addEventListener(
        "abort",
        () => {
          streamBuf.abort();
        },
        { once: true },
      );
    }

    const finalizeTurnUi = (payload) => {
      if (!payload) return;
      trajWidget.complete();
      refsRail.settle("complete");

      const finalAns = String(payload.answer || streamBuf.getText());
      const ms = payload.measurement_status || payload.measurement_state || lastMeasurement;
      const guard = String(payload.policy_guard || lastPolicyGuard);
      const reqId = String(payload.request_id || lastRequestId || "");
      const srcName = String(payload.source || "console-v4-rust");
      if (payload.session_id) resolvedSessionId = String(payload.session_id);
      const isMeasured = ms === "measured";
      const isBlocked = guard === "read_only_mutation_blocked";
      const isPgDirect = srcName === "postgres-direct";
      const topic = String(payload.topic || lastMeta.topic || "");
      const isConversational =
        srcName === "console-v4-conversation" || topic === "chitchat" || topic === "general_chat";

      if (isBlocked) {
        setBadge(badgeEl, "tone-sec", "직접 변경 차단 · 조회 전용", true);
      } else if (isConversational && !isMeasured) {
        setBadge(badgeEl, "tone-neutral", "일반 대화", true);
      } else if (isMeasured && isPgDirect) {
        setBadge(badgeEl, "tone-live", "로컬 DB 실측", true);
      } else if (isMeasured) {
        setBadge(badgeEl, "tone-live", "운영 서비스 실측", true);
      } else {
        setBadge(badgeEl, "tone-human", "미측정 · 조회 전용", true);
      }

      if (evidenceEl.childElementCount > 0) {
        evidenceEl.hidden = false;
        evidenceEl.classList.add("ed-reveal");
      }

      const turnIdx = Number.isFinite(Number(payload.turn_index)) ? Number(payload.turn_index) : 0;
      agentTurn.id = `turn-${turnIdx}`;
      const actionUi = buildTurnActionBar({
        answer: finalAns,
        userText: text,
        reqId: reqId || "req-chat",
        sessionId: resolvedSessionId,
        turnIndex: turnIdx,
        source: srcName,
        measurement: ms,
        policyGuard: guard,
        verificationStatus: payload.verification && payload.verification.status ? String(payload.verification.status) : ms,
        model: publicText(payload.model),
        usage: payload.usage || null,
        modelCalls: Array.isArray(payload.model_calls) ? payload.model_calls : [],
        onQuickAsk: p.onQuickAsk,
      });

      footEl.replaceChildren(actionUi.bar, actionUi.techPanel);
      footEl.hidden = false;
      footEl.classList.add("ed-reveal");

      linker.setVerification(payload.verification);
      linker.setData(lastCitations || [], ms);
      flowUi.setSteps(trajWidget.getSteps());
      flowUi.setRespond("done", finalAns.length);
      flowUi.setVerify({ measurement: ms, citations: lastCitations ? lastCitations.length : null, guard });
      flowUi.settle("complete");

      if (typeof p.onEvent === "function") p.onEvent("done", payload);
      window.fdaiTip?.enhance?.(agentTurn);
      if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;
    };

    const handleEvent = (evName, payload) => {
      if (!payload || typeof payload !== "object") return;
      if (evName === "meta") {
        lastMeta = payload;
        lastMeasurement = payload.measurement_status || payload.measurement_state || "not-measured";
        lastRequestId = String(payload.request_id || "");
        lastPolicyGuard = String(payload.policy_guard || "read_only_enforced");
        if (payload.session_id) resolvedSessionId = String(payload.session_id);
        if (typeof p.onEvent === "function") p.onEvent("meta", payload);
      } else if (evName === "trajectory") {
        trajWidget.upsertStep(payload);
        refsRail.ingestStep(payload);
        flowUi.setSteps(trajWidget.getSteps());
        if (payload.phase === "prompt_assembly") {
          setBadge(badgeEl, "tone-sre", "자료 정리 · 답변 작성 중…", true);
        } else if (payload.phase === "generation" && normalizeStatus(payload.status) === "running") {
          setBadge(badgeEl, "tone-sre", "Bragi 답변 작성 중…", true);
          if (Number(payload.total) === 2) {
            refsRail.settle("complete");
          }
        }
        if (typeof p.onEvent === "function") p.onEvent("trajectory", payload);
      } else if (evName === "step" || evName === "status") {
        /* Progress label recorded by the server; shown verbatim while the turn is streaming. */
        const label = softenCopy(publicText(payload.label) || publicText(payload.message) || publicText(payload.text));
        if (label) refsRail.setActivity(label);
        if (typeof p.onEvent === "function") p.onEvent(evName, payload);
      } else if (evName === "delta") {
        if (!firstDeltaSeen) {
          dropSkeleton();
          setBadge(badgeEl, "tone-live", "답변 스트리밍 중…", true);
          flowUi.setRespond("running", null);
        }
        streamBuf.push(payload.text || "");
        if (typeof p.onEvent === "function") p.onEvent("delta", payload);
      } else if (evName === "evidence") {
        if (Array.isArray(payload.trajectory) && payload.trajectory.length) {
          trajWidget.setAll(payload.trajectory, true);
          refsRail.ingestAll(payload.trajectory);
        }
        lastCitations = Array.isArray(payload.citations) ? payload.citations : null;
        refsRail.setCitationList(lastCitations);
        evidenceEl.replaceChildren(
          buildEvidenceFragment(payload, {
            selectedNode: reqBody.selected_node,
            onQuickAsk: p.onQuickAsk,
          })
        );
        linker.setData(lastCitations || [], payload.measurement_state || payload.measurement_status || lastMeasurement);
        flowUi.setSteps(trajWidget.getSteps());
        if (typeof p.onEvent === "function") p.onEvent("evidence", payload);
        window.fdaiTip?.enhance?.(evidenceEl);
      } else if (evName === "surfaces") {
        const list = Array.isArray(payload.surfaces) ? payload.surfaces : [];
        const remaining = mountInlineSurfaceAnchors(proseWrap, list, { onQuickAsk: p.onQuickAsk });
        const dock = renderAgUiSurfaceDock(remaining, { onQuickAsk: p.onQuickAsk });
        if (dock) {
          surfaceSlot.replaceChildren(dock);
          surfaceSlot.hidden = false;
        }
        if (typeof p.onEvent === "function") p.onEvent("surfaces", payload);
      } else if (evName === "insight") {
        const card = buildSessionInsightCard(payload);
        if (card) {
          insightSlot.replaceChildren(card);
          insightSlot.hidden = false;
        }
        if (typeof p.onEvent === "function") p.onEvent("insight", payload);
      } else if (evName === "constitutional") {
        const cCard = buildConstitutionalCard(payload);
        if (cCard) {
          constitutionalSlot.replaceChildren(cCard);
          constitutionalSlot.hidden = false;
        }
        if (typeof p.onEvent === "function") p.onEvent("constitutional", payload);
      } else if (evName === "done") {
        dropSkeleton();
        pendingDonePayload = payload;
      } else if (evName === "error") {
        /* Server-reported failure: the turn settles as failed and never as answered. */
        serverError =
          publicText(payload.message) || publicText(payload.error) || publicText(payload.detail) || "error";
        if (typeof p.onEvent === "function") p.onEvent("error", payload);
      }
    };

    try {
      const resp = await fetch("/api/v4/chat/stream", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "text/event-stream",
        },
        body: JSON.stringify(reqBody),
        signal: p.signal,
      });
      if (!resp.ok || !resp.body) {
        throw new Error(`HTTP ${resp.status}`);
      }
      const reader = resp.body.getReader();
      const decoder = new TextDecoder("utf-8");
      let buffer = "";

      const processFrame = (frame) => {
        let evName = "message";
        const dataLines = [];
        for (const rawLine of frame.split(/\r?\n/)) {
          if (rawLine.startsWith("event:")) evName = rawLine.slice(6).trim();
          else if (rawLine.startsWith("data:")) dataLines.push(rawLine.slice(5).trimStart());
        }
        if (dataLines.length) {
          try {
            const parsedEv = JSON.parse(dataLines.join("\n"));
            if (window.fdaiV4Live && typeof window.fdaiV4Live.recordSseSignal === "function") {
              const evLow = String(evName || "").toLowerCase();
              const isChunk = evLow === "token" || evLow === "delta" || evLow === "chunk";
              window.fdaiV4Live.recordSseSignal({
                weight: isChunk ? 0.35 : 1.2,
                count: 1,
                isPing: true,
                source: "/api/v4/chat/stream",
                kind: evLow || "chat",
              });
            }
            handleEvent(evName, parsedEv);
          } catch (_e) {
            // Ignore keepalive comments and malformed frames
          }
        }
        if (serverError !== null && !pendingDonePayload) {
          const failure = new Error("SSE error event");
          failure.name = "StreamError";
          failure.publicMessage = serverError;
          throw failure;
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        if (buffer.length > MAX_SSE_BUFFER_CHARS) {
          throw new Error("SSE buffer limit exceeded");
        }
        const frames = buffer.split(/\r?\n\r?\n/);
        buffer = frames.pop() || "";
        for (const frame of frames) {
          processFrame(frame);
        }
      }
      buffer += decoder.decode();
      if (buffer.trim()) {
        for (const frame of buffer.split(/\r?\n\r?\n/)) {
          if (frame.trim()) processFrame(frame);
        }
      }
      dropSkeleton();
      const finalAns = String((pendingDonePayload && pendingDonePayload.answer) || streamBuf.getText());
      await streamBuf.finish(finalAns);
      if (pendingDonePayload) {
        finalizeTurnUi(pendingDonePayload);
      } else {
        trajWidget.complete();
        refsRail.settle("complete");
        if (evidenceEl.childElementCount > 0) evidenceEl.hidden = false;
        linker.refresh();
        flowUi.setRespond("done", streamBuf.getText().length);
        flowUi.setVerify({
          measurement: lastMeasurement,
          citations: lastCitations ? lastCitations.length : null,
          guard: "",
        });
        flowUi.settle("complete");
      }
      return {
        ok: true,
        sessionId: resolvedSessionId,
        answer: streamBuf.getText(),
        trajectory: trajWidget.getSteps(),
        meta: lastMeta,
      };
    } catch (err) {
      skeletonEl.remove();
      const interrupted = err && err.name === "AbortError" ? "aborted" : "failed";
      trajWidget.settle(interrupted);
      refsRail.settle(interrupted);
      flowUi.settle(interrupted);
      if (evidenceEl.childElementCount > 0) evidenceEl.hidden = false;
      linker.refresh();
      if (interrupted === "aborted") {
        setBadge(badgeEl, "tone-neutral", "중단됨", true);
        streamBuf.abort("응답 생성이 사용자 요청으로 중단되었습니다.");
        return { ok: false, aborted: true, sessionId: resolvedSessionId };
      }
      badgeEl.setAttribute("role", "alert");
      setBadge(badgeEl, "tone-sec", "응답 연결 오류 · 미측정", true);
      const reported = err && typeof err.publicMessage === "string" ? err.publicMessage : "";
      streamBuf.abort(
        reported && reported !== "error"
          ? `응답 생성 중 오류가 보고되었습니다: ${reported}`
          : "실시간 응답 채널에 연결하지 못했습니다. 미측정 상태를 유지합니다."
      );
      return { ok: false, error: String(err), sessionId: resolvedSessionId };
    } finally {
      endLive();
      if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;
    }
  }

  window.fdaiChatEngine = {
    el,
    makeBadge,
    setBadge,
    safeInternalHref,
    safeAssetSrc,
    buildDeepLink,
    localClockShort,
    copyWithFeedback,
    renderMarkdownToNode,
    createAnswerSkeleton,
    createTrajectoryWidget,
    createReferenceRail,
    createStageFlow,
    createEvidenceLinker,
    normalizeStatus,
    buildEvidenceFragment,
    renderStoredTurn,
    streamTurn,
  };
})();
