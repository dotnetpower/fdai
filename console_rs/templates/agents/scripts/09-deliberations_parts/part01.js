    // Off-Path Autonomous Pantheon Deliberations & @Mention Thread Workbench (DOM API only)
    const DELIB_CADENCE_META = {
      morning: { ko: "오전 토론", en: "Morning Standup", tone: "live" },
      weekly: { ko: "주간 토론", en: "Weekly Review", tone: "sre" },
      monthly: { ko: "월간 토론", en: "Monthly Strategy", tone: "neutral" },
      situational: { ko: "상황 대응", en: "Situational", tone: "human" },
      calibration: { ko: "예산 실측", en: "Calibration", tone: "neutral" }
    };
    const DELIB_CATEGORY_META = {
      security: { ko: "보안 · 노출 위험", en: "Security & Exposure" },
      resilience: { ko: "안정성 · 신뢰성", en: "Resilience & Reliability" },
      cost: { ko: "비용 · FinOps", en: "Cost & FinOps" },
      distillation: { ko: "문서 증류", en: "Knowledge Distillation" },
      improvement: { ko: "기능 · 규칙 개선", en: "FDAI Improvement" }
    };
    const DELIB_TURN_KIND_META = {
      opening: { ko: "오프닝 브리핑", en: "Opening Brief" },
      position: { ko: "입장 · 분석", en: "Position & Analysis" },
      proposal: { ko: "분석 · 제안", en: "Analysis & Proposal" },
      analysis: { ko: "근거 분석", en: "Evidence Analysis" },
      mention_request: { ko: "@멘션 요청", en: "@Mention Request" },
      mention_response: { ko: "@멘션 응답", en: "@Mention Response" },
      critique: { ko: "교차 검토 · 반론", en: "Cross-Check & Critique" },
      challenge: { ko: "교차 검토", en: "Cross-Check" },
      summary: { ko: "Bragi 요약", en: "Bragi Summary" }
    };

    function delibIsEn() {
      return !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    }

    function delibPickBi(koVal, enVal) {
      if (delibIsEn()) return enVal || koVal || "";
      return koVal || enVal || "";
    }

    function delibPad2(n) {
      return String(Math.max(0, Number(n) || 0)).padStart(2, "0");
    }

    function delibParseHm(str, defH, defM) {
      const m = /^(\d{1,2}):(\d{2})$/.exec(String(str || "").trim());
      if (!m) return { hour: defH, minute: defM };
      return {
        hour: Math.min(23, Math.max(0, Number(m[1]))),
        minute: Math.min(59, Math.max(0, Number(m[2])))
      };
    }

    function delibFmtUsd(microusd) {
      if (typeof microusd !== "number" || !Number.isFinite(microusd)) return "";
      const usd = microusd / 1_000_000;
      if (usd < 0.001) return `$${usd.toFixed(5)}`;
      if (usd < 0.01) return `$${usd.toFixed(4)}`;
      return `$${usd.toFixed(3)}`;
    }

    function delibShortModel(model) {
      const m = String(model || "").trim();
      if (!m || m === "t0-deterministic-grounded" || m === "deterministic-fallback") {
        return delibT("결정론 규칙", "Deterministic T0");
      }
      if (m === "sample-preview") return delibT("표본 미리보기", "Sample");
      return m.replace(/-202\d-\d{2}-\d{2}\b/g, "");
    }

    const DELIB_RULE_LABELS = {
      "object-storage.private-endpoint.required": {
        ko: "스토리지 Private Endpoint 미설정",
        en: "Storage Private Endpoint Missing"
      },
      "compute.vm.managed-identity.assigned": {
        ko: "VM 관리 ID(Managed Identity) 미할당",
        en: "VM Managed Identity Unassigned"
      },
      "postgres.ha.zone-redundant": {
        ko: "PostgreSQL 영역 중복 고가용성(HA) 미구성",
        en: "PostgreSQL Zone-Redundant HA Unconfigured"
      },
      "network.nsg.public-ssh-blocked": {
        ko: "NSG 외부 SSH/관리 포트 노출 점검",
        en: "NSG Public Management Port Exposure"
      }
    };

    const DELIB_INTENT_LABELS = {
      rego_defense_coverage: { ko: "보안 규칙 차단 범위 확인", en: "Rule defense coverage check" },
      blast_radius_dependencies: { ko: "변경 영향 범위 확인", en: "Dependency impact check" },
      scale_in_cost_impact: { ko: "스케일인 비용 영향 확인", en: "Scale-in cost impact check" },
      cost_impact_check: { ko: "비용·예약 영향 확인", en: "Cost & RI impact check" },
      rollback_safety_check: { ko: "롤백 안전성 확인", en: "Rollback safety check" },
      runbook_distillation: { ko: "운영 런북 정리 확인", en: "Runbook distillation check" },
      abstain_pattern_review: { ko: "보류 패턴 개선 검토", en: "Abstention pattern review" },
      slo_headroom_check: { ko: "가용성 여력 확인", en: "SLO headroom check" }
    };

    function humanizeDelibMentionIntent(intent) {
      const key = String(intent || "").trim();
      if (!key) return "";
      const hit = DELIB_INTENT_LABELS[key];
      if (hit) return delibT(hit.ko, hit.en);
      return key.replace(/_/g, " ");
    }

    function humanizeDelibEvidenceRef(raw) {
      const s = String(raw || "").trim();
      if (!s) return { title: delibT("운영 관측 항목", "Observed item"), detail: "", raw: s };
      const cleanTarget = (t) => {
        if (typeof formatHumanActivityTarget === "function") return formatHumanActivityTarget(t);
        const m = String(t || "").match(/^([a-z0-9._-]+?)[-_][0-9a-f]{16,}$/i);
        return m ? m[1] : String(t || "");
      };
      const lookupRule = (ruleId) => {
        const hit = DELIB_RULE_LABELS[ruleId];
        if (hit) return delibT(hit.ko, hit.en);
        if (H && typeof H.ruleId === "function") {
          const hr = H.ruleId(ruleId);
          if (hr && hr !== ruleId) return hr;
        }
        return ruleId.replace(/[._-]+/g, " ");
      };

      if (s.startsWith("finding:")) {
        const parts = s.split(":");
        const ruleId = parts[1] || "";
        const target = parts.slice(2).join(":");
        return {
          title: lookupRule(ruleId),
          detail: target ? delibT(`대상: ${cleanTarget(target)}`, `Target: ${cleanTarget(target)}`) : "",
          raw: s
        };
      }
      const invM = /^inventory:resources=(\d+)$/.exec(s);
      if (invM) {
        const cnt = Number(invM[1]);
        return {
          title: delibT("실시간 관측 Azure 리소스", "Observed Azure Resources"),
          detail: delibT(`총 ${delibFmtNum(cnt)}개`, `${delibFmtNum(cnt)} resources`),
          raw: s
        };
      }
      if (s.startsWith("scope:")) {
        return {
          title: delibT("점검 대상 범위", "Inspection Scope"),
          detail: s.slice(6),
          raw: s
        };
      }
      if (s.startsWith("metric:")) {
        return {
          title: delibT("수집 성능 지표", "Telemetry Metric"),
          detail: s.slice(7),
          raw: s
        };
      }
      if (s.startsWith("finops:")) {
        return {
          title: delibT("비용 · 예약 현황", "Cost & RI Data"),
          detail: s.slice(7),
          raw: s
        };
      }
      if (s.startsWith("slo:")) {
        return {
          title: delibT("가용성 목표 기준", "Availability SLO"),
          detail: s.slice(4),
          raw: s
        };
      }
      if (DELIB_RULE_LABELS[s]) {
        return {
          title: lookupRule(s),
          detail: delibT("보안·운영 정책 규칙", "Policy rule"),
          raw: s
        };
      }
      return {
        title: cleanTarget(s),
        detail: delibT("연결된 운영 항목", "Linked operational item"),
        raw: s
      };
    }

    function resolveDelibEvidenceLinks(rawRef) {
      const s = String(rawRef || "").trim();
      const links = [];
      if (!s) return links;
      if (s.startsWith("finding:")) {
        const parts = s.split(":");
        const ruleId = (parts[1] || "").trim();
        const target = parts.slice(2).join(":").trim();
        if (ruleId) {
          links.push({
            href: `/governance/rules?item=${encodeURIComponent(ruleId)}`,
            label: delibT("규칙 보기", "Rule")
          });
        }
        if (target) {
          links.push({
            href: `/overview/resources?q=${encodeURIComponent(target)}`,
            label: delibT("리소스 보기", "Resource")
          });
        }
        return links;
      }
      if (s.startsWith("inventory:")) {
        links.push({ href: "/overview/resources", label: delibT("리소스 현황", "Resources") });
        return links;
      }
      if (s.startsWith("finops:")) {
        links.push({ href: "/overview/cost-governance", label: delibT("비용 거버넌스", "Cost Governance") });
        return links;
      }
      if (s.startsWith("slo:")) {
        links.push({ href: "/overview/operating-outcomes", label: delibT("운영 성과", "Outcomes") });
        return links;
      }
      if (DELIB_RULE_LABELS[s] || /^(?:compute|object-storage|network|postgres|key-vault|aks|security|storage|identity|secret-store)\.[a-z0-9._-]{3,56}$/i.test(s)) {
        links.push({
          href: `/governance/rules?item=${encodeURIComponent(s)}`,
          label: delibT("규칙 보기", "Rule")
        });
        return links;
      }
      if (/^(?:fdai|vm|aks|rg|apim|kv|st|nsg|vnet|pg|acr|law|sub)-[a-z0-9][a-z0-9._-]{1,48}$/i.test(s)) {
        links.push({
          href: `/overview/resources?q=${encodeURIComponent(s)}`,
          label: delibT("리소스 보기", "Resource")
        });
      }
      return links;
    }

    function createDelibEvidenceCardEl(rawRef) {
      const info = humanizeDelibEvidenceRef(rawRef);
      const row = document.createElement("div");
      row.className = "cs-delib-ev-card";
      if (info.raw) row.setAttribute("data-ut-title", info.raw);
      const titleEl = document.createElement("strong");
      titleEl.textContent = info.title;
      row.appendChild(titleEl);
      if (info.detail) {
        const detEl = document.createElement("span");
        detEl.textContent = info.detail;
        row.appendChild(detEl);
      }
      const evLinks = resolveDelibEvidenceLinks(rawRef);
      if (evLinks.length > 0) {
        const linkWrap = document.createElement("span");
        linkWrap.className = "cs-delib-ev-links";
        evLinks.forEach((lkInfo) => {
          const a = document.createElement("a");
          a.className = "cs-delib-ev-link";
          a.href = lkInfo.href;
          a.setAttribute("data-action-surface", "navigate");
          a.textContent = lkInfo.label;
          linkWrap.appendChild(a);
        });
        row.appendChild(linkWrap);
      }
      return row;
    }

    function delibArtifactKindLabel(kind) {
      const k = String(kind || "").trim();
      if (k === "rule_candidate" || k === "rego_rule_draft") return delibT("규칙 보강 초안", "Rule Draft");
      if (k === "approval_draft" || k === "hil_proposal") return delibT("조치 사전점검 초안", "Approval Preflight");
      if (k === "knowledge_distillation" || k === "runbook_patch") return delibT("운영 런북 초안", "Runbook Draft");
      return delibT("제안 초안", "Draft");
    }

    function humanizeDelibArtifactNotice(artifact) {
      const rawDesc = delibPickBi(artifact && artifact.detail_ko, artifact && artifact.detail_en) || "";
      if (!rawDesc || /규칙 검토 큐에 전달되는|지식 저장소 검토 큐용|review queue|queued for/i.test(rawDesc)) {
        return delibT(
          "토론에서 제안된 읽기 전용 초안입니다. 대상 화면에 자동 등록되지 않으며, 드로어에서 검토·복사 후 수동 반영합니다.",
          "Read-only draft proposed during deliberation. Not auto-queued; inspect or copy from the draft viewer before manual adoption."
        );
      }
      return rawDesc;
    }

    function resolveDelibArtifactLink(artifact, session) {
      if (!artifact || typeof artifact !== "object") return null;
      const rawRoute = normalizeDelibTargetRoute(artifact.target_route);
      if (rawRoute && (rawRoute.includes("?item=") || rawRoute.includes("?q="))) {
        return { href: rawRoute, label: delibT("관련 항목 열기", "Open Related Item") };
      }

      const kind = String(artifact.kind || "").trim();
      const hay = `${artifact.title_ko || ""} ${artifact.title_en || ""} ${artifact.content_md || ""}`;
      const evRefs = Array.isArray(session && session.evidence_refs) ? session.evidence_refs : [];

      const extractRuleId = () => {
        const findingRuleIds = [];
        for (const ev of evRefs) {
          const es = String(ev || "").trim();
          if (es.startsWith("finding:")) {
            const rid = (es.split(":")[1] || "").trim();
            if (rid && !findingRuleIds.includes(rid)) findingRuleIds.push(rid);
          }
        }
        // 1) Prefer an observed finding rule ID explicitly referenced in this artifact's title/body
        const hayLow = hay.toLowerCase();
        for (const rid of findingRuleIds) {
          if (hayLow.includes(rid.toLowerCase())) return rid;
        }
        // 2) Match any canonical 3-segment rule ID in artifact text (excluding common web/file domains)
        const m = /\b[a-z][a-z0-9-]{1,24}\.[a-z][a-z0-9-]{1,28}\.[a-z0-9._-]{2,36}\b/i.exec(hay);
        if (m && !/\.(?:com|org|net|io|gov|json|yaml|yml|md|js|ts|rs|py|html|css)$/i.test(m[0]) && !/^fdai\.security\.draft$/i.test(m[0])) {
          return m[0];
        }
        // 3) Fall back to primary observed finding rule ID for this deliberation session
        return findingRuleIds[0] || "";
      };

      const extractTargetRes = () => {
        const m = /\b(?:fdai|vm|aks|rg|apim|kv|st|nsg|vnet|pg|acr|law|sub)-[a-z0-9][a-z0-9._-]{1,48}\b/i.exec(hay);
        if (m) return m[0];
        for (const ev of evRefs) {
          const es = String(ev || "").trim();
          if (es.startsWith("finding:")) {
            const tgt = es.split(":").slice(2).join(":").trim();
            if (tgt) return tgt;
          }
        }
        return "";
      };

      if (kind === "rule_candidate" || kind === "rego_rule_draft") {
        const ruleId = extractRuleId();
        if (ruleId) {
          return {
            href: `/governance/rules?item=${encodeURIComponent(ruleId)}`,
            label: delibT("관련 규칙 보기", "View Related Rule")
          };
        }
        return null;
      }

      if (kind === "approval_draft" || kind === "hil_proposal") {
        // Read-only draft is not queued in /operations/hil-queue yet; link to the actual target resource instead
        const targetRes = extractTargetRes();
        if (targetRes) {
          return {
            href: `/overview/resources?q=${encodeURIComponent(targetRes)}`,
            label: delibT("대상 리소스 보기", "Inspect Resource")
          };
        }
        return null;
      }

      if (kind === "knowledge_distillation" || kind === "runbook_patch") {
        // Correct backend /governance/ontology mis-mapping to actual Knowledge Base
        return {
          href: "/governance/knowledge",
          label: delibT("지식 베이스 열기", "Open Knowledge Base")
        };
      }

      return null;
    }

    function openDelibChatWithDraft(session, artifact) {
      const sTitle = session ? delibPickBi(session.title_ko, session.title_en) : "";
      const aTitle = artifact ? delibPickBi(artifact.title_ko, artifact.title_en) : "";
      const prompt = delibT(
        `에이전트 토론 "${sTitle}"에서 제안된 초안 "${aTitle}"을 현재 운영 환경에 안전하게 반영하기 위한 사전 검증 절차와 주의사항을 안내해 주세요.`,
        `Guide me through safely validating and applying the proposed draft "${aTitle}" from deliberation "${sTitle}".`
      );
      if (window.FdaiChat && typeof window.FdaiChat.openWithPrompt === "function") {
        window.FdaiChat.openWithPrompt(prompt);
        return;
      }
      const chatTrigger = document.querySelector("[data-open-chat-context]");
      if (chatTrigger) chatTrigger.click();
      setTimeout(() => {
        const inp = document.querySelector("#fdaiChatSidebar textarea, #fdaiChatSidebar input[type='text']");
        if (inp) {
          inp.value = prompt;
          inp.dispatchEvent(new Event("input", { bubbles: true }));
          inp.focus();
        }
      }, 120);
    }

    async function submitDelibArtifactFeedback(session, idx, decision, triggerBtn) {
      if (!session || !session.id) return;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch(`/api/v4/agents/deliberations/${encodeURIComponent(session.id)}/feedback`, {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ artifact_index: idx, decision })
        });
        const resp = await res.json().catch(() => ({}));
        if (res.ok && resp.data && resp.data.ok) {
          if (resp.data.roi) delibState.roi = resp.data.roi;
          delibState.lastDetailSig = "";
          renderDelibPolicyAndBudget();
          renderDelibSessionDetail(session, { force: true });
          if (delibState.drawerMode === "drafts") {
            renderDelibDraftInspector(session, idx);
          }
          showLocalToast(delibT(
            decision === "adopted"
              ? "유용한 초안으로 채택 기록했습니다 (ROI 반영 · 자동 실행/등록 없음)"
              : "초안을 기각으로 기록했습니다 (ROI 반영)",
            decision === "adopted"
              ? "Recorded as Adopted (ROI updated; no auto-mutation or auto-queueing)"
              : "Recorded as Dismissed (ROI updated)"
          ));
        } else {
          const errCode = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
          showLocalToast(delibT(`피드백 저장 실패: ${errCode}`, `Failed to save feedback: ${errCode}`));
        }
      } catch (_) {
        showLocalToast(delibT("피드백 저장 실패: 네트워크 연결을 확인하세요", "Failed to save feedback: network error"));
      } finally {
        if (triggerBtn) triggerBtn.disabled = false;
      }
    }

    function renderDelibDraftInspector(session, focusDraftIdx) {
      const metaEl = document.getElementById("delibDraftMeta");
      const listEl = document.getElementById("delibDraftList");
      delibClearEl(metaEl);
      delibClearEl(listEl);
      if (!session || !listEl) {
        if (listEl) {
          const empty = document.createElement("div");
          empty.className = "delib-help-note";
          empty.textContent = delibT("먼저 좌측에서 토론 세션을 선택해 주세요.", "Select a deliberation session first.");
          listEl.appendChild(empty);
        }
        return;
      }
      const artList = Array.isArray(session.artifacts) ? session.artifacts : [];
      const fbMap = (delibState.roi && delibState.roi.feedback_by_session && delibState.roi.feedback_by_session[session.id]) || {};
      if (metaEl) {
        const cntSpan = document.createElement("span");
        cntSpan.textContent = delibT(
          `제안 초안 ${artList.length}건 · 모두 읽기 전용이며 자동 적용/큐 등록되지 않습니다`,
          `${artList.length} proposed drafts · Read-only, never auto-applied or auto-queued`
        );
        metaEl.appendChild(cntSpan);
      }
      if (artList.length === 0) {
        const empty = document.createElement("div");
        empty.className = "delib-help-note";
        empty.textContent = delibT("이 토론 세션에는 생성된 산출물 초안이 없습니다.", "No artifact drafts were generated for this session.");
        listEl.appendChild(empty);
        return;
      }

      let focusCard = null;
      artList.forEach((a, idx) => {
        const title = delibPickBi(a.title_ko, a.title_en) || a.kind || "Draft";
        const desc = humanizeDelibArtifactNotice(a);
        const md = String(a.content_md || "").trim();
        const curDec = fbMap[String(idx)] && fbMap[String(idx)].decision ? fbMap[String(idx)].decision : "";

        const card = document.createElement("article");
        card.className = `delib-draft-card${focusDraftIdx != null && Number(focusDraftIdx) === idx ? " is-focus-turn" : ""}`;
        card.id = `delibDraftCard-${idx}`;
        if (focusDraftIdx != null && Number(focusDraftIdx) === idx) focusCard = card;

        const head = document.createElement("div");
        head.className = "delib-draft-head";
        const hTitle = document.createElement("h4");
        hTitle.className = "delib-draft-title";
        hTitle.textContent = `${idx + 1}. ${title}`;
        head.appendChild(hTitle);

        const tags = document.createElement("div");
        tags.className = "delib-tok-meta-row";
        const kindTag = document.createElement("span");
        kindTag.className = "ag-tj-kind-tag";
        kindTag.textContent = delibArtifactKindLabel(a.kind);
        tags.appendChild(kindTag);
        if (a.target_agent) {
          const agTag = document.createElement("span");
          agTag.className = "ag-tj-kind-tag";
          agTag.textContent = a.target_agent;
          tags.appendChild(agTag);
        }
        if (curDec === "adopted" || curDec === "dismissed") {
          const stTag = document.createElement("span");
          stTag.className = "ag-tj-kind-tag";
          stTag.textContent = curDec === "adopted" ? delibT("채택 기록됨", "Adopted") : delibT("기각 기록됨", "Dismissed");
          tags.appendChild(stTag);
        }
        head.appendChild(tags);
        card.appendChild(head);

        const rawDetail = delibPickBi(a.detail_ko, a.detail_en) || "";
        const isBoilerplateNotice = !rawDetail || /규칙 검토 큐에 전달되는|지식 저장소 검토 큐용|읽기 전용 초안입니다|review queue|queued for|Never auto-applied/i.test(rawDetail);
        if (!isBoilerplateNotice) {
          const descP = document.createElement("p");
          descP.className = "delib-art-desc";
          descP.textContent = rawDetail;
          card.appendChild(descP);
        }

        if (md) {
          const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
          const richEl = codeMod && typeof codeMod.renderRichContent === "function"
            ? codeMod.renderRichContent(md, { title, maxHeight: "340px", compact: true, copyable: true })
            : null;
          if (richEl) {
            card.appendChild(richEl);
          } else {
            const pre = document.createElement("pre");
            pre.className = "delib-draft-pre";
            pre.textContent = md;
            card.appendChild(pre);
          }
        }

        const actBar = document.createElement("div");
        actBar.className = "delib-art-actions";
        if (isLiveModeNow()) {
          const makeBtn = (dec, koLbl, enLbl) => {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = `cs-btn cs-btn-sm${curDec === dec ? " is-selected" : ""}`;
            btn.setAttribute("data-action-surface", "none");
            btn.setAttribute("data-action-risk", "write");
            btn.setAttribute(
              "data-ut-title",
              delibT("토론 실효성(ROI) 평가로만 기록되며 실제 리소스/규칙을 자동 변경하지 않습니다", "Records ROI evaluation only; never mutates live rules or resources")
            );
            btn.textContent = curDec === dec ? `✓ ${delibT(koLbl, enLbl)}` : delibT(koLbl, enLbl);
            btn.addEventListener("click", () => submitDelibArtifactFeedback(session, idx, dec, btn));
            return btn;
          };
          actBar.appendChild(makeBtn("adopted", "채택", "Adopt"));
          actBar.appendChild(makeBtn("dismissed", "기각", "Dismiss"));
        }
        if (md) {
          const copyBtn = document.createElement("button");
          copyBtn.type = "button";
          copyBtn.className = "cs-btn cs-btn-sm";
          copyBtn.setAttribute("data-action-surface", "copy");
          copyBtn.textContent = delibT("초안 복사", "Copy Draft");
          copyBtn.addEventListener("click", async () => {
            try {
              await navigator.clipboard.writeText(md);
              showLocalToast(delibT("실행 초안을 클립보드에 복사했습니다.", "Copied draft to clipboard."));
            } catch (_) {
              showLocalToast(delibT("클립보드 복사 권한을 확인해 주세요.", "Clipboard copy unavailable."));
            }
          });
          actBar.appendChild(copyBtn);
        }
        const deepLink = resolveDelibArtifactLink(a, session);
        if (deepLink) {
          const lk = document.createElement("a");
          lk.className = "cs-btn cs-btn-sm";
          lk.href = deepLink.href;
          lk.setAttribute("data-action-surface", "navigate");
          lk.textContent = deepLink.label;
          actBar.appendChild(lk);
        }
        const chatBtn = document.createElement("button");
        chatBtn.type = "button";
        chatBtn.className = "cs-btn cs-btn-sm";
        chatBtn.setAttribute("data-action-surface", "chat");
        chatBtn.textContent = delibT("채팅에서 검토", "Review in Chat");
        chatBtn.addEventListener("click", () => {
          closeDelibDrawer();
          openDelibChatWithDraft(session, a);
        });
        actBar.appendChild(chatBtn);

        card.appendChild(actBar);
        listEl.appendChild(card);
      });

      if (focusCard) {
        setTimeout(() => {
          try { focusCard.scrollIntoView({ behavior: "smooth", block: "start" }); } catch (_e) { /* noop */ }
        }, 60);
      }
    }

    function buildFullPromptPlainText(session) {
      if (!session) return "";
      const turns = Array.isArray(session.turns) ? session.turns : [];
      const lines = [
        `# ${delibPickBi(session.title_ko, session.title_en) || session.id}`,
        `Model: ${session.model_used || "t0-deterministic-grounded"} | Input: ${session.prompt_tokens || 0} | Output: ${session.completion_tokens || 0} | Total: ${session.total_tokens || 0}`,
        ""
      ];
      turns.forEach((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        if (!pa && pTok === 0 && cTok === 0) return;
        const disp = (Number(t.turn_index) || 0) + 1;
        const model = (pa && pa.model) || session.model_used || "deterministic";
        lines.push(`=== Turn #${disp} · ${t.speaker_agent} (${t.turn_kind}) | Model: ${model} | In: ${pTok} / Out: ${cTok} / Total: ${pTok + cTok} ===`);
        if (pa && pa.captured) {
          lines.push("[SYSTEM PROMPT]");
          lines.push(String(pa.system_prompt || ""));
          lines.push("[USER PROMPT]");
          lines.push(String(pa.user_prompt || ""));
        } else {
          lines.push("[INPUT FACTS SNAPSHOT (legacy turn before verbatim prompt capture)]");
          lines.push(JSON.stringify(t.fact_snapshot || {}, null, 2));
        }
        lines.push("");
      });
      return lines.join("\n");
    }

    function renderDelibPromptInspector(session, focusTurnIdx) {
      const metaEl = document.getElementById("delibPromptMeta");
      const listEl = document.getElementById("delibPromptList");
      delibClearEl(metaEl);
      delibClearEl(listEl);
      if (!session || !listEl) {
        if (listEl) {
          const empty = document.createElement("div");
          empty.className = "delib-help-note";
          empty.textContent = delibT("먼저 좌측에서 토론 세션을 선택해 주세요.", "Select a deliberation session first.");
          listEl.appendChild(empty);
        }
        return;
      }

      const turns = Array.isArray(session.turns) ? session.turns : [];
      if (metaEl) {
        const mPill = document.createElement("span");
        mPill.className = "cs-delib-model-pill";
        mPill.textContent = session.model_used || delibT("결정론 규칙", "Deterministic");
        metaEl.appendChild(mPill);

        const tokSpan = document.createElement("span");
        tokSpan.textContent = delibT(
          `입력 ${delibFmtNum(session.prompt_tokens || 0)} · 출력 ${delibFmtNum(session.completion_tokens || 0)} · 합계 ${delibFmtNum(session.total_tokens || 0)} 토큰`,
          `Input ${delibFmtNum(session.prompt_tokens || 0)} · Output ${delibFmtNum(session.completion_tokens || 0)} · Total ${delibFmtNum(session.total_tokens || 0)} tok`
        );
        metaEl.appendChild(tokSpan);
      }

      const promptTurns = turns.filter((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        return !!(pa || (Number(t.prompt_tokens) || 0) > 0 || (Number(t.completion_tokens) || 0) > 0);
      });

      if (promptTurns.length === 0) {
        const empty = document.createElement("div");
        empty.className = "delib-help-note";
        empty.textContent = delibT(
          "이 토론은 LLM을 호출하지 않고 결정론 규칙(0 토큰)으로만 완료되었습니다.",
          "This deliberation completed via deterministic rules (0 LLM tokens)."
        );
        listEl.appendChild(empty);
        return;
      }

      promptTurns.forEach((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        const disp = (Number(t.turn_index) || 0) + 1;
        const isFocus = focusTurnIdx != null && Number(t.turn_index) === Number(focusTurnIdx);

        const card = document.createElement("article");
        card.className = `delib-prompt-card${isFocus ? " is-focus-turn" : ""}`;
        card.id = `delibPromptCard-${t.turn_index}`;

        const head = document.createElement("div");
        head.className = "delib-prompt-card-head";

        const left = document.createElement("div");
        left.className = "cs-delib-tok-pills";
        const sp = document.createElement("strong");
        sp.style.color = "var(--cs-text)";
        sp.textContent = `#${disp} · ${t.speaker_agent} (${delibTurnKindLabel(t.turn_kind)})`;
        left.appendChild(sp);

        const mp = document.createElement("span");
        mp.className = "cs-delib-model-pill";
        mp.textContent = delibShortModel((pa && pa.model) || session.model_used);
        left.appendChild(mp);

        const tk = document.createElement("span");
        tk.textContent = delibT(
          `입력 ${delibFmtNum(pTok)} · 출력 ${delibFmtNum(cTok)} · 합계 ${delibFmtNum(pTok + cTok)}`,
          `In ${delibFmtNum(pTok)} · Out ${delibFmtNum(cTok)} · Total ${delibFmtNum(pTok + cTok)}`
        );
        left.appendChild(tk);
        head.appendChild(left);

        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.className = "cs-btn cs-btn-sm";
        copyBtn.setAttribute("data-action-surface", "copy");
        copyBtn.textContent = delibT("복사", "Copy");
        copyBtn.addEventListener("click", () => {
          const textToCopy = pa && pa.captured
            ? `[SYSTEM]\n${pa.system_prompt || ""}\n\n[USER]\n${pa.user_prompt || ""}`
            : JSON.stringify(t.fact_snapshot || {}, null, 2);
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(textToCopy).catch(() => {});
          }
          showLocalToast(delibT(`#${disp} 프롬프트가 복사되었습니다.`, `Copied prompt for turn #${disp}.`));
        });
        head.appendChild(copyBtn);
        card.appendChild(head);

        const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
        if (pa && pa.captured) {
          const sysTitle = delibT("System 프롬프트 (역할·안전 규칙)", "System Prompt (Role & Safety Rules)");
          const usrTitle = delibT("User 프롬프트 (실측 데이터·토론 초안)", "User Prompt (Measured Facts & Draft)");
          const sysText = String(pa.system_prompt || "");
          const usrText = String(pa.user_prompt || "");
          if (codeMod && typeof codeMod.createBlock === "function") {
            card.appendChild(codeMod.createBlock(sysText, "prompt", { title: sysTitle, maxHeight: "280px", wrap: true, compact: true }));
            card.appendChild(codeMod.createBlock(usrText, "prompt", { title: usrTitle, maxHeight: "280px", wrap: true, compact: true }));
          } else {
            const sysLbl = document.createElement("p");
            sysLbl.className = "delib-prompt-label";
            sysLbl.textContent = sysTitle;
            card.appendChild(sysLbl);
            const sysPre = document.createElement("pre");
            sysPre.className = "delib-prompt-pre";
            sysPre.textContent = sysText;
            card.appendChild(sysPre);
            const usrLbl = document.createElement("p");
            usrLbl.className = "delib-prompt-label";
            usrLbl.textContent = usrTitle;
            card.appendChild(usrLbl);
            const usrPre = document.createElement("pre");
            usrPre.className = "delib-prompt-pre";
            usrPre.textContent = usrText;
            card.appendChild(usrPre);
          }
        } else {
          const note = document.createElement("p");
          note.className = "delib-help-note";
          note.textContent = delibT(
            "프롬프트 원문 저장 기능 이전 기록입니다. 이 턴에 전달된 실측 입력 데이터(fact_snapshot) 원문을 표시합니다. 새 토론을 1회 실행하면 System·User 전체 프롬프트 원문이 자동 저장됩니다.",
            "Recorded prior to verbatim prompt capture. Showing the exact measured input facts snapshot; new deliberations automatically capture full System & User prompts."
          );
          card.appendChild(note);

          const factJson = JSON.stringify(t.fact_snapshot || {}, null, 2);
          if (codeMod && typeof codeMod.createBlock === "function") {
            card.appendChild(codeMod.createBlock(factJson, "json", { title: "fact_snapshot", maxHeight: "280px", compact: true }));
          } else {
            const factPre = document.createElement("pre");
            factPre.className = "delib-prompt-pre";
            factPre.textContent = factJson;
            card.appendChild(factPre);
          }
        }

        listEl.appendChild(card);
      });

      if (focusTurnIdx != null) {
        setTimeout(() => {
          const el = document.getElementById(`delibPromptCard-${focusTurnIdx}`);
          if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
        }, 60);
      }
    }

    function delibT(ko, en) {
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
        return window.fdaiV4I18n.t(ko, en);
      }
      return ko;
    }

    function delibFmtNum(n) {
      if (typeof n !== "number" || !Number.isFinite(n)) return "-";
      return n.toLocaleString();
    }

    function delibCadLabel(cad) {
      const m = DELIB_CADENCE_META[cad];
      return m ? delibT(m.ko, m.en) : String(cad || "-");
    }

    function delibCatLabel(cat) {
      const m = DELIB_CATEGORY_META[cat];
      return m ? delibT(m.ko, m.en) : String(cat || "-");
    }

    function delibTurnKindLabel(kind) {
      const m = DELIB_TURN_KIND_META[kind];
      return m ? delibT(m.ko, m.en) : String(kind || "");
    }

    function normalizeDelibTargetRoute(raw) {
      const s = String(raw || "").trim();
      if (!s || !s.startsWith("/") || s.startsWith("//") || s.includes("#tab=")) return "";
      if (s === "/governance/approvals" || s.startsWith("/governance/approvals?")) {
        return s.replace("/governance/approvals", "/operations/hil-queue");
      }
      if (s === "/agents/deliberations" || s.startsWith("/agents/deliberations?")) {
        return "/agents/agent-activity?view=deliberations";
      }
      return s;
    }

    function delibBuildSampleData() {
      const nowIso = new Date().toISOString();
      const s1 = {
        id: "sample-delib-cost-01",
        title_ko: "[주간 토론] 스케일인 후보 및 PostgreSQL HA 비용·신뢰성 균형 검토 (Sample)",
        title_en: "[Weekly Review] Scale-in Candidates & PostgreSQL HA Cost-Reliability Tradeoff (Sample)",
        cadence: "weekly",
        category: "cost",
        trigger_kind: "sample",
        status: "completed",
        consensus_state: "aligned",
        model_used: "sample-preview",
        moderator_agent: "Odin",
        participants: ["Odin", "Freyr", "Njord", "Heimdall", "Bragi"],
        mentioned_agents: ["Njord"],
        summary_ko: "Freyr가 유휴 워크로드 스케일인 후보를 검토하던 중 Odin 중재로 @Njord에게 월간 비용 절감 추정치와 예약 인스턴스 영향을 조회하고, Heimdall과 HA 여력을 교차 확인했습니다. 모든 권고는 읽기 전용 초안이며 운영자 승인 전 자동 실행되지 않습니다.",
        summary_en: "While reviewing scale-in candidates, Freyr requested monthly cost and RI impact via Odin-mediated @Njord mention and cross-checked HA headroom with Heimdall. All recommendations remain read-only drafts.",
        evidence_refs: ["inventory:aks-nodepool", "metric:cpu-p95-7d", "slo:availability-99.9"],
        artifacts: [
          {
            kind: "approval_draft",
            title_ko: "용량 적정화 사전 검증 초안 (Var 검토)",
            title_en: "Capacity Right-Sizing Preflight Draft (Var Review)",
            detail_ko: "읽기 전용 분석 초안입니다. 운영자 명시 승인 전 실행되지 않습니다.",
            detail_en: "Read-only draft derived from deliberation. Never executes without human approval.",
            target_agent: "Var",
            target_route: "/operations/hil-queue",
            read_only_draft: true
          }
        ],
        prompt_tokens: 0,
        completion_tokens: 0,
        total_tokens: 0,
        cost_microusd: 0,
        mention_count: 1,
        round_count: 3,
        duration_ms: 42,
        created_at: nowIso,
        completed_at: nowIso,
        turns: [
          {
            turn_index: 0,
            round_no: 1,
            speaker_agent: "Odin",
            turn_kind: "opening",
            reply_to_turn: null,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "주간 토론을 개시합니다. 읽기 전용 오프패스 경계 내에서 스케일인 후보와 비용·안정성 균형을 검토합니다. 모든 @멘션은 Odin 중재를 통해 1-hop 사실 조회로 제한합니다.",
            body_en: "Opening Weekly Review under strict read-only off-path boundaries. All @mentions are Odin-mediated 1-hop fact queries.",
            evidence_refs: ["scope:sample-subscription"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 1,
            round_no: 2,
            speaker_agent: "Freyr",
            turn_kind: "mention_request",
            reply_to_turn: 0,
            mentioned_agent: "Njord",
            mention_intent: "scale_in_cost_impact",
            body_ko: "최근 7일간 저사용 워커 노드 2대가 스케일인 후보로 식별되었습니다. @Njord 에게 현재 SKU 기준 예상 월간 절감액과 예약 인스턴스(RI) 영향을 사실 조회 요청합니다.",
            body_en: "Two low-utilization worker nodes surfaced over 7 days. Requesting @Njord for SKU-grounded monthly savings and RI impact.",
            evidence_refs: ["metric:cpu-p95-7d", "inventory:aks-nodepool"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 2,
            round_no: 2,
            speaker_agent: "Njord",
            turn_kind: "mention_response",
            reply_to_turn: 1,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "[Odin 중재 @Njord 응답] 해당 노드풀은 종량제(Pay-As-You-Go) 비중이 65%로 1대 축소 시 약 14~18% 절감이 예상되며 RI 약정 침해는 없습니다. 단, 최종 축소 전 Heimdall의 피크 슬롯 여력 확인이 선행되어야 합니다.",
            body_en: "[Odin-mediated @Njord response] Node pool is 65% PAYG; scaling down 1 node yields ~14-18% savings with no RI penalty. Confirm peak headroom with Heimdall first.",
            evidence_refs: ["finops:payg-ratio", "finops:ri-coverage"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 3,
            round_no: 3,
            speaker_agent: "Heimdall",
            turn_kind: "critique",
            reply_to_turn: 2,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "피크 트래픽(평일 09:00~11:00) 기준 최소 가용성 2노드 유지가 필요합니다. 1노드 축소는 야간 배치 외 시간대 드라이런 및 롤백 조건 확정 후 Var 승인을 거쳐 진행할 것을 권고합니다.",
            body_en: "Peak weekday window (09:00-11:00) requires >=2 active nodes. Recommend dry-run + rollback criteria and Var approval before any change.",
            evidence_refs: ["slo:availability-99.9"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 4,
            round_no: 3,
            speaker_agent: "Bragi",
            turn_kind: "summary",
            reply_to_turn: 3,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "Freyr가 유휴 워크로드 스케일인 후보를 검토하던 중 Odin 중재로 @Njord에게 월간 비용 절감 추정치와 예약 인스턴스 영향을 조회하고, Heimdall과 HA 여력을 교차 확인했습니다.",
            body_en: "While reviewing scale-in candidates, Freyr queried @Njord via Odin mediation and cross-checked HA headroom with Heimdall.",
            evidence_refs: ["delib-draft://cost/scale-in-review"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          }
        ]
      };
      return { sessions: [s1], details: { [s1.id]: s1 } };
    }

    function delibClearEl(el) {
      if (!el) return;
      while (el.firstChild) el.removeChild(el.firstChild);
    }

    function delibMakeBadge(text, tone) {
      const sp = document.createElement("span");
      sp.className = `cs-badge tone-${tone || "neutral"}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      sp.appendChild(dot);
      sp.appendChild(document.createTextNode(text));
      return sp;
    }

    function renderDelibPolicyAndBudget() {
      const pill = document.getElementById("delibBudgetPill");
      const usage = delibState.usage;
      const policy = delibState.policy;
      const budget = policy && policy.budget ? policy.budget : null;
      const presets = delibState.presets || (delibState.calibration && delibState.calibration.presets) || null;

      if (pill) {
        delibClearEl(pill);
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        pill.appendChild(dot);
        if (!isLiveModeNow()) {
          pill.className = "cs-badge tone-human";
          pill.appendChild(document.createTextNode(delibT("Sample 미리보기", "Sample Preview")));
        } else if (usage && budget) {
          const cap = Number(budget.monthly_token_cap) || 0;
          const used = Number(usage.monthly_tokens) || 0;
          const pct = cap > 0 ? Math.min(100, Math.round((used / cap) * 100)) : 0;
          pill.className = pct >= 85 ? "cs-badge tone-human" : "cs-badge tone-live";
          pill.appendChild(document.createTextNode(
            delibT(
              `월간 예산 ${delibFmtNum(used)} / ${delibFmtNum(cap)} (${pct}%)`,
              `Monthly Budget ${delibFmtNum(used)} / ${delibFmtNum(cap)} (${pct}%)`
            )
          ));
        } else {
          pill.className = "cs-badge tone-neutral";
          pill.appendChild(document.createTextNode(delibT("토큰 예산 미측정", "Budget Not Measured")));
        }
      }

      if (policy && !delibState.policyDirty) {
        const setChk = (id, v) => { const el = document.getElementById(id); if (el) el.checked = !!v; };
        const setVal = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.value = String(v); };
        setChk("delibPolEnabled", policy.enabled);
        setChk("delibPolMentionsEn", !policy.mentions || policy.mentions.enabled !== false);
        if (policy.cadences) {
          if (policy.cadences.morning) {
            const m = policy.cadences.morning;
            setChk("delibCadMorningEn", m.enabled);
            setVal("delibCadMorningTime", `${delibPad2(m.hour ?? 9)}:${delibPad2(m.minute ?? 0)}`);
          }
          if (policy.cadences.weekly) {
            const w = policy.cadences.weekly;
            setChk("delibCadWeeklyEn", w.enabled);
            setVal("delibCadWeeklyDay", (w.weekday === 0 ? 7 : w.weekday) ?? 1);
            setVal("delibCadWeeklyTime", `${delibPad2(w.hour ?? 10)}:${delibPad2(w.minute ?? 0)}`);
          }
          if (policy.cadences.monthly) {
            const mo = policy.cadences.monthly;
            setChk("delibCadMonthlyEn", mo.enabled);
            setVal("delibCadMonthlyDay", mo.day ?? 1);
            setVal("delibCadMonthlyTime", `${delibPad2(mo.hour ?? 10)}:${delibPad2(mo.minute ?? 0)}`);
          }
          if (policy.cadences.situational) {
            const s = policy.cadences.situational;
            setChk("delibCadSitEn", s.enabled);
            setVal("delibCadSitWait", s.unanswered_wait_minutes ?? 15);
            setVal("delibCadSitCooldown", s.cooldown_minutes ?? 60);
          }
        }
        const catMap = policy.categories || {};
        document.querySelectorAll("[data-delib-cat]").forEach((cb) => {
          const k = cb.getAttribute("data-delib-cat");
          cb.checked = catMap[k] !== false;
        });
        setVal("delibPolFocusNote", policy.custom_focus_note || "");
        if (budget) {
          setVal("delibDailyLimitInput", budget.daily_token_cap);
          setVal("delibMonthlyLimitInput", budget.monthly_token_cap);
          setVal("delibReservePctInput", budget.emergency_reserve_pct);
          delibState.selectedPreset = budget.preset || "recommended";
          delibState.selectedSessionCap = Number(budget.session_token_cap) || 6000;
        }
        if (policy.mentions && policy.mentions.max_mentions_per_session != null) {
          delibState.selectedMaxMentions = Number(policy.mentions.max_mentions_per_session) || 4;
        }
        if (policy.escalation) {
          setChk("delibEscEnabled", policy.escalation.enabled !== false);
          setChk("delibEscMixed", policy.escalation.prefer_mixed_model_critic !== false);
          setChk("delibEscConflict", policy.escalation.escalate_on_conflict !== false);
          if (policy.escalation.max_escalation_budget_pct != null) {
            setVal("delibEscMaxPct", policy.escalation.max_escalation_budget_pct);
          }
        }
      }

      const roiBlock = document.getElementById("delibRoiBlock");
      const roiStrip = document.getElementById("delibRoiStrip");
      if (roiBlock && roiStrip) {
        const roi = delibState.roi;
        if (roi && Number(roi.operational_sessions || 0) > 0) {
          roiBlock.hidden = false;
          delibClearEl(roiStrip);
          const rateTxt = roi.adoption_rate_pct != null ? `${roi.adoption_rate_pct}%` : delibT("미평가", "N/A");
          const cards = [
            {
              l: delibT("초안 채택률", "Adoption"),
              v: `${rateTxt} (${Number(roi.adopted_count || 0)}/${Number(roi.adopted_count || 0) + Number(roi.dismissed_count || 0)})`
            },
            {
              l: delibT("상위·혼합 검증", "Mixed/Esc"),
              v: delibT(`${Number(roi.escalated_or_mixed_sessions || 0)}건`, `${Number(roi.escalated_or_mixed_sessions || 0)}`)
            },
            {
              l: delibT("이견 탐지", "Conflicts"),
              v: delibT(`${Number(roi.conflicts_detected || 0)}건`, `${Number(roi.conflicts_detected || 0)}`)
            }
          ];
          cards.forEach((c) => {
            const box = document.createElement("div");
            box.className = "delib-roi-card";
            const sp = document.createElement("span");
            sp.textContent = c.l;
            const st = document.createElement("strong");
            st.textContent = c.v;
            box.appendChild(sp);
            box.appendChild(st);
            roiStrip.appendChild(box);
          });
        } else {
          roiBlock.hidden = true;
        }
      }

      if (usage && budget) {
        const dTxt = document.getElementById("delibDailyUsageText");
        const mTxt = document.getElementById("delibMonthlyUsageText");
        const dBar = document.getElementById("delibDailyBarFill");
        const mBar = document.getElementById("delibMonthlyBarFill");
        const dCap = Number(budget.daily_token_cap) || 0;
        const mCap = Number(budget.monthly_token_cap) || 0;
        const dUsed = Number(usage.daily_tokens) || 0;
        const mUsed = Number(usage.monthly_tokens) || 0;
        const dPct = dCap > 0 ? Math.min(100, Math.round((dUsed / dCap) * 100)) : 0;
        const mPct = mCap > 0 ? Math.min(100, Math.round((mUsed / mCap) * 100)) : 0;
        if (dTxt) dTxt.textContent = `${delibFmtNum(dUsed)} / ${delibFmtNum(dCap)} (${dPct}%)`;
        if (mTxt) mTxt.textContent = `${delibFmtNum(mUsed)} / ${delibFmtNum(mCap)} (${mPct}%)`;
        if (dBar) dBar.style.width = `${dPct}%`;
        if (mBar) mBar.style.width = `${mPct}%`;
      }

      if (presets) {
        const setText = (id, t) => { const el = document.getElementById(id); if (el) el.textContent = t; };
        const fmtPreset = (p) => {
          const usd = p.est_monthly_cost_microusd != null ? ` · ~${delibFmtUsd(p.est_monthly_cost_microusd)}/mo` : "";
          return delibT(
            `일 ${delibFmtNum(p.daily_token_cap)} · 월 ${delibFmtNum(p.monthly_token_cap)}${usd}`,
            `${delibFmtNum(p.daily_token_cap)}/d · ${delibFmtNum(p.monthly_token_cap)}/mo${usd}`
          );
        };
        if (presets.minimum) setText("delibPresetMinVal", fmtPreset(presets.minimum));
        if (presets.recommended) setText("delibPresetRecVal", fmtPreset(presets.recommended));
        if (presets.maximum) setText("delibPresetMaxVal", fmtPreset(presets.maximum));
      }

      const calMeta = document.getElementById("delibCalibMeta");
      const calWrap = document.getElementById("delibCalibSamplesWrap");
      const calBody = document.getElementById("delibCalibSamplesBody");
      if (calMeta && delibState.calibration) {
        const c = delibState.calibration;
        const modeTxt = c.live_llm_used
          ? delibT(`실제 LLM 실측 (${c.model_used})`, `Live LLM Measured (${c.model_used})`)
          : delibT("기준선 추정치 (LLM 미연결 시)", "Baseline Estimate (LLM offline)");
        const samples = Array.isArray(c.samples) ? c.samples : [];
        const byCad = {};
        samples.forEach((sm) => { byCad[sm.cadence] = sm.total_tokens; });
        calMeta.textContent = delibT(
          `실측 기준: ${modeTxt} · 오전 ${delibFmtNum(byCad.morning)} / 주간 ${delibFmtNum(byCad.weekly)} / 월간 ${delibFmtNum(byCad.monthly)} / 상황 ${delibFmtNum(byCad.situational)} 토큰`,
          `Calibration: ${modeTxt} · Morning ${delibFmtNum(byCad.morning)} / Weekly ${delibFmtNum(byCad.weekly)} / Monthly ${delibFmtNum(byCad.monthly)} / Situational ${delibFmtNum(byCad.situational)} tokens`
        );
        if (calWrap && calBody) {
          delibClearEl(calBody);
          calWrap.hidden = samples.length === 0;
          samples.forEach((sm) => {
            const tr = document.createElement("tr");
            const cells = [
              delibCadLabel(sm.cadence),
              delibCatLabel(sm.category),
              `${delibFmtNum(sm.total_tokens)} (${delibFmtNum(sm.prompt_tokens)}+${delibFmtNum(sm.completion_tokens)})`,
              `@${sm.mention_count ?? 0}`,
              `${((Number(sm.duration_ms) || 0) / 1000).toFixed(2)}s`,
              sm.cost_microusd != null ? `~${delibFmtUsd(sm.cost_microusd)}` : "-"
            ];
            cells.forEach((txt) => {
              const td = document.createElement("td");
              td.textContent = txt;
              tr.appendChild(td);
            });
            calBody.appendChild(tr);
          });
        }
      }

      document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
        const on = btn.getAttribute("data-delib-preset") === delibState.selectedPreset;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }

    function syncDelibFocusClasses() {
      const focus = delibState.focusAgent || "";
      document.querySelectorAll("#delibParticipantsLine .delib-part-btn").forEach((b) => {
        const ag = b.getAttribute("data-delib-focus-agent") || "";
        const on = !!focus && ag === focus;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      document.querySelectorAll("#delibTurnList .cs-delib-turn").forEach((li) => {
        const sp = li.getAttribute("data-speaker") || "";
        li.classList.toggle("is-focused", !!focus && sp === focus);
        li.classList.toggle("is-dimmed", !!focus && sp !== focus);
      });
    }

    function openDelibDrawer(mode, focusIdx, opts) {
      const options = opts || {};
      const bd = document.getElementById("delibDrawerBackdrop");
      const pol = document.getElementById("delibPolicyPanel");
      const run = document.getElementById("delibRunConfirm");
      const prm = document.getElementById("delibPromptInspector");
      const drf = document.getElementById("delibDraftInspector");
      const tabPol = document.getElementById("delibDrawerTabPolicy");
      const tabRun = document.getElementById("delibDrawerTabRun");
      const tabDrf = document.getElementById("delibDrawerTabDrafts");
      const tabPrm = document.getElementById("delibDrawerTabPrompts");
      const title = document.getElementById("delibDrawerTitle");
      const sub = document.getElementById("delibDrawerSub");
      const m = mode === "run" ? "run" : mode === "prompts" ? "prompts" : mode === "drafts" ? "drafts" : "policy";
      delibState.drawerMode = m;
      delibState.pendingDtab = "";
      if (!options.skipUrlSync) {
        syncAgentUrlParams({ dtab: m });
      }
      if (pol) pol.hidden = m !== "policy";
      if (run) run.hidden = m !== "run";
      if (drf) drf.hidden = m !== "drafts";
      if (prm) prm.hidden = m !== "prompts";
      if (tabPol) { tabPol.classList.toggle("is-active", m === "policy"); tabPol.setAttribute("aria-selected", String(m === "policy")); }
      if (tabRun) { tabRun.classList.toggle("is-active", m === "run"); tabRun.setAttribute("aria-selected", String(m === "run")); }
      if (tabDrf) { tabDrf.classList.toggle("is-active", m === "drafts"); tabDrf.setAttribute("aria-selected", String(m === "drafts")); }
      if (tabPrm) { tabPrm.classList.toggle("is-active", m === "prompts"); tabPrm.setAttribute("aria-selected", String(m === "prompts")); }
      if (title) {
        title.textContent = m === "run"
          ? delibT("지금 1회 토론 실행", "Run 1 Deliberation Now")
          : m === "drafts"
            ? delibT("산출물 초안 검토 (읽기 전용)", "Review Proposed Drafts (Read-Only)")
            : m === "prompts"
              ? delibT("전체 LLM 프롬프트 · 토큰 상세", "Full LLM Prompts & Token Audit")
              : delibT("토론 주기 · 토큰 예산 설정", "Deliberation Schedule & Token Budget");
      }
      if (sub) {
        sub.textContent = m === "run"
          ? delibT("읽기 전용 오프패스 토론을 즉시 시작합니다. Azure 리소스는 변경되지 않습니다.", "Start an off-path read-only deliberation now. Zero Azure mutations.")
          : m === "drafts"
            ? delibT("에이전트가 제안한 Rego 규칙·런북·사전점검 초안을 넓게 검토하고 복사·채택하거나 관련 규칙·리소스로 이동합니다.", "Review proposed Rego rules, runbooks, and preflight checklists in full, copy or evaluate them, or jump to linked rules and resources.")
            : m === "prompts"
              ? delibT("각 에이전트 발언에 사용된 모델, 입력·출력 토큰 수, System·User 프롬프트 원문을 투명하게 확인합니다.", "Inspect the exact model, input/output tokens, and System/User prompts for each turn.")
              : delibT("오프패스 읽기 전용 토론 주기, 허용 주제, 실측 기반 토큰 한도를 관리합니다.", "Configure cadences, allowed categories, and empirically calibrated token caps.");
      }
      if (m === "prompts") {
        const curSess = delibState.detailCache.get(delibState.selectedId) || null;
        renderDelibPromptInspector(curSess, focusIdx);
      } else if (m === "drafts") {
        const curSess = delibState.detailCache.get(delibState.selectedId) || null;
        renderDelibDraftInspector(curSess, focusIdx);
      }
      if (bd) bd.hidden = false;
      document.getElementById("delibPolicyToggleBtn")?.setAttribute("aria-expanded", String(m === "policy"));
      document.getElementById("delibRunToggleBtn")?.setAttribute("aria-expanded", String(m === "run"));
      if (m === "policy" && isLiveModeNow() && !delibState.policy) {
        fetchDeliberationsOverview(true, { silent: true });
      }
      if (m === "run") document.getElementById("delibRunCadence")?.focus();
      else if (m === "drafts") document.getElementById("delibDrawerCloseBtn")?.focus();
      else if (m === "prompts") document.getElementById("delibCopyAllPromptsBtn")?.focus();
      else document.getElementById("delibPolEnabled")?.focus();
    }

    function closeDelibDrawer(opts) {
      const options = opts || {};
      const bd = document.getElementById("delibDrawerBackdrop");
      const prevMode = delibState.drawerMode;
      delibState.drawerMode = "";
      delibState.pendingDtab = "";
      if (!options.skipUrlSync) {
        syncAgentUrlParams({ dtab: null });
      }
      if (bd) bd.hidden = true;
      document.getElementById("delibPolicyToggleBtn")?.setAttribute("aria-expanded", "false");
      document.getElementById("delibRunToggleBtn")?.setAttribute("aria-expanded", "false");
      if (prevMode === "run") document.getElementById("delibRunToggleBtn")?.focus();
      else if (prevMode === "policy") document.getElementById("delibPolicyToggleBtn")?.focus();
    }

    function startDelibRunProgress() {
      const bar = document.getElementById("delibLiveProgress");
      const txt = document.getElementById("delibLiveProgressText");
      if (!bar || !txt) return;
      const steps = [
        delibT("1/4 · Odin이 관측 근거를 수집해 토론을 개회하고 있습니다...", "1/4 · Odin is opening the deliberation with observed telemetry..."),
        delibT("2/4 · 담당 전문 에이전트가 핵심 리스크와 개선안을 분석하고 있습니다...", "2/4 · Lead specialist is analyzing key risks and recommendations..."),
        delibT("3/4 · Odin 중재 하에 관련 에이전트 @멘션 교차 확인을 진행 중입니다...", "3/4 · Running Odin-mediated @mention cross-checks..."),
        delibT("4/4 · 교차 검토 및 Bragi 최종 요약·SHA-256 감사 봉인을 마무리 중입니다...", "4/4 · Finalizing peer critique, Bragi summary, and SHA-256 audit seal...")
      ];
      let idx = 0;
      txt.textContent = steps[0];
      bar.hidden = false;
      if (delibState.runProgressTimer) clearTrackedAgentsInterval(delibState.runProgressTimer);
      delibState.runProgressTimer = trackAgentsInterval(setInterval(() => {
        idx = Math.min(steps.length - 1, idx + 1);
        txt.textContent = steps[idx];
      }, 2800));
    }

    function stopDelibRunProgress() {
      if (delibState.runProgressTimer) {
        clearTrackedAgentsInterval(delibState.runProgressTimer);
        delibState.runProgressTimer = null;
      }
      const bar = document.getElementById("delibLiveProgress");
      if (bar) bar.hidden = true;
    }

