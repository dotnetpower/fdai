    async function hydrateIamPanel() {
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v1/settings/iam", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIamUnmeasured(res.data?.reason || "IAM 데이터 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const dbDegraded = Boolean(res.data.db_degraded)
        || (res.data.db_connected === false && res.data.source === "operator-service");
      const badge = document.getElementById("slIamBadge");
      const auditCountFmt = Number(d.audit_log_total ?? 0).toLocaleString("ko-KR");
      if (dbDegraded) {
        setBadgeElement(
          badge,
          "sec",
          "권한 저장소(PostgreSQL) 미연결 · 대기 요청 미수집"
        );
      } else {
        setBadgeElement(
          badge,
          "live",
          `운영 데이터 연결 · 감사 기록 ${auditCountFmt}건 · 자가 승인 차단`
        );
      }
      const sessionPrincipals = Array.isArray(d.session_principals) ? d.session_principals : [];
      const managedUsers = Array.isArray(d.managed_users) ? d.managed_users : [];
      const actors = Array.isArray(d.observed_actors) ? d.observed_actors : [];
      const pendingReqs = Array.isArray(d.pending_requests) ? d.pending_requests : [];
      const recDecisions = Array.isArray(d.recorded_decisions) ? d.recorded_decisions : [];
      // The server leaves out records about other people unless the viewer is an Owner.
      const ownerOnly = d.owner_only_hidden === true;
      const ownerOnlyLabel = "소유자만 볼 수 있음";
      const pantheonStewards = Array.isArray(d.pantheon_stewards) ? d.pantheon_stewards : [];
      const availScopes = Array.isArray(d.available_scopes) ? d.available_scopes : [];
      if (availScopes.length > 0) {
        const populateScopeSelect = (selId) => {
          const sel = document.getElementById(selId);
          if (!sel || sel.tagName !== "SELECT") return;
          const prev = sel.value || "subscription";
          const opts = availScopes.map((sc) => ({
            value: String(sc.value || "subscription"),
            label: String(sc.label || sc.value || "subscription")
          }));
          opts.push({ value: "__custom__", label: "직접 지정 (리소스 그룹명)..." });
          replaceSelectOptions(sel, opts, opts.some((o) => o.value === prev) ? prev : "subscription");
        };
        populateScopeSelect("slIamUserScope");
        populateScopeSelect("slIamReqScope");
      }
      const humanLabel = d.human_access_enabled == null ? "미확인" : (d.human_access_enabled ? "활성" : "비활성");

      const isUuidLike = (v) => /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(v || "").trim());
      const shortSubjectId = (raw) => {
        const s = String(raw || "").trim();
        if (!s) return "-";
        if (isUuidLike(s)) return `${s.slice(0, 8)}…${s.slice(-4)}`;
        return slHumanize.actor(s);
      };
      const humanizeRequestReason = (raw) => {
        const s = String(raw || "").trim();
        if (!s) return "요청 사유가 입력되지 않았습니다.";
        if (s === "Self-service Reader access request submitted from Console sign-in gate.") {
          return "콘솔 로그인 화면에서 자가 제출된 조회자(Reader) 접근 권한 요청입니다.";
        }
        return s;
      };

      const resolveSelfTopRole = (principal) => {
        if (!principal || typeof principal !== "object") return "Operator";
        if (typeof principal.role === "string" && principal.role.trim()) {
          return principal.role.trim();
        }
        const roles = Array.isArray(principal.roles) ? principal.roles : [];
        const order = ["Owner", "Approver", "Contributor", "Reader"];
        for (const candidate of order) {
          if (roles.some((r) => String(r || "").trim().toLowerCase() === candidate.toLowerCase())) {
            return candidate;
          }
        }
        return roles[0] ? String(roles[0]).trim() : "Operator";
      };

      // Update top IAM self & summary strip
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      currentIamActorId = d.self?.principal?.subject_id
        ? String(d.self.principal.subject_id).trim()
        : "console-v1-operator";
      const selfPrincipalRaw = d.self?.principal?.username
        || d.self?.principal?.display_name
        || d.self?.principal?.subject_id
        || "";
      const selfTopRole = resolveSelfTopRole(d.self?.principal);
      const selfPrincipal = selfPrincipalRaw
        ? `${shortSubjectId(selfPrincipalRaw)} (${slHumanize.role(selfTopRole)})`
        : (res.data.db_writes_allowed === false ? "로컬 관리자 (읽기 전용 보호)" : "로컬 관리자 (저장 가능)");
      const selfEl = document.getElementById("slIamSelfPrincipal");
      if (selfEl) {
        selfEl.textContent = selfPrincipal;
        const titleParts = [];
        if (d.self?.principal?.username) titleParts.push(String(d.self.principal.username));
        if (d.self?.principal?.subject_id && d.self.principal.subject_id !== d.self.principal.username) {
          titleParts.push(`OID: ${d.self.principal.subject_id}`);
        }
        if (d.self?.principal?.subscription_name) {
          titleParts.push(`구독: ${d.self.principal.subscription_name}`);
        }
        if (titleParts.length > 0) selfEl.title = titleParts.join(" · ");
      }
      setTxt("slIamHumanAccess", humanLabel);
      setTxt(
        "slIamManagedCount",
        dbDegraded
          ? "미수집 (저장소 미연결)"
          : ownerOnly ? ownerOnlyLabel : (sessionPrincipals.length > 0
            ? `접속 ${sessionPrincipals.length} · 등록 ${managedUsers.length} · 관측 ${actors.length}`
            : `등록 ${managedUsers.length} · 관측 ${actors.length}`)
      );
      setTxt(
        "slIamPendingSummary",
        dbDegraded ? "미수집" : ownerOnly ? ownerOnlyLabel : `대기 ${pendingReqs.length}건`
      );
      setTxt(
        "slIamAuditTotal",
        dbDegraded ? "미수집" : `${auditCountFmt}건`
      );

      const reqTabBadge = document.getElementById("slIamReqTabCount");
      if (reqTabBadge) {
        if (dbDegraded) {
          reqTabBadge.textContent = "!";
          reqTabBadge.classList.add("is-warn");
          reqTabBadge.hidden = false;
        } else if (pendingReqs.length > 0) {
          reqTabBadge.textContent = String(pendingReqs.length);
          reqTabBadge.classList.remove("is-warn");
          reqTabBadge.hidden = false;
        } else {
          reqTabBadge.textContent = "0";
          reqTabBadge.classList.remove("is-warn");
          reqTabBadge.hidden = true;
        }
      }

      const titleEl = document.getElementById("slIamUsersTitle");
      if (titleEl) {
        titleEl.textContent = ownerOnly
          ? "사용자 · 관측 주체 디렉터리"
          : sessionPrincipals.length > 0
          ? `사용자 · 관측 주체 디렉터리 (접속 ${sessionPrincipals.length}명 · 등록 ${managedUsers.length}명 · 관측 ${actors.length}개 · 담당자 접근 ${humanLabel})`
          : `사용자 · 관측 주체 디렉터리 (등록 ${managedUsers.length}명 · 관측 ${actors.length}개 · 담당자 접근 ${humanLabel})`;
      }
      const col3 = document.getElementById("slIamUserTableHeadCol3");
      if (col3) col3.textContent = "범위 · 감사 활동";

      const tbody = document.getElementById("slIamUserTbody") || document.querySelector("#slIamUserTable tbody");
      if (tbody) {
        if (sessionPrincipals.length > 0 || managedUsers.length > 0 || actors.length > 0) {
          const frag = document.createDocumentFragment();
          // 0. Active verified signed-in administrator / session principal (Azure CLI or Entra ID)
          sessionPrincipals.forEach((sp) => {
            const usr = String(sp.username || sp.subject_id || "admin");
            const subId = String(sp.subject_id || usr);
            const dispName = String(sp.display_name || usr);
            const role = resolveSelfTopRole(sp);
            const roleKo = slHumanize.role(role);
            const authSrc = String(sp.auth_source || "entra-id");
            const sourceLabel = authSrc === "azure-cli" ? "현재 접속 (Azure CLI)" : "현재 접속 (Entra ID)";
            const scopeText = sp.subscription_name
              ? `구독 전체 · ${sp.subscription_name}`
              : (authSrc === "azure-cli" ? "구독 전체 · Azure CLI 세션" : "구독 전체 · Entra ID 세션");
            const itemId = `session:${subId}`;
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-iam-session", "1");
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-fdai-nav-row", "1");
            tr.tabIndex = 0;

            const tdUser = document.createElement("td");
            tdUser.className = "cell-strong";
            tdUser.textContent = dispName && dispName.toLowerCase() !== usr.toLowerCase()
              ? `${dispName} (${usr})`
              : usr;
            if (subId !== usr) tdUser.title = `OID: ${subId}`;
            const tdRole = document.createElement("td");
            tdRole.className = "cell-muted";
            tdRole.textContent = `${roleKo} (${role})`;
            const tdScope = document.createElement("td");
            tdScope.className = "cell-muted";
            tdScope.textContent = scopeText;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-live";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode(sourceLabel));
            tdSt.appendChild(stBadge);
            const tdAct = document.createElement("td");
            const actWrap = document.createElement("div");
            actWrap.className = "sl-iam-row-actions";
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", usr);
            actBtn.setAttribute("data-iam-quick-name", dispName);
            actBtn.setAttribute("data-iam-quick-kind", "user");
            actBtn.setAttribute("data-iam-quick-role", role);
            actBtn.textContent = "역할 등록";
            actWrap.append(actBtn);
            tdAct.appendChild(actWrap);
            tr.append(tdUser, tdRole, tdScope, tdSt, tdAct);
            frag.appendChild(tr);

            slItemRegistry.set(itemId, {
              itemId,
              title: usr,
              subtitle: `사용자 · 권한 (IAM) · ${sourceLabel}`,
              badgeText: `${roleKo} (${role})`,
              badgeTone: role === "Owner" ? "human" : "live",
              body: `현재 콘솔에 로그인된 관리자 주체입니다. 필요 시 '역할 등록'으로 권한 저장소(state_kv)에 영구 역할 레코드를 등록할 수 있습니다.`,
              facts: [
                ["계정 · 식별자", subId !== usr ? `${usr} (${shortSubjectId(subId)})` : usr],
                ["인증 출처 · 범위", `${sourceLabel} · ${scopeText}`],
                ["권한 분리 경계", "승인자 ≠ 실행자 · 자가 승인 차단 · 본인 소유자 회수 차단"]
              ],
              techFacts: sp.tenant_id ? [["Tenant ID", String(sp.tenant_id)]] : [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", usr), label: "운영 이력 보기 →" },
                { href: "/settings/scope", label: "관제 범위 설정 →" }
              ]
            });
          });
          // 1. Console-assigned users & Entra groups first
          managedUsers.forEach((u) => {
            const subId = String(u.subject_id || "user");
            const dispName = String(u.display_name || subId);
            const role = String(u.role || "Reader");
            const roleKo = slHumanize.role(role);
            const kindLabel = u.principal_kind === "group" ? "Entra 그룹" : "등록 사용자";
            const scopeKo = slHumanize.scopeLabel(u.scope || "subscription");
            const itemId = `user:${subId}`;
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-fdai-nav-row", "1");
            tr.tabIndex = 0;

            const tdUser = document.createElement("td");
            tdUser.className = "cell-strong";
            tdUser.textContent = dispName !== subId ? `${dispName} (${subId})` : subId;
            const tdRole = document.createElement("td");
            tdRole.className = "cell-muted";
            tdRole.textContent = `${roleKo} (${role})`;
            const tdScope = document.createElement("td");
            tdScope.className = "cell-muted";
            tdScope.textContent = `범위: ${scopeKo}`;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-live";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode(kindLabel));
            tdSt.appendChild(stBadge);
            const tdAct = document.createElement("td");
            const actWrap = document.createElement("div");
            actWrap.className = "sl-iam-row-actions";
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", subId);
            actBtn.setAttribute("data-iam-quick-name", dispName);
            actBtn.setAttribute("data-iam-quick-kind", u.principal_kind === "group" ? "group" : "user");
            actBtn.setAttribute("data-iam-quick-role", role);
            actBtn.textContent = "역할 변경";
            const revBtn = document.createElement("button");
            revBtn.type = "button";
            revBtn.className = "cs-btn cs-btn-sm sl-iam-row-act sl-iam-row-revoke";
            revBtn.setAttribute("data-iam-revoke-user", subId);
            revBtn.setAttribute("data-iam-revoke-name", dispName);
            revBtn.setAttribute("data-iam-revoke-role", role);
            revBtn.textContent = "회수";
            actWrap.append(actBtn, revBtn);
            tdAct.appendChild(actWrap);
            tr.append(tdUser, tdRole, tdScope, tdSt, tdAct);
            frag.appendChild(tr);

            slItemRegistry.set(itemId, {
              itemId,
              title: dispName,
              subtitle: `사용자 · 권한 (IAM) · ${kindLabel}`,
              badgeText: `${roleKo} (${role})`,
              badgeTone: role === "Owner" ? "human" : "live",
              body: u.justification ? `배정 사유: ${u.justification}` : `${dispName} 주체에 ${roleKo}(${role}) 역할이 배정되었습니다.`,
              facts: [
                ["대상 범위", scopeKo],
                ["할당자 · 갱신 시각", `${u.assigned_by || "관리자"} · ${slHumanize.ts(u.updated_at)}`]
              ],
              techFacts: [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", subId), label: "운영 이력 보기 →" },
                { href: "/settings/scope", label: "관제 범위 설정 →" }
              ]
            });
          });
          // 2. Audit-observed runtime & system actors
          actors.slice(0, 12).forEach((a) => {
            const rawActor = String(a.actor || "system");
            const actorKo = slHumanize.actor(rawActor);
            const role = String(a.role || "Operator");
            const roleKo = slHumanize.role(role);
            const itemId = `actor:${rawActor}`;
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-fdai-nav-row", "1");
            tr.tabIndex = 0;
            const tdActor = document.createElement("td");
            tdActor.className = "cell-strong";
            tdActor.textContent = actorKo;
            const tdRole = document.createElement("td");
            tdRole.className = "cell-muted";
            tdRole.textContent = roleKo;
            const tdEv = document.createElement("td");
            tdEv.className = "cell-muted";
            tdEv.textContent = `감사 ${Number(a.events ?? 0).toLocaleString("ko-KR")}건`;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-neutral";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode("감사 관측"));
            tdSt.appendChild(stBadge);
            const tdAct = document.createElement("td");
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", rawActor);
            actBtn.setAttribute("data-iam-quick-name", actorKo);
            actBtn.setAttribute("data-iam-quick-kind", "user");
            actBtn.setAttribute("data-iam-quick-role", role === "Owner" ? "Owner" : "Approver");
            actBtn.textContent = "역할 부여";
            tdAct.appendChild(actBtn);
            tr.append(tdActor, tdRole, tdEv, tdSt, tdAct);
            frag.appendChild(tr);

            const lastSeenKo = a.last_seen ? slHumanize.ts(a.last_seen) : "활동 기록 대기";
            slItemRegistry.set(itemId, {
              itemId,
              title: actorKo,
              subtitle: `사용자 · 권한 (IAM) · ${roleKo}`,
              badgeText: "운영 이력 관측됨",
              badgeTone: "live",
              body: `최근 운영 이력에서 ${Number(a.events ?? 0).toLocaleString()}건의 이벤트가 관측된 주체입니다.`,
              facts: [
                ["역할 · 관측 건수", `${roleKo} (${role}) · ${Number(a.events ?? 0).toLocaleString()}건`],
                ["최근 활동 시각", lastSeenKo],
                ["권한 분리 경계", "승인자 ≠ 실행자 · 자가 승인 차단"]
              ],
              techFacts: [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", rawActor), label: "운영 이력 보기 →" }
              ]
            });
          });
          tbody.replaceChildren(frag);
        } else {
          tbody.replaceChildren(createEmptyTableRow(5, dbDegraded ? "권한 저장소(PostgreSQL)에 연결할 수 없어 사용자 목록을 조회하지 못했습니다." : "등록된 사용자 또는 감사 관측 주체가 없습니다. 우측 상단 '+ 역할 할당' 버튼으로 첫 사용자를 배정하세요."));
        }
        applyIamRoleFilter();
      }

      // 3. Render 15-Pantheon stewardship assignments table
      const stBody = document.getElementById("slIamStewardTbody");
      if (stBody && pantheonStewards.length > 0) {
        let covered = 0, singlePt = 0, unassigned = 0;
        const frag = document.createDocumentFragment();
        const fmtDutyCell = (dutyObj) => {
          if (!dutyObj || !dutyObj.assignee_id) return "미배정";
          const id = String(dutyObj.assignee_id);
          const nm = String(dutyObj.assignee_name || id);
          return nm !== id ? `${nm} (${id})` : id;
        };
        pantheonStewards.forEach((st) => {
          const ag = String(st.agent || "Odin");
          const cov = String(st.coverage_status || "unassigned");
          if (cov === "covered") covered += 1;
          else if (cov === "single-point") singlePt += 1;
          else unassigned += 1;
          const itemId = `steward:${ag}`;
          const tr = document.createElement("tr");
          tr.className = "sl-selectable";
          tr.setAttribute("data-sl-item-id", itemId);
          tr.setAttribute("data-fdai-nav-row", "1");
          tr.tabIndex = 0;
          const tdAg = document.createElement("td");
          tdAg.className = "cell-strong";
          tdAg.textContent = ag;
          const tdP = document.createElement("td");
          tdP.className = st.primary ? "" : "cell-muted";
          tdP.textContent = fmtDutyCell(st.primary);
          const tdB = document.createElement("td");
          tdB.className = st.backup ? "" : "cell-muted";
          tdB.textContent = fmtDutyCell(st.backup);
          const tdE = document.createElement("td");
          tdE.className = st.escalation ? "" : "cell-muted";
          tdE.textContent = fmtDutyCell(st.escalation);
          const tdCov = document.createElement("td");
          const covBadge = document.createElement("span");
          const tone = cov === "covered" ? "live" : (cov === "single-point" ? "sre" : "neutral");
          const lbl = cov === "covered" ? "충분" : (cov === "single-point" ? "단일 담당" : "미배정");
          covBadge.className = `cs-status-inline tone-${tone}`;
          const dot = document.createElement("span");
          dot.className = "cs-dot";
          covBadge.append(dot, document.createTextNode(lbl));
          tdCov.appendChild(covBadge);
          const tdAct = document.createElement("td");
          const actWrap = document.createElement("div");
          actWrap.className = "sl-iam-row-actions";
          const actBtn = document.createElement("button");
          actBtn.type = "button";
          actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
          actBtn.setAttribute("data-iam-quick-assign-steward", ag);
          actBtn.textContent = "배정";
          actWrap.appendChild(actBtn);
          const revDuty = st.primary?.source === "console-assignment"
            ? "primary"
            : (st.backup?.source === "console-assignment"
              ? "backup"
              : (st.escalation?.source === "console-assignment" ? "escalation" : ""));
          if (revDuty) {
            const revBtn = document.createElement("button");
            revBtn.type = "button";
            revBtn.className = "cs-btn cs-btn-sm sl-iam-row-act sl-iam-row-revoke";
            revBtn.setAttribute("data-iam-revoke-steward", ag);
            revBtn.setAttribute("data-iam-revoke-duty", revDuty);
            revBtn.textContent = "해제";
            actWrap.appendChild(revBtn);
          }
          tdAct.appendChild(actWrap);
          tr.append(tdAg, tdP, tdB, tdE, tdCov, tdAct);
          frag.appendChild(tr);

          const missingRoles = [];
          if (!st.primary?.assignee_id) missingRoles.push("주 담당");
          if (!st.backup?.assignee_id) missingRoles.push("예비 담당");
          slItemRegistry.set(itemId, {
            itemId,
            title: `${ag} 에이전트 담당자`,
            subtitle: "사용자 · 권한 (IAM) · 15-판테온",
            badgeText: lbl,
            badgeTone: tone,
            body: `${ag} 에이전트의 장애 알림·에스컬레이션 담당 체계입니다.`,
            facts: [
              ["주 담당 / 예비 담당", `${st.primary?.assignee_id ? fmtDutyCell(st.primary) : "미배정"} / ${st.backup?.assignee_id ? fmtDutyCell(st.backup) : "미배정"}`],
              ["에스컬레이션", st.escalation?.assignee_id ? fmtDutyCell(st.escalation) : "미배정 (기본 Owner 적용)"],
              ["보완 필요 항목", missingRoles.length ? `${missingRoles.join(" · ")} 미지정 (상단 배정 폼에서 지정)` : "이중 담당 충족"]
            ],
            techFacts: [],
            footerLinks: [
              { href: buildCrossPanelUrl("handover", ag), label: "인수인계 · 담당자 현황 →" },
              { href: buildCrossPanelUrl("audit", ag), label: "운영 이력 보기 →" }
            ]
          });
        });
        stBody.replaceChildren(frag);
        setTxt("slIamStewardCoverageSummary", `충분 ${covered} · 단일 ${singlePt} · 미배정 ${unassigned}`);
      }
      if (d.assignment_readiness) {
        const rd = d.assignment_readiness;
        setTxt("slIamStewardReadiness", `모드: ${rd.mode || "shadow"} · 리비전 #${rd.revision ?? "-"} · 케이스 ${rd.cases_total ?? 0}건`);
      }

      const inboxTitle = document.getElementById("slIamInboxTitle");
      if (inboxTitle) {
        inboxTitle.textContent = "승인 대기 권한 요청";
      }
      setBadgeElement(
        document.getElementById("slIamPendingCount"),
        dbDegraded ? "sec" : (pendingReqs.length > 0 ? "human" : "neutral"),
        dbDegraded ? "저장소 미연결 · 미수집" : ownerOnly ? ownerOnlyLabel : `대기 ${pendingReqs.length}건`
      );
      const inboxList = document.getElementById("slIamInboxList");
      if (inboxList) {
        const frag = document.createDocumentFragment();
        if (dbDegraded) {
          const warn = document.createElement("div");
          warn.className = "sl-iam-db-degraded";
          warn.setAttribute("role", "alert");
          const wHead = document.createElement("div");
          wHead.className = "sl-iam-db-degraded-head";
          const wTitle = document.createElement("strong");
          wTitle.className = "sl-iam-db-degraded-title";
          wTitle.textContent = "권한 요청 저장소(PostgreSQL)에 연결할 수 없습니다";
          const wBadge = document.createElement("span");
          wBadge.className = "cs-status-inline tone-sec";
          const wDot = document.createElement("span");
          wDot.className = "cs-dot";
          wBadge.append(wDot, document.createTextNode("미수집 · DB 확인 필요"));
          wHead.append(wTitle, wBadge);
          const wBody = document.createElement("p");
          wBody.className = "sl-iam-db-degraded-body";
          wBody.textContent = "권한 요청과 승인 이력을 보관하는 PostgreSQL 응답이 실패하여 대기 요청을 불러오지 못했습니다. 실제 요청이 0건인 것이 아니므로 시스템 상태 진단에서 DB 연결 상태를 확인한 뒤 다시 조회하세요.";
          warn.append(wHead, wBody);
          frag.appendChild(warn);
        } else if (ownerOnly) {
          frag.appendChild(
            createEmptyNoticeBox(
              "권한 요청은 소유자만 볼 수 있습니다",
              "요청자와 요청 사유는 소유자(Owner) 역할에만 표시됩니다."
            )
          );
        } else if (pendingReqs.length === 0) {
          frag.appendChild(
            createEmptyNoticeBox(
              "승인 대기 중인 권한 요청이 없습니다",
              "현재 검토가 필요한 권한 요청은 0건입니다. 필요 시 우측 상단의 '+ 신규 권한 요청' 버튼으로 새 요청을 제출할 수 있습니다."
            )
          );
        } else {
          pendingReqs.forEach((req) => {
            const reqId = String(req.request_id || req.id || "req-live");
            const reqRole = String(req.requested_role || req.role || "Reader");
            const roleKo = slHumanize.role(reqRole);
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-iam-req-card sl-selectable";
            box.setAttribute("data-iam-req", reqId);
            box.setAttribute("data-iam-role", reqRole);
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;
            const resolvedActorId = String(req.actor_subject_id || currentIamActorId || "console-v1-operator");
            box.setAttribute("data-iam-actor", resolvedActorId);
            const requesterSub = String(req.requester_subject_id || "").trim();
            const targetSub = String(req.target_subject_id || "").trim();
            if (requesterSub) box.setAttribute("data-iam-requester", requesterSub);
            if (targetSub) box.setAttribute("data-iam-target", targetSub);
            const actorLower = resolvedActorId.toLowerCase();
            const isSelfOwned = Boolean(req.self_owned)
              || (Boolean(actorLower) && (
                actorLower === requesterSub.toLowerCase()
                || actorLower === targetSub.toLowerCase()
              ));

            const targetUsername = String(req.target_username || "").trim();
            const requesterUsername = String(req.requester_username || "").trim();
            const sameRequesterAndTarget = Boolean(targetSub && requesterSub && targetSub.toLowerCase() === requesterSub.toLowerCase());
            const isSignInGate = String(req.source || "").toLowerCase() === "console-access-gate" || reqId.startsWith("req-iam-self-");
            const sourceLabel = isSignInGate ? "로그인 게이트 자가 요청" : "콘솔 직접 제출";
            const subjectHeadline = targetUsername || shortSubjectId(targetSub || requesterSub || "unknown");
            const rawScope = String(req.scope || "subscription").trim();
            const scopeKo = rawScope.toLowerCase() === "subscription"
              ? "구독 전체 (subscription)"
              : slHumanize.scopeLabel(rawScope);
            const createdLabel = req.created_at ? slHumanize.ts(req.created_at) : "최근 제출";
            const reasonPretty = humanizeRequestReason(req.reason);

            // 1. Card header: Role pill + Target subject + Request ID + Status badge
            const top = document.createElement("div");
            top.className = "sl-iam-req-top";
            const titleGroup = document.createElement("div");
            titleGroup.className = "sl-iam-req-title-group";
            const headline = document.createElement("div");
            headline.className = "sl-iam-req-headline";
            const rolePill = document.createElement("span");
            rolePill.className = "sl-iam-role-pill";
            rolePill.textContent = `${roleKo} · ${reqRole}`;
            const subjStrong = document.createElement("strong");
            subjStrong.className = "sl-iam-req-subject";
            subjStrong.textContent = subjectHeadline;
            headline.append(rolePill, subjStrong);

            const idRow = document.createElement("div");
            idRow.className = "sl-iam-req-id-row";
            const idCode = document.createElement("span");
            idCode.className = "sl-iam-req-id-code";
            idCode.textContent = reqId;
            const srcSpan = document.createElement("span");
            srcSpan.textContent = sourceLabel;
            idRow.append(idCode, srcSpan);
            titleGroup.append(headline, idRow);

            const b = document.createElement("span");
            b.className = isSelfOwned ? "cs-badge tone-sec" : "cs-badge tone-human";
            b.setAttribute("data-iam-req-badge", "");
            b.textContent = isSelfOwned ? "자가 승인 차단" : "검토 대기";
            top.append(titleGroup, b);
            box.appendChild(top);

            // 2. Structured 4-column metadata strip
            const meta = document.createElement("div");
            meta.className = "sl-iam-req-meta";
            const addMetaCell = (labelText, buildVal) => {
              const cell = document.createElement("div");
              cell.className = "sl-iam-meta-cell";
              const lbl = document.createElement("span");
              lbl.className = "sl-iam-meta-label";
              lbl.textContent = labelText;
              const val = document.createElement("span");
              val.className = "sl-iam-meta-val";
              buildVal(val);
              cell.append(lbl, val);
              meta.appendChild(cell);
            };
            addMetaCell("대상 계정", (val) => {
              const nameEl = document.createElement("span");
              nameEl.textContent = targetUsername || shortSubjectId(targetSub);
              val.appendChild(nameEl);
              if (targetSub && targetSub !== targetUsername) {
                const oidEl = document.createElement("span");
                oidEl.className = "sl-iam-oid-text";
                oidEl.textContent = shortSubjectId(targetSub);
                oidEl.title = targetSub;
                const copyBtn = document.createElement("button");
                copyBtn.type = "button";
                copyBtn.className = "sl-iam-copy-btn";
                copyBtn.setAttribute("data-iam-copy-oid", targetSub);
                copyBtn.setAttribute("aria-label", `${targetSub} OID 복사`);
                copyBtn.textContent = "OID 복사";
                val.append(oidEl, copyBtn);
              }
            });
            addMetaCell("요청자", (val) => {
              if (sameRequesterAndTarget) {
                val.textContent = isSignInGate ? "본인 요청 (로그인 게이트)" : "본인 요청";
              } else {
                val.textContent = requesterUsername || shortSubjectId(requesterSub);
                if (requesterSub) val.title = requesterSub;
              }
            });
            addMetaCell("대상 범위", (val) => {
              val.textContent = scopeKo;
            });
            addMetaCell("요청 시각", (val) => {
              val.textContent = createdLabel;
            });
            box.appendChild(meta);

            // 3. Request rationale box
            const reasonBox = document.createElement("div");
            reasonBox.className = "sl-iam-req-reason";
            const reasonLbl = document.createElement("span");
            reasonLbl.className = "sl-iam-req-reason-label";
            reasonLbl.textContent = "요청 사유";
            const reasonBody = document.createElement("span");
            reasonBody.className = "sl-iam-req-reason-body";
            reasonBody.textContent = reasonPretty;
            reasonBox.append(reasonLbl, reasonBody);
            box.appendChild(reasonBox);

            // 4. Review & decision zone (or self-approval blocked bar)
            if (isSelfOwned) {
              const blocked = document.createElement("div");
              blocked.className = "sl-iam-blocked-bar";
              const msg = document.createElement("span");
              msg.textContent = "본인 요청은 자가 승인 금지 규칙에 따라 다른 소유자(Owner)만 승인·반려할 수 있습니다.";
              const tipWrap = document.createElement("span");
              const disBtn = document.createElement("button");
              disBtn.type = "button";
              disBtn.className = "cs-btn cs-btn-sm sl-iam-btn-reject";
              disBtn.disabled = true;
              disBtn.textContent = "다른 Owner 검토 필요";
              tipWrap.appendChild(disBtn);
              blocked.append(msg, tipWrap);
              box.appendChild(blocked);
            } else {
              const reviewZone = document.createElement("div");
              reviewZone.className = "sl-iam-review-zone";

              const quickRow = document.createElement("div");
              quickRow.className = "sl-iam-quick-row";
              const quickLbl = document.createElement("span");
              quickLbl.className = "sl-iam-quick-label";
              quickLbl.textContent = "빠른 사유";
              quickRow.appendChild(quickLbl);

              const presets = [
                {
                  kind: "approve",
                  label: "신원·최소권한 확인 승인",
                  text: `대상 계정의 신원과 최소 권한 범위를 확인하여 ${roleKo}(${reqRole}) 권한을 승인합니다.`
                },
                reqRole === "Reader"
                  ? {
                      kind: "approve",
                      label: "조회자 읽기 전용 접근 승인",
                      text: "운영 현황 조회 업무 필요성을 확인하여 조회자(Reader) 읽기 전용 접근을 승인합니다."
                    }
                  : {
                      kind: "approve",
                      label: "온콜·운영 지원 승인",
                      text: `온콜 및 운영 대응 기간의 업무 필요성을 확인하여 ${roleKo}(${reqRole}) 권한을 승인합니다.`
                    },
                {
                  kind: "reject",
                  label: "최소 권한 범위 미충족",
                  text: "최소 권한 원칙 및 현재 업무 범위와 맞지 않아 권한 요청을 반려합니다."
                },
                {
                  kind: "reject",
                  label: "사유·범위 보완 필요",
                  text: "요청 사유와 대상 범위를 구체적으로 보완한 뒤 다시 요청해 주세요."
                }
              ];
              presets.forEach((p) => {
                const chip = document.createElement("button");
                chip.type = "button";
                chip.className = "sl-iam-chip";
                chip.setAttribute("data-iam-quick-reason", reqId);
                chip.setAttribute("data-iam-quick-kind", p.kind);
                chip.setAttribute("data-iam-quick-text", p.text);
                chip.textContent = p.label;
                quickRow.appendChild(chip);
              });

              const input = document.createElement("input");
              input.type = "text";
              input.className = "cs-input";
              const charId = `slIamChar_${reqId.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
              input.setAttribute("data-iam-reason", reqId);
              input.setAttribute("aria-describedby", charId);
              input.placeholder = "위 빠른 사유를 클릭하거나 검토 사유를 직접 입력하세요 (최소 20자)...";
              input.setAttribute("aria-label", `${reqId} 검토 사유`);

              const foot = document.createElement("div");
              foot.className = "sl-iam-action-bar";
              const cnt = document.createElement("span");
              cnt.id = charId;
              cnt.className = "sl-iam-char-status";
              cnt.setAttribute("data-iam-char", reqId);
              cnt.setAttribute("aria-live", "polite");
              cnt.textContent = "0 / 20자 · 빠른 사유 선택 또는 직접 입력";

              const tools = document.createElement("div");
              tools.className = "toolbar-inline";
              const rejBtn = document.createElement("button");
              rejBtn.type = "button";
              rejBtn.className = "cs-btn cs-btn-sm sl-iam-btn-reject";
              rejBtn.setAttribute("data-iam-decide", "reject");
              rejBtn.setAttribute("data-iam-id", reqId);
              rejBtn.setAttribute("data-action-risk", "write");
              rejBtn.disabled = true;
              rejBtn.title = "빠른 사유를 선택하거나 검토 사유를 20자 이상 입력하면 활성화됩니다";
              rejBtn.textContent = "반려";

              const appBtn = document.createElement("button");
              appBtn.type = "button";
              appBtn.className = "cs-btn cs-btn-sm cs-btn-accent sl-iam-btn-approve";
              appBtn.setAttribute("data-iam-decide", "approve");
              appBtn.setAttribute("data-iam-id", reqId);
              appBtn.setAttribute("data-action-risk", "write");
              appBtn.disabled = true;
              appBtn.title = "빠른 사유를 선택하거나 검토 사유를 20자 이상 입력하면 활성화됩니다";
              appBtn.textContent = "권한 승인";

              tools.append(rejBtn, appBtn);
              foot.append(cnt, tools);

              const confirmHost = document.createElement("div");
              confirmHost.className = "sl-iam-confirm-host";
              confirmHost.setAttribute("data-iam-confirm-host", reqId);

              reviewZone.append(quickRow, input, foot, confirmHost);
              box.appendChild(reviewZone);
            }
            frag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: `${roleKo} (${reqRole}) 권한 요청`,
              subtitle: `사용자 · 권한 (IAM) · ${sourceLabel}`,
              badgeText: isSelfOwned ? "자가 승인 차단" : "검토 대기",
              badgeTone: isSelfOwned ? "sec" : "human",
              body: reasonPretty,
              facts: [
                ["요청 역할 · 범위", `${roleKo} (${reqRole}) · ${scopeKo}`],
                ["대상 계정", targetUsername ? `${targetUsername} (${shortSubjectId(targetSub)})` : shortSubjectId(targetSub)],
                ["요청자", sameRequesterAndTarget ? "본인 요청" : (requesterUsername || shortSubjectId(requesterSub))],
                ["처리 조건", isSelfOwned ? "본인 요청은 승인 불가 (다른 Owner 검토 필요)" : "빠른 검토 사유 클릭 또는 20자 이상 입력 후 승인·반려"]
              ],
              techFacts: targetSub ? [["Target OID", targetSub], ["Request ID", reqId]] : [["Request ID", reqId]],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", reqId), label: "운영 이력 보기 →" }
              ]
            });
          });
        }
        inboxList.replaceChildren(frag);
      }

      // Render completed decisions in dedicated history section
      const histTitle = document.getElementById("slIamHistoryTitle");
      if (histTitle) {
        histTitle.textContent = "처리 완료 이력";
      }
      setBadgeElement(
        document.getElementById("slIamHistoryCount"),
        dbDegraded ? "sec" : (recDecisions.length > 0 ? "live" : "neutral"),
        dbDegraded ? "저장소 미연결 · 미수집" : ownerOnly ? ownerOnlyLabel : `기록 ${recDecisions.length}건`
      );
      const histList = document.getElementById("slIamHistoryList");
      if (histList) {
        const hFrag = document.createDocumentFragment();
        if (dbDegraded) {
          const degP = document.createElement("div");
          degP.className = "wb-item-sub";
          degP.textContent = "PostgreSQL 연결이 복구되면 처리 완료 이력을 표시합니다.";
          hFrag.appendChild(degP);
        } else if (recDecisions.length === 0) {
          const emptyP = document.createElement("div");
          emptyP.className = "wb-item-sub";
          emptyP.textContent = ownerOnly
            ? "처리 이력은 소유자만 볼 수 있습니다."
            : "아직 처리된 권한 요청 이력이 없습니다.";
          hFrag.appendChild(emptyP);
        } else {
          recDecisions.forEach((rec) => {
            const dec = rec.decision || {};
            const reqId = String(dec.request_id || rec.key || "decision");
            const isApproved = dec.decision === "approve";
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-iam-history-item sl-selectable";
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;

            const top = document.createElement("div");
            top.className = "sl-iam-history-top";
            const left = document.createElement("div");
            left.className = "sl-iam-req-headline";
            const st = document.createElement("strong");
            st.textContent = isApproved ? "권한 승인 완료" : "권한 요청 반려";
            const idCode = document.createElement("span");
            idCode.className = "sl-iam-req-id-code";
            idCode.textContent = reqId;
            left.append(st, idCode);

            const b = document.createElement("span");
            b.className = "cs-status-inline";
            setBadgeElement(b, isApproved ? "live" : "sec", isApproved ? "승인 완료" : "반려됨");
            top.append(left, b);

            const metaRow = document.createElement("div");
            metaRow.className = "sl-iam-history-meta";
            const revSpan = document.createElement("span");
            revSpan.textContent = `검토자: ${shortSubjectId(dec.actor_subject_id)}`;
            if (dec.actor_subject_id) revSpan.title = String(dec.actor_subject_id);
            const tsSpan = document.createElement("span");
            tsSpan.textContent = `시각: ${slHumanize.ts(rec.recorded_at)}`;
            metaRow.append(revSpan, tsSpan);
            if (dec.target_subject_id) {
              const tgtSpan = document.createElement("span");
              tgtSpan.textContent = `대상: ${shortSubjectId(dec.target_subject_id)}`;
              tgtSpan.title = String(dec.target_subject_id);
              metaRow.appendChild(tgtSpan);
            }

            const reasonP = document.createElement("div");
            reasonP.className = "sl-iam-history-reason";
            reasonP.textContent = `검토 사유: ${dec.reason || "-"}`;

            box.append(top, metaRow, reasonP);

            if (isApproved) {
              const nextBar = document.createElement("div");
              nextBar.className = "sl-iam-entra-next";
              const hint = document.createElement("span");
              hint.textContent = "승인 기록이 저장되었습니다. Entra ID 앱 역할 할당 여부를 확인하면 대상 사용자가 즉시 콘솔에 로그인할 수 있습니다.";
              const nextTools = document.createElement("div");
              nextTools.className = "toolbar-inline";
              if (dec.target_subject_id) {
                const copyBtn = document.createElement("button");
                copyBtn.type = "button";
                copyBtn.className = "sl-iam-copy-btn";
                copyBtn.setAttribute("data-iam-copy-oid", String(dec.target_subject_id));
                copyBtn.textContent = "대상 OID 복사";
                nextTools.appendChild(copyBtn);
              }
              const azureBtn = document.createElement("button");
              azureBtn.type = "button";
              azureBtn.className = "sl-iam-copy-btn";
              azureBtn.setAttribute("data-iam-goto-azure", "1");
              azureBtn.textContent = "Azure IAM 그룹 보기 →";
              nextTools.appendChild(azureBtn);
              nextBar.append(hint, nextTools);
              box.appendChild(nextBar);
            }

            hFrag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: isApproved ? "권한 승인 완료" : "권한 요청 반려",
              subtitle: "사용자 · 권한 (IAM) · 처리 완료 이력",
              badgeText: isApproved ? "승인 완료" : "반려됨",
              badgeTone: isApproved ? "live" : "sec",
              body: String(dec.reason || "운영 이력에 기록된 권한 결정입니다."),
              facts: [
                ["검토자 · 결과", `${shortSubjectId(dec.actor_subject_id)} · ${isApproved ? "승인 완료" : "반려"}`],
                ["기록 시각", slHumanize.ts(rec.recorded_at)]
              ],
              techFacts: dec.target_subject_id ? [["Target OID", String(dec.target_subject_id)]] : [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", reqId), label: "운영 이력 보기 →" }
              ]
            });
          });
        }
        histList.replaceChildren(hFrag);
      }
      if (typeof applyIamRequestFilter === "function") applyIamRequestFilter();
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

