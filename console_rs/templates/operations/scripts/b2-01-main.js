// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  (function () {
    const invalidateExecutionConfirmations = () => {
      document.querySelectorAll("[data-ops-execution-confirm]").forEach((box) => { box.hidden = true; });
    };
    window.addEventListener("fdai:panelchange", invalidateExecutionConfirmations);
    window.addEventListener("popstate", invalidateExecutionConfirmations);
    "use strict";
    const CHANNEL_LABEL_KO = {
      git_ops_pull: "GitOps 자동 반영 (Flux · Argo)",
      existing_vnet_runner: "사내 망 기존 배포 서버 사용",
      managed_deployment_host: "전용 비공개 배포 도우미 생성",
      one_shot_run_command: "Azure 원격 명령 1회 설치 (비상용)",
    };
    const EXPOSURE_LABEL_KO = {
      internal_load_balancer: "내부 로드밸런서 (같은 사설망)",
      vnet_peering_plus_ilb: "사설망 피어링 + 내부 로드밸런서",
      private_link_service: "Azure Private Link (타 구독·망 분리 안전 연결)",
    };
    const POWER_STATE_KO = {
      Running: "실행 중",
      Stopped: "중지됨",
      Unknown: "상태 미확인",
    };

    function el(tag, className, text) {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text !== undefined && text !== null) node.textContent = String(text);
      return node;
    }

    function friendlyChannel(code) {
      return CHANNEL_LABEL_KO[code] || String(code || "자동 권장");
    }

    const SUPPORTING_KIND_KO = {
      vnet_peering: "가상 네트워크 피어링 (사설망 연결)",
      internal_load_balancer: "내부 로드밸런서 (사설 수집 게이트웨이)",
      private_link_service: "사설 연결 서비스 (Private Link Service)",
      private_endpoint: "사설 엔드포인트 (Private Endpoint)",
      private_dns_zone: "사설 DNS 영역 (내부 주소 해석)",
      private_dns_a_record: "사설 DNS A 레코드",
      user_assigned_managed_identity: "관리 ID (비밀번호 없는 Entra 인증)",
      federated_identity_credential: "워크로드 ID 연동 자격 증명",
      managed_deployment_host: "전용 비공개 배포 도우미 (단기 배포용)",
      dedicated_ops_node_pool: "관측 전용 AKS 노드 풀",
      private_acr_network_rule: "사설 컨테이너 레지스트리(ACR) 접근 설정",
    };

    function friendlySupportingKind(code) {
      return SUPPORTING_KIND_KO[code] || String(code || "추가 인프라 리소스");
    }

    function friendlyExposure(code) {
      return EXPOSURE_LABEL_KO[code] || String(code || "사설 연결");
    }

    let privAksLoadSeq = 0;
    let privAksAbortCtrl = null;
    const privAksCleanupFns = [];
    function clearPrivateAksTimers() {
      while (privAksCleanupFns.length) {
        const fn = privAksCleanupFns.pop();
        try { fn(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
    }

    async function loadPrivateAksProposals() {
      const listRoot = document.getElementById("privAksClusterList");
      const statusBadge = document.getElementById("privAksStatusBadge");
      const hilNotice = document.getElementById("hilPrivateAksNotice");
      const hilSummary = document.getElementById("hilPrivateAksSummary");
      if (!listRoot && !hilNotice) return;

      clearPrivateAksTimers();
      if (privAksAbortCtrl) {
        try { privAksAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      privAksAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const mySeq = ++privAksLoadSeq;

      try {
        const res = await fetch("/api/v1/operations/private-aks/proposals", {
          credentials: "same-origin",
          signal: privAksAbortCtrl ? privAksAbortCtrl.signal : undefined,
        });
        if (mySeq !== privAksLoadSeq) return;
        const payload = await res.json();
        if (mySeq !== privAksLoadSeq) return;
        const clusters = Array.isArray(payload.clusters) ? payload.clusters : [];
        const unobserved = typeof payload.unobserved_count === "number" ? payload.unobserved_count : 0;

        if (hilNotice && hilSummary) {
          if (unobserved > 0) {
            hilNotice.hidden = false;
            const names = clusters.map((c) => c.name || c.cluster_ref).join(", ");
            hilSummary.textContent = `연결 설정이 필요한 비공개 클러스터 ${unobserved}개(${names})가 발견되었습니다. 배포 관리에서 연결 방식을 선택해 승인 요청을 보내면 이 목록에 바로 표시됩니다.`;
          } else {
            hilNotice.hidden = true;
          }
        }

        if (!listRoot) return;
        listRoot.textContent = "";

        if (payload.measurement_status !== "measured") {
          if (statusBadge) {
            statusBadge.className = "cs-badge tone-neutral";
            statusBadge.textContent = "연결 대기";
          }
          listRoot.appendChild(el("p", "ops-muted", "데이터베이스가 연결되면 구독 안의 비공개 클러스터를 자동으로 찾아 보여줍니다."));
          return;
        }

        if (statusBadge) {
          const approvedCnt = payload.approved_count || 0;
          const pendingCnt = payload.pending_hil_count || 0;
          statusBadge.className = clusters.length > 0 && approvedCnt === clusters.length
            ? "cs-badge tone-live"
            : clusters.length > 0
              ? "cs-badge tone-sre"
              : "cs-badge tone-live";
          statusBadge.textContent = clusters.length > 0
            ? `${clusters.length}개 발견 · 실행 준비 ${approvedCnt}건 · 승인 대기 ${pendingCnt}건`
            : "모두 연결됨";
        }

        if (clusters.length === 0) {
          listRoot.appendChild(el("p", "ops-muted", "추가 연결 설정이 필요한 비공개 클러스터가 없습니다."));
          return;
        }

        clusters.forEach((cl, idx) => {
          const item = el("div");
          item.style.display = "grid";
          item.style.gap = "10px";
          if (idx > 0) {
            item.style.borderTop = "1px solid var(--cs-hairline)";
            item.style.paddingTop = "12px";
          }

          const head = el("div", "card-head");
          head.style.flexWrap = "wrap";
          head.style.gap = "6px 8px";
          const titleBox = el("div");
          titleBox.style.minWidth = "0";
          titleBox.appendChild(el("strong", "", cl.name || cl.cluster_ref));
          const powerKo = POWER_STATE_KO[cl.power_state] || cl.power_state || "미확인";
          const poolKo = cl.has_user_node_pool ? "작업 노드 풀 있음" : "시스템 노드만 있음";
          titleBox.appendChild(
            el("p", "ops-muted", `${cl.resource_group} · ${cl.location} · ${powerKo} · ${poolKo}`),
          );
          head.appendChild(titleBox);

          const stTone = cl.observation_status === "approved_for_execution"
            ? "cs-badge tone-live"
            : cl.observation_status === "approval_pending"
              ? "cs-badge tone-human"
              : "cs-badge tone-sre";
          const stLabel = cl.observation_status === "approved_for_execution"
            ? "승인 완료 · 실행 준비됨"
            : cl.observation_status === "approval_pending"
              ? "승인 대기 중"
              : cl.observation_status === "plan_configured"
                ? "설정 저장됨"
                : "설정 필요";
          head.appendChild(el("span", stTone, stLabel));
          item.appendChild(head);

          const rec = cl.recommendation || {};
          const options = Array.isArray(rec.options) ? rec.options : [];
          if (rec.detected_exposure) {
            const expRow = el("div", "insp-kv");
            expRow.appendChild(el("span", "", "권장 연결 경로"));
            expRow.appendChild(el("strong", "", friendlyExposure(rec.detected_exposure)));
            item.appendChild(expRow);
          }

          const chanWrap = el("label");
          chanWrap.style.display = "grid";
          chanWrap.style.gap = "4px";
          chanWrap.appendChild(el("span", "ops-muted", "설치 · 연결 방식"));
          const chanSel = document.createElement("select");
          chanSel.className = "cs-select";
          chanSel.style.width = "100%";
          options.forEach((opt) => {
            const o = document.createElement("option");
            o.value = opt.option_id;
            const prefix = opt.recommended ? "[권장] " : opt.eligible ? "" : "[사용 불가] ";
            const supCount = Array.isArray(opt.supporting_resources) ? opt.supporting_resources.length : 0;
            o.textContent = `${prefix}${friendlyChannel(opt.channel)} (추가 리소스 ${supCount}개)`;
            o.disabled = !opt.eligible;
            if (opt.option_id === rec.recommended_option_id) o.selected = true;
            chanSel.appendChild(o);
          });
          chanWrap.appendChild(chanSel);
          item.appendChild(chanWrap);

          const subGrid = el("div", "priv-aks-2col");

          const placeWrap = el("label");
          placeWrap.style.display = "grid";
          placeWrap.style.gap = "4px";
          placeWrap.appendChild(el("span", "ops-muted", "관측기 실행 위치"));
          const placeSel = document.createElement("select");
          placeSel.className = "cs-select";
          placeSel.style.width = "100%";
          [
            ["user_or_ops_pool_preferred", "일반 작업 노드 우선 배치 (권장)"],
            ["dedicated_ops_pool", "관측 전용 노드 풀에만 배치"],
            ["explicit_system_fallback", "시스템 노드에 예외 배치 (별도 승인)"],
          ].forEach(([val, lbl]) => {
            const o = document.createElement("option");
            o.value = val;
            o.textContent = lbl;
            placeSel.appendChild(o);
          });
          placeWrap.appendChild(placeSel);
          subGrid.appendChild(placeWrap);

          const rbacWrap = el("label");
          rbacWrap.style.display = "grid";
          rbacWrap.style.gap = "4px";
          rbacWrap.appendChild(el("span", "ops-muted", "클러스터 읽기 권한 범위"));
          const rbacSel = document.createElement("select");
          rbacSel.className = "cs-select";
          rbacSel.style.width = "100%";
          [
            ["namespace_scoped_allowlist", "선택한 네임스페이스만 읽기 (권장 · 안전)"],
            ["cluster_wide_read_only", "클러스터 전체 읽기 전용"],
          ].forEach(([val, lbl]) => {
            const o = document.createElement("option");
            o.value = val;
            o.textContent = lbl;
            rbacSel.appendChild(o);
          });
          rbacWrap.appendChild(rbacSel);
          subGrid.appendChild(rbacWrap);
          item.appendChild(subGrid);

          const approveRow = el("label");
          approveRow.style.display = "flex";
          approveRow.style.alignItems = "flex-start";
          approveRow.style.gap = "8px";
          const approveChk = document.createElement("input");
          approveChk.type = "checkbox";
          approveChk.checked = true;
          approveChk.style.marginTop = "2px";
          const approveText = el("span", "ops-muted", "");
          approveRow.appendChild(approveChk);
          approveRow.appendChild(approveText);
          item.appendChild(approveRow);

          const supDetails = document.createElement("details");
          const supSummary = el("summary", "ops-muted", "");
          supSummary.style.cursor = "pointer";
          supDetails.appendChild(supSummary);
          const supUl = document.createElement("ul");
          supUl.style.margin = "6px 0 0 16px";
          supUl.style.padding = "0";
          supUl.style.display = "grid";
          supUl.style.gap = "4px";
          supDetails.appendChild(supUl);
          item.appendChild(supDetails);

          function syncSupportingView() {
            const currentOpt = options.find((o) => o.option_id === chanSel.value) || options[0];
            const list = currentOpt && Array.isArray(currentOpt.supporting_resources)
              ? currentOpt.supporting_resources
              : [];
            approveText.textContent = list.length > 0
              ? `연결에 필요한 Azure 리소스(${list.length}개)를 함께 준비하는 계획으로 승인 요청을 보냅니다.`
              : "추가 Azure 리소스 생성 없이 바로 연결 승인 요청을 보냅니다.";
            supDetails.hidden = list.length === 0;
            supSummary.textContent = `함께 준비할 Azure 리소스 ${list.length}개 보기`;
            supUl.textContent = "";
            list.forEach((r) => {
              supUl.appendChild(el("li", "ops-muted", friendlySupportingKind(r.resource_kind)));
            });
          }
          syncSupportingView();
          chanSel.addEventListener("change", syncSupportingView);

          const actionBar = el("div", "toolbar-inline");
          actionBar.style.flexWrap = "wrap";
          actionBar.style.gap = "8px";
          const ownerExecBtn = el("button", "cs-btn cs-btn-accent", "클러스터 변경 승인 검토");
          ownerExecBtn.type = "button";
          const submitBtn = el("button", "cs-btn", "승인 요청함에 등록");
          submitBtn.type = "button";
          const hilLink = el("a", "cs-btn", "승인 요청함 보기 →");
          hilLink.href = "/operations/hil-queue";
          actionBar.appendChild(ownerExecBtn);
          actionBar.appendChild(submitBtn);
          actionBar.appendChild(hilLink);
          item.appendChild(actionBar);

          const confirmBox = el("div", "ops-proposal-boundary adv-inline-confirm");
          confirmBox.setAttribute("data-ops-execution-confirm", "");
          confirmBox.hidden = true;
          confirmBox.appendChild(
            el(
              "p",
              "ops-muted",
              "FDAI 격리 실행기가 승인된 대상과 범위에서 사전 점검 → 클러스터 시작 → 배포 → 정상 동작 확인을 수행합니다. 승인자와 실행기 신원은 구분되며 승인 기록과 실행 기록은 운영 이력에 분리 저장됩니다.",
            ),
          );
          const autoStartRow = el("label");
          autoStartRow.style.display = "flex";
          autoStartRow.style.alignItems = "center";
          autoStartRow.style.gap = "8px";
          const autoStartChk = document.createElement("input");
          autoStartChk.type = "checkbox";
          autoStartChk.checked = true;
          autoStartRow.appendChild(autoStartChk);
          autoStartRow.appendChild(el("span", "ops-muted", "클러스터가 중지 상태이면 FDAI가 자동으로 시작한 뒤 진행합니다."));
          confirmBox.appendChild(autoStartRow);

          const applyRow = el("label");
          applyRow.style.display = "flex";
          applyRow.style.alignItems = "center";
          applyRow.style.gap = "8px";
          const applyChk = document.createElement("input");
          applyChk.type = "checkbox";
          applyChk.checked = true;
          applyRow.appendChild(applyChk);
          applyRow.appendChild(el("span", "ops-muted", "실제 클러스터 배포 및 정상 동작 확인까지 실행 (해제 시 사전 점검·검증만 실행)"));
          confirmBox.appendChild(applyRow);

          const reasonInput = document.createElement("input");
          reasonInput.type = "text";
          reasonInput.className = "cs-input";
          reasonInput.style.width = "100%";
          reasonInput.placeholder = "대상과 영향을 확인한 승인 사유를 5자 이상 입력";
          reasonInput.setAttribute("aria-label", "관리자 즉시 실행 승인 사유");
          confirmBox.appendChild(reasonInput);
          const confirmBtns = el("div", "toolbar-inline");
          confirmBtns.style.gap = "8px";
          const confirmGoBtn = el("button", "cs-btn cs-btn-accent", "사유 확인 후 실행 요청");
          confirmGoBtn.type = "button";
          const confirmCancelBtn = el("button", "cs-btn", "취소");
          confirmCancelBtn.type = "button";
          confirmBtns.appendChild(confirmGoBtn);
          confirmBtns.appendChild(confirmCancelBtn);
          confirmBox.appendChild(confirmBtns);
          item.appendChild(confirmBox);
          const confirmTarget = el("p", "ops-muted", "");
          confirmBox.prepend(confirmTarget);
          let preparedConfigureSignature = "";
          let configureInFlight = false;
          let activeJobIdentity = "";
          const configureSignature = () => JSON.stringify([
            location.pathname, location.search,
            cl.cluster_ref, chanSel.value, placeSel.value, rbacSel.value,
            approveChk.checked, autoStartChk.checked, applyChk.checked,
          ]);
          window.fdaiOpsSafety?.hint(ownerExecBtn, "write", "대상·연결 방식·영향·사유 확인 후 격리 실행기에 요청합니다. 승인 범위에서 클러스터 시작·배포가 수행될 수 있습니다.");
          window.fdaiOpsSafety?.hint(submitBtn, "write", "대상·영향 확인 후 계획 검증과 승인 요청 원장 기록을 요청합니다. 실제 리소스를 즉시 변경하지 않습니다.");
          window.fdaiOpsSafety?.hint(confirmGoBtn, "write", "표시된 대상과 영향을 확인한 승인 사유로 격리 실행기에 요청합니다. 실제 클러스터 변경이 수행될 수 있습니다.");
          confirmGoBtn.disabled = true;
          reasonInput.addEventListener("input", () => {
            confirmGoBtn.disabled = configureInFlight || reasonInput.value.trim().length < 5;
          });
          [chanSel, placeSel, rbacSel, approveChk, autoStartChk, applyChk].forEach((input) => {
            input.addEventListener("change", () => {
              preparedConfigureSignature = "";
              confirmBox.hidden = true;
              reasonInput.value = "";
              confirmGoBtn.disabled = true;
            });
          });

          const resultWrap = el("div");
          resultWrap.style.display = "grid";
          resultWrap.style.gap = "8px";
          resultWrap.hidden = true;

          const jobHeaderRow = el("div", "card-head");
          jobHeaderRow.style.flexWrap = "wrap";
          jobHeaderRow.style.gap = "6px 8px";
          jobHeaderRow.hidden = true;
          const jobStateBadge = el("span", "cs-badge tone-neutral", "준비 중");
          const jobPctText = el("strong", "ops-mono", "0%");
          const jobCancelBtn = el("button", "cs-btn cs-btn-sm", "작업 중지");
          jobCancelBtn.type = "button";
          window.fdaiOpsSafety?.hint(jobCancelBtn, "write", "대상 작업과 중지 영향을 확인한 뒤 중지를 요청합니다. 완료된 리소스 변경을 자동으로 되돌리지 않습니다.");
          jobCancelBtn.hidden = true;
          const jobHeadLeft = el("div", "toolbar-inline");
          jobHeadLeft.style.gap = "8px";
          jobHeadLeft.appendChild(jobStateBadge);
          jobHeadLeft.appendChild(jobPctText);
          jobHeaderRow.appendChild(jobHeadLeft);
          jobHeaderRow.appendChild(jobCancelBtn);

          const meterTrack = el("div", "ops-meter-track");
          meterTrack.hidden = true;
          const meterFill = el("div", "ops-meter-fill");
          meterFill.style.width = "0%";
          meterTrack.appendChild(meterFill);

          const reassureBar = el("div", "cs-job-reassure");
          reassureBar.hidden = true;
          const reassureSpin = el("span", "cs-spinner");
          const reassureTxt = el("span", "", "");
          reassureBar.appendChild(reassureSpin);
          reassureBar.appendChild(reassureTxt);

          const resultSummary = el("p", "ops-muted", "");
          const stepsList = el("div");
          stepsList.style.display = "grid";
          stepsList.style.gap = "6px";
          stepsList.hidden = true;

          const techDetails = document.createElement("details");
          const techSummary = el("summary", "ops-muted", "무결성 코드 · 수동 참고");
          techSummary.style.cursor = "pointer";
          const techHost = el("div");
          techHost.style.margin = "6px 0 0";
          let hasTechCode = false;
          const renderTechCode = (text, lang, title) => {
            const content = String(text ?? "");
            if (!content.trim()) {
              hasTechCode = false;
              techDetails.hidden = true;
              techHost.replaceChildren();
              return;
            }
            hasTechCode = true;
            techDetails.hidden = false;
            const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
            const showLineNumbers = content.split("\n").length >= 3;
            if (cb?.createBlock) {
              techHost.replaceChildren(cb.createBlock(content, lang, {
                title: title || "추적 참조",
                maxHeight: "320px",
                wrap: true,
                lineNumbers: showLineNumbers,
              }));
              return;
            }
            const fallbackPre = el("pre", "ops-mono cs-code-pre");
            fallbackPre.style.fontSize = "12px";
            fallbackPre.setAttribute("data-code-lang", lang);
            fallbackPre.style.whiteSpace = "pre-wrap";
            fallbackPre.style.margin = "0";
            if (cb?.paint) {
              const codeEl = document.createElement("code");
              cb.paint(codeEl, content, lang, { lineNumbers: showLineNumbers });
              fallbackPre.replaceChildren(codeEl);
              fallbackPre.classList.add("ed-hl");
              if (showLineNumbers) fallbackPre.classList.add("has-lines");
              fallbackPre.dataset.hlDone = "1";
            } else {
              fallbackPre.textContent = content;
            }
            techHost.replaceChildren(fallbackPre);
          };
          techDetails.appendChild(techSummary);
          techDetails.appendChild(techHost);
          techDetails.hidden = true;

          resultWrap.appendChild(jobHeaderRow);
          resultWrap.appendChild(meterTrack);
          resultWrap.appendChild(reassureBar);
          resultWrap.appendChild(resultSummary);
          resultWrap.appendChild(stepsList);
          resultWrap.appendChild(techDetails);
          item.appendChild(resultWrap);

          const JOB_STATUS_META = {
            running: ["실행 중", "cs-badge tone-sre"],
            cancelling: ["중지 요청 중", "cs-badge tone-sre"],
            completed_verified: ["완료 · 동작 확인됨", "cs-badge tone-live"],
            completed_dry_run: ["사전 검증 완료", "cs-badge tone-live"],
            completed_needs_attention: ["완료 · 추가 확인 필요", "cs-badge tone-sre"],
            needs_attention: ["사전 조치 필요", "cs-badge tone-sre"],
            failed: ["실행 실패", "cs-badge tone-sec"],
            cancelled: ["작업 중지됨", "cs-badge tone-neutral"],
            interrupted: ["결과 확인 필요", "cs-badge tone-sre"],
            bundle_ready_cluster_stopped: ["실행 준비됨 (클러스터 중지)", "cs-badge tone-neutral"],
            bundle_ready_to_apply: ["실행 준비됨", "cs-badge tone-live"],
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
          const STEP_TONE = {
            completed: "cs-badge tone-live",
            running: "cs-badge tone-sre",
            pending: "cs-badge tone-neutral",
            skipped: "cs-badge tone-neutral",
            needs_attention: "cs-badge tone-sre",
            failed: "cs-badge tone-sec",
            cancelled: "cs-badge tone-neutral",
            interrupted: "cs-badge tone-sre",
          };

          let pollTimer = null;
          let elapsedTimer = null;
          let activeStartedUnixS = 0;

          function fmtMmSs(startS, endS) {
            if (!startS) return "00:00";
            const diff = Math.max(0, (endS || Math.floor(Date.now() / 1000)) - startS);
            const mm = String(Math.floor(diff / 60)).padStart(2, "0");
            const ss = String(diff % 60).padStart(2, "0");
            return `${mm}:${ss}`;
          }

          function stopJobPoll() {
            if (pollTimer) {
              clearTimeout(pollTimer);
              pollTimer = null;
            }
            if (elapsedTimer) {
              clearInterval(elapsedTimer);
              elapsedTimer = null;
            }
          }
          privAksCleanupFns.push(stopJobPoll);
          let pollErrorStreak = 0;

          function syncReassureText() {
            if (!activeStartedUnixS) return;
            reassureTxt.textContent = "";
            reassureTxt.appendChild(el("strong", "", "서버 백그라운드에서 실행 중"));
            reassureTxt.appendChild(
              document.createTextNode(` · 새로고침하거나 다른 메뉴로 이동해도 계속 진행됩니다 · 경과 ${fmtMmSs(activeStartedUnixS, 0)}`),
            );
          }

          function renderExecutionDetails(execObj) {
            if (!execObj || typeof execObj !== "object") return;
            resultWrap.hidden = false;
            const st = String(execObj.status || "");
            const isActive = st === "running" || st === "cancelling";
            const [lbl, tone] = JOB_STATUS_META[st] || [st || "확인 중", "cs-badge tone-neutral"];
            const pct = typeof execObj.progress_pct === "number" && Number.isFinite(execObj.progress_pct) ? execObj.progress_pct : null;
            activeJobIdentity = JSON.stringify([execObj.approval_id, execObj.started_unix_s]);

            jobHeaderRow.hidden = false;
            jobStateBadge.className = tone;
            jobStateBadge.textContent = lbl;
            jobPctText.textContent = pct === null ? "진행률 미측정" : `${pct}%`;
            jobCancelBtn.hidden = !isActive;

            meterTrack.hidden = pct === null;
            meterFill.style.width = `${pct === null ? 0 : Math.max(0, Math.min(100, pct))}%`;
            meterFill.classList.toggle("is-running", isActive);

            if (isActive) {
              activeStartedUnixS = execObj.started_unix_s || Math.floor(Date.now() / 1000);
              reassureBar.hidden = false;
              syncReassureText();
              if (!elapsedTimer) {
                elapsedTimer = setInterval(syncReassureText, 1000);
              }
            } else {
              reassureBar.hidden = true;
              if (elapsedTimer) {
                clearInterval(elapsedTimer);
                elapsedTimer = null;
              }
            }

            resultSummary.textContent = (st === "interrupted" && window.FdaiParts.tx("작업하던 콘솔이 멈춰 결과를 알 수 없습니다. Azure에서 클러스터 상태를 확인한 뒤 다시 실행하세요.", "The Console that did this stopped, so the result is unknown. Check the cluster in Azure before you run it again."))
              || execObj.verification_summary
              || (Array.isArray(execObj.preflight_notes) ? execObj.preflight_notes.join(" · ") : "")
              || `승인 번호: ${execObj.approval_id || "-"}`;

            const steps = Array.isArray(execObj.steps) ? execObj.steps : [];
            stepsList.textContent = "";
            if (steps.length > 0) {
              stepsList.hidden = false;
              steps.forEach((s) => {
                const sRunning = s.status === "running";
                const row = el("div", sRunning ? "cs-step-row is-running" : "cs-step-row");

                const top = el("div");
                top.style.display = "flex";
                top.style.justifyContent = "space-between";
                top.style.alignItems = "center";
                top.style.gap = "8px";

                const left = el("span");
                left.style.display = "inline-flex";
                left.style.alignItems = "center";
                left.style.gap = "6px";
                if (sRunning) {
                  left.appendChild(el("span", "cs-spinner"));
                } else {
                  left.appendChild(el("span", "", STEP_ICON[s.status] || "○"));
                }
                left.appendChild(el("strong", "", s.title || s.id));
                top.appendChild(left);

                const rightMeta = el("span", STEP_TONE[s.status] || "cs-badge tone-neutral",
                  s.duration_ms != null ? `${(s.duration_ms / 1000).toFixed(1)}초` : (sRunning ? "진행 중" : s.status === "pending" ? "대기" : ""));
                if (rightMeta.textContent) top.appendChild(rightMeta);
                row.appendChild(top);

                if (s.summary) {
                  row.appendChild(el("span", "ops-muted", s.summary));
                }
                if (s.detail_log) {
                  const det = document.createElement("details");
                  const sum = el("summary", "ops-muted", "실행 로그 보기");
                  sum.style.cursor = "pointer";
                  const logText = String(s.detail_log);
                  const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
                  const showLineNumbers = logText.split("\n").length >= 3;
                  det.appendChild(sum);
                  if (cb?.createBlock) {
                    const logBlock = cb.createBlock(logText, "prompt", {
                      title: "실행 로그",
                      maxHeight: "280px",
                      wrap: true,
                      lineNumbers: showLineNumbers,
                    });
                    logBlock.style.marginTop = "4px";
                    det.appendChild(logBlock);
                  } else {
                    const pre = el("pre", "ops-mono cs-code-pre ed-hl");
                    pre.style.fontSize = "12px";
                    pre.setAttribute("data-code-lang", "prompt");
                    pre.style.whiteSpace = "pre-wrap";
                    pre.style.margin = "4px 0 0";
                    if (cb?.paint) {
                      const codeEl = document.createElement("code");
                      cb.paint(codeEl, logText, "prompt", { lineNumbers: showLineNumbers });
                      pre.replaceChildren(codeEl);
                      if (showLineNumbers) pre.classList.add("has-lines");
                      pre.dataset.hlDone = "1";
                      pre.dataset.hlSourceLen = String(logText.length);
                    } else {
                      pre.textContent = logText;
                    }
                    det.appendChild(pre);
                  }
                  row.appendChild(det);
                }
                stepsList.appendChild(row);
              });
            } else {
              stepsList.hidden = true;
            }

            if (Array.isArray(execObj.next_commands) && execObj.next_commands.length > 0 && !hasTechCode) {
              renderTechCode([
                `# 번들 경로: ${execObj.bundle_dir || "-"}`,
                `# 검증 다이제스트: ${execObj.plan_digest || "-"}`,
                "",
                "# 수동 참고 명령어",
                ...execObj.next_commands,
              ].join("\n"), "bash", "수동 참고 명령어 (Bash)");
            }

            if (isActive) {
              scheduleJobPoll();
            } else {
              stopJobPoll();
            }
          }

          async function pollJobOnce() {
            if (!item.isConnected || mySeq !== privAksLoadSeq) {
              stopJobPoll();
              return;
            }
            if (document.hidden) {
              scheduleJobPoll();
              return;
            }
            try {
              const r = await fetch(`/api/v1/operations/private-aks/jobs/${encodeURIComponent(cl.cluster_ref)}`, { credentials: "same-origin" });
              if (!item.isConnected || mySeq !== privAksLoadSeq) {
                stopJobPoll();
                return;
              }
              if (!r.ok) {
                pollErrorStreak += 1;
                if (pollErrorStreak < 5) scheduleJobPoll();
                else stopJobPoll();
                return;
              }
              pollErrorStreak = 0;
              const data = await r.json();
              if (!item.isConnected || mySeq !== privAksLoadSeq) {
                stopJobPoll();
                return;
              }
              if (data && data.found && data.job) {
                renderExecutionDetails(data.job);
              }
            } catch (_e) {
              pollErrorStreak += 1;
              if (pollErrorStreak < 5 && item.isConnected && mySeq === privAksLoadSeq) {
                scheduleJobPoll();
              } else {
                stopJobPoll();
              }
            }
          }

          function scheduleJobPoll() {
            stopJobPoll();
            pollTimer = setTimeout(pollJobOnce, 2000);
          }

          jobCancelBtn.addEventListener("click", async () => {
            if (!await window.fdaiOpsSafety?.confirm({
              button: jobCancelBtn, target: cl.cluster_ref, liveOnly: true,
              impact: "진행 중인 연결 작업의 중지를 요청합니다. 이미 완료된 리소스 변경은 자동으로 되돌리지 않습니다.",
              snapshot: () => activeJobIdentity,
            })) return;
            jobCancelBtn.disabled = true;
            jobCancelBtn.textContent = "중지 요청 중...";
            try {
              const response = await fetch(`/api/v1/operations/private-aks/jobs/${encodeURIComponent(cl.cluster_ref)}/cancel`, {
                method: "POST",
                credentials: "same-origin",
              });
              if (!response.ok) throw new Error(`Cancel request failed: HTTP ${response.status}`);
              resultSummary.textContent = "중지 요청이 접수되었습니다. 실제 중지 여부는 실행 상태에서 확인해 주세요.";
              await pollJobOnce();
            } catch (_err) {
              resultSummary.textContent = "작업 중지 요청 결과를 확인하지 못했습니다. 실제 실행 상태와 연결을 확인해 주세요.";
            } finally {
              jobCancelBtn.disabled = false;
              jobCancelBtn.textContent = "작업 중지";
            }
          });

          if (cl.execution_record && cl.execution_record.execution) {
            renderExecutionDetails(cl.execution_record.execution);
          }

          async function dispatchConfigure(immediateApprove) {
            if (configureInFlight) return;
            if (immediateApprove && (confirmBox.hidden || !confirmGoBtn.isConnected
              || preparedConfigureSignature !== configureSignature() || reasonInput.value.trim().length < 5)) {
              resultWrap.hidden = false;
              resultSummary.textContent = "대상·영향·사유를 다시 확인한 뒤 실행을 요청해 주세요.";
              return;
            }
            configureInFlight = true;
            ownerExecBtn.disabled = true;
            submitBtn.disabled = true;
            confirmGoBtn.disabled = true;
            resultWrap.hidden = false;
            renderTechCode("", "terraform", "");
            resultSummary.textContent = immediateApprove
              ? "FDAI 실행기에 작업을 등록하고 5단계 자동 실행을 시작하는 중입니다..."
              : "설정을 안전하게 검증하고 승인 요청함에 등록하는 중입니다...";
            try {
              const selectedPlacement = placeSel.value;
              const selectedOption = chanSel.value;
              const body = {
                topology: cl.topology,
                selection: {
                  cluster_ref: cl.cluster_ref,
                  selected_option_id: selectedOption,
                  approve_supporting_provisioning: approveChk.checked,
                  approved_target_subscription_id: cl.subscription_id,
                  explicit_run_command_approval: selectedOption === "opt-oneshot-run-command",
                  override_placement_profile: selectedPlacement,
                  system_fallback_approved: selectedPlacement === "explicit_system_fallback",
                  override_rbac_profile: rbacSel.value,
                  static_secret_opt_in: false,
                },
                submit_hil_approval: true,
                immediate_owner_approve: immediateApprove,
                owner_confirmation_reason: immediateApprove ? reasonInput.value.trim() : null,
                cluster_power_state: cl.power_state || "Unknown",
                execute_now: immediateApprove,
                auto_start_stopped_cluster: autoStartChk.checked,
                apply_changes: applyChk.checked,
              };
              const resp = await fetch("/api/v1/operations/private-aks/configure", {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                credentials: "same-origin",
                body: JSON.stringify(body),
              });
              const rawText = await resp.text();
              const out = rawText ? JSON.parse(rawText) : null;
              if (!out || typeof out !== "object" || Array.isArray(out)) throw new Error("Invalid configure response");
              if (!resp.ok || out.error) {
                resultSummary.textContent = `작업을 완료하지 못했습니다: ${out.error || resp.status}`;
              } else {
                confirmBox.hidden = true;
                renderTechCode([
                  `# 검증 다이제스트: ${out.plan && out.plan.plan_digest ? out.plan.plan_digest : "-"}`,
                  `# 연결 방식: ${out.plan ? friendlyChannel(out.plan.channel) : "-"}`,
                  `# 네트워크 경로: ${out.plan ? friendlyExposure(out.plan.exposure) : "-"}`,
                  "",
                  out.plan && out.plan.terraform_hcl_plan ? out.plan.terraform_hcl_plan : "",
                ].join("\n"), "terraform", "Terraform HCL 계획");
                if (immediateApprove && out.execution) {
                  renderExecutionDetails(out.execution);
                  window.dispatchEvent(new CustomEvent("fdai:job-started", { detail: out.execution }));
                } else {
                  const statusMsg = out.hil_persisted
                    ? `승인 요청함에 등록되었습니다 (요청 번호: ${out.approval_id}). '승인 요청함 보기'에서 확인할 수 있습니다.`
                    : `설정은 검증되었지만 현재 서버가 읽기 전용 모드여서 저장되지 않았습니다 (${out.persist_notice || "쓰기 비활성"}).`;
                  resultSummary.textContent = statusMsg;
                  if (out.hil_persisted) {
                    await loadPrivateAksProposals();
                  }
                }
              }
            } catch (e) {
              resultSummary.textContent = `요청 중 오류가 발생했습니다: ${e && e.message ? e.message : "네트워크 연결을 확인해 주세요."}`;
            } finally {
              configureInFlight = false;
              ownerExecBtn.disabled = false;
              submitBtn.disabled = false;
              confirmGoBtn.disabled = reasonInput.value.trim().length < 5;
            }
          }

          ownerExecBtn.addEventListener("click", () => {
            confirmBox.hidden = !confirmBox.hidden;
            if (!confirmBox.hidden) {
              preparedConfigureSignature = configureSignature();
              confirmTarget.textContent = `대상: ${cl.subscription_id} · ${cl.cluster_ref}. 연결: ${chanSel.value}. 클러스터 자동 시작: ${autoStartChk.checked ? "허용" : "금지"}. 실제 배포: ${applyChk.checked ? "허용" : "사전 검증만"}.`;
              reasonInput.focus();
            }
          });
          confirmCancelBtn.addEventListener("click", () => {
            confirmBox.hidden = true;
          });
          confirmGoBtn.addEventListener("click", () => dispatchConfigure(true));
          submitBtn.addEventListener("click", async () => {
            if (!await window.fdaiOpsSafety?.confirm({
              button: submitBtn, target: `${cl.subscription_id} · ${cl.cluster_ref}`, liveOnly: true,
              impact: `연결 방식 ${chanSel.value}의 계획 검증과 승인 요청 원장 기록을 요청합니다. 실제 리소스를 즉시 변경하지 않습니다.`,
              snapshot: configureSignature,
            })) return;
            await dispatchConfigure(false);
          });

          listRoot.appendChild(item);
        });
      } catch (err) {
        if (err && err.name === "AbortError") return;
        if (mySeq !== privAksLoadSeq) return;
        if (statusBadge) {
          statusBadge.className = "cs-badge tone-neutral";
          statusBadge.textContent = "조회 불가";
        }
      }
    }

    const refreshBtn = document.getElementById("privAksRefreshBtn");
    if (refreshBtn) refreshBtn.addEventListener("click", loadPrivateAksProposals);
    loadPrivateAksProposals();
    window.addEventListener("fdai:panelchange", loadPrivateAksProposals);
    window.addEventListener("hashchange", loadPrivateAksProposals);
    window.addEventListener("fdai:locale-change", loadPrivateAksProposals);
    window.addEventListener("beforeunload", clearPrivateAksTimers);
    window.addEventListener("pagehide", clearPrivateAksTimers);
  })();
