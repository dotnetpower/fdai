// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- DETAIL PANELS: SHARED SECTIONS AND WHAT AN ALERT MEANS ---------------- */
    // <fdai-ops-detail-text>
    /** How the code uses a vulnerable package. */
    const OPS_PACKAGE_USE_TEXT = {
      reachable: ["코드에서 직접 사용", "Used directly by the code"],
      direct_unused: ["직접 설치했지만 코드에서 사용한 곳을 찾지 못함", "Installed directly, but no use was found in the code"],
      transitive_only: ["다른 패키지가 함께 설치함", "Installed through another package"],
    };

    /**
     * Summary and next steps of one scanner finding. `finding`: kind, repo, place, pkg, version,
     * fixed, cvss, unmaintained, exploited, weakness ([ko, en]), here (the code is shown in the same panel).
     * Texts are `[ko, en]`.
     */
    function opsReadCodeFinding(finding) {
      const f = finding || {};
      const repo = f.repo || "";
      const [atKo, atEn] = repo ? [`${repo} 저장소의 `, ` in the ${repo} repository`] : ["", ""];
      const rescan = ["고친 뒤 다시 스캔해서 항목이 사라졌는지 확인하세요.", "Scan again after the fix and check that the finding is gone."];
      if (f.kind === "dependency") {
        const name = f.pkg ? `${f.pkg}${f.version ? ` ${f.version}` : ""}` : "";
        if (f.unmaintained) {
          return {
            summary: [
              [`${atKo}${name || "의존성"} 패키지를 아무도 관리하지 않는다는 공지입니다.`, `A notice says that nobody maintains the ${name || "dependency"} package${atEn}.`],
              ["지금 알려진 취약점은 아니지만, 앞으로 문제가 나와도 고쳐지지 않습니다.", "It names no vulnerability, but a later problem would not be fixed."],
            ],
            steps: [["공지에서 대신 쓸 패키지를 확인하고 바꿀지 결정하세요.", "Check the advisory for a replacement and decide whether to change it."], rescan],
          };
        }
        const score = typeof f.cvss === "number" ? ` (CVSS ${f.cvss.toFixed(1)})` : "";
        const summary = name
          ? [`${atKo}${name} 패키지에 알려진 취약점이 있습니다${score}.`, `The ${name} package${atEn} has a known vulnerability${score}.`]
          : [`${atKo}의존성에 알려진 취약점이 있습니다${score}.`, `A dependency${atEn} has a known vulnerability${score}.`];
        const fix = f.fixed
          ? [`${f.pkg ? `${f.pkg} 패키지를` : "이 패키지를"} ${f.fixed} 이상으로 올리세요.`, `Upgrade ${f.pkg || "the package"} to ${f.fixed} or later.`]
          : ["고친 버전이 수집되지 않았습니다. 취약점 공지에서 고친 버전을 확인하세요.", "No fixed version was collected. Check the advisory for one."];
        return {
          summary: [
            [atKo && !name ? summary[0].replace("의 의존성", "에서 쓰는 의존성") : summary[0], summary[1]],
            f.exploited ? ["실제 공격에 쓰인 기록이 있는 취약점입니다.", "This vulnerability is known to be used in attacks."] : null,
          ].filter(Boolean),
          steps: [fix, rescan],
        };
      }
      if (f.kind === "secret") {
        return {
          summary: [[`${atKo}${f.place}에서 비밀 값으로 보이는 문자열을 찾았습니다. 실제 값은 가려서 보여 줍니다.`, `Text that looks like a secret was found at ${f.place}${atEn}. The value itself is masked.`]],
          steps: [
            ["실제로 쓰는 키라면 폐기하고 새 키를 발급하세요.", "If the key is in use, revoke it and issue a new one."],
            ["코드에서 값을 지우고 Key Vault 같은 비밀 저장소에서 읽도록 바꾸세요.", "Remove the value from the code and read it from a secret store such as Key Vault."],
            rescan,
          ],
        };
      }
      const weak = f.weakness || ["보안 약점", "a security weakness"];
      return f.kind === "config"
        ? {
            summary: [[`${atKo}${f.place}에 보안 권장값과 다른 설정이 있습니다.`, `A setting at ${f.place}${atEn} differs from the security recommendation.`]],
            steps: [f.here ? ["아래 코드에서 해당 설정과 권장값을 확인하고 고치세요.", "In the code below, compare the setting with the recommended value and fix it."] : ["코드 보안 화면에서 해당 설정과 권장값을 확인하고 고치세요.", "Open Code security, compare the setting with the recommended value and fix it."], rescan],
          }
        : {
            summary: [[`${atKo}${f.place} 코드에서 '${weak[0]}' 유형의 약점을 찾았습니다.`, `A weakness of the type "${weak[1]}" was found in the code at ${f.place}${atEn}.`]],
            steps: [f.here ? ["아래 코드를 보고, 실제로 악용될 수 있는지 확인한 뒤 고치세요.", "Read the code below, check whether it can be exploited, and fix it."] : ["코드 보안 화면에서 해당 코드를 보고, 실제로 악용될 수 있는지 확인한 뒤 고치세요.", "Open Code security, read the code, check whether it can be exploited, and fix it."], rescan],
          };
    }
    // </fdai-ops-detail-text>

    /** One text in the language of the page. In Korean the pair is kept for a later language change. */
    function opsTx(ko, en) {
      const i18n = window.fdaiV1I18n;
      return i18n && typeof i18n.t === "function" ? i18n.t(ko, en) : ko;
    }

    /** English of a Korean label that is already in the catalog, for use inside an English sentence. */
    function opsEnOf(ko) {
      const i18n = window.fdaiV1I18n;
      return i18n && typeof i18n.translate === "function" ? i18n.translate(String(ko || "")) : String(ko || "");
    }

    /** Titled block of an inspector, or null when it has nothing to show. */
    function opsSection(title, ...children) {
      const kids = children.flat().filter(Boolean);
      if (!kids.length) return null;
      return domEl("div", { className: "insp-card" }, domEl("div", { className: "insp-title", text: title }), ...kids);
    }

    function opsPara(text, cls = "") {
      return text ? domEl("p", { className: `ov-dr-text${cls ? ` ${cls}` : ""}`, text }) : null;
    }

    function opsSummarySection(...lines) {
      return opsSection(opsTx("요약", "Summary"), ...lines.filter(Boolean).map((line, i) => opsPara(line, i ? "is-soft" : "")));
    }

    /** "지금 할 일" with one line per step, and an optional row of links or buttons. */
    function opsNextSection(steps, ...actions) {
      const list = (steps || []).filter(Boolean);
      const row = actions.flat().filter(Boolean);
      if (!list.length && !row.length) return null;
      return opsSection(
        list.length ? opsTx("지금 할 일", "What to do now") : opsTx("관련 화면", "Related screens"),
        list.length ? domEl("ul", { className: "ov-dr-steps" }, ...list.map((text) => domEl("li", { text }))) : null,
        row.length ? domEl("div", { className: "toolbar-inline" }, ...row) : null
      );
    }

    /** Copy and checklist buttons: they support the reading, so they stay below it. */
    function opsToolRow(...buttons) {
      const row = buttons.flat().filter(Boolean);
      return row.length ? domEl("div", { className: "toolbar-inline ops-detail-tools" }, ...row) : null;
    }

    /** Title block of an inspector: icon, name, badges and one line under them. */
    function opsDetailHead(icon, title, badges, sub) {
      return domEl(
        "div",
        { className: "insp-card" },
        domEl(
          "div",
          { style: "display:flex;gap:8px;align-items:center;flex-wrap:wrap" },
          icon ? mkIcon(icon) : null,
          domEl("strong", { style: "font-size:14px;flex:1;min-width:0;overflow-wrap:anywhere", text: title }),
          ...[badges].flat().filter(Boolean)
        ),
        sub ? domEl("div", { className: "ops-muted", style: "font-size:12px", text: sub }) : null
      );
    }

    /** Next step for a baseline or a rule finding, by what is wrong. */
    const OPS_FIX_STEP_TEXT = {
      no_private_endpoint: ["프라이빗 엔드포인트를 만들고 공용 접근을 막으세요.", "Create a private endpoint and block public access."],
      https_only_disabled: ["스토리지 계정의 '보안 전송 필요' 설정을 켜세요.", "Turn on \"Secure transfer required\" on the storage account."],
      no_diagnostic_settings: ["진단 설정을 만들어 로그를 Log Analytics로 보내세요.", "Create a diagnostic setting that sends logs to Log Analytics."],
      no_managed_identity: ["가상 머신에 관리 ID를 할당하세요.", "Assign a managed identity to the virtual machine."],
      postgresql_ha_disabled: ["운영용이면 고가용성을 켜세요. 추가 비용이 듭니다.", "For production, turn on high availability. This costs extra."],
      ha_not_zone_redundant: ["운영용이면 영역 중복 고가용성을 켜세요. 추가 비용이 듭니다.", "For production, turn on zone-redundant high availability. This costs extra."],
      api_server_public: ["API 서버를 비공개로 바꾸거나 허용 IP 범위를 지정하세요.", "Make the API server private or set authorized IP ranges."],
      public_access_enabled: ["공용 접근을 끄고 필요한 네트워크만 허용하세요.", "Turn off public access and allow only the networks you need."],
      public_network_access_enabled: ["공용 네트워크 접근을 끄고 필요한 네트워크만 허용하세요.", "Turn off public network access and allow only the networks you need."],
      shared_key_access_enabled: ["공유 키 접근을 끄고 Microsoft Entra 인증을 쓰세요.", "Turn off shared key access and use Microsoft Entra authentication."],
      purge_protection_disabled: ["Key Vault의 영구 삭제 보호를 켜세요. 켠 뒤에는 끌 수 없습니다.", "Turn on purge protection for the Key Vault. It cannot be turned off later."],
      soft_delete_disabled: ["소프트 삭제를 켜서 실수로 지운 데이터를 복구할 수 있게 하세요.", "Turn on soft delete so that deleted data can be recovered."],
      blob_soft_delete_disabled: ["Blob 소프트 삭제를 켜서 실수로 지운 데이터를 복구할 수 있게 하세요.", "Turn on blob soft delete so that deleted data can be recovered."],
      blob_soft_delete_retention_too_short: ["삭제한 Blob의 보관 기간을 기준 일수 이상으로 늘리세요.", "Keep deleted blobs for at least the required number of days."],
      infrastructure_encryption_disabled: ["인프라 암호화는 계정을 만들 때만 켤 수 있습니다. 꼭 필요하면 새 계정으로 데이터를 옮기세요.", "Infrastructure encryption can only be turned on when an account is created. If you need it, move the data to a new account."],
      blob_versioning_disabled: ["Blob 버전 관리를 켜세요.", "Turn on blob versioning."],
      no_ddos_plan: ["인터넷에 공개하는 서비스가 있으면 DDoS 보호 요금제를 연결하세요. 비용이 크니 먼저 필요한지 확인하세요.", "If a service here is open to the internet, attach a DDoS protection plan. It is costly, so check first whether you need it."],
      no_snapshot_policy: ["지켜야 할 데이터가 있는 디스크면 정기 스냅샷이나 백업을 설정하세요.", "If this disk holds data you must keep, set up regular snapshots or a backup."],
      single_zone_scale_set: ["운영용이면 확장 집합이 여러 영역을 쓰도록 하세요.", "For production, let the scale set span several zones."],
      single_zone_node_pool: ["운영용이면 여러 영역에 걸친 노드 풀을 새로 만들고 작업을 옮기세요. 기존 노드 풀의 영역은 바꿀 수 없습니다.", "For production, create a node pool that spans several zones and move the workload. The zones of an existing pool cannot be changed."],
      sql_not_zone_redundant: ["운영용이면 데이터베이스의 영역 중복을 켜세요. 요금제에 따라 추가 비용이 듭니다.", "For production, turn on zone redundancy for the database. Depending on the tier, this costs extra."],
      geo_redundant_backup_disabled: ["다른 지역에서도 복구해야 하면 백업 저장소를 지역 중복으로 바꾸세요.", "If you must be able to restore in another region, change the backup storage to geo-redundant."],
      workload_identity_privileged_at_subscription_scope: ["이 관리 ID에 구독 전체 권한이 필요한지 확인하고, 필요한 리소스 그룹으로 범위를 줄이세요.", "Check whether this identity needs rights on the whole subscription, and limit them to the resource groups it uses."],
      workload_identity_role_grants_wildcard_action: ["모든 작업을 허용하는 역할 대신 필요한 작업만 허용하는 역할을 주세요.", "Replace the role that allows every action with one that allows only what is needed."],
      standing_privileged_subscription_access: ["항상 켜진 관리자 권한이 필요한지 확인하고, 필요할 때만 켜는 권한(PIM)으로 바꾸세요.", "Check whether this always-on admin access is needed, and change it to access on request (PIM)."],
      inbound_ssh_internet: ["인터넷에서 들어오는 SSH(22번 포트)를 막고, Azure Bastion이나 정해진 IP만 허용하세요.", "Block SSH (port 22) from the internet and allow only Azure Bastion or fixed IP addresses."],
      tde_disabled: ["데이터베이스의 투명한 데이터 암호화(TDE)를 켜세요.", "Turn on transparent data encryption (TDE) for the database."],
      audit_disabled: ["감사를 켜고 기록을 Log Analytics나 스토리지 계정에 저장하세요.", "Turn on auditing and keep the records in Log Analytics or a storage account."],
      rbac_authorization_disabled: ["Key Vault의 권한 방식을 Azure 역할 기반(RBAC)으로 바꾸세요. 먼저 지금 쓰는 계정에 역할을 주어야 접근이 끊기지 않습니다.", "Change the Key Vault to Azure role-based access (RBAC). Give the accounts in use a role first, so that they keep their access."],
      ssl_enforcement_disabled: ["암호화된 연결만 받도록 'require_secure_transport' 설정을 켜세요.", "Turn on the \"require_secure_transport\" setting so that only encrypted connections are accepted."],
    };

    function opsFixStep(reasonCode) {
      const code = String(reasonCode || "").trim().toLowerCase();
      const tag = code.match(/^missing_required_tag:([\w-]+)$/);
      if (tag) return opsTx(`리소스에 ${tag[1]} 태그를 추가하세요.`, `Add the ${tag[1]} tag to the resource.`);
      const known = OPS_FIX_STEP_TEXT[code];
      return known ? opsTx(known[0], known[1]) : "";
    }

    /** What is wrong, in the page language, or "" when no reason was recorded. */
    function opsReasonText(reasonCode) {
      const code = String(reasonCode || "").trim();
      if (!code) return "";
      const tag = code.match(/^missing_required_tag:([\w-]+)$/i);
      if (tag) return opsTx(`필수 태그 ${tag[1]} 없음`, `Required tag ${tag[1]} is missing`);
      const ko = opsReasonKo(code) || hRes(code);
      return opsTx(ko, opsEnOf(ko));
    }

    /** Name of a rule in the page language. */
    function opsRuleText(ruleRef) {
      if (/^alert:/.test(String(ruleRef))) return aqKindName(String(ruleRef).slice(6));
      const signal = fdaiSignalName(ruleRef);
      if (signal) return opsTx(...signal);
      const ko = hRule(ruleRef);
      return opsTx(ko, opsEnOf(ko));
    }

    const OPS_CHECK_FIRST = ["의도한 설정인지 먼저 확인하세요.", "First check that the setting is intended."];

    /** Drawer of one alert kind: how often it repeats, how it ends, and what to adjust. */
    function openAlertRuleDetail(row, trigger) {
      const k = row.figures;
      const m = aqMeasurement();
      const listed = AQ_ALERTS.filter((a) => a.kind === row.category);
      return window.FdaiParts.drawer.open({
        id: row.rule,
        title: opsRuleText(row.rule),
        badge: { text: opsTx("반복 알림", "Repeats"), tone: "sre" },
        meta: opsTx(`최근 ${m.days}일`, `Last ${m.days} days`),
        summary: [
          opsTx(`알림 ${aqItems(k.raised)} 중 ${aqItems(k.repeated)}은 같은 대상에서 이미 받은 알림입니다.`, `${aqItems(k.repeated)} of ${aqItems(k.raised)} alerts had already been raised for the same resource.`),
          Number(k.open_over_a_day) ? opsTx(`${aqItems(k.open_over_a_day)}은 하루가 넘도록 확인하지 않았습니다.`, `${aqItems(k.open_over_a_day)} have not been checked for over a day.`) : "",
        ].filter(Boolean),
        facts: [
          [opsTx("반복된 알림", "Repeated alerts"), aqShare(k.repeated, k.repeated_pct)],
          [opsTx("확인할 알림", "Alerts to check"), aqItems(k.open)],
          [opsTx("사람이 확인한 알림", "Checked by a person"), aqShare(k.answered, k.answered_pct)],
          Number(k.closed_together) ? [opsTx("일괄 정리", "Closed together"), aqItems(k.closed_together)] : null,
          [opsTx("저절로 끝난 알림", "Ended by themselves"), !Number(k.ended_alone) ? aqItems(0) : opsTx(`${aqItems(k.ended_alone)}, ${m.minutes}분 안에 ${aqItems(k.ended_alone_shortly)}`, `${aqItems(k.ended_alone)}, ${aqItems(k.ended_alone_shortly)} within ${m.minutes} minutes`)],
          [opsTx("오탐 비율", "False alerts"), Number.isFinite(k.expected_pct) ? opsTx(`${aqPct(k.judged_expected, k.expected_pct)} (판단한 ${aqItems(k.judged)} 중 정상 작업)`, `${aqPct(k.judged_expected, k.expected_pct)} (expected work, of ${aqItems(k.judged)} judged)`) : opsTx("미측정 (판단한 알림이 아직 없음)", "Not measured (no alert judged yet)")],
          [opsTx("검토할 조건", "Condition to review"), row.rec],
        ].filter(Boolean),
        sections: [{
          title: opsTx("최근 알림", "Latest alerts"),
          count: aqItems(listed.length),
          list: listed.map((a) => ({ name: a.title, sub: [a.target, a.atMs ? formatEventClockWithDate(a.at) : ""].filter(Boolean).join(" · "), ref: a.al.resource, onOpen: () => openOpsAlert(a, true) })),
          empty: opsTx("최근에 받은 목록에는 이 종류의 알림이 없습니다.", "The latest list has no alert of this kind."),
        }],
        next: { steps: [
          opsPair(opsReadAlert({ category: row.category, title: "" }).next),
          opsTx("같은 알림이 너무 자주 오면 알림을 보내는 조건을 바꾼 초안을 만들어 보세요.", "If it repeats too often, draft a different condition for it."),
        ], links: [{ label: opsTx("알림 개선 초안 만들기", "Draft an alert improvement"), onClick: () => {
          window.FdaiParts.drawer.close();
          const pick = document.getElementById("aqRuleSelect");
          if (pick && [...pick.options].some((o) => o.value === row.rule)) { pick.value = row.rule; updateAqPreview(); }
          window.setTimeout(() => document.getElementById("aqDraftCard")?.scrollIntoView({ block: "center" }), 80);
        } }] },
        refs: [[opsTx("종류 ID", "Kind ID"), row.category]],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", raw_reason: row.category },
      }, trigger);
    }

    /** Links from a rule to its definition and to its history. */
    function opsRuleLinks(rule, query) {
      return [
        { label: opsTx("운영 규칙 상세 보기", "Open the rule"), href: buildPanelItemUrl("rules", rule) },
        { label: opsTx("관련 운영 이력 검색", "Search the related history"), href: buildAuditSearchUrl(query) },
      ];
    }

    /** One analyzer signal: which resource does not meet which rule. */
    function openAnalyzerSignalDetail(row, trigger, own) {
      const rule = String(row.rule).replace(/^analyzer:/, "");
      const at = row.target || opsTx("대상 기록 없음", "No target recorded");
      const code = row.reasonCode;
      const sev = aqSeverity(row.severity);
      return window.FdaiParts.drawer.open({
        id: own === false ? "" : row.rule,
        title: opsRuleText(row.rule),
        badge: sev,
        meta: opsTx("분석기 신호", "Analyzer signal"),
        summary: row.rawObservation ? opsTx(`${at}에서 확인된 문제: ${row.reason.replace(/[.]$/, "")}.`, `Problem found on ${at}: ${row.reason.replace(/[.]$/, "")}.`) : opsTx("관측 내용이 기록되지 않았습니다.", "No observation was recorded."),
        targets: row.target ? [{ name: row.target, ref: row.rawResourceRef, icon: iconForResourceType(row.rawResourceRef) }] : [],
        facts: [
          [opsTx("확인 시각", "Checked"), row.updatedAt ? formatEventClockWithDate(row.updatedAt) : ""],
          [opsTx("찾은 문제", "Problem"), row.reason],
        ],
        next: { steps: [opsFixStep(code) || opsTx(...(code ? OPS_CHECK_FIRST : OPS_ALERT_NEXT_DEFAULT))], links: opsRuleLinks(rule, leafResourceName(row.rawResourceRef) || rule) },
        refs: [
          [opsTx("규칙 ID", "Rule ID"), rule],
          row.rawResourceRef ? [opsTx("대상 리소스 ID", "Target resource ID"), maskSubscriptionIds(row.rawResourceRef)] : null,
          row.rawObservation ? [opsTx("기록된 관측 내용", "Recorded observation"), maskSubscriptionIds(row.rawObservation)] : null,
        ].filter(Boolean),
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "rule", raw_reason: code, observed_at: row.updatedAt },
      }, trigger);
    }

    /** Analyzer signals of one rule, one for each resource. */
    function openAnalyzerSignalGroup(items, trigger) {
      const first = items[0];
      const rule = String(first.rule).replace(/^analyzer:/, "");
      const times = items.map((r) => Date.parse(r.updatedAt)).filter(Boolean);
      return window.FdaiParts.drawer.open({
        id: first.rule,
        title: opsRuleText(first.rule),
        badge: aqSeverity(first.severity),
        meta: opsTx("분석기 신호", "Analyzer signal"),
        summary: opsTx(`같은 규칙에서 신호 ${items.length}건이 나왔습니다. 찾은 문제: ${first.reason}`, `This rule raised ${items.length} signals. Problem: ${first.reason}`),
        facts: [[opsTx("최근 확인", "Last checked"), times.length ? formatEventClockWithDate(Math.max(...times)) : ""]],
        sections: [{
          title: opsTx("대상", "Targets"),
          count: aqItems(items.length),
          list: items.map((r) => ({ name: r.target || opsTx("대상 기록 없음", "No target recorded"), sub: r.reason, ref: r.rawResourceRef, onOpen: () => openAnalyzerSignalDetail(r, true, false) })),
        }],
        next: { steps: [opsFixStep(first.reasonCode) || opsTx(...(first.reasonCode ? OPS_CHECK_FIRST : OPS_ALERT_NEXT_DEFAULT))], links: opsRuleLinks(rule, rule) },
        refs: [[opsTx("규칙 ID", "Rule ID"), rule]],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "rule", raw_reason: first.reasonCode },
      }, trigger);
    }

    /** Text pair -> page language; anything else is returned as it is. */
    function opsPair(pair) {
      return Array.isArray(pair) ? opsTx(pair[0], pair[1]) : (pair || "");
    }

    /** Date and time when the exact moment is known, else the recorded clock text. */
    function opsWhen(ms, clock) {
      return ms ? formatEventClockWithDate(ms) : opsFormatTime(clock);
    }

    /** A whole subscription is recorded as a masked id; say what it is. */
    function opsPlaceName(name) {
      const sub = String(name || "").match(/^scope-([0-9a-f]{8})[0-9a-f]*$/i);
      return sub ? window.FdaiParts.where.wholeName(name) : String(name || "");
    }

    /** What the drawer says about one baseline check: one resource against one rule, or one rule over all resources. */
    function opsBaselineView(cur) {
      const outcomeOf = (m) => m.outcome || (m.tone === "live" ? "compliant" : "violated");
      const outcome = outcomeOf(cur);
      const rule = cur.rawRuleRef ? opsRuleText(cur.rawRuleRef) : (cur.ruleLabel || cur.humanTitle || cur.id);
      const ruleQuoted = `'${rule}'${/기준$/.test(rule) ? "" : " 기준"}`;
      const checked = [opsTx("확인 시각", "Checked"), opsWhen(cur.timeMs, cur.time)];
      const version = [opsTx("기준 버전", "Rule version"), cur.ver && cur.ver !== "미수집" ? cur.ver : "", opsTx("점검할 때 버전을 남기지 않았습니다", "The check did not record a version")];
      const badge = { text: { sec: opsTx("보안 기준 이탈", "Security violation"), sre: opsTx("운영 기준 이탈", "Operations violation"), live: opsTx("기준 일치", "Compliant") }[cur.tone] || opsTx("판정 보류", "Not judged"),
        tone: { sec: "sre", live: "live" }[cur.tone] || "neutral" };
      const severityOf = (m) => ({ critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] }[String(m?.filterFacts?.severity || "").toLowerCase()]);
      const recheck = opsTx("고친 뒤 다음 점검에서 판정이 바뀌는지 확인하세요.", "After the fix, check that the next evaluation changes the result.");
      const collect = opsTx("이 리소스의 설정이 수집되고 있는지 확인하세요. 판정이 없다는 것은 문제가 없다는 뜻이 아닙니다.", "Check that the settings of this resource are collected. No result does not mean that nothing is wrong.");
      const fixSteps = (code) => [/^missing_required_tag:/i.test(code || "") ? "" : opsPair(OPS_CHECK_FIRST), opsFixStep(code), recheck].filter(Boolean);
      const fixLink = cur.rawRuleRef && !window.fdaiIsPanelDisabled?.("rules") ? [{ label: opsTx("고치는 방법 보기", "See how to fix it"), href: ruleFixHref(cur.rawRuleRef) }] : [];
      if (cur.isRuleGroup) {
        const members = Array.isArray(cur.members) ? cur.members : [];
        const bad = members.filter((m) => outcomeOf(m) === "violated");
        const ok = members.filter((m) => outcomeOf(m) === "compliant").length;
        const rest = members.length - bad.length - ok;
        const code = bad.find((m) => m.rawReasonCode)?.rawReasonCode || "";
        const severity = severityOf(bad[0]);
        return {
          title: rule,
          badge,
          summary: [
            bad.length
              ? opsTx(`판정한 리소스 ${bad.length + ok}개 중 ${bad.length}개가 이 기준을 지키지 않습니다.`, `${bad.length} of ${bad.length + ok} judged resources do not meet this rule.`)
              : ok
              ? opsTx(`판정한 리소스 ${ok}개에서 이탈이 없습니다.`, `None of the ${ok} judged resources violates this rule.`)
              : opsTx("이 기준으로 판정한 리소스가 아직 없습니다.", "No resource has been judged by this rule yet."),
            rest ? opsTx(`${rest}개는 평가에 필요한 정보가 없어 판정을 보류했습니다.`, `${rest} could not be judged because information was missing.`) : "",
          ].filter(Boolean),
          facts: [
            [opsTx("이탈", "Violations"), opsTx(`${bad.length}개`, String(bad.length))],
            [opsTx("일치", "Compliant"), opsTx(`${ok}개`, String(ok))],
            [opsTx("판정 보류", "Not judged"), opsTx(`${rest}개`, String(rest))],
            severity ? [opsTx("심각도", "Severity"), opsPair(severity)] : null,
            checked,
            version,
          ].filter(Boolean),
          next: bad.length
            ? { steps: fixSteps(code), links: fixLink }
            : rest ? { steps: [opsTx("판정하지 못한 리소스의 설정이 수집되고 있는지 확인하세요.", "Check that the settings of the resources that were not judged are collected.")] } : null,
          refs: [[opsTx("규칙 ID", "Rule ID"), cur.rawRuleRef]],
        };
      }
      const place = opsPlaceName(cur.resourceLeaf || cur.humanTitle || cur.id);
      const reason = cur.rawReasonCode && cur.rawReasonCode !== "ontology_posture_drift" ? opsReasonText(cur.rawReasonCode) : "";
      const severity = outcome === "violated" ? severityOf(cur) : null;
      const type = cur.rawResourceRef ? hRes(cur.rawResourceRef) : "";
      return {
        title: rule,
        badge,
        summary: outcome === "violated"
          ? [opsTx(`${place} 리소스가 ${ruleQuoted}을 지키지 않습니다.`, `The resource ${place} does not meet the rule "${rule}".`), reason ? opsTx(`찾은 문제: ${reason}`, `Problem: ${reason}`) : ""].filter(Boolean)
          : outcome === "compliant"
          ? opsTx(`${place} 리소스가 ${ruleQuoted}을 지키고 있습니다.`, `The resource ${place} meets the rule "${rule}".`)
          : opsTx(`${place} 리소스를 ${ruleQuoted}으로 판정하지 못했습니다. 필요한 설정 정보가 없습니다.`, `The resource ${place} could not be judged against the rule "${rule}" because its settings are not known.`),
        targets: [{ name: place, ref: cur.rawResourceRef, icon: cur.icon, sub: type && !place.includes(type) ? opsTx(type, opsEnOf(type)) : "" }],
        facts: [
          outcome === "violated" ? [opsTx("문제", "What is wrong"), reason, opsTx("점검 결과에 이유가 없습니다", "The check recorded no reason")] : null,
          severity ? [opsTx("심각도", "Severity"), opsPair(severity)] : null,
          outcome === "violated" ? [opsTx("설정 값", "Setting value"), "", opsTx("값은 수집하지 않고 판정만 남깁니다", "Only the result is kept, not the value")] : null,
          checked,
          version,
        ].filter(Boolean),
        next: outcome === "compliant" ? null : {
          steps: outcome === "violated" ? fixSteps(cur.rawReasonCode) : [collect],
          links: outcome === "violated" ? [...fixLink, { label: opsTx("관련 장애 찾기", "Find related incidents"), href: buildPanelItemUrl("incidents", cur.resourceLeaf || cur.id) }] : [],
        },
        refs: [[opsTx("규칙 ID", "Rule ID"), cur.rawRuleRef], [opsTx("대상 리소스 ID", "Target resource ID"), cur.rawResourceRef]],
      };
    }

    /**
     * What a posture finding on a cloud resource means: `[pattern, texts]`. `why` is the effect of
     * the setting, `steps` come after the fix step of the reason code.
     */
    const OPS_CLOUD_FINDING_TEXT = [
      [/private-endpoint/, {
        tierLabel: ["노출 · 공용망", "Exposure · Public network"], tone: "sre", exposed: true,
        why: ["프라이빗 엔드포인트가 없어 이 스토리지는 공용 네트워크 주소로 접근합니다. 접근 키나 SAS 토큰이 유출되면 외부에서 데이터를 읽을 수 있습니다.", "Without a private endpoint, this storage account is reached at its public network address. If an access key or a SAS token leaks, the data can be read from outside."],
      }],
      [/private-cluster/, {
        tierLabel: ["노출 · 공용망", "Exposure · Public network"], tone: "sre", exposed: true,
        why: ["Kubernetes API 서버가 공용 네트워크에 열려 있습니다. 인증 정보가 유출되면 외부에서 클러스터를 조작할 수 있습니다.", "The Kubernetes API server is open to the public network. If credentials leak, the cluster can be controlled from outside."],
      }],
      [/purge-protection/, {
        tierLabel: ["노출 · 비밀 보호", "Exposure · Secret protection"], tone: "sre",
        why: ["영구 삭제 보호가 꺼져 있어, 삭제한 키와 비밀을 보존 기간이 끝나기 전에 완전히 지울 수 있습니다.", "Purge protection is off, so deleted keys and secrets can be removed for good before the retention period ends."],
      }],
      [/diagnostic-settings/, {
        tierLabel: ["점검 · 감사 공백", "Check · Missing logs"], tone: "human", next: "detection-readiness",
        why: ["접근 기록이 Log Analytics로 수집되지 않습니다. 문제가 생겨도 언제 누가 접근했는지 추적하기 어렵습니다.", "Access records are not sent to Log Analytics. If something goes wrong, it is hard to trace who accessed it and when."],
      }],
      [/managed-identity/, {
        tierLabel: ["노출 · 자격증명", "Exposure · Credentials"], tone: "sre",
        why: ["관리 ID가 없으면 암호나 키를 코드나 환경 변수에 저장하게 되기 쉽습니다. 실제로 저장된 키가 있는지는 확인하지 않았습니다.", "Without a managed identity, passwords or keys tend to end up in code or environment variables. Whether such keys exist was not checked."],
      }],
      [/high-availability/, {
        tierLabel: ["점검 · 가용성", "Check · Availability"], tone: "neutral",
        why: ["가용 영역에 장애가 나면 데이터베이스가 다른 영역으로 자동 전환되지 않아 서비스가 멈출 수 있습니다.", "If an availability zone fails, the database does not fail over to another zone, so the service can stop."],
      }],
      [/https-only/, {
        tierLabel: ["점검 · 전송 암호화", "Check · Encryption in transit"], tone: "sre",
        why: ["암호화하지 않은 HTTP 연결도 받아들입니다.", "Unencrypted HTTP connections are accepted."],
      }],
      [/environment-tag/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["운영용인지 개발용인지 구분할 수 없어, 운영 환경에만 적용하는 정책에서 빠질 수 있습니다.", "It is not known whether this is a production or a development resource, so policies that apply only to production can miss it."],
      }],
      [/cost-center-tag/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["이 리소스의 비용을 어느 부서에 배정할지 알 수 없습니다.", "It is not known which department pays for this resource."],
      }],
      [/-tag\b/, {
        tierLabel: ["점검 · 자산 분류", "Check · Asset classification"], tone: "neutral",
        why: ["필수 태그가 없어 담당자와 용도를 확인하기 어렵습니다.", "A required tag is missing, so the owner and the purpose are hard to find."],
      }],
    ];

    /** Row texts of one posture finding, in the page language. */
    function opsReadCloudFinding(f) {
      const signal = String(f?.signal || "").trim();
      const sig = signal.toLowerCase();
      const ref = String(f?.resource_ref || "");
      const wholeSub = /^(?:scope-[0-9a-f]+|\/?subscriptions\/[^/]+)\/?$/i.test(ref);
      const place = wholeSub ? window.FdaiParts.where.wholeName(ref) : (ref.split("/").pop() || opsTx("대상 미확인", "unknown target"));
      const known = OPS_CLOUD_FINDING_TEXT.find(([rx]) => rx.test(sig))?.[1];
      const base = (o) => ({
        place, tierLabel: ["점검 · 사전 신호", "Check · Early signal"], tone: "sre", exposure: "internal", expLabel: opsTx("노출 여부 미확인", "Exposure not checked"),
        nextAction: "configuration-baselines", nextLabel: opsTx("설정 기준 이탈 보기", "Open configuration baselines"), limitation: "", ...o,
      });
      if (known) {
        const code = String(f.observation || "").match(/\(([\w:.-]+)\)\s*$/)?.[1] || "";
        const name = opsReasonText(code) || opsRuleText(signal);
        const tagged = /^missing_required_tag:/i.test(code);
        return base({
          tier: /private-|purge-|managed-identity/.test(sig) ? "latent" : "predictive",
          tierLabel: known.tierLabel,
          tone: known.tone,
          ...(known.exposed ? { exposure: "exposed", expLabel: "외부 노출" } : {}),
          humanTitle: `${name} (${place})`,
          listHint: opsPair(known.why),
          evidence: opsPair(known.why),
          recommendedSteps: [
            tagged ? "" : opsPair(OPS_CHECK_FIRST),
            opsFixStep(code),
            opsTx("고친 뒤 다음 평가에서 항목이 사라지는지 확인하세요.", "After the fix, check that the next evaluation no longer lists this item."),
          ].filter(Boolean),
          ...(known.next === "detection-readiness"
            ? { nextAction: "detection-readiness", nextLabel: opsTx("탐지 수집 상태 보기", "Open detection readiness") }
            : {}),
        });
      }
      const policy = sig.match(/^azure-policy\.(.+)$/);
      const defender = sig.match(/^defender\.assessment\.(.+)$/);
      if (policy || defender) {
        const source = policy ? "Azure Policy" : "Defender for Cloud";
        let name;
        if (policy) {
          const ko = AZURE_POLICY_DEF_KO[policy[1]];
          name = ko
            ? opsTx(opsUnmetPolicyKo(ko), `${opsEnOf(ko)} not met`)
            : opsTx("Azure Policy 정책 미준수", "Azure Policy not met");
        } else {
          const slug = defender[1];
          const sentence = (slug.charAt(0).toUpperCase() + slug.slice(1).replace(/-/g, " "))
            .replace(/\bmicrosoft\b/gi, "Microsoft").replace(/\bdefender\b/gi, "Defender").replace(/\bazure\b/gi, "Azure").replace(/\bsql\b/gi, "SQL")
            .replace(/\bcspm\b/gi, "CSPM").replace(/\blinux\b/gi, "Linux").replace(/\bpostgresql\b/gi, "PostgreSQL").replace(/\bkey vault\b/gi, "Key Vault");
          const full = slug.length < 55 ? sentence : `${sentence}...`;
          name = opsTx(opsPostureTitleKo(sentence) || opsPostureTitleKo(`${sentence} be enabled`) || full, full);
        }
        const named = policy ? Boolean(AZURE_POLICY_DEF_KO[policy[1]]) : true;
        return base({
          tier: "latent",
          tierLabel: ["노출 · 보안 권장 미준수", "Exposure · Security recommendation"],
          humanTitle: `${name} (${place})`,
          listHint: opsTx(`${source}가 권장 설정과 다르다고 판정했습니다.`, `${source} reports a setting that differs from the recommendation.`),
          evidence: opsTx(`${source}가 이 대상의 설정이 권장 기준과 다르다고 판정했습니다.`, `${source} reports that a setting of this target differs from the recommendation.`),
          limitation: named ? "" : opsTx("정책 이름은 수집되지 않았습니다. 정책 ID는 추적 참조 ID에서 확인할 수 있습니다.", "The policy name was not collected. The policy ID is under Reference IDs."),
          recommendedSteps: [
            policy
              ? opsTx("Azure Portal의 Policy 규정 준수 화면에서 이 정책과 비준수 이유를 확인하세요.", "In the Azure portal, open Policy compliance and read why this policy is not met.")
              : opsTx("Azure Portal의 Defender for Cloud 권장 사항에서 해결 방법을 확인하세요.", "In the Azure portal, open the Defender for Cloud recommendation and read the remediation."),
            opsTx("의도한 설정이면 예외로 등록하고, 아니면 권장대로 바꾸세요.", "If the setting is intended, add an exemption. If not, change it as recommended."),
          ],
          nextAction: "alert-quality",
          nextLabel: opsTx("경보 신뢰도 보기", "Open alert quality"),
        });
      }
      const runtime = /restart|anomaly|spike/.test(sig);
      const nameKo = hRes(signal || "이상 감지 신호");
      const name = OPS_RULE_TEXT[signal] ? opsRuleText(signal) : opsTx(nameKo, opsEnOf(nameKo));
      return base({
        tier: "predictive",
        tierLabel: runtime ? ["점검 · 런타임 이상", "Check · Runtime"] : ["점검 · 사전 신호", "Check · Early signal"],
        tone: "human",
        humanTitle: `${name} (${place})`,
        listHint: opsTx("평소와 다른 동작이 관측되었습니다. 확인된 취약점은 아닙니다.", "Unusual behaviour was observed. It is not a confirmed vulnerability."),
        evidence: opsTx(`${place}에서 '${name}' 신호가 관측되었습니다.`, `The signal "${name}" was observed on the ${place}.`),
        limitation: opsTx("확인된 취약점은 아니며, 장애나 리소스 한계 때문일 수도 있습니다.", "It is not a confirmed vulnerability. A failure or a resource limit can also cause it."),
        recommendedSteps: runtime
          ? [
              opsTx("재시작한 워크로드의 로그와 최근 변경 내역을 확인하세요.", "Check the logs and recent changes of the workload that restarted."),
              opsTx("메모리 부족, 설정 오류, 요청 급증 중 무엇이 원인인지 구분하세요.", "Find out whether low memory, a configuration error or a request spike is the cause."),
            ]
          : [opsTx("대상의 현재 설정과 최근 변경 내역을 확인하세요.", "Check the current settings and recent changes of the target.")],
        nextAction: "incidents",
        nextLabel: opsTx("관련 장애 보기", "Open related incidents"),
      });
    }

    /** Names of the resources linked to a finding, read from "a --[link]--> b" records. */
    function opsLinkedResources(topologyHops, place) {
      const names = (Array.isArray(topologyHops) ? topologyHops : [])
        .flatMap((h) => String(h).split(/\s*--\[[^\]]*\]-->\s*/))
        .map((n) => n.trim())
        .filter((n) => n && n !== place && !/^scope-[0-9a-f]+$/i.test(n) && !/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(n));
      return [...new Set(names)];
    }

    /** Link button of an inspector or of its next-step row. */
    function opsNavLink(label, href, accent = false) {
      return domEl("a", { className: `cs-btn${accent ? " cs-btn-accent" : ""}`, href, attrs: { "data-action-surface": "navigate" }, text: label });
    }
    function opsAskAiButton(prompt, panel, id) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-action-surface": "chat" },
        text: opsTx("AI에게 물어보기", "Ask AI"),
        on: { click: () => openChatWithPrompt(prompt, { source_domain: "operations", source_panel: panel, entity_id: id }) },
      });
    }
    /** "20초 전" style age of a reading. */
    function opsAgeText(seconds) {
      const n = Number(seconds);
      if (!Number.isFinite(n) || n < 0) return "";
      return window.fdaiTime.ago(Date.now() - n * 1000);
    }

    /** What the drawer says about one collector, or one group of recorded events. */
    function opsDetectionView(cur) {
      const r = cur.raw || {};
      const name = opsTx(cur.name || cur.type, opsEnOf(cur.name || cur.type));
      const collector = opsTx(`${name.replace(/\s*수집기$/, "")} 수집기`, `${name.replace(/\s+collector$/i, "")} collector`);
      const reasons = (r.reason_codes || []).map((code) => opsTx(opsReasonKo(code) || hRes(code), OPS_REASON_TEXT[code]?.[1] || opsEnOf(hRes(code))));
      let summary;
      let rows;
      let steps = [];
      if (cur.kind === "group") {
        const total = Number(r.total) || 0;
        const done = Number(r.complete) || 0;
        const missing = total - done;
        summary = [
          total === 0
            ? opsTx(`${name}에서 수집한 기록이 아직 없습니다.`, `No record was collected from ${name} yet.`)
            : missing === 0
            ? opsTx(`${name}에서 수집한 기록 ${total.toLocaleString()}건에 필요한 정보가 모두 있습니다.`, `All ${total.toLocaleString()} records from ${name} hold the information that detection needs.`)
            : opsTx(`${name}에서 수집한 기록 ${total.toLocaleString()}건 중 ${missing.toLocaleString()}건에 빠진 정보가 있습니다.`, `${missing.toLocaleString()} of ${total.toLocaleString()} records from ${name} lack information.`),
          missing > 0 ? opsTx("정보가 빠진 기록에서는 이상을 놓칠 수 있습니다.", "A problem in those records can be missed.") : "",
        ];
        rows = [
          [opsTx("기록 종류", "Record type"), cur.stateType],
          [opsTx("정보가 모두 있는 기록", "Complete records"), total ? opsTx(`${done.toLocaleString()} / ${total.toLocaleString()}건 (${cur.pct}%)`, `${done.toLocaleString()} of ${total.toLocaleString()} (${cur.pct}%)`) : "-"],
          [opsTx("최근 기록", "Latest record"), opsWhen(Date.parse(r.last_recorded_at || "") || 0, r.last_recorded_at)],
          r.limitation ? [opsTx("확인된 제한", "Known limitation"), cur.limitationLabel] : null,
        ];
        if (missing > 0 || total === 0) steps = [opsTx("이 원천의 수집 권한과 진단 설정을 확인하세요.", "Check the collection permission and the diagnostic settings of this source.")];
      } else {
        const freshness = String(r.freshness_state || r.freshness || "").toLowerCase();
        const coverage = String(r.coverage || "").toLowerCase();
        const late = freshness === "stale" || freshness === "expired";
        const partial = coverage.startsWith("partial");
        const healthy = !late && (cur.stateTone === "live" || (partial && cur.stateLabel === "정상"));
        summary = [
          !healthy
            ? opsTx(`${collector}에 문제가 있습니다 (${cur.stateLabel}).`, `The ${collector} has a problem (${detWord(cur.stateLabel).toLowerCase()}).`)
            : partial
            ? opsTx(`${collector}는 정상으로 동작하지만, 대상의 일부만 관측합니다.`, `The ${collector} works, but it observes only part of its targets.`)
            : !r.updated_at
            ? opsTx(`${collector}는 정상으로 보고되지만, 마지막 갱신 시각이 없어 최신 상태인지는 알 수 없습니다.`, `The ${collector} reports no problem, but it has no update time, so it is not known whether it is up to date.`)
            : opsTx(`${collector}가 정상으로 동작하며 최신 상태입니다.`, `The ${collector} works and is up to date.`),
          !healthy || partial ? opsTx("관측하지 못한 부분에서 생긴 문제는 탐지되지 않습니다.", "A problem in the part that is not observed is not detected.") : "",
        ];
        rows = [
          [opsTx("관측 범위", "Coverage"), { ready: opsTx("전체 관측", "Full"), complete: opsTx("전체 관측", "Full") }[coverage] || detWord(cur.coverageLabel)],
          [opsTx("최근 갱신", "Last update"), r.updated_at ? opsWhen(Date.parse(r.updated_at) || 0, r.updated_at) : opsTx("기록 없음", "No record")],
          r.updated_at && Number.isFinite(r.age_seconds) ? [opsTx("화면을 열었을 때", "When this page loaded"), opsAgeText(r.age_seconds)] : null,
          typeof r.duration_ms === "number" && r.duration_ms > 0 ? [opsTx("수집에 걸린 시간", "Collection time"), opsFormatDurationMs(r.duration_ms)] : null,
          [opsTx("담당", "Owner"), r.owner_agent ? opsTx(hActor(r.owner_agent), opsEnOf(hActor(r.owner_agent))) : opsTx("기록 없음", "No record")],
          reasons.length ? [opsTx("이유", "Reason"), reasons.join(", ")] : null,
        ];
        if (!healthy) steps = [opsTx("수집 권한과 대상 연결 상태를 확인하세요.", "Check the collection permission and the connection to the target."), opsTx("고친 뒤 최근 갱신 시각이 바뀌는지 확인하세요.", "After the fix, check that the last update time changes.")];
        else if (partial) steps = [opsTx("수집 범위 설정에서 빠진 대상이 있는지 확인하세요.", "Check the collection scope for targets that are left out.")];
      }
      return {
        title: cur.kind === "group" ? opsTx(`${name} 수집 기록`, `Records from ${name}`) : name,
        badge: { text: detWord(cur.badgeLabel || cur.stateLabel), tone: detNeedsCheck(cur) && cur.stateTone === "live" ? "sre" : cur.stateTone || "neutral" },
        meta: cur.kind === "group" ? opsTx("수집 기록", "Collected records") : opsTx("데이터 수집기", "Data collector"),
        summary: summary.filter(Boolean),
        facts: rows.filter(Boolean),
        next: steps.length ? { steps, links: [{ label: opsTx("수집 범위와 권한 보기", "Open collection scope and access"), href: "/settings/scope" }] } : null,
        refs: [[opsTx("원천 ID", "Source ID"), cur.rawId], [opsTx("이유 코드", "Reason codes"), (r.reason_codes || []).join(", ")]].filter((x) => x[1]),
        ask: steps.length
          ? opsTx(`데이터 수집기 '${name}'의 상태를 설명하고 보완할 방법을 알려 줘.`, `Explain the state of the data source "${name}" and how to improve it.`)
          : opsTx(`데이터 수집기 '${name}'가 어떤 탐지에 쓰이는지 설명해 줘.`, `Explain which detections use the data source "${name}".`),
      };
    }

    /** What the drawer says about one approval request: what was asked, what a decision does, and what is on record. */
    function opsApprovalView(cur) {
      const r = cur.raw || {};
      const ctx = r.approval_context || {};
      const blast = r.blast_radius || {};
      const kindId = opsApprovalKind(r);
      // A request with a finished dry run changes the resource for sure.
      const kind = kindId === "asked" && r.checks === "ready" ? { ...OPS_APPROVAL_KINDS.asked, say: OPS_APPROVAL_KINDS.real.say } : OPS_APPROVAL_KINDS[kindId];
      const checking = cur.pending ? opsChecksNote(r, Date.now()) : null;
      const named = OPS_OTHER_ACTION_NAMES[String(r.action_type || "").toLowerCase()] || OPS_ACTION_NAMES[String(r.action_type || "").toLowerCase()];
      const action = named ? opsTx(...named) : opsTx(cur.action, opsEnOf(cur.action));
      const cluster = blast.cluster ? String(blast.cluster) : "";
      const place = kindId === "rule"
        ? opsRuleText(r.rule_id)
        : opsPlaceName(String(r.target_resource_ref || "").split("/").pop()) || cluster || cur.targetHuman || "-";
      const app = String(r.target_resource_ref || "").match(/\/managedclusters\/([^/]+)\/namespaces\/([^/]+)\/deployments\//i);
      const type = app ? opsTx(`AKS 앱 · ${app[1]} 클러스터의 ${app[2]} 네임스페이스`, `AKS app · namespace ${app[2]} of cluster ${app[1]}`) : kindId === "rule" ? opsTx("판단 기준", "Decision rule") : cluster ? opsTx("AKS 클러스터", "AKS cluster") : /^scope-[0-9a-f]+$/i.test(r.target_resource_ref || "") ? opsTx("Azure 구독", "Azure subscription") : (r.target_resource_ref ? opsTx(hRes(r.target_resource_ref), opsEnOf(hRes(r.target_resource_ref))) : "");
      const status = String(r.status || "").toLowerCase();
      const ready = status === "approved_ready_to_execute";
      const approved = ready || status === "approve" || status === "approved";
      const closed = ["resolved", "completed", "closed", "cancelled"].includes(status);
      const rule = cur.askedBecause || (r.rule_id && !cluster && kindId !== "rule" ? opsRuleText(r.rule_id) : "");
      const because = cur.askedBecause || !cur.agentReason ? "" : opsTx(...cur.agentReason);
      const resources = Array.isArray(ctx.supporting_resources) ? ctx.supporting_resources : [];
      const summary = [
        checking
          ? opsTx(`${place}에 대한 '${action}' 요청을 확인하고 있습니다.`, `The request to run "${action}" on ${place} is being checked.`)
          : cur.pending
          ? opsTx(`${place}에 '${action}' 조치를 해도 되는지 결정이 필요합니다.`, `A decision is needed on the action "${action}" for ${place}.`)
          : cur.expired
          ? opsTx(`${place}에 대한 '${action}' 승인 요청이 기한 안에 결정되지 않아 자동으로 거부되었습니다.`, `The request to run "${action}" on ${place} was rejected automatically, because nobody decided in time.`)
          : approved
          ? opsTx(`${place}에 대한 '${action}' 요청이 승인되었습니다.`, `The request to run "${action}" on ${place} was approved.`)
          : closed
          ? opsTx(`${place}에 대한 '${action}' 요청은 승인이나 거절 없이 종료되었습니다.`, `The request to run "${action}" on ${place} was closed without an approval or a rejection.`)
          : opsTx(`${place}에 대한 '${action}' 요청이 거절되었습니다.`, `The request to run "${action}" on ${place} was rejected.`),
        cur.pending
          ? opsTx(...(checking || kind.say))
          : ready
          ? opsTx("아직 실행하지 않았습니다.", "It has not been run yet.")
          : approved
          ? (kindId === "practice" ? opsTx("연습 질문이라 바뀐 리소스는 없습니다.", "It was a practice question, so no resource changed.") : opsTx("실행 결과는 실행 추적에서 확인하세요.", "Check the trace for the result of the run."))
          : opsTx("이 요청으로 바뀐 리소스는 없습니다.", "This request did not change any resource."),
        cur.pending ? cur.stillOpen || "" : "",
        cur.pending && Array.isArray(r.freezes) && r.freezes.length ? (opsHeldByWork(r.freezes) ? opsTx("지금 다른 사람이 이 리소스에서 작업하고 있습니다. 소유자가 승인해야 실행됩니다.", "Somebody works on this resource now. It runs only when an owner approves it.") : opsTx("지금은 동결 기간입니다. 소유자가 승인해야 실행됩니다.", "A freeze is active now. It runs only when an owner approves it.")) : "",
        cur.pending && r.freezes === null ? opsTx("변경 캘린더를 읽지 못해 동결 기간인지 알 수 없습니다.", "The change calendar could not be read, so it is not known whether a freeze is active.") : "",
      ];
      const back = opsRollbackText(r.rollback_ref) || ((ctx.rollback_steps || []).length ? [`되돌리는 절차 ${ctx.rollback_steps.length}단계`, `${ctx.rollback_steps.length} steps to undo it`] : null);
      const none = opsTx("기록 없음", "Not recorded");
      const oneWay = String(r.rollback_ref || "").toLowerCase() === "state_forward_only";
      const dryRun = opsTx(String(ctx.dry_run_summary || "").trim(), String(ctx.dry_run_summary_en || ctx.dry_run_summary || "").trim()) || (opsApprovalNotes(ctx).map((n) => opsTx(...n)).find((n) => /^(?:미리 실행해 본|The dry run)/.test(n)) || "");
      const guard = (name, said, tone = "live") => ({
        name, sub: said || none, missing: !said, check: !said,
        badge: said ? { text: tone === "live" ? opsTx("기록됨", "Recorded") : opsTx("주의", "Take care"), tone } : null,
      });
      // A new decision rule touches no resource, so only the record of it matters.
      const touches = kindId !== "rule";
      const safeguards = [
        ...(touches ? [
        guard(opsTx("멈추는 조건", "When it stops"), opsStopText(r.stop_condition) ? opsTx(...opsStopText(r.stop_condition)) : ""),
        guard(opsTx("되돌리는 방법", "Way back"), back ? opsTx(...back) : "", oneWay ? "sre" : "live"),
        guard(opsTx("Azure에서 증명", "Proof on Azure"), opsTx(...changeAbility(r.can_change || r.proof, r.proof)), r.proof?.on ? "live" : "sre"),
        guard(opsTx("영향 범위", "Reach"), opsImpactText(r.blast_radius) ? opsTx(...opsImpactText(r.blast_radius)) : ""),
        guard(opsTx("미리 실행해 본 결과", "Dry run"), dryRun),
        { ...guard(opsTx("대상 잠금", "Lock on the target"), ""), sub: opsTx("승인 요청에는 남기지 않는 항목입니다", "An approval request does not hold this"), check: false },
        ] : []),
        guard(opsTx("중복 실행 방지", "No double run"), r.idempotency_key ? opsTx("같은 요청을 두 번 실행하지 않도록 번호를 붙였습니다", "The request has a key, so it does not run twice") : ""),
        guard(opsTx("감사 기록", "Audit record"), r.audit_seq ? opsTx(`운영 이력 ${r.audit_seq}번`, `Audit record ${r.audit_seq}`) : ""),
      ];
      const choices = cur.pending ? [
        { name: opsTx("승인하면", "If you approve"), sub: cur.effect || opsTx(...kind.say) },
        { name: opsTx("거절하거나 그대로 두면", "If you reject it or do nothing"), sub: rule && !cur.askedBecause
          ? opsTx(`아무것도 바뀌지 않고 '${rule}' 문제가 남습니다. 기한이 지나면 자동으로 거부됩니다.`, `Nothing changes and the problem "${rule}" stays. The request is rejected when its time is over.`)
          : opsTx("아무것도 바뀌지 않습니다. 기한이 지나면 자동으로 거부됩니다.", "Nothing changes. The request is rejected when its time is over.") },
      ] : [];
      const steps = cur.pending
        ? []
        : cur.expired
        ? [rule
            ? opsTx("위반이 계속되면 다음 평가에서 새 승인 요청이 만들어지는지 확인하세요.", "If the violation is still there, check that the next evaluation creates a new request.")
            : opsTx("여전히 필요한 조치이면 새로 요청하세요.", "If the action is still needed, request it again.")]
        : ready
        ? [
            resources.length ? opsTx(`필요한 리소스 ${resources.length}개의 Terraform 계획을 검토하고 적용하세요.`, `Review and apply the Terraform plan for the ${resources.length} required resources.`) : "",
            (ctx.pending_binding_fields || []).length ? opsTx("적용 결과 값을 배포 묶음에 넣은 뒤 클러스터에 배포하세요.", "Add the resulting values to the deployment bundle, then deploy it to the cluster.") : "",
          ].filter(Boolean)
        : [];
      const quorum = Number(r.quorum_required) || 0;
      const names = (list) => (Array.isArray(list) ? list : []).map((f) => f.title || f.window_id).filter(Boolean).join(", ");
      const freezes = cur.pending && Array.isArray(r.freezes) ? r.freezes : [];
      const heldBy = opsWorkFacts(freezes, opsTx("진행 중인 작업", "Work in progress"));
      const letBy = names(r.during_freeze);
      const sev = r.severity ? opsTx(hCleanParens(hSev(r.severity)), opsEnOf(hCleanParens(hSev(r.severity)))) : "";
      const who = String(r.submitter_oid || "");
      return {
        frozen: freezes.length > 0, heldByWork: opsHeldByWork(freezes), checking: Boolean(checking), kindId, kind, action, place, type, summary: summary.filter(Boolean), rule, because, safeguards, choices, steps, resources,
        severity: sev,
        why: [
          rule ? (cur.askedBecause ? (kindId !== "asked" ? opsTx(`확인된 내용: ${rule}`, `What was found: ${rule}`) : opsTx(`요청한 사람이 적은 이유: ${rule}`, `Reason from the requester: ${rule}`)) : opsTx(`어긋난 기준: ${rule}`, `Rule that is not met: ${rule}`)) : "",
          because ? opsTx(`확인된 내용: ${because}`, `What was found: ${because}`) : "",
          cur.personReason ? opsTx(`요청한 사람이 적은 이유: ${cur.personReason}`, `Reason from the requester: ${cur.personReason}`) : "",
          ...(kindId === "manual" ? [] : opsApprovalNotes(ctx).map((n) => opsTx(...n))),
        ].filter(Boolean),
        facts: [
          [opsTx("바뀌는 내용", "Change"), cur.effect || (kindId === "rule" ? opsTx("FDAI의 판단 기준", "How FDAI decides") : checking ? opsTx("확인이 끝나면 여기에 나옵니다", "Shown here when the check is done") : ""), opsTx("요청에 자세한 변경 값이 없습니다", "The request does not hold the exact values")],
          [opsTx("심각도", "Severity"), sev, opsTx("요청에 심각도가 없습니다", "The request holds no severity")],
          [cur.pending ? opsTx("결정 기한", "Decide by") : cur.expired ? opsTx("만료 시각", "Expired at") : opsTx("원래 기한", "Original deadline"), cur.expiresAt ? formatEventClockWithDate(cur.expiresAt) : "", opsTx("요청에 기한이 없습니다", "The request holds no deadline")],
          [opsTx("필요한 승인", "Approvals needed"), quorum ? opsTx(`${quorum}명`, `${quorum} ${quorum === 1 ? "person" : "people"}`) + (freezes.length ? opsTx(quorum > 1 ? " (소유자 1명 포함)" : " (소유자)", quorum > 1 ? " (one of them an owner)" : " (an owner)") : "") : "", opsTx("요청에 인원이 없습니다", "The request does not say how many")],
          ...heldBy,
          ...(letBy ? [[opsHeldByWork(r.during_freeze) ? opsTx("작업 중에 허용한 사람", "Let through during the work by") : opsTx("동결 중에 허용한 사람", "Let through the freeze by"), [r.administrator, letBy].filter(Boolean).join(" · ")]] : []),
          [opsTx("요청한 쪽", "Asked by"), who === "system:control-loop" ? opsTx("자동 정책 점검", "Automatic policy check") : who ? r.submitter_oid_name || opsTx(hActor(who), opsEnOf(hActor(who))) : "", opsTx("요청에 이름이 없습니다", "The request holds no name")],
          ...(r.local_decision && r.local_decision.own_request ? [[opsTx("승인한 사람", "Approved by"), opsTx("요청한 본인 (소유자가 허용함)", "The person who asked (an owner allows it)")]] : []),
          [opsTx("요청 시각", "Requested at"), r.parked_at || r.updated_at ? opsWhen(Date.parse(r.parked_at || r.updated_at) || 0, r.parked_at || r.updated_at) : "", opsTx("시각이 기록되지 않았습니다", "No time was recorded")],
        ],
        refs: [
          [opsTx("승인 요청 번호", "Approval ID"), cur.id],
          [opsTx("대상 리소스 ID", "Target resource ID"), r.target_resource_ref],
          [opsTx("조치 코드", "Action code"), r.action_type],
          [opsTx("규칙 ID", "Rule ID"), r.rule_id],
          [opsTx("추적 번호", "Trace ID"), r.correlation_id],
          [opsTx("운영 이력 번호", "Audit record"), r.audit_seq ? `#${r.audit_seq}` : ""],
          [opsTx("되돌리기 코드", "Rollback code"), r.rollback_ref],
        ],
      };
    }

    /** Result of comparing the driver of a GPU node with the published NVIDIA vulnerabilities. */
    function opsGpuDriverText(cur) {
      const assess = cur.cveAssessment || {};
      const prov = cur.driverProvenance || assess.driver_provenance || {};
      const list = Array.isArray(assess.vulnerable_cves) ? assess.vulnerable_cves : [];
      const conflicts = (Array.isArray(prov.conflicting_sources) ? prov.conflicting_sources : [])
        .map((s) => `${s.source_provider || s.source_tier}: ${s.driver_version || "?"}`).join(", ");
      switch (String(assess.assessment_status || "")) {
        case "vulnerable_driver_branch":
          return opsTx(`이 드라이버에는 알려진 취약점 ${list.length}건이 있습니다.`, `This driver has ${list.length} known vulnerabilities.`);
        case "patched_driver_branch":
          return opsTx(`확인한 취약점 ${Number(assess.patched_checked_count || 0)}건은 이 드라이버에서 이미 고쳐졌습니다.`, `The ${Number(assess.patched_checked_count || 0)} checked vulnerabilities are already fixed in this driver.`);
        case "conflicting_evidence":
          return opsTx(`출처마다 드라이버 버전이 달라 판단하지 않았습니다${conflicts ? ` (${conflicts})` : ""}.`, `The sources report different driver versions, so no result is given${conflicts ? ` (${conflicts})` : ""}.`);
        case "stale_driver_evidence":
          return opsTx("드라이버 정보가 24시간 넘게 갱신되지 않아 판단하지 않았습니다.", "The driver data is more than 24 hours old, so no result is given.");
        default:
          return cur.driverVersion
            ? opsTx("드라이버 버전을 취약점 목록과 아직 비교하지 않았습니다.", "The driver version has not been compared with the vulnerability list yet.")
            : opsTx("드라이버 버전이 수집되지 않아 취약점이 있는지 알 수 없습니다.", "The driver version was not collected, so it is unknown whether it has vulnerabilities.");
      }
    }

    /** Reason code written in the title of a rule incident, such as "(purge_protection_disabled)". */
    function opsIncidentReason(rawTitle) {
      return String(rawTitle || "").match(/\(([a-z]+(?:_[a-z]+)+(?::[\w-]+)?)\)/)?.[1] || "";
    }

    /** "vm-a", or "vm-a and 2 more" when a problem hit several resources. Every screen names them this way. */
    function opsNameAndMore(name, count) {
      if (count <= 1) return name;
      if (!name) return opsTx(`리소스 ${count.toLocaleString("ko-KR")}개`, `${count.toLocaleString("en-US")} resources`);
      return opsTx(`${name} 외 ${(count - 1).toLocaleString("ko-KR")}개`, `${name} and ${(count - 1).toLocaleString("en-US")} more`);
    }

    /** The resource of an incident as { name, type, sub }. name is "" when the record names none. */
    function opsIncidentTarget(cur) {
      const raw = String(cur.rawResource || "");
      const count = Number(cur.resourceCount) || 1;
      const listed = String(cur.affectedText || "");
      const names = (listed.match(/\(([^()]*)\)\s*$/)?.[1] ?? listed).split(",").map((s) => s.trim())
        .filter((s) => s && !/^scope-/i.test(s) && !/[가-힣\s]/.test(s));
      const whole = /^scope-[0-9a-f]+$/i.test(raw) || /^\/subscriptions\/[^/]+\/?$/i.test(raw);
      const own = whole ? "" : leafResourceName(raw.replace(/^resource:/i, "")) || "";
      const first = own && !/^(?:inc-corr-|corr-|scope-)/i.test(own) ? own : names[0] || "";
      if (count > 1) return { name: opsNameAndMore(first, count), type: "", sub: names.slice(0, 5).join(", ") + (names.length && count > names.slice(0, 5).length ? opsTx(` 외 ${count - names.slice(0, 5).length}개`, ` and ${count - names.slice(0, 5).length} more`) : ""), ref: raw.replace(/^resource:/i, ""), href: "", many: true };
      if (whole) return { name: window.FdaiParts.where.wholeName(raw), ref: raw, type: "microsoft.resources/subscriptions", sub: opsTx("Azure 구독 전체", "The whole Azure subscription"), whole: true };
      const leaf = names[0] || leafResourceName(raw.replace(/^resource:/i, "")) || "";
      if (!leaf || /^(?:inc-corr-|corr-|scope-)/i.test(leaf)) return { name: "", type: "", sub: "" };
      const kind = /\/providers\//i.test(raw) || /^resource:/i.test(raw) ? hCleanParens(hRes(raw)) : "";
      const group = raw.match(/\/resource-?groups?\/([^/]+)/i)?.[1] || "";
      return {
        name: leaf,
        ref: raw.replace(/^resource:/i, ""),
        type: raw.match(/\/providers\/([^/]+\/[^/]+)/i)?.[1] || "",
        sub: [kind && kind !== leaf && !/[/:]/.test(kind) ? opsTx(kind, opsEnOf(kind)) : "", group ? opsTx(`리소스 그룹 ${group}`, `Resource group ${group}`) : ""].filter(Boolean).join(" · "),
      };
    }

    const OPS_ACT_STAGE = {
      privilege_gain: ["권한 얻음", "Gained access"], credential_read: ["키 읽음", "Read a key"], evidence_removal: ["로그 삭제", "Removed logs"],
      defense_evasion: ["보호 해제", "Removed protection"], data_access: ["데이터 접근", "Read data"],
    };
    const OPS_ACT_NAME = [
      [/roleAssignments\/write$/i, ["역할을 부여함", "Assigned a role"]],
      [/listCluster(?:Admin|User)Credential\/action$/i, ["AKS 접속 정보를 읽음", "Read the AKS credentials"]],
      [/storageAccounts\/listKeys\/action$/i, ["스토리지 계정 키를 읽음", "Read the storage account keys"]],
      [/(?:listKeys|listSecrets|listCredentials|regenerateKey)\/action$/i, ["접속 키를 읽음", "Read access keys"]],
      [/secrets\/(?:read|getSecret\/action)$/i, ["Key Vault 비밀 값을 읽음", "Read a Key Vault secret"]],
      [/workspaces\/delete$/i, ["Log Analytics 작업 영역을 지움", "Deleted a Log Analytics workspace"]],
      [/diagnosticSettings\/delete$/i, ["진단 로그 설정을 지움", "Deleted a diagnostic setting"]],
      [/\/delete$/i, ["리소스를 지움", "Deleted a resource"]],
      [/\/write$/i, ["설정을 바꿈", "Changed a setting"]],
    ];
    /** What one account did, read from the recorded chain "[actor=…; stage: operation on resource; …]", or null. */
    function opsIncidentActs(summary) {
      const text = String(summary || "");
      const actor = text.match(/^\[actor=([^;\]]+)/)?.[1]?.trim();
      if (!actor) return null;
      const list = [...text.matchAll(/([a-z_]+): (Microsoft\.\S+) on (\/subscriptions\/[^;\]]+)/gi)].map(([, stage, operation, resource]) => {
        const words = OPS_ACT_NAME.find(([form]) => form.test(operation));
        // A role assignment or a setting sits below the resource that it applies to.
        const owner = resource.trim().replace(/\/providers\/Microsoft\.(?:Authorization|Insights)\/.*$/i, "");
        return {
          stage: opsTx(...(OPS_ACT_STAGE[stage] || [hRes(stage), stage.replace(/_/g, " ")])),
          name: words ? opsTx(...words[1]) : operation,
          place: leafResourceName(owner), group: /\/providers\//i.test(owner) ? owner.match(/\/resourceGroups\/([^/]+)/i)?.[1] || "" : "",
          type: owner.match(/\/providers\/([^/]+\/[^/]+)/i)?.[1] || "", operation, resource: resource.trim(),
        };
      });
      return list.length ? { actor, list } : null;
    }

    /**
     * Read-only commands for an incident of a whole subscription or of one account, or "". Such an incident has no
     * single resource to show, so the commands read what was done around that time and the rights of the account.
     */
    function opsSubscriptionChecks(cur, subId) {
      const acts = opsIncidentActs(cur.openedSummary);
      const whole = /^(?:scope-[0-9a-f]+|\/subscriptions\/[^/]+\/?)$/i.test(String(cur.rawResource || ""));
      if ((!acts && !whole) || !/^[0-9a-f-]{36}$/i.test(subId)) return "";
      // The name comes from a record. Only a plain account name goes into a command that a person copies.
      const who = acts && /^[\w.@+#-]+$/.test(acts.actor) ? acts.actor : "";
      const from = cur.openedMs ? new Date(cur.openedMs - 7200000).toISOString().slice(0, 19) + "Z" : "";
      const span = from ? ` --start-time ${from}` : " --offset 1d";
      const shown = `--query "[].{time:eventTimestamp, who:caller, what:operationName.value, on:resourceId}" --output table`;
      return [
        who ? opsTx("# 이 계정이 그 무렵부터 한 일", "# What this account did from that time on") : opsTx("# 그 무렵부터 이 구독에서 바뀐 것", "# What changed in this subscription from that time on"),
        `az monitor activity-log list --subscription "${subId}"${who ? ` --caller "${who}"` : ""}${span} \\\n  ${shown}`,
        ...(who ? ["", opsTx("# 이 계정이 지금 가진 권한", "# The rights of this account now"), `az role assignment list --subscription "${subId}" --assignee "${who}" --all --output table`] : []),
      ].join("\n");
    }

    /** An incident in the parts of the detail drawer: summary, target, facts, cause, next step and IDs. */
    function opsIncidentView(cur, { plan, links }) {
      const resolved = cur.tone === "live" && !cur.isReclassified;
      const words = incidentWords(cur.openedTitle || cur.rawTitle);
      const target = opsIncidentTarget(cur);
      const code = opsIncidentReason(cur.rawTitle);
      const isPolicy = /^azure-policy\./i.test(cur.ruleId || "") || /^Azure Policy NonCompliant/i.test(cur.rawTitle || "");
      const isDefender = /^defender\.assessment\./i.test(cur.ruleId || "") || /^Microsoft Defender for/i.test(cur.rawTitle || "");
      const isRule = !words && (isPolicy || isDefender || cur.isRuleConfirmed || Boolean(code));
      const ruleName = hRule(cur.ruleId || "") || cur.title;
      const source = isPolicy ? ["Azure Policy 기준", "Azure Policy"] : isDefender ? ["Defender for Cloud 보안 권장 사항", "the Defender for Cloud security recommendation"] : [/기준$/.test(ruleName) ? `'${ruleName}'` : `'${ruleName}' 기준`, `the rule "${opsEnOf(ruleName)}"`];
      const what = words ? opsTx(...words.what)
        : isRule ? (target.whole ? opsTx(`Azure 구독이 ${source[0]}을 지키지 않습니다.`, `The Azure subscription does not meet ${source[1]}.`)
          : target.name ? opsTx(`${target.name}${target.many ? "가" : " 리소스가"} ${source[0]}을 지키지 않습니다.`, `${target.many ? target.name : `The resource ${target.name}`} ${target.many ? "do" : "does"} not meet ${source[1]}.`)
          : opsTx(`${source[0]}을 지키지 않는 리소스가 있습니다.`, `A resource does not meet ${source[1]}.`))
        : opsTx(cur.summary || cur.title, opsEnOf(cur.summary || cur.title));
      const end = OPS_INCIDENT_ENDINGS[cur.ending] || OPS_INCIDENT_ENDINGS.unknown;
      const outcome = cur.isReclassified
        ? opsTx("서비스에 영향을 준 장애가 아니라 규칙 위반이어서 발견 사항으로 재분류했습니다. 위반이 해결된 것은 아닙니다.", "This is a rule violation without service impact, so it is now a finding. The violation itself may still be open.")
        : resolved ? opsTx(...end.say) : "";
      const fix = opsFixStep(code);
      const steps = (resolved
        ? [opsTx(...end.next)]
        : [
            words ? opsTx(...words.next) : "",
            isRule && !/^missing_required_tag:/.test(code) ? opsPair(OPS_CHECK_FIRST) : "",
            words ? "" : fix || (plan?.inspectOnly
              ? opsTx("'확인 방법'의 명령으로 지금 상태를 확인하세요.", "Run the commands under \"How to check\" to see the present state.")
              : opsTx("'조치 방법'을 검토한 뒤 적용하세요.", "Review \"How to fix it\", then apply it.")),
            opsTx("조치한 뒤 다음 자동 수집이 끝나면 '상태 다시 확인'을 누르세요.", "After the next automatic collection, press \"Check the state again\"."),
          ]).filter(Boolean);
      const cause = cur.causeAnalyzed && cur.hypothesis && cur.hypothesis !== cur.summary ? opsTx(cur.hypothesis, opsEnOf(cur.hypothesis)) : "";
      const span = (ms) => (typeof incSpan === "function" ? incSpan(ms) : "");
      return {
        title: opsTx(cur.title, opsEnOf(cur.title)),
        badge: { text: cur.status, tone: resolved ? "live" : cur.isReclassified ? "neutral" : cur.sevKey === "critical" ? "critical" : "sre" },
        meta: cur.id,
        summary: [resolved ? opsTx(what.replace("알렸습니다.", "알렸던 장애입니다."), what) : what, outcome],
        targets: target.name ? [target] : [],
        facts: [
          [opsTx("심각도", "Severity"), { critical: opsTx("긴급", "Critical"), high: opsTx("높음", "High"), medium: opsTx("보통", "Medium"), low: opsTx("낮음", "Low") }[cur.sevKey] || ""],
          [opsTx("시작", "Started"), opsWhen(cur.openedMs, cur.time)],
          ...(cur.alertCount > 1 ? [[opsTx("묶인 경고", "Alerts in it"), opsTx(`${cur.alertCount}건`, String(cur.alertCount))]] : []),
          resolved
            ? [opsTx("끝난 시각", "Ended"), cur.closedMs ? opsWhen(cur.closedMs) : "", opsTx("끝난 시각이 남아 있지 않습니다", "No end time was recorded")]
            : [opsTx("이어진 시간", "Lasting"), cur.openedMs ? span(Date.now() - cur.openedMs) : ""],
          resolved && cur.closedMs && cur.openedMs ? [opsTx("걸린 시간", "Took"), span(cur.closedMs - cur.openedMs)] : null,
          code ? [opsTx("위반 내용", "What is wrong"), opsReasonText(code)] : null,
          [opsTx("찾은 방법", "Found by"), cur.origin === "운영자 수동 등록" ? opsTx("사람이 직접 등록", "Registered by a person") : cur.ruleLabelKo ? opsTx(cur.ruleLabelKo, opsEnOf(cur.ruleLabelKo)) : opsTx("자동 감지", "Automatic detection")],
          [opsTx("담당자", "Owner"), cur.owner, opsTx("아직 정하지 않았습니다", "nobody is named yet")],
          cur.agents?.length ? [opsTx("맡은 에이전트", "Agent in charge"), [...new Set(cur.agents.map(hActor))].map((name) => opsTx(name, opsEnOf(name))).join(", ")] : null,
          cur.exemption && incExceptionLine(cur) ? [opsTx("예외", "Exception"), `${incExceptionLine(cur).replace(/^(예외|Exception) /, "")}. ${incExceptionAlerts(cur.exemption)}`] : null,
        ].filter(Boolean),
        sections: cause ? [{ title: opsTx("원인", "Cause"), text: cause }] : [],
        next: { text: steps[0], steps, links: links || [] },
        refs: [
          [opsTx("장애 번호", "Incident number"), cur.id],
          [opsTx("추적 번호", "Tracking ID"), cur.correlationId],
          [opsTx("규칙 번호", "Rule ID"), cur.ruleId],
          [opsTx("대상 리소스 ID", "Resource ID"), cur.rawResource && cur.rawResource !== cur.correlationId ? maskSubscriptionIds(cur.rawResource) : ""],
          [opsTx("기록된 제목", "Recorded title"), cur.openedTitle || cur.rawTitle],
        ],
      };
    }

    /** Title, facts and summary of a live tile: what happened, to which resource, and what to do. */
    function opsLiveTileDetail(t, kind) {
      const raw = t.raw || {};
      const time = t.eventAt
        ? ["확인 시각", `${formatEventClockWithDate(t.eventAt)} (${formatEventFreshnessKo(t.eventAt)})`]
        : null;
      const sub = t.sub && t.sub !== "-" && t.sub !== "미지정" ? ["구독", window.FdaiParts.where.nameOf(t.sub) || hSub(t.sub)] : null;
      if (kind === "incident") {
        const name = String(t.humanTitle || "").replace(/^INC-\d+ · /, "");
        const wholeSub = /^(?:scope-[0-9a-f]+|\/subscriptions\/[0-9a-f-]+)$/i.test(String(raw.resource || ""));
        const scope = wholeSub && t.sub ? ` · ${hSub(t.sub)}` : "";
        const known = window.FdaiParts.where.nameOf(raw.resource);
        const place = wholeSub ? (known ? opsTx(`${known} (구독 전체)`, `${known} (whole subscription)`) : opsTx(`Azure 구독 전체${scope}`, `Whole Azure subscription${opsEnOf(scope)}`)) : opsTx(t.targetHuman, opsEnOf(t.targetHuman));
        const done = t.stage === 5;
        const lead = liveIncidentLead(raw, done);
        return {
          title: name,
          facts: [["영향 대상", place], wholeSub ? null : sub, ["심각도", raw.severity ? hSev(raw.severity) : opsTx("기록 없음", "Not recorded")], t.eventAt ? ["발생 시각", time[1]] : null],
          summary: lead ? opsTx(lead[0], lead[1]) : done
            ? opsTx("이 장애는 해결되어 종료되었습니다.", "This incident is resolved and closed.")
            : opsTx("아직 해결되지 않은 장애입니다.", "This incident is still open."),
        };
      }
      const opa = String(raw.reason || "").match(/t0_opa_eval:resources=(\d+),open=(\d+),\+(\d+),-(\d+),compliant=(\d+),abstained=(\d+)/i);
      if (opa) {
        const [checked, open, added, solved, ok, unsure] = opa.slice(1).map(Number);
        const cnt = (n) => opsTx(`${n.toLocaleString("ko-KR")}건`, n.toLocaleString("en-US"));
        return {
          title: opsTx("정기 정책 점검", "Scheduled policy check"),
          badge: !checked ? opsTx("대상 없음", "Nothing to check") : open ? opsTx(`위반 ${open}건`, `${open} ${open === 1 ? "violation" : "violations"}`) : opsTx("위반 없음", "No violations"),
          facts: checked
            ? [["점검한 리소스", opsTx(`${checked}개`, String(checked))], ["기준 위반", cnt(open)],
              added || solved ? ["지난 점검과 비교", opsTx(`새 위반 ${added}건, 해결 ${solved}건`, `${added} new, ${solved} resolved`)] : null,
              ["기준 충족", cnt(ok)], unsure ? ["정보가 부족해 판단하지 못함", cnt(unsure)] : null, time]
            : [time],
          summary: !checked
            ? opsTx("이번 점검에는 확인할 리소스가 없었습니다.", "There were no resources to check this time.")
            : open
              ? opsTx(`리소스 ${checked}개를 점검해 기준 위반 ${open}건을 확인했습니다.`, `Checked ${checked} ${checked === 1 ? "resource" : "resources"} and found ${open} ${open === 1 ? "violation" : "violations"}.`)
              : opsTx(`리소스 ${checked}개를 점검했고 위반은 없습니다.`, `Checked ${checked} ${checked === 1 ? "resource" : "resources"} and found no violations.`),
        };
      }
      if (kind === "azure_resource" || kind === "deleted_resource" || kind === "observer_source") {
        if (raw.resource_id) {
          const pair = opsAlertTarget(raw.resource_id);
          const leaf = t.target;
          const typeEn = opsEnOf(t.targetHuman);
          const gone = kind === "deleted_resource";
          const source = kind === "observer_source";
          const deployment = /(?:^|\/)deployments$/i.test(String(raw.resource_type || ""));
          const isGuid = /^[0-9a-f]{8}(?:-|…|\.)/i.test(leaf);
          return {
            title: isGuid ? opsTx(t.targetHuman, typeEn) : opsTx(`${leaf} · ${t.targetHuman}`, `${leaf} · ${typeEn}`),
            facts: [[source ? "데이터 원본" : "대상 리소스", isGuid ? opsTx(t.targetHuman, typeEn) : pair ? opsTx(pair[0], pair[1]) : leaf], sub, time],
            summary: gone
              ? opsTx("이 리소스가 Azure에서 삭제된 것을 확인했습니다.", "This resource was deleted from Azure.")
              : deployment
                ? opsTx("Azure 배포 작업의 기록입니다. 배포로 바뀐 리소스는 따로 표시됩니다. 지금 할 일은 없습니다.", "This is the record of an Azure deployment. The resources that it changed are listed on their own. Nothing to do now.")
              : source
                ? opsTx("이 데이터 원본에서 최신 상태를 가져왔습니다.", "The latest data was collected from this source.")
                : opsTx("이 리소스의 최신 상태를 Azure에서 가져와 목록에 반영했습니다. 문제가 생겼다는 뜻이 아닙니다.", "The latest state of this resource was read from Azure and saved to the inventory. This does not mean that something is wrong."),
          };
        }
      }
      if (kind === "audit_event" && raw.rule_id && !liveSignalRule(raw.rule_id) && raw.resource_name && /t0_evaluate/.test(raw.action_kind || "")) {
        const rule = hRule(raw.rule_id);
        const ruleKo = /기준$/.test(rule) ? `'${rule}'` : `'${rule}' 기준`;
        const cve = opsCveOfRule(raw.rule_id);
        const reason = opsReasonText(raw.reason);
        return {
          title: opsTx(t.humanTitle, `${raw.resource_name} · ${opsEnOf(rule)}`),
          facts: [reason ? [cve ? opsTx("찾은 방법", "Found by") : "위반 내용", reason] : null, ["대상 리소스", raw.resource_type ? opsTx(`${raw.resource_name} · ${hRes(raw.resource_type)}`, `${raw.resource_name} · ${opsEnOf(hRes(raw.resource_type))}`) : raw.resource_name],
            raw.severity ? ["심각도", hSev(raw.severity)] : null, time],
          summary: cve
            ? opsTx(`${raw.resource_name} 리소스에서 ${cve} 취약점이 발견되었습니다.`, `The vulnerability ${cve} was found on the resource ${raw.resource_name}.`)
            : opsTx(`${raw.resource_name} 리소스가 ${ruleKo}을 지키지 않습니다.`, `The resource ${raw.resource_name} does not meet the rule "${opsEnOf(rule)}".`),
        };
      }
      if (kind === "hil_approval") {
        const watchOnly = String(raw.mode || "").toLowerCase() === "shadow";
        const act = hAct(raw.action_type || raw.rule_id);
        return {
          title: t.humanTitle || t.title,
          facts: [["대상 리소스", t.targetHuman || t.target], [opsTx("제안한 조치", "Proposed action"), opsTx(act, opsEnOf(act))],
            raw.severity ? ["심각도", hSev(raw.severity)] : null, sub, time],
          summary: opsTx("조치하기 전에 사람의 승인을 기다리고 있습니다.", "This action waits for a person's approval.")
            + (watchOnly ? opsTx(" 관찰 모드라서 승인해도 리소스는 바뀌지 않습니다.", " In observation mode an approval does not change the resource.") : ""),
        };
      }
      const known = liveLeadText(raw.action_kind, raw.rule_id, raw.correlation_id);
      const lead = known ? opsTx(known[0], known[1]) : "";
      const incidentRecord = /^incident\./.test(raw.action_kind);
      const cause = raw.action_kind === "incident.open" && raw.rule_id ? (liveSignalRule(raw.rule_id) ? opsTx(...liveSignalRule(raw.rule_id)) : hRule(raw.rule_id)) : "";
      return {
        title: t.humanTitle || t.title,
        facts: [cause ? [opsTx("찾은 문제", "Problem"), cause] : lead && t.reason && (incidentRecord || !isAzureRule(raw.rule_id)) && !/^(?:에이전트가 남긴 기록입니다|A record that an agent made)/.test(t.reason) && !/deliberation/.test(raw.action_kind) ? [opsTx("확인한 것", "What was seen"), t.reason] : null, ["대상 리소스", t.targetHuman || t.target], raw.severity ? ["심각도", hSev(raw.severity)] : null, sub, time],
        summary: lead || t.reason || "",
      };
    }
