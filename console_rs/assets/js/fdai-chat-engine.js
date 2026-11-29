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
    const map = {
      ontology: "/governance/ontology",
      "blast-radius": "/governance/blast-radius",
      rules: "/governance/rules",
      incidents: "/operations/incidents",
      "hil-queue": "/operations/hil-queue",
      live: "/operations/live",
      "conversation-delivery": "/operations/conversation-delivery",
      audit: "/evidence/audit",
      trace: "/evidence/trace",
      "command-deck-chat": "/chat",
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
        try { fn(); } catch (_e) {}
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
      if (pr.estimated_tokens) pills.push(`추정 ~${pr.estimated_tokens} 토큰`);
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
      factTokens: "Estimated input tokens",
      factRoute: "Response route",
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
      factDuration: "기록된 소요 합계",
      factReads: "참조 조회",
      factTokens: "추정 입력 토큰",
      factRoute: "응답 경로",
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
    vfDenied: "Change blocked · read-only",
    vfMeasured: "Evidence measured",
    vfClaims: "{n} claims",
    vfSources: "{n} sources",
    vfChecks: "checks {d}/{t}",
    vfChecksLabel: "Checks",
    vfStatus: "Verification status",
    vfAuthority: "Authority",
    vfReason: "Reason code",
    vfRefs: "Evidence references",
    vfFailed: "Failed claims",
    vfNoRecord: "No verification record was delivered with this answer.",
    vfMeasuredSummary: "Grounded in live read-only operational ledger records.",
    rrTraceOff:
      "Model call tracing is off, so this record shows step summaries only. Turn it on in Settings > Display to see per-step IQL/SQL, public prompts, inputs and outputs.",
    mDuration: "recorded",
    mReads: "lookups",
    mSteps: "steps",
    mTokens: "est. tokens",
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
    vfVerified: "검증됨",
    vfDenied: "변경 차단 · 조회 전용",
    vfMeasured: "실측 확인",
    vfClaims: "주장 {n}",
    vfSources: "출처 {n}",
    vfChecks: "검사 {d}/{t}",
    vfChecksLabel: "검사",
    vfStatus: "검증 상태",
    vfAuthority: "검증 주체",
    vfReason: "사유 코드",
    vfRefs: "참고 자료",
    vfFailed: "실패한 주장",
    vfNoRecord: "이 응답에는 검증 기록이 전달되지 않았습니다.",
    vfMeasuredSummary: "실측 운영 원장 및 조회 전용 경계 기준으로 응답을 구성했습니다.",
    rrTraceOff:
      "모델 호출 추적이 꺼져 있어 단계 요약만 표시합니다. 설정 > 표시에서 켜면 단계별 IQL/SQL · 공개 프롬프트 · 입력/출력을 볼 수 있습니다.",
    mDuration: "기록 소요",
    mReads: "조회",
    mSteps: "단계",
    mTokens: "추정 토큰",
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

  /* Run-record step fields. Every row is a recorded public value or an explicit not-measured label
     for fields that actually apply to that phase (avoid flooding non-LLM/non-query steps with N/A). */
  function buildStepIoNode(step, state) {
    const nm = tx("notMeasured");
    const pr = step.prompt && typeof step.prompt === "object" ? step.prompt : null;
    const d = step.details && typeof step.details === "object" ? step.details : null;
    const usage = step.usage && typeof step.usage === "object" ? step.usage : {};
    const phase = String(step.phase || "").toLowerCase();
    const isQueryPhase = phase === "ontology_query" || phase === "policy_audit" || phase === "retrieval" || phase === "query";
    const isModelPhase = phase === "generation" || phase === "prompt_assembly" || phase === "llm" || phase === "reasoning";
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

    const modelVal = softenCopy(
      publicText(step.model) ||
      publicText(step.model_route) ||
      (pr ? publicText(pr.model_route) : "") ||
      (d && publicText(d.source) ? publicText(d.source) : "")
    );
    add("model", tx("ioModel"), modelVal, isModelPhase);

    const respVal =
      publicText(step.response) ||
      publicText(step.output) ||
      publicText(step.result) ||
      publicText(step.summary);
    add("response", tx("ioResponse"), respVal, true);

    const ms = finiteOrNull(step.duration_ms);
    add("time", tx("ioTime"), ms !== null && ms >= 0 ? formatDurationMs(ms) : "", true);

    if (readTracePrefs().showTokens) {
      const tin = finiteOrNull(usage.input_tokens != null ? usage.input_tokens : step.input_tokens);
      const tout = finiteOrNull(usage.output_tokens != null ? usage.output_tokens : step.output_tokens);
      const total = finiteOrNull(step.tokens != null ? step.tokens : usage.total_tokens);
      const est = pr ? finiteOrNull(pr.estimated_tokens) : null;
      let tokens = "";
      if (tin !== null || tout !== null) {
        tokens = tx("ioTokensInOut", { i: tin === null ? nm : tin, o: tout === null ? nm : tout });
      } else if (total !== null) tokens = String(total);
      else if (est !== null) tokens = tx("ioTokensEst", { n: est });
      add("tokens", tx("ioTokens"), tokens, isModelPhase && Boolean(pr || step.usage || step.tokens != null));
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

    const renderBadge = () => {
      const badge = evidenceWrap.querySelector("[data-verify-badge]");
      if (!badge) return;
      const v = verification && typeof verification === "object" ? verification : null;
      const status = v ? publicText(v.status) : "";
      const epistemic = v ? publicText(v.epistemic_mode) : "";
      const epistemicLabels = {
        observed_fact: "실측 관측",
        verified_absence: "실측 부재 확인",
        ontology_inference: "온톨로지 기반 추론",
        ontology_forecast: "온톨로지 · 추세 예측",
        unmeasured_boundary: "미측정 경계",
      };
      let tone = "neutral";
      let glyphState = "unknown";
      let label = tx("notMeasured");
      if (status === "v_claim_passed") {
        tone = "verified";
        glyphState = "done";
        label = epistemic && epistemicLabels[epistemic]
          ? `V-CLAIM 통과 · ${epistemicLabels[epistemic]}`
          : "V-CLAIM 검증 통과";
      } else if (status === "v_claim_retried_passed") {
        tone = "verified";
        glyphState = "done";
        label = epistemic && epistemicLabels[epistemic]
          ? `V-CLAIM 보정 통과 · ${epistemicLabels[epistemic]}`
          : "V-CLAIM 자동 보정 통과";
      } else if (status === "fail_closed_verified_evidence") {
        tone = "guard";
        glyphState = "done";
        label = "V-CLAIM 보류 · 실측 표만 표시";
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
        label = status;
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
        facts.unshift([tx("vfStatus"), status || tx("notRecorded")]);
        facts.push([tx("vfAuthority"), publicText(v.authority) || tx("notRecorded")]);
        if (done !== null && total !== null) facts.push([tx("vfChecksLabel"), `${done}/${total}`]);
        facts.push([tx("vfReason"), publicText(v.reason_code) || tx("notRecorded")]);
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
      if (refs.length) {
        nodes.push(el("div", { className: "ed-eyebrow" }, tx("vfRefs")));
        nodes.push(el("ul", { className: "ed-verify-refs" }, refs.map((r) => el("li", null, el("code", null, r)))));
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
  function createTrajectoryWidget() {
    const stepsMap = new Map();
    const stepNodes = new Map();
    const detailsEl = el("details", { className: "ed-rr", "data-chat-run-record": "", open: false });
    const stagger = makeStagger();
    let settled = "";
    let mode = "";
    let view = null;
    let flowNode = null;

    const orderedEntries = () =>
      Array.from(stepsMap.entries()).sort((a, b) => (a[1].step || 0) - (b[1].step || 0));
    const orderedSteps = () => orderedEntries().map((entry) => entry[1]);

    const measure = () => {
      const steps = orderedSteps();
      const out = { steps, total: null, knownMs: 0, hasMs: false, reads: 0, done: 0, failed: 0, prompt: null };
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
      });
      return out;
    };

    const buildView = (record) => {
      const glyph = createStateGlyph("running");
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
        const durEl = el("span", { className: "ed-rr-dur" }, formatDurationMs(step.duration_ms));
        const offEl = el("span", { className: "ed-rr-off", title: tx("offsetOrder") });
        const head = [
          el("span", { className: "ed-rr-num" }, stepNo === null ? "–" : String(stepNo).padStart(2, "0")),
          el("span", { className: "ed-rr-step-title" }, textOrUnknown(softenCopy(step.title) || step.phase)),
          el("span", { className: "ed-rr-state", "data-state": state }, stateLabel(state, step.status)),
          offEl,
          durEl,
        ];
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
        return { node, wf, fill, durEl, offEl };
      };

      /* Mini waterfall (header) and per-step waterfall (body) share one ordered layout. */
      const applyShares = (m) => {
        let offset = 0;
        const segs = [];
        orderedEntries().forEach(([key, step]) => {
          const rec = stepNodes.get(key);
          const ms = finiteOrNull(step.duration_ms);
          const state = normalizeStatus(step.status);
          const known = ms !== null && ms >= 0 && m.hasMs && m.knownMs > 0;
          if (!known) {
            segs.push([state, "u", 0]);
            if (rec) {
              rec.wf.setAttribute("data-share", "unknown");
              rec.fill.style.left = "0%";
              rec.fill.style.width = "0%";
              rec.offEl.textContent = "";
              rec.durEl.removeAttribute("title");
            }
            return;
          }
          const pct = (ms / m.knownMs) * 100;
          const start = Math.min(98.5, (offset / m.knownMs) * 100);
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
        const sig = stepSignature(segs);
        if (sig !== sparkSig) {
          sparkSig = sig;
          sparkEl.replaceChildren(
            ...segs.map(([state, kind, pct], idx) => {
              const seg = el("span", { className: "ed-rr-spark-seg", "data-state": state, "data-share": kind === "k" ? "known" : "unknown" });
              seg.style.flexGrow = String(kind === "k" ? Math.max(pct, 4) : 6);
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

      return {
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

          const totalLabel = m.total === null ? tx("unknown") : String(m.total);
          const durationLabel = m.hasMs ? formatDurationMs(m.knownMs) : tx("unknown");
          const tokens = m.prompt ? finiteOrNull(m.prompt.estimated_tokens) : null;
          const metrics = [
            ["duration", durationLabel, tx("mDuration")],
            ["reads", String(m.reads), tx("mReads")],
            ["steps", `${m.done}/${totalLabel}`, tx("mSteps")],
          ];
          if (record && prefs.showTokens && tokens !== null) metrics.push(["tokens", `~${tokens}`, tx("mTokens")]);
          const nextMetricSig = stepSignature(metrics);
          if (nextMetricSig !== metricSig) {
            metricSig = nextMetricSig;
            metricsEl.replaceChildren(
              ...metrics.map(([id, value, label]) =>
                el("span", { className: "ed-rr-metric", "data-metric": id }, [el("b", null, value), el("small", null, label)])
              )
            );
          }

          if (factsEl) {
            const facts = [
              [tx("factSteps"), `${m.done}/${totalLabel}`],
              [tx("factDuration"), durationLabel],
              [tx("factReads"), tx("countItems", { n: m.reads })],
            ];
            if (record) {
              if (prefs.showTokens) facts.push([tx("factTokens"), tokens === null ? tx("unknown") : `~${tokens}`]);
              facts.push([tx("factRoute"), textOrUnknown(softenCopy(m.prompt ? m.prompt.model_route : ""))]);
              const guardStep = m.steps.find((s) => s.details && typeof s.details === "object" && s.details.policy_guard);
              facts.push([tx("factExecution"), guardLabel(guardStep ? guardStep.details.policy_guard : "")]);
            }
            const nextFactSig = stepSignature(facts);
            if (nextFactSig !== factSig) {
              factSig = nextFactSig;
              factsEl.replaceChildren(
                ...facts.map(([label, value], idx) => {
                  const fact = el("div", { className: "ed-rr-fact" }, [el("dt", null, label), el("dd", null, value)]);
                  fact.style.setProperty("--i", String(idx));
                  return fact;
                })
              );
            }
          }

          applyShares(m);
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

    const widget = {
      el: detailsEl,
      upsertStep(step) {
        if (!step || typeof step !== "object") return;
        const key = String(step.phase || step.step || stepsMap.size);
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
        if (completed) settled = "complete";
        view.render(false);
      },
      complete() {
        settled = "complete";
        view.render(false);
      },
      /* Terminal state for an interrupted turn. */
      settle(state) {
        settled = state === "failed" || state === "aborted" ? state : "complete";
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
        const chip = el("button", { type: "button", className: "ed-follow-chip", "data-quick-ask": txt }, [
          el("span", { className: "ed-follow-text" }, txt),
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

    const techPanel = el("div", { className: "chat-tech-popover", hidden: true }, [
      el("div", { className: "drawer-tech-list" }, [
        el("div", { className: "drawer-tech-row" }, [el("span", null, "요청 ID"), el("code", null, o.reqId || "req-chat")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "세션 ID"), el("code", null, o.sessionId || "active")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "데이터 출처"), el("code", null, o.source || "console-v4-rust")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "측정 상태"), el("code", null, o.measurement || "measured")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "정책 경계"), el("code", null, o.policyGuard || "read_only_enforced")]),
        o.model ? el("div", { className: "drawer-tech-row" }, [el("span", null, "응답 모델"), el("code", null, String(o.model))]) : null,
        o.timeLabel ? el("div", { className: "drawer-tech-row" }, [el("span", null, "기록 시각"), el("code", null, o.timeLabel)]) : null,
      ]),
    ]);

    const techBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-expanded": "false" }, "기술 상세 ⌄");
    techBtn.addEventListener("click", () => {
      techPanel.hidden = !techPanel.hidden;
      techBtn.setAttribute("aria-expanded", String(!techPanel.hidden));
    });

    const buttons = o.userText && typeof o.onQuickAsk === "function"
      ? [copyBtn, upBtn, downBtn, reaskBtn, techBtn]
      : [copyBtn, upBtn, downBtn, techBtn];
    return { bar: el("div", { className: "chat-action-bar" }, buttons), techPanel };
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
    const actionUi = buildTurnActionBar({
      answer: turn.assistant_answer || "",
      userText: turn.user_message || "",
      reqId: turn.request_id || "stored-turn",
      sessionId: turn.session_id || o.sessionId || "active",
      source: turn.source || "console-v4-rust",
      measurement,
      policyGuard: turn.policy_guard || "read_only_enforced",
      model: publicText(turn.model),
      timeLabel: turn.recorded_at_kst || `${timeLabel} KST`,
      onQuickAsk: o.onQuickAsk,
    });

    container.appendChild(
      el("div", { className: "chat-turn-agent ed-turn", "data-sse-turn": "1", "data-fx-done": "true" }, [
        buildAgentHead(makeBadge(badgeTone, srcLabel, true)),
        refs.el,
        proseWrap,
        evidenceWrap,
        traj.el,
        el("div", { className: "sse-turn-foot ed-foot" }, [actionUi.bar, actionUi.techPanel]),
      ])
    );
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
    const trajWidget = createTrajectoryWidget();
    const refsRail = createReferenceRail({ live: true });
    const proseWrap = el("div", { className: "agent-prose chat-md ed-prose", "data-sse-prose": "" });
    const skeletonEl = createAnswerSkeleton();
    proseWrap.appendChild(skeletonEl);

    const evidenceEl = el("div", { className: "ed-evidence", "data-sse-evidence": "", hidden: true });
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
      [buildAgentHead(badgeEl), refsRail.el, proseWrap, evidenceEl, trajWidget.el, footEl]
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

      const actionUi = buildTurnActionBar({
        answer: finalAns,
        userText: text,
        reqId: reqId || "req-chat",
        sessionId: resolvedSessionId,
        source: srcName,
        measurement: ms,
        policyGuard: guard,
        model: publicText(payload.model),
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
          setBadge(badgeEl, "tone-sre", "프롬프트 조립 · 답변 생성 중…", true);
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
