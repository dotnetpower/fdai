    // Tenant-Owned Slack App (Manifest 1-Click + OAuth v2 incoming-webhook) & Masked Webhook Quick-Connect
    let latestSlackOauthState = null;
    function detectWebhookProviderClient(raw) {
      try {
        const u = new URL(raw);
        const host = u.hostname.toLowerCase();
        if (host === "hooks.slack.com" || host === "hooks.slack-gov.com") return "slack";
        if (host.endsWith(".logic.azure.com") || host.endsWith(".webhook.office.com") || host.endsWith(".powerplatform.com")) return "teams";
        return "webhook";
      } catch (_e) {
        return "";
      }
    }
    function syncWebhookProviderPill() {
      const pill = document.getElementById("slWebhookProviderPill");
      const raw = (document.getElementById("slWebhookProbeInput")?.value || "").trim();
      if (!pill) return;
      const detected = raw ? detectWebhookProviderClient(raw) : "";
      if (detected === "slack") {
        setBadgeElement(pill, "live", "Slack 감지됨 (A2)");
      } else if (detected === "teams") {
        setBadgeElement(pill, "live", "Teams 감지됨 (A2/A4)");
      } else if (detected === "webhook") {
        setBadgeElement(pill, "neutral", "사용자 웹훅 감지됨");
      } else {
        setBadgeElement(pill, "neutral", "공급자 자동 판별");
      }
    }
    document.getElementById("slWebhookProbeInput")?.addEventListener("input", syncWebhookProviderPill);

    function resolveAutoHttpsRedirectUri() {
      if (latestSlackOauthState?.redirect_uri) return String(latestSlackOauthState.redirect_uri);
      if (location.protocol === "https:") {
        return `${location.origin}/api/v4/settings/integrations/slack/oauth/callback`;
      }
      return "";
    }

    function renderSlackOauthState(oauth) {
      if (!oauth || typeof oauth !== "object") return;
      latestSlackOauthState = oauth;
      const badge = document.getElementById("slSlackOauthReadyBadge");
      const desc = document.getElementById("slSlackQuickConnectDesc");
      const appItem = document.getElementById("slSlackOauthAppItem");
      const secItem = document.getElementById("slSlackOauthSecretItem");
      const appSt = document.getElementById("slSlackOauthAppState");
      const redirSt = document.getElementById("slSlackOauthRedirectState");
      const secSt = document.getElementById("slSlackOauthSecretState");
      const manifestLink = document.getElementById("slSlackManifestCreateBtn");
      const connectBtn = document.getElementById("slSlackOauthConnectBtn");
      const setupBox = document.getElementById("slSlackOauthSetupBox");
      const autoNote = document.getElementById("slSlackAutoRedirectNote");
      const appNameIn = document.getElementById("slSlackAppNameInput");
      const isHttpsEnv = Boolean(oauth.https_redirect_ready || location.protocol === "https:");
      const autoRedirect = resolveAutoHttpsRedirectUri();

      if (appItem) appItem.hidden = !isHttpsEnv;
      if (secItem) secItem.hidden = !isHttpsEnv;
      if (connectBtn) {
        connectBtn.hidden = !isHttpsEnv;
        connectBtn.classList.toggle("cs-btn-accent", Boolean(isHttpsEnv && oauth.oauth_ready));
      }
      if (setupBox) setupBox.hidden = !isHttpsEnv;

      if (badge) {
        if (!isHttpsEnv) setBadgeElement(badge, "live", "로컬 아웃바운드 모드 (콜백 불필요)");
        else if (oauth.oauth_ready) setBadgeElement(badge, "live", "1-Click OAuth 준비 완료");
        else if (oauth.client_id_configured) setBadgeElement(badge, "sre", "부분 구성 · 환경변수 확인");
        else setBadgeElement(badge, "neutral", "1단계 Manifest 생성 대기");
      }
      if (desc) {
        desc.textContent = isHttpsEnv
          ? "1단계 버튼으로 Slack 앱을 만든 뒤 Client ID를 1회 저장하면, 이후 소셜 로그인처럼 [2. Slack으로 연결] 버튼 1회로 알림 채널을 추가할 수 있습니다."
          : "1단계 버튼으로 Slack 알림 앱을 바로 만든 뒤, 발급된 Webhook URL 1줄만 아래에 붙여넣으면 끝납니다. 콜백 주소나 도메인 설정이 필요 없습니다.";
      }
      if (appSt) {
        appSt.textContent = oauth.client_id_configured
          ? `등록됨 (${oauth.client_id_masked || "마스킹됨"})`
          : "미구성 (Client ID 입력 필요)";
      }
      if (redirSt) {
        redirSt.textContent = isHttpsEnv
          ? "HTTPS OAuth 자동 인식됨"
          : "아웃바운드 즉시 연결 (콜백 불필요)";
      }
      if (secSt) {
        secSt.textContent = oauth.client_secret_configured ? "환경변수 감지됨" : "미설정 (환경변수 필요)";
      }
      if (autoNote && autoRedirect) {
        autoNote.textContent = `HTTPS 콜백 주소(${autoRedirect})가 자동 적용됩니다. Slack 앱의 Client ID만 입력하고 Client Secret은 환경변수(FDAI_SLACK_OAUTH_CLIENT_SECRET)에 보관하세요.`;
      }
      if (manifestLink && oauth.manifest_create_url) {
        manifestLink.setAttribute("href", String(oauth.manifest_create_url));
      }
      if (appNameIn && !appNameIn.value.trim() && oauth.app_display_name) {
        appNameIn.value = String(oauth.app_display_name);
      }
    }
    window.__fdaiRenderSlackOauthState = renderSlackOauthState;

    // Fetch non-secret Slack OAuth / Manifest config once on load so 1-Click Manifest link works even when DB/upstream is offline
    callSettingsApi("/api/v4/settings/integrations/slack/oauth/config", "GET").then((cfgRes) => {
      if (cfgRes?.ok && cfgRes.data?.slack_oauth) renderSlackOauthState(cfgRes.data.slack_oauth);
    });

    // Display OAuth callback feedback banner if redirected back from /api/v4/settings/integrations/slack/oauth/callback
    (() => {
      const qp = new URLSearchParams(location.search);
      const cbStatus = qp.get("slack_oauth");
      if (!cbStatus) return;
      const fb = document.getElementById("slSlackOauthFeedback");
      const ch = qp.get("channel") || "";
      const reason = qp.get("reason") || "";
      if (fb) {
        if (cbStatus === "connected") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = `Slack OAuth 연결 완료${ch ? ` (${ch})` : ""}. 단방향 A2 알림 채널로 등록되었습니다.`;
          toast(`Slack 알림 채널 연결 완료${ch ? ` (${ch})` : ""}`);
        } else if (cbStatus === "pending_exchange") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = "Slack 인증 승인 완료 · operator-service 토큰 교환 엔드포인트가 오프라인이어서 대기 상태입니다. 로컬에서는 아래 웹훅 즉시 등록을 사용할 수 있습니다.";
        } else if (cbStatus === "cancelled") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = "사용자가 Slack OAuth 승인을 취소했습니다. 기존 알림 설정은 변경되지 않았습니다.";
        } else {
          fb.classList.add("sl-hint-err");
          fb.textContent = `Slack OAuth 연결 실패 (${reason || "state_invalid"}). 다시 [2. Slack으로 연결]을 시도하세요.`;
        }
      }
      qp.delete("slack_oauth");
      qp.delete("channel");
      qp.delete("reason");
      const nextSearch = qp.toString();
      window.history.replaceState(null, "", `${location.pathname}${nextSearch ? `?${nextSearch}` : ""}${location.hash}`);
    })();

    document.getElementById("slSlackManifestCopyBtn")?.addEventListener("click", async () => {
      const yaml = latestSlackOauthState?.manifest_yaml || "";
      if (!yaml) {
        toast("Manifest YAML을 불러오는 중입니다. 잠시 후 다시 시도하세요.");
        return;
      }
      try {
        await navigator.clipboard.writeText(yaml);
        toast("Slack App Manifest YAML을 클립보드에 복사했습니다 (incoming-webhook 전용).");
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다. 1단계 버튼으로 Slack에서 바로 앱을 생성하세요.");
      }
    });

    document.getElementById("slSlackCopySecretEnvBtn")?.addEventListener("click", async () => {
      const snippet = 'FDAI_SLACK_OAUTH_CLIENT_SECRET="<paste-your-slack-client-secret>"';
      try {
        await navigator.clipboard.writeText(snippet);
        toast("FDAI_SLACK_OAUTH_CLIENT_SECRET 환경변수 템플릿을 복사했습니다 (.fdai/local-runtime.env 또는 Key Vault에 적용).");
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다.");
      }
    });

    const slackOauthSaveBtn = document.getElementById("slSlackOauthSaveBtn");
    slackOauthSaveBtn?.addEventListener("click", () => runWithSubmitLock(slackOauthSaveBtn, async () => {
      const clientId = (document.getElementById("slSlackClientIdInput")?.value || "").trim();
      const redirectUri = resolveAutoHttpsRedirectUri();
      const appDisplayName = (document.getElementById("slSlackAppNameInput")?.value || "").trim();
      const fb = document.getElementById("slSlackOauthFeedback");
      if (!clientId && !appDisplayName) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = "저장할 Slack Client ID 또는 앱 표시 이름을 입력하세요.";
        }
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/slack/oauth/config", "PATCH", {
        client_id: clientId || undefined,
        redirect_uri: redirectUri || undefined,
        app_display_name: appDisplayName || undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || "Client ID 형식을 확인하세요.";
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = `OAuth 메타데이터 검증 실패 (${res.status}): ${msg}`;
        }
        toast(`OAuth 설정 오류: ${msg}`);
        return;
      }
      if (res.data?.slack_oauth) renderSlackOauthState(res.data.slack_oauth);
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = res.data?.persisted
          ? "테넌트 Slack OAuth 메타데이터를 저장했습니다 (시크릿 미포함 · HTTPS 콜백 자동 적용)."
          : "OAuth 메타데이터 검증 통과 (읽기 전용 보호 모드).";
      }
      toast(res.data?.persisted ? "테넌트 Slack Client ID 저장 완료" : "Slack OAuth 메타데이터 검증 통과");
    }));

    const slackOauthConnectBtn = document.getElementById("slSlackOauthConnectBtn");
    slackOauthConnectBtn?.addEventListener("click", () => runWithSubmitLock(slackOauthConnectBtn, async () => {
      const fb = document.getElementById("slSlackOauthFeedback");
      const setupBox = document.getElementById("slSlackOauthSetupBox");
      if (!isLiveMode()) {
        toast("Sample 모드: 테넌트 Slack OAuth 연결 흐름 시뮬레이션 (실제 외부 리다이렉트 없음)");
        return;
      }
      const clientId = (document.getElementById("slSlackClientIdInput")?.value || "").trim();
      const redirectUri = resolveAutoHttpsRedirectUri();
      const res = await callSettingsApi("/api/v4/settings/integrations/slack/oauth/start", "POST", {
        client_id: clientId || undefined,
        redirect_uri: redirectUri || undefined
      });
      if (!res.ok || !res.data?.authorize_url) {
        if (setupBox) setupBox.open = true;
        const errCode = res.data?.error || "";
        const hintMap = {
          missing_slack_oauth_client_id: "먼저 1단계로 Slack 앱을 생성한 뒤 아래 설정에 Client ID를 입력해 주세요.",
          https_redirect_uri_required: "Slack OAuth는 HTTPS 콜백이 필요합니다. 배포된 HTTPS 도메인 주소를 입력하거나, 로컬 HTTP에서는 아래 웹훅 즉시 등록을 사용하세요.",
          missing_slack_oauth_client_secret: "Client ID와 HTTPS 콜백은 준비되었습니다. 런타임 환경변수 FDAI_SLACK_OAUTH_CLIENT_SECRET 설정 후 다시 클릭하면 1-Click 연결됩니다."
        };
        const msg = hintMap[errCode] || res.data?.message || "테넌트 Slack OAuth 사전 구성을 먼저 완료해 주세요.";
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = msg;
        }
        toast(msg);
        return;
      }
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = "Slack OAuth 승인 화면으로 이동합니다 (권한 범위: incoming-webhook 단방향 전용)...";
      }
      window.location.assign(String(res.data.authorize_url));
    }));

    const webhookRegisterBtn = document.getElementById("slWebhookRegisterBtn");
    webhookRegisterBtn?.addEventListener("click", () => runWithSubmitLock(webhookRegisterBtn, async () => {
      const urlInput = document.getElementById("slWebhookProbeInput");
      const chInput = document.getElementById("slWebhookChannelInput");
      const rawUrl = (urlInput?.value || "").trim();
      const chName = (chInput?.value || "").trim();
      const resEl = document.getElementById("slWebhookLastResult");
      if (!rawUrl) {
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = "등록할 HTTPS 웹훅 URL을 입력하세요.";
        }
        urlInput?.focus();
        return;
      }
      if (!isLiveMode()) {
        if (!isSafeSampleWebhookUrl(rawUrl)) {
          toast("차단됨 (400): HTTPS 공용 주소가 아니거나 SSRF 차단 규칙에 위배됩니다.");
          return;
        }
        if (urlInput) urlInput.value = "";
        syncWebhookProviderPill();
        toast("Sample 모드: 마스킹된 웹훅 채널 등록을 시뮬레이션했습니다.");
        return;
      }
      const apiRes = await callSettingsApi("/api/v4/settings/integrations/webhooks", "POST", {
        channel_name: chName || undefined,
        webhook_url: rawUrl,
        trust_tier: "a2_operational_alert"
      });
      if (!apiRes.ok) {
        const errMsg = apiRes.data?.message || "HTTPS 공용 주소 및 Teams/Slack 호스트 규칙을 확인하세요.";
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = `웹훅 채널 등록 차단 (${apiRes.status}): ${errMsg}`;
        }
        toast(`등록 실패 (${apiRes.status}): ${errMsg}`);
        return;
      }
      // Immediately clear raw secret URL from browser input after masked registration
      if (urlInput) urlInput.value = "";
      if (chInput) chInput.value = "";
      syncWebhookProviderPill();
      const envVar = apiRes.data?.webhook?.env_var_name || "FDAI_SLACK_OPS_WEBHOOK_URL";
      const maskedUrl = apiRes.data?.webhook?.url_masked || "";
      if (resEl) {
        resEl.classList.remove("sl-hint-err");
        resEl.setAttribute("data-sl-tested", "true");
        resEl.textContent = apiRes.data?.persisted
          ? `채널 등록 완료 (${maskedUrl}) · 런타임 적용 시 ${envVar} 환경변수에 URL을 바인딩하세요.`
          : `마스킹 검증 완료 (${maskedUrl}) · 읽기 전용 보호 모드이며 런타임에는 ${envVar}로 바인딩합니다.`;
      }
      toast(apiRes.data?.persisted ? "단방향 알림 채널(마스킹) 등록 완료" : "웹훅 마스킹 검증 통과 (읽기 전용 보호)");
      if (typeof hydrateIntegrationsPanel === "function") await hydrateIntegrationsPanel();
    }));

    document.getElementById("slWebhookCopyEnvBtn")?.addEventListener("click", async () => {
      const urlInput = document.getElementById("slWebhookProbeInput");
      const rawUrl = (urlInput?.value || "").trim();
      const detected = rawUrl ? detectWebhookProviderClient(rawUrl) : "slack";
      const envName = detected === "teams" ? "FDAI_TEAMS_OPS_ENDPOINT" : "FDAI_SLACK_OPS_WEBHOOK_URL";
      const safeVal = rawUrl && rawUrl.startsWith("https://") ? rawUrl : "<paste-your-https-webhook-url>";
      const line = `${envName}="${safeVal}"`;
      try {
        await navigator.clipboard.writeText(line);
        if (rawUrl && urlInput) {
          urlInput.value = "";
          syncWebhookProviderPill();
        }
        toast(`${envName} 설정 1줄을 복사했습니다 (.fdai/local-runtime.env 또는 배포 시크릿에 붙여넣으세요).`);
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다.");
      }
    });

    // Grounded Chat Handoff for settings screen & panel action buttons (zero duplicate shell conflict)
    function sendSettingsChatPrompt(promptText, panelId, entityKind, entityId, displayTitle) {
      const ctx = {
        source_domain: "settings_labs",
        source_panel: panelId || getActivePanelId(),
        entity_kind: entityKind || "settings_panel",
        entity_id: entityId || panelId || getActivePanelId(),
        display_title: displayTitle || document.getElementById("activePanelTitle")?.textContent?.trim() || "설정",
        raw_reason: document.getElementById("activePanelSubtitle")?.textContent?.trim() || ""
      };
      if (typeof window.fdaiAskChatWithContext === "function") {
        window.fdaiAskChatWithContext(promptText, ctx);
        return true;
      }
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(promptText);
        return true;
      }
      return false;
    }

    function buildActiveSettingsScreenPrompt() {
      const pid = getActivePanelId();
      const title = document.getElementById("activePanelTitle")?.textContent?.trim() || pid;
      const modeTag = isLiveMode() ? "Live 실측" : "Sample";
      const metrics = [];
      if (pid === "settings-diagnostics") {
        const h = document.getElementById("slDiagHealthyCount")?.textContent?.trim();
        const p = document.getElementById("slDiagLivePulse")?.textContent?.trim();
        if (h) metrics.push(`핵심 서비스=${h}`);
        if (p) metrics.push(`실시간 연결=${p}`);
      } else if (pid === "settings-environment") {
        const v = document.getElementById("slEnvVenueName")?.textContent?.trim();
        const c = document.getElementById("slCollectorCountBadge")?.textContent?.trim();
        if (v) metrics.push(`실행 환경=${v}`);
        if (c) metrics.push(`수집기=${c}`);
      } else if (pid === "settings-provision") {
        const runId = document.getElementById("slProvRunId")?.textContent?.trim();
        const prog = document.getElementById("slProvProgressSummary")?.textContent?.trim();
        if (runId && runId !== "-") metrics.push(`실행 ID=${runId}`);
        if (prog) metrics.push(`배포 진행률=${prog}`);
      } else if (pid === "settings-scope") {
        const scopeBadge = document.getElementById("slAzScopeBadgeText")?.textContent?.trim();
        const pct = document.getElementById("slOnbPercentText")?.textContent?.trim();
        const missRes = document.getElementById("slOnbMissingRes")?.textContent?.trim();
        const missRole = document.getElementById("slOnbMissingRole")?.textContent?.trim();
        if (scopeBadge) metrics.push(`Azure 범위=${scopeBadge}`);
        if (pct) metrics.push(`초기 설정 완료율=${pct}`);
        if (missRes) metrics.push(`누락 리소스=${missRes}`);
        if (missRole) metrics.push(`누락 RBAC=${missRole}`);
      } else if (pid === "settings-iam") {
        const cov = document.getElementById("slIamStewardCoverageSummary")?.textContent?.trim();
        const pend = document.getElementById("slIamPendingCount")?.textContent?.trim();
        if (cov) metrics.push(`15-판테온 담당=${cov}`);
        if (pend) metrics.push(`권한 요청=${pend}`);
      } else if (pid === "settings-integrations") {
        const tr = document.getElementById("slIntPrimaryTransport")?.textContent?.trim();
        const dlq = document.getElementById("slDelivRetryDlqBadge")?.textContent?.trim();
        if (tr) metrics.push(`전송 계층=${tr}`);
        if (dlq) metrics.push(`알림=${dlq}`);
      } else if (pid === "settings-models") {
        const cat = document.getElementById("slModelsCatalogTitle")?.textContent?.trim();
        if (cat) metrics.push(cat);
      } else if (pid === "settings-runtime") {
        const rev = document.getElementById("slRuntimeRevBadge")?.textContent?.trim();
        if (rev) metrics.push(`정책=${rev}`);
      }
      const selected = window.fdaiSettingsChatContext?.selectedTitle;
      const obsPart = metrics.length ? ` [현재 관측: ${metrics.join(" · ")}]` : "";
      const selPart = selected ? ` 특히 선택된 '${selected}' 항목을 중심으로` : "";
      return `[설정 · ${title} (${modeTag})]${obsPart} 현재 화면의 실측 상태와 우선 점검·개선할 항목을 요약해 줘.${selPart} 설정 변경은 실행하지 말고 조회·안내만 해 줘.`;
    }

    // Intercept top-bar "이 화면 질문하기" in capture phase to prevent bare empty-sidebar duplicate handling
    document.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.(".sl-sticky-head [data-open-chat-context]");
      if (!btn) return;
      const pid = getActivePanelId();
      const title = document.getElementById("activePanelTitle")?.textContent?.trim() || pid;
      if (sendSettingsChatPrompt(buildActiveSettingsScreenPrompt(), pid, "settings_panel", pid, title)) {
        ev.preventDefault();
        ev.stopImmediatePropagation();
      }
    }, true);

    document.getElementById("slOnbAskChatBtn")?.addEventListener("click", () => {
      const pct = document.getElementById("slOnbPercentText")?.textContent?.trim() || "미측정";
      const present = document.getElementById("slOnbPresentRes")?.textContent?.trim() || "미측정";
      const missing = document.getElementById("slOnbMissingRes")?.textContent?.trim() || "미측정";
      const role = document.getElementById("slOnbMissingRole")?.textContent?.trim() || "미측정";
      const prompt = `[설정 · 관제 범위] 현재 초기 설정 완료율=${pct}, 확인 리소스=${present}, 누락 리소스=${missing}, 누락 RBAC=${role} 상태입니다. 누락 항목의 원인 근거와 최소 권한 보완 절차를 단계별로 안내해 줘.`;
      sendSettingsChatPrompt(prompt, "settings-scope", "onboarding", "settings-scope:onboarding", "관제 범위 · 초기 설정 점검");
    });

    document.getElementById("slDelivAskChatBtn")?.addEventListener("click", () => {
      const dlq = document.getElementById("slDelivRetryDlqBadge")?.textContent?.trim() || "미측정";
      const summary = document.getElementById("slDelivFilterSummary")?.textContent?.trim() || "";
      const prompt = `[설정 · 외부 연동 · 알림 전송 이력] 현재 알림 상태(${dlq}${summary ? ` · ${summary}` : ""}) 기준으로 전송 지연·재시도·DLQ 원인과 단방향 알림 채널(Teams·Slack·Email) 점검 순서를 분석해 줘.`;
      sendSettingsChatPrompt(prompt, "settings-integrations", "delivery", "settings-integrations:delivery", "알림 전송 이력");
    });

    // Search filters for >= 8 item tables (15-Pantheon Stewards, Region AI Models, Approved Model Catalog)
    function bindSettingsTableSearch(inputId, tbodyId, metaId) {
      const inp = document.getElementById(inputId);
      if (!inp || inp.dataset.slSearchBound === "1") return;
      inp.dataset.slSearchBound = "1";
      const applyFilter = () => {
        const tbody = document.getElementById(tbodyId);
        if (!tbody) return;
        const q = (inp.value || "").trim().toLowerCase();
        const rows = Array.from(tbody.querySelectorAll("tr"));
        let shown = 0;
        let total = 0;
        rows.forEach((tr) => {
          if (tr.querySelector("td[colspan]")) return;
          total += 1;
          const match = !q || (tr.textContent || "").toLowerCase().includes(q);
          tr.hidden = !match;
          if (match) shown += 1;
        });
        const meta = metaId ? document.getElementById(metaId) : null;
        if (meta && total > 0) {
          meta.textContent = q ? `${shown} / ${total}건 표시` : `전체 ${total}건 표시`;
        }
      };
      inp.addEventListener("input", applyFilter);
      inp.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && inp.value) {
          ev.preventDefault();
          inp.value = "";
          applyFilter();
        }
      });
    }
    bindSettingsTableSearch("slIamStewardSearch", "slIamStewardTbody");
    bindSettingsTableSearch("slArmCatalogSearch", "slArmCatalogBody", "slArmCatalogFilterMeta");
    bindSettingsTableSearch("slModelsCatalogSearch", "slModelsCatalogBody");

    // Bidirectional A1 Approval + A3 Chat (Teams / Slack Mutual-Exclusion Switcher + Socket Mode / HTTPS Events)
    let latestA1Bidirectional = null;
    let activeA1ProviderTab = "teams";
    let a1ProviderTabChosenByUser = false;
    function setA1ProviderTab(provider, lockUserSelection) {
      const next = provider === "slack" ? "slack" : "teams";
      activeA1ProviderTab = next;
      if (lockUserSelection) a1ProviderTabChosenByUser = true;
      document.querySelectorAll("#slA1ProviderTabs [data-a1-provider]").forEach((btn) => {
        const on = btn.getAttribute("data-a1-provider") === next;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      const teamsPane = document.getElementById("slA1TeamsPane");
      const slackPane = document.getElementById("slA1SlackPane");
      if (teamsPane) teamsPane.hidden = next !== "teams";
      if (slackPane) slackPane.hidden = next !== "slack";
    }
    document.querySelectorAll("#slA1ProviderTabs [data-a1-provider]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setA1ProviderTab(btn.getAttribute("data-a1-provider") || "teams", true);
      });
    });

    function maskSlackTokenClient(tok) {
      const s = String(tok || "").trim();
      if (s.length < 12) return "****";
      return `${s.slice(0, 6)}****...${s.slice(-4)}`;
    }

    function syncSlackDirectLinks(teamIdRaw, appIdRaw, sl) {
      const teamCand = String(teamIdRaw || sl?.team_id || "").trim().toUpperCase();
      const appCand = String(appIdRaw || sl?.app_id || "").trim().toUpperCase();
      const validTeam = /^T[A-Z0-9]{7,15}$/.test(teamCand) ? teamCand : "";
      const validApp = /^A[A-Z0-9]{7,15}$/.test(appCand) ? appCand : "";

      let smUrl = sl?.socket_mode_url || "https://api.slack.com/apps";
      let genUrl = sl?.app_level_tokens_url || "https://api.slack.com/apps";
      let oauthUrl = sl?.oauth_tokens_url || "https://api.slack.com/apps";

      if (validTeam && validApp) {
        smUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/socket-mode`;
        genUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/general`;
        oauthUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/oauth`;
      } else if (validApp) {
        // Never generate legacy 404 api.slack.com/apps/{app_id}/socket-mode; /general redirects cleanly
        smUrl = `https://api.slack.com/apps/${validApp}/general`;
        genUrl = `https://api.slack.com/apps/${validApp}/general`;
        oauthUrl = `https://api.slack.com/apps/${validApp}/oauth`;
      }

      const smEl = document.getElementById("slA1SlackSocketModeLink");
      const genEl = document.getElementById("slA1SlackAppTokenLink");
      const oauthEl = document.getElementById("slA1SlackBotTokenLink");
      if (smEl) smEl.setAttribute("href", smUrl);
      if (genEl) genEl.setAttribute("href", genUrl);
      if (oauthEl) oauthEl.setAttribute("href", oauthUrl);
    }

    let slackRotateFormExpanded = false;
    function syncSlackTokenProgressiveDisclosure(sl) {
      const card = document.getElementById("slA1SlackDirectTokenCard");
      const appliedBar = document.getElementById("slA1SlackAppliedBar");
      const appliedSum = document.getElementById("slA1SlackAppliedSummary");
      const rotateBtn = document.getElementById("slA1SlackRotateToggleBtn");
      const formBody = document.getElementById("slA1SlackTokenFormBody");
      const configured = Boolean(sl?.app_token_configured);
      if (appliedBar) appliedBar.hidden = !configured;
      if (appliedSum && configured) {
        const maskedPart = sl?.app_token_masked ? ` (${sl.app_token_masked})` : "";
        const gwState = String(sl?.gateway_status?.live_connection_state || "");
        const connNote = gwState === "connected"
          ? "Socket Mode 실시간 연결됨"
          : (gwState === "operator_offline"
            ? "operator-service 기동 시 자동 연결"
            : "로컬 보안 파일(0600) 저장 완료");
        appliedSum.textContent = `✓ 실시간 수신 토큰 적용됨${maskedPart} · ${connNote}`;
      }
      if (!configured) {
        slackRotateFormExpanded = false;
      }
      const showForm = !configured || slackRotateFormExpanded;
      if (formBody) formBody.hidden = !showForm;
      if (card) card.setAttribute("data-sl-token-compact", configured && !showForm ? "true" : "false");
      if (rotateBtn) {
        rotateBtn.textContent = slackRotateFormExpanded ? "입력 접기" : "토큰 교체";
        rotateBtn.setAttribute("aria-expanded", String(Boolean(slackRotateFormExpanded)));
      }
    }

    function resetAppTokenInputVisibility() {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const visBtn = document.getElementById("slA1SlackAppTokenVisBtn");
      if (appIn) appIn.type = "password";
      if (visBtn) {
        visBtn.textContent = "표시";
        visBtn.setAttribute("aria-pressed", "false");
      }
    }

    function updateSlackAppTokenLiveHint() {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const hintEl = document.getElementById("slA1SlackAppTokenLiveHint");
      if (!appIn || !hintEl) return;
      const raw = String(appIn.value || "").trim();
      hintEl.classList.remove("sl-hint-ok", "sl-hint-warn", "sl-hint-err");
      if (!raw) {
        hintEl.hidden = true;
        hintEl.textContent = "";
        return;
      }
      const cleaned = cleanPastedSlackSecret(raw, "FDAI_SLACK_APP_TOKEN");
      const extractedFromEnv = cleaned !== raw && /FDAI_SLACK_APP_TOKEN\s*=/i.test(raw);
      hintEl.hidden = false;
      if (cleaned.startsWith("xoxb-")) {
        hintEl.classList.add("sl-hint-warn");
        hintEl.textContent = "⚠ Bot Token(xoxb-)이 입력되었습니다. 아래 'Bot Token 입력란'에 붙여넣거나 App-Level Token(xapp-)을 입력하세요.";
        return;
      }
      const safeChars = /^[\x21-\x7E]+$/.test(cleaned) && !/["'$`\\]/.test(cleaned);
      if (cleaned.startsWith("xapp-") && cleaned.length >= 20 && cleaned.length <= 256 && safeChars) {
        const masked = maskSlackTokenClient(cleaned);
        const envNote = extractedFromEnv ? " · 환경변수 형식에서 토큰 값 자동 추출됨" : "";
        hintEl.classList.add("sl-hint-ok");
        hintEl.textContent = `✓ 유효한 App-Level Token 감지됨 (${masked})${envNote} · [토큰 저장 · 즉시 적용] 또는 Enter로 저장`;
        return;
      }
      hintEl.classList.add("sl-hint-err");
      hintEl.textContent = "xapp-로 시작하는 App-Level Token(20자 이상)을 붙여넣으세요.";
    }

    document.getElementById("slA1SlackRotateToggleBtn")?.addEventListener("click", () => {
      slackRotateFormExpanded = !slackRotateFormExpanded;
      syncSlackTokenProgressiveDisclosure(latestA1Bidirectional?.slack || {});
      if (slackRotateFormExpanded) {
        document.getElementById("slA1SlackAppTokenInput")?.focus();
      } else {
        resetAppTokenInputVisibility();
      }
    });

    document.getElementById("slA1SlackAppTokenVisBtn")?.addEventListener("click", () => {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const visBtn = document.getElementById("slA1SlackAppTokenVisBtn");
      if (!appIn || !visBtn) return;
      const reveal = appIn.type === "password";
      appIn.type = reveal ? "text" : "password";
      visBtn.textContent = reveal ? "숨김" : "표시";
      visBtn.setAttribute("aria-pressed", String(reveal));
    });

    const slAppTokenInputEl = document.getElementById("slA1SlackAppTokenInput");
    slAppTokenInputEl?.addEventListener("input", updateSlackAppTokenLiveHint);
    slAppTokenInputEl?.addEventListener("paste", () => {
      window.setTimeout(updateSlackAppTokenLiveHint, 0);
    });
    slAppTokenInputEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        document.getElementById("slA1SlackDirectSaveBtn")?.click();
      }
    });

    function cleanPastedSlackSecret(raw, envKey) {
      let s = String(raw || "").trim();
      if (s.startsWith("export ")) s = s.slice(7).trim();
      const eq = s.indexOf("=");
      if (eq > 0 && s.slice(0, eq).trim().toUpperCase() === envKey) {
        s = s.slice(eq + 1).trim();
      }
      if ((s.startsWith('"') && s.endsWith('"')) || (s.startsWith("'") && s.endsWith("'"))) {
        s = s.slice(1, -1).trim();
      }
      return s;
    }

    let slackWizardExpandedByUser = false;
    let slackActiveWizardStep = 1;

    function setSlackWizardStep(stepNum) {
      const target = [1, 2, 3].includes(Number(stepNum)) ? Number(stepNum) : 1;
      slackActiveWizardStep = target;
      document.querySelectorAll("#slSlackWizardStepper [data-slack-step]").forEach((btn) => {
        const s = Number(btn.getAttribute("data-slack-step"));
        const on = s === target;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      document.querySelectorAll("#slA1SlackWizardWrap [data-slack-step-panel]").forEach((panel) => {
        const s = Number(panel.getAttribute("data-slack-step-panel"));
        panel.hidden = s !== target;
      });
    }

    function syncSlackTwoModeUi(sl) {
      const summaryCard = document.getElementById("slA1SlackConnectedSummary");
      const wizardWrap = document.getElementById("slA1SlackWizardWrap");
      const collapseBtn = document.getElementById("slA1SlackWizardCollapseBtn");
      const hasBot = Boolean(sl?.bot_token_configured);
      const hasAppTok = Boolean(sl?.app_token_configured);
      const hasCh = Boolean(sl?.channel_id);
      const hasGap = Boolean(sl?.app_id_mismatch)
        || (Array.isArray(sl?.missing_required_scopes) && sl.missing_required_scopes.length > 0);
      const liveConnected = String(sl?.gateway_status?.live_connection_state || "") === "connected";
      const isHealthy = hasBot && hasAppTok && hasCh && !hasGap && liveConnected;

      // Mark step completion badges
      const stepDone = {
        1: hasBot || hasAppTok,
        2: hasBot && hasAppTok && !hasGap,
        3: hasCh && !hasGap && liveConnected
      };
      [1, 2, 3].forEach((n) => {
        const tab = document.getElementById(`slSlackStepTab${n}`);
        if (!tab) return;
        tab.classList.toggle("is-done", Boolean(stepDone[n]));
        const numEl = tab.querySelector(".sl-step-num");
        if (numEl) numEl.textContent = stepDone[n] ? "✓" : String(n);
      });

      if (summaryCard && isHealthy) {
        const hl = document.getElementById("slA1SlackSummaryHeadline");
        const meta = document.getElementById("slA1SlackSummaryMeta");
        const chLinkHost = document.getElementById("slA1SlackSummaryChannelLink");
        const botName = sl?.bot_user_name ? `@${sl.bot_user_name}` : "Slack 봇";
        const teamName = sl?.team_name || "Slack 워크스페이스";
        if (hl) hl.textContent = `${botName} 실시간 연결됨`;
        if (meta) meta.textContent = `${teamName} · 승인 요청, @봇·스레드·DM 대화, 운영 경보 알림이 함께 동작 중입니다.`;
        renderSlackChannelDisplay(chLinkHost, sl);
      }

      const showSummary = isHealthy && !slackWizardExpandedByUser;
      if (summaryCard) summaryCard.hidden = !showSummary;
      if (wizardWrap) wizardWrap.hidden = showSummary;
      if (collapseBtn) collapseBtn.hidden = !(isHealthy && slackWizardExpandedByUser);

      // Auto-select the next incomplete step when wizard is shown automatically
      if (!slackWizardExpandedByUser) {
        if (!hasBot && !hasAppTok) setSlackWizardStep(1);
        else if (!hasBot || !hasAppTok || hasGap) setSlackWizardStep(2);
        else setSlackWizardStep(3);
      }
    }

    document.querySelectorAll("#slSlackWizardStepper [data-slack-step]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setSlackWizardStep(Number(btn.getAttribute("data-slack-step")));
      });
    });
    document.getElementById("slSlackStep1NextBtn")?.addEventListener("click", () => setSlackWizardStep(2));
    document.getElementById("slSlackStep2NextBtn")?.addEventListener("click", () => setSlackWizardStep(3));
    document.getElementById("slA1SlackSummaryManageBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(2);
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackSummaryChangeChBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(3);
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackWizardCollapseBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = false;
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackSummaryTestSendBtn")?.addEventListener("click", () => {
      document.getElementById("slA1SlackSendTestBtn")?.click();
    });
    document.getElementById("slA1SlackStep3TestBtn")?.addEventListener("click", () => {
      document.getElementById("slA1SlackSendTestBtn")?.click();
    });

    function formatSlackChannelLabel(sl) {
      const cid = sl?.channel_id ? String(sl.channel_id).trim() : "";
      const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
      if (cname && cid) return `#${cname} (${cid})`;
      if (cname) return `#${cname}`;
      return cid || "미지정";
    }

    function safeSlackChannelHref(url) {
      const s = typeof url === "string" ? url.trim() : "";
      return /^https:\/\/app\.slack\.com\/client\/T[A-Z0-9]{7,15}\/[CDG][A-Z0-9]{8,14}$/.test(s) ? s : "";
    }

    function renderSlackChannelDisplay(container, sl) {
      if (!container) return;
      const cid = sl?.channel_id ? String(sl.channel_id).trim() : "";
      const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
      const href = safeSlackChannelHref(sl?.channel_url);
      const lookupStatus = String(sl?.channel_lookup_status || "");
      if (!cid && !cname) {
        container.textContent = "미지정";
        container.removeAttribute("data-ut-tip");
        return;
      }
      const primaryText = cname ? `#${cname}` : cid;
      const frag = document.createDocumentFragment();
      if (href) {
        const a = document.createElement("a");
        a.className = "sl-channel-link";
        a.href = href;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.setAttribute("data-action-surface", "external");
        a.textContent = `${primaryText} ↗`;
        frag.appendChild(a);
      } else {
        const span = document.createElement("span");
        span.textContent = primaryText;
        frag.appendChild(span);
      }
      if (cname && cid) {
        const sub = document.createElement("span");
        sub.className = "sl-channel-id-sub";
        sub.textContent = ` (${cid})`;
        frag.appendChild(sub);
      }
      container.replaceChildren(frag);
      if (!cname && lookupStatus === "missing_scope") {
        container.setAttribute("data-ut-tip", "채널 이름 표시에는 Slack 앱의 channels:read / groups:read 권한이 필요합니다.");
      } else if (href) {
        container.setAttribute("data-ut-tip", `Slack 채널 열기: ${href}`);
      } else {
        container.removeAttribute("data-ut-tip");
      }
    }

    function formatSlackGatewayState(sl) {
      const gw = sl?.gateway_status;
      const state = gw?.live_connection_state || "";
      if (state === "connected") return "✓ 실시간 연결됨 (Socket Mode)";
      if (state === "operator_offline") return "미기동 (operator-service 오프라인)";
      if (state === "socket_disconnected") return "연결 대기 (Socket Mode 미연결)";
      if (state === "configured_only") return "설정 완료 (핸드오프·HTTP)";
      return sl?.bot_token_configured ? "미측정 (게이트웨이 미확인)" : "미설정";
    }

    function renderA1SlackNextStepCard(sl, overrideMode) {
      const titleEl = document.getElementById("slA1SlackNextStepTitle");
      const doneEl = document.getElementById("slA1SlackDoneLine");
      const badgeEl = document.getElementById("slA1SlackNextStepBadge");
      const listEl = document.getElementById("slA1SlackStepList");
      const copyBtn = document.getElementById("slA1SlackEnvCopyBtn");
      if (!titleEl || !doneEl || !listEl) return;

      syncSlackDirectLinks(sl?.team_id, document.getElementById("slA1SlackAppIdInput")?.value, sl);
      syncSlackTokenProgressiveDisclosure(sl);
      const appTokLinkEl = document.getElementById("slA1SlackAppTokenLink");
      if (appTokLinkEl) {
        const allReady = Boolean(sl.a1_approval_ready && sl.a3_chat_ready);
        appTokLinkEl.classList.toggle("cs-btn-accent", !allReady && !sl.app_token_configured);
      }

      const mode = overrideMode || document.getElementById("slA1SlackInboundMode")?.value || sl.inbound_mode || "socket_mode";
      const hasBot = Boolean(sl.bot_token_configured);
      const hasSign = Boolean(sl.signing_secret_configured);
      const hasMap = Boolean(sl.principal_map_configured);
      const hasAppTok = Boolean(sl.app_token_configured);
      const hasCh = Boolean(sl.channel_id);
      const hasHttps = Boolean(sl.https_events_available || location.protocol === "https:");
      const chLabel = formatSlackChannelLabel(sl);
      const chHref = safeSlackChannelHref(sl?.channel_url);
      const liveState = String(sl?.gateway_status?.live_connection_state || "");
      const hasAppMismatch = Boolean(sl.app_id_mismatch);
      const missingReqScopes = Array.isArray(sl.missing_required_scopes) ? sl.missing_required_scopes : [];
      const hasScopeGap = missingReqScopes.length > 0;

      const doneChips = [];
      if (hasBot) doneChips.push(sl.bot_token_masked ? `✓ 봇 토큰(${sl.bot_token_masked})` : "✓ 봇 토큰");
      if (hasSign) doneChips.push("✓ 서명 검증키");
      if (hasMap) doneChips.push(`✓ 승인자 매핑(${sl.principal_map_count || 1}명)`);
      if (hasAppTok) doneChips.push(sl.app_token_masked ? `✓ 실시간 수신 토큰(${sl.app_token_masked})` : "✓ 실시간 수신 토큰");
      if (hasCh) doneChips.push(`✓ 채널(${chLabel})`);

      doneEl.textContent = doneChips.length > 0
        ? `이미 완료됨: ${doneChips.join(" · ")}`
        : "아직 연결된 Slack 항목이 없습니다. 아래 1단계부터 순서대로 진행하세요.";

      const mkStep = (txt) => {
        const div = document.createElement("div");
        div.className = "wb-item-sub";
        div.textContent = txt;
        return div;
      };

      let title = "";
      let badgeTone = "sre";
      let badgeText = "";
      let steps = [];
      let copyLabel = "필요한 설정 복사";
      let copySnippet = "";

      if (!hasBot) {
        title = "지금 할 일 (1/3): Slack 앱 만들기 · Bot Token 붙여넣기";
        badgeTone = "neutral";
        badgeText = "1단계 · 앱 생성";
        copyLabel = "환경변수 5줄 복사";
        steps = [
          "1. 아래 [새 양방향 Slack 앱 만들기]로 앱 생성 → Install to Workspace를 완료하세요.",
          "2. [Bot Token 복사 (OAuth & Permissions) ↗]에서 xoxb-... 값을 복사해 아래 '토큰 직접 붙여넣기'에 바로 저장할 수 있습니다."
        ];
      } else if (mode === "console_handoff") {
        title = hasCh
          ? "바로 사용 가능! (콘솔 핸드오프 모드)"
          : "지금 할 일: 승인 카드를 보낼 Slack 채널 ID 지정";
        badgeTone = hasCh ? "live" : "sre";
        badgeText = hasCh ? "준비 완료" : "채널 지정 필요";
        copyLabel = "채널 설정 1줄 복사";
        copySnippet = `FDAI_SLACK_APPROVAL_CHANNEL_ID="${sl.channel_id || "C0XXXXXXXXX"}"`;
        steps = hasCh
          ? [
              `추가 토큰 없이 지금 바로 채널(${sl.channel_id})로 승인 카드를 보낼 수 있습니다.`,
              "승인 버튼 클릭 시 콘솔 승인 화면에서 안전하게 최종 승인합니다."
            ]
          : [
              "1. Slack에서 알림·승인 받을 채널 이름 클릭 → 맨 아래 채널 ID(C0...)를 복사하세요.",
              "2. 아래 '기본 승인·채팅 채널 ID' 입력창에 넣고 [방식 · 앱 ID · 채널 저장]을 누르세요."
            ];
      } else if (!hasSign || !hasMap) {
        title = "지금 할 일 (2/3): 승인자 본인 확인 설정";
        badgeTone = "sre";
        badgeText = "승인 검증 보완";
        const missingLines = [];
        if (!hasSign) missingLines.push('FDAI_SLACK_SIGNING_SECRET="<Basic Information의 Signing Secret>"');
        if (!hasMap) missingLines.push('FDAI_SLACK_PRINCIPAL_MAP_JSON=\'{"U0XXXXXXXXX":"<Entra OID 또는 Owner ID>"}\'');
        copySnippet = missingLines.join("\n");
        copyLabel = `누락된 설정 ${missingLines.length}줄 복사`;
        steps = [
          !hasSign
            ? "1. [App-Level Token 생성·복사 (Basic Information) ↗]에서 Signing Secret을 복사해 아래 보조 입력란에 붙여넣으세요."
            : "1. 서명키는 이미 준비되었습니다.",
          !hasMap
            ? "2. Slack 내 프로필 → More → Copy member ID(U0...)를 확인해 승인자 매핑에 등록하세요."
            : "2. 승인자 매핑은 이미 준비되었습니다."
        ];
      } else if (mode === "socket_mode" && !hasAppTok) {
        title = "거의 완료! 마지막 1단계: xapp- 토큰 복사 후 아래 입력란에 바로 붙여넣으세요";
        badgeTone = "sre";
        badgeText = "마지막 1단계";
        copyLabel = "환경변수 1줄 복사";
        copySnippet = 'FDAI_SLACK_APP_TOKEN="xapp-<여기에-발급받은-토큰-붙여넣기>"';
        steps = [
          "1. [Socket Mode 설정 열기 ↗]에서 Socket Mode가 켜져 있는지 확인하세요.",
          "2. [App-Level Token 생성·복사 (Basic Information) ↗] → App-Level Tokens에서 이미 connections:write 토큰이 있다면 이름을 클릭해 xapp-... 값만 복사하세요 (없으면 새로 생성).",
          "3. 복사한 xapp-... 값을 바로 아래 '토큰 직접 붙여넣기' 입력란에 넣고 [토큰 저장 · 즉시 적용]을 누르면 끝납니다."
        ];
      } else if (mode === "https_events" && !hasHttps) {
        title = "로컬 HTTP 환경에서는 '로컬 PC · 사설망 (Socket Mode)' 방식을 권장합니다";
        badgeTone = "sre";
        badgeText = "수신 방식 변경 권장";
        copyLabel = "Socket Mode 1줄 복사";
        copySnippet = 'FDAI_SLACK_APP_TOKEN="xapp-<여기에-발급받은-토큰-붙여넣기>"';
        steps = [
          "현재 주소가 로컬 HTTP(127.0.0.1)여서 Slack이 외부에서 직접 콜백을 보낼 수 없습니다.",
          "아래 '어디서 사용하나요?'에서 [로컬 PC · 사설망 (Socket Mode)] 또는 [콘솔 핸드오프]를 선택해 저장하세요."
        ];
      } else if (hasAppMismatch || hasScopeGap) {
        const problemBits = [];
        if (hasAppMismatch) problemBits.push(`앱 ID 불일치(${sl.xapp_embedded_app_id || "?"} ≠ ${sl.app_id || "?"})`);
        if (hasScopeGap) problemBits.push(`필수 권한 누락(${missingReqScopes.join(", ")})`);
        title = `조치 필요: ${problemBits.join(" · ")}`;
        badgeTone = "sre";
        badgeText = "권한·앱 점검 필요";
        copyLabel = "현재 설정 템플릿 복사";
        steps = [
          "1. [1. Slack 앱 생성 열기] 클릭 → Create → 좌측 Install App → Install to Workspace → 채널 선택 → Allow 순서로 설치하세요.",
          "2. [2. 토큰 붙여넣기 열기]에 설치 후 OAuth & Permissions에서 복사한 xoxb-와 Basic Information의 xapp- 토큰 2개를 붙여넣고 저장하세요 (자동 재연결)."
        ];
      } else if (liveState === "operator_offline") {
        title = "Slack 토큰 설정은 완료되었으나 operator-service가 실행 중이 아닙니다";
        badgeTone = "sre";
        badgeText = "operator-service 미기동";
        copyLabel = "현재 설정 템플릿 복사";
        steps = [
          "1. Slack 토큰·서명키·채널 설정은 모두 준비되었지만, 실시간 Socket Mode를 유지하는 operator-service가 현재 꺼져 있어 Slack에서 봇이 응답하지 않습니다.",
          "2. 터미널에서 make rust-fullstack-up(또는 operator-service 기동)을 실행한 뒤 [경계 점검]을 누르면 자동 연결 상태가 확인됩니다."
        ];
      } else if (liveState === "socket_disconnected") {
        title = "operator-service는 실행 중이나 Slack Socket Mode 연결이 대기 상태입니다";
        badgeTone = "sre";
        badgeText = "Socket Mode 대기";
        copyLabel = "현재 설정 템플릿 복사";
        steps = [
          "1. Slack 앱 설정(Socket Mode)에서 Socket Mode가 켜져 있고 xapp- 토큰에 connections:write 권한이 있는지 확인하세요.",
          "2. 잠시 후 [경계 점검]을 다시 눌러 실시간 연결(Socket Mode) 상태를 확인하세요."
        ];
      } else {
        title = liveState === "connected"
          ? "Slack 실시간 연결 완료! 바로 대화하고 승인할 수 있습니다"
          : "모든 설정 완료! Slack에서 바로 채팅하고 승인할 수 있습니다";
        badgeTone = "live";
        badgeText = liveState === "connected" ? "실시간 연결됨" : "양방향 준비 완료";
        copyLabel = "현재 설정 템플릿 복사";
        steps = [
          `1. Slack 채널(${chLabel})에서 @봇이름 <질문> 또는 봇 DM으로 운영 상태를 바로 물어보세요.`,
          "2. 승인 요청 카드의 [승인] / [반려] 버튼을 누르면 서명 검증과 승인자 매핑을 거쳐 즉시 반영됩니다. 운영 경보·요약 알림(A2·A4)도 같은 봇이 함께 발송합니다."
        ];
      }

      const bannerCard = document.getElementById("slA1SlackNextStepCard");
      if (bannerCard) bannerCard.setAttribute("data-sl-banner-tone", badgeTone);
      titleEl.textContent = title;
      if (badgeEl) setBadgeElement(badgeEl, badgeTone, badgeText);
      const stepNodes = steps.map(mkStep);
      if (hasCh && !sl.channel_name && String(sl.channel_lookup_status || "") === "missing_scope") {
        stepNodes.push(mkStep("참고: 채널 이름(#이름)을 자동 표시하려면 Slack 앱 OAuth & Permissions에 channels:read / groups:read 권한을 추가하세요."));
      }
      listEl.replaceChildren(...stepNodes);

      const openChBtn = document.getElementById("slA1SlackOpenChannelBtn");
      if (openChBtn) {
        if (chHref) {
          openChBtn.hidden = false;
          openChBtn.setAttribute("href", chHref);
          const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
          openChBtn.textContent = cname ? `#${cname} 채널 열기` : `Slack 채널 열기 (${sl.channel_id})`;
        } else {
          openChBtn.hidden = true;
        }
      }
      const needsQuickFix = hasAppMismatch || hasScopeGap || !hasBot || !hasAppTok;
      const canSendTest = !needsQuickFix && hasBot && hasCh;
      const quickCreateBtn = document.getElementById("slA1SlackQuickCreateBtn");
      const quickFixBtn = document.getElementById("slA1SlackQuickFixTokenBtn");
      const sendTestBtn = document.getElementById("slA1SlackSendTestBtn");
      const testBtn = document.getElementById("slA1SlackTestBtn");
      if (quickCreateBtn) {
        quickCreateBtn.hidden = !needsQuickFix;
        if (sl.manifest_create_url) quickCreateBtn.setAttribute("href", String(sl.manifest_create_url));
      }
      if (quickFixBtn) {
        quickFixBtn.hidden = !needsQuickFix;
      }
      if (sendTestBtn) {
        sendTestBtn.hidden = !canSendTest;
      }
      if (testBtn) {
        testBtn.classList.toggle("cs-btn-accent", !needsQuickFix && !canSendTest);
      }
      const portalDisc = document.getElementById("slA1SlackPortalLinksDisc");
      if (portalDisc) {
        portalDisc.open = !(hasBot && hasSign && hasMap && hasAppTok) || hasAppMismatch || hasScopeGap;
      }
      if (copyBtn) {
        copyBtn.textContent = copyLabel;
        copyBtn.dataset.customEnvSnippet = copySnippet;
      }
    }

    document.getElementById("slA1SlackInboundMode")?.addEventListener("change", () => {
      if (latestA1Bidirectional?.slack) {
        renderA1SlackNextStepCard(latestA1Bidirectional.slack);
      }
    });

    document.getElementById("slA1SlackAppIdInput")?.addEventListener("input", (ev) => {
      syncSlackDirectLinks(latestA1Bidirectional?.slack?.team_id, ev.currentTarget?.value || "", latestA1Bidirectional?.slack);
    });

    let teamsWizardExpandedByUser = false;
    let teamsWizardStepChosenByUser = false;

    function formatTeamsMissingRequirements(missing) {
      const labels = {
        webhook_url: "Workflows 웹훅 URL",
        app_id: "Azure Bot Application ID",
        channel_link: "Teams 채널 링크",
        https_endpoint: "공개 HTTPS 엔드포인트"
      };
      return (Array.isArray(missing) ? missing : [])
        .map((k) => labels[String(k)] || String(k))
        .filter(Boolean);
    }

    function setTeamsWizardStep(stepNum, lockStep) {
      const target = [1, 2, 3].includes(Number(stepNum)) ? Number(stepNum) : 1;
      if (lockStep) teamsWizardStepChosenByUser = true;
      document.querySelectorAll("#slTeamsWizardStepper [data-teams-step]").forEach((btn) => {
        const s = Number(btn.getAttribute("data-teams-step"));
        const on = s === target;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      document.querySelectorAll("#slA1TeamsWizardWrap [data-teams-step-panel]").forEach((panel) => {
        const s = Number(panel.getAttribute("data-teams-step-panel"));
        panel.hidden = s !== target;
      });
    }

    function syncTeamsModeFields() {
      const selected = document.querySelector('input[name="slTeamsModeRadio"]:checked')?.value || "workflows_webhook";
      document.querySelectorAll('input[name="slTeamsModeRadio"]').forEach((inp) => {
        inp.closest(".sl-radio-card")?.classList.toggle("is-selected", inp.checked);
      });
      const wfGuide = document.getElementById("slTeamsWorkflowsGuide");
      const botExtra = document.getElementById("slTeamsBotExtraFields");
      if (wfGuide) wfGuide.hidden = selected === "azure_bot";
      if (botExtra) botExtra.hidden = selected !== "azure_bot";
    }

    function renderA1TeamsState(a1) {
      const tm = a1?.teams || {};
      const activeProv = a1?.active_provider === "teams" ? "teams" : "slack";
      const isReady = Boolean(tm.ready || tm.workflows_ready || tm.bot_ready);

      const modeVal = tm.mode === "azure_bot" ? "azure_bot" : "workflows_webhook";
      document.querySelectorAll('input[name="slTeamsModeRadio"]').forEach((inp) => {
        inp.checked = inp.value === modeVal;
      });
      syncTeamsModeFields();

      const appIn = document.getElementById("slA1TeamsAppIdInput");
      if (appIn && !appIn.value.trim() && tm.app_id) appIn.value = String(tm.app_id);

      const canSendTestCard = Boolean(tm.can_send_test_card ?? tm.webhook_configured);
      const step2Done = typeof tm.step2_ready === "boolean"
        ? tm.step2_ready
        : (modeVal === "azure_bot"
          ? Boolean(tm.app_id && tm.channel_id)
          : Boolean(tm.webhook_configured));
      const stepDone = {
        1: true,
        2: step2Done,
        3: isReady
      };
      [1, 2, 3].forEach((n) => {
        const tab = document.getElementById(`slTeamsStepTab${n}`);
        if (!tab) return;
        tab.classList.toggle("is-done", Boolean(stepDone[n]));
        const numEl = tab.querySelector(".sl-step-num");
        if (numEl) numEl.textContent = stepDone[n] ? "✓" : String(n);
      });

      const step3Desc = document.getElementById("slTeamsStep3Desc");
      const sendTestBtn = document.getElementById("slA1TeamsSendTestBtn");
      const summaryTestBtn = document.getElementById("slA1TeamsSummaryTestBtn");
      const missingLabels = formatTeamsMissingRequirements(tm.missing_requirements);
      const missingSuffix = missingLabels.length > 0 ? ` (부족 항목: ${missingLabels.join(", ")})` : "";
      if (step3Desc) {
        if (canSendTestCard) {
          step3Desc.textContent = "아래 [테스트 카드 보내기]를 눌러 연결된 Teams 채널에 Adaptive Card가 도착하는지 확인하세요.";
        } else if (modeVal === "azure_bot") {
          step3Desc.textContent = tm.https_events_available
            ? `현재 양방향 Azure Bot 모드입니다. 2단계에서 복사한 Teams 앱 Manifest JSON을 Teams 앱 포털에 업로드한 뒤 채널에서 @봇을 호출해 확인하세요. 테스트 카드 즉시 발송은 Workflows 웹훅 URL을 추가하면 사용할 수 있습니다.${missingSuffix}`
            : `현재 양방향 Azure Bot 모드입니다. 로컬 HTTP 환경에서는 공개 HTTPS 엔드포인트가 없어 봇 양방향 연결이 완료되지 않으며, 테스트 카드 발송은 1단계에서 'Workflows 웹훅' 방식을 선택해 웹훅 URL을 저장해야 합니다.${missingSuffix}`;
        } else {
          step3Desc.textContent = `2단계에서 Teams Workflows 웹훅 URL을 먼저 저장하면 [테스트 카드 보내기]로 Adaptive Card 도착을 확인할 수 있습니다.${missingSuffix}`;
        }
      }
      if (sendTestBtn) {
        sendTestBtn.disabled = !canSendTestCard;
        sendTestBtn.title = canSendTestCard
          ? ""
          : (modeVal === "azure_bot"
            ? "Azure Bot 모드에는 Workflows 웹훅 URL이 없어 테스트 카드를 발송할 수 없습니다."
            : "2단계에서 Teams Workflows 웹훅 URL을 먼저 저장하세요.");
      }
      if (summaryTestBtn) {
        summaryTestBtn.disabled = !canSendTestCard;
      }

      const summaryCard = document.getElementById("slA1TeamsConnectedSummary");
      const wizardWrap = document.getElementById("slA1TeamsWizardWrap");
      const collapseBtn = document.getElementById("slA1TeamsWizardCollapseBtn");
      const activateSummaryBtn = document.getElementById("slA1TeamsSummaryActivateBtn");

      if (summaryCard && isReady) {
        const hl = document.getElementById("slA1TeamsSummaryHeadline");
        const meta = document.getElementById("slA1TeamsSummaryMeta");
        const targetEl = document.getElementById("slA1TeamsSummaryTarget");
        if (hl) {
          hl.textContent = tm.bot_ready
            ? "Microsoft Teams 양방향 봇 연결됨"
            : "Microsoft Teams Workflows 채널 연결됨";
        }
        if (meta) {
          meta.textContent = activeProv === "teams"
            ? "현재 기본 협업 채널로 활성화되어 있습니다."
            : "연결 준비 완료 · 현재 기본 채널은 Slack입니다 (아래 버튼으로 즉시 전환 가능).";
        }
        if (targetEl) {
          const chName = tm.channel_name ? `#${String(tm.channel_name).replace(/^#+/, "")}` : "";
          const href = typeof tm.channel_url === "string" && tm.channel_url.startsWith("https://teams.")
            ? tm.channel_url
            : "";
          if (href) {
            const a = document.createElement("a");
            a.className = "sl-channel-link";
            a.href = href;
            a.target = "_blank";
            a.rel = "noopener noreferrer";
            a.setAttribute("data-action-surface", "external");
            a.textContent = `${chName || "Teams 채널 열기"} ↗`;
            targetEl.replaceChildren(a);
          } else {
            targetEl.textContent = chName || tm.webhook_url_masked || "구성 완료";
          }
        }
        if (activateSummaryBtn) activateSummaryBtn.hidden = activeProv === "teams";
      }

      const showSummary = isReady && !teamsWizardExpandedByUser;
      if (summaryCard) summaryCard.hidden = !showSummary;
      if (wizardWrap) wizardWrap.hidden = showSummary;
      if (collapseBtn) collapseBtn.hidden = !(isReady && teamsWizardExpandedByUser);
      if (!teamsWizardExpandedByUser && !teamsWizardStepChosenByUser) {
        const autoStep = isReady ? 3 : (stepDone[2] ? 3 : (tm.app_id || tm.channel_id ? 2 : 1));
        setTeamsWizardStep(autoStep, false);
      }

      const a1Badge = document.getElementById("slA1StateBadge");
      if (a1Badge && activeProv === "teams") {
        if (isReady) {
          setBadgeElement(a1Badge, "live", tm.bot_ready ? "Teams 양방향 연결됨" : "Teams 채널 연결됨");
        } else if (tm.app_id || tm.channel_id || tm.webhook_configured) {
          setBadgeElement(a1Badge, "sre", "Teams 설정 진행 중");
        } else {
          setBadgeElement(a1Badge, "neutral", "Teams 미구성");
        }
      }
    }

    document.querySelectorAll("#slTeamsWizardStepper [data-teams-step]").forEach((btn) => {
      btn.addEventListener("click", () => setTeamsWizardStep(Number(btn.getAttribute("data-teams-step")), true));
    });
    document.querySelectorAll('input[name="slTeamsModeRadio"]').forEach((inp) => {
      inp.addEventListener("change", syncTeamsModeFields);
    });
    document.getElementById("slTeamsStep1NextBtn")?.addEventListener("click", () => setTeamsWizardStep(2, true));
    document.getElementById("slTeamsStep2NextBtn")?.addEventListener("click", () => setTeamsWizardStep(3, true));
    document.getElementById("slA1TeamsSummaryManageBtn")?.addEventListener("click", () => {
      teamsWizardExpandedByUser = true;
      setTeamsWizardStep(2, true);
      if (latestA1Bidirectional) renderA1TeamsState(latestA1Bidirectional);
    });
    document.getElementById("slA1TeamsWizardCollapseBtn")?.addEventListener("click", () => {
      teamsWizardExpandedByUser = false;
      teamsWizardStepChosenByUser = false;
      if (latestA1Bidirectional) renderA1TeamsState(latestA1Bidirectional);
    });

    document.getElementById("slA1TeamsChannelLinkInput")?.addEventListener("change", async (ev) => {
      const raw = (ev.currentTarget?.value || "").trim();
      const preview = document.getElementById("slA1TeamsParsedPreview");
      if (!preview) return;
      if (!raw) {
        preview.hidden = true;
        preview.textContent = "";
        return;
      }
      if (!isLiveMode()) {
        preview.hidden = false;
        preview.textContent = "Sample 모드: Teams 채널 링크 자동 인식을 시뮬레이션했습니다.";
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-parse-link", "POST", {
        channel_link: raw
      });
      preview.hidden = false;
      if (!res.ok || !res.data?.ok) {
        preview.textContent = "유효한 Teams 채널 링크(https://teams.microsoft.com/l/channel/...)가 아닙니다.";
        return;
      }
      const ch = res.data.channel_name ? `#${res.data.channel_name}` : res.data.channel_id;
      preview.textContent = `✓ 자동 인식 완료: 채널 ${ch}${res.data.team_id ? ` · Team ID 확인됨` : ""}${res.data.tenant_id ? ` · Tenant ID 확인됨` : ""}`;
    });

    const teamsSaveBtn = document.getElementById("slA1TeamsSaveConfigBtn");
    teamsSaveBtn?.addEventListener("click", () => runWithSubmitLock(teamsSaveBtn, async () => {
      const mode = document.querySelector('input[name="slTeamsModeRadio"]:checked')?.value || "workflows_webhook";
      const whIn = document.getElementById("slA1TeamsWebhookInput");
      const linkIn = document.getElementById("slA1TeamsChannelLinkInput");
      const appIn = document.getElementById("slA1TeamsAppIdInput");
      const fb = document.getElementById("slA1TeamsConfigFeedback");
      const wh = (whIn?.value || "").trim();
      const link = (linkIn?.value || "").trim();
      const appId = (appIn?.value || "").trim();
      if (!wh && !link && !appId) {
        if (fb) fb.textContent = "저장할 Workflows 웹훅 URL, 채널 링크 또는 Application ID를 입력하세요.";
        return;
      }
      if (!isLiveMode()) {
        if (whIn) whIn.value = "";
        if (fb) fb.textContent = "Sample 모드: Teams 설정 저장을 시뮬레이션했습니다.";
        toast("Sample 모드: Teams 설정 저장 완료");
        setTeamsWizardStep(3);
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-config", "POST", {
        mode,
        webhook_url: wh || undefined,
        channel_link: link || undefined,
        app_id: appId || undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || "Teams 설정 검증에 실패했습니다.";
        if (fb) fb.textContent = `저장 실패: ${msg}`;
        toast(`Teams 저장 실패: ${msg}`);
        return;
      }
      if (whIn) whIn.value = "";
      if (res.data?.a1_bidirectional) {
        renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "teams" });
      } else {
        setA1ProviderTab("teams", true);
      }
      const savedTm = res.data?.a1_bidirectional?.teams || {};
      const readyForStep3 = Boolean(savedTm.step2_ready || savedTm.webhook_configured || savedTm.ready);
      setTeamsWizardStep(readyForStep3 ? 3 : 2, true);
      if (fb) {
        fb.textContent = readyForStep3
          ? "Teams 연결 설정이 안전하게 저장되었습니다. 3단계에서 테스트 및 기본 채널 활성화를 진행하세요."
          : "일부 항목이 저장되었습니다. 2단계의 필수 항목(Workflows 웹훅 URL 또는 Teams 채널 링크)을 마저 입력해 주세요.";
      }
      toast("Teams 연결 설정 저장 완료");
    }));

    const runTeamsTestSend = async () => {
      const fb = document.getElementById("slA1TeamsTestFeedback");
      if (!isLiveMode()) {
        toast("Sample 모드: Teams Adaptive Card 테스트 발송을 시뮬레이션했습니다.");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-send-test", "POST", {});
      if (!res.ok || !res.data?.ok) {
        const errCode = String(res.data?.error_code || res.data?.error || "");
        const httpSt = res.data?.http_status ? ` (HTTP ${res.data.http_status})` : "";
        let msg = res.data?.message || errCode || "Teams 웹훅 URL을 먼저 저장하세요.";
        if (errCode === "teams_azure_bot_test_requires_webhook_or_https") {
          msg = "현재 양방향 Azure Bot 모드에는 Workflows 웹훅 URL이 없어 테스트 카드를 발송할 수 없습니다. 로컬에서 즉시 테스트하려면 1단계에서 'Workflows 웹훅' 방식을 선택해 URL을 저장하세요.";
        } else if (errCode === "teams_webhook_not_configured") {
          msg = "2단계에서 유효한 Teams Workflows 웹훅 URL을 먼저 저장하세요.";
        } else if (errCode === "WorkflowTriggerIsNotEnabled") {
          msg = `Teams Power Automate 워크플로우 트리거가 일시 중지(Suspended) 상태입니다${httpSt}. Power Automate에서 워크플로우를 다시 켜거나 새 Teams Workflows 웹훅 URL을 발급해 저장하세요.`;
        }
        if (fb) fb.textContent = `테스트 발송 실패: ${msg}`;
        toast(`Teams 테스트 실패: ${msg}`);
        if (typeof refreshDeliveryHistory === "function") refreshDeliveryHistory();
        return;
      }
      if (fb) fb.textContent = "✓ Teams 채널로 Adaptive Card 테스트 메시지를 발송했습니다.";
      toast("Teams 테스트 카드 발송 완료");
      if (typeof refreshDeliveryHistory === "function") refreshDeliveryHistory();
    };
    const teamsTestSendBtn = document.getElementById("slA1TeamsSendTestBtn");
    teamsTestSendBtn?.addEventListener("click", () => runWithSubmitLock(teamsTestSendBtn, runTeamsTestSend));
    const teamsSummaryTestBtn = document.getElementById("slA1TeamsSummaryTestBtn");
    teamsSummaryTestBtn?.addEventListener("click", () => runWithSubmitLock(teamsSummaryTestBtn, runTeamsTestSend));

    const activateTeamsProvider = async () => {
      if (!isLiveMode()) {
        setA1ProviderTab("teams", true);
        toast("Sample 모드: Teams를 기본 협업 채널로 전환했습니다.");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-config", "POST", {
        activate_provider: true
      });
      if (!res.ok) {
        toast(`Teams 전환 실패 (${res.status || "연결 오류"})`);
        return;
      }
      teamsWizardExpandedByUser = false;
      teamsWizardStepChosenByUser = false;
      if (res.data?.a1_bidirectional) {
        renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "teams" });
      } else {
        setA1ProviderTab("teams", true);
      }
      toast("Microsoft Teams가 기본 협업 채널로 활성화되었습니다.");
    };
    const teamsActBtn = document.getElementById("slA1TeamsActivateBtn");
    teamsActBtn?.addEventListener("click", () => runWithSubmitLock(teamsActBtn, activateTeamsProvider));
    const teamsSumActBtn = document.getElementById("slA1TeamsSummaryActivateBtn");
    teamsSumActBtn?.addEventListener("click", () => runWithSubmitLock(teamsSumActBtn, activateTeamsProvider));

    let latestTeamsBotPlanRg = "";
    const teamsBotPlanBtn = document.getElementById("slA1TeamsBotPlanBtn");
    teamsBotPlanBtn?.addEventListener("click", () => runWithSubmitLock(teamsBotPlanBtn, async () => {
      const preview = document.getElementById("slA1TeamsBotPlanPreview");
      const applyBtn = document.getElementById("slA1TeamsBotApplyBtn");
      if (!isLiveMode()) {
        if (preview) {
          preview.hidden = false;
          preview.textContent = "Sample 모드: Entra 앱 등록 + Azure Bot (F0 무료 티어) 생성 계획을 시뮬레이션했습니다.";
        }
        if (applyBtn) applyBtn.hidden = false;
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-bot-provision/plan", "POST", {});
      if (preview) preview.hidden = false;
      if (!res.ok || !res.data?.ok) {
        if (preview) preview.textContent = `사전 점검 불가: ${res.data?.message || res.data?.reason || "Azure CLI 로그인(az login) 상태를 확인하세요."}`;
        if (applyBtn) applyBtn.hidden = true;
        return;
      }
      latestTeamsBotPlanRg = String(res.data.resource_group || "");
      const subName = res.data.subscription_name || res.data.subscription_id || "";
      const rgNote = latestTeamsBotPlanRg ? ` · 리소스 그룹: ${latestTeamsBotPlanRg}` : "";
      const reuseNote = res.data.existing_app_id ? `기존 Entra 앱(${res.data.existing_app_id}) 재사용` : "신규 Entra 앱 등록 + Azure Bot F0 (무료 티어)";
      if (preview) {
        preview.textContent = `✓ 계획 확인됨 (${subName}${rgNote}): ${reuseNote} · 아래 [2. 확인 및 자동 생성 실행]을 누르면 자동 생성 후 Manifest에 ID가 채워집니다.`;
      }
      if (applyBtn) applyBtn.hidden = false;
    }));

    const teamsBotApplyBtn = document.getElementById("slA1TeamsBotApplyBtn");
    teamsBotApplyBtn?.addEventListener("click", () => runWithSubmitLock(teamsBotApplyBtn, async () => {
      const preview = document.getElementById("slA1TeamsBotPlanPreview");
      if (!isLiveMode()) {
        toast("Sample 모드: Teams Azure Bot 자동 생성을 시뮬레이션했습니다.");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/teams-bot-provision/apply", "POST", {
        confirmed: true,
        resource_group: latestTeamsBotPlanRg || undefined
      });
      if (preview) preview.hidden = false;
      if (!res.ok || !res.data?.ok) {
        const msg = res.data?.message || "자동 생성에 실패했습니다. 권한이 부족하면 아래 수동 입력을 사용하세요.";
        if (preview) preview.textContent = `자동 생성 실패: ${msg}`;
        toast(`Teams Bot 자동 생성 실패: ${msg}`);
        return;
      }
      if (res.data?.a1_bidirectional) {
        renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "teams" });
      } else {
        setA1ProviderTab("teams", true);
      }
      setTeamsWizardStep(2, true);
      const appIn = document.getElementById("slA1TeamsAppIdInput");
      if (appIn && res.data.app_id) appIn.value = String(res.data.app_id);
      const statusTxt = res.data.reused_existing
        ? `기존 Entra 앱(${res.data.app_id})을 연결했습니다.`
        : `Entra 앱(${res.data.app_id}) 자동 생성 완료!`;
      if (preview) {
        preview.textContent = `✓ ${statusTxt} Teams 앱 Manifest JSON에도 새 ID가 자동 채워졌습니다. 아래 Teams 채널 링크를 붙여넣고 [저장 · 연결]을 누르세요.`;
      }
      toast(statusTxt);
    }));

    document.getElementById("slA1TeamsCopyManifestBtn")?.addEventListener("click", async () => {
      const m = latestA1Bidirectional?.teams?.manifest_json;
      if (!m) {
        toast("Teams Manifest 정보를 불러오는 중입니다.");
        return;
      }
      try {
        await navigator.clipboard.writeText(JSON.stringify(m, null, 2));
        toast("Microsoft Teams 앱 Manifest v1.17 JSON을 복사했습니다.");
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다.");
      }
    });

    function renderA1BidirectionalState(a1, opts) {
      if (!a1 || typeof a1 !== "object") return;
      latestA1Bidirectional = a1;
      renderA1TeamsState(a1);
      const sl = a1.slack || {};
      const activeProv = a1.active_provider === "slack" ? "slack" : "teams";
      const preferredTab = opts && (opts.preferredTab === "teams" || opts.preferredTab === "slack")
        ? opts.preferredTab
        : null;
      if (preferredTab) {
        setA1ProviderTab(preferredTab, true);
      } else if (a1ProviderTabChosenByUser) {
        setA1ProviderTab(activeA1ProviderTab, false);
      } else {
        setA1ProviderTab("teams", false);
      }

      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slA1SlackBotState", sl.bot_token_configured ? (sl.bot_token_masked ? `✓ 감지됨 (${sl.bot_token_masked})` : "✓ 감지됨") : "미설정");
      setTxt("slA1SlackSignState", sl.signing_secret_configured ? "✓ 감지됨" : "미설정");
      setTxt("slA1SlackMapState", sl.principal_map_configured ? `✓ 감지됨 (${sl.principal_map_count || 1}명)` : "미설정");
      setTxt("slA1SlackAppTokState", sl.app_token_configured ? (sl.app_token_masked ? `✓ 감지됨 (${sl.app_token_masked})` : "✓ 감지됨") : "미설정 (1단계 남음)");
      setTxt("slA1SlackGatewayState", formatSlackGatewayState(sl));
      renderSlackChannelDisplay(document.getElementById("slA1SlackChannelState"), sl);

      const modeSel = document.getElementById("slA1SlackInboundMode");
      if (modeSel && sl.inbound_mode) modeSel.value = String(sl.inbound_mode);
      const appIdIn = document.getElementById("slA1SlackAppIdInput");
      if (appIdIn && !appIdIn.value.trim() && sl.app_id) appIdIn.value = String(sl.app_id);
      const chIn = document.getElementById("slA1SlackChannelInput");
      if (chIn && !chIn.value.trim() && sl.channel_id) chIn.value = String(sl.channel_id);
      const manLink = document.getElementById("slA1SlackManifestBtn");
      if (manLink && sl.manifest_create_url) manLink.setAttribute("href", String(sl.manifest_create_url));

      renderA1SlackNextStepCard(sl, sl.inbound_mode);
      syncSlackTwoModeUi(sl);

      const liveState = String(sl?.gateway_status?.live_connection_state || "");
      const hasConfigGap = Boolean(sl.app_id_mismatch)
        || (Array.isArray(sl.missing_required_scopes) && sl.missing_required_scopes.length > 0);
      const a1Badge = document.getElementById("slA1StateBadge");
      if (a1Badge && activeProv === "slack") {
        if (hasConfigGap) {
          setBadgeElement(a1Badge, "sre", "권한·앱 점검 필요");
        } else if (sl.a1_approval_ready && sl.a3_chat_ready) {
          if (liveState === "connected") {
            setBadgeElement(a1Badge, "live", "Slack 실시간 연결됨");
          } else if (liveState === "operator_offline") {
            setBadgeElement(a1Badge, "sre", "설정 완료 · operator-service 미기동");
          } else if (liveState === "socket_disconnected") {
            setBadgeElement(a1Badge, "sre", "Socket Mode 연결 대기");
          } else {
            setBadgeElement(a1Badge, "live", "Slack 승인 · 채팅 준비 완료");
          }
        } else if (sl.a1_approval_ready) {
          setBadgeElement(a1Badge, "sre", "마지막 1단계 · xapp 토큰 대기");
        } else if (sl.bot_token_configured) {
          setBadgeElement(a1Badge, "sre", "봇 연결됨 · 승인자 검증 필요");
        } else {
          setBadgeElement(a1Badge, "neutral", "Slack 미구성");
        }
      }
      if (sl.bot_token_configured && typeof loadSlackChannelsDropdown === "function") {
        loadSlackChannelsDropdown(sl.channel_id || "");
      }
      const fb = document.getElementById("slA1SlackFeedback");
      if (fb) {
        fb.classList.remove("sl-hint-err");
        if (liveState === "operator_offline" && sl.a1_approval_ready && sl.a3_chat_ready) {
          fb.textContent = "토큰·채널 설정은 완료되었지만 operator-service가 꺼져 있습니다. make rust-fullstack-up 실행 후 [경계 점검]을 누르세요.";
        } else if (liveState === "connected") {
          fb.textContent = "Slack Socket Mode가 실시간 연결되어 승인(A1)·채팅(A3)·운영 알림(A2·A4)을 바로 사용할 수 있습니다.";
        } else {
          fb.textContent = sl.a1_approval_ready && sl.a3_chat_ready
            ? "양방향 승인·채팅 준비가 완료되었습니다. 위 안내대로 Slack에서 바로 대화해 보세요."
            : "위 안내 카드의 현재 단계만 완료하면 됩니다. 수신 방식을 바꾸면 안내도 자동으로 바뀝니다.";
        }
      }
    }
    window.__fdaiRenderA1BidirectionalState = renderA1BidirectionalState;

    window.__fdaiSyncWebhookQuickConnectBanner = (count) => {
      const desc = document.getElementById("slSlackQuickConnectDesc");
      const fb = document.getElementById("slSlackOauthFeedback");
      const badge = document.getElementById("slSlackOauthReadyBadge");
      if (count > 0) {
        if (badge) setBadgeElement(badge, "live", `알림 채널 ${count}건 연결됨`);
        if (desc) desc.textContent = `이미 단방향 알림 채널 ${count}건이 연결되어 있습니다. 추가 채널이 필요할 때만 새 앱을 만들거나 웹훅을 등록하세요.`;
        if (fb) fb.textContent = "아래 목록에서 연결된 채널을 확인할 수 있습니다. 양방향 채팅·승인은 위쪽 '승인 · 채팅 양방향 채널' 카드에서 설정하세요.";
      }
    };

    callSettingsApi("/api/v4/settings/integrations/a1-channel", "GET").then((a1Res) => {
      if (a1Res?.ok && a1Res.data?.a1_bidirectional) renderA1BidirectionalState(a1Res.data.a1_bidirectional);
    });

    document.getElementById("slA1SlackManifestCopyBtn")?.addEventListener("click", async () => {
      const yaml = latestA1Bidirectional?.slack?.manifest_yaml || "";
      if (!yaml) {
        toast("양방향 Manifest YAML을 불러오는 중입니다. 잠시 후 다시 시도하세요.");
        return;
      }
      try {
        await navigator.clipboard.writeText(yaml);
        toast("Slack 양방향(A1 승인 · A3 채팅 · A2 알림) Manifest YAML을 복사했습니다.");
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다.");
      }
    });

    document.getElementById("slA1SlackEnvCopyBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const customSnippet = btn?.dataset?.customEnvSnippet || "";
      const chVal = (document.getElementById("slA1SlackChannelInput")?.value || latestA1Bidirectional?.slack?.channel_id || "C0XXXXXXXXX").trim();
      const snippet = customSnippet || [
        'FDAI_SLACK_BOT_TOKEN="xoxb-<your-bot-token>"',
        'FDAI_SLACK_SIGNING_SECRET="<your-signing-secret>"',
        'FDAI_SLACK_APP_TOKEN="xapp-<your-socket-mode-app-token>"',
        `FDAI_SLACK_APPROVAL_CHANNEL_ID="${chVal}"`,
        'FDAI_SLACK_PRINCIPAL_MAP_JSON=\'{"U0XXXXXXXXX":"<entra-oid-or-owner-id>"}\''
      ].join("\n");
      try {
        await navigator.clipboard.writeText(snippet);
        toast(customSnippet
          ? "지금 필요한 설정 줄만 복사했습니다 (.fdai/local-channel-edge.env 맨 아래에 붙여넣으세요)."
          : "Slack A1·A3 양방향 환경변수 템플릿을 복사했습니다 (.fdai/local-channel-edge.env 또는 Key Vault에 적용).");
      } catch (_e) {
        toast("클립보드 복사에 실패했습니다.");
      }
    });

    const a1SlackSaveBtn = document.getElementById("slA1SlackSaveBtn");
    a1SlackSaveBtn?.addEventListener("click", () => runWithSubmitLock(a1SlackSaveBtn, async () => {
      const mode = document.getElementById("slA1SlackInboundMode")?.value || "socket_mode";
      const chId = (document.getElementById("slA1SlackChannelInput")?.value || "").trim();
      const appId = (document.getElementById("slA1SlackAppIdInput")?.value || "").trim().toUpperCase();
      const fb = document.getElementById("slA1SlackFeedback");
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel", "PATCH", {
        provider: "slack",
        slack_inbound_mode: mode,
        slack_approval_channel_id: chId || undefined,
        slack_app_id: appId || undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || "Slack 앱 ID(A0...) 또는 채널 ID(C0...) 형식을 확인하세요.";
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = `Slack A1·A3 설정 저장 실패 (${res.status}): ${msg}`;
        }
        toast(`저장 실패: ${msg}`);
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = res.data?.persisted
          ? "Slack A1·A3 양방향 설정과 앱 직통 링크를 저장했습니다 (시크릿 미포함)."
          : "Slack A1·A3 설정 검증 통과 (읽기 전용 보호 모드 · 직통 링크 갱신됨).";
      }
      toast(res.data?.persisted ? "Slack A1·A3 양방향 설정 저장 완료" : "Slack A1·A3 설정 검증 통과");
    }));

    const a1DirectSaveBtn = document.getElementById("slA1SlackDirectSaveBtn");
    a1DirectSaveBtn?.addEventListener("click", () => runWithSubmitLock(a1DirectSaveBtn, async () => {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const botIn = document.getElementById("slA1SlackBotTokenInput");
      const signIn = document.getElementById("slA1SlackSigningSecretInput");
      const appIdIn = document.getElementById("slA1SlackAppIdInput");
      const fb = document.getElementById("slA1SlackDirectTokenFeedback");

      const appToken = cleanPastedSlackSecret(appIn?.value || "", "FDAI_SLACK_APP_TOKEN");
      const botToken = cleanPastedSlackSecret(botIn?.value || "", "FDAI_SLACK_BOT_TOKEN");
      const signingSecret = cleanPastedSlackSecret(signIn?.value || "", "FDAI_SLACK_SIGNING_SECRET");
      const slackAppId = (appIdIn?.value || "").trim().toUpperCase();

      if (!appToken && !botToken && !signingSecret) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = "저장할 xapp- 실시간 수신 토큰(또는 Bot Token / Signing Secret)을 먼저 붙여넣으세요.";
        }
        appIn?.focus();
        return;
      }
      if (!isLiveMode()) {
        if (appIn) appIn.value = "";
        if (botIn) botIn.value = "";
        if (signIn) signIn.value = "";
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = "Sample 모드: 토큰 저장 시뮬레이션 완료 (입력란 즉시 삭제 · 실제 파일 미기록).";
        }
        toast("Sample 모드: Slack 토큰 적용 시뮬레이션 완료");
        return;
      }

      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/slack-tokens", "POST", {
        app_token: appToken || undefined,
        bot_token: botToken || undefined,
        signing_secret: signingSecret || undefined,
        slack_app_id: (!appToken && slackAppId) ? slackAppId : undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || (res.status === 403
          ? "쓰기 보호 모드입니다. FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1로 기동된 콘솔에서 저장할 수 있습니다."
          : "토큰 형식(xapp- / xoxb- / Signing Secret)을 확인하세요.");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = `토큰 적용 실패 (${res.status || "연결 오류"}): ${msg}`;
        }
        toast(`토큰 적용 실패: ${msg}`);
        return;
      }

      // Immediately clear all password inputs, restore hidden type, and collapse rotation form
      if (appIn) appIn.value = "";
      if (botIn) botIn.value = "";
      if (signIn) signIn.value = "";
      resetAppTokenInputVisibility();
      updateSlackAppTokenLiveHint();
      slackRotateFormExpanded = false;

      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const maskedNote = res.data?.app_token_masked
        ? ` (${res.data.app_token_masked})`
        : (res.data?.bot_token_masked ? ` (${res.data.bot_token_masked})` : "");
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = `로컬 보안 파일(.fdai/local-channel-edge.env, 0600)에 저장되었습니다${maskedNote}. operator-service가 5초 내 자동 감지해 Socket Mode를 연결합니다.`;
      }
      window.fdaiAnnounce?.("Slack 토큰이 로컬 보안 파일에 저장되었으며 입력란에서 즉시 삭제되었습니다.");
      toast("Slack 토큰 저장 · 즉시 적용 완료 (입력란 평문 삭제됨)");
    }));

    let slackChannelsLoadedForKey = "";
    async function loadSlackChannelsDropdown(selectedChannelId, forceReload) {
      const sel = document.getElementById("slA1SlackChannelSelect");
      const fb = document.getElementById("slA1SlackChannelSelectFeedback");
      if (!sel || !isLiveMode()) return;
      const cacheKey = String(selectedChannelId || "");
      if (!forceReload && slackChannelsLoadedForKey && slackChannelsLoadedForKey === cacheKey && sel.options.length > 1) {
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/slack-channels", "GET");
      if (!res.ok || !res.data?.ok) {
        const missingScope = Boolean(res.data?.missing_scope);
        const opt = document.createElement("option");
        opt.value = selectedChannelId || "";
        opt.textContent = missingScope
          ? "채널 목록 권한(channels:read) 없음 · 아래 ID 직접 입력 사용"
          : (selectedChannelId ? `현재 지정 채널: ${selectedChannelId}` : "Bot Token 저장 후 채널 목록을 불러옵니다");
        sel.replaceChildren(opt);
        if (fb) {
          fb.textContent = missingScope
            ? "channels:read / groups:read 권한을 추가하고 재설치하면 드롭다운에서 채널을 바로 선택할 수 있습니다."
            : "";
        }
        return;
      }
      const list = Array.isArray(res.data.channels) ? res.data.channels : [];
      const frag = document.createDocumentFragment();
      if (list.length === 0) {
        const emptyOpt = document.createElement("option");
        emptyOpt.value = selectedChannelId || "";
        emptyOpt.textContent = "조회된 채널이 없습니다";
        frag.appendChild(emptyOpt);
      } else {
        list.forEach((ch) => {
          const opt = document.createElement("option");
          opt.value = String(ch.id || "");
          const prefix = ch.is_private ? "🔒 #" : "#";
          const memberTag = ch.is_member ? " · 봇 참여 중" : (ch.is_private ? " · 비공개(수동 초대)" : " · 자동 초대 가능");
          opt.textContent = `${prefix}${String(ch.name || ch.id)} (${ch.id})${memberTag}`;
          if (selectedChannelId && opt.value === selectedChannelId) opt.selected = true;
          frag.appendChild(opt);
        });
      }
      sel.replaceChildren(frag);
      slackChannelsLoadedForKey = cacheKey;
      if (fb) {
        fb.textContent = `워크스페이스 채널 ${list.length}건을 불러왔습니다. 선택 후 [채널 연결 · 봇 자동 초대]를 누르세요.`;
      }
    }

    document.getElementById("slA1SlackChannelRefreshBtn")?.addEventListener("click", () => {
      loadSlackChannelsDropdown(latestA1Bidirectional?.slack?.channel_id || "", true);
    });

    const chApplyBtn = document.getElementById("slA1SlackChannelApplyBtn");
    chApplyBtn?.addEventListener("click", () => runWithSubmitLock(chApplyBtn, async () => {
      const sel = document.getElementById("slA1SlackChannelSelect");
      const fb = document.getElementById("slA1SlackChannelSelectFeedback");
      const cid = (sel?.value || "").trim();
      if (!cid) {
        toast("연결할 Slack 채널을 먼저 선택하세요.");
        return;
      }
      if (!isLiveMode()) {
        toast(`Sample 모드: 채널(${cid}) 연결 및 봇 자동 초대를 시뮬레이션했습니다.`);
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/slack-channel-select", "POST", {
        channel_id: cid,
        auto_join: true
      });
      if (!res.ok) {
        const msg = res.data?.message || "채널 저장에 실패했습니다.";
        if (fb) fb.textContent = `채널 연결 실패: ${msg}`;
        toast(`채널 연결 실패: ${msg}`);
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const joinMsg = res.data?.auto_joined
        ? "봇이 채널에 자동 초대되었습니다."
        : (res.data?.join_status === "missing_scope"
          ? "채널은 저장되었습니다 (자동 초대는 channels:join 권한 필요 · Slack에서 /invite @봇이름 가능)."
          : "채널이 저장되었습니다.");
      if (fb) fb.textContent = joinMsg;
      toast(`채널 연결 완료: ${joinMsg}`);
      loadSlackChannelsDropdown(cid, true);
    }));

    const autoMapBtn = document.getElementById("slA1SlackAutoMapSelfBtn");
    autoMapBtn?.addEventListener("click", () => runWithSubmitLock(autoMapBtn, async () => {
      const emailIn = document.getElementById("slA1SlackSelfEmailInput");
      const fb = document.getElementById("slA1SlackAutoMapFeedback");
      const email = (emailIn?.value || "").trim();
      if (!email || !email.includes("@")) {
        if (fb) fb.textContent = "Slack 프로필에 등록된 이메일 주소를 먼저 입력하세요.";
        emailIn?.focus();
        return;
      }
      if (!isLiveMode()) {
        toast("Sample 모드: 이메일 기반 Slack 승인자 자동 매핑을 시뮬레이션했습니다.");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/slack-auto-map-self", "POST", {
        email
      });
      if (!res.ok) {
        const msg = res.data?.message || "Slack 사용자 이메일 조회에 실패했습니다.";
        if (fb) fb.textContent = `자동 매핑 실패: ${msg}`;
        toast(`자동 매핑 실패: ${msg}`);
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const uid = res.data?.slack_user_id || "";
      if (fb) fb.textContent = `승인자 매핑 완료: Slack 계정(${uid})이 승인자 목록에 자동 등록되었습니다.`;
      toast(`내 Slack 계정(${uid}) 자동 매핑 완료`);
    }));

    document.getElementById("slA1SlackQuickFixTokenBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(2);
      slackRotateFormExpanded = true;
      if (latestA1Bidirectional?.slack) {
        syncSlackTwoModeUi(latestA1Bidirectional.slack);
        syncSlackTokenProgressiveDisclosure(latestA1Bidirectional.slack);
      } else {
        const formBody = document.getElementById("slA1SlackTokenFormBody");
        if (formBody) formBody.hidden = false;
      }
      const botIn = document.getElementById("slA1SlackBotTokenInput") || document.getElementById("slA1SlackAppTokenInput");
      botIn?.scrollIntoView({ behavior: "smooth", block: "center" });
      window.setTimeout(() => botIn?.focus(), 220);
    });

    const sendTestBtnEl = document.getElementById("slA1SlackSendTestBtn");
    sendTestBtnEl?.addEventListener("click", () => runWithSubmitLock(sendTestBtnEl, async () => {
      if (!isLiveMode()) {
        toast("Sample 모드: Slack 채널 테스트 메시지 발송을 시뮬레이션했습니다.");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/a1-channel/slack-send-test", "POST", {
        channel_id: latestA1Bidirectional?.slack?.channel_id || undefined
      });
      if (!res.ok || !res.data?.ok) {
        const msg = res.data?.message || res.data?.error || "테스트 메시지 발송에 실패했습니다.";
        toast(`Slack 테스트 발송 실패: ${msg}`);
        return;
      }
      const ch = latestA1Bidirectional?.slack?.channel_name
        ? `#${String(latestA1Bidirectional.slack.channel_name).replace(/^#+/, "")}`
        : (res.data?.channel_id || "Slack 채널");
      const okMsg = `${ch}에 테스트 메시지를 발송했습니다. Slack에서 도착 여부를 확인하세요.`;
      window.fdaiAnnounce?.(okMsg);
      toast(okMsg);
    }));

    const a1SlackTestBtn = document.getElementById("slA1SlackTestBtn");
    a1SlackTestBtn?.addEventListener("click", () => runWithSubmitLock(a1SlackTestBtn, async () => {
      if (!isLiveMode()) {
        toast("Sample 모드: Slack A1/A3 양방향 경계 점검 완료 (실제 외부 전송 없음)");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/test", "POST", {
        channel: "Slack A1 Approval & A3 Chat",
        boundary: "a1_approval_callback"
      });
      if (!res.ok) {
        toast(`Slack A1/A3 경계 점검 실패 (${res.status || "연결 오류"})`);
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const sl = res.data?.a1_bidirectional?.slack || {};
      const missReq = Array.isArray(sl.missing_required_scopes) ? sl.missing_required_scopes : [];
      const hasMismatch = Boolean(sl.app_id_mismatch);
      if (res.data?.delivery_status === "config_mismatch" || hasMismatch || missReq.length > 0) {
        const reasons = [];
        if (hasMismatch) reasons.push(`앱 ID 불일치(${sl.xapp_embedded_app_id || "?"} ≠ ${sl.app_id || "?"})`);
        if (missReq.length > 0) reasons.push(`필수 권한 누락(${missReq.join(", ")})`);
        const warnMsg = `조치 필요: ${reasons.join(" · ")} · [1. Slack 앱 생성 열기] 후 [2. 토큰 붙여넣기 열기]로 저장하세요.`;
        window.fdaiAnnounce?.(warnMsg);
        toast(warnMsg);
        return;
      }
      const gwState = String(res.data?.gateway_status?.live_connection_state || res.data?.delivery_status || "");
      const detail = gwState === "connected" || res.data?.delivery_status === "verified_boundary"
        ? "Socket Mode 실시간 연결 및 권한 정상"
        : (gwState === "operator_offline"
          ? "설정 유효 · operator-service 미기동"
          : (gwState === "socket_disconnected"
            ? "operator-service 실행 중 · Socket Mode 연결 대기"
            : "서명·권한 경계 확인 완료 (원격 콜백 미측정)"));
      const msg = `Slack 협업 채널 점검 완료 (${detail})`;
      window.fdaiAnnounce?.(msg);
      toast(msg);
    }));

    // Wave 1: Ensure every truncated/clipped cell, card value, or drawer field carries data-ut-tip="<full text>"
    function ensureSettingsEllipsisTip(target) {
      if (!(target instanceof Element)) return;
      const el = target.closest(
        ".sl-settings-wrap td, .sl-settings-wrap .sl-url-code, .sl-settings-wrap .sl-header-live-chip, .sl-settings-wrap .insp-kv strong, .sl-settings-wrap .wb-item-sub, .sl-settings-wrap .cell-mono, #fdaiFloatDrawer .drawer-kv-cell dd, #fdaiFloatDrawer .drawer-tech-row code, #fdaiDrawerPanel .drawer-facts dd"
      );
      if (!el || el.hasAttribute("data-ut-tip") || el.hasAttribute("data-ut-title")) return;
      const full = (el.textContent || "").replace(/\s+/g, " ").trim();
      if (!full || full.length < 4) return;
      const clipped = el.scrollWidth > el.clientWidth + 1;
      const longKeyOrUrl = el.classList.contains("sl-url-code")
        || el.classList.contains("sl-header-live-chip")
        || (el.classList.contains("cell-mono") && full.length >= 20)
        || full.includes("…");
      if (clipped || longKeyOrUrl) {
        el.setAttribute("data-ut-tip", full);
      }
    }
    document.addEventListener("mouseover", (ev) => ensureSettingsEllipsisTip(ev.target), true);
    document.addEventListener("focusin", (ev) => ensureSettingsEllipsisTip(ev.target), true);
