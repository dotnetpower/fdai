// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- operational reports: the views and what opens in the detail drawer ---- */
    const RP_VIEWS = ["ops", "report", "mail", "login"];
    function rpShow(view, push) {
      const now = RP_VIEWS.includes(view) ? view : "ops";
      document.querySelectorAll("#evRepViews [data-rep-view]").forEach((tab) => {
        const on = tab.dataset.repView === now;
        tab.setAttribute("aria-selected", String(on));
        tab.tabIndex = on ? 0 : -1;
      });
      document.querySelectorAll("[data-rep-section]").forEach((s) => { s.hidden = s.dataset.repSection !== now; });
      if (push) window.FdaiUrlState?.set({ view: now === "ops" ? null : now }, { push: true });
    }
    (function bindReportViews() {
      const tabs = [...document.querySelectorAll("#evRepViews [data-rep-view]")];
      tabs.forEach((tab, i) => {
        tab.addEventListener("click", () => rpShow(tab.dataset.repView, true));
        tab.addEventListener("keydown", (ev) => {
          const step = { ArrowRight: 1, ArrowLeft: -1 }[ev.key];
          if (!step) return;
          ev.preventDefault();
          const next = tabs[(i + step + tabs.length) % tabs.length];
          rpShow(next.dataset.repView, true);
          next.focus();
        });
      });
      // An older link names one report of the list and has no view.
      const fromAddress = () => { const at = new URLSearchParams(location.search); rpShow(at.get("view") || (at.get("report_id") ? "report" : "")); };
      window.addEventListener("popstate", fromAddress);
      fromAddress();
    })();

    const rpWhen = (raw) => (parseIsoDateSafe(raw) ? gcWhen(raw) : evTr(String(raw || "-")));
    const rpReason = (gap) => (gcPage.en() ? gap.reason || gap.reason_ko : gap.reason_ko || gap.reason) || "";
    /** Where the things behind a number of a report are listed. */
    const RP_PLACES = [
      [/코드 보안|취약점|CVE/, "code-security", ["코드 보안 열기", "Open Code security"]],
      [/승인/, "hil-queue", ["승인 요청 열기", "Open Approvals"]],
      [/장애|안정성/, "incidents", ["장애 대응 열기", "Open Incidents"]],
      [/주의 항목|노출|사전 점검|설정 준수/, "configuration-baselines", ["구성 기준 점검 열기", "Open Configuration baselines"]],
      [/Entra/, "audit", ["운영 이력 열기", "Open the history"]],
      [/비용/, "cost-governance", ["비용 관리 열기", "Open Cost governance"]],
      [/모니터링|수집 캠페인/, "detection-readiness", ["탐지 커버리지 열기", "Open Detection coverage"]],
      [/자산|구독|범위|scope-/, "resources", ["리소스 열기", "Open Resources"]],
      [/웹 수집/, "browser-evidence", ["웹 수집 기록 열기", "Open Collected web pages"]],
      [/정기 이메일/, "reports", ["정기 메일 열기", "Open Scheduled mail"], { view: "mail" }],
      [/운영 이력|위변조|무결성|자동화 통제/, "audit", ["운영 이력 열기", "Open the history"]],
    ];
    function rpPlaces(...texts) {
      const found = RP_PLACES.find(([re]) => texts.some((t) => re.test(String(t || ""))));
      return found ? gcLinks({ panel: found[1], href: buildPanelItemUrl(found[1], "", found[3]), label: gcT(found[2]) }) : [];
    }
    const rpContext = () => ({ source_domain: "evidence", source_panel: "reports", entity_kind: "report", entity_id: repState.selectedId || "reports" });
    const rpReportName = () => evTr(REPORTS.find((r) => r.id === repState.selectedId)?.title || "");
    const rpOpen = (view, trigger) => window.FdaiParts.drawer.open({ context: rpContext(), ...view }, trigger);

    function rpOpenDecision(dec, trigger) {
      const waits = dec.kind === "승인 대기", incident = /INC-\d+/.exec(dec.title || "")?.[0];
      return rpOpen({
        title: evTr(dec.title),
        badge: { text: evTr(dec.kind), tone: "human" },
        summary: waits ? gcTx("승인할 때까지 FDAI는 아무것도 바꾸지 않습니다.", "FDAI changes nothing until this is approved.") : evTr(dec.reason),
        facts: [
          [gcTx("심각도", "Severity"), evTr(dec.severity), gcTx("기록이 없습니다", "Not recorded")],
          waits ? [gcTx("이유", "Reason"), evTr(dec.reason)] : null,
          [gcTx("영향", "Impact"), evTr(dec.impact), gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("담당", "Owner"), evTr(dec.owner)],
          [incident ? gcTx("생긴 때", "Opened at") : gcTx("기한", "Due"), rpWhen(dec.dueAt)],
        ].filter(Boolean),
        next: { text: waits ? gcTx("내용을 보고 승인하거나 거절하세요.", "Read it, then approve or reject it.") : incident ? gcTx("담당자를 정하고 원인을 확인하세요.", "Choose an owner and find the cause.") : gcTx("목록에서 급한 것부터 고칠 순서를 정하세요.", "Open the list and decide what to fix first."),
          links: waits ? rpPlaces("승인") : incident ? gcLinks({ panel: "incidents", href: buildPanelItemUrl("incidents", incident), label: gcTx("이 장애 대응하기", "Work on this incident") }) : rpPlaces(dec.title, dec.reason) },
      }, trigger);
    }
    /** Names of the records that a retention policy covers. The server sends the stored codes. */
    const RP_KEPT = {
      change_hint: ["변경 알림 기록", "Change notices"],
      full_observation: ["전체 조회 기록", "Full inventory reads"],
      partial_observation: ["일부 조회 기록", "Partial inventory reads"],
      relationship_observation: ["리소스 관계 기록", "Resource relations"],
      tombstone_candidate: ["삭제 여부를 확인하는 리소스 기록", "Resources that may be deleted"],
      confirmed_tombstone: ["삭제가 확인된 리소스 기록", "Resources confirmed as deleted"],
      oi16_synthetic_full_observation: ["시험용 조회 기록", "Test inventory reads"],
    };
    /** One check of a report in words a person knows; `code` keeps what the server sent. */
    function rpNamed(row) {
      const kept = RP_KEPT[row.owner];
      if (kept) {
        const stays = / \/ retain$/.test(row.result);
        return { ...row, code: row.item, item: gcT(kept), owner: gcTx("데이터 보관 정책", "Retention policy"), result: stays ? gcTx("자동으로 지우지 않음", "Never deleted automatically") : gcTx("기간이 지나면 자동 삭제", "Deleted after its time") };
      }
      const scope = /^scope-[0-9a-f]{8,}$/.test(row.item) && [...document.querySelectorAll("#evRepScope option")].find((o) => o.value === row.item);
      return scope ? { ...row, code: row.item, item: scope.textContent.replace(/\s*\([^()]*\)\s*$/, "") } : row;
    }
    function rpOpenCheck(row, trigger) {
      return rpOpen({
        title: evTr(row.item),
        meta: rpReportName(),
        facts: [
          [gcTx("결과", "Result"), evTr(row.result)],
          [gcTx("담당", "Handled by"), evTr(row.owner)],
          [gcTx("확인한 때", "Checked at"), rpWhen(row.asOf)],
        ],
        next: { text: gcTx("자세한 항목은 아래 화면에서 확인하세요.", "See the items on the screen below."), links: rpPlaces(row.item, row.owner) },
        refs: row.code ? [[gcTx("기록 이름", "Stored name"), row.code]] : [],
      }, trigger);
    }
    function rpOpenGap(gap, trigger) {
      return rpOpen({
        title: evTr(gap.area || "-"),
        badge: { text: evTr(gap.status || "미수집"), tone: "neutral" },
        summary: evTr(rpReason(gap)),
        facts: [
          [gcTx("언제까지", "When"), evTr(gap.priority || ""), gcTx("정하지 않았습니다", "Not set")],
          [gcTx("채우면 알 수 있는 것", "What it will show"), evTr(gap.expected_outcome || gap.expectedOutcome || ""), gcTx("기록이 없습니다", "Not recorded")],
        ],
        next: { text: evTr(gap.recommendation || ""), links: rpPlaces(gap.area) },
      }, trigger);
    }
    function rpOpenCard(card, trigger) {
      return rpOpen({
        title: evTr(card.area),
        meta: rpReportName(),
        summary: evTr(card.headline),
        facts: [
          [gcTx("자세한 수", "Details"), evTr(card.detail)],
          [gcTx("범위", "Scope"), evTr(card.scopeLabel), gcTx("기록이 없습니다", "Not recorded")],
          card.ratio == null ? null : [gcTx("비율", "Share"), card.ratioLabel ? evTr(card.ratioLabel) : gcPct(card.ratio, 1)],
        ].filter(Boolean),
        next: { text: gcTx("자세한 항목은 아래 화면에서 확인하세요.", "See the items on the screen below."), links: rpPlaces(card.area, card.headline) },
      }, trigger);
    }
    /** A scheduled report mail. */
    function rpOpenSchedule(item, words, trigger) {
      const state = words.state(item.last_run_status);
      const people = Array.isArray(item.recipients) ? item.recipients : [];
      const creator = words.creator?.(item) || "";
      return rpOpen({
        title: item.name || gcTx("이름 없는 일정", "Schedule without a name"),
        badge: item.enabled ? { text: state.text, tone: state.tone.replace("tone-", "") } : { text: gcTx("일시정지됨", "Paused"), tone: "neutral" },
        facts: [
          [gcTx("보고서", "Report"), words.report(item.report_id)],
          [gcTx("발송 주기", "Sent"), words.cadence(item)],
          [gcTx("다음 발송", "Next"), item.enabled ? rpWhen(item.next_run_at_utc) : gcTx("멈춤", "Paused")],
          [gcTx("집계 기간", "Period"), evTr(windowLabelKo(item.window || "7d"))],
          [gcTx("범위", "Scope"), evTr(hzShortSub(item.scope || "all"))],
          [gcTx("첨부 파일", "Attachments"), (item.attachments || []).map((a) => (a === "xlsx" ? "Excel" : a === "pptx" ? "PowerPoint" : "PDF")).join(", ")],
          item.report_id === "operations-security-live" ? [gcTx("이름 가림", "Names hidden"), item.hide_names ? gcTx("예", "Yes") : gcTx("아니오", "No")] : null,
          creator ? [gcTx("만든 사람", "Creator"), creator] : null,
          [gcTx("보고서 언어", "Language"), String(item.lang || "ko") === "en" ? "English" : gcTx("한국어", "Korean")],
        ].filter(Boolean),
        sections: [
          { title: gcTx("받는 사람", "Recipients"), count: gcNum(people.length), list: people.map((name) => ({ name })), empty: gcTx("받는 사람이 없습니다.", "Nobody receives it.") },
          { title: gcTx("최근 발송", "Latest mails"), list: (words.runs || []).filter((r) => r.schedule_id === item.id || r.schedule_name === item.name).slice(0, 10).map((r) => ({ name: rpWhen(r.executed_at_utc), sub: r.detail || "", badge: { text: words.state(r.status).text, tone: words.state(r.status).tone.replace("tone-", "") } })), empty: gcTx("아직 보낸 기록이 없습니다.", "Nothing was sent yet.") },
        ],
        refs: [[gcTx("일정 ID", "Schedule ID"), item.id], [gcTx("시간대", "Time zone"), item.timezone]],
        next: item.last_run_status === "failed" || item.last_run_status === "dry_run_unconfigured"
          ? { text: gcTx("메일 연결을 확인한 뒤 '지금 발송'으로 다시 보내세요.", "Check the mail connection, then choose Send Now to send it again."), links: gcLinks({ panel: "settings-integrations", label: gcTx("메일 연결 설정", "Set up mail"), href: "/settings/integrations#slGraphMailCard" }) }
          : item.last_run_status === "skipped_unmeasured" ? { text: gcTx("보고서에 넣을 측정값이 없었습니다. 데이터베이스 연결을 확인하세요.", "There was no measured data for the report. Check the database connection.") }
            : creator && item.enabled ? { text: gcTx("만든 사람의 계정은 더 쓸 수 없지만 메일은 계속 나갑니다. 필요한 보고서인지 확인하세요. 필요 없으면 목록에서 일시정지하거나 삭제하고, 계속 쓰려면 담당자가 새로 등록하세요.", "The creator's account can no longer be used, but the mails go on. Check whether the report is still needed. If not, pause or delete it in the list. To keep it, let the person in charge register it again.") } : null,
      }, trigger);
    }
    /** The login page of one web site as the browser saw it. */
    function rpOpenSite(site, words, trigger) {
      const sec = site.security_headers || {};
      const found = Array.isArray(site.findings) ? site.findings : [];
      const shot = site.capture_state === "captured" && site.screenshot_api_url;
      const LEVEL = { critical: ["긴급", "Critical", "sec"], high: ["높음", "High", "sec"], medium: ["보통", "Medium", "sre"], low: ["낮음", "Low", "neutral"] };
      return rpOpen({
        title: words.name(site),
        badge: words.badge(site),
        meta: site.display_host || site.target_url,
        summary: gcTx(site.verdict_ko, site.verdict_en) || "",
        facts: [
          [gcTx("접속 결과", "Response"), site.http_status ? `HTTP ${site.http_status}` : gcTx("응답 없음", "No answer")],
          [gcTx("응답 시간", "Response time"), site.latency_ms ? `${gcNum(site.latency_ms)} ms` : "", gcTx("측정하지 못했습니다", "Not measured")],
          [gcTx("보안 헤더", "Security headers"), gcTx(`${sec.total_count || 5}개 중 ${sec.passed_count || 0}개 설정됨`, `${sec.passed_count || 0} of ${sec.total_count || 5} set`)],
          [gcTx("Entra 로그인", "Entra sign-in"), site.sso_detected ? gcTx("사용함", "Used") : gcTx("확인되지 않음", "Not seen")],
          [gcTx("점수", "Score"), `${site.health_score}/100`],
          [gcTx("점검한 때", "Checked at"), rpWhen(site.captured_at_utc)],
        ],
        sections: [
          { title: gcTx("발견한 문제", "Problems found"), count: gcNum(found.length), list: found.map((f) => { const level = LEVEL[String(f.severity).toLowerCase()] || LEVEL.low; return { name: gcTx(f.message_ko || f.code, f.message_en || f.code), badge: { text: gcT(level), tone: level[2] } }; }), empty: gcTx("발견한 문제가 없습니다.", "No problem was found.") },
          { title: gcTx("로그인 화면", "Login page"), node: shot ? gcEl("a", { href: site.screenshot_api_url, target: "_blank", rel: "noopener noreferrer", className: "rp-shot" }, words.picture(site)) : null, empty: words.failure(site.capture_state) },
        ],
        next: { text: found.length ? gcTx("이 사이트의 담당자에게 발견한 문제를 알리세요.", "Tell the owner of this site what was found.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."), links: site.target_url ? [{ label: gcTx("대상 사이트 열기", "Open the site"), href: site.target_url }] : [] },
        refs: [[gcTx("주소", "Address"), site.target_url], [gcTx("리소스 유형", "Resource type"), site.resource_type], [gcTx("사진 지문", "Picture fingerprint"), site.screenshot_sha256]],
      }, trigger);
    }
    /** One bar of the chart of things to handle. */
    function rpOpenNumber(label, trigger) {
      const rep = REPORTS.find((r) => r.id === repState.selectedId);
      const bar = (rep?.charts?.risk_breakdown || []).find((b) => b.label === label);
      if (!bar) return false;
      const unread = bar.value == null;
      return rpOpen({
        title: evTr(label),
        meta: rpReportName(),
        facts: [
          [gcTx("지금", "Now"), unread ? "" : evTr(`${gcNum(bar.value)}${bar.unit || ""}`), gcTx("읽지 못했습니다", "Could not be read")],
          [gcTx("참고", "Note"), evTr(bar.note || ""), gcTx("기록이 없습니다", "Not recorded")],
        ],
        next: { text: gcTx("자세한 항목은 아래 화면에서 확인하세요.", "See the items on the screen below."), links: rpPlaces(label) },
      }, trigger);
    }
    /** The scheduled mails and the login checks run outside this script block. */
    window.fdaiReportUi = { show: rpShow, when: rpWhen, openSchedule: rpOpenSchedule, openSite: rpOpenSite, state: () => repState };
