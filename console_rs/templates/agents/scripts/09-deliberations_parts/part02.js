    function renderDelibSessionDetail(s, opts) {
      const forceRender = !!(opts && opts.force);
      const badgesEl = document.getElementById("delibDetailBadges");
      const titleEl = document.getElementById("delibDetailTitle");
      const metaEl = document.getElementById("delibDetailMeta");
      const statsEl = document.getElementById("delibDetailStats");
      const sumBox = document.getElementById("delibSummaryBox");
      const artBlock = document.getElementById("delibArtifactsBlock");
      const risksBlock = document.getElementById("delibRisksBlock");
      const sumText = document.getElementById("delibSummaryText");
      const risksEl = document.getElementById("delibRisksList");
      const recsEl = document.getElementById("delibRecsList");
      const artRow = document.getElementById("delibArtifactsRow");
      const partLine = document.getElementById("delibParticipantsLine");
      const roundJumps = document.getElementById("delibRoundJumps");
      const turnList = document.getElementById("delibTurnList");
      const chatViewport = document.getElementById("delibChatViewport");

      if (!s || !s.id) {
        const emptySig = `empty|${delibIsEn() ? "en" : "ko"}`;
        if (!forceRender && delibState.lastDetailSig === emptySig) return;
        delibState.lastDetailSig = emptySig;
        delibState.renderedSessionId = "";
        delibClearEl(badgesEl);
        delibClearEl(statsEl);
        delibClearEl(turnList);
        delibClearEl(partLine);
        delibClearEl(roundJumps);
        if (sumBox) sumBox.hidden = true;
        if (artBlock) artBlock.hidden = true;
        if (risksBlock) risksBlock.hidden = true;
        if (titleEl) titleEl.textContent = delibT(
          "토론 세션을 선택하거나 1회 토론을 실행하세요",
          "Select a deliberation session or run one now"
        );
        if (metaEl) metaEl.textContent = delibT(
          "좌측 목록에서 토론을 선택하면 참여 에이전트 대화방, @멘션 교차 확인, Bragi 요약을 확인할 수 있습니다.",
          "Select a deliberation on the left to open the agent group chat, @mention cross-checks, and Bragi summary."
        );
        return;
      }

      const turns = Array.isArray(s.turns) ? s.turns : [];
      const langKey = delibIsEn() ? "en" : "ko";
      const fbMapForSig = (delibState.roi && delibState.roi.feedback_by_session && delibState.roi.feedback_by_session[s.id]) || {};
      const fbSig = Object.keys(fbMapForSig).sort().map((k) => `${k}:${fbMapForSig[k] && fbMapForSig[k].decision}`).join(",");
      const detailSig = `${s.id}|${turns.length}|${s.transcript_sha256 || ""}|${fbSig}|${langKey}`;
      // Zero-Flicker Guard: never wipe DOM or reset scroll when session content & locale are unchanged!
      if (!forceRender && delibState.lastDetailSig === detailSig) {
        syncDelibFocusClasses();
        return;
      }
      const sessionChanged = delibState.renderedSessionId !== s.id;
      if (sessionChanged) {
        delibState.focusAgent = "";
        delibState.escalateArmedUntil = 0;
      }
      const prevScrollTop = chatViewport ? chatViewport.scrollTop : 0;
      delibState.lastDetailSig = detailSig;
      delibState.renderedSessionId = s.id;

      const isLiveLlm = !!(s.model_used && s.model_used !== "deterministic-fallback" && s.model_used !== "sample-preview");
      delibClearEl(badgesEl);
      if (badgesEl) {
        const cadTone = (DELIB_CADENCE_META[s.cadence] && DELIB_CADENCE_META[s.cadence].tone) || "neutral";
        badgesEl.appendChild(delibMakeBadge(delibCadLabel(s.cadence), cadTone));
        badgesEl.appendChild(delibMakeBadge(delibCatLabel(s.category), "neutral"));
        const lastTurn = turns.length > 0 ? turns[turns.length - 1] : null;
        const parentId = lastTurn && lastTurn.fact_snapshot && lastTurn.fact_snapshot.parent_session_id;
        if (parentId && typeof parentId === "string") {
          const pLink = document.createElement("button");
          pLink.type = "button";
          pLink.className = "delib-round-btn";
          pLink.textContent = delibT("↳ 이전 세션", "↳ Prior");
          pLink.setAttribute("data-ut-title", parentId);
          pLink.addEventListener("click", () => {
            delibState.selectedId = parentId;
            renderDeliberationsPane();
            loadDeliberationDetail(parentId);
          });
          badgesEl.appendChild(pLink);
        }
      }
      const fullTitle = delibPickBi(s.title_ko, s.title_en) || s.id;
      if (titleEl) {
        titleEl.textContent = fullTitle;
        titleEl.setAttribute("data-ut-tip", fullTitle);
      }
      if (metaEl) {
        const started = s.created_at ? H.timestamp(s.created_at) : "-";
        const mod = s.moderator_agent || "Odin";
        const modelShort = isLiveLlm ? delibShortModel(s.model_used) : delibT("T0·T1", "T0/T1");
        const fullSha = s.transcript_sha256 ? String(s.transcript_sha256) : "";
        const timeEl = document.createElement("time");
        if (s.created_at) {
          timeEl.setAttribute("data-fdai-reltime", String(s.created_at));
          timeEl.setAttribute("datetime", String(s.created_at));
          timeEl.title = String(s.created_at);
        }
        timeEl.textContent = started;
        const nodes = [
          document.createTextNode(delibT(`중재 ${mod} · ${modelShort} · `, `Mod ${mod} · ${modelShort} · `)),
          timeEl
        ];
        if (fullSha) {
          const shaEl = document.createElement("span");
          shaEl.setAttribute("data-ut-tip", fullSha);
          shaEl.textContent = ` · ${fullSha.slice(0, 10)}…`;
          nodes.push(shaEl);
        }
        metaEl.replaceChildren(...nodes);
      }
      delibClearEl(statsEl);
      if (statsEl) {
        const modelRow = document.createElement("div");
        modelRow.className = "delib-tok-meta-row";
        const mp = document.createElement("span");
        mp.className = "cs-delib-model-pill";
        mp.textContent = s.model_used || delibT("결정론 규칙", "Deterministic T0");
        modelRow.appendChild(mp);
        const durTag = document.createElement("span");
        durTag.className = "ag-tj-kind-tag";
        const secStr = `${((Number(s.duration_ms) || 0) / 1000).toFixed(2)}s`;
        const costPart = s.cost_microusd > 0 ? ` · ~${delibFmtUsd(s.cost_microusd)}` : "";
        durTag.textContent = `${secStr}${costPart}`;
        modelRow.appendChild(durTag);
        statsEl.appendChild(modelRow);

        const kpiGrid = document.createElement("div");
        kpiGrid.className = "delib-tok-kpis";
        [
          { lbl: delibT("입력 토큰", "Input"), val: delibFmtNum(s.prompt_tokens || 0) },
          { lbl: delibT("출력 토큰", "Output"), val: delibFmtNum(s.completion_tokens || 0) },
          { lbl: delibT("합계 토큰", "Total"), val: delibFmtNum(s.total_tokens || 0) }
        ].forEach((k) => {
          const box = document.createElement("div");
          box.className = "delib-tok-kpi";
          const sp = document.createElement("span");
          sp.textContent = k.lbl;
          const st = document.createElement("strong");
          st.textContent = k.val;
          box.appendChild(sp);
          box.appendChild(st);
          kpiGrid.appendChild(box);
        });
        statsEl.appendChild(kpiGrid);

        const subRow = document.createElement("div");
        subRow.className = "delib-tok-meta-row";
        [
          delibT(`발언 ${turns.length || s.round_count || 0}턴`, `${turns.length || s.round_count || 0} turns`),
          delibT(`@멘션 ${s.mention_count || 0}회`, `${s.mention_count || 0} @mentions`)
        ].forEach((txt) => {
          const chip = document.createElement("span");
          chip.className = "ag-tj-kind-tag";
          chip.textContent = txt;
          subRow.appendChild(chip);
        });
        statsEl.appendChild(subRow);
      }

      if (sumBox) {
        sumBox.hidden = false;
        const summaryStr = delibPickBi(s.summary_ko, s.summary_en) || delibT("요약 없음", "No summary");
        if (sumText) sumText.textContent = summaryStr;
      }

      const hotBlock = document.getElementById("delibHotBlock");
      const hotCard = document.getElementById("delibHotCard");
      if (hotBlock && hotCard) {
        const hotTurn = [...turns].reverse().find((t) => t && t.fact_snapshot && t.fact_snapshot.hot_meta);
        const hm = hotTurn && hotTurn.fact_snapshot.hot_meta;
        if (hm) {
          hotBlock.hidden = false;
          delibClearEl(hotCard);
          const convPct = `${Math.round((Number(hm.recurrent_convergence) || 0) * 100)}%`;
          // RT-DELIB-91: Prefer freshly settled live ROI Brier EMA over historical turn snapshot
          const liveBrierVal = (delibState.roi && delibState.roi.hot_rolling_brier_ema != null)
            ? Number(delibState.roi.hot_rolling_brier_ema).toFixed(4)
            : (hotTurn.fact_snapshot.hot_rolling_brier_ema != null
              ? Number(hotTurn.fact_snapshot.hot_rolling_brier_ema).toFixed(4)
              : delibT("미측정", "Unmeasured"));
          const dgCnt = Number(hotTurn.fact_snapshot.hot_downgrades_count || 0);
          const digestShort = hm.receipt_digest ? String(hm.receipt_digest).slice(0, 12) : "-";
          const items = [
            { l: delibT("합의 수렴도", "Consensus Convergence"), v: `${convPct} · ${hm.awareness_ignited ? delibT("수렴 충족", "Converged") : delibT("검토 보류", "Pending")}` },
            { l: delibT("관성 패턴 차단", "Inertia Guard"), v: hm.hot_zombie_habit_veto ? delibT("발동 · 재검토 전환", "Triggered · Re-evaluated") : delibT("정상", "Clear") },
            { l: delibT("신뢰도 하향 보정", "Confidence Adjustment"), v: delibT(`${dgCnt}건`, `${dgCnt}`) },
            { l: delibT("예측 정확도 오차", "Calibration Error"), v: `${liveBrierVal} · #${digestShort}` }
          ];
          items.forEach((it) => {
            const box = document.createElement("div");
            box.className = "delib-hot-card";
            const sp = document.createElement("span");
            sp.textContent = it.l;
            const st = document.createElement("strong");
            st.textContent = it.v;
            if (hm.receipt_digest) st.setAttribute("data-ut-title", `HOT receipt_digest: ${hm.receipt_digest}`);
            box.appendChild(sp);
            box.appendChild(st);
            hotCard.appendChild(box);
          });
        } else {
          hotBlock.hidden = true;
        }
      }
      const evList = Array.isArray(s.evidence_refs) ? s.evidence_refs : [];
      if (risksBlock) risksBlock.hidden = false;
      delibClearEl(risksEl);
      if (risksEl) {
        if (evList.length === 0) {
          const emptyEv = document.createElement("div");
          emptyEv.className = "delib-help-note";
          emptyEv.textContent = delibT("참고한 점검 항목 없음", "No referenced items");
          risksEl.appendChild(emptyEv);
        } else {
          evList.forEach((ev) => {
            risksEl.appendChild(createDelibEvidenceCardEl(ev));
          });
        }
      }
      const artList = Array.isArray(s.artifacts) ? s.artifacts : [];
      const fbMap = (delibState.roi && delibState.roi.feedback_by_session && delibState.roi.feedback_by_session[s.id]) || {};
      if (artBlock) artBlock.hidden = false;
      delibClearEl(recsEl);
      if (recsEl) {
        recsEl.hidden = artList.length > 0;
        if (artList.length === 0) {
          const li = document.createElement("li");
          li.textContent = delibT("읽기 전용 관찰 유지 (자동 변경 없음)", "Maintain read-only observation (zero auto-mutation)");
          recsEl.appendChild(li);
        }
      }
      const briefDraftsBtn = document.getElementById("delibBriefDraftsBtn");
      if (briefDraftsBtn) {
        briefDraftsBtn.hidden = artList.length === 0;
        briefDraftsBtn.textContent = delibT(`초안 ${artList.length}건 보기`, `View ${artList.length} Drafts`);
      }
      delibClearEl(artRow);
      if (artRow) {
        artRow.hidden = artList.length === 0;
        artList.forEach((a, idx) => {
          const title = delibPickBi(a.title_ko, a.title_en) || a.kind || "Draft";
          const desc = humanizeDelibArtifactNotice(a);
          const md = String(a.content_md || "").trim();
          const curDec = fbMap[String(idx)] && fbMap[String(idx)].decision ? fbMap[String(idx)].decision : "";

          const card = document.createElement("div");
          card.className = "delib-art-card";

          const headRow = document.createElement("div");
          headRow.className = "delib-art-head";
          const tSpan = document.createElement("span");
          tSpan.className = "delib-art-title";
          tSpan.textContent = title;
          headRow.appendChild(tSpan);
          const agTag = document.createElement("span");
          agTag.className = "ag-tj-kind-tag";
          agTag.textContent = delibArtifactKindLabel(a.kind);
          headRow.appendChild(agTag);
          card.appendChild(headRow);

          if (desc) {
            const p = document.createElement("p");
            p.className = "delib-art-desc";
            p.textContent = desc;
            card.appendChild(p);
          }

          const actBar = document.createElement("div");
          actBar.className = "delib-art-actions";

          const viewBtn = document.createElement("button");
          viewBtn.type = "button";
          viewBtn.className = "cs-btn cs-btn-sm";
          viewBtn.setAttribute("data-action-surface", "sidebar");
          viewBtn.textContent = delibT("초안 보기", "View Draft");
          viewBtn.addEventListener("click", () => openDelibDrawer("drafts", idx));
          actBar.appendChild(viewBtn);

          if (isLiveModeNow()) {
            const makeFbBtn = (decision, koLbl, enLbl) => {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.className = `cs-btn cs-btn-sm${curDec === decision ? " is-selected" : ""}`;
              btn.setAttribute("data-action-surface", "none");
              btn.setAttribute("data-action-risk", "write");
              btn.setAttribute(
                "data-ut-title",
                delibT("토론 실효성(ROI) 평가로만 기록되며 자동 실행/등록되지 않습니다", "Records ROI evaluation only; never auto-mutates or auto-queues")
              );
              btn.textContent = curDec === decision ? `✓ ${delibT(koLbl, enLbl)}` : delibT(koLbl, enLbl);
              btn.addEventListener("click", () => submitDelibArtifactFeedback(s, idx, decision, btn));
              return btn;
            };
            actBar.appendChild(makeFbBtn("adopted", "채택", "Adopt"));
            actBar.appendChild(makeFbBtn("dismissed", "기각", "Dismiss"));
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
                showLocalToast(delibT("실행 초안을 클립보드에 복사했습니다.", "Copied executable draft to clipboard."));
              } catch (_) {
                showLocalToast(delibT("클립보드 복사 권한을 확인해 주세요.", "Clipboard copy unavailable."));
              }
            });
            actBar.appendChild(copyBtn);
          }

          const deepLink = resolveDelibArtifactLink(a, s);
          if (deepLink) {
            const link = document.createElement("a");
            link.className = "cs-btn cs-btn-sm";
            link.href = deepLink.href;
            link.setAttribute("data-action-surface", "navigate");
            link.textContent = deepLink.label;
            actBar.appendChild(link);
          }

          card.appendChild(actBar);
          artRow.appendChild(card);
        });
      }

      if (partLine) {
        delibClearEl(partLine);
        const parts = Array.isArray(s.participants) ? s.participants : [];
        parts.forEach((pName) => {
          const ag = AGENT_MAP[pName];
          const pBtn = document.createElement("button");
          pBtn.type = "button";
          pBtn.className = "delib-part-btn";
          pBtn.setAttribute("data-delib-focus-agent", pName);
          pBtn.setAttribute("aria-pressed", "false");
          pBtn.setAttribute(
            "data-ut-title",
            delibT(`${pName} 발언만 강조 (다시 클릭 시 해제)`, `Highlight ${pName} messages (click again to clear)`)
          );
          if (ag && ag.id) {
            const img = document.createElement("img");
            img.src = `/agent-icons/${ag.id}.svg`;
            img.alt = "";
            img.width = 14;
            img.height = 14;
            pBtn.appendChild(img);
          }
          pBtn.appendChild(document.createTextNode(pName));
          pBtn.addEventListener("click", () => {
            delibState.focusAgent = delibState.focusAgent === pName ? "" : pName;
            syncDelibFocusClasses();
          });
          partLine.appendChild(pBtn);
        });
      }

      delibClearEl(roundJumps);
      const uniqueRounds = [...new Set(turns.map((t) => Number(t.round_no) || 1))].sort((a, b) => a - b);
      if (roundJumps) {
        uniqueRounds.forEach((rNo) => {
          const rb = document.createElement("button");
          rb.type = "button";
          rb.className = "delib-round-btn";
          rb.textContent = rNo === 1
            ? delibT("R1 현황", "R1 Brief")
            : rNo === 2
              ? delibT("R2 @멘션", "R2 @Mentions")
              : rNo === 3
                ? delibT("R3 검토·요약", "R3 Critique")
                : rNo === 4
                  ? delibT("R4 중재·요약", "R4 Arbitration")
                  : `R${rNo}`;
          rb.addEventListener("click", () => {
            const sep = document.getElementById(`delibRoundSep-${rNo}`);
            if (sep) sep.scrollIntoView({ behavior: "smooth", block: "start" });
          });
          roundJumps.appendChild(rb);
        });
      }

      delibClearEl(turnList);
      if (!turnList) return;

      const turnByIdx = new Map();
      const responderByAgent = new Map();
      turns.forEach((t) => {
        turnByIdx.set(Number(t.turn_index), t);
        if (t.turn_kind === "mention_response" && t.speaker_agent) {
          responderByAgent.set(`${t.speaker_agent}:${t.reply_to_turn ?? ""}`, t.turn_index);
          if (!responderByAgent.has(t.speaker_agent)) {
            responderByAgent.set(t.speaker_agent, t.turn_index);
          }
        }
      });

      const jumpToTurn = (targetIdx) => {
        if (targetIdx == null) return;
        const targetEl = document.getElementById(`delibTurnIdx-${targetIdx}`);
        if (!targetEl) return;
        targetEl.scrollIntoView({ behavior: "smooth", block: "center" });
        targetEl.classList.add("is-flash");
        setTimeout(() => targetEl.classList.remove("is-flash"), 1400);
      };

      const DELIB_INLINE_TOKEN_RE = /(@(?:Odin|Thor|Forseti|Huginn|Heimdall|Vidar|Var|Bragi|Saga|Mimir|Muninn|Norns|Njord|Freyr|Loki)\b|\*\*[^*\n]{2,120}\*\*|`[^`\n]{2,64}`|\b(?:(?:compute|object-storage|network|postgres|key-vault|aks|security|storage|identity)\.[a-z0-9._-]{3,48}|(?:fdai|vm|aks|rg|apim|kv|st|nsg|vnet|pg|acr|law|sub)-[a-z0-9][a-z0-9._-]{1,40})\b|\d+(?:\.\d+)?(?:건|개|%|ms|초|분|시간|일|배|USD|\$))/g;

      const makeInlineCode = (rawToken) => {
        const clean = String(rawToken || "").trim();
        const code = document.createElement("code");
        code.className = "cs-delib-inline-code";
        code.textContent = clean;
        return code;
      };

      const appendRichInline = (container, text, currentTurn, depth = 0) => {
        const str = String(text || "");
        let last = 0;
        let m;
        // Per-call RegExp instance avoids shared /g lastIndex corruption during recursive bold parsing
        const re = new RegExp(DELIB_INLINE_TOKEN_RE.source, "g");
        while ((m = re.exec(str)) !== null) {
          if (m.index > last) {
            container.appendChild(document.createTextNode(str.slice(last, m.index)));
          }
          const tok = m[0];
          if (tok.startsWith("@")) {
            const agName = tok.slice(1);
            const isResp = currentTurn.turn_kind === "mention_response";
            const targetIdx = isResp
              ? (currentTurn.reply_to_turn != null ? currentTurn.reply_to_turn : null)
              : (responderByAgent.get(`${agName}:${currentTurn.turn_index}`) ?? responderByAgent.get(agName));
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cs-mention-chip";
            btn.textContent = tok;
            btn.setAttribute(
              "data-ut-title",
              targetIdx != null
                ? delibT(`${agName} 발언 #${Number(targetIdx) + 1}로 이동`, `Jump to ${agName} turn #${Number(targetIdx) + 1}`)
                : delibT(`${agName} 멘션`, `Mention ${agName}`)
            );
            if (targetIdx != null) {
              btn.addEventListener("click", () => jumpToTurn(targetIdx));
            }
            container.appendChild(btn);
          } else if (tok.startsWith("**") && tok.endsWith("**") && depth < 3) {
            const strong = document.createElement("strong");
            appendRichInline(strong, tok.slice(2, -2), currentTurn, depth + 1);
            container.appendChild(strong);
          } else if (tok.startsWith("`") && tok.endsWith("`")) {
            container.appendChild(makeInlineCode(tok.slice(1, -1)));
          } else if (/^(?:(?:compute|object-storage|network|postgres|key-vault|aks|security|storage|identity)\.|(?:fdai|vm|aks|rg|apim|kv|st|nsg|vnet|pg|acr|law|sub)-)/i.test(tok)) {
            container.appendChild(makeInlineCode(tok));
          } else {
            const numEm = document.createElement("span");
            numEm.className = "cs-delib-num-em";
            numEm.textContent = tok;
            container.appendChild(numEm);
          }
          last = m.index + tok.length;
        }
        if (last < str.length) {
          container.appendChild(document.createTextNode(str.slice(last)));
        }
      };

      const renderStructuredDelibBody = (container, prose, currentTurn) => {
        const raw = String(prose || "").trim();
        if (!raw) return null;

        const rawLines = raw.split(/\n+/).map((l) => l.trim()).filter(Boolean);
        const blocks = [];
        let pendingList = null;

        const flushList = () => {
          if (pendingList && pendingList.childElementCount > 0) {
            blocks.push(pendingList);
          }
          pendingList = null;
        };

        const appendParagraphsFromText = (txt) => {
          const cleanTxt = String(txt || "").trim();
          if (!cleanTxt) return;
          if (cleanTxt.length >= 220) {
            const splitParts = cleanTxt
              .split(/(?<=(?:다|요|니다|임|됨|함)\.|[.!?])\s+/)
              .map((x) => x.trim())
              .filter(Boolean);
            if (splitParts.length >= 3) {
              for (let i = 0; i < splitParts.length; i += 2) {
                const p = document.createElement("p");
                p.className = "cs-delib-rich-p";
                appendRichInline(p, splitParts.slice(i, i + 2).join(" "), currentTurn);
                blocks.push(p);
              }
              return;
            }
          }
          const p = document.createElement("p");
          p.className = "cs-delib-rich-p";
          appendRichInline(p, cleanTxt, currentTurn);
          blocks.push(p);
        };

        rawLines.forEach((line) => {
          // 1) Markdown heading line (## / ### / ####)
          const hMatch = /^#{1,4}\s+(.+)$/.exec(line);
          if (hMatch) {
            flushList();
            const h = document.createElement("div");
            h.className = "cs-delib-rich-h";
            appendRichInline(h, hMatch[1].trim(), currentTurn);
            blocks.push(h);
            return;
          }

          // 2) Inline circled-number summary list (e.g. "핵심 요약: ① ... ② ... ③ ...")
          const circledMarks = line.match(/[①-⑩]/g);
          if (circledMarks && circledMarks.length >= 2) {
            flushList();
            const firstIdx = line.search(/[①-⑩]/);
            const prefix = line.slice(0, firstIdx).replace(/[:：]\s*$/, "").trim();
            if (prefix) {
              const h = document.createElement("div");
              h.className = "cs-delib-rich-h";
              appendRichInline(h, prefix, currentTurn);
              blocks.push(h);
            }
            const ol = document.createElement("ol");
            ol.className = "cs-delib-rich-list";
            const parts = line.slice(firstIdx).split(/(?=[①-⑩])/).map((x) => x.replace(/^[①-⑩]\s*/, "").trim()).filter(Boolean);
            parts.forEach((item) => {
              const li = document.createElement("li");
              appendRichInline(li, item, currentTurn);
              ol.appendChild(li);
            });
            if (ol.childElementCount > 0) blocks.push(ol);
            return;
          }

          // 3) Bullet or numbered list item line
          const bulletMatch = /^(?:[-•*]|[①-⑩])\s+(.+)$/.exec(line);
          const numMatch = /^(?:\d+[.)]|\(\d+\))\s+(.+)$/.exec(line);
          if (bulletMatch || numMatch) {
            const wantedTag = numMatch ? "OL" : "UL";
            if (!pendingList || pendingList.tagName !== wantedTag) {
              flushList();
              pendingList = document.createElement(wantedTag === "OL" ? "ol" : "ul");
              pendingList.className = "cs-delib-rich-list";
            }
            const li = document.createElement("li");
            appendRichInline(li, (bulletMatch ? bulletMatch[1] : numMatch[1]).trim(), currentTurn);
            pendingList.appendChild(li);
            return;
          }

          // 4) Regular prose line
          flushList();
          appendParagraphsFromText(line);
        });
        flushList();

        if (blocks.length === 0) return null;

        // Fold only genuinely long messages (> 960 chars and > 3 blocks) to keep reading uninterrupted
        if (raw.length > 960 && blocks.length > 3) {
          blocks.slice(0, 3).forEach((b) => container.appendChild(b));
          const extraWrap = document.createElement("div");
          extraWrap.className = "delib-body-extra";
          extraWrap.hidden = true;
          const extraBlocks = blocks.slice(3);
          extraBlocks.forEach((b) => extraWrap.appendChild(b));
          extraWrap.setAttribute("data-hidden-blocks", String(extraBlocks.length));
          container.appendChild(extraWrap);
          return extraWrap;
        }
        blocks.forEach((b) => container.appendChild(b));
        return null;
      };

      const roundLabel = (rNo) => {
        if (rNo === 1) return delibT("Round 1 · 개회 및 현황 분석", "Round 1 · Opening & Assessment");
        if (rNo === 2) return delibT("Round 2 · @멘션 교차 확인", "Round 2 · @Mention Cross-Check");
        if (rNo === 3) return delibT("Round 3 · 이종 모델 교차 비평 및 검토", "Round 3 · Mixed-Model Peer Critique");
        if (rNo === 4) return delibT("Round 4 · Odin 이견 중재 판정 및 Bragi 최종 요약", "Round 4 · Odin Conflict Arbitration & Bragi Summary");
        return delibT(`Round ${rNo} · 심층 토론`, `Round ${rNo} · Deep Discussion`);
      };

      let lastRound = -1;
      turns.forEach((t) => {
        const rNo = Number(t.round_no) || 1;
        if (rNo !== lastRound) {
          lastRound = rNo;
          const sep = document.createElement("li");
          sep.className = "cs-delib-round-sep";
          sep.id = `delibRoundSep-${rNo}`;
          sep.setAttribute("role", "separator");
          sep.textContent = roundLabel(rNo);
          turnList.appendChild(sep);
        }

        const displayNo = (Number(t.turn_index) || 0) + 1;
        const isOperatorTurn = !!(t && t.fact_snapshot && t.fact_snapshot.operator_intervention);
        const kindCls = isOperatorTurn
          ? " is-operator-msg"
          : t.turn_kind === "opening"
            ? " is-opening"
            : t.turn_kind === "mention_response"
              ? " is-mention-reply"
              : t.turn_kind === "summary"
                ? " is-summary"
                : "";
        const li = document.createElement("li");
        li.className = `cs-delib-turn delib-turn-item${kindCls}`;
        li.id = `delibTurnIdx-${t.turn_index}`;
        li.tabIndex = 0;
        li.setAttribute("role", "listitem");
        li.setAttribute("aria-label", delibT(`${t.speaker_agent || "에이전트"} 발언 #${displayNo}`, `${t.speaker_agent || "Agent"} turn #${displayNo}`));
        li.setAttribute("data-turn-idx", String(t.turn_index));
        li.setAttribute("data-speaker", t.speaker_agent || "");

        const avatarWrap = document.createElement("span");
        avatarWrap.className = "cs-delib-avatar";
        const agInfo = AGENT_MAP[t.speaker_agent];
        if (agInfo && agInfo.id) {
          const img = document.createElement("img");
          img.src = `/agent-icons/${agInfo.id}.svg`;
          img.alt = t.speaker_agent || "";
          img.width = 20;
          img.height = 20;
          avatarWrap.appendChild(img);
        } else {
          avatarWrap.textContent = String(t.speaker_agent || "A").slice(0, 1);
        }
        li.appendChild(avatarWrap);

        // Elevated neutral message bubble (zero colored left/top accent rails)
        const bubble = document.createElement("div");
        bubble.className = "cs-delib-bubble";

        const head = document.createElement("div");
        head.className = "cs-delib-turn-head";

        const speaker = document.createElement("span");
        speaker.className = "cs-delib-turn-speaker";
        speaker.textContent = isOperatorTurn
          ? delibT("운영자 · Var 중재", "Operator · Var Mediated")
          : (t.speaker_agent || "Agent");
        head.appendChild(speaker);

        if (!isOperatorTurn && agInfo && agInfo.shortRole) {
          const role = document.createElement("span");
          role.className = "cs-delib-turn-meta";
          role.textContent = agInfo.shortRole;
          head.appendChild(role);
        }

        // Keep turn header clean (3 core signals: speaker+role, single primary stance/stage badge, #turn+time)
        const paHead = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const isArbTurn = !!(t && t.fact_snapshot && t.fact_snapshot.conflict_arbitration);
        const stMap = {
          support: delibT("동의", "Support"),
          challenge: delibT("이견 제기", "Challenge"),
          qualify: delibT("조건부", "Qualified"),
          abstain: delibT("판단 보류", "Abstain")
        };
        const primaryTag = document.createElement("span");
        if (paHead && paHead.stance && !isOperatorTurn) {
          primaryTag.className = `cs-delib-stance-chip${paHead.stance === "challenge" ? " is-challenge" : ""}`;
          const confPct = typeof paHead.confidence === "number" ? ` ${Math.round(paHead.confidence * 100)}%` : "";
          const stageHint = isArbTurn ? delibT("이견 중재", "Arbitration") : delibTurnKindLabel(t.turn_kind);
          primaryTag.textContent = `${stMap[paHead.stance] || paHead.stance}${confPct}`;
          if (stageHint) primaryTag.setAttribute("data-ut-title", stageHint);
        } else {
          primaryTag.className = "ag-tj-kind-tag";
          primaryTag.textContent = isOperatorTurn
            ? delibT("실시간 개입", "Live Intervention")
            : isArbTurn
              ? delibT("Odin 이견 중재", "Conflict Arbitration")
              : delibTurnKindLabel(t.turn_kind);
        }
        head.appendChild(primaryTag);

        // Collect secondary verification/bidding metadata for the collapsible footer disclosure
        const verifyItems = [];
        const floorBids = t && t.fact_snapshot && Array.isArray(t.fact_snapshot.floor_bids) ? t.fact_snapshot.floor_bids : [];
        if (floorBids.length > 0) {
          const bidSummary = floorBids.slice(0, 3).map((b) => `${b.agent} ${Math.round((Number(b.urgency) || 0) * 100)}%`).join(" · ");
          const winReason = delibPickBi(
            t.fact_snapshot.winning_bid_reason_ko || (floorBids[0] && floorBids[0].reason_ko),
            t.fact_snapshot.winning_bid_reason_en || (floorBids[0] && floorBids[0].reason_en)
          );
          verifyItems.push({
            label: delibT("발언 우선순위 선정", "Floor Selection"),
            detail: winReason ? `${bidSummary} (${winReason})` : bidSummary
          });
        }
        if (paHead && paHead.escalated) {
          verifyItems.push({
            label: delibT("교차·상위 모델 재검토", "Cross-Model Escalation"),
            detail: paHead.escalation_reason
              ? String(paHead.escalation_reason)
              : delibT("교차 모델 검증으로 분석을 보강했습니다.", "Verified with cross-model escalation.")
          });
        }
        const hotBind = t && t.fact_snapshot && t.fact_snapshot.hot_turn_binding;
        if (hotBind) {
          const dg = !!hotBind.subtractive_downgraded;
          const convVal = Math.round((Number(hotBind.h2_convergence) || 0) * 100);
          const s1Val = Math.round((Number(hotBind.s1_confidence) || 0) * 100);
          const driftVal = Math.round((Number(hotBind.drift_linf) || 0) * 100);
          verifyItems.push({
            label: dg ? delibT("신뢰도 하향 보정", "Confidence Adjusted") : delibT("합의 수렴 검증", "Consensus Verification"),
            detail: dg
              ? delibT(`근거 편차(${driftVal}%)로 신뢰도를 보수적으로 조정했습니다 (초기 ${s1Val}% · 수렴 ${convVal}%).`, `Confidence conservatively adjusted due to evidence drift (${driftVal}% · initial ${s1Val}% · convergence ${convVal}%).`)
              : delibT(`합의 수렴도 ${convVal}% (초기 신뢰도 ${s1Val}% · 감산 검증 통과).`, `Consensus convergence ${convVal}% (initial ${s1Val}% · subtractive guard passed).`)
          });
        }

        const timeMeta = document.createElement("span");
        timeMeta.className = "cs-delib-turn-meta";
        timeMeta.style.marginLeft = "auto";
        const clock = t.created_at ? H.localClock(t.created_at) : "";
        timeMeta.appendChild(document.createTextNode(`#${displayNo}`));
        if (clock) {
          timeMeta.appendChild(document.createTextNode(" · "));
          const turnTime = document.createElement("time");
          if (t.created_at) {
            turnTime.setAttribute("data-fdai-reltime", String(t.created_at));
            turnTime.setAttribute("datetime", String(t.created_at));
            turnTime.title = String(t.created_at);
          }
          turnTime.textContent = clock;
          timeMeta.appendChild(turnTime);
        }
        head.appendChild(timeMeta);
        bubble.appendChild(head);

        // Show reply quote only for @mention responses or non-adjacent turns (avoid repeating the immediately preceding turn)
        const isNonAdjacentReply = t.reply_to_turn != null && (
          Number(t.reply_to_turn) !== Number(t.turn_index) - 1 || t.turn_kind === "mention_response"
        );
        if (isNonAdjacentReply) {
          const parentTurn = turnByIdx.get(Number(t.reply_to_turn));
          if (parentTurn) {
            const pText = delibPickBi(parentTurn.body_ko, parentTurn.body_en)
              .replace(/`([^`\n]+)`/g, "$1")
              .replace(/\s+/g, " ")
              .trim();
            const excerpt = pText.length > 68 ? `${pText.slice(0, 68)}…` : pText;
            const qBtn = document.createElement("button");
            qBtn.type = "button";
            qBtn.className = "cs-delib-reply-quote";
            qBtn.textContent = `↳ ${parentTurn.speaker_agent} #${Number(parentTurn.turn_index) + 1} · ${excerpt}`;
            qBtn.setAttribute(
              "data-ut-title",
              delibT(`${parentTurn.speaker_agent}의 #${Number(parentTurn.turn_index) + 1} 발언으로 이동`, `Jump to ${parentTurn.speaker_agent} message #${Number(parentTurn.turn_index) + 1}`)
            );
            qBtn.addEventListener("click", () => jumpToTurn(parentTurn.turn_index));
            bubble.appendChild(qBtn);
          }
        }

        const body = document.createElement("div");
        body.className = "cs-delib-turn-body delib-body-structured";
        const prose = delibPickBi(t.body_ko, t.body_en);
        const extraWrap = renderStructuredDelibBody(body, prose, t);
        bubble.appendChild(body);
        if (extraWrap) {
          const hiddenBlocks = Number(extraWrap.getAttribute("data-hidden-blocks") || 1);
          const moreLbl = delibT(`추가 분석 ${hiddenBlocks}개 단락 더 보기`, `Show ${hiddenBlocks} more sections`);
          const lessLbl = delibT("추가 분석 접기", "Hide additional analysis");
          const expBtn = document.createElement("button");
          expBtn.type = "button";
          expBtn.className = "cs-btn cs-btn-sm cs-delib-expand-btn";
          expBtn.setAttribute("aria-expanded", "false");
          expBtn.setAttribute("data-more-label", moreLbl);
          expBtn.setAttribute("data-less-label", lessLbl);
          expBtn.setAttribute("aria-label", `${t.speaker_agent || delibT("에이전트", "Agent")} #${displayNo} ${moreLbl}`);
          expBtn.textContent = moreLbl;
          expBtn.addEventListener("click", () => {
            const willExpand = extraWrap.hidden;
            extraWrap.hidden = !willExpand;
            expBtn.setAttribute("aria-expanded", String(willExpand));
            expBtn.textContent = willExpand ? lessLbl : moreLbl;
          });
          bubble.appendChild(expBtn);
        }

        const mentionedTarget = String(t.mentioned_agent || "").trim();
        if (mentionedTarget && !prose.includes(`@${mentionedTarget}`)) {
          const isResp = t.turn_kind === "mention_response";
          const mRow = document.createElement("div");
          mRow.className = "delib-turn-mentions";
          const lbl = document.createElement("span");
          lbl.className = "cs-delib-turn-meta";
          lbl.textContent = isResp
            ? delibT("Odin 중재 응답 대상:", "Odin-mediated reply to:")
            : delibT("Odin 중재 멘션 조회:", "Odin-mediated mention:");
          mRow.appendChild(lbl);
          const targetIdx = isResp
            ? (t.reply_to_turn != null ? t.reply_to_turn : null)
            : (responderByAgent.get(`${mentionedTarget}:${t.turn_index}`) ?? responderByAgent.get(mentionedTarget));
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "cs-mention-chip";
          const intentHuman = humanizeDelibMentionIntent(t.mention_intent);
          const intentHint = intentHuman ? ` · ${intentHuman}` : "";
          chip.textContent = targetIdx != null ? `@${mentionedTarget} → #${Number(targetIdx) + 1}${intentHint}` : `@${mentionedTarget}${intentHint}`;
          chip.setAttribute(
            "data-ut-title",
            isResp
              ? delibT(`${mentionedTarget} 요청 턴으로 이동`, `Jump to ${mentionedTarget} request turn`)
              : delibT(`${mentionedTarget} 응답 턴으로 이동`, `Jump to ${mentionedTarget} response turn`)
          );
          chip.addEventListener("click", () => jumpToTurn(targetIdx));
          mRow.appendChild(chip);
          bubble.appendChild(mRow);
        }

        if (t.turn_kind === "summary" && (artList.length > 0 || evList.length > 0)) {
          const sumActs = document.createElement("div");
          sumActs.className = "delib-bragi-actions";
          // Group representative drafts by kind (max 3) and open the spacious Draft Viewer drawer instead of unrelated bare routes
          const seenKinds = new Set();
          artList.forEach((a, idx) => {
            const k = String(a.kind || "draft");
            if (seenKinds.has(k) || seenKinds.size >= 3) return;
            seenKinds.add(k);
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cs-btn cs-btn-sm";
            btn.setAttribute("data-action-surface", "sidebar");
            btn.setAttribute("data-ut-title", delibPickBi(a.title_ko, a.title_en) || delibArtifactKindLabel(k));
            btn.textContent = delibT(`${delibArtifactKindLabel(k)} 보기`, `View ${delibArtifactKindLabel(k)}`);
            btn.addEventListener("click", () => openDelibDrawer("drafts", idx));
            sumActs.appendChild(btn);
          });
          if (artList.length > 1) {
            const allBtn = document.createElement("button");
            allBtn.type = "button";
            allBtn.className = "cs-btn cs-btn-sm";
            allBtn.setAttribute("data-action-surface", "sidebar");
            allBtn.textContent = delibT(`전체 초안 ${artList.length}건 검토`, `Review All ${artList.length} Drafts`);
            allBtn.addEventListener("click", () => openDelibDrawer("drafts", 0));
            sumActs.appendChild(allBtn);
          }
          // Add up to 2 verified deep links to actual existing rule/resource from evidence_refs
          const addedHrefs = new Set();
          for (const ev of evList) {
            for (const lkInfo of resolveDelibEvidenceLinks(ev)) {
              if (addedHrefs.has(lkInfo.href) || addedHrefs.size >= 2) continue;
              if (!lkInfo.href.includes("?item=") && !lkInfo.href.includes("?q=")) continue;
              addedHrefs.add(lkInfo.href);
              const lk = document.createElement("a");
              lk.className = "cs-btn cs-btn-sm";
              lk.href = lkInfo.href;
              lk.setAttribute("data-action-surface", "navigate");
              lk.textContent = lkInfo.label;
              sumActs.appendChild(lk);
            }
          }
          if (sumActs.childElementCount > 0) bubble.appendChild(sumActs);
        }

        // Per-Turn Footer: Model & Exact Numeric Tokens + Prompt Inspector Trigger + Humanized Reference Data
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        const totTok = pTok + cTok;
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const turnModel = (pa && pa.model) || (totTok > 0 ? s.model_used : "");

        const foot = document.createElement("div");
        foot.className = "cs-delib-turn-foot";

        const tokWrap = document.createElement("span");
        tokWrap.className = "cs-delib-tok-pills";
        const modelChip = document.createElement("span");
        modelChip.className = "cs-delib-model-pill";
        modelChip.textContent = totTok > 0
          ? delibShortModel(turnModel)
          : delibT("결정론 규칙", "Deterministic T0");
        if (turnModel && totTok > 0) modelChip.setAttribute("data-ut-title", turnModel);
        tokWrap.appendChild(modelChip);

        const tokNum = document.createElement("span");
        tokNum.textContent = totTok > 0
          ? delibT(`${delibFmtNum(totTok)} tok`, `${delibFmtNum(totTok)} tok`)
          : delibT("0 토큰", "0 tok");
        if (totTok > 0) {
          tokNum.setAttribute(
            "data-ut-title",
            delibT(
              `입력 ${delibFmtNum(pTok)} · 출력 ${delibFmtNum(cTok)} · 합계 ${delibFmtNum(totTok)}`,
              `In ${delibFmtNum(pTok)} · Out ${delibFmtNum(cTok)} · Total ${delibFmtNum(totTok)}`
            )
          );
        }
        tokWrap.appendChild(tokNum);
        foot.appendChild(tokWrap);

        const rightBtns = document.createElement("span");
        rightBtns.className = "cs-delib-tok-pills";
        if (totTok > 0 || (pa && pa.captured)) {
          const pBtn = document.createElement("button");
          pBtn.type = "button";
          pBtn.className = "cs-btn cs-btn-sm";
          pBtn.setAttribute("data-action-surface", "sidebar");
          pBtn.textContent = delibT("프롬프트 보기", "View Prompt");
          pBtn.addEventListener("click", () => openDelibDrawer("prompts", t.turn_index));
          rightBtns.appendChild(pBtn);
        }
        foot.appendChild(rightBtns);
        bubble.appendChild(foot);

        const delibResearchToolLabel = (toolName) => {
          if (toolName === "query_causal_impact_do" || toolName === "query_counterfactual_blast_radius") {
            return delibT("온톨로지 영향 분석", "Ontology Impact Analysis");
          }
          if (toolName === "query_governance_doc_rag") {
            return delibT("거버넌스 문서 조회", "Governance Document Search");
          }
          return delibT("운영 데이터 실측 조회", "Live DB Query");
        };

        const discRow = document.createElement("div");
        discRow.className = "cs-delib-foot-disclosures";

        const evRefs = Array.isArray(t.evidence_refs) ? t.evidence_refs : [];
        if (evRefs.length > 0) {
          const det = document.createElement("details");
          det.className = "cs-delib-ev-details";
          const sum = document.createElement("summary");
          sum.textContent = delibT(`참고 데이터 ${evRefs.length}건 ▾`, `Referenced data (${evRefs.length}) ▾`);
          det.appendChild(sum);
          const evCards = document.createElement("div");
          evCards.className = "cs-delib-ev-card-list";
          evRefs.forEach((ev) => {
            evCards.appendChild(createDelibEvidenceCardEl(ev));
          });
          det.appendChild(evCards);
          discRow.appendChild(det);
        }

        const rTrace = t && t.fact_snapshot && Array.isArray(t.fact_snapshot.research_trace) ? t.fact_snapshot.research_trace : [];
        if (rTrace.length > 0) {
          const rDet = document.createElement("details");
          rDet.className = "cs-delib-research-details";
          const totalRows = rTrace.reduce((acc, x) => acc + (Number(x.row_count) || 0), 0);
          const totalMs = rTrace.reduce((acc, x) => acc + (Number(x.elapsed_ms) || 0), 0);
          const rSum = document.createElement("summary");
          rSum.textContent = delibT(
            `리서치 조회 ${rTrace.length}건 (${totalRows}건 · ${totalMs}ms) ▾`,
            `Research (${rTrace.length} · ${totalRows} rows · ${totalMs}ms) ▾`
          );
          rDet.appendChild(rSum);
          const rUl = document.createElement("ul");
          rUl.className = "cs-delib-research-list";
          rTrace.forEach((rt) => {
            const rLi = document.createElement("li");
            rLi.className = "cs-delib-research-item";
            const headLine = document.createElement("strong");
            const kindPrefix = delibResearchToolLabel(rt.tool);
            headLine.textContent = `${kindPrefix} · ${delibPickBi(rt.summary_ko, rt.summary_en) || `${rt.tool} (${rt.row_count})`}`;
            rLi.appendChild(headLine);
            if (Array.isArray(rt.samples) && rt.samples.length > 0) {
              const sUl = document.createElement("ul");
              sUl.className = "cs-delib-research-samples";
              rt.samples.slice(0, 6).forEach((sm) => {
                const sLi = document.createElement("li");
                const rawStr = String(sm);
                const docMatch = rawStr.match(/^<untrusted_governance_doc[^>]*doc_id="([^"]*)"[^>]*authority_tier="([^"]*)"[^>]*>([\s\S]*)<\/untrusted_governance_doc>$/);
                sLi.textContent = docMatch
                  ? `[${docMatch[1]} · ${docMatch[2]}] ${docMatch[3]}`
                  : rawStr;
                sUl.appendChild(sLi);
              });
              rLi.appendChild(sUl);
            }
            rUl.appendChild(rLi);
          });
          rDet.appendChild(rUl);
          discRow.appendChild(rDet);
        }

        if (verifyItems.length > 0) {
          const vDet = document.createElement("details");
          vDet.className = "cs-delib-ev-details";
          const vSum = document.createElement("summary");
          vSum.textContent = delibT(`검증 상세 ${verifyItems.length}건 ▾`, `Verification (${verifyItems.length}) ▾`);
          vDet.appendChild(vSum);
          const vCards = document.createElement("div");
          vCards.className = "cs-delib-ev-card-list";
          verifyItems.forEach((vi) => {
            const card = document.createElement("div");
            card.className = "cs-delib-ev-card";
            const st = document.createElement("strong");
            st.textContent = vi.label;
            const sp = document.createElement("span");
            sp.textContent = vi.detail;
            card.appendChild(st);
            card.appendChild(sp);
            vCards.appendChild(card);
          });
          vDet.appendChild(vCards);
          discRow.appendChild(vDet);
        }

        if (discRow.childElementCount > 0) {
          bubble.appendChild(discRow);
        }

        li.appendChild(bubble);
        turnList.appendChild(li);
      });

      const toggleAllBtn = document.getElementById("delibToggleAllMsgsBtn");
      if (toggleAllBtn) {
        const hasFoldable = !!turnList.querySelector(".delib-body-extra");
        toggleAllBtn.hidden = !hasFoldable;
        toggleAllBtn.setAttribute("aria-pressed", "false");
        toggleAllBtn.textContent = delibT("전체 펼치기", "Expand All");
      }
      const briefBtn = document.getElementById("delibBriefToggleBtn");
      const wbEl = document.getElementById("delibWorkbench");
      if (briefBtn && wbEl) {
        const narrowNow = window.innerWidth <= 1360;
        const isBriefVis = narrowNow
          ? wbEl.classList.contains("is-brief-force-open")
          : !wbEl.classList.contains("is-brief-collapsed");
        briefBtn.setAttribute("aria-expanded", String(isBriefVis));
      }
      if (delibState.drawerMode === "drafts") {
        renderDelibDraftInspector(s, null);
      }
      syncDelibFocusClasses();
      if (chatViewport) {
        chatViewport.scrollTop = sessionChanged ? 0 : prevScrollTop;
      }
    }

    function renderDeliberationsPane(opts) {
      const forceRender = !!(opts && opts.force);
      const listEl = document.getElementById("delibSessionList");
      const cntEl = document.getElementById("delibCountLabel");
      renderDelibPolicyAndBudget();

      document.querySelectorAll("[data-delib-cad-filter]").forEach((btn) => {
        const on = btn.getAttribute("data-delib-cad-filter") === delibState.cadFilter;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });

      const calibChk = document.getElementById("delibShowCalibToggle");
      if (calibChk) calibChk.checked = !!delibState.showCalibration;

      let sessions = delibState.sessions;
      if (!isLiveModeNow()) {
        const sample = delibBuildSampleData();
        sessions = sample.sessions;
        Object.keys(sample.details).forEach((k) => delibState.detailCache.set(k, sample.details[k]));
      }

      const q = (delibState.searchQ || "").trim().toLowerCase();
      const filtered = sessions.filter((s) => {
        if (!delibState.showCalibration && s.cadence === "calibration") return false;
        if (delibState.cadFilter !== "all" && s.cadence !== delibState.cadFilter) return false;
        if (!q) return true;
        const hay = `${s.title_ko || ""} ${s.title_en || ""} ${(s.participants || []).join(" ")} ${(s.mentioned_agents || []).join(" ")} ${s.category || ""}`.toLowerCase();
        return hay.includes(q);
      });

      if (cntEl) {
        cntEl.textContent = delibT(`${filtered.length}건`, `${filtered.length} sessions`);
      }

      if (filtered.length > 0 && (!delibState.selectedId || !filtered.some((s) => s.id === delibState.selectedId))) {
        delibState.selectedId = filtered[0].id;
      }

      const langKey = delibIsEn() ? "en" : "ko";
      const listSig = `${filtered.map((s) => `${s.id}:${s.total_tokens}:${s.mention_count}`).join(",")}|${delibState.selectedId}|${delibState.cadFilter}|${delibState.showCalibration}|${q}|${langKey}|${isLiveModeNow() ? "live" : "sample"}|${delibState.loading}`;

      if (listEl && (forceRender || delibState.lastListSig !== listSig)) {
        delibState.lastListSig = listSig;
        const prevListScroll = listEl.scrollTop;
        delibClearEl(listEl);
        if (filtered.length === 0) {
          const empty = document.createElement("div");
          empty.setAttribute("role", "status");
          empty.setAttribute("aria-live", "polite");
          empty.style.padding = "18px 14px";
          empty.style.fontSize = "12px";
          empty.style.color = "var(--cs-text-soft)";
          empty.textContent = delibState.loading
            ? delibT("토론 이력을 불러오는 중입니다...", "Loading deliberation history...")
            : delibT(
                "표시할 토론이 없습니다. 필터를 조정하거나 상단 '지금 1회 토론 실행'을 눌러 보세요.",
                "No matching deliberations. Adjust filters or click 'Run 1 Deliberation Now'."
              );
          listEl.appendChild(empty);
          renderDelibSessionDetail(null, { force: forceRender });
          return;
        }

        filtered.forEach((s) => {
          const isActive = s.id === delibState.selectedId;
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `delib-sess-item${isActive ? " is-active" : ""}`;
          btn.setAttribute("data-delib-id", s.id);
          if (isActive) btn.setAttribute("aria-current", "true");

          const topRow = document.createElement("div");
          topRow.className = "delib-sess-top";
          const cadTone = (DELIB_CADENCE_META[s.cadence] && DELIB_CADENCE_META[s.cadence].tone) || "neutral";
          topRow.appendChild(delibMakeBadge(delibCadLabel(s.cadence), cadTone));
          const when = document.createElement("time");
          if (s.created_at) {
            when.setAttribute("data-fdai-reltime", String(s.created_at));
            when.setAttribute("datetime", String(s.created_at));
            when.title = String(s.created_at);
          }
          when.textContent = s.created_at ? H.localClock(s.created_at) : "";
          topRow.appendChild(when);
          btn.appendChild(topRow);

          const title = document.createElement("strong");
          title.className = "delib-sess-title";
          title.textContent = delibPickBi(s.title_ko, s.title_en) || s.id;
          btn.appendChild(title);

          const sumPreview = delibPickBi(s.summary_ko, s.summary_en).replace(/^핵심 요약:\s*/, "").trim();
          const firstRef = Array.isArray(s.evidence_refs) && s.evidence_refs.length > 0
            ? humanizeDelibEvidenceRef(s.evidence_refs[0])
            : null;
          const subLine = sumPreview || (firstRef ? [firstRef.title, firstRef.detail].filter(Boolean).join(" · ") : "");
          if (subLine) {
            const sub = document.createElement("span");
            sub.className = "delib-sess-sub";
            sub.textContent = subLine;
            btn.appendChild(sub);
          }

          const meta = document.createElement("div");
          meta.className = "delib-sess-meta";
          const catSpan = document.createElement("span");
          catSpan.className = "ag-tj-kind-tag";
          catSpan.textContent = delibCatLabel(s.category);
          meta.appendChild(catSpan);

          const statsSpan = document.createElement("span");
          statsSpan.textContent = `@${s.mention_count || 0} · ${delibFmtNum(s.total_tokens || 0)} tok`;
          meta.appendChild(statsSpan);
          if (s.consensus_state === "conflicting") {
            const sig = document.createElement("span");
            sig.className = "delib-session-signal is-conflict";
            sig.textContent = delibT("이견 중재", "Conflict");
            meta.appendChild(sig);
          } else if (String(s.model_used || "").includes("mixed")) {
            const sig = document.createElement("span");
            sig.className = "delib-session-signal";
            sig.textContent = delibT("혼합 검증", "Mixed");
            meta.appendChild(sig);
          }
          btn.appendChild(meta);

          btn.addEventListener("click", () => {
            if (delibState.selectedId === s.id) return;
            delibState.selectedId = s.id;
            syncDelibUrl(s.id, { push: true });
            renderDeliberationsPane();
            loadDeliberationDetail(s.id);
          });
          listEl.appendChild(btn);
        });
        listEl.scrollTop = prevListScroll;
      }

      if (delibState.selectedId) {
        const cached = delibState.detailCache.get(delibState.selectedId);
        if (cached) {
          renderDelibSessionDetail(cached, { force: forceRender });
        } else if (isLiveModeNow()) {
          loadDeliberationDetail(delibState.selectedId);
        }
      }
      if (isLiveModeNow() && actState.view === "deliberations") {
        ensureDelibSseStream();
      } else {
        closeDelibSseStream();
      }
      syncDelibInterveneComposerState();
      if (forceRender) {
        applyDomainI18nSync(document.getElementById("actPaneDeliberations"));
      }
    }

    function delibCacheSet(id, sess) {
      if (!id || !sess) return;
      if (delibState.detailCache.size >= 32 && !delibState.detailCache.has(id)) {
        const oldest = delibState.detailCache.keys().next().value;
        if (oldest != null) delibState.detailCache.delete(oldest);
      }
      delibState.detailCache.set(id, sess);
    }

    async function loadDeliberationDetail(sessionId) {
      if (!sessionId) return;
      if (!isLiveModeNow()) {
        const sample = delibBuildSampleData();
        if (sample.details[sessionId]) {
          renderDelibSessionDetail(sample.details[sessionId]);
        }
        return;
      }
      if (delibState.detailCache.has(sessionId)) {
        renderDelibSessionDetail(delibState.detailCache.get(sessionId));
        return;
      }
      if (delibDetailAbortCtrl && typeof delibDetailAbortCtrl.abort === "function") {
        try { delibDetailAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      delibDetailAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const mySeq = ++delibState.detailReqSeq;
      try {
        const fetchOpts = { headers: { Accept: "application/json" } };
        if (delibDetailAbortCtrl) fetchOpts.signal = delibDetailAbortCtrl.signal;
        const res = await fetch(`/api/v1/agents/deliberations/${encodeURIComponent(sessionId)}`, fetchOpts);
        if (!res.ok || mySeq !== delibState.detailReqSeq) return;
        const env = await res.json();
        const sess = env && env.data && env.data.session;
        if (sess && sess.id && mySeq === delibState.detailReqSeq) {
          delibCacheSet(sessionId, sess);
          if (delibState.selectedId === sessionId) {
            renderDelibSessionDetail(sess);
            if (delibState.drawerMode === "prompts") {
              renderDelibPromptInspector(sess);
            }
          }
        }
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    function setDelibWorkbenchBusy(isBusy) {
      const wb = document.getElementById("delibWorkbench");
      if (!wb) return;
      const pane = document.getElementById("actPaneDeliberations");
      const paneHidden = !pane || pane.hidden || actState.view !== "deliberations";
      if (isBusy && !paneHidden) {
        wb.setAttribute("aria-busy", "true");
      } else {
        wb.removeAttribute("aria-busy");
      }
    }

    async function fetchDeliberationsOverview(force, opts) {
      const silent = !!(opts && opts.silent);
      if (!isLiveModeNow()) {
        setDelibWorkbenchBusy(false);
        delibState.loading = false;
        renderDeliberationsPane();
        return;
      }
      if (delibState.loading && !force) {
        if (silent || delibState.loaded) setDelibWorkbenchBusy(false);
        return;
      }
      if (delibOverviewAbortCtrl && typeof delibOverviewAbortCtrl.abort === "function") {
        try { delibOverviewAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const reqCtrl = typeof AbortController === "function" ? new AbortController() : null;
      delibOverviewAbortCtrl = reqCtrl;
      const mySeq = ++delibState.overviewReqSeq;
      const showBusy = !silent && !delibState.loaded;
      const abortTimer = setTimeout(() => {
        if (reqCtrl) {
          try { reqCtrl.abort(); } catch (_e) { /* noop */ }
        }
        if (mySeq === delibState.overviewReqSeq) {
          delibState.loading = false;
          setDelibWorkbenchBusy(false);
        }
      }, 5000);
      delibState.loading = true;
      setDelibWorkbenchBusy(showBusy);
      // Only show initial loading message before first load - never flicker during background refreshes!
      if (showBusy) {
        renderDeliberationsPane();
      }
      try {
        const prevIds = new Set(delibState.sessions.map((s) => s.id));
        const fetchOpts = { headers: { Accept: "application/json" } };
        if (reqCtrl) fetchOpts.signal = reqCtrl.signal;
        const res = await fetch("/api/v1/agents/deliberations?limit=40", fetchOpts);
        if (mySeq !== delibState.overviewReqSeq) return;
        if (res.ok) {
          const env = await res.json();
          const data = env && env.data;
          if (data) {
            const nextSessions = Array.isArray(data.items)
              ? data.items
              : (Array.isArray(data.sessions) ? data.sessions : []);
            const newlyArrived = delibState.loaded
              ? nextSessions.filter((s) => !prevIds.has(s.id) && (delibState.showCalibration || s.cadence !== "calibration"))
              : [];
            delibState.sessions = nextSessions;
            if (data.policy) delibState.policy = data.policy;
            if (data.usage) delibState.usage = data.usage;
            if (data.roi) delibState.roi = data.roi;
            if (data.calibration) {
              delibState.calibration = data.calibration;
              if (data.calibration.presets) delibState.presets = data.calibration.presets;
            }
            delibState.lastError = "";
            delibState.loaded = true;
            if (silent && newlyArrived.length > 0 && delibState.selectedId && delibState.selectedId !== newlyArrived[0].id) {
              delibState.pendingNewCount += newlyArrived.length;
              const notice = document.getElementById("delibNewNoticeBtn");
              if (notice) {
                notice.hidden = false;
                notice.textContent = delibT(
                  `새 토론 ${delibState.pendingNewCount}건 도착 · 최신 토론 보기`,
                  `${delibState.pendingNewCount} new deliberation(s) arrived · View latest`
                );
              }
            }
          } else {
            delibState.lastError = (env && env.reason) || "deliberation_unavailable";
            delibState.loaded = true;
          }
        } else {
          delibState.lastError = `http_${res.status}`;
          delibState.loaded = true;
        }
      } catch (_e) {
        if (mySeq === delibState.overviewReqSeq) {
          delibState.lastError = "network_or_timeout";
          delibState.loaded = true;
          window.__fdaiReportDiag?.("agents", _e);
        }
      } finally {
        clearTimeout(abortTimer);
        if (delibOverviewAbortCtrl === reqCtrl) {
          delibOverviewAbortCtrl = null;
        }
        if (mySeq === delibState.overviewReqSeq) {
          delibState.loading = false;
          setDelibWorkbenchBusy(false);
          renderDeliberationsPane();
          if (delibState.pendingDtab && actState.view === "deliberations") {
            const dt = delibState.pendingDtab;
            delibState.pendingDtab = "";
            openDelibDrawer(dt, null, { skipUrlSync: true });
          }
        } else if (!delibState.loading) {
          setDelibWorkbenchBusy(false);
        }
      }
    }

    // <delib-budget-form>
    /* Budget to save. A field that is empty or invalid keeps the stored limit, so saving without an
       edit can never lower one. */
    function delibBudgetFromForm(raw, stored, picked) {
      const keep = (text, prev) => {
        const s = String(text == null ? "" : text).trim();
        const n = Number(s);
        return s && Number.isFinite(n) && n > 0 ? Math.round(n) : prev;
      };
      return {
        preset: picked.preset || stored.preset || "recommended",
        daily_token_cap: keep(raw.daily, stored.daily_token_cap),
        monthly_token_cap: keep(raw.monthly, stored.monthly_token_cap),
        session_token_cap: picked.sessionCap || stored.session_token_cap,
        emergency_reserve_pct: keep(raw.reserve, stored.emergency_reserve_pct)
      };
    }
    // </delib-budget-form>

    function collectDelibPolicyForm() {
      const getChk = (id) => { const el = document.getElementById(id); return !!(el && el.checked); };
      const getStr = (id, def) => { const el = document.getElementById(id); return el ? String(el.value || def) : def; };
      const getNum = (id, def) => { const el = document.getElementById(id); const n = Number(el && el.value); return Number.isFinite(n) ? Math.round(n) : def; };
      const mHm = delibParseHm(getStr("delibCadMorningTime", "09:00"), 9, 0);
      const wHm = delibParseHm(getStr("delibCadWeeklyTime", "10:00"), 10, 0);
      const moHm = delibParseHm(getStr("delibCadMonthlyTime", "10:00"), 10, 0);
      const prev = delibState.policy || {};
      const prevSit = (prev.cadences && prev.cadences.situational) || {};
      const prevBudget = prev.budget || {};
      const prevMentions = prev.mentions || {};
      const cats = { security: true, resilience: true, cost: true, distillation: true, improvement: true };
      document.querySelectorAll("[data-delib-cat]").forEach((cb) => {
        const k = cb.getAttribute("data-delib-cat");
        if (k) cats[k] = !!cb.checked;
      });
      return {
        enabled: getChk("delibPolEnabled"),
        timezone_offset_minutes: prev.timezone_offset_minutes ?? 540,
        scope_filter: prev.scope_filter || "all",
        custom_focus_note: getStr("delibPolFocusNote", "").trim(),
        cadences: {
          morning: { enabled: getChk("delibCadMorningEn"), hour: mHm.hour, minute: mHm.minute },
          weekly: { enabled: getChk("delibCadWeeklyEn"), weekday: getNum("delibCadWeeklyDay", 1), hour: wHm.hour, minute: wHm.minute },
          monthly: { enabled: getChk("delibCadMonthlyEn"), day: getNum("delibCadMonthlyDay", 1), hour: moHm.hour, minute: moHm.minute },
          situational: {
            enabled: getChk("delibCadSitEn"),
            on_unanswered_security_or_incident: prevSit.on_unanswered_security_or_incident ?? true,
            unanswered_wait_minutes: getNum("delibCadSitWait", 15),
            on_new_high_exposure: prevSit.on_new_high_exposure ?? true,
            on_hil_expiring: prevSit.on_hil_expiring ?? true,
            cooldown_minutes: getNum("delibCadSitCooldown", 60),
            max_per_day: prevSit.max_per_day ?? 6
          }
        },
        categories: cats,
        budget: delibBudgetFromForm(
          { daily: getStr("delibDailyLimitInput", ""), monthly: getStr("delibMonthlyLimitInput", ""), reserve: getStr("delibReservePctInput", "") },
          prevBudget,
          { preset: delibState.selectedPreset, sessionCap: delibState.selectedSessionCap }
        ),
        mentions: {
          enabled: getChk("delibPolMentionsEn"),
          max_mentions_per_session: delibState.selectedMaxMentions || prevMentions.max_mentions_per_session || 4,
          max_mention_depth: prevMentions.max_mention_depth ?? 1
        },
        escalation: {
          enabled: getChk("delibEscEnabled"),
          escalate_on_weekly_monthly_situational: (prev.escalation && prev.escalation.escalate_on_weekly_monthly_situational) !== false,
          escalate_on_conflict: getChk("delibEscConflict"),
          prefer_mixed_model_critic: getChk("delibEscMixed"),
          max_escalation_budget_pct: getNum("delibEscMaxPct", 35)
        },
        updated_at: prev.updated_at || ""
      };
    }

    // Bind Deliberation Panel UI controls
    document.querySelectorAll("[data-delib-cad-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        delibState.cadFilter = btn.getAttribute("data-delib-cad-filter") || "all";
        syncAgentUrlParams({ cad: delibState.cadFilter });
        renderDeliberationsPane();
      });
    });

    document.getElementById("delibShowCalibToggle")?.addEventListener("change", (ev) => {
      delibState.showCalibration = !!ev.currentTarget.checked;
      syncAgentUrlParams({ calib: delibState.showCalibration ? "1" : null });
      renderDeliberationsPane();
    });

    const debouncedDelibSearchSync = debounce(() => {
      syncAgentUrlParams({ dq: delibState.searchQ.trim() });
    }, 220);
    document.getElementById("delibSearchInput")?.addEventListener("input", (ev) => {
      delibState.searchQ = String(ev.currentTarget.value || "");
      debouncedDelibSearchSync();
      renderDeliberationsPane();
    });

    const toggleBriefRail = (nextOpen) => {
      const wb = document.getElementById("delibWorkbench");
      const btn = document.getElementById("delibBriefToggleBtn");
      const isNarrow = window.innerWidth <= 1360;
      const currentlyOpen = wb
        ? (isNarrow ? wb.classList.contains("is-brief-force-open") : !wb.classList.contains("is-brief-collapsed"))
        : !!delibState.briefOpen;
      delibState.briefOpen = typeof nextOpen === "boolean" ? nextOpen : !currentlyOpen;
      if (wb) {
        wb.classList.toggle("is-brief-collapsed", !isNarrow && !delibState.briefOpen);
        wb.classList.toggle("is-brief-force-open", isNarrow && delibState.briefOpen);
      }
      if (btn) btn.setAttribute("aria-expanded", String(delibState.briefOpen));
    };
    document.getElementById("delibBriefToggleBtn")?.addEventListener("click", () => toggleBriefRail());
    document.getElementById("delibBriefCloseBtn")?.addEventListener("click", () => toggleBriefRail(false));

    document.getElementById("delibNewNoticeBtn")?.addEventListener("click", (ev) => {
      ev.currentTarget.hidden = true;
      delibState.pendingNewCount = 0;
      const firstVis = delibState.sessions.find((s) => delibState.showCalibration || s.cadence !== "calibration");
      if (firstVis) {
        delibState.selectedId = firstVis.id;
        renderDeliberationsPane();
        loadDeliberationDetail(firstVis.id);
      }
    });

    document.getElementById("delibPolicyToggleBtn")?.addEventListener("click", () => openDelibDrawer("policy"));
    document.getElementById("delibRunToggleBtn")?.addEventListener("click", () => openDelibDrawer("run"));
    document.getElementById("delibAllPromptsBtn")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibBriefPromptBtn")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibBriefDraftsBtn")?.addEventListener("click", () => openDelibDrawer("drafts", 0));
    document.getElementById("delibDrawerTabPolicy")?.addEventListener("click", () => openDelibDrawer("policy"));
    document.getElementById("delibDrawerTabRun")?.addEventListener("click", () => openDelibDrawer("run"));
    document.getElementById("delibDrawerTabDrafts")?.addEventListener("click", () => openDelibDrawer("drafts"));
    document.getElementById("delibDrawerTabPrompts")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibCopyAllPromptsBtn")?.addEventListener("click", () => {
      const curSess = delibState.detailCache.get(delibState.selectedId);
      const txt = buildFullPromptPlainText(curSess);
      if (!txt) return;
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(txt).catch(() => {});
      }
      showLocalToast(delibT("전체 프롬프트가 클립보드에 복사되었습니다.", "Copied full session prompts to clipboard."));
    });
    document.getElementById("delibDrawerCloseBtn")?.addEventListener("click", () => closeDelibDrawer());
    document.getElementById("delibRunCancelBtn")?.addEventListener("click", () => closeDelibDrawer());
    document.getElementById("delibDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeDelibDrawer();
    });

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        const bd = document.getElementById("delibDrawerBackdrop");
        if (bd && !bd.hidden) {
          e.preventDefault();
          closeDelibDrawer();
          return;
        }
        const wb = document.getElementById("delibWorkbench");
        if (wb && wb.classList.contains("is-brief-force-open")) {
          e.preventDefault();
          toggleBriefRail(false);
        }
        return;
      }
      if (["ArrowDown", "ArrowUp", "Home", "End", "PageDown", "PageUp"].includes(e.key) || (/^[1-9]$/.test(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey)) {
        const active = document.activeElement;
        const curItem = active instanceof Element ? active.closest("#delibTurnList [data-turn-idx]") : null;
        if (!curItem) return;
        const items = [...document.querySelectorAll("#delibTurnList [data-turn-idx]")];
        if (items.length < 2) return;
        const idx = items.indexOf(curItem);
        if (idx < 0) return;
        e.preventDefault();
        let nextIdx = idx;
        if (e.key === "Home") nextIdx = 0;
        else if (e.key === "End") nextIdx = items.length - 1;
        else if (e.key === "PageDown") nextIdx = Math.min(items.length - 1, idx + 3);
        else if (e.key === "PageUp") nextIdx = Math.max(0, idx - 3);
        else if (/^[1-9]$/.test(e.key)) nextIdx = Math.min(items.length - 1, Number(e.key) - 1);
        else nextIdx = (idx + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
        const target = items[nextIdx];
        if (target instanceof HTMLElement) {
          target.focus();
          const liveEl = document.getElementById("delibStatusLiveRegion");
          if (liveEl) liveEl.textContent = target.getAttribute("aria-label") || "";
          try { target.scrollIntoView({ block: "nearest", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        }
      }
    });

    document.getElementById("delibMoreMenu")?.querySelector(".delib-more-popover")?.addEventListener("click", (ev) => {
      if (ev.target instanceof Element && ev.target.closest("button")) {
        const menu = document.getElementById("delibMoreMenu");
        if (menu) menu.removeAttribute("open");
      }
    });

    document.getElementById("delibToggleAllMsgsBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      const expandAll = btn.getAttribute("aria-pressed") !== "true";
      const extras = [...document.querySelectorAll("#delibTurnList .delib-body-extra")];
      const bodies = [...document.querySelectorAll("#delibTurnList .cs-delib-turn-body")];
      const btns = [...document.querySelectorAll("#delibTurnList .cs-delib-expand-btn")];
      extras.forEach((ex) => { ex.hidden = !expandAll; });
      bodies.forEach((b) => {
        if (!b.classList.contains("delib-body-structured") && b.nextElementSibling && b.nextElementSibling.classList.contains("cs-delib-expand-btn")) {
          b.classList.toggle("is-clamped", !expandAll);
        }
      });
      btns.forEach((b) => {
        b.setAttribute("aria-expanded", String(expandAll));
        const moreLbl = b.getAttribute("data-more-label") || delibT("추가 분석 더 보기", "Show detailed analysis");
        const lessLbl = b.getAttribute("data-less-label") || delibT("추가 분석 접기", "Hide detailed analysis");
        b.textContent = expandAll ? lessLbl : moreLbl;
      });
      btn.setAttribute("aria-pressed", String(expandAll));
      btn.textContent = expandAll ? delibT("전체 접기", "Collapse All") : delibT("전체 펼치기", "Expand All");
      const liveEl = document.getElementById("delibStatusLiveRegion");
      if (liveEl) {
        liveEl.textContent = expandAll
          ? delibT(`긴 토론 메시지 ${btns.length}건을 모두 펼쳤습니다.`, `Expanded ${btns.length} long deliberation messages.`)
          : delibT(`긴 토론 메시지 ${btns.length}건을 모두 접었습니다.`, `Collapsed ${btns.length} long deliberation messages.`);
      }
    });
    document.getElementById("delibCopyMdBtn")?.addEventListener("click", (ev) => {
      const s = delibState.detailCache.get(delibState.selectedId);
      if (!s) {
        showLocalToast(delibT("복사할 심의 세션이 선택되지 않았습니다.", "No deliberation session selected."));
        return;
      }
      const title = delibPickBi(s.title_ko, s.title_en) || s.id;
      const summary = delibPickBi(s.summary_ko, s.summary_en) || "-";
      const turns = Array.isArray(s.turns) ? s.turns : [];
      const lines = [
        `## ${title}`,
        `- 세션 ID: \`${s.id}\``,
        `- 요약: ${summary}`,
        "",
        "### 심의 타임라인",
        ...turns.map((t, i) => `${i + 1}. **${t.speaker_agent || "Agent"}**: ${delibPickBi(t.body_ko, t.body_en).replace(/\s+/g, " ").trim()}`)
      ];
      copyText(lines.join("\n"), delibT("심의 타임라인 마크다운 요약", "Deliberation markdown summary"), ev.currentTarget);
      pushAgentsActivity("deliberations.copy_markdown", s.id);
    });
    document.getElementById("delibChecklistBtn")?.addEventListener("click", (ev) => {
      const s = delibState.detailCache.get(delibState.selectedId);
      if (!s) {
        showLocalToast(delibT("체크리스트에 추가할 심의 세션이 선택되지 않았습니다.", "No deliberation session selected."));
        return;
      }
      const title = delibPickBi(s.title_ko, s.title_en) || s.id;
      const summary = delibPickBi(s.summary_ko, s.summary_en) || "-";
      addAgentsChecklistItem(
        `[협업 심의] ${title} 후속 조치`,
        `세션 ID: ${s.id} · 요약: ${summary}`,
        ev.currentTarget
      );
    });

    document.getElementById("delibAskChatBtn")?.addEventListener("click", () => {
      const s = delibState.detailCache.get(delibState.selectedId);
      const title = s ? delibPickBi(s.title_ko, s.title_en) : "";
      const summary = s ? delibPickBi(s.summary_ko, s.summary_en) : "";
      const prompt = s
        ? delibT(
            `에이전트 토론 "${title}"의 Bragi 요약과 권고 사항을 바탕으로 우선 조치가 필요한 항목을 자세히 설명해 주세요.\n요약: ${summary}`,
            `Based on the agent deliberation "${title}", explain the top priority actions.\nSummary: ${summary}`
          )
        : "";
      if (window.FdaiChat && typeof window.FdaiChat.openWithPrompt === "function") {
        window.FdaiChat.openWithPrompt(prompt);
        return;
      }
      const chatTrigger = document.querySelector("[data-open-chat-context]");
      if (chatTrigger) chatTrigger.click();
      if (prompt) {
        setTimeout(() => {
          const inp = document.querySelector("#fdaiChatSidebar textarea, #fdaiChatSidebar input[type='text']");
          if (inp) {
            inp.value = prompt;
            inp.dispatchEvent(new Event("input", { bubbles: true }));
            inp.focus();
          }
        }, 120);
      }
    });

    document.getElementById("delibPolicyPanel")?.addEventListener("input", () => {
      delibState.policyDirty = true;
    });
    document.getElementById("delibPolicyPanel")?.addEventListener("change", () => {
      delibState.policyDirty = true;
    });

    document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const key = btn.getAttribute("data-delib-preset") || "recommended";
        delibState.selectedPreset = key;
        delibState.policyDirty = true;
        const p = delibState.presets && delibState.presets[key];
        if (p) {
          const dIn = document.getElementById("delibDailyLimitInput");
          const mIn = document.getElementById("delibMonthlyLimitInput");
          const rIn = document.getElementById("delibReservePctInput");
          if (dIn) dIn.value = String(p.daily_token_cap);
          if (mIn) mIn.value = String(p.monthly_token_cap);
          if (rIn) rIn.value = String(p.emergency_reserve_pct);
          if (p.session_token_cap != null) delibState.selectedSessionCap = Number(p.session_token_cap);
          if (p.max_mentions != null) delibState.selectedMaxMentions = Number(p.max_mentions);
        }
        renderDelibPolicyAndBudget();
      });
    });

    // Silent background refresh when live pulse ticks (zero flicker, chat/overlay/input/visibility-guarded, 20s debounce)
    window.addEventListener("fdai:live-pulse", () => {
      if (document.hidden || !isLiveModeNow() || actState.view !== "deliberations") return;
      if (isInteractiveOverlayOrInputBusy()) return;
      const now = Date.now();
      if (now - delibState.lastPulseRefreshAt < 20000) return;
      delibState.lastPulseRefreshAt = now;
      fetchDeliberationsOverview(false, { silent: true });
    });

    function closeDelibSseStream() {
      if (delibState.streamEs) {
        try { delibState.streamEs.close(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        delibState.streamEs = null;
      }
    }

    function syncDelibInterveneComposerState() {
      const input = document.getElementById("delibInterveneInput");
      const btn = document.getElementById("delibInterveneBtn");
      const live = isLiveModeNow();
      const canSend = live && Boolean(delibState.selectedId) && !delibState.intervening;
      if (input) {
        input.disabled = !live || !delibState.selectedId;
        input.placeholder = live
          ? delibT(
              "토론에 직접 참여하거나 @Njord · @Muninn · @Vidar 등으로 특정 에이전트에게 리서치 질문하세요...",
              "Join the roundtable or @Njord / @Muninn / @Vidar to ask a live researched question..."
            )
          : delibT(
              "Sample 모드에서는 읽기 전용 표본만 표시됩니다 (Live 모드에서 실시간 참여 가능)",
              "Sample mode is read-only (switch to Live mode for real-time intervention)"
            );
      }
      if (btn) btn.disabled = !canSend;
    }

    window.addEventListener("pagehide", () => {
      stopDelibRunProgress();
      closeDelibSseStream();
    });
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) closeDelibSseStream();
      else if (isLiveModeNow() && actState.view === "deliberations") ensureDelibSseStream();
    });
    document.querySelectorAll("[data-act-view]").forEach((b) => {
      b.addEventListener("click", () => {
        if (b.getAttribute("data-act-view") !== "deliberations") closeDelibSseStream();
      });
    });

