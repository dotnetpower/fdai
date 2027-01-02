// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 10b. Operational Documents Studio (editor, versions, uploads, causes and effects) ── */
    // Shared state (`activeDocStatusFilter`, `docEditorState`, `docUploadAnalysis`, `docUploadTargetId`, `DOC_BLOCK_TYPES`)
    // is hoisted in `01-escape-html.js` to guarantee zero TDZ across script initialization order.

    const MAX_CLIENT_UPLOAD_BYTES = 4 * 1024 * 1024;
    const ALLOWED_UPLOAD_EXTS = new Set(["pdf", "pptx", "docx", "md", "markdown", "txt"]);

    function docPostJson(url, bodyObj, idemPrefix) {
      const headers = { "Content-Type": "application/json" };
      if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
        const authHdrs = window.fdaiV1Live.getAuthHeaders() || {};
        Object.keys(authHdrs).forEach((k) => {
          if (authHdrs[k]) headers[k] = authHdrs[k];
        });
      }
      if (idemPrefix) {
        headers["Idempotency-Key"] = `${idemPrefix}-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}`;
      }
      return fetch(url, {
        method: "POST",
        credentials: "same-origin",
        headers,
        body: JSON.stringify(bodyObj || {})
      });
    }

    function docDeleteJson(url, idemPrefix) {
      const headers = {};
      if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
        const authHdrs = window.fdaiV1Live.getAuthHeaders() || {};
        Object.keys(authHdrs).forEach((k) => {
          if (authHdrs[k]) headers[k] = authHdrs[k];
        });
      }
      if (idemPrefix) {
        headers["Idempotency-Key"] = `${idemPrefix}-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}`;
      }
      return fetch(url, {
        method: "DELETE",
        credentials: "same-origin",
        headers
      });
    }

    function docIsEn() {
      return typeof isGovEnglishLocale === "function" && isGovEnglishLocale();
    }

    function docT(ko, en) {
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
        return window.fdaiV1I18n.t(ko, en);
      }
      return docIsEn() ? en : ko;
    }

    function docLocalMdToBlocks(md) {
      const lines = String(md || "").split(/\r?\n/);
      const blocks = [];
      let inCode = false;
      let codeLang = "yaml";
      let codeBuf = [];
      let idx = 0;
      lines.forEach((raw) => {
        const line = raw.trimEnd();
        const tr = line.trim();
        if (tr.startsWith("```")) {
          if (inCode) {
            idx += 1;
            blocks.push({ id: `blk-${idx}`, type: "code", lang: codeLang, text: codeBuf.join("\n") });
            codeBuf = [];
            inCode = false;
          } else {
            inCode = true;
            codeLang = tr.slice(3).trim() || "yaml";
          }
          return;
        }
        if (inCode) {
          codeBuf.push(line);
          return;
        }
        if (!tr) return;
        idx += 1;
        if (tr === "---" || tr === "***") blocks.push({ id: `blk-${idx}`, type: "divider", text: "" });
        else if (tr.startsWith("### ")) blocks.push({ id: `blk-${idx}`, type: "heading3", text: tr.slice(4).trim() });
        else if (tr.startsWith("## ")) blocks.push({ id: `blk-${idx}`, type: "heading2", text: tr.slice(3).trim() });
        else if (tr.startsWith("# ")) blocks.push({ id: `blk-${idx}`, type: "heading1", text: tr.slice(2).trim() });
        else if (tr.startsWith("- [x] ") || tr.startsWith("- [X] ")) blocks.push({ id: `blk-${idx}`, type: "todo", checked: true, text: tr.slice(6).trim() });
        else if (tr.startsWith("- [ ] ")) blocks.push({ id: `blk-${idx}`, type: "todo", checked: false, text: tr.slice(6).trim() });
        else if (tr.startsWith("- ") || tr.startsWith("* ")) blocks.push({ id: `blk-${idx}`, type: "bullet", text: tr.slice(2).trim() });
        else if (tr.startsWith("> ")) blocks.push({ id: `blk-${idx}`, type: "callout", text: tr.slice(2).trim() });
        else if (tr.includes("->") || tr.includes("→") || tr.includes("=>")) blocks.push({ id: `blk-${idx}`, type: "causal_rule", text: tr });
        else blocks.push({ id: `blk-${idx}`, type: "paragraph", text: tr });
      });
      if (inCode && codeBuf.length) {
        idx += 1;
        blocks.push({ id: `blk-${idx}`, type: "code", lang: codeLang, text: codeBuf.join("\n") });
      }
      return blocks.length ? blocks : [{ id: "blk-1", type: "paragraph", text: "" }];
    }

    function docBlocksToMd(blocks) {
      return (blocks || []).map((b) => {
        const t = String(b.text || "").trim();
        switch (b.type) {
          case "heading1": return `# ${t}`;
          case "heading2": return `## ${t}`;
          case "heading3": return `### ${t}`;
          case "bullet": return `- ${t}`;
          case "todo": return `- [${b.checked ? "x" : " "}] ${t}`;
          case "callout": return `> ${t}`;
          case "code": return `\`\`\`${b.lang || "yaml"}\n${t}\n\`\`\``;
          case "divider": return "---";
          default: return t;
        }
      }).filter(Boolean).join("\n");
    }

    function docLocalDistillFallback(doc) {
      const md = doc.markdown || (doc.chunks || []).map((c) => `${c.loc || ""}\n${c.text || ""}`).join("\n");
      const entitiesMap = new Map();
      const edges = [];
      const canon = (raw) => {
        const s = String(raw || "").trim().replace(/^[@#\[\-\*>]+|[\].,;:]+$/g, "").trim();
        const low = s.toLowerCase();
        if (low.includes("aks") && (low.includes("cpu") || low.includes("포화"))) return "aks_cpu_saturation";
        if (low.includes("hpa") || (low.includes("노드") && low.includes("확장"))) return "aks_node_autoscale";
        if (low.includes("풀") || low.includes("pool")) return low.includes("증설") ? "pg_pool_expansion" : "pg_pool_saturation";
        if (low.includes("5xx") || low.includes("장애") || low.includes("outage")) return "service_outage_5xx";
        if (low.includes("p99") || low.includes("지연")) return "api_p99_latency";
        if (low.includes("waf") || low.includes("방화벽")) return "waf_network_guard";
        if (low.includes("롤백") || low.includes("rollback")) return "verified_rollback";
        return low.replace(/[^a-z0-9가-힣]+/g, "_").replace(/^_|_$/g, "").slice(0, 40);
      };
      const addEnt = (lbl) => {
        const id = canon(lbl);
        if (!id) return "";
        if (!entitiesMap.has(id)) {
          const low = lbl.toLowerCase();
          const kind = low.includes("rule") ? "Rule"
            : (low.includes("waf") || low.includes("롤백") || low.includes("가드")) ? "Guard"
            : (low.includes("확장") || low.includes("증설") || low.includes("hpa")) ? "Action"
            : (low.includes("포화") || low.includes("5xx") || low.includes("지연") || low.includes("장애")) ? "Symptom"
            : "Concept";
          entitiesMap.set(id, { id, label: lbl.trim().slice(0, 60), kind, evidence_loc: "§ 1" });
        }
        return id;
      };
      md.split(/\r?\n/).forEach((line) => {
        const norm = line.replace(/=>/g, "→").replace(/->/g, "→").trim();
        if (!norm.includes("→")) return;
        const [mainPart, unlessRaw] = norm.includes("unless ")
          ? norm.split("unless ")
          : (norm.includes("단, ") ? norm.split("단, ") : [norm, ""]);
        const inhs = unlessRaw ? unlessRaw.split(/[,;|]/).map((s) => addEnt(s.replace(/제외|차단/g, ""))).filter(Boolean) : [];
        const parts = mainPart.split("→").map((s) => s.trim()).filter(Boolean);
        for (let i = 0; i + 1 < parts.length; i += 1) {
          const f = addEnt(parts[i]);
          const t = addEnt(parts[i + 1]);
          if (f && t && f !== t) {
            const isMit = /완화|차단|방지|복구|확장|증설|mitigat|prevent|block/i.test(`${parts[i]} ${parts[i + 1]}`);
            edges.push({
              from: f,
              to: t,
              relation: isMit ? "mitigates" : "causes",
              weight: isMit ? -0.75 : 0.8,
              unless_inhibitors: inhs,
              evidence_quote: norm.slice(0, 180),
              evidence_loc: "§ 1"
            });
          }
        }
      });
      return {
        execution_authority: false,
        dag_acyclic: true,
        entity_count: entitiesMap.size,
        causal_edge_count: edges.length,
        entities: Array.from(entitiesMap.values()),
        causal_edges: edges
      };
    }

    function docGetDistillation(doc) {
      if (doc && doc.distillation && (Array.isArray(doc.distillation.entities) || Array.isArray(doc.distillation.causal_edges))) {
        return doc.distillation;
      }
      return docLocalDistillFallback(doc || {});
    }

    function docShowInlineConfirm(title, desc, confirmLabel, onConfirm) {
      const box = document.getElementById("docPrevInlineConfirm");
      if (!box) return;
      box.setAttribute("role", "alertdialog");
      box.setAttribute("aria-live", "polite");
      clearEl(box);
      box.appendChild(mkEl("strong", { style: "font-size:13px" }, title));
      box.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, desc));
      const row = mkEl("div", { className: "toolbar-inline", style: "gap:6px;margin-top:4px" });
      const okBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", "data-action-surface": "none", "data-action-risk": "write" }, confirmLabel);
      const cancelBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" }, docT("취소", "Cancel"));
      const dismiss = () => {
        box.hidden = true;
        clearEl(box);
      };
      okBtn.addEventListener("click", async () => {
        okBtn.disabled = true;
        try {
          await onConfirm();
        } finally {
          dismiss();
        }
      });
      cancelBtn.addEventListener("click", dismiss);
      box.onkeydown = (ev) => {
        if (ev.key === "Escape") {
          ev.preventDefault();
          dismiss();
        }
      };
      row.appendChild(okBtn);
      row.appendChild(cancelBtn);
      box.appendChild(row);
      box.hidden = false;
      cancelBtn.focus();
    }

    function docHideInlineConfirm() {
      const box = document.getElementById("docPrevInlineConfirm");
      if (box) {
        box.hidden = true;
        clearEl(box);
      }
    }

    /* ── Inspector Tab Switching ── */
    function switchDocInspectorTab(tabKey) {
      document.querySelectorAll("#docInspTabs [data-doc-insp-tab]").forEach((btn) => {
        const on = btn.getAttribute("data-doc-insp-tab") === tabKey;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", on ? "true" : "false");
      });
      document.querySelectorAll("[data-doc-insp-pane]").forEach((pane) => {
        pane.hidden = pane.getAttribute("data-doc-insp-pane") !== tabKey;
      });
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "documents") {
        window.FdaiUrlState.set({ doc_tab: tabKey === "preview" ? null : tabKey });
      }
    }

    document.getElementById("docInspTabs")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-doc-insp-tab]");
      if (!btn) return;
      switchDocInspectorTab(btn.getAttribute("data-doc-insp-tab") || "preview");
    });
    document.getElementById("docInspTabs")?.addEventListener("keydown", (e) => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
      const tabs = Array.from(document.querySelectorAll("#docInspTabs [data-doc-insp-tab]"));
      if (!tabs.length) return;
      const curIdx = tabs.findIndex((t) => t === document.activeElement || t.classList.contains("is-active"));
      let nextIdx = curIdx >= 0 ? curIdx : 0;
      if (e.key === "ArrowRight") nextIdx = (nextIdx + 1) % tabs.length;
      else if (e.key === "ArrowLeft") nextIdx = (nextIdx - 1 + tabs.length) % tabs.length;
      else if (e.key === "Home") nextIdx = 0;
      else if (e.key === "End") nextIdx = tabs.length - 1;
      e.preventDefault();
      const target = tabs[nextIdx];
      target.focus();
      switchDocInspectorTab(target.getAttribute("data-doc-insp-tab") || "preview");
    });

    /* ── Tab 2: Versions & Side-by-Side / Unified Diff ── */
    function renderDocDiffBetween(baseVerObj, headVerObj) {
      const viewer = document.getElementById("docDiffViewer");
      if (!viewer) return;
      clearEl(viewer);
      if (!baseVerObj || !headVerObj) {
        viewer.appendChild(mkEl("div", { className: "cell-muted" }, docT("비교할 두 버전이 없습니다.", "No two versions available to compare.")));
        return;
      }
      const baseLines = String(baseVerObj.markdown || "").split(/\r?\n/);
      const headLines = String(headVerObj.markdown || "").split(/\r?\n/);
      const baseSet = new Set(baseLines.map((l) => l.trim()).filter(Boolean));
      const headSet = new Set(headLines.map((l) => l.trim()).filter(Boolean));
      let changes = 0;
      baseLines.forEach((l) => {
        const t = l.trim();
        if (t && !headSet.has(t)) {
          changes += 1;
          viewer.appendChild(mkEl("div", { className: "gov-doc-diff-line is-del" }, `- ${t}`));
        }
      });
      headLines.forEach((l) => {
        const t = l.trim();
        if (t && !baseSet.has(t)) {
          changes += 1;
          viewer.appendChild(mkEl("div", { className: "gov-doc-diff-line is-add" }, `+ ${t}`));
        }
      });
      if (changes === 0) {
        viewer.appendChild(mkEl("div", { className: "cell-muted" }, docT("선택한 두 버전 간 본문 변경 사항이 없습니다.", "No text differences between selected versions.")));
      }
    }

    function renderDocVersionsTab(doc) {
      const listEl = document.getElementById("docVersionList");
      const baseSel = document.getElementById("docDiffBaseSel");
      const headSel = document.getElementById("docDiffHeadSel");
      if (!listEl) return;
      clearEl(listEl);
      if (baseSel) clearEl(baseSel);
      if (headSel) clearEl(headSel);

      const versions = Array.isArray(doc?.versions) ? doc.versions : [];
      if (!versions.length) {
        listEl.appendChild(mkEl("div", { className: "cell-muted", style: "font-size:12px" },
          doc?.origin === "user"
            ? docT("기록된 버전이 없습니다.", "No versions yet.")
            : docT("기본 제공 문서라 바뀐 기록이 없습니다. '복제해 편집'으로 사본을 만들면 그때부터 버전이 쌓입니다.", "This built-in document has no change history. Use 'Copy and edit' to make a copy, and versions are kept from then on.")
        ));
        renderDocDiffBetween(null, null);
        return;
      }

      const ordered = versions.slice().reverse();
      ordered.forEach((v) => {
        const isCurrent = Number(v.version) === Number(doc.currentVersion || versions.length);
        const card = mkEl("div", { className: "gov-doc-lineage-card" });
        const top = mkEl("div", { style: "display:flex;justify-content:space-between;align-items:center;gap:6px;flex-wrap:wrap" });
        const left = mkEl("div", { style: "display:flex;align-items:center;gap:6px" });
        left.appendChild(mkEl("strong", { className: "cell-mono" }, `v${v.version}`));
        left.appendChild(mkEl("span", { className: `cs-badge ${isCurrent ? "tone-live" : "tone-neutral"}` },
          isCurrent ? docT("지금 버전", "Current") : docT("이전 버전", "Older")
        ));
        top.appendChild(left);
        if (!isCurrent && doc.origin === "user" && !doc.fromRepo) {
          const revBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "modal", "data-action-risk": "write" }, docT("이 버전으로 되돌리기", "Restore this version"));
          revBtn.addEventListener("click", () => {
            docShowInlineConfirm(
              docT(`v${v.version} 내용으로 되돌릴까요?`, `Restore version ${v.version}?`),
              docT("기존 기록은 그대로 두고 이전 내용을 새 버전으로 추가합니다. 관계도 다시 찾습니다.", "Keeps the existing history, adds the older content as a new version, and extracts the concept relationships again."),
              docT("되돌리기", "Restore"),
              async () => {
                await revertUserDocVersion(doc.id, Number(v.version));
              }
            );
          });
          top.appendChild(revBtn);
        }
        card.appendChild(top);
        card.appendChild(mkEl("div", { style: "font-size:13px" }, String(v.commit_message || "-")));
        const metaParts = [
          v.author || docT("운영자", "Operator"),
          v.created_at ? window.fdaiTime.exact(v.created_at) : "",
          v.source_filename ? docT(`파일 ${v.source_filename}`, `file ${v.source_filename}`) : ""
        ].filter(Boolean);
        card.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, metaParts.join(" · ")));
        listEl.appendChild(card);

        if (baseSel) baseSel.appendChild(mkEl("option", { value: String(v.version) }, `v${v.version} · ${String(v.commit_message || "").slice(0, 22)}`));
        if (headSel) headSel.appendChild(mkEl("option", { value: String(v.version) }, `v${v.version} · ${String(v.commit_message || "").slice(0, 22)}`));
      });

      if (baseSel && headSel && ordered.length >= 1) {
        headSel.value = String(ordered[0].version);
        baseSel.value = String(ordered.length >= 2 ? ordered[1].version : ordered[0].version);
        const updateDiff = () => {
          const bv = versions.find((x) => String(x.version) === baseSel.value);
          const hv = versions.find((x) => String(x.version) === headSel.value);
          renderDocDiffBetween(bv, hv);
        };
        baseSel.onchange = updateDiff;
        headSel.onchange = updateDiff;
        updateDiff();
      }
    }

    /* ── Tab 3: causes and effects found in the text ── */
    const DOC_CONCEPT_KINDS = {
      Symptom: ["증상", "Symptom"], Guard: ["예방 조건", "Guard"], Action: ["조치", "Action"], Resource: ["리소스", "Resource"], Cause: ["원인", "Cause"], Condition: ["조건", "Condition"], Rule: ["규칙", "Rule"], Metric: ["지표", "Metric"],
    };
    const docConceptKind = (kind) => docT(...(DOC_CONCEPT_KINDS[kind] || ["개념", "Concept"]));
    function renderDocOntologyTab(doc) {
      const sumEl = document.getElementById("docOntoDistillSummary");
      const dagWrap = document.getElementById("docOntoDagWrap");
      const entWrap = document.getElementById("docOntoEntityChips");
      const edgeList = document.getElementById("docOntoEdgeList");
      if (!dagWrap || !entWrap || !edgeList) return;

      const dist = docGetDistillation(doc);
      const entities = Array.isArray(dist.entities) ? dist.entities : [];
      const edges = Array.isArray(dist.causal_edges) ? dist.causal_edges : [];

      if (sumEl) {
        sumEl.textContent = !entities.length ? "" : docT(
          `개념 ${entities.length}개, 원인과 결과 관계 ${edges.length}건을 찾았습니다.${dist.dag_acyclic !== false ? "" : " 서로 맞물려 도는 관계는 제외했습니다."}`,
          `Found ${entities.length} concepts and ${edges.length} cause-and-effect relationships.${dist.dag_acyclic !== false ? "" : " Circular relationships were left out."}`
        );
      }

      clearEl(entWrap);
      entities.forEach((e) => {
        entWrap.appendChild(mkEl("span", { className: "cs-badge tone-neutral" }, `${docConceptKind(e.kind)} ${e.label || e.id}`));
      });

      clearEl(dagWrap);
      if (!entities.length) {
        dagWrap.appendChild(mkEl("div", { className: "cell-muted", style: "padding:16px;font-size:12px" },
          docT("이 문서에서 찾은 관계가 아직 없습니다. 문서에 '원인 -> 결과' 형식의 문장을 추가하면 여기에 그림으로 보입니다.", "No relationships were found in this document yet. Add a sentence in the form 'cause -> effect' and it is drawn here.")
        ));
      } else {
        // Compute simple topological layers for clean left-to-right DAG SVG
        const indeg = new Map();
        const adj = new Map();
        entities.forEach((e) => { indeg.set(e.id, 0); adj.set(e.id, []); });
        edges.forEach((ed) => {
          if (adj.has(ed.from) && indeg.has(ed.to)) {
            adj.get(ed.from).push(ed.to);
            indeg.set(ed.to, (indeg.get(ed.to) || 0) + 1);
          }
        });
        const layerOf = new Map();
        const queue = [];
        indeg.forEach((d, id) => { if (d === 0) { layerOf.set(id, 0); queue.push(id); } });
        while (queue.length) {
          const cur = queue.shift();
          const curL = layerOf.get(cur) || 0;
          (adj.get(cur) || []).forEach((nxt) => {
            layerOf.set(nxt, Math.max(layerOf.get(nxt) || 0, curL + 1));
            const nd = (indeg.get(nxt) || 1) - 1;
            indeg.set(nxt, nd);
            if (nd === 0) queue.push(nxt);
          });
        }
        const layers = new Map();
        entities.forEach((e) => {
          const l = layerOf.get(e.id) || 0;
          if (!layers.has(l)) layers.set(l, []);
          layers.get(l).push(e);
        });
        const maxLayer = Math.max(0, ...Array.from(layers.keys()));
        const maxRows = Math.max(1, ...Array.from(layers.values()).map((a) => a.length));
        const colW = 200;
        const rowH = 54;
        const svgW = Math.max(360, (maxLayer + 1) * colW + 24);
        const svgH = Math.max(170, maxRows * rowH + 34);
        const svg = mkSvgEl("svg", { width: String(svgW), height: String(svgH), viewBox: `0 0 ${svgW} ${svgH}`, role: "img", "aria-label": docT("문서에서 찾은 원인과 결과 그림", "Causes and effects found in the document") });

        const defs = mkSvgEl("defs");
        const mkMarker = (id, color) => {
          const m = mkSvgEl("marker", { id, markerWidth: "8", markerHeight: "8", refX: "7", refY: "3.5", orient: "auto" });
          m.appendChild(mkSvgEl("polygon", { points: "0 0, 8 3.5, 0 7", fill: color }));
          return m;
        };
        defs.appendChild(mkMarker("docArrowPos", "var(--cs-text-soft, #475569)"));
        defs.appendChild(mkMarker("docArrowNeg", "var(--sig-live, #0f766e)"));
        svg.appendChild(defs);

        const pos = new Map();
        layers.forEach((arr, l) => {
          arr.forEach((e, idx) => {
            pos.set(e.id, { x: 16 + l * colW, y: 18 + idx * rowH, w: 136, h: 36 });
          });
        });

        edges.forEach((ed) => {
          const a = pos.get(ed.from);
          const b = pos.get(ed.to);
          if (!a || !b) return;
          const isNeg = Number(ed.weight || 0) < 0;
          const x1 = a.x + a.w;
          const y1 = a.y + a.h / 2;
          const x2 = b.x;
          const y2 = b.y + b.h / 2;
          const mx = (x1 + x2) / 2;
          svg.appendChild(mkSvgEl("path", {
            d: `M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`,
            fill: "none",
            stroke: isNeg ? "var(--sig-live, #0f766e)" : "var(--cs-text-soft, #475569)",
            "stroke-width": "1.6",
            "stroke-dasharray": (ed.unless_inhibitors && ed.unless_inhibitors.length) ? "4 3" : "",
            "marker-end": isNeg ? "url(#docArrowNeg)" : "url(#docArrowPos)"
          }));
          const lbl = isNeg ? docT("줄임", "reduces") : docT("일으킴", "causes");
          svg.appendChild(mkSvgEl("text", {
            x: String(mx),
            y: String((y1 + y2) / 2 - 4),
            "text-anchor": "middle",
            "font-size": "12",
            fill: "var(--cs-text-soft, #475569)"
          }, lbl));
        });

        entities.forEach((e) => {
          const p = pos.get(e.id);
          if (!p) return;
          const g = mkSvgEl("g");
          g.appendChild(mkSvgEl("rect", {
            x: String(p.x),
            y: String(p.y),
            width: String(p.w),
            height: String(p.h),
            rx: "8",
            fill: "var(--cs-surface, #ffffff)",
            stroke: "var(--cs-border-strong, #cbd5e1)",
            "stroke-width": "1.2"
          }));
          const dotColor = e.kind === "Symptom" ? "var(--sig-sec, #dc2626)"
            : e.kind === "Guard" || e.kind === "Action" ? "var(--sig-live, #0f766e)"
            : "var(--cs-text-muted, #64748b)";
          g.appendChild(mkSvgEl("circle", { cx: String(p.x + 12), cy: String(p.y + 18), r: "4", fill: dotColor }));
          const shortLbl = String(e.label || e.id).slice(0, 15);
          g.appendChild(mkSvgEl("text", {
            x: String(p.x + 22),
            y: String(p.y + 22),
            "font-size": "12",
            fill: "var(--cs-text, #0f172a)"
          }, shortLbl));
          svg.appendChild(g);
        });
        dagWrap.appendChild(svg);
      }

      clearEl(edgeList);
      if (!edges.length) {
        edgeList.appendChild(mkEl("div", { className: "cell-muted", style: "font-size:12px" }, docT("근거 문장이 없습니다.", "No supporting sentences.")));
      } else {
        const labels = new Map(entities.map((e) => [e.id, e.label || e.id]));
        const nameOf = (id) => labels.get(id) || id;
        edges.forEach((ed) => {
          const card = mkEl("div", { className: "gov-chunk-box" });
          const inhTxt = (ed.unless_inhibitors && ed.unless_inhibitors.length)
            ? docT(` (단, ${ed.unless_inhibitors.map(nameOf).join(", ")}이면 제외)`, ` (except when ${ed.unless_inhibitors.map(nameOf).join(", ")})`)
            : "";
          card.appendChild(mkEl("span", { className: "gov-chunk-loc" },
            `${nameOf(ed.from)} → ${nameOf(ed.to)}${inhTxt}`
          ));
          card.appendChild(document.createTextNode(String(ed.evidence_quote || "")));
          edgeList.appendChild(card);
        });
      }
    }

    /* ── Tab 4: what a changed cause would do ── */
    function collectCausalGraphForScope(scope, doc) {
      const nodes = new Map();
      const inhibitors = new Set();
      const ingest = (d) => {
        const dist = docGetDistillation(d);
        (dist.entities || []).forEach((e) => {
          if (e && e.id && !nodes.has(e.id)) nodes.set(e.id, e.label || e.id);
        });
        (dist.causal_edges || []).forEach((ed) => {
          (ed.unless_inhibitors || []).forEach((inh) => inhibitors.add(inh));
        });
      };
      if (scope === "all_active") {
        DOCS.filter((d) => d.origin === "user" && d.active !== false).forEach(ingest);
      } else if (doc) {
        ingest(doc);
      }
      return { nodes, inhibitors: Array.from(inhibitors) };
    }

    function renderDocCausalControls(doc) {
      const scopeSel = document.getElementById("docCausalScopeSel");
      const tSel = document.getElementById("docCausalTreatmentSel");
      const ySel = document.getElementById("docCausalOutcomeSel");
      const inhBox = document.getElementById("docCausalInhibitorsBox");
      if (!scopeSel || !tSel || !ySel || !inhBox) return;

      const scope = scopeSel.value || "doc";
      const { nodes, inhibitors } = collectCausalGraphForScope(scope, doc);
      clearEl(tSel);
      clearEl(ySel);
      clearEl(inhBox);

      const entries = Array.from(nodes.entries());
      if (!entries.length) {
        tSel.appendChild(mkEl("option", { value: "" }, docT("고를 항목 없음", "Nothing to choose")));
        ySel.appendChild(mkEl("option", { value: "" }, docT("고를 항목 없음", "Nothing to choose")));
        return;
      }
      entries.forEach(([id, lbl]) => {
        tSel.appendChild(mkEl("option", { value: id }, lbl));
        ySel.appendChild(mkEl("option", { value: id }, lbl));
      });
      if (entries.length >= 2) {
        tSel.value = entries[0][0];
        ySel.value = entries[entries.length - 1][0];
      }

      if (inhibitors.length) {
        inhBox.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" },
          docT("결과를 막는 조건", "Conditions that prevent the effect")
        ));
        inhibitors.forEach((inh) => {
          const row = mkEl("label", { style: "display:flex;justify-content:space-between;align-items:center;gap:6px;font-size:12px" });
          row.appendChild(mkEl("span", {}, nodes.get(inh) || inh));
          const sel = mkEl("select", { className: "cs-select", "data-causal-inhibitor": inh, style: "height:28px;min-height:28px;font-size:12px;width:130px" });
          sel.appendChild(mkEl("option", { value: "false" }, docT("해당 없음", "Does not apply")));
          sel.appendChild(mkEl("option", { value: "true" }, docT("적용 중", "Applies")));
          sel.appendChild(mkEl("option", { value: "unknown" }, docT("확인 안 됨", "Unknown")));
          row.appendChild(sel);
          inhBox.appendChild(row);
        });
      }
    }

    async function runDocCausalInference() {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      const scope = document.getElementById("docCausalScopeSel")?.value || "doc";
      const treatment = document.getElementById("docCausalTreatmentSel")?.value || "";
      const outcome = document.getElementById("docCausalOutcomeSel")?.value || "";
      const doVal = Number(document.getElementById("docCausalDoSlider")?.value || 1);
      const resBody = document.getElementById("docCausalResultBody");
      if (!resBody) return;
      if (!treatment || !outcome) {
        clearEl(resBody);
        resBody.appendChild(mkEl("div", { className: "cell-muted" }, docT("분석하려면 원인과 결과를 모두 골라야 합니다.", "Choose both a cause and an effect to run the analysis.")));
        return;
      }

      const activeInhibitors = {};
      document.querySelectorAll("#docCausalInhibitorsBox [data-causal-inhibitor]").forEach((sel) => {
        const k = sel.getAttribute("data-causal-inhibitor");
        if (!k) return;
        activeInhibitors[k] = sel.value === "true" ? true : (sel.value === "false" ? false : null);
      });

      const payload = {
        scope,
        doc_id: doc?.id || null,
        treatment,
        outcome,
        do_value: doVal,
        observed: { [treatment]: 0.0, [outcome]: 0.25 },
        active_inhibitors: activeInhibitors
      };
      if (!doc || doc.origin !== "user") {
        payload.inline_distillation = docGetDistillation(doc);
      }

      clearEl(resBody);
      resBody.appendChild(mkEl("div", { className: "cell-muted" }, docT("계산하는 중입니다.", "Calculating.")));

      const runBtn = document.getElementById("docCausalRunBtn");
      if (runBtn) runBtn.disabled = true;
      const seq = ++docCausalSeq;
      try {
        const resp = await docPostJson("/api/v1/governance/documents/causal-infer", payload, "");
        if (seq !== docCausalSeq) return;
        const jsonResp = await resp.json().catch(() => ({}));
        if (seq !== docCausalSeq) return;
        if (!resp.ok || !jsonResp.data) {
          const msg = jsonResp?.error?.message || jsonResp?.error || docT("분석을 실행하지 못했습니다.", "The analysis could not run.");
          clearEl(resBody);
          resBody.appendChild(mkEl("div", { style: "color:var(--sig-sec)" }, String(msg)));
          return;
        }
        const d = jsonResp.data;
        const nodeNames = collectCausalGraphForScope(scope, doc).nodes;
        const nodeLabel = (id) => nodeNames.get(id) || id;
        const r1 = d.rung1_association || {};
        const r2 = d.rung2_intervention || {};
        const r3 = d.rung3_counterfactual || {};
        clearEl(resBody);
        const wrap = mkEl("div", { style: "display:grid;gap:8px" });

        // The paths
        const pCard = mkEl("div", { className: "gov-doc-lineage-card" });
        pCard.appendChild(mkEl("strong", {}, docT("원인에서 결과로 이어지는 경로", "Paths from cause to effect")));
        const paths = Array.isArray(r1.causal_paths) ? r1.causal_paths : [];
        if (paths.length) {
          paths.forEach((p) => pCard.appendChild(mkEl("div", { className: "cell-mono", style: "font-size:12px" }, p.map((id) => nodeLabel(id)).join(" → "))));
        } else {
          pCard.appendChild(mkEl("div", { className: "cell-muted" }, docT("원인에서 결과로 이어지는 경로가 없습니다.", "No path leads from the cause to the effect.")));
        }
        wrap.appendChild(pCard);

        // The effect of the change
        const iCard = mkEl("div", { className: "gov-doc-lineage-card" });
        iCard.appendChild(mkEl("strong", {}, docT(`'${nodeLabel(r2.do_target)}' 값을 ${r2.do_value}(으)로 바꾸면`, `If '${nodeLabel(r2.do_target)}' is set to ${r2.do_value}`)));
        const bset = (r2.backdoor_adjustment_set || []).map((id) => nodeLabel(id)).join(", ") || docT("없음", "None");
        iCard.appendChild(mkEl("div", { className: "cell-muted", style: "font-size:12px" },
          docT(
            `함께 영향을 주는 다른 원인: ${bset} · 막힌 관계 ${r2.inhibited_edges ?? 0}건 · 확인 안 된 관계 ${r2.uncertain_edges ?? 0}건`,
            `Other causes involved: ${bset} · Blocked relationships: ${r2.inhibited_edges ?? 0} · Unconfirmed relationships: ${r2.uncertain_edges ?? 0}`
          )
        ));
        (r2.post_intervention_effects || []).forEach((eff) => {
          const row = mkEl("div", { className: "gov-doc-causal-metric" });
          row.appendChild(mkEl("span", {}, `${eff.label || eff.node_id}`));
          row.appendChild(mkEl("strong", { className: "cell-mono" }, `${Number(eff.value) >= 0 ? "+" : ""}${Number(eff.value).toFixed(3)}`));
          iCard.appendChild(row);
        });
        wrap.appendChild(iCard);

        // Compared with no change
        const cCard = mkEl("div", { className: "gov-doc-lineage-card" });
        cCard.appendChild(mkEl("strong", {}, docT("바꾸지 않았을 때와 비교", "Compared with no change")));
        const mkRow = (k, v) => {
          const r = mkEl("div", { className: "gov-doc-causal-metric" });
          r.appendChild(mkEl("span", {}, k));
          r.appendChild(mkEl("strong", { className: "cell-mono" }, v));
          return r;
        };
        cCard.appendChild(mkRow(docT("지금 결과", "Current outcome"), String(r3.factual_outcome ?? 0)));
        cCard.appendChild(mkRow(docT("바꿨을 때 예상 결과", "Expected outcome after the change"), String(r3.counterfactual_outcome ?? 0)));
        cCard.appendChild(mkRow(docT("차이", "Difference"), `${Number(r3.individual_treatment_effect || 0) >= 0 ? "+" : ""}${Number(r3.individual_treatment_effect || 0).toFixed(3)}`));
        cCard.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" },
          docT("계산만 하며 실제 리소스는 바꾸지 않습니다.", "This is a calculation only. It does not change any resource.")
        ));
        wrap.appendChild(cCard);

        resBody.appendChild(wrap);
      } catch (_err) {
        clearEl(resBody);
        resBody.appendChild(mkEl("div", { style: "color:var(--sig-sec)" }, docT("네트워크 오류로 분석을 실행하지 못했습니다.", "The analysis could not run because of a network error.")));
      } finally {
        if (runBtn && seq === docCausalSeq) runBtn.disabled = false;
      }
    }

    /* ── Notion / Microsoft Loop Block Studio Editor ── */
    function closeDocSlashMenu() {
      const menu = document.getElementById("govDocSlashMenu");
      if (menu) menu.hidden = true;
      docEditorState.slashIdx = -1;
      docEditorState.slashQuery = "";
    }

    function openDocSlashMenu(blockIdx, query) {
      const menu = document.getElementById("govDocSlashMenu");
      if (!menu) return;
      docEditorState.slashIdx = blockIdx;
      docEditorState.slashQuery = String(query || "").toLowerCase();
      const filtered = DOC_BLOCK_TYPES.filter((bt) =>
        !docEditorState.slashQuery
        || bt.key.includes(docEditorState.slashQuery)
        || bt.label.toLowerCase().includes(docEditorState.slashQuery)
        || bt.hint.includes(docEditorState.slashQuery)
      );
      if (!filtered.length) {
        closeDocSlashMenu();
        return;
      }
      docEditorState.slashSelected = Math.min(docEditorState.slashSelected, filtered.length - 1);
      if (docEditorState.slashSelected < 0) docEditorState.slashSelected = 0;
      clearEl(menu);
      filtered.forEach((bt, idx) => {
        const item = mkEl("button", {
          type: "button",
          role: "option",
          className: `gov-doc-slash-item${idx === docEditorState.slashSelected ? " is-active" : ""}`
        });
        item.appendChild(mkEl("span", {}, bt.label));
        item.appendChild(mkEl("span", { className: "cell-mono cell-muted", style: "font-size:12px" }, bt.hint));
        item.addEventListener("click", () => {
          const blk = docEditorState.blocks[blockIdx];
          if (blk) {
            blk.type = bt.key;
            blk.text = String(blk.text || "").replace(/\/[a-z0-9가-힣_-]*$/i, "").trim();
          }
          closeDocSlashMenu();
          renderDocBlockList(blockIdx);
        });
        menu.appendChild(item);
      });
      menu.hidden = false;
    }

    function renderDocBlockList(focusIdx) {
      const container = document.getElementById("govDocBlockList");
      if (!container) return;
      clearEl(container);
      if (!docEditorState.blocks.length) {
        docEditorState.blocks.push({ id: "blk-1", type: "paragraph", text: "" });
      }
      docEditorState.blocks.forEach((blk, idx) => {
        const row = mkEl("div", { className: "gov-doc-block-row", draggable: "true", "data-blk-idx": String(idx) });
        row.addEventListener("dragstart", () => {
          docEditorState.dragSrcIdx = idx;
          row.classList.add("is-dragging");
        });
        row.addEventListener("dragend", () => {
          row.classList.remove("is-dragging");
          docEditorState.dragSrcIdx = -1;
        });
        row.addEventListener("dragover", (ev) => ev.preventDefault());
        row.addEventListener("drop", (ev) => {
          ev.preventDefault();
          const from = docEditorState.dragSrcIdx;
          if (from >= 0 && from !== idx) {
            const [moved] = docEditorState.blocks.splice(from, 1);
            docEditorState.blocks.splice(idx, 0, moved);
            renderDocBlockList(idx);
          }
        });

        const handle = mkEl("button", { type: "button", className: "gov-doc-block-handle", title: docT("드래그하여 블록 순서 변경", "Drag to reorder block"), "aria-label": docT("블록 순서 이동", "Move block") }, "⋮⋮");
        row.appendChild(handle);

        const typeSel = mkEl("select", { className: "cs-select gov-doc-block-type", "aria-label": docT("블록 유형", "Block type") });
        DOC_BLOCK_TYPES.forEach((bt) => {
          const opt = mkEl("option", { value: bt.key }, bt.label);
          if (bt.key === blk.type) opt.selected = true;
          typeSel.appendChild(opt);
        });
        typeSel.addEventListener("change", () => {
          blk.type = typeSel.value;
          renderDocBlockList(idx);
        });
        row.appendChild(typeSel);

        const contentWrap = mkEl("div", { style: "display:flex;align-items:flex-start;gap:6px;min-width:0" });
        if (blk.type === "todo") {
          const chk = mkEl("input", { type: "checkbox", style: "margin-top:8px", "aria-label": docT("할 일 완료 여부", "Toggle task completion") });
          chk.checked = Boolean(blk.checked);
          chk.addEventListener("change", () => { blk.checked = chk.checked; });
          contentWrap.appendChild(chk);
        }
        if (blk.type === "divider") {
          contentWrap.appendChild(mkEl("hr", { style: "width:100%;border:none;border-top:1px solid var(--cs-border-strong);margin:14px 0" }));
        } else {
          const ph = blk.type === "causal_rule"
            ? docT("예: @데이터베이스 연결 풀 포화 -> p99 지연 급증 unless 연결 풀 증설", "e.g. @database pool saturation -> p99 latency spike unless pool expansion")
            : docT("내용 입력 ('/'로 블록 전환, '@'로 리소스 멘션)", "Type content ('/' for blocks, '@' to mention resources)");
          const ta = mkEl("textarea", {
            className: "gov-doc-block-input",
            "data-kind": blk.type,
            rows: blk.type === "code" ? "4" : "1",
            placeholder: ph,
            "aria-label": docT(`${idx + 1}번째 블록 내용`, `Text of block ${idx + 1}`)
          });
          ta.value = String(blk.text || "");
          ta.addEventListener("input", () => {
            blk.text = ta.value;
            const m = ta.value.match(/(?:^|\s)\/([a-z0-9가-힣_-]*)$/i);
            if (m) openDocSlashMenu(idx, m[1]);
            else if (docEditorState.slashIdx === idx) closeDocSlashMenu();
          });
          ta.addEventListener("keydown", (ev) => {
            const slashMenu = document.getElementById("govDocSlashMenu");
            const slashOpen = docEditorState.slashIdx === idx && slashMenu && !slashMenu.hidden;
            if (slashOpen && (ev.key === "ArrowDown" || ev.key === "ArrowUp")) {
              ev.preventDefault();
              const opts = slashMenu.querySelectorAll(".gov-doc-slash-item");
              if (opts.length) {
                docEditorState.slashSelected = ev.key === "ArrowDown"
                  ? (docEditorState.slashSelected + 1) % opts.length
                  : (docEditorState.slashSelected - 1 + opts.length) % opts.length;
                opts.forEach((el, oi) => el.classList.toggle("is-active", oi === docEditorState.slashSelected));
              }
              return;
            }
            if (slashOpen && ev.key === "Enter" && !ev.shiftKey) {
              const activeOpt = slashMenu.querySelectorAll(".gov-doc-slash-item")[docEditorState.slashSelected];
              if (activeOpt) {
                ev.preventDefault();
                activeOpt.click();
                return;
              }
            }
            if (ev.key === "Escape" && docEditorState.slashIdx === idx) {
              closeDocSlashMenu();
              return;
            }
            if (ev.key === "Enter" && !ev.shiftKey && blk.type !== "code") {
              ev.preventDefault();
              closeDocSlashMenu();
              docEditorState.blocks.splice(idx + 1, 0, {
                id: `blk-${Date.now()}-${idx}`,
                type: blk.type === "bullet" || blk.type === "todo" ? blk.type : "paragraph",
                text: ""
              });
              renderDocBlockList(idx + 1);
            } else if (ev.key === "Backspace" && !ta.value && docEditorState.blocks.length > 1) {
              ev.preventDefault();
              docEditorState.blocks.splice(idx, 1);
              renderDocBlockList(Math.max(0, idx - 1));
            }
          });
          contentWrap.appendChild(ta);
        }
        row.appendChild(contentWrap);

        const acts = mkEl("div", { className: "gov-doc-block-actions" });
        const upBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", title: docT("위로 이동", "Move up") }, "↑");
        upBtn.disabled = idx === 0;
        upBtn.addEventListener("click", () => {
          if (idx > 0) {
            const [m] = docEditorState.blocks.splice(idx, 1);
            docEditorState.blocks.splice(idx - 1, 0, m);
            renderDocBlockList(idx - 1);
          }
        });
        const delBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", title: docT("블록 삭제", "Delete block") }, "×");
        delBtn.addEventListener("click", () => {
          if (docEditorState.blocks.length > 1) {
            docEditorState.blocks.splice(idx, 1);
          } else {
            docEditorState.blocks[0].text = "";
          }
          renderDocBlockList(Math.max(0, idx - 1));
        });
        acts.appendChild(upBtn);
        acts.appendChild(delBtn);
        row.appendChild(acts);
        container.appendChild(row);
      });

      if (typeof focusIdx === "number" && focusIdx >= 0) {
        const ta = container.querySelector(`[data-blk-idx="${focusIdx}"] textarea`);
        if (ta) ta.focus();
      }
    }

    /** The screen shows one of three: the list, the editor, or the check of an uploaded file. */
    function docShowPane(name) {
      const panes = { list: "govDocListPane", editor: "govDocEditorPane", upload: "govDocUploadLineageBox" };
      Object.entries(panes).forEach(([key, id]) => { const el = document.getElementById(id); if (el) el.hidden = key !== name; });
      const area = document.getElementById("govDocWorkArea");
      if (area) area.hidden = name === "list";
    }

    /** What went wrong, in words a reader can act on. */
    function docFailure(resp, body) {
      if (resp.status === 401) return docT("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.");
      if (resp.status === 403) return docT("문서를 바꿀 권한이 없습니다.", "You are not allowed to change documents.");
      const said = String(body?.error?.message || body?.error || "");
      return (docIsEn() || /[가-힣]/.test(said) ? said : "") || docT("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not saved. Please try again in a moment.");
    }

    /** The draft that the repositories screen made, or null. */
    function docDraft() {
      try {
        const draft = JSON.parse(sessionStorage.getItem(DOC_DRAFT) || "null");
        return draft && typeof draft.markdown === "string" ? draft : null;
      } catch (_err) { return null; }
    }

    function openDocEditor(doc, opts) {
      if (!document.getElementById("govDocEditorPane")) return;
      if (window.FdaiParts?.drawer.isOpen()) {
        // Closing the drawer goes one step back in the history. Open the editor after that step, or it would close again.
        let started = false;
        const start = () => {
          if (started) return;
          started = true;
          openDocEditor(doc, opts);
        };
        window.addEventListener("popstate", () => setTimeout(start, 0), { once: true });
        setTimeout(start, 300);
        window.FdaiParts.drawer.close();
        return;
      }
      docShowPane("editor");

      const isFork = Boolean(opts && opts.fork);
      docEditorState.open = true;
      docEditorState.docId = (!isFork && doc && doc.origin === "user") ? doc.id : null;
      docEditorState.forkedFrom = isFork && doc ? doc.id : null;
      docEditorState.mdMode = false;

      const titleInp = document.getElementById("govDocEditTitle");
      const colSel = document.getElementById("govDocEditCol");
      const badge = document.getElementById("govDocEditorModeBadge");
      const commitInp = document.getElementById("govDocCommitMsg");
      const fb = document.getElementById("govDocEditorFeedback");
      if (fb) fb.textContent = "";
      const note = document.getElementById("govDocDraftNote");
      if (note) note.hidden = !(!doc && opts?.draft);

      if (doc) {
        if (titleInp) titleInp.value = isFork ? `${doc.name} ${docT("(사본)", "(copy)")}` : doc.name;
        if (colSel) colSel.value = doc.collection === "rules" ? "arch-guides" : doc.collection || "sre-runbooks";
        if (badge) badge.textContent = isFork
          ? docT("기본 규칙의 사본", "Copy of a built-in rule")
          : docT(`고치는 중 · 지금 버전 ${doc.version}`, `Editing · current version ${doc.version}`);
        if (commitInp) commitInp.value = isFork ? docT(`'${doc.name}' 규칙에서 복제`, `Copied from the rule '${doc.name}'`) : "";
        const initialBlocks = Array.isArray(doc.blocks) && doc.blocks.length
          ? deepClone(doc.blocks)
          : docLocalMdToBlocks(doc.markdown || (doc.chunks || []).map((c) => `${c.loc ? `## ${c.loc}\n` : ""}${c.text || ""}`).join("\n\n"));
        docEditorState.blocks = initialBlocks;
      } else if (opts?.draft) {
        if (titleInp) titleInp.value = String(opts.draft.title || "");
        if (colSel) colSel.value = "arch-guides";
        if (badge) badge.textContent = docT("저장소에서 만든 초안", "Draft from a repository");
        if (commitInp) commitInp.value = docT("저장소에서 읽은 초안을 확인하고 저장", "Draft from a repository, checked");
        if (note) note.textContent = docT("저장소 파일에 적힌 내용만 옮긴 초안이며 아직 저장하지 않았습니다. 확인하고 비어 있는 내용을 채운 뒤 저장하면 AI 채팅이 지식으로 씁니다.", "This draft holds only what the files of the repository say, and it is not saved yet. Check it, fill in what is missing and save it. The AI chat then uses it as knowledge.");
        docEditorState.blocks = docLocalMdToBlocks(opts.draft.markdown);
      } else {
        if (titleInp) titleInp.value = "";
        if (colSel) colSel.value = ["all", "rules"].includes(activeDocCol) ? "sre-runbooks" : activeDocCol;
        if (badge) badge.textContent = docT("새 운영 문서", "New document");
        if (commitInp) commitInp.value = "";
        // Empty, with an example as the hint: a text that is filled in here would be saved as knowledge.
        docEditorState.blocks = [
          { id: "blk-1", type: "heading1", text: "" },
          { id: "blk-2", type: "paragraph", text: "" },
          { id: "blk-3", type: "causal_rule", text: "" }
        ];
      }

      const blkListEl = document.getElementById("govDocBlockList");
      const mdWrapEl = document.getElementById("govDocMdWrap");
      if (blkListEl) blkListEl.hidden = false;
      if (mdWrapEl) mdWrapEl.hidden = true;
      // A draft is read first, from its title on.
      renderDocBlockList(!doc && opts?.draft ? undefined : 0);
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "documents") {
        window.FdaiUrlState.set({
          doc_mode: doc ? (isFork ? "fork" : "edit") : "new",
          item: doc ? doc.id : (selGetItem() || null)
        }, { push: true });
      }
    }

    function closeDocEditor() {
      docEditorState.open = false;
      try { sessionStorage.removeItem(DOC_DRAFT); } catch (_err) { /* nothing was kept */ }
      closeDocSlashMenu();
      docShowPane("list");
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "documents") {
        window.FdaiUrlState.set({ doc_mode: null, doc_draft: null });
      }
    }

    async function commitDocFromEditor() {
      const title = (document.getElementById("govDocEditTitle")?.value || "").trim();
      const collection = document.getElementById("govDocEditCol")?.value || "sre-runbooks";
      const commitMessage = (document.getElementById("govDocCommitMsg")?.value || "").trim();
      const fb = document.getElementById("govDocEditorFeedback");
      if (!title) {
        if (fb) fb.textContent = docT("문서 제목을 먼저 입력하세요.", "Please enter a document title first.");
        return;
      }
      if (docEditorState.mdMode) {
        const mdVal = document.getElementById("govDocMdTextarea")?.value || "";
        docEditorState.blocks = docLocalMdToBlocks(mdVal);
      }
      const blocks = docEditorState.blocks.filter((b) => b.type === "divider" || String(b.text || "").trim());
      if (!blocks.some((b) => b.type !== "divider")) {
        if (fb) fb.textContent = docT("문서 내용을 입력하세요.", "Please enter the text of the document.");
        return;
      }
      const mdText = docBlocksToMd(blocks);
      const commitBtn = document.getElementById("govDocCommitBtn");
      if (commitBtn) commitBtn.disabled = true;
      if (fb) fb.textContent = docT("저장하는 중입니다.", "Saving.");

      try {
        const resp = await docPostJson("/api/v1/governance/documents", {
          doc_id: docEditorState.docId,
          title,
          collection,
          blocks,
          markdown: mdText,
          commit_message: commitMessage,
          forked_from: docEditorState.forkedFrom
        }, "gov-doc-save");
        const jsonResp = await resp.json().catch(() => ({}));
        if (!resp.ok || !jsonResp.persisted) {
          if (fb) fb.textContent = docFailure(resp, jsonResp);
          return;
        }
        const saved = jsonResp.data?.document;
        if (saved && saved.doc_id) selectedDocId = saved.doc_id;
        closeDocEditor();
        if (typeof probeGovernanceApi === "function") {
          await probeGovernanceApi("documents", true);
        }
        docOpenSaved();
      } catch (_err) {
        if (fb) fb.textContent = docT("서버에 연결하지 못해 저장하지 못했습니다.", "It was not saved because the server could not be reached.");
      } finally {
        if (commitBtn) commitBtn.disabled = false;
      }
    }

    /** Shows the saved document and what was found in it. */
    function docOpenSaved() {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      if (doc && openGovernanceDocument(doc, null)) switchDocInspectorTab("ontology");
    }

    /** One change of a stored document. Returns whether it was saved, and says why when it was not. */
    async function docChange(request, failTitle) {
      let why = "";
      try {
        const resp = await request();
        const body = await resp.json().catch(() => ({}));
        if (!resp.ok) why = docFailure(resp, body);
      } catch (_err) {
        why = docT("서버에 연결하지 못했습니다.", "The server could not be reached.");
      }
      if (why) {
        setGovPanelInlineNotice("documents", "error", failTitle, why);
        window.fdaiShowToast?.(`${failTitle}. ${why}`);
        return false;
      }
      setGovPanelInlineNotice("documents", "clear");
      await probeGovernanceApi("documents", true);
      return true;
    }
    const docUrl = (docId, action) => `/api/v1/governance/documents/${encodeURIComponent(docId)}${action ? `/${action}` : ""}`;

    const toggleUserDocActive = (docId, nextActive) => docChange(
      () => docPostJson(docUrl(docId, "toggle-active"), { active: nextActive, reason: nextActive ? "운영자 활성화 전환" : "운영자 비활성화 (검색·인과 추론 제외)" }, "gov-doc-toggle"),
      nextActive ? docT("문서를 활성화하지 못했습니다", "The document was not activated") : docT("문서를 비활성화하지 못했습니다", "The document was not deactivated"));

    const revertUserDocVersion = (docId, targetVersion) => docChange(
      () => docPostJson(docUrl(docId, "revert"), { target_version: targetVersion }, "gov-doc-revert"),
      docT("이전 버전으로 되돌리지 못했습니다", "The older version was not restored"));

    async function deleteUserDocPermanently(docId) {
      const gone = await docChange(() => docDeleteJson(docUrl(docId), "gov-doc-delete"), docT("문서를 삭제하지 못했습니다", "The document was not deleted"));
      if (gone) window.FdaiParts.drawer.close();
    }

    async function distillUserDocNow(docId) {
      const done = await docChange(() => docPostJson(docUrl(docId, "distill"), {}, "gov-doc-distill"), docT("관계를 다시 찾지 못했습니다", "The relationships were not updated"));
      if (done) switchDocInspectorTab("ontology");
    }

    /* ── PDF / PPTX / DOCX / MD Upload & 3-Stage Lineage Analysis ── */
    function renderDocUploadLineageBox(analysis) {
      docUploadAnalysis = analysis;
      const box = document.getElementById("govDocUploadLineageBox");
      if (!box) return;
      docShowPane("upload");

      const metaRow = document.getElementById("govDocUploadMetaRow");
      const candWrap = document.getElementById("govDocUploadCandidates");
      const titleInp = document.getElementById("govDocUploadTitleInput");
      const commitInp = document.getElementById("govDocUploadCommitInput");
      const distillPrev = document.getElementById("govDocUploadDistillPreview");

      if (metaRow) {
        clearEl(metaRow);
        metaRow.appendChild(mkEl("span", { className: "cs-badge tone-live" }, docT("파일 형식 검사 통과", "File check passed")));
        metaRow.appendChild(mkEl("span", { className: "cs-badge tone-neutral" }, `${String(analysis.format || "").toUpperCase()} · ${Math.max(1, Math.round((analysis.size_bytes || 0) / 1024))}KB`));
        metaRow.appendChild(mkEl("span", { className: "cs-badge tone-neutral" }, docT(`단락 ${(analysis.chunks || []).length}개`, `${(analysis.chunks || []).length} sections`)));
        if (analysis.masked_secret_count > 0) {
          metaRow.appendChild(mkEl("span", { className: "cs-badge tone-human" }, docT(`비밀 값 ${analysis.masked_secret_count}건 가림`, `${analysis.masked_secret_count} secrets hidden`)));
        }
      }
      if (titleInp) titleInp.value = analysis.suggested_title || analysis.filename || "";
      if (commitInp) commitInp.value = docT(`${analysis.filename} 파일에서 가져옴`, `Taken from the file ${analysis.filename}`);

      const candidates = Array.isArray(analysis.lineage_candidates) ? analysis.lineage_candidates : [];
      docUploadTargetId = candidates.length > 0 && candidates[0].similarity_pct >= 55 ? candidates[0].doc_id : null;

      if (candWrap) {
        clearEl(candWrap);
        if (analysis.exact_duplicate) {
          const dup = mkEl("div", { className: "gov-doc-lineage-card" });
          dup.appendChild(mkEl("strong", {}, docT(`같은 파일이 이미 있습니다: ${analysis.exact_duplicate.title} (v${analysis.exact_duplicate.version})`, `The same file is already stored: ${analysis.exact_duplicate.title} (v${analysis.exact_duplicate.version})`)));
          dup.appendChild(mkEl("span", { className: "cell-muted" }, analysis.exact_duplicate.reason || ""));
          candWrap.appendChild(dup);
        }

        const mkOptionCard = (targetId, heading, subText, diffSummary) => {
          const card = mkEl("button", {
            type: "button",
            className: `gov-doc-lineage-card${docUploadTargetId === targetId ? " is-selected" : ""}`,
            style: "text-align:left;cursor:pointer;width:100%"
          });
          card.appendChild(mkEl("strong", {}, heading));
          card.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, subText));
          if (diffSummary) {
            card.appendChild(mkEl("span", { className: "cell-mono", style: "font-size:12px" },
              docT(`추가 ${diffSummary.added_count || 0}줄, 삭제 ${diffSummary.removed_count || 0}줄`, `${diffSummary.added_count || 0} lines added, ${diffSummary.removed_count || 0} removed`)
            ));
          }
          card.addEventListener("click", () => {
            docUploadTargetId = targetId;
            renderDocUploadLineageBox(analysis);
          });
          return card;
        };

        candidates.forEach((c) => {
          candWrap.appendChild(mkOptionCard(
            c.doc_id,
            docT(`'${c.title}' 문서의 새 버전(v${c.next_version})으로 저장 · ${c.similarity_pct}% 비슷함`, `Save as version ${c.next_version} of '${c.title}' · ${c.similarity_pct}% alike`),
            (c.reasons || []).join(" · "),
            c.diff_summary
          ));
        });
        candWrap.appendChild(mkOptionCard(
          null,
          docT("새 문서로 저장", "Save as a new document"),
          docT("기존 문서는 그대로 둡니다.", "The stored documents stay as they are."),
          null
        ));
      }

      if (distillPrev) {
        const dp = analysis.distillation_preview || {};
        clearEl(distillPrev);
        distillPrev.appendChild(mkEl("span", { className: "gov-chunk-loc" },
          docT(`내용 미리보기 · 개념 ${dp.entity_count || 0}개, 원인과 결과 관계 ${dp.causal_edge_count || 0}건`, `Preview · ${dp.entity_count || 0} concepts, ${dp.causal_edge_count || 0} causes and effects`)
        ));
        const mdPreview = String(analysis.markdown || "").slice(0, 600);
        const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
        const richPrev = mdPreview && codeApi && typeof codeApi.renderRichContent === "function"
          ? codeApi.renderRichContent(mdPreview, { lang: "markdown", compact: true, maxHeight: "220px", codeMaxHeight: "180px" })
          : null;
        if (richPrev) distillPrev.appendChild(richPrev);
        else distillPrev.appendChild(document.createTextNode(mdPreview.slice(0, 320)));
      }
    }

    /** Why the server refused a file, in the reader's language, or "" for any other failure. */
    function docUploadRefusal(said) {
      const why = [
        [/malware signature/i, "악성코드 시험 문자열이 들어 있어 받지 않았습니다.", "It holds a malware test signature and was refused."],
        [/executable binary/i, "실행 파일은 문서로 올릴 수 없습니다.", "A program cannot be added as a document."],
        [/magic bytes|OOXML/i, "파일 내용이 확장자와 다릅니다. 원래 형식으로 다시 저장해 올려 주세요.", "The content does not match the file extension. Save it again in its own format."],
        [/active scripts/i, "PDF에 실행되는 스크립트가 있어 받지 않았습니다.", "The PDF holds a script and was refused."],
        [/macro-enabled/i, "매크로가 든 문서는 받지 않습니다. 매크로 없이 저장해 올려 주세요.", "Documents with macros are refused. Save it without macros."],
        [/maximum limit/i, "4MB보다 큰 파일은 올릴 수 없습니다.", "Files over 4 MB cannot be added."],
        [/empty files/i, "빈 파일입니다.", "The file is empty."],
      ].find(([re]) => re.test(said));
      return why ? docT(why[1], why[2]) : "";
    }

    function handleDocUploadFile(file) {
      if (!file) return;
      const statusEl = document.getElementById("govDocUploadStatus");
      const rawName = String(file.name || "");
      const ext = rawName.includes(".") ? rawName.split(".").pop().toLowerCase() : "";
      if (!ALLOWED_UPLOAD_EXTS.has(ext)) {
        if (statusEl) {
          statusEl.textContent = docT(
            `지원하지 않는 확장자(.${ext || "?"})입니다. PDF, PPTX, DOCX, MD, TXT 파일만 업로드할 수 있습니다.`,
            `Unsupported file extension (.${ext || "?"}). Only PDF, PPTX, DOCX, MD, and TXT files are allowed.`
          );
        }
        return;
      }
      if (typeof file.size === "number" && file.size > MAX_CLIENT_UPLOAD_BYTES) {
        if (statusEl) {
          statusEl.textContent = docT(
            "파일 크기가 최대 허용 한도(4MB)를 초과했습니다. 4MB 이하 파일만 업로드하세요.",
            "File exceeds the 4MB maximum upload limit. Please upload a file up to 4MB."
          );
        }
        return;
      }
      if (statusEl) statusEl.textContent = docT(`'${file.name}' 파일을 확인하고 내용을 읽는 중입니다.`, `Checking and reading '${file.name}'.`);
      const seq = ++docUploadSeq;
      const reader = new FileReader();
      reader.onload = async () => {
        if (seq !== docUploadSeq) return;
        try {
          const dataUrl = String(reader.result || "");
          const col = document.getElementById("govDocUploadCol")?.value || "sre-runbooks";
          const resp = await docPostJson("/api/v1/governance/documents/analyze-upload", {
            filename: file.name,
            collection: col,
            content_base64: dataUrl
          }, "");
          if (seq !== docUploadSeq) return;
          const jsonResp = await resp.json().catch(() => ({}));
          if (seq !== docUploadSeq) return;
          if (!resp.ok || !jsonResp.data) {
            const refused = String(jsonResp?.error?.message || jsonResp?.error || "");
            if (statusEl) statusEl.textContent = docUploadRefusal(refused) || docFailure(resp, jsonResp);
            return;
          }
          if (statusEl) statusEl.textContent = "";
          renderDocUploadLineageBox(jsonResp.data);
        } catch (_err) {
          if (statusEl) statusEl.textContent = docT("서버에 연결하지 못해 파일을 읽지 못했습니다.", "The file was not read because the server could not be reached.");
        }
      };
      reader.readAsDataURL(file);
    }

    /* ── Sync Inspector on Selected Document Change ── */
    function syncDocStudioInspector(doc) {
      docHideInlineConfirm();
      document.getElementById("docPrevQuickActions").hidden = false;
      const editBtn = document.getElementById("docPrevEditBtn");
      const toggleBtn = document.getElementById("docPrevToggleActiveBtn");
      const distillBtn = document.getElementById("docPrevDistillBtn");
      const deleteBtn = document.getElementById("docPrevDeleteBtn");
      const isUser = Boolean(doc && doc.origin === "user");
      if (editBtn) editBtn.textContent = isUser && !doc.fromRepo ? docT("고치기", "Edit") : docT("복제해 편집", "Copy and edit");
      if (toggleBtn) {
        toggleBtn.hidden = !isUser;
        if (isUser) {
          toggleBtn.textContent = doc.active !== false ? docT("비활성화", "Deactivate") : docT("활성화", "Activate");
        }
      }
      if (distillBtn) distillBtn.hidden = !isUser;
      if (deleteBtn) {
        deleteBtn.hidden = !isUser || doc.fromRepo; // the repository would bring it back
        deleteBtn.textContent = docT("영구 삭제", "Delete for good");
      }

      renderDocVersionsTab(doc);
      renderDocOntologyTab(doc);
      renderDocCausalControls(doc);
    }

    /* ── Event Wiring ── */
    document.getElementById("govDocNewBtn")?.addEventListener("click", () => openDocEditor(null, { fork: false }));
    document.getElementById("govDocEditCloseBtn")?.addEventListener("click", closeDocEditor);
    document.getElementById("govDocCommitBtn")?.addEventListener("click", commitDocFromEditor);

    document.getElementById("govDocPreviewDistillBtn")?.addEventListener("click", () => {
      if (docEditorState.mdMode) {
        docEditorState.blocks = docLocalMdToBlocks(document.getElementById("govDocMdTextarea")?.value || "");
      }
      const draftDoc = {
        id: docEditorState.docId || "draft",
        name: document.getElementById("govDocEditTitle")?.value || "",
        markdown: docBlocksToMd(docEditorState.blocks),
        blocks: docEditorState.blocks
      };
      docStudioHome.append(docStudio);
      docOpenId = "";
      const opened = window.FdaiParts.drawer.open({
        title: draftDoc.name || docT("저장하지 않은 문서", "Unsaved document"),
        badge: { text: docT("저장 전", "Not saved"), tone: "neutral" },
        summary: docT("지금 쓰고 있는 내용에서 찾은 관계입니다. 아직 저장하지 않았습니다.", "The relationships found in what you are writing. It is not saved yet."),
        sections: [{ title: docT("찾은 관계", "Relationships found"), node: docStudio }],
      }, document.getElementById("govDocPreviewDistillBtn"));
      if (!opened) return;
      document.getElementById("docPrevQuickActions").hidden = true;
      document.getElementById("docPrevChunks").replaceChildren(documentText({ origin: "user", chunks: [{ text: draftDoc.markdown }] }));
      docHideInlineConfirm();
      renderDocVersionsTab(null);
      renderDocOntologyTab(draftDoc);
      renderDocCausalControls(draftDoc);
      switchDocInspectorTab("ontology");
    });

    document.querySelector(".gov-doc-toolbar")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-add-block]");
      if (!btn) return;
      const kind = btn.getAttribute("data-add-block") || "paragraph";
      docEditorState.blocks.push({
        id: `blk-${Date.now()}`,
        type: kind,
        text: ""
      });
      renderDocBlockList(docEditorState.blocks.length - 1);
    });

    document.getElementById("govDocInsertLoopRollbackBtn")?.addEventListener("click", () => {
      docEditorState.blocks.push(
        { id: `blk-loop-h-${Date.now()}`, type: "heading2", text: docT("되돌리기 점검표", "Rollback checklist") },
        { id: `blk-loop-1-${Date.now()}`, type: "todo", checked: false, text: docT("중지 조건, 되돌리는 절차, 사전 점검 결과 확인", "Check the stop condition, the way back, and the dry run") },
        { id: `blk-loop-2-${Date.now()}`, type: "causal_rule", text: "" }
      );
      renderDocBlockList(docEditorState.blocks.length - 1);
    });

    document.getElementById("govDocInsertOntoMentionBtn")?.addEventListener("click", () => {
      const mention = docT("@리소스이름 #규칙ID", "@resource-name #rule-id");
      const last = docEditorState.blocks[docEditorState.blocks.length - 1];
      if (last && last.type !== "divider") {
        last.text = `${last.text ? `${last.text} ` : ""}${mention}`;
        renderDocBlockList(docEditorState.blocks.length - 1);
      } else {
        docEditorState.blocks.push({ id: `blk-m-${Date.now()}`, type: "paragraph", text: mention });
        renderDocBlockList(docEditorState.blocks.length - 1);
      }
    });

    document.getElementById("govDocToggleMdModeBtn")?.addEventListener("click", () => {
      const blkWrap = document.getElementById("govDocBlockList");
      const mdWrap = document.getElementById("govDocMdWrap");
      const mdTa = document.getElementById("govDocMdTextarea");
      if (!blkWrap || !mdWrap || !mdTa) return;
      docEditorState.mdMode = !docEditorState.mdMode;
      if (docEditorState.mdMode) {
        mdTa.value = docBlocksToMd(docEditorState.blocks);
        blkWrap.hidden = true;
        mdWrap.hidden = false;
      } else {
        docEditorState.blocks = docLocalMdToBlocks(mdTa.value);
        mdWrap.hidden = true;
        blkWrap.hidden = false;
        renderDocBlockList(0);
      }
    });

    document.getElementById("docPrevEditBtn")?.addEventListener("click", () => {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      if (!doc) return;
      openDocEditor(doc, { fork: doc.origin !== "user" || doc.fromRepo });
    });

    document.getElementById("docPrevToggleActiveBtn")?.addEventListener("click", () => {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      if (!doc || doc.origin !== "user") return;
      const nextActive = doc.active === false;
      docShowInlineConfirm(
        nextActive ? docT("이 문서를 다시 사용할까요?", "Use this document again?") : docT("이 문서를 사용하지 않을까요?", "Stop using this document?"),
        nextActive
          ? docT("바로 AI 채팅의 검색과 원인 분석에 다시 쓰입니다.", "The AI chat and the cause analysis use it again right away.")
          : docT("문서와 버전 기록은 남지만 AI 채팅의 검색과 원인 분석에서 바로 빠집니다.", "The document and its versions stay, but the AI chat and the cause analysis leave it out right away."),
        nextActive ? docT("활성화", "Activate") : docT("비활성화", "Deactivate"),
        async () => { await toggleUserDocActive(doc.id, nextActive); }
      );
    });

    document.getElementById("docPrevDistillBtn")?.addEventListener("click", async (ev) => {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      if (!doc || doc.origin !== "user") return;
      const btn = ev.currentTarget;
      if (btn) btn.disabled = true;
      try {
        await distillUserDocNow(doc.id);
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    document.getElementById("docPrevDeleteBtn")?.addEventListener("click", () => {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      if (!doc || doc.origin !== "user") return;
      docShowInlineConfirm(
        docT("이 문서를 영구 삭제할까요?", "Delete this document for good?"),
        docT(
          "본문, 버전 기록, 찾은 관계가 모두 지워지며 되살릴 수 없습니다. 잠시 빼 두려면 비활성화를 쓰세요.",
          "Its text, versions and relationships are removed and cannot be brought back. To leave it out for a while, deactivate it."
        ),
        docT("영구 삭제", "Delete for good"),
        async () => { await deleteUserDocPermanently(doc.id); }
      );
    });

    // Upload drag-and-drop & file picker
    const uploadBtn = document.getElementById("govDocUploadBtn");
    const uploadInput = document.getElementById("govDocUploadInput");
    const uploadZone = document.getElementById("govDocUploadDropzone");
    uploadBtn?.addEventListener("click", () => uploadInput?.click());
    uploadInput?.addEventListener("change", () => {
      if (uploadInput.files && uploadInput.files[0]) {
        handleDocUploadFile(uploadInput.files[0]);
        uploadInput.value = "";
      }
    });
    uploadZone?.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      uploadZone.classList.add("is-dragover");
    });
    uploadZone?.addEventListener("dragleave", () => uploadZone.classList.remove("is-dragover"));
    uploadZone?.addEventListener("drop", (ev) => {
      ev.preventDefault();
      uploadZone.classList.remove("is-dragover");
      const f = ev.dataTransfer?.files?.[0];
      if (f) handleDocUploadFile(f);
    });

    document.getElementById("govDocUploadCancelBtn")?.addEventListener("click", () => {
      docUploadAnalysis = null;
      docShowPane("list");
    });

    document.getElementById("govDocUploadOpenInEditorBtn")?.addEventListener("click", () => {
      if (!docUploadAnalysis) return;
      const fakeDoc = {
        id: docUploadTargetId || null,
        origin: docUploadTargetId ? "user" : "upload",
        name: document.getElementById("govDocUploadTitleInput")?.value || docUploadAnalysis.suggested_title,
        collection: docUploadAnalysis.collection || "sre-runbooks",
        version: docUploadTargetId ? docT("새 버전", "new version") : "v1",
        blocks: docUploadAnalysis.blocks || [],
        markdown: docUploadAnalysis.markdown || ""
      };
      openDocEditor(fakeDoc, { fork: false });
      docEditorState.docId = docUploadTargetId;
    });

    document.getElementById("govDocUploadCommitBtn")?.addEventListener("click", async (ev) => {
      if (!docUploadAnalysis) return;
      const btn = ev.currentTarget;
      const title = (document.getElementById("govDocUploadTitleInput")?.value || docUploadAnalysis.suggested_title || docUploadAnalysis.filename).trim();
      const commitMsg = (document.getElementById("govDocUploadCommitInput")?.value || "").trim();
      const statusEl = document.getElementById("govDocUploadFeedback");
      if (statusEl) statusEl.textContent = "";
      if (btn) btn.disabled = true;
      try {
        const resp = await docPostJson("/api/v1/governance/documents/commit-upload", {
          filename: docUploadAnalysis.filename,
          format: docUploadAnalysis.format,
          title,
          collection: docUploadAnalysis.collection || "sre-runbooks",
          target_doc_id: docUploadTargetId,
          blocks: docUploadAnalysis.blocks || [],
          markdown: docUploadAnalysis.markdown || "",
          artifact_sha256: docUploadAnalysis.artifact_sha256 || "",
          commit_message: commitMsg
        }, "gov-doc-upload");
        const jsonResp = await resp.json().catch(() => ({}));
        if (!resp.ok || !jsonResp.persisted) {
          if (statusEl) statusEl.textContent = docFailure(resp, jsonResp);
          return;
        }
        const saved = jsonResp.data?.document;
        if (saved && saved.doc_id) selectedDocId = saved.doc_id;
        docUploadAnalysis = null;
        docShowPane("list");
        const listStatus = document.getElementById("govDocUploadStatus");
        if (listStatus) listStatus.textContent = docT("문서를 저장했습니다.", "The document was saved.");
        if (typeof probeGovernanceApi === "function") {
          await probeGovernanceApi("documents", true);
        }
        docOpenSaved();
      } catch (_err) {
        if (statusEl) statusEl.textContent = docT("서버에 연결하지 못해 저장하지 못했습니다.", "It was not saved because the server could not be reached.");
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    // Causal inference events
    document.getElementById("docCausalScopeSel")?.addEventListener("change", () => {
      const doc = DOCS.find((d) => d.id === selectedDocId);
      renderDocCausalControls(doc);
    });
    document.getElementById("docCausalDoSlider")?.addEventListener("input", (e) => {
      const lbl = document.getElementById("docCausalDoValLabel");
      if (lbl && e.target) lbl.textContent = Number(e.target.value).toFixed(2);
    });
    document.getElementById("docCausalRunBtn")?.addEventListener("click", runDocCausalInference);
