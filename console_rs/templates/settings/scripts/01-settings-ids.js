  (function () {
    "use strict";

    const SETTINGS_IDS = new Set([
      "settings-general", "settings-environment", "settings-provision", "settings-scope", "settings-models", "settings-runtime",
      "settings-iam", "settings-integrations", "settings-diagnostics", "settings-memory"
    ]);
    const PANEL_META_KO = {
      "settings-general": {
        title: "일반",
        summary: "언어(한국어/영어), 타임존, 모션 축소, 테마 및 표시 환경설정"
      },
      "settings-environment": {
        title: "실행 환경 · 수집기",
        summary: "로컬·배포 실행 환경, 수집기 준비 상태 및 설치 버전 수명주기"
      },
      "settings-provision": {
        title: "배포 · 초기 설정",
        summary: "3대 배포 경로(Hub · 소스 빌드 · 오프라인), 7단계 배포 재생 현황 및 비공개 클러스터 연결 진단"
      },
      "settings-scope": {
        title: "관제 범위",
        summary: "FDAI가 관측할 구독·리소스 그룹 범위 설정과 초기 설정 준비 상태 점검"
      },
      "settings-models": {
        title: "AI 모델",
        summary: "T0/T1/T2 라우팅 정책, 승인된 Azure OpenAI 카탈로그 및 기능별 모델 바인딩"
      },
      "settings-runtime": {
        title: "운영 정책",
        summary: "Shadow 불변식, 자율성·위험 한도, 고영향 변경 위험 확인 및 실행 가드레일"
      },
      "settings-iam": {
        title: "사용자 · 권한",
        summary: "승인자·실행자 분리 불변식, Owner/Operator/Viewer 권한 매트릭스, 담당자 배정 및 권한 요청 인박스"
      },
      "settings-integrations": {
        title: "외부 연동",
        summary: "A1 승인(Teams 양방향), A2/A4 알림(Slack·Webhook·Email), URL 마스킹/테스트 발송 및 이메일 미리보기"
      },
      "settings-diagnostics": {
        title: "시스템 상태 진단",
        summary: "조회 전용 실시간 진단: 핵심 6개 서비스 상태 표 및 주요 인프라 4종 연결 진단"
      },
      "settings-memory": {
        title: "저장된 운영 메모",
        summary: "범위별 운영 메모 필터, 만료 카운트다운·연장·삭제 확인 및 압축 이력"
      }
    };
    function getPanelMetaKo(pid, fallbackEl) {
      if (pid && Object.prototype.hasOwnProperty.call(PANEL_META_KO, pid)) {
        return PANEL_META_KO[pid];
      }
      return {
        title: fallbackEl?.getAttribute("data-panel-title") || "설정",
        summary: fallbackEl?.getAttribute("data-panel-summary") || ""
      };
    }
    const LAB_IDS = new Set([
      "labs", "aks-commerce", "assurance-twin", "forecast-learning",
      "conversation-assurance", "context-selection-comparisons", "agent-gateway"
    ]);
    const THEME_STORAGE_KEY = ["fdai", "mockup", "theme"].join("-");

    function enhanceSettingsCode(root = document, opts = {}) {
      const api = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (!api) return;
      const forceRebuild = Boolean(opts && opts.forceRebuild);
      const scope = root instanceof Element || root instanceof Document ? root : document;
      const preNodes = scope === document
        ? scope.querySelectorAll(".settings-body pre, #fdaiFloatDrawer pre")
        : (scope.matches?.("pre") ? [scope] : scope.querySelectorAll("pre"));
      preNodes.forEach((pre) => {
        const existingBlock = pre.closest(".cs-code-block");
        if (existingBlock && pre.querySelector("code") && !forceRebuild) return;
        const source = pre.textContent || "";
        const isTfPreview = pre.id === "slIamAzureTfPreview" || pre.id === "slVmDzTfPreview";
        const isEmailPreview = Boolean(pre.closest("#slEmailPreviewText"));
        const lang = pre.getAttribute("data-code-lang")
          || pre.getAttribute("data-settings-code-lang")
          || (isTfPreview ? "hcl" : (isEmailPreview ? "email" : ""));
        const rawTitle = pre.getAttribute("data-code-title")
          || pre.getAttribute("data-settings-code-title")
          || (pre.id === "slIamAzureTfPreview"
            ? "terraform.tfvars"
            : (pre.id === "slVmDzTfPreview"
              ? "vm-forensic-optin.tfvars"
              : (isEmailPreview ? "알림 이메일 · 일반텍스트" : "")));
        const displayTitle = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(rawTitle) : rawTitle;
        const preId = pre.id || "";
        const block = existingBlock || typeof api.highlightElement !== "function"
          ? api.createBlock(source, lang, { title: displayTitle, copyable: true, preId })
          : api.highlightElement(pre, lang, { title: displayTitle, copyable: true, preId });
        if (!block) return;
        const nextPre = block.querySelector("pre");
        if (nextPre) {
          if (preId && nextPre.id !== preId) nextPre.id = preId;
          if (lang) nextPre.setAttribute("data-code-lang", lang);
          if (rawTitle) nextPre.setAttribute("data-code-title", rawTitle);
          nextPre.dataset.hlDone = "1";
        }
        if (preId === "slIamAzureTfPreview") {
          const copyBtn = block.querySelector(".cs-code-copy");
          if (copyBtn) copyBtn.id = "slIamAzureCopyBtn";
        }
        if (existingBlock) existingBlock.replaceWith(block);
        else if (block !== pre && pre.isConnected) pre.replaceWith(block);
      });
      if (typeof api.enhanceAll === "function") {
        api.enhanceAll(scope);
      }
      const json = document.getElementById("slRuntimeJson");
      const preview = document.getElementById("slRuntimeJsonPreview");
      if (json && preview && (scope === document || scope.contains(preview))) {
        const previewTitle = window.fdaiV1I18n?.t
          ? window.fdaiV1I18n.t("읽기 전용 정책 미리보기")
          : "읽기 전용 정책 미리보기";
        if (typeof api.highlightElement === "function") {
          api.highlightElement(preview, "json", { text: json.value, title: previewTitle, copyable: true });
        } else {
          const rBlock = api.createBlock(json.value, "json", { title: previewTitle, copyable: true });
          const rPre = rBlock.querySelector("pre");
          if (rPre) rPre.dataset.hlDone = "1";
          preview.replaceChildren(rBlock);
        }
      }
    }

    const SETTINGS_ACTION_HELP = [
      ["[data-sl-save]", "서버 저장 요청", "현재 패널의 설정을 서버에 제출합니다. 영속 저장 여부는 응답으로 확인하며 읽기 전용 검증은 저장 완료가 아닙니다."],
      ["[data-sl-reset]", "입력 변경 취소", "현재 패널의 저장하지 않은 입력값을 마지막으로 불러온 값으로 되돌립니다. 서버 설정은 변경하지 않습니다."],
      ["[data-sl-theme], [data-sl-browser-pref]", "브라우저 로컬 설정", "이 브라우저의 표시 환경만 저장합니다. 계정 설정이나 서버 정책은 변경하지 않습니다."],
      ["#slGeneralDefaultsBtn, #slGeneralDefaultsYesBtn", "계정 설정 기본값 입력", "2단계 확인 후 계정 설정 입력값을 기본값으로 채웁니다. 별도의 서버 저장 요청 전에는 반영되지 않습니다."],
      ["#slCopyT2DraftBtn, #slIamAzureCopyBtn", "읽기 전용 초안 복사", "클립보드에 초안만 복사합니다. 설정 저장, Terraform 실행 또는 Azure 권한 변경은 하지 않습니다."],
      ["#slDiagCopyBtn", "마스킹된 진단 요약 복사", "시크릿과 DSN을 제외한 진단 요약을 클립보드에 복사합니다. 시스템 상태는 변경하지 않습니다."],
      ["#slValidateT2Btn", "T2 정책 검증", "선택한 모델 조합의 서버 안전 규칙을 검사합니다. 모델 호출이나 배포 변경은 하지 않습니다."],
      ["#slIamAzureSaveBtn", "Azure IAM 초안 저장 요청", "권한 그룹 초안을 검사하고 허용된 경우 감사 기록과 함께 저장합니다. Azure 권한은 직접 변경하지 않습니다."],
      ["#slIamAssignUserBtn, #slIamAssignStewardBtn, #slIamReqSubmitBtn", "IAM 기록 저장 요청", "입력한 대상과 범위에 대한 역할, 담당자 또는 권한 요청 기록을 서버에 제출합니다. 서버 권한 검증은 그대로 적용됩니다."],
      ["[data-iam-decide]", "권한 요청 검토 결정", "선택한 권한 요청을 승인하거나 반려합니다. 확인 후 운영 이력에 기록하며 Entra ID 앱 역할 반영을 별도 확인합니다."],
      ["[data-mem-del-ask], [data-mem-del-yes]", "선택한 메모 삭제 요청", "2단계 확인 후 선택한 운영 메모의 삭제 요청을 제출합니다. 다른 메모와 원본 운영 근거는 대상이 아닙니다."],
      ["[data-mem-extend]", "선택한 메모 기한 연장 요청", "선택한 운영 메모의 보존 기한을 14일 연장하도록 요청합니다. 실제 기한은 다시 불러온 기록으로 확인합니다."],
      ["#slMemoryResetBtn, #slCollectorResetBtn, #slIamUserResetBtn, [data-sl-memory-reset]", "화면 필터 초기화", "검색어와 범위 필터만 초기화합니다. 저장된 데이터는 삭제하거나 변경하지 않습니다."],
      ["[data-sl-webhook-test], #slWebhookProbeBtn, #slA1TestBtn", "연결 안전 경계 검사", "입력한 연결의 안전 경계를 검사합니다. 원격 전송 미측정과 경계 검증 결과를 구분하며 연결 성공을 추정하지 않습니다."],
      ["#slA1PlanBtn", "승인 연결 계획 질문", "채팅에 보호 계획 작성 요청을 넣습니다. 승인 채널을 활성화하거나 서버에 계획을 저장하지 않습니다."],
      ["#slFormatJsonBtn", "정책 JSON 입력 정렬", "입력한 JSON의 형식을 정렬합니다. 정책 리비전은 저장하지 않습니다."],
      ["[data-sl-switch]", "저장 전 설정 입력", "현재 패널의 입력값만 바꿉니다. 별도의 저장 요청과 서버 검증 전에는 계정 또는 운영 정책에 반영하지 않습니다."],
      ["#slEnvRefreshBtn, #slDiagRefreshBtn, #slBoundaryRetryBtn", "현재 패널 다시 조회", "현재 패널의 측정 기록을 다시 불러옵니다. 운영 리소스나 설정은 변경하지 않습니다."],
      ["[data-sl-mask-toggle]", "마스킹된 연동 주소 표시", "서버가 제공한 표시용 주소를 잠시 보여 주거나 숨깁니다. 시크릿을 조회하거나 연결 설정을 저장하지 않습니다."],
      ["[data-email-preview-mode]", "알림 미리보기 표시 형식", "현재 화면의 알림 미리보기를 HTML 또는 텍스트로 전환합니다. 이메일을 발송하지 않습니다."],
      ["#slModelAddBtn", "AI 모델 배포 등록", "입력한 공급자·모델 배포를 카탈로그와 T1/T2 선택 후보에 추가합니다. 비밀키는 저장하지 않으며 프로덕션 엔드포인트를 직접 교체하지 않습니다."],
      ["[data-model-del]", "등록 모델 배포 삭제", "2단계 확인 후 사용자가 등록한 모델 배포만 카탈로그에서 삭제합니다. 시스템 관측 배포는 보호됩니다."],
      ["#slMemCreateBtn", "운영 참조 메모 등록", "선택한 범위에 참조 전용 운영 메모를 등록합니다. 실행·승인 권한은 부여하지 않으며 비밀키·개인정보는 차단됩니다."],
      ["#slCollectorMoreBtn", "수집기 목록 펼치기", "추가 정상 수집기 목록의 표시만 전환합니다. 저장된 설정은 변경하지 않습니다."],
      ["#slMemoryPolicyModalBtn, #slMemModalConfirmBtn", "보존 정책 안내 확인", "운영 메모 보존·삭제 안전 규칙을 읽고 확인합니다. 메모나 보존 기한은 변경하지 않습니다."],
      ["#slGeneralDefaultsNoBtn, [data-mem-del-no], #slMemModalCancelBtn, #slMemModalCloseBtn, #slStayHereBtn", "요청 없이 닫기", "열린 확인 또는 안내를 닫습니다. 서버에 변경 요청을 보내지 않습니다."],
      ["#slDiscardAndGoBtn", "입력 변경 취소 후 이동", "현재 패널에서 저장하지 않은 입력값을 되돌린 뒤 선택한 패널로 이동합니다. 서버 설정은 변경하지 않습니다."],
      ["#slCloseSettingsBtn", "설정 닫기 (Esc)", "설정을 닫고 이전 화면으로 돌아갑니다. 미저장 변경이 있으면 먼저 확인합니다."],
    ];

    function annotateSettingsActions(root = document) {
      SETTINGS_ACTION_HELP.forEach(([selector, title, body]) => {
        root.querySelectorAll(selector).forEach((button) => {
          button.setAttribute("data-ut-title", title);
          button.setAttribute("data-ut-body", body);
          button.setAttribute("data-ut-tone", "neutral");
        });
      });
      root.querySelectorAll("[data-sl-webhook-test], [data-mem-extend], #slIamUserResetBtn, #slGeneralDefaultsBtn, #slIamAzureSaveBtn").forEach((button) => {
        if (button.getAttribute("aria-busy") === "true") return;
        const trBtn = (ko) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko) : ko);
        if (button.hasAttribute("data-sl-webhook-test")) button.textContent = trBtn("연결 경계 검사");
        else if (button.hasAttribute("data-mem-extend")) button.textContent = trBtn("기한 연장 요청 (+14일)");
        else if (button.id === "slIamUserResetBtn") button.textContent = trBtn("필터 초기화");
        else if (button.id === "slGeneralDefaultsBtn") button.textContent = trBtn("계정 기본값 채우기");
        else if (button.id === "slIamAzureSaveBtn") button.textContent = trBtn("IAM 초안 저장 요청");
      });
    }

    const confirmedSettingsActions = new WeakSet();
    let cancelSettingsConfirmation = null;
    function requestSettingsConfirmation(button) {
      cancelSettingsConfirmation?.();
      const box = document.createElement("div");
      box.className = "sl-inline-confirm sl-action-confirm";
      box.setAttribute("role", "group");
      box.setAttribute("aria-label", "설정 변경 영향 확인");
      const text = document.createElement("p");
      const row = button.closest("[data-iam-req], [data-mem-row]");
      const panel = button.closest("[data-panel-id]");
      const iamDecide = button.getAttribute("data-iam-decide");
      const iamReqId = row?.getAttribute("data-iam-req") || "";
      const confirmHost = iamDecide ? row?.querySelector("[data-iam-confirm-host]") : null;
      if (iamDecide && iamReqId) {
        const subjectText = row?.querySelector(".sl-iam-req-subject")?.textContent?.trim() || iamReqId;
        const roleText = row?.querySelector(".sl-iam-role-pill")?.textContent?.trim() || "";
        text.textContent = iamDecide === "approve"
          ? `${subjectText} 대상 ${roleText} 권한 요청(${iamReqId})을 승인합니다. 운영 이력에 즉시 기록되며 Entra ID 앱 역할 반영을 별도 확인하세요.`
          : `${subjectText} 대상 ${roleText} 권한 요청(${iamReqId})을 반려합니다. 반려 사유가 운영 이력에 기록됩니다.`;
      } else {
        text.textContent = `영향 범위: ${iamReqId || row?.getAttribute("data-mem-id") || panel?.getAttribute("data-panel-title") || "현재 설정"} · ${button.getAttribute("data-ut-body")}`;
      }
      const tools = document.createElement("div");
      tools.className = "toolbar-inline";
      const yes = document.createElement("button");
      yes.type = "button";
      yes.className = "cs-btn cs-btn-sm cs-btn-accent";
      yes.textContent = iamDecide === "approve" ? "권한 승인 확정" : (iamDecide === "reject" ? "권한 반려 확정" : "영향 확인 후 요청");
      const no = document.createElement("button");
      no.type = "button";
      no.className = "cs-btn cs-btn-sm";
      no.textContent = "취소";
      const close = (restoreFocus = false) => {
        box.remove();
        button.hidden = false;
        cancelSettingsConfirmation = null;
        if (restoreFocus) button.focus();
      };
      cancelSettingsConfirmation = close;
      no.addEventListener("click", () => close(true));
      yes.addEventListener("click", () => {
        close();
        if (!button.isConnected || button.disabled) {
          toast("입력 상태가 바뀌었습니다. 값을 확인한 뒤 다시 요청하세요.");
          return;
        }
        confirmedSettingsActions.add(button);
        button.click();
      });
      tools.append(yes, no);
      box.append(text, tools);
      if (confirmHost) {
        confirmHost.replaceChildren(box);
      } else {
        button.after(box);
        button.hidden = true;
      }
      yes.focus();
    }

    function isActionPreValidationBlocked(button) {
      if (!button) return false;
      if (button.id === "slIamAssignUserBtn") {
        const sub = (document.getElementById("slIamUserSubject")?.value || "").trim();
        const reason = (document.getElementById("slIamUserReason")?.value || "").trim();
        const scopeSel = document.getElementById("slIamUserScope")?.value || "subscription";
        const scopeCustom = (document.getElementById("slIamUserScopeCustom")?.value || "").trim();
        return !sub || reason.length < 10 || (scopeSel === "__custom__" && !scopeCustom);
      }
      if (button.id === "slIamAssignStewardBtn") {
        const id = (document.getElementById("slIamStewardId")?.value || "").trim();
        const reason = (document.getElementById("slIamStewardReason")?.value || "").trim();
        return !id || reason.length < 10;
      }
      if (button.id === "slIamReqSubmitBtn") {
        const req = (document.getElementById("slIamReqRequester")?.value || "").trim();
        const reason = (document.getElementById("slIamReqReason")?.value || "").trim();
        const scopeSel = document.getElementById("slIamReqScope")?.value || "subscription";
        const scopeCustom = (document.getElementById("slIamReqScopeCustom")?.value || "").trim();
        return !req || reason.length < 20 || (scopeSel === "__custom__" && !scopeCustom);
      }
      if (button.id === "slModelAddBtn") {
        const famSel = document.getElementById("slModelAddFamily")?.value || "";
        const fam = famSel === "__custom__" ? (document.getElementById("slModelAddFamilyCustom")?.value || "").trim() : famSel.trim();
        const dep = (document.getElementById("slModelAddDeploymentName")?.value || "").trim();
        return !fam || !dep;
      }
      if (button.id === "slMemCreateBtn") {
        const body = (document.getElementById("slMemCreateBody")?.value || "").trim();
        return body.length < 10;
      }
      return false;
    }

    document.addEventListener("click", (ev) => {
      const button = ev.target?.closest?.("[data-sl-save], [data-iam-decide], [data-mem-extend], [data-model-del], #slModelAddBtn, #slMemCreateBtn, #slIamAzureSaveBtn, #slIamAssignUserBtn, #slIamAssignStewardBtn, #slIamReqSubmitBtn");
      if (!button || button.disabled) return;
      if (isActionPreValidationBlocked(button)) return;
      if (confirmedSettingsActions.has(button)) {
        confirmedSettingsActions.delete(button);
        return;
      }
      ev.preventDefault();
      ev.stopImmediatePropagation();
      annotateSettingsActions();
      requestSettingsConfirmation(button);
    }, true);
    document.addEventListener("input", () => cancelSettingsConfirmation?.());
    document.addEventListener("change", () => cancelSettingsConfirmation?.());

    function renderStatusBadge(container, tone, label, tipTitle, tipBody) {
      if (!container) return;
      const span = document.createElement("span");
      const safeTone = ["live", "sre", "sec", "human", "neutral"].includes(tone) ? tone : "neutral";
      span.className = `cs-status-inline tone-${safeTone}`;
      if (tipTitle) {
        span.setAttribute("data-ut-title", tipTitle);
        span.setAttribute("data-ut-body", tipBody || "");
        span.setAttribute("data-ut-tone", safeTone);
      }
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      span.append(dot, document.createTextNode(String(label || "")));
      container.replaceChildren(span);
    }

    function setBadgeElement(badgeEl, tone, label) {
      if (!badgeEl) return;
      const safeTone = ["live", "sre", "sec", "human", "neutral"].includes(tone) ? tone : "neutral";
      const useInline = badgeEl.classList.contains("cs-status-inline") || [
        "slGeneralStatusBadge",
        "slEnvCollectorUnmeasured",
        "slModelsStatusBadge",
        "slIamAzureGroupBadge",
        "slIamPendingCount",
        "slIntegrationsBadge",
        "slA1StateBadge",
      ].includes(badgeEl.id);
      badgeEl.className = `${useInline ? "cs-status-inline" : "cs-badge"} tone-${safeTone}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      badgeEl.replaceChildren(dot, document.createTextNode(String(label || "")));
    }

    async function runWithSubmitLock(btn, fn) {
      if (!btn) return fn();
      if (btn.getAttribute("aria-busy") === "true") return;
      const wasDisabled = btn.disabled;
      btn.setAttribute("aria-busy", "true");
      btn.disabled = true;
      try {
        return await fn();
      } catch (_err) {
        console.error("Settings action failed before completion.");
        toast("요청을 완료하지 못했습니다. 입력값은 유지됩니다. 연결 상태를 확인한 뒤 다시 시도하세요.");
      } finally {
        btn.setAttribute("aria-busy", "false");
        if (btn.id === "slIamReqSubmitBtn") {
          btn.disabled = (document.getElementById("slIamReqReason")?.value || "").trim().length < 20;
        } else if (!wasDisabled && !btn.hasAttribute("data-sl-action-complete")) {
          btn.disabled = false;
        }
        const form = btn.closest("[data-sl-form-panel]");
        if (form && btn.hasAttribute("data-sl-save")) evaluateFormPanel(form);
        enhanceSettingsCode();
        annotateSettingsActions();
      }
    }

    let webhookAutoRemaskTimer = null;
    function hideRevealedWebhookUrls() {
      if (webhookAutoRemaskTimer) {
        window.clearTimeout(webhookAutoRemaskTimer);
        webhookAutoRemaskTimer = null;
      }
      document.querySelectorAll("[data-sl-mask-toggle]").forEach((btn) => {
        if (btn.getAttribute("aria-pressed") === "true") {
          btn.setAttribute("aria-pressed", "false");
          btn.textContent = "표시";
          const codeId = btn.getAttribute("data-sl-mask-toggle");
          const code = codeId ? document.getElementById(codeId) : null;
          if (code) code.textContent = code.getAttribute("data-masked") || "";
        }
      });
    }
    function scheduleWebhookAutoRemask() {
      if (webhookAutoRemaskTimer) window.clearTimeout(webhookAutoRemaskTimer);
      webhookAutoRemaskTimer = window.setTimeout(() => {
        webhookAutoRemaskTimer = null;
        hideRevealedWebhookUrls();
      }, 15000);
    }

    let toastTimer = null;
    function toast(msg) {
      let el = document.getElementById("fdaiToast");
      if (!el) {
        el = document.createElement("div");
        el.id = "fdaiToast";
        el.className = "fdai-toast";
        el.setAttribute("role", "status");
        el.setAttribute("aria-live", "polite");
        document.body.appendChild(el);
      }
      el.textContent = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(msg) : msg;
      el.hidden = false;
      if (toastTimer) window.clearTimeout(toastTimer);
      toastTimer = window.setTimeout(() => { el.hidden = true; }, 3200);
    }

    function nowTime(isoOrMs) {
      const src = isoOrMs == null ? Date.now() : isoOrMs;
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          const out = window.fdaiTimezone.format(src, { timeOnly: true });
          if (out) return String(out);
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      const d = typeof src === "number" ? new Date(src) : new Date(String(src));
      if (Number.isNaN(d.getTime())) return "--:--:--";
      const tzPref = document.documentElement.getAttribute("data-display-tz") || "";
      if (tzPref === "UTC" || tzPref === "Asia/Seoul") {
        try {
          return new Intl.DateTimeFormat("en-GB", {
            timeZone: tzPref,
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hour12: false
          }).format(d);
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      if (window.fdaiV1Humanize?.localClock) return window.fdaiV1Humanize.localClock(src);
      const pad = (n) => String(n).padStart(2, "0");
      return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    }

    function formatRelativeAgeKo(rxMs) {
      if (!rxMs) return "";
      const sec = Math.max(0, Math.floor((Date.now() - rxMs) / 1000));
      if (sec <= 3) return "방금 전";
      if (sec < 60) return `${sec}초 전`;
      if (sec < 3600) return `${Math.floor(sec / 60)}분 전`;
      return `${Math.floor(sec / 3600)}시간 전`;
    }

    function isValidIanaTz(raw) {
      const tz = String(raw || "").trim();
      if (!tz || tz.length > 64 || tz.includes("..")) return false;
      try {
        Intl.DateTimeFormat(undefined, { timeZone: tz });
        return tz === "UTC" || tz.includes("/");
      } catch (_err) {
        return false;
      }
    }

    function isLiveMode() {
      if (window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") {
        return window.fdaiV1Live.isLiveMode();
      }
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    }

    function debounce(fn, waitMs) {
      let timer = null;
      return (...args) => {
        if (timer) window.clearTimeout(timer);
        timer = window.setTimeout(() => {
          timer = null;
          fn(...args);
        }, waitMs);
      };
    }

    const panelAbortControllers = new Map();
    const panelHydratedAt = new Map();
    const panelHydrateInflight = new Map();
    const PANEL_FRESH_TTL_MS = 2500;
    let activePanelFetchSignal = null;

    function abortInactivePanelRequests(keepPid) {
      panelAbortControllers.forEach((ctrl, pid) => {
        if (pid !== keepPid) {
          try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
          panelAbortControllers.delete(pid);
        }
      });
    }

    async function callSettingsApi(path, method, payload, extraOpts) {
      try {
        const upper = (method || "GET").toUpperCase();
        const signal = extraOpts?.signal || (upper === "GET" && extraOpts?.noPanelAbort !== true ? activePanelFetchSignal : null);
        // Use shared in-flight deduplication & 1.5s cache for un-aborted GET calls when available
        if (upper === "GET" && !signal && !extraOpts?.bypassCache && window.fdaiV1Live && typeof window.fdaiV1Live.fetchJsonSafe === "function") {
          const data = await window.fdaiV1Live.fetchJsonSafe(path);
          if (data !== null && data !== undefined) {
            return { ok: true, status: 200, data };
          }
        }
        const opts = {
          method: upper,
          headers: { Accept: "application/json" }
        };
        if (signal) opts.signal = signal;
        if (payload !== undefined) {
          opts.headers["Content-Type"] = "application/json";
          opts.body = JSON.stringify(payload);
        }
        const resp = await fetch(path, opts);
        let data = null;
        try { data = await resp.json(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        return { ok: resp.ok, status: resp.status, data };
      } catch (err) {
        if (err && err.name === "AbortError") {
          return { ok: false, status: 0, data: null, aborted: true };
        }
        return { ok: false, status: 0, data: null };
      }
    }

    function routeToLabs(labId, itemId) {
      const target = LAB_IDS.has(labId) ? labId : "labs";
      window.location.assign(buildCrossPanelUrl(target, itemId));
    }

    function settingsPanelUrl(panelId) {
      if (typeof window.fdaiPanelUrl === "function") return window.fdaiPanelUrl(panelId);
      if (SETTINGS_IDS.has(panelId)) return `/settings/${panelId.slice("settings-".length)}`;
      if (LAB_IDS.has(panelId)) return panelId === "labs" ? "/labs" : `/labs/${encodeURIComponent(panelId)}`;
      return `/${encodeURIComponent(panelId)}`;
    }

    const CROSS_PANEL_FALLBACK_URLS = Object.freeze({
      onboarding: "/settings/scope",
      provision: "/settings/provision",
      "llm-cost": "/overview/llm-cost",
      github: "/governance/github",
      ontology: "/governance/ontology",
      audit: "/evidence/audit",
      "trust-routing": "/governance/trust-routing",
      live: "/operations/live",
      dashboard: "/overview/dashboard",
      handover: "/agents/handover"
    });
    function buildCrossPanelUrl(panelId, itemId) {
      if (window.fdaiV1Selection?.buildItemUrl) {
        return window.fdaiV1Selection.buildItemUrl(panelId, itemId || null);
      }
      const base = CROSS_PANEL_FALLBACK_URLS[panelId] || settingsPanelUrl(panelId);
      return itemId ? `${base}?item=${encodeURIComponent(String(itemId))}` : base;
    }

    const SL_ENV_LABELS = {
      dev: "개발 환경",
      local: "로컬 실행 환경",
      prod: "운영 환경",
      production: "운영 환경",
      staging: "스테이징 환경"
    };
    const SL_PROBE_LABELS = {
      "audit.append": ["감사 로그 기록 점검", "운영 이력에 새 이벤트를 정상 기록할 수 있는지 검증합니다."],
      "catalog-semantic.runtime": ["의미론 카탈로그 런타임 점검", "대화·운영 개념 해석 카탈로그가 정상 적재되었는지 점검합니다."],
      "kill-switch.read": ["긴급 중단 스위치 상태 점검", "긴급 중단(Kill Switch) 상태를 즉시 읽을 수 있는지 확인합니다."],
      "model.cross-check.0.0": ["AI 모델 교차 검증기 응답 점검", "독립 교차 검증 모델 호출 경로의 응답성을 확인합니다."],
      "model.embedding": ["임베딩 모델 응답 점검", "의미 검색용 임베딩 모델 응답을 점검합니다."],
      "policy.compile": ["운영 정책(Rego) 컴파일 점검", "안전 통제 정책(Rego) 컴파일 및 평가를 검증합니다."],
      "postgres.state": ["PostgreSQL 상태 저장소 점검", "영속 상태 저장소 읽기·연결 상태를 점검합니다."],
      "case-history-collector": ["장애·운영 사례 이력 수집기", "과거 장애 및 운영 사례 학습 이력을 수집합니다."],
      "azure-resource-graph": ["Azure 리소스 그래프 수집기", "Azure 구독 리소스 인벤토리를 읽기 전용으로 수집합니다."],
      "aks-workload-observer": ["AKS 워크로드 관측 수집기", "AKS 파드·노드풀 상태를 읽기 전용으로 관측합니다."],
      "focus-cost-export": ["Azure FOCUS 비용 내보내기 수집기", "Azure FOCUS 일일 비용 내보내기 데이터를 수집합니다."]
    };
    const SL_FAILURE_LABELS = {
      case_history_unconfigured: "사례 이력 저장소 미구성",
      billing_export_container_unconfigured: "비용 내보내기 컨테이너 미연결",
      cost_management_reader_missing: "구독 비용 읽기 권한 미확인",
      audit_link_broken: "앞 기록과 이어지지 않는 운영 이력 발견",
      audit_log_empty: "운영 이력이 아직 없음",
      audit_log_unreadable: "운영 이력 표를 읽지 못함",
      not_configured: "미구성",
      not_measured: "미측정"
    };
    const SL_CAP_LABELS = {
      "t1.embedding": ["임베딩 (검색·의미 벡터)", "문서·리소스 의미 검색용 벡터 임베딩을 생성합니다."],
      "t1.judge": ["경량 분류·판정", "반복 운영 이벤트 분류 및 초기 품질 판정을 수행합니다."],
      "t2.reasoner.primary": ["심층 추론 주 모델", "복합 장애 원인 분석(RCA) 및 규칙으로 풀리지 않는 사례 분석을 담당합니다."],
      "t2.reasoner.secondary": ["독립 교차 검증기", "주 모델과 다른 공급자로 T2 추론 결과를 교차 검증합니다."],
      "t1.narrator": ["대화 요약", "운영자 대화 요약과 일일 브리핑 초안을 생성합니다."]
    };
    const SL_ACTOR_LABELS = {
      "fdai.core.control_loop": "핵심 제어 루프 (Odin)",
      "fdai.measurement": "관측 수집기 (Heimdall)",
      "fdai.core.hil_resume": "승인 워크플로 (Var)",
      "fdai.core.hil_resume.load_control": "승인 부하 제어기 (Var)",
      "fdai.delivery.observation_campaign": "관측 캠페인 수집기",
      "fdai.core.rca": "원인 분석 엔진 (Mimir RCA)",
      "saga": "운영 이력 (Saga)",
      "bragi": "대화 내레이터 (Bragi)",
      "runtime.startup": "런타임 기동 점검",
      "fdai.system": "FDAI 시스템",
      "handover-readiness-observer": "인수인계 준비도 관측기"
    };
    const SL_SERVICE_INFO = {
      "fdai-operator-service": ["운영자 API 서비스", ":8010", "로그인, 권한, 설정과 운영 데이터 조회를 맡는 API입니다."],
      "fdai-document-ingestion-api": ["문서 수집 API", ":8011", "업로드한 런북과 정책 문서를 받아 검사합니다."],
      "fdai-document-processing-worker": ["문서 처리 워커", ":8012", "문서에서 글자를 읽어 검색할 수 있게 만듭니다."],
      "fdai-isolated-executor": ["격리 실행기 (Thor)", ":8013", "승인된 조치만 별도 계정으로 실행합니다."],
      "fdai-core-control-plane": ["핵심 제어 서비스", ":8014", "에이전트의 작업을 조율하고 정책을 평가합니다."],
      "fdai-system-knowledge-service": ["시스템 지식 서비스", ":8016", "저장된 지식과 그 출처를 검색합니다."]
    };

    const slHumanize = {
      env(raw) {
        const s = String(raw || "").trim();
        if (!s) return "미측정";
        return SL_ENV_LABELS[s.toLowerCase()] || s;
      },
      probeName(raw, probe) {
        const s = String(raw || "").trim();
        if (!s) return "수집기 점검";
        const fact = window.fdaiSettingsFacts.probeText(s, probe);
        if (fact) return fact[0][0];
        if (SL_PROBE_LABELS[s]) return SL_PROBE_LABELS[s][0];
        return window.fdaiV1Humanize?.action ? window.fdaiV1Humanize.action(s) : s;
      },
      probeDesc(raw, probe) {
        const s = String(raw || "").trim();
        const fact = window.fdaiSettingsFacts.probeText(s, probe);
        if (fact) return fact[1][0];
        return SL_PROBE_LABELS[s]?.[1] || "실행 환경 준비 상태를 검증하는 점검 항목입니다.";
      },
      probeStatus(raw) {
        const s = String(raw || "").trim().toLowerCase();
        if (s === "passed" || s === "live" || s === "healthy") return "정상";
        if (s === "failed" || s === "degraded") return "주의";
        if (s === "not-measured" || s === "unmeasured" || !s) return "미수집";
        return window.fdaiV1Humanize?.mode ? window.fdaiV1Humanize.mode(s) : raw;
      },
      failureClass(raw) {
        const s = String(raw || "").trim();
        if (!s) return "없음";
        return SL_FAILURE_LABELS[s] || s;
      },
      capabilityName(raw) {
        const s = String(raw || "").trim();
        if (!s) return "모델 기능";
        return SL_CAP_LABELS[s]?.[0] || s;
      },
      capabilityDesc(raw) {
        const s = String(raw || "").trim();
        return SL_CAP_LABELS[s]?.[1] || "승인된 AI 모델 카탈로그에 바인딩된 운영 기능입니다.";
      },
      actor(raw) {
        const s = String(raw || "").trim();
        if (!s) return "미측정";
        if (s.includes("@")) return s;
        const low = s.toLowerCase();
        if (SL_ACTOR_LABELS[low]) return SL_ACTOR_LABELS[low];
        if (window.fdaiV1Humanize?.actor) return window.fdaiV1Humanize.actor(s);
        return s;
      },
      role(raw) {
        const s = String(raw || "").trim();
        if (s === "Owner") return "소유자";
        if (s === "Approver") return "승인자";
        if (s === "Contributor") return "엔지니어";
        if (s === "Operator") return "운영자";
        if (s === "Reader" || s === "Viewer") return "조회자";
        return s || "운영자";
      },
      cleanParens(raw) {
        const s = String(raw || "").trim();
        if (!s) return "";
        return s.replace(/\)\s*\(/g, " · ").replace(/\s{2,}/g, " ");
      },
      rule(raw) {
        if (!raw) return "-";
        if (window.fdaiV1Humanize?.ruleId) return window.fdaiV1Humanize.ruleId(raw);
        return String(raw);
      },
      remediation(raw) {
        if (!raw) return "-";
        if (window.fdaiV1Humanize?.remediationAction) return window.fdaiV1Humanize.remediationAction(raw);
        return String(raw);
      },
      severity(raw) {
        if (!raw) return "미수집";
        if (window.fdaiV1Humanize?.severity) return window.fdaiV1Humanize.severity(raw);
        return String(raw);
      },
      scopeLabel(raw) {
        const s = String(raw || "").trim();
        if (!s) return "관측 범위";
        if (/^scope-[0-9a-f]{8,}$/i.test(s)) return "연결된 Azure 구독";
        const rgMatch = s.match(/\/resourceGroups\/([^/]+)(?:\/providers\/[^/]+\/[^/]+\/([^/]+))?/i);
        if (rgMatch) {
          return rgMatch[2] ? `${rgMatch[2]} (${rgMatch[1]})` : `리소스 그룹 ${rgMatch[1]}`;
        }
        if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(s)) {
          return `구독 · ${s.slice(0, 8)}`;
        }
        return s;
      },
      retentionPolicyName(policyId, famKo) {
        const pid = String(policyId || "").trim();
        if (!pid) return famKo || "보존 정책";
        if (famKo && famKo !== "-") return `${famKo} 보존 정책`;
        return pid.replace(/[_-]+/g, " ");
      },
      serviceName(raw) {
        const s = String(raw || "").trim();
        return SL_SERVICE_INFO[s]?.[0] || s || "서비스";
      },
      serviceDesc(raw) {
        const s = String(raw || "").trim();
        return SL_SERVICE_INFO[s]?.[2] || "FDAI 핵심 런타임 서비스입니다.";
      },
      ocrProvider(raw) {
        const s = String(raw || "").trim().toLowerCase();
        if (s === "local_rust" || s === "local_python") return "Rust OCR";
        if (s === "azure_doc_intel" || s === "azure_document_intelligence") return "Azure Document Intelligence";
        return s ? raw : "미수집";
      },
      scope(raw) {
        const s = String(raw || "").trim().toLowerCase();
        if (s === "subscription") return "구독";
        if (s === "resource-group") return "리소스 그룹";
        if (s === "resource") return "리소스";
        return raw || "전체";
      },
      retentionText(raw) {
        const s = String(raw || "").trim();
        if (!s) return "-";
        const map = {
          partition_purge: "파티션 단위 삭제",
          soft_delete: "소프트 삭제",
          hard_delete: "영구 삭제",
          crypto_shred: "암호화 폐기",
          retain: "삭제하지 않음",
          unconfigured_retain: "설정 전 · 계속 보관",
          safety_hold_unconfigured: "정책을 정하기 전 기본 보호",
          change_hint: "변경 징후 관측",
          confirmed_tombstone: "확정 삭제 기록",
          tombstone_candidate: "삭제 후보 기록",
          full_observation: "전체 리소스 관측",
          partial_observation: "부분 리소스 관측",
          relationship_observation: "리소스 관계 관측",
          "dev-synthetic-ephemeral": "개발용 임시 보관",
          "hot-only": "빠른 저장소만 사용",
          "warm-archive": "중간 저장소로 이동",
          "cold-archive": "장기 저장소로 이동",
          oi16_synthetic_full_observation: "개발용 시험 관측 기록",
          "oi16-dev-synthetic-certification": "개발용 시험 점검",
          audit_log: "운영 이력 기록",
          operator_memory: "운영 참조 메모",
          incident_evidence: "장애 대응 근거"
        };
        const norm = s.toLowerCase();
        const under = norm.replace(/-/g, "_");
        if (map[s]) return map[s];
        if (map[norm]) return map[norm];
        if (map[under]) return map[under];
        return s.replace(/[_-]+/g, " ");
      },
      ts(raw) {
        if (!raw) return "미측정";
        if (window.fdaiV1Humanize?.timestamp) return window.fdaiV1Humanize.timestamp(raw);
        const d = typeof raw === "number" ? new Date(raw) : new Date(String(raw));
        if (Number.isNaN(d.getTime())) return String(raw);
        const pad = (n) => String(n).padStart(2, "0");
        return `${d.getMonth() + 1}월 ${d.getDate()}일 ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
      }
    };

    const slItemRegistry = new Map();
    let lastLivePulsePayload = null;
    let pendingDeepLinkItemId = null;
    const appliedDeepLinkKeys = new Set();
    const panelPayloadSignatures = new Map();
    const PULSE_REFRESHABLE_PANELS = new Set(["settings-diagnostics", "settings-environment", "settings-provision", "settings-scope", "settings-memory"]);
    const PANEL_PULSE_COOLDOWN_MS = 60000;

    function isSettingsChatOpen() {
      if (typeof window.fdaiIsChatOpen === "function") {
        try { return Boolean(window.fdaiIsChatOpen()); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
      const sb = document.getElementById("fdaiChatSidebar");
      return Boolean(sb && !sb.hidden && sb.getBoundingClientRect().width > 0);
    }

    function isAnySettingsOverlayOrDrawerOpen() {
      const dr = document.getElementById("fdaiFloatDrawer");
      if (dr && !dr.hidden && dr.getBoundingClientRect().width > 0) return true;
      const modal = document.getElementById("slMemoryConfirmModal");
      if (modal && !modal.hidden) return true;
      const backdrop = document.getElementById("fdaiDrawerBackdrop");
      if (backdrop && !backdrop.hidden) return true;
      return false;
    }

    function computeStablePayloadSignature(data) {
      if (!data || typeof data !== "object") return "";
      const VOLATILE_KEYS = new Set([
        "latency_ms", "db_latency_ms", "checked_at", "timestamp", "observed_epoch_ms",
        "observed_at", "recorded_at", "uptime", "uptime_seconds", "rss_mb", "tick",
        "generated_at", "server_time"
      ]);
      try {
        return JSON.stringify(data, (k, v) => (VOLATILE_KEYS.has(k) ? undefined : v));
      } catch (_e) {
        return "";
      }
    }
    let currentSelectedItemId = null;

    function shimmerApi() {
      return window.fdaiV1Shimmer || window.fdaiV1Live?.shimmer || null;
    }

    function isReducedMotionActive() {
      if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
      return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    function syncStreamingMarks(active) {
      const sh = shimmerApi();
      if (!sh || typeof sh.markStreaming !== "function") return;
      const effective = Boolean(active) && !isReducedMotionActive();
      [
        "slLiveBoundaryBar",
        "slEnvVenueStrip",
        "slDiagVenueStrip",
        "slIntegrationsDbSummary"
      ].forEach((id) => {
        const el = document.getElementById(id);
        if (el) sh.markStreaming(el, effective);
      });
    }

    function inferPanelFromItemId(itemId) {
      const id = String(itemId || "").trim().toLowerCase();
      if (!id) return "";
      if (id.startsWith("general:")) return "settings-general";
      if (id.startsWith("collector:") || id.startsWith("lifecycle:")) return "settings-environment";
      if (id.startsWith("prov:") || id.startsWith("stage-")) return "settings-provision";
      if (id.startsWith("scope:") || id.startsWith("onb:") || id.startsWith("onboarding:")) return "settings-scope";
      if (id.startsWith("model:") || id.startsWith("model-policy:")) return "settings-models";
      if (id.startsWith("policy:")) return "settings-runtime";
      if (id.startsWith("actor:") || id.startsWith("user:") || id.startsWith("steward:") || id.startsWith("iam-") || id.startsWith("azure-group:") || id.startsWith("human-role:")) return "settings-iam";
      if (id.startsWith("integration:") || id.startsWith("deliv:")) return "settings-integrations";
      if (id.startsWith("service:") || id.startsWith("infra:")) return "settings-diagnostics";
      if (id.startsWith("memory:") || id.startsWith("memory-scope:") || id.startsWith("retention:")) return "settings-memory";
      return "";
    }

    // R054: Domain cross-journey links for every settings category
    function defaultCrossJourneyLinks(panelId) {
      if (panelId === "settings-environment") {
        return [{ href: "/settings/scope", label: "관제 범위 설정 →" }];
      }
      if (panelId === "settings-provision") {
        return [
          { href: "/settings/scope", label: "관제 범위 설정 →" },
          { href: "/settings/environment", label: "실행 환경 · 수집기 보기 →" },
          { href: "/settings/iam", label: "사용자 · 권한 설정 →" }
        ];
      }
      if (panelId === "settings-scope") {
        return [
          { href: "/settings/provision", label: "배포 · 초기 설정 보기 →" },
          { href: "/settings/environment", label: "실행 환경 · 수집기 보기 →" },
          { href: "/settings/iam", label: "사용자 · 권한 설정 →" }
        ];
      }
      if (panelId === "settings-models") {
        return [{ href: buildCrossPanelUrl("llm-cost", null), label: "AI 비용 · 토큰 사용량 →" }];
      }
      if (panelId === "settings-integrations") {
        return [{ href: buildCrossPanelUrl("github", null), label: "외부 저장소 · GitHub 연동 →" }];
      }
      if (panelId === "settings-memory") {
        return [{ href: buildCrossPanelUrl("ontology", null), label: "온톨로지 · 범위 탐색기 →" }];
      }
      if (panelId === "settings-iam") {
        return [{ href: buildCrossPanelUrl("audit", null), label: "운영 이력 기록 보기 →" }];
      }
      if (panelId === "settings-runtime") {
        return [{ href: buildCrossPanelUrl("trust-routing", null), label: "신뢰 라우팅 정책 보기 →" }];
      }
      if (panelId === "settings-diagnostics") {
        return [{ href: buildCrossPanelUrl("live", null), label: "실시간 관제 화면 보기 →" }];
      }
      return [{ href: buildCrossPanelUrl("dashboard", null), label: "전체 현황 대시보드 →" }];
    }

    // R057: Inject active settings panel & selected item context for AI Chat ("이 화면 질문하기")
    function syncSettingsChatContext(drawerOpts) {
      const pid = getActivePanelId();
      const activePanel = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      const metaKo = getPanelMetaKo(pid, activePanel);
      const panelTitle = metaKo.title;
      const baseSum = metaKo.summary;
      const modeLabel = isLiveMode() ? "실측 모드" : "Sample 모드";
      const writeState = (isLiveMode() && dbWritesAllowed === false) ? "읽기 전용" : "편집 가능";
      const selectedTitle = drawerOpts?.title || "";
      const ctx = {
        panelId: pid,
        panelTitle,
        mode: modeLabel,
        writeState,
        selectedItemId: currentSelectedItemId || null,
        selectedTitle: selectedTitle || null,
        iamSubtab: pid === "settings-iam" ? (document.querySelector("#slIamSubtabs .cs-subtab.is-active")?.getAttribute("data-iam-subtab") || "iam-matrix") : null
      };
      window.fdaiSettingsChatContext = ctx;
      if (activePanel) {
        activePanel.setAttribute("data-base-panel-summary", baseSum);
        const extra = selectedTitle
          ? ` · 선택 항목: ${selectedTitle} (${modeLabel} · ${writeState})`
          : ` · ${modeLabel} · ${writeState}`;
        activePanel.setAttribute("data-panel-summary", `${baseSum}${extra}`);
      }
      const badgeEl = document.getElementById("chatCtxBadge");
      const inspCtx = document.getElementById("chatInspContext");
      const inspSum = document.getElementById("chatInspSummary");
      const ctxLabel = selectedTitle ? `설정 / ${panelTitle} · ${selectedTitle}` : `설정 / ${panelTitle}`;
      if (badgeEl) badgeEl.textContent = ctxLabel;
      if (inspCtx) inspCtx.textContent = ctxLabel;
      if (inspSum) {
        inspSum.textContent = selectedTitle
          ? `${panelTitle} > ${selectedTitle}: ${drawerOpts?.body || "선택한 설정 항목의 영향과 안전 기준을 질문할 수 있습니다."}`
          : `${panelTitle} 컨텍스트 요약: ${baseSum} (${modeLabel} · ${writeState})`;
      }
    }

    function markSelectedElement(el) {
      document.querySelectorAll("[data-sl-item-id].is-sl-selected, [data-sl-item-id].is-selected").forEach((prev) => {
        prev.classList.remove("is-sl-selected", "is-selected");
        prev.setAttribute("aria-selected", "false");
      });
      if (el) {
        el.classList.add("is-sl-selected", "is-selected");
        el.setAttribute("aria-selected", "true");
        currentSelectedItemId = (el.getAttribute("data-sl-item-id") || "").trim() || null;
      } else {
        currentSelectedItemId = null;
      }
    }

    function reapplySelectedHighlight() {
      if (!currentSelectedItemId) return;
      const escId = typeof CSS !== "undefined" && typeof CSS.escape === "function"
        ? CSS.escape(currentSelectedItemId)
        : currentSelectedItemId.replace(/["\\]/g, "\\$&");
      const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      const el = activePanel?.querySelector(`[data-sl-item-id="${escId}"]`);
      if (el) markSelectedElement(el);
    }

    function formatDurationKo(sec) {
      const n = Number(sec);
      if (!Number.isFinite(n) || n <= 0) return "미지정";
      if (n % 86400 === 0) return `${Math.round(n / 86400)}일`;
      if (n % 3600 === 0) return `${Math.round(n / 3600)}시간`;
      if (n >= 86400) return `${(n / 86400).toFixed(1)}일`;
      if (n >= 3600) return `${(n / 3600).toFixed(1)}시간`;
      return `${Math.round(n)}초`;
    }

    function sanitizeDrawerText(val) {
      return String(val == null ? "" : val)
        .replace(/\s*\(0m?s?\s*대체 금지\)/g, "")
        .replace(/\s*\(0으로 대체하지 않음\)/g, "")
        .replace(/·\s*0으로 대체하지 않음/g, "")
        .replace(/^PostgreSQL\s*실측\s*·\s*/i, "")
        .replace(/^도메인:\s*settings\s*·?\s*/i, "")
        .trim();
    }

    function sanitizeDrawerFacts(rawFacts, titleText, badgeText) {
      const cleaned = [];
      const normTitle = String(titleText || "").trim();
      const normBadge = String(badgeText || "").trim();
      for (const pair of (Array.isArray(rawFacts) ? rawFacts : [])) {
        if (!Array.isArray(pair) || pair.length < 2) continue;
        const k = sanitizeDrawerText(pair[0]);
        const v = sanitizeDrawerText(pair[1]);
        if (!k || !v || v === "-" || v === "- · -" || v === "·") continue;
        if (k === "도메인" && v === "settings") continue;
        cleaned.push([k, v]);
      }
      if (cleaned.length > 1) {
        return cleaned.filter(([k, v]) => {
          if ((k === "현재 상태" || k === "항목") && (v === normBadge || v === normTitle)) return false;
          return true;
        });
      }
      return cleaned;
    }

    function humanizeAutonomyProfile(code) {
      const map = {
        "multi-operator-shadow": "다중 운영자 · 시범 관찰 기본",
        "single-operator-prod": "단일 운영자 운영 모드 (비승인 차단 유지)",
        "strict-readonly": "엄격 조회 전용 (모든 변경 차단)"
      };
      return map[String(code || "").trim()] || String(code || "다중 운영자 · 시범 관찰 기본");
    }

    // English mode has already translated the row, so look for a status word in either language.
    // A whole word only: "활성" must not match "비활성", nor "정상" match "비정상".
    function rowSays(text, ...words) {
      return words.some((word) => {
        const en = window.fdaiV1I18n?.translate?.(word);
        return new RegExp(`(^|[^가-힣])${word}`).test(text)
          || Boolean(en && en !== word && new RegExp(`\\b${en.replace(/[^\w ]/g, ".")}\\b`, "i").test(text));
      });
    }

    function buildFallbackDrawerOpts(el, itemId) {
      const modeTag = isLiveMode() ? "실측 모드" : "Sample 모드";
      if (itemId.startsWith("general:")) {
        const heading = el?.querySelector("strong")?.textContent?.trim() || "일반 설정 항목";
        const desc = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "브라우저 또는 계정별 일반 환경 설정입니다.";
        const inBrowser = Boolean(el?.closest('[data-sl-section="general:display"]'));
        const scopeLabel = inBrowser ? "이 브라우저 (즉시 반영)" : "계정 프로필 (다중 기기 동기화)";
        const sel = el?.querySelector("select");
        const inp = el?.querySelector("input:not([type='file'])");
        const sw = el?.querySelector("[data-sl-switch], [role='switch']");
        const activeSeg = el?.querySelector(".seg-btn.is-active");
        const curVal = activeSeg
          ? activeSeg.textContent.trim()
          : (sel ? (sel.selectedOptions?.[0]?.textContent || sel.value)
            : (inp ? inp.value
              : (sw ? (sw.getAttribute("aria-checked") === "true" ? "활성" : "비활성") : "적용됨")));
        const key = itemId.slice("general:".length);
        const impactMap = {
          theme: "콘솔 전체 색상 · 대비 즉시 전환",
          density: "카드 · 테이블 행 간격 즉시 전환",
          "font-scale": "본문 · 표 글꼴 크기 즉시 확대/복원",
          contrast: "경계선 · 텍스트 가독성 대비 강화",
          "display-timezone": "점검 · 배포 · 전송 · 감사 시각 기준 통일",
          "refresh-interval": "실시간 관제 · 진단 자동 갱신 주기 제어",
          "workspace-profile": "현재 브라우저 표시 설정 JSON 백업/복원",
          "storage-doctor": "브라우저 로컬 저장소 용량 점검 및 임시 캐시 정리",
          locale: "콘솔 UI 표시 언어 전환 (미번역 시 영문 폴백)",
          "reduced-motion": "실시간 펄스 · 전환 애니메이션 최소화",
          "collapse-trace": "채팅 응답의 근거 단계 기본 접힘 여부",
          "show-token": "응답 하단 모델 티어 · 토큰 사용량 표기",
          "capture-trace": "브라우저 대화 진단 추적 지표 표시",
          "answer-detail": "새 AI 채팅 응답의 요약 길이와 근거 깊이",
          "answer-format": "새 AI 채팅 응답의 서술/표/혼합 구조",
          "opening-briefing": "접속 시 일일 운영 브리핑 자동 표시",
          "briefing-hour": "일일 브리핑 생성 예약 시각",
          "share-learner": "운영 교훈 요약의 학습 파이프라인 공유 범위"
        };
        return {
          itemId,
          title: heading,
          subtitle: `일반 설정 · ${inBrowser ? "브라우저" : "계정"}`,
          badgeText: String(curVal || "기본값"),
          badgeTone: inBrowser ? "neutral" : "live",
          body: desc,
          facts: [
            ["저장 범위 · 반영", scopeLabel],
            ["영향 영역", impactMap[key] || "선택한 환경 설정 항목에 즉시 적용"],
            ["저장 방식", inBrowser ? "로컬 브라우저 자동 저장" : "변경 시 계정 저장소 자동 반영"]
          ],
          techFacts: [],
          footerLinks: [
            { href: buildCrossPanelUrl("dashboard", null), label: "전체 현황 대시보드 →" },
            { href: "/settings/runtime", label: "운영 정책 보기 →" }
          ]
        };
      }
      if (itemId.startsWith("model-policy:")) {
        const key = itemId.slice("model-policy:".length);
        const heading = el?.querySelector("strong")?.textContent?.trim() || "AI 모델 라우팅 정책";
        const desc = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "단계별 AI 모델 라우팅과 교차 검증 정책입니다.";
        const sel = el?.querySelector("select");
        const sw = el?.querySelector("[role='switch']");
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim();
        let curVal = sel
          ? (sel.selectedOptions?.[0]?.textContent || sel.value)
          : (sw ? (sw.getAttribute("aria-checked") === "true" ? "활성 (T0 우선)" : "비활성") : (badge || "적용 중"));
        if (key === "t2-pair") {
          const pSel = document.getElementById("slT2Primary");
          const sSel = document.getElementById("slT2Secondary");
          const pTxt = pSel?.selectedOptions?.[0]?.textContent?.trim() || "미지정";
          const sTxt = sSel?.selectedOptions?.[0]?.textContent?.trim() || "미지정";
          curVal = `${pTxt} / ${sTxt}`;
        }
        const tierLabel = key === "deterministic-first"
          ? "T0 규칙 우선 → T1/T2 단계적 위임"
          : (key === "t1-narrator" ? "T1 경량 요약 · 대화 내레이터" : "T2 심층 추론 · 독립 교차 검증");
        const liveDetail = key === "t1-narrator"
          ? (document.getElementById("slT1MetricLatency")?.textContent?.trim()
            ? `현재 활성 ${document.getElementById("slT1MetricActiveModel")?.textContent?.trim() || "미측정"} · 지연 ${document.getElementById("slT1MetricLatency")?.textContent?.trim()}`
            : "하단 T1 속도 점검에서 지연 기준(p50)과 자동 전환을 확인할 수 있습니다.")
          : (key === "t2-pair"
            ? (document.getElementById("slT2PairStatus")?.textContent?.trim() || "주 추론·검증 공급자 분리 유지")
            : "반복 판단은 규칙 엔진으로 처리해 AI 호출 비용과 지연을 최소화합니다.");
        return {
          itemId,
          title: heading,
          subtitle: `AI 모델 · ${tierLabel}`,
          badgeText: key === "mixed-model-verifier" ? "고정 보호" : "라우팅 정책",
          badgeTone: key === "mixed-model-verifier" ? "human" : "live",
          body: desc,
          facts: [
            ["적용 계층", tierLabel],
            ["현재 적용 설정", curVal],
            ["실측 상태 · 보호 경계", liveDetail]
          ],
          techFacts: [],
          footerLinks: [
            { href: "/settings/models#slT1ProbeGroup", label: "T1 연결 · 속도 점검 →" },
            { href: buildCrossPanelUrl("llm-cost", null), label: "AI 비용 · 토큰 분석 →" },
            { href: "/settings/runtime", label: "운영 정책 · 한도 →" }
          ]
        };
      }
      if (itemId.startsWith("model:t1-probe:")) {
        const dep = el?.getAttribute("data-t1-deployment") || itemId.slice("model:t1-probe:".length);
        const rank = el?.getAttribute("data-t1-rank") || "미배정";
        const ttft = el?.getAttribute("data-t1-ttft") || "미측정";
        const p50 = el?.getAttribute("data-t1-p50") || "미측정";
        const samples = el?.getAttribute("data-t1-samples") || "0회";
        const statusTxt = el?.getAttribute("data-t1-status") || "확인 중";
        const maxMs = el?.getAttribute("data-t1-max-ms") || "2.5s";
        const circuit = el?.getAttribute("data-t1-circuit") || "";
        const isActive = rowSays(statusTxt, "활성", "정상");
        return {
          itemId,
          title: dep,
          subtitle: `AI 모델 · T1 경량 모델 · ${rank}순위`,
          badgeText: statusTxt,
          badgeTone: isActive ? "live" : (circuit ? "sre" : "neutral"),
          body: "대화 요약과 분류에 쓰는 모델 후보입니다. 응답이 늦거나 오류가 나면 다음 순위 모델로 자동으로 바뀝니다.",
          facts: [
            ["첫 응답까지 걸린 시간", ttft],
            ["전체 응답 시간 (중앙값)", p50],
            ["다음 모델로 바꾸는 기준", maxMs],
            ["측정 횟수", samples],
            ["일시 제외", circuit ? `오류가 반복되어 잠시 쓰지 않음 (${circuit})` : ""],
            ["조치 가이드", isActive ? "" : "[지금 속도 점검]을 눌러 응답 속도를 다시 재세요."]
          ],
          techFacts: [],
          footerLinks: [
            { href: "/settings/models#slT1ProbeGroup", label: "지금 속도 점검 위치 →" },
            { href: buildCrossPanelUrl("llm-cost", dep), label: "AI 비용 · 토큰 분석 →" },
            { href: "/settings/diagnostics", label: "시스템 상태 진단 →" }
          ]
        };
      }
      if (itemId.startsWith("azure-group:") || itemId.startsWith("human-role:")) {
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const isGroup = itemId.startsWith("azure-group:");
        return {
          itemId,
          title: cells[0] || itemId,
          subtitle: `사용자 · 권한 (IAM) · ${isGroup ? "Azure IAM 권한 그룹" : "사람 역할 매핑"}`,
          badgeText: cells[2] || cells[3] || "권한 정의",
          badgeTone: isGroup ? "live" : "neutral",
          body: isGroup
            ? `${cells[0] || "권한 그룹"}은(는) '${cells[1] || "지정 작업"}' 범위만 허용하며 IAM 변경·리소스 그룹 삭제를 차단합니다.`
            : `${cells[0] || "역할"}은(는) Entra 그룹 '${cells[1] || "-"}'에 매핑됩니다.`,
          facts: isGroup
            ? [["할당 에이전트", cells[2] || "-"], ["기본 적용 범위", cells[3] || "-"]]
            : [["Entra 그룹", cells[1] || "-"], ["권장 Azure IAM", cells[2] || "-"], ["승인 권한", cells[3] || "-"]],
          techFacts: [],
          footerLinks: [
            { href: "/settings/scope", label: "관제 범위 설정 →" },
            { href: buildCrossPanelUrl("audit", null), label: "운영 이력 보기 →" }
          ]
        };
      }
      if (itemId.startsWith("policy:")) {
        const heading = el?.querySelector("strong")?.textContent?.trim() || "운영 정책 항목";
        const desc = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "운영 제어 루프의 실행 안전 한도입니다.";
        const sel = el?.querySelector("select");
        const inp = el?.querySelector("input");
        const ta = el?.querySelector("textarea");
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim();
        let curVal = sel
          ? (sel.selectedOptions?.[0]?.textContent || sel.value)
          : (inp ? `${inp.value}${itemId === "policy:turn-budget" ? "초" : ""}`
            : (ta ? "JSON 정책 편집 가능" : (badge || "활성")));
        if (itemId === "policy:autonomy-profile") {
          curVal = humanizeAutonomyProfile(sel?.value || curVal);
        }
        if (itemId === "policy:availability-policy" && ta) {
          try {
            const parsed = JSON.parse(ta.value || "{}");
            const enTxt = parsed.enabled ? "활성" : "비활성";
            const ageSec = parsed.max_age_seconds ?? parsed.window_sec;
            const resCnt = Array.isArray(parsed.resource_types) ? parsed.resource_types.length : 0;
            curVal = `${enTxt}${ageSec != null ? ` · 최대 경과 ${ageSec}초` : ""}${resCnt > 0 ? ` · 대상 ${resCnt}종` : ""}`;
          } catch (_e) {
            curVal = "JSON 구문 확인 필요";
          }
        }
        const isInvariant = itemId.includes("invariant");
        const isHighImpact = itemId === "policy:autonomy-profile" || itemId === "policy:approval-expiry";
        return {
          itemId,
          title: heading,
          subtitle: "운영 정책 · 실행 가드레일",
          badgeText: isInvariant ? "잠금 불변식" : (isHighImpact ? "고영향 정책" : "실행 한도"),
          badgeTone: isInvariant ? "live" : (isHighImpact ? "human" : "neutral"),
          body: desc,
          facts: [
            ["현재 적용 값", String(curVal || "기본값")],
            ["변경 경계", isInvariant ? "헌법 불변식 (해제 불가)" : (isHighImpact ? "고영향 · 위험 확인 체크 후 저장" : "일반 한도 · 변경 시 자동 저장")],
            ["정책 리비전 · 상태", document.getElementById("slRuntimeRevBadge")?.textContent?.trim() || "확인 중"]
          ],
          techFacts: [],
          footerLinks: [
            { href: "/settings/diagnostics", label: "시스템 상태 진단 →" },
            { href: buildCrossPanelUrl("trust-routing", null), label: "신뢰 라우팅 정책 →" },
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" }
          ]
        };
      }
      if (itemId.startsWith("prov:") || itemId.startsWith("stage-")) {
        const heading = el?.querySelector("strong")?.textContent?.trim() || "배포 단계";
        const subText = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "배포 재생 근거 및 선행 검증 단계입니다.";
        const badge = el?.querySelector(".cs-status-inline, .cs-badge")?.textContent?.trim() || "확인 중";
        const isDone = rowSays(badge, "정상", "통과", "완료");
        const rawRunId = document.getElementById("slProvRunId")?.textContent?.trim() || "";
        const prog = document.getElementById("slProvProgressSummary")?.textContent?.trim() || "미측정";
        const pathTitle = document.getElementById("slProvPathTitle")?.textContent?.trim() || "배포 경로";
        const progVal = rawRunId && rawRunId !== "-" ? `${prog} (${rawRunId})` : prog;
        return {
          itemId,
          title: heading,
          subtitle: "배포 관리 · 단계 검증",
          badgeText: badge,
          badgeTone: isDone ? "live" : "neutral",
          body: subText,
          facts: [
            ["선택 배포 경로", pathTitle],
            ["전체 진행률", progVal],
            ["조치 가이드", isDone ? "" : "실행 환경이나 관제 범위 화면에서 빠진 조건을 채우세요."]
          ],
          techFacts: [],
          footerLinks: [
            { href: "/settings/scope", label: "관제 범위 설정 →" },
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
            { href: "/settings/diagnostics", label: "시스템 상태 진단 →" }
          ]
        };
      }
      if (itemId.startsWith("service:")) {
        const svcKey = itemId.slice("service:".length);
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const koName = cells[0] || slHumanize.serviceName(svcKey);
        const portTxt = cells[1] || "포트 미지정";
        const httpTxt = cells[2] && cells[2] !== "-" ? cells[2] : "미응답 (로컬 포트 비활성)";
        const p95Txt = cells[3] && cells[3] !== "-" ? cells[3] : "미측정";
        const rssTxt = cells[4] && cells[4] !== "-" ? cells[4] : "미측정";
        const upTxt = cells[5] && cells[5] !== "-" ? cells[5] : "미측정";
        const statusTxt = cells[6] || "확인 중";
        const isLiveHealthy = rowSays(statusTxt, "정상");
        const diagTs = document.getElementById("slDiagTimestamp")?.textContent?.trim();
        const obsLabel = diagTs && diagTs !== "-" ? diagTs : nowTime();
        return {
          itemId,
          title: koName,
          subtitle: "시스템 상태 진단 · 서비스",
          badgeText: statusTxt,
          badgeTone: isLiveHealthy ? "live" : "neutral",
          body: slHumanize.serviceDesc(svcKey),
          facts: [
            ["응답 시간", isLiveHealthy ? p95Txt : ""],
            ["메모리 사용량", isLiveHealthy ? rssTxt : ""],
            ["가동 시간", isLiveHealthy ? upTxt : ""],
            ["최근 확인", obsLabel],
            ["조치 가이드", isLiveHealthy ? "" : "서비스를 시작한 뒤 [지금 다시 진단]을 누르세요."]
          ],
          stateText: isLiveHealthy ? "정상으로 응답하고 있습니다." : `응답을 확인하지 못했습니다.`,
          techFacts: [["서비스 이름", svcKey], ["상태 확인 주소", `${portTxt} /healthz`], ["HTTP 응답", httpTxt]],
          footerLinks: [
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
            { href: buildCrossPanelUrl("live", null), label: "실시간 관제 →" }
          ]
        };
      }
      if (itemId.startsWith("infra:")) {
        const cid = itemId.slice("infra:".length);
        const heading = el?.querySelector("strong")?.textContent?.trim() || cid;
        const subText = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "핵심 인프라 연결 상태입니다.";
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim() || "진단 대기";
        const isHealthy = rowSays(badge, "정상");
        const diagTs = document.getElementById("slDiagTimestamp")?.textContent?.trim();
        const obsLabel = diagTs && diagTs !== "-" ? diagTs : nowTime();
        const checkGuide = cid === "postgres"
          ? ".fdai/local-runtime.env 및 localhost:5432 연결 상태를 확인하세요."
          : (cid === "event-bus" ? "이벤트 버스(Redpanda)가 실행 중인지 확인하세요." : "점검 결과를 확인한 뒤 [지금 다시 진단]을 누르세요.");
        return {
          itemId,
          title: heading,
          subtitle: "시스템 상태 진단 · 핵심 인프라",
          badgeText: badge,
          badgeTone: isHealthy ? "live" : "neutral",
          body: subText,
          facts: [
            ["최근 확인", obsLabel],
            ["확인 포인트", isHealthy ? "" : checkGuide]
          ],
          techFacts: [],
          footerLinks: [
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
            { href: buildCrossPanelUrl("live", null), label: "실시간 관제 →" }
          ]
        };
      }
      if (itemId.startsWith("deliv:")) {
        const delivId = itemId.slice("deliv:".length);
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const rec = window.fdaiSettingsDeliveryRecords?.get(delivId)
          || { channel_kind: cells[1] || "", state: rowSays(cells[3] || "", "완료") ? "delivered" : "failed" };
        const say = window.fdaiSettingsFacts.deliveryText(rec);
        const took = rec.duration_ms ?? rec.latency_ms;
        const isAlert = String(rec.conversation_id || "").startsWith("alert:");
        return {
          itemId,
          title: say.title,
          subtitle: "외부 연동 · 알림 전송 이력",
          badgeText: say.status,
          badgeTone: say.tone,
          body: say.summary[0],
          nextStep: say.next ? say.next[0] : "",
          facts: [
            ["보낸 시각", rec.created_at ? slHumanize.ts(rec.created_at) : rec.time_text],
            ["받는 서비스의 응답 시간", took != null ? `${Number(took).toLocaleString()}ms` : rec.latency_text],
            ["시도 횟수", rec.attempt_count],
            ["중복 전달 가능성", rec.duplicate_risk ? "같은 알림이 두 번 갔을 수 있음" : ""]
          ],
          techFacts: [
            ["전송 ID", delivId],
            [isAlert ? "경보 ID" : "대화 ID", rec.conversation_id],
            ["적용 범위 ID", rec.scope_ref],
            ["오류 코드", rec.last_error_code],
            ["HTTP 응답", rec.http_status],
            ["오류 내용", rec.error_detail]
          ],
          footerLinks: [
            { href: "/settings/integrations", label: "외부 채널 연동 설정 →" },
            { href: buildCrossPanelUrl("audit", null), label: "운영 이력 보기 →" }
          ]
        };
      }
      if (itemId.startsWith("integration:")) {
        const heading = el?.querySelector(".insp-title, strong")?.textContent?.trim() || "외부 연동 항목";
        const desc = el?.querySelector(".card-desc, .wb-item-sub")?.textContent?.trim() || "외부 서비스와 연결하는 설정입니다. 비밀 값은 가려서 보여줍니다.";
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim() || "연동 설정";
        const codeText = el?.querySelector(".sl-url-code")?.textContent?.trim();
        const primaryTr = document.getElementById("slIntPrimaryTransport")?.textContent?.trim();
        const ocrEff = document.getElementById("slIntOcrEffective")?.textContent?.trim();
        const facts = [
          ["기본 알림 채널", primaryTr && primaryTr !== "-" ? primaryTr : "확인 대기"]
        ];
        if (codeText) facts.push(["받는 주소 (일부 가림)", codeText]);
        if (itemId === "integration:document-ocr" && ocrEff) facts.push(["사용 중인 문자 인식 엔진", ocrEff]);
        if (itemId === "integration:email-advisory") {
          const recLine = document.getElementById("slEmailRecipientLine")?.textContent?.trim();
          if (recLine) facts.push(["수신 대상", recLine.replace(/^수신 대상:\s*/, "")]);
        }
        return {
          itemId,
          title: heading,
          subtitle: `외부 연동 · ${modeTag}`,
          badgeText: badge,
          badgeTone: itemId === "integration:a1-teams-approval" ? "human" : "neutral",
          body: desc,
          facts,
          techFacts: [],
          footerLinks: [
            { href: "/settings/integrations?tab=delivery", label: "알림 전송 이력 · 브레이커 →" },
            { href: "/settings/models", label: "AI 모델 · OCR 확인 →" }
          ]
        };
      }
      if (itemId.startsWith("collector:")) {
        const rawId = itemId.slice("collector:".length);
        const heading = el?.querySelector("strong")?.textContent?.trim() || slHumanize.probeName(rawId);
        const subText = el?.querySelector(".wb-item-sub")?.textContent?.trim() || slHumanize.probeDesc(rawId);
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim() || "확인 중";
        const isLive = rowSays(badge, "정상");
        const guide = rawId.startsWith("audit.")
          ? "PostgreSQL 연결을 확인하고, 운영 이력 화면에서 끊어진 기록이 있는지 확인하세요."
          : (rawId.startsWith("identity.") ? "로그인 설정 값(테넌트, 앱 ID)이 채워져 있는지 확인하세요."
            : (rawId.startsWith("kafka.") ? "이벤트 버스(Redpanda)가 실행 중인지 확인하세요."
              : "수집기의 로그인 정보와 환경변수를 확인한 뒤 [상태 다시 확인]을 누르세요."));
        return {
          itemId,
          title: heading,
          subtitle: "실행 환경 · 수집기 점검",
          badgeText: badge,
          badgeTone: isLive ? "live" : "neutral",
          body: subText,
          facts: [
            ["실행 환경", document.getElementById("slEnvVenue")?.textContent?.trim() || modeTag],
            ["조치 가이드", isLive ? "" : guide]
          ],
          techFacts: [],
          footerLinks: [
            { href: buildCrossPanelUrl("settings-diagnostics", "infra:postgres"), label: "시스템 상태 진단 →" },
            { href: "/settings/scope", label: "관제 범위 설정 →" }
          ]
        };
      }
      if (itemId.startsWith("model:")) {
        const capKey = itemId.slice("model:".length);
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const heading = cells[0] || capKey;
        const statusTxt = cells[5] || "상태 확인";
        const isLive = rowSays(statusTxt, "활성", "등록");
        const facts = [
          ["역할 · 공급자", `${cells[4] || "AI 역할"}${cells[1] ? ` · ${cells[1]}` : ""}`]
        ];
        if (cells[2] && cells[2] !== "-") facts.push(["요금 등급 · 분당 한도", cells[2]]);
        facts.push(["최근 호출 · 비용", cells[3] && cells[3] !== "-" ? cells[3] : "호출 이력 없음"]);
        facts.push(["조치 가이드", isLive ? "" : "이 모델이 배포되어 있는지 확인한 뒤 T1 또는 T2 역할에 연결하세요."]);
        return {
          itemId,
          title: heading,
          subtitle: `AI 모델 · ${cells[1] || "모델 카탈로그"}`,
          badgeText: statusTxt,
          badgeTone: isLive ? "live" : "neutral",
          body: "이 역할에 연결된 AI 모델입니다.",
          facts,
          techFacts: [],
          footerLinks: [
            { href: "/settings/models#slT1ProbeGroup", label: "연결 · 속도 점검 →" },
            { href: buildCrossPanelUrl("llm-cost", capKey), label: "AI 비용 · 토큰 분석 →" },
            { href: "/settings/runtime", label: "운영 정책 보기 →" }
          ]
        };
      }
      if (itemId.startsWith("steward:")) {
        const ag = itemId.slice("steward:".length);
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const covTxt = cells[4] || "커버리지 확인";
        const primary = cells[1] || "미배정";
        const backup = cells[2] || "미배정";
        const esc = cells[3] || "미배정";
        const missingParts = [];
        if (rowSays(primary, "미배정")) missingParts.push("주 담당");
        if (rowSays(backup, "미배정")) missingParts.push("예비 담당");
        return {
          itemId,
          title: `${ag} 에이전트 담당자`,
          subtitle: "사용자 · 권한 · 에이전트 담당자",
          badgeText: covTxt,
          badgeTone: rowSays(covTxt, "충분") ? "live" : (rowSays(covTxt, "단일") ? "sre" : "neutral"),
          body: stewardSummary(missingParts),
          nextStep: missingParts.length ? "위쪽 배정 양식에서 비어 있는 담당자를 지정하세요." : "",
          facts: [
            ["주 담당", primary],
            ["예비 담당", backup],
            ["상위 보고 대상", rowSays(esc, "미배정") ? "미배정 (기본 소유자에게 알림)" : esc]
          ],
          techFacts: [],
          footerLinks: [
            { href: buildCrossPanelUrl("handover", ag), label: "인수인계 · 담당자 현황 →" },
            { href: buildCrossPanelUrl("audit", ag), label: "운영 이력 보기 →" }
          ]
        };
      }
      if (itemId.startsWith("user:") || itemId.startsWith("actor:")) {
        const subId = itemId.includes(":") ? itemId.slice(itemId.indexOf(":") + 1) : itemId;
        const cells = Array.from(el?.querySelectorAll("td") || []).map((td) => td.textContent.trim());
        const heading = cells[0] || subId;
        const roleTxt = cells[1] || "Operator";
        const scopeTxt = cells[2] || "구독 범위";
        const stTxt = cells[3] || "등록 주체";
        return {
          itemId,
          title: heading,
          subtitle: `사용자 · 권한 (IAM) · ${modeTag}`,
          badgeText: stTxt,
          badgeTone: roleTxt.includes("Owner") ? "human" : "live",
          body: `${heading} 주체의 역할과 적용 범위입니다.`,
          facts: [
            ["역할", roleTxt],
            ["적용 범위", scopeTxt],
            ["승인 규칙", "본인이 실행한 작업은 본인이 승인할 수 없음"]
          ],
          techFacts: [],
          footerLinks: [
            { href: buildCrossPanelUrl("audit", subId), label: "운영 이력 보기 →" },
            { href: "/settings/scope", label: "관제 범위 설정 →" }
          ]
        };
      }
      if (itemId.startsWith("memory:")) {
        const heading = el?.querySelector("strong")?.textContent?.trim() || "저장된 운영 메모";
        const subText = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "운영 참조 메모입니다.";
        const badge = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim() || "보존 중";
        return {
          itemId,
          title: heading,
          subtitle: `저장된 운영 메모 · ${modeTag}`,
          badgeText: badge,
          badgeTone: "neutral",
          body: subText,
          facts: [
            ["관리 안내", "계속 필요하면 [+14일 연장]을, 필요 없으면 삭제를 누르세요."]
          ],
          techFacts: [],
          footerLinks: [
            { href: buildCrossPanelUrl("ontology", null), label: "온톨로지 탐색기 →" }
          ]
        };
      }
      if (itemId.startsWith("onb:")) {
        const heading = el?.querySelector("strong")?.textContent?.trim() || "초기 설정 점검 항목";
        const subText = el?.querySelector(".wb-item-sub")?.textContent?.trim() || "관제 준비 항목의 실측 점검 상태입니다.";
        const badge = el?.querySelector(".cs-status-inline")?.textContent?.trim() || "확인 필요";
        const isDone = rowSays(badge, "완료");
        const scopeSummary = document.getElementById("slAzScopeSummary")?.textContent?.trim()
          || document.getElementById("slAzScopeBadgeText")?.textContent?.trim()
          || "확인 중";
        return {
          itemId,
          title: heading,
          subtitle: "관제 범위 · 초기 설정 확인",
          badgeText: badge,
          badgeTone: isDone ? "live" : "sre",
          body: subText,
          facts: [
            ["연결된 Azure 범위", scopeSummary],
            ["전체 완료율", document.getElementById("slOnbPercentText")?.textContent?.trim() || "미측정"],
            ["빠진 리소스", document.getElementById("slOnbMissingRes")?.textContent?.trim() || "미측정"],
            ["빠진 권한", document.getElementById("slOnbMissingRole")?.textContent?.trim() || "미측정"],
            ["다음 조치", isDone ? "" : "사용자 · 권한 화면이나 배포 관리 화면에서 빠진 항목을 채우세요."]
          ].filter(([k]) => {
            // Each checklist row shows its own fact; only the overall row shows all of them.
            const own = { "onb-db-2": "빠진 리소스", "onb-db-3": "빠진 권한", "onb-db-4": "연결된 Azure 범위", "onb-db-5": "전체 완료율" }[itemId.replace(/^onb:/, "")];
            return !own || k === own || k === "다음 조치";
          }),
          techFacts: [],
          footerLinks: [
            { href: "/settings/iam", label: "사용자 · 권한 설정 →" },
            { href: "/settings/provision", label: "배포 관리 확인 →" },
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" }
          ]
        };
      }
      const titleText = el?.querySelector("strong, .cell-strong")?.textContent?.trim() || itemId;
      const subText = el?.querySelector(".wb-item-sub, .cell-muted")?.textContent?.trim() || "선택한 설정 항목의 상태 요약입니다.";
      const badgeText = el?.querySelector(".cs-badge, .cs-status-inline")?.textContent?.trim() || modeTag;
      return {
        itemId,
        title: titleText,
        subtitle: `설정 상세 · ${modeTag}`,
        badgeText,
        badgeTone: "neutral",
        body: subText,
        facts: [["현재 상태", badgeText]],
        techFacts: []
      };
    }

    let lastDrawerTriggerEl = null;
    let lastOpenedDrawerItemId = "";
    let floatDrawerCloseObserverBound = false;

    function closeOpenFloatDrawerSilently() {
      if (typeof window.fdaiCloseFloatingDrawer === "function") {
        window.fdaiCloseFloatingDrawer(false);
        return;
      }
      const dr = document.getElementById("fdaiFloatDrawer");
      if (dr && !dr.hidden) {
        (document.getElementById("fdaiFloatDrawerClose") || document.getElementById("fdaiFloatDrawerDismiss"))?.click();
      }
    }

    function ensureFloatDrawerCloseObserver() {
      if (floatDrawerCloseObserverBound) return;
      const dr = document.getElementById("fdaiFloatDrawer");
      if (!dr) return;
      floatDrawerCloseObserverBound = true;
      let wasOpen = !dr.hidden;
      const obs = new MutationObserver(() => {
        const isOpen = !dr.hidden;
        if (wasOpen && !isOpen) {
          // R056 + P0: Suppress deep-link auto-reopen, clear ?item= selection & restore focus
          pendingDeepLinkItemId = null;
          if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function" && lastOpenedDrawerItemId) {
            window.fdaiMarkDeepLinkInspectorDismissed(getActivePanelId(), lastOpenedDrawerItemId);
          }
          lastOpenedDrawerItemId = "";
          markSelectedElement(null);
          if (window.fdaiV1Selection?.clearSelectedItem) {
            window.fdaiV1Selection.clearSelectedItem();
          }
          syncSettingsChatContext(null);
          if (lastDrawerTriggerEl && document.contains(lastDrawerTriggerEl)) {
            const targetFocus = lastDrawerTriggerEl;
            lastDrawerTriggerEl = null;
            window.requestAnimationFrame(() => {
              try { targetFocus.focus({ preventScroll: true }); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
            });
          } else {
            lastDrawerTriggerEl = null;
          }
        }
        wasOpen = isOpen;
      });
      obs.observe(dr, { attributes: true, attributeFilter: ["hidden"] });
    }

    // A steward row says who is missing, in one sentence.
    function stewardSummary(missingParts) {
      if (missingParts.length > 1) return "주 담당자와 예비 담당자가 정해지지 않았습니다. 장애 알림은 기본 소유자에게 갑니다.";
      if (missingParts[0] === "주 담당") return "주 담당자가 정해지지 않았습니다.";
      if (missingParts[0] === "예비 담당") return "예비 담당자가 없어 주 담당자가 자리를 비우면 대신할 사람이 없습니다.";
      return "주 담당자와 예비 담당자가 모두 정해져 있습니다.";
    }

    // Facts that tell the operator what to do belong in the next-step block, not in the fact grid.
    const NEXT_STEP_KEYS = new Set(["조치 가이드", "재기동 · 조치 가이드", "확인 포인트", "후속 확인", "다음 조치", "관리 안내", "처리 조건"]);

    // Reading order of every settings panel: summary, facts, next step, tracking IDs (collapsed).
    function buildSettingsDrawerBody(base, title, facts, techFacts) {
      const esc = (v) => String(v).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
      const prose = (v) => (typeof window.fdaiDetailProse === "function" ? window.fdaiDetailProse(v) : v);
      const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
      const nextStep = sanitizeDrawerText(base.nextStep || facts.find(([k]) => NEXT_STEP_KEYS.has(k))?.[1] || "");
      const lines = [base.stateText, base.body]
        .map((v) => prose(slHumanize.cleanParens(sanitizeDrawerText(v || ""))))
        .filter((v, i, all) => v && v !== title && all.indexOf(v) === i);
      const rows = facts.filter(([k, v]) => !NEXT_STEP_KEYS.has(k) && !lines.includes(v));
      const plan = typeof window.fdaiPlanDetailFacts === "function"
        ? window.fdaiPlanDetailFacts(rows, { title, isEn })
        : { facts: rows, tech: [] };
      const tech = techFacts.filter((r) => Array.isArray(r) && r[1] != null && String(r[1]).trim() !== "").concat(plan.tech);
      return [
        lines.length ? `<div class="drawer-summary-card">${lines.map((v) => `<div>${esc(v)}</div>`).join("")}</div>` : "",
        plan.facts.length
          ? `<div class="drawer-kv-grid">${plan.facts.map(([k, v]) => `<div class="drawer-kv-cell${v.length >= 26 ? " is-full" : ""}"><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join("")}</div>`
          : "",
        nextStep
          ? `<section class="drawer-next-actions" data-drawer-block="actions"><h4 class="drawer-block-title">지금 할 일</h4><p class="drawer-desc">${esc(prose(nextStep))}</p></section>`
          : "",
        tech.length
          ? `<details class="drawer-tech-details" data-drawer-block="evidence"><summary><span>추적 참조 ID (${tech.length}건)</span><span class="drawer-tech-hint">펼쳐서 확인</span></summary><div class="drawer-tech-list">${tech.map(([k, v]) => `<div class="drawer-tech-row"><span>${esc(k)}</span><code class="cell-mono">${esc(v)}</code></div>`).join("")}</div></details>`
          : ""
      ].join("");
    }

    function openSettingsItemDrawer(el, opts = {}) {
      if (!el) return false;
      const itemId = (el.getAttribute("data-sl-item-id") || "").trim();
      if (!itemId) return false;
      const panelId = inferPanelFromItemId(itemId) || getActivePanelId();
      const isAuto = Boolean(opts.auto || opts.fromPulse || opts.source === "deeplink" || opts.source === "background");
      if (isAuto) {
        if (opts.fromPulse) return false;
        if (isSettingsChatOpen()) return false;
        if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function" && window.fdaiIsDeepLinkInspectorSuppressed(panelId, itemId)) {
          return false;
        }
      }
      lastDrawerTriggerEl = el;
      lastOpenedDrawerItemId = itemId;
      markSelectedElement(el);
      if (window.fdaiV1Selection?.setSelectedItem) {
        window.fdaiV1Selection.setSelectedItem(itemId, { push: Boolean(opts.push) });
      }
      if (opts.focus && window.fdaiV1Selection?.focusItemElement) {
        window.fdaiV1Selection.focusItemElement(el);
      }
      const panelTitle = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`)?.getAttribute("data-panel-title") || "설정";
      const base = slItemRegistry.get(itemId) || buildFallbackDrawerOpts(el, itemId);
      const cleanTitle = sanitizeDrawerText(base.title || itemId);
      const cleanBadge = sanitizeDrawerText(base.badgeText || "");
      const cleanSub = sanitizeDrawerText(base.subtitle || "");
      const sanitizedFacts = sanitizeDrawerFacts(base.facts, cleanTitle, cleanBadge);
      const facts = sanitizedFacts.length
        ? sanitizedFacts
        : [["설정 영역", panelTitle]];
      // Keep drawer scannable: omit collapsible raw ID block unless explicitly populated
      const techFacts = Array.isArray(base.techFacts) ? base.techFacts.slice() : [];
      const rawLinks = Array.isArray(base.footerLinks) && base.footerLinks.length
        ? base.footerLinks
        : defaultCrossJourneyLinks(panelId);
      // Enforce 1 primary + max 2 secondary actions (total <= 3)
      const footerLinks = rawLinks.slice(0, 3);
      const factSummary = facts
        .slice(0, 4)
        .map(([k, v]) => `${k}: ${String(v || "").trim()}`)
        .filter((pair) => pair.length > 3)
        .join(" · ");
      const askChatPrompt = base.askChatPrompt
        || `[설정 · ${panelTitle}] '${cleanTitle}' (${cleanBadge || "설정 항목"})${factSummary ? ` [관측: ${factSummary}]` : ""} 항목의 현재 상태와 지금 할 일을 설명해 줘.`;
      const focusContext = base.focusContext && typeof base.focusContext === "object"
        ? base.focusContext
        : {
            source_domain: "settings_labs",
            source_panel: panelId,
            entity_kind: itemId.includes(":") ? itemId.split(":")[0] : "setting",
            entity_id: itemId,
            display_title: cleanTitle,
            raw_reason: slHumanize.cleanParens(sanitizeDrawerText(base.body || ""))
          };
      const drawerOpts = Object.assign({}, base, {
        itemId,
        title: cleanTitle,
        subtitle: cleanSub,
        badgeText: cleanBadge || base.badgeText,
        triggerEl: el,
        auto: isAuto,
        source: opts.source || (isAuto ? "deeplink" : "user"),
        userGesture: opts.userGesture === true,
        fromPulse: Boolean(opts.fromPulse),
        body: slHumanize.cleanParens(sanitizeDrawerText(base.body || "")),
        facts,
        techFacts,
        footerLinks,
        askChatPrompt,
        focusContext
      });
      if (itemId === "infra:postgres" && lastLivePulsePayload && isLiveMode()) {
        const p = lastLivePulsePayload;
        const enrichedFacts = drawerOpts.facts.slice();
        if (p.audit_latest_seq != null) techFacts.push(["마지막 운영 이력 번호", `#${p.audit_latest_seq}`]);
        if (p.journal_watermark != null) techFacts.push(["마지막 온톨로지 기록 번호", `#${p.journal_watermark}`]);
        if (p.latest_event && window.fdaiV1Humanize?.eventSummary && !enrichedFacts.some(([k]) => k === "마지막 이벤트")) {
          const evSum = window.fdaiV1Humanize.eventSummary(p.latest_event);
          enrichedFacts.push(["마지막 이벤트", evSum.title]);
        }
        drawerOpts.facts = enrichedFacts;
      }
      drawerOpts.bodyHtml = buildSettingsDrawerBody(base, cleanTitle, drawerOpts.facts, techFacts);
      syncSettingsChatContext(drawerOpts);
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        window.fdaiOpenFloatingDrawer(drawerOpts);
        ensureFloatDrawerCloseObserver();
        const dr = document.getElementById("fdaiFloatDrawer");
        if (dr) {
          const isLongOrKey = (txt) => txt.length >= 24 || /[/:\\]/.test(txt);
          dr.querySelectorAll(".drawer-kv-cell dd, .drawer-tech-row code").forEach((node) => {
            const full = (node.textContent || "").trim();
            if (!full) return;
            if (isLongOrKey(full)) {
              node.closest(".drawer-kv-cell, .drawer-tech-row")?.classList.add("insp-kv-wrap");
              node.setAttribute("data-ut-tip", full);
            }
          });
          ["fdaiFloatDrawerTitle", "fdaiFloatDrawerSub"].forEach((hid) => {
            const hEl = document.getElementById(hid);
            const hTxt = (hEl?.textContent || "").trim();
            if (hEl && hTxt.length >= 24) hEl.setAttribute("data-ut-tip", hTxt);
          });
        }
      }
      return true;
    }

    let dbWritesAllowed = null;
    let currentIamActorId = "";
    function syncReadonlyPills(allowed) {
      if (typeof allowed === "boolean") dbWritesAllowed = allowed;
      const showReadonly = isLiveMode() && dbWritesAllowed === false;
      document.querySelectorAll("[data-sl-readonly-pill]").forEach((pill) => {
        pill.hidden = !showReadonly;
        if (showReadonly) {
          pill.setAttribute("data-ut-title", "읽기 전용 보호 모드 안내");
          pill.setAttribute(
            "data-ut-body",
            "현재 콘솔은 안전한 검증 전용으로 실행 중이어서 DB 영속 저장이 잠겨 있습니다. 로컬 개발 환경에서 저장이 필요하면 FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1로 기동하세요."
          );
          pill.setAttribute("data-ut-tone", "neutral");
        }
      });
    }

    // R074: Inline recovery banner with [다시 시도] that preserves user input on PATCH/probe failure
    function clearPanelRecoveryError(panel) {
      if (!panel) return;
      panel.querySelectorAll(".sl-recovery-banner").forEach((el) => el.remove());
    }

    function showPanelRecoveryError(panel, message, onRetry) {
      if (!panel) return;
      clearPanelRecoveryError(panel);
      const body = panel.classList.contains("settings-body") ? panel : (panel.querySelector(".settings-body") || panel);
      const banner = document.createElement("div");
      banner.className = "sl-recovery-banner";
      banner.setAttribute("role", "alert");

      const msgWrap = document.createElement("div");
      msgWrap.className = "sl-recovery-msg";
      const statusSpan = document.createElement("span");
      statusSpan.className = "cs-status-inline tone-sec";
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      statusSpan.append(dot, document.createTextNode("✕ 오류"));
      const txt = document.createElement("span");
      txt.textContent = `${message} (입력한 값은 그대로 유지됩니다.)`;
      msgWrap.append(statusSpan, txt);

      const actions = document.createElement("div");
      actions.className = "toolbar-inline";
      if (typeof onRetry === "function") {
        const retryBtn = document.createElement("button");
        retryBtn.type = "button";
        retryBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
        retryBtn.textContent = "다시 시도";
        retryBtn.addEventListener("click", () => {
          clearPanelRecoveryError(panel);
          onRetry();
        });
        actions.appendChild(retryBtn);
      }
      const closeBtn = document.createElement("button");
      closeBtn.type = "button";
      closeBtn.className = "cs-btn cs-btn-sm";
      closeBtn.textContent = "닫기";
      closeBtn.addEventListener("click", () => clearPanelRecoveryError(panel));
      actions.appendChild(closeBtn);

      banner.append(msgWrap, actions);
      const firstGroup = body.querySelector(".settings-group, .sl-env-stack, .sl-diag-sections");
      if (firstGroup) body.insertBefore(banner, firstGroup);
      else body.prepend(banner);
    }

    async function copyTextWithFeedback(btn, text, toastMsg) {
      if (!navigator.clipboard?.writeText) {
        toast("이 브라우저에서는 클립보드를 사용할 수 없습니다. 복사할 내용을 직접 선택하세요.");
        return false;
      }
      try {
        await navigator.clipboard.writeText(text);
      } catch (_err) {
        console.warn("Settings clipboard write was denied.");
        toast("복사하지 못했습니다. 클립보드 권한을 확인한 뒤 다시 시도하세요.");
        return false;
      }
      if (btn) {
        if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent || "";
        btn.textContent = "복사됨 ✓";
        if (btn._slCopyTimer) window.clearTimeout(btn._slCopyTimer);
        btn._slCopyTimer = window.setTimeout(() => {
          btn.textContent = btn.dataset.origLabel || "복사";
          btn._slCopyTimer = null;
        }, 1800);
      }
      if (toastMsg) toast(toastMsg);
      return true;
    }

    const IAM_SUBTAB_STORAGE_KEY = "fdai-settings-iam-subtab";
    const VALID_IAM_SUBTABS = ["iam-actors", "iam-assignments", "iam-requests", "iam-azure", "iam-identities", "iam-matrix"];
    const IAM_SUBTAB_ALIASES = Object.freeze({
      actors: "iam-actors",
      users: "iam-actors",
      roles: "iam-actors",
      assignments: "iam-assignments",
      stewards: "iam-assignments",
      requests: "iam-requests",
      inbox: "iam-requests",
      azure: "iam-azure",
      groups: "iam-azure",
      identities: "iam-identities",
      mi: "iam-identities",
      accounts: "iam-identities",
      matrix: "iam-matrix",
      policies: "iam-matrix"
    });
    function normalizeIamSubtabKey(raw) {
      const clean = String(raw || "").trim().toLowerCase();
      if (!clean) return "";
      if (VALID_IAM_SUBTABS.includes(clean)) return clean;
      return IAM_SUBTAB_ALIASES[clean] || "";
    }
    function syncSettingsQueryParam(updates, opts) {
      if (!updates || typeof updates !== "object") return;
      const params = new URLSearchParams(location.search);
      Object.entries(updates).forEach(([k, v]) => {
        const s = v == null ? "" : String(v).trim();
        if (!s) params.delete(k);
        else params.set(k, s);
      });
      const qs = params.toString();
      const nextUrl = `${location.pathname}${qs ? `?${qs}` : ""}`;
      if (`${location.pathname}${location.search}${location.hash}` === nextUrl) return;
      const state = { panelId: typeof getActivePanelId === "function" ? getActivePanelId() : "" };
      if (opts?.push) history.pushState(state, "", nextUrl);
      else history.replaceState(state, "", nextUrl);
    }
    function getIamSubtabFromUrl() {
      const params = new URLSearchParams(location.search);
      return [params.get("tab"), params.get("subtab")]
        .map(normalizeIamSubtabKey)
        .find(Boolean) || "";
    }
    function activateIamSubtab(tabKey, opts) {
      cancelSettingsConfirmation?.();
      const key = normalizeIamSubtabKey(tabKey) || "iam-actors";
      document.querySelectorAll("[data-iam-subtab]").forEach((btn) => {
        const on = btn.getAttribute("data-iam-subtab") === key;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
        btn.tabIndex = on ? 0 : -1;
      });
      document.querySelectorAll("[data-iam-subpanel]").forEach((panel) => {
        panel.hidden = panel.getAttribute("data-iam-subpanel") !== key;
      });
      if (!opts?.skipPersist) {
        try { sessionStorage.setItem(IAM_SUBTAB_STORAGE_KEY, key); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
      if (!opts?.skipUrlSync && location.pathname.replace(/\/+$/, "") === "/settings/iam") {
        syncSettingsQueryParam(
          { tab: key === "iam-actors" ? "" : key, subtab: "" },
          { push: opts?.push !== false }
        );
      }
    }

    document.querySelectorAll("[data-iam-subtab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activateIamSubtab(btn.getAttribute("data-iam-subtab") || "iam-actors");
      });
    });

    // R043: Click & keyboard sortable tables (numeric ms/MB/port/count + Korean localeCompare)
    function parseSortableCell(td, isNum) {
      const raw = (td?.textContent || "").trim();
      if (!raw || raw === "\u2014" || raw === "-" || raw === "미수집" || raw === "미측정") {
        return isNum ? Number.POSITIVE_INFINITY : "\uffff";
      }
      if (isNum) {
        const m = raw.replace(/,/g, "").match(/-?\d+(?:\.\d+)?/);
        return m ? parseFloat(m[0]) : Number.POSITIVE_INFINITY;
      }
      return raw.toLowerCase();
    }
    function sortTableByColumn(th) {
      const table = th.closest("table");
      const tbody = table?.querySelector("tbody");
      if (!table || !tbody) return;
      const ths = Array.from(th.parentElement?.children || []);
      const colIdx = ths.indexOf(th);
      if (colIdx < 0) return;
      const nextDir = th.getAttribute("aria-sort") === "ascending" ? "descending" : "ascending";
      ths.forEach((h) => {
        if (h.hasAttribute("data-sortable")) h.setAttribute("aria-sort", h === th ? nextDir : "none");
      });
      const isNum = th.getAttribute("data-sortable") === "num";
      const rows = Array.from(tbody.querySelectorAll("tr")).filter((tr) => tr.children.length > 1 && tr.id !== "slIamRoleEmptyRow");
      if (rows.length <= 1) return;
      rows.sort((a, b) => {
        const va = parseSortableCell(a.children[colIdx], isNum);
        const vb = parseSortableCell(b.children[colIdx], isNum);
        let cmp = 0;
        if (isNum) cmp = va === vb ? 0 : (va < vb ? -1 : 1);
        else cmp = String(va).localeCompare(String(vb), "ko");
        return nextDir === "ascending" ? cmp : -cmp;
      });
      const frag = document.createDocumentFragment();
      rows.forEach((tr) => frag.appendChild(tr));
      const emptyRow = document.getElementById("slIamRoleEmptyRow");
      if (emptyRow && tbody.contains(emptyRow)) frag.appendChild(emptyRow);
      tbody.replaceChildren(frag);
    }
    document.addEventListener("click", (ev) => {
      const th = ev.target?.closest?.(".settings-body .cs-table th[data-sortable]");
      if (th) sortTableByColumn(th);
    });
    document.addEventListener("keydown", (ev) => {
      // R043: Enter/Space on sortable table header
      const th = ev.target?.closest?.(".settings-body .cs-table th[data-sortable]");
      if (th && (ev.key === "Enter" || ev.key === " ")) {
        ev.preventDefault();
        sortTableByColumn(th);
        return;
      }
      // R047: Arrow navigation on .settings-nav and .cs-subtabs
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        const navBtn = ev.target?.closest?.(".settings-nav .settings-nav-btn");
        if (navBtn) {
          const btns = Array.from(navBtn.closest(".settings-nav").querySelectorAll(".settings-nav-btn:not([hidden])"));
          const idx = btns.indexOf(navBtn);
          if (idx >= 0) {
            ev.preventDefault();
            const next = btns[(idx + (ev.key === "ArrowDown" ? 1 : -1) + btns.length) % btns.length];
            next?.focus();
          }
          return;
        }
      }
      if (ev.key === "ArrowLeft" || ev.key === "ArrowRight") {
        const subBtn = ev.target?.closest?.("#slIamSubtabs [data-iam-subtab]");
        if (subBtn) {
          const tabs = Array.from(document.querySelectorAll("#slIamSubtabs [data-iam-subtab]"));
          const idx = tabs.indexOf(subBtn);
          if (idx >= 0) {
            ev.preventDefault();
            const next = tabs[(idx + (ev.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length];
            if (next) {
              activateIamSubtab(next.getAttribute("data-iam-subtab") || "iam-matrix");
              next.focus();
            }
          }
          return;
        }
      }
      // R047: Ctrl/Cmd+S saves the active dirty form panel safely
      if ((ev.ctrlKey || ev.metaKey) && (ev.key === "s" || ev.key === "S")) {
        const overlayOpen = document.querySelector("#settings-overlay:not([hidden])");
        if (overlayOpen) return;
        const activeForm = document.querySelector(".panel-view[data-panel-id]:not([hidden]) [data-sl-form-panel]");
        if (!activeForm) return;
        const saveBtn = activeForm.querySelector("[data-sl-save]");
        const dirtyBar = activeForm.querySelector("[data-sl-dirty-bar]");
        ev.preventDefault();
        if (saveBtn && dirtyBar && !dirtyBar.hidden && !saveBtn.disabled) {
          saveBtn.click();
        } else if (saveBtn && dirtyBar && !dirtyBar.hidden && saveBtn.disabled) {
          toast("입력 오류 또는 읽기 전용 제한을 확인한 뒤 저장할 수 있습니다.");
        } else {
          toast("저장할 변경 사항이 없습니다.");
        }
        return;
      }
      // R047: Esc closes inline confirmations, unsaved prompt, dialogs, or exits fullscreen Settings cleanly
      if (ev.key === "Escape") {
        // One layer per Escape: the shell already used this key press to close a drawer or menu.
        if (ev.defaultPrevented) return;
        if (cancelSettingsConfirmation) {
          cancelSettingsConfirmation(true);
          return;
        }
        const unsaved = document.getElementById("slUnsavedPrompt");
        if (unsaved && !unsaved.hidden) {
          pendingNavTarget = null;
          unsaved.hidden = true;
          return;
        }
        const defConf = document.getElementById("slGeneralDefaultsConfirm");
        if (defConf && !defConf.hidden) {
          defConf.hidden = true;
          const defBtn = document.getElementById("slGeneralDefaultsBtn");
          if (defBtn) defBtn.hidden = false;
          return;
        }
        const openMemConfirms = document.querySelectorAll("[data-mem-del-confirm]:not([hidden])");
        if (openMemConfirms.length > 0) {
          openMemConfirms.forEach((c) => {
            c.hidden = true;
            const ask = c.parentElement?.querySelector("[data-mem-del-ask]");
            if (ask) ask.hidden = false;
          });
          return;
        }
        const memModal = document.getElementById("slMemoryConfirmModal");
        if (memModal && !memModal.hidden) return;
        const hasVisibleBlockingSurface = Array.from(document.querySelectorAll(
          "#fdaiDrawerBackdrop, #fdaiFloatDrawer, #fdaiExplorer, #settings-overlay, #fdaiCmdPaletteBackdrop, [role=\"dialog\"]"
        )).some((el) => {
          if (el.hidden || el.closest("[hidden]")) return false;
          const cs = getComputedStyle(el);
          if (cs.display === "none" || cs.visibility === "hidden" || cs.opacity === "0") return false;
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        });
        if (hasVisibleBlockingSurface) return;
        const activeEl = document.activeElement;
        if (activeEl && /^(INPUT|TEXTAREA|SELECT)$/.test(activeEl.tagName)) {
          activeEl.blur();
          return;
        }
        if (typeof closeSettingsView === "function") {
          ev.preventDefault();
          closeSettingsView(false);
        }
      }
    });

