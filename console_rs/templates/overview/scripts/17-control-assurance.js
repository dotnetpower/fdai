// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- CONTROL ASSURANCE ---------------- */
      const ovCtrlTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovCtrlCount = (n, unit = "건") => (typeof n === "number" ? ovCtrlTx(`${fmtNum(n)}${unit}`, fmtNum(n)) : "");
      let ovCtrlPick = "all";

      /** Names of the changes that FDAI proposes. The words are the ones of the approval screens. */
      const OV_ACTION_NAMES = {
        "remediate.tag-add": ["태그 추가", "Add a tag"],
        "remediate.subscription-tag-add": ["구독에 태그 추가", "Add a tag to the subscription"],
        "remediate.set-tls-policy": ["HTTPS와 TLS 보안 연결만 허용", "Allow only secure HTTPS and TLS connections"],
        "remediate.disable-public-access": ["공개 접근 끄기", "Turn off public access"],
        "remediate.enable-rbac": ["역할 기반 접근 켜기", "Turn on role-based access"],
        "remediate.enable-backup-protection": ["백업 보호 켜기", "Turn on backup protection"],
        "remediate.restrict-network-access": ["네트워크 접근 제한", "Restrict network access"],
        "remediate.enable-encryption": ["전송 암호화 켜기", "Turn on encryption in transit"],
        "remediate.enable-tde": ["데이터베이스 암호화 켜기", "Turn on database encryption"],
        "remediate.enable-purge-protection": ["영구 삭제 방지 켜기", "Turn on purge protection"],
        "remediate.enable-diagnostic-settings": ["진단 설정 켜기", "Turn on diagnostic settings"],
        "remediate.enable-zone-redundancy": ["영역 중복 켜기", "Turn on zone redundancy"],
        "remediate.assign-identity": ["관리 ID 부여", "Assign a managed identity"],
        "remediate.right-size-role": ["역할 권한 줄이기", "Reduce the permissions of a role"],
        "remediate.right-size": ["크기 줄이기", "Resize to fit the load"],
        "remediate.remove-orphan-resource": ["쓰지 않는 리소스 삭제", "Delete an unused resource"],
        "remediate.set-retention-policy": ["보존 기간 설정", "Set a retention period"],
        "ops.start-vm": ["가상 머신 시작", "Start the virtual machine"],
        "ops.deallocate-vm": ["가상 머신 중지", "Deallocate the virtual machine"],
        "ops.restart-service": ["서비스 다시 시작", "Restart the service"],
        "ops.scale-out": ["처리 용량 늘리기", "Scale out"],
        "ops.scale-in": ["처리 용량 줄이기", "Scale in"],
        "ops.failover-primary": ["예비 서버로 전환", "Fail over to the standby"],
        "remediate.add-waf-rule": ["WAF에 취약점 차단 규칙 추가", "Add firewall rules against a vulnerability"],
        "ops.rollback-container-app": ["이전 리비전으로 되돌리기", "Return to an earlier revision"],
        "ops.deploy-waf-gateway": ["WAF가 있는 Application Gateway 배포", "Deploy an application gateway with a firewall"],
        "tool.run-chaos-experiment": ["장애 대응 연습", "Run a resilience drill"],
      };
      function ovActionName(id) {
        const known = OV_ACTION_NAMES[String(id || "").toLowerCase()];
        if (known) return ovCtrlTx(...known);
        const ko = ovHumanize.remediationAction(id);
        const en = window.fdaiV1I18n?.translate?.(ko) || "";
        return ovCtrlTx(ko, en && !/[가-힣]/.test(en) ? en : String(id || "").replace(/^[a-z]+\./, "").replace(/[-_]/g, " "));
      }

      /** What each safety rule looks at, in the order of a change: allowed, undo, reach, effect, actor, bill. */
      const OV_CTRL_GUARDS = {
        policy_escape_zero_guard: {
          what: ["실행한 변경이 정책이나 승인으로 허용된 것인지 봅니다.", "Checks that every change that ran was allowed by a policy or by an approval."],
          rule: ["허용 없이 실행한 변경 0건", "No change without permission"], link: "audit",
        },
        rollback_rehearsal_guard: {
          what: ["조치를 제안할 때 되돌릴 방법까지 준비했는지 봅니다.", "Checks that a proposed change comes with a way to undo it."],
          rule: ["제안한 조치 전체", "Every proposed change"], link: "queue",
          todo: ["되돌릴 방법이 없는 조치는 승인하기 전에 백업이나 대체 방법이 있는지 직접 확인하세요.", "Before you approve a change without a way back, make sure that you have a backup or another way."],
        },
        effect_verification_guard: {
          what: ["실행한 뒤 문제가 실제로 사라졌는지 다시 확인합니다.", "Checks after a change that the problem is really gone."],
          rule: ["98% 이상", "98% or more"], link: "audit",
        },
        blast_radius_limit_guard: {
          what: ["실행하기 전에 영향받는 범위를 심사했는지 봅니다.", "Checks that the reach of a change was reviewed before it ran."],
          rule: ["실행한 변경 전체", "Every change that ran"], link: "rules",
        },
        unattributed_effect_guard: {
          what: ["Azure에서 바뀐 설정을 누가 바꿨는지 알 수 있는지 봅니다.", "Checks that it is known who changed a setting in Azure."],
          rule: ["98% 이상", "98% or more"], link: "resources",
          todo: ["누가 바꿨는지 모르는 변경은 변경 이력에서 시각을 확인한 뒤 Azure 활동 로그에서 찾으세요.", "For a change without a name, take its time from the change history and look it up in the Azure activity log."],
        },
        external_settlement_guard: {
          what: ["절감 조치가 실제 청구 금액을 줄였는지 대조합니다.", "Compares the saving of a change with the real bill."],
          rule: ["98% 이상", "98% or more"], link: "cost",
        },
      };
      const OV_CTRL_STATES = {
        pass: { ko: "충족", en: "Met", tone: "live" },
        warn: { ko: "확인 필요", en: "Needs a check", tone: "sre" },
        fail: { ko: "미충족", en: "Not met", tone: "sec" },
        "no-case": { ko: "판단할 대상 없음", en: "Nothing to judge", tone: "neutral" },
        "not-collected": { ko: "수집하지 않음", en: "Not collected", tone: "neutral" },
        "not-measured": { ko: "미측정", en: "Not measured", tone: "neutral" },
      };
      const ovCtrlStateOf = (g) => OV_CTRL_STATES[g.status] && g.status !== "not-measured" ? g.status : OV_CTRL_STATES[g.measurement] ? g.measurement : "not-measured";
      const ovCtrlGroupOf = (g) => ({ pass: "met", warn: "open", fail: "open" })[ovCtrlStateOf(g)] || "unknown";
      const ovCtrlName = (g) => ovCtrlTx(g.title, g.title_en || g.title);
      const ovCtrlDetail = (g) => ovCtrlTx(g.detail_ko || g.detail, g.detail || "");
      const ovCtrlWindow = () => ovCtrlTx(`최근 ${liveCtrlData?.window_days || 30}일`, `Last ${liveCtrlData?.window_days || 30} days`);

      const ovCtrlLinkTo = (kind) => ({
        audit: { label: ovCtrlTx("운영 이력에서 상세 확인", "See the audit record"), href: "/evidence/audit" },
        queue: ovPanelOff("hil-queue") ? null : { label: ovCtrlTx("승인 대기열 열기", "Open the approval queue"), href: "/operations/hil-queue" },
        rules: { label: ovCtrlTx("운영 규칙 정책에서 기준 확인", "See the rule in the rule catalog"), href: "/governance/rules" },
        resources: { label: ovCtrlTx("리소스 목록 열기", "Open the resources"), href: "/overview/resources" },
        cost: { label: ovCtrlTx("비용 거버넌스 열기", "Open cost governance"), href: "/overview/cost-governance?tab=outcomes" },
        gates: ovPanelOff("promotion-gates") ? null : { label: ovCtrlTx("자동화 적용 심사 열기", "Open the automation review"), href: "/governance/promotion-gates" },
      })[kind];

      const ovCtrlActionRows = (items) => (items || []).map((x) => ({ name: ovActionName(x.action_type), badge: { text: ovCtrlCount(x.count), tone: "neutral" } }));

      function ovCtrlOpenGuard(g, trigger) {
        const st = OV_CTRL_STATES[ovCtrlStateOf(g)];
        const say = OV_CTRL_GUARDS[g.code] || {};
        const measured = typeof g.value_pct === "number";
        const missing = g.code === "rollback_rehearsal_guard" ? liveCtrlData?.undo?.missing_by_action || [] : [];
        const open = ovCtrlGroupOf(g) === "open";
        return window.FdaiParts.drawer.open({
          id: `guard:${g.code}`,
          title: ovCtrlName(g),
          badge: { text: ovCtrlTx(st.ko, st.en), tone: st.tone },
          summary: `${say.what ? ovCtrlTx(...say.what) : ""} ${ovCtrlDetail(g)}.`.trim(),
          facts: [
            [ovCtrlTx("결과", "Result"), measured ? ovPctText(g.value_pct) : null, ovCtrlTx(st.ko, st.en)],
            [ovCtrlTx("지킨 건수", "Kept"), typeof g.kept === "number" && g.judged ? ovCtrlTx(`${fmtNum(g.judged)}건 중 ${fmtNum(g.kept)}건`, `${fmtNum(g.kept)} of ${fmtNum(g.judged)}`) : null, ovCtrlTx(st.ko, st.en)],
            [ovCtrlTx("기준", "Rule"), say.rule ? ovCtrlTx(...say.rule) : g.threshold],
            [ovCtrlTx("기간", "Period"), ovCtrlWindow()],
          ],
          sections: missing.length ? [{ title: ovCtrlTx("되돌릴 방법이 없는 조치", "Changes without a way back"), count: ovCtrlCount(missing.reduce((sum, x) => sum + Number(x.count || 0), 0)), list: ovCtrlActionRows(missing) }] : [],
          next: {
            text: open || g.measurement === "not-collected" ? ovCtrlTx(...(say.todo || ["기준을 지키지 못한 기록을 운영 이력에서 확인하세요.", "See in the audit record which changes did not keep the rule."]))
              : ovCtrlTx("할 일은 없습니다.", "Nothing needs to be done."),
            links: [ovCtrlLinkTo(say.link)].filter(Boolean),
          },
          refs: [[ovCtrlTx("기준 코드", "Rule code"), g.code]],
          context: { entity_kind: "metric" },
        }, trigger);
      }

      /** Proposed changes that wait: some are in the queue, the others wait for their turn. */
      function ovCtrlWaits(data) {
        const all = (data.control_path?.states || []).find((s) => s.state === "awaiting_approval")?.count;
        const queued = data.intervention_signals?.hil_pending;
        return { all: data.control_path ? Number(all || 0) : null, queued: typeof queued === "number" ? queued : null };
      }

      function ovCtrlOpenFigure(kind, trigger) {
        const data = liveCtrlData || {};
        const p = data.control_path || {};
        const sig = data.intervention_signals || {};
        const wait = ovCtrlWaits(data);
        const none = ovCtrlTx("미측정", "Not measured");
        const views = {
          ran: () => ({
            title: ovCtrlTx("실행한 변경", "Changes that ran"),
            badge: [ovCtrlCount(p.sent) || none, "neutral"],
            summary: p.sent ? ovCtrlTx(`${ovCtrlWindow()} 동안 제안한 조치 ${fmtNum(p.total)}건 중 ${fmtNum(p.sent)}건을 실행했습니다.`, `${ovCtrlWindow()}: ${fmtNum(p.sent)} of ${fmtNum(p.total)} proposed changes ran.`)
              : ovCtrlTx(`${ovCtrlWindow()} 동안 조치 ${fmtNum(p.total)}건을 제안했지만 실제로 바꾼 것은 없습니다. 지금은 감시만 합니다.`, `${ovCtrlWindow()}: FDAI proposed ${fmtNum(p.total)} changes and ran none. It only monitors for now.`),
            facts: [
              [ovCtrlTx("제안한 조치", "Proposed"), ovCtrlCount(p.total)], [ovCtrlTx("실행한 조치", "Ran"), ovCtrlCount(p.sent)],
              [ovCtrlTx("승인을 기다리는 조치", "Waiting for approval"), ovCtrlCount(wait.all)], [ovCtrlTx("장애 대응 연습", "Resilience drills"), ovCtrlCount(p.drills)],
            ],
            next: { text: ovCtrlTx("어떤 조치를 스스로 하게 할지는 자동화 적용 심사에서 정합니다.", "You decide in the automation review which changes may run."), links: [ovCtrlLinkTo("gates"), ovCtrlLinkTo("audit")].filter(Boolean) },
          }),
          waiting: () => ({
            title: ovCtrlTx("승인 대기", "Waiting for approval"),
            badge: [ovCtrlCount(wait.queued) || none, wait.queued ? "human" : "neutral"],
            summary: wait.queued === null ? ovCtrlTx("승인 대기열을 읽지 못해 몇 건인지 알 수 없습니다.", "The approval queue could not be read, so the number is not known.")
              : !wait.all && !wait.queued ? ovCtrlTx("승인을 기다리는 조치가 없습니다.", "Nothing waits for approval.")
              : ovCtrlTx(`승인 대기열에 ${fmtNum(wait.queued)}건이 있습니다. 한 번에 너무 많이 묻지 않도록 나머지는 차례를 기다립니다.`, `${fmtNum(wait.queued)} requests are in the approval queue. The others wait for their turn, so that you are not asked too much at once.`),
            facts: [
              [ovCtrlTx("대기열에 있는 요청", "In the queue"), ovCtrlCount(wait.queued)],
              [ovCtrlTx("차례를 기다리는 조치", "Waiting for their turn"), wait.all === null || wait.queued === null ? null : ovCtrlCount(Math.max(0, wait.all - wait.queued))],
              [ovCtrlTx("답 없이 기한 지남", "Expired without an answer"), ovCtrlCount(sig.hil_timeout_total)],
            ],
            sections: (p.waiting_by_action || []).length ? [{ title: ovCtrlTx("조치 종류별", "By kind of change"), count: ovCtrlCount(wait.all), list: ovCtrlActionRows(p.waiting_by_action) }] : [],
            next: wait.queued ? { text: ovCtrlTx("승인 대기열에서 급한 요청부터 결정하세요.", "Decide on the urgent requests first."), links: [ovCtrlLinkTo("queue")].filter(Boolean) } : null,
          }),
          missing: () => {
            const left = data.undo?.missing_by_action || [];
            const n = data.undo ? data.undo.total - data.undo.prepared : null;
            return {
              title: ovCtrlTx("되돌릴 방법이 없는 조치", "Changes without a way back"),
              badge: [ovCtrlCount(n) || none, n ? "sre" : "neutral"],
              summary: ovCtrlTx("제안할 때 원래대로 되돌리는 방법이 함께 기록되지 않은 조치입니다. 한 번 켜면 끌 수 없는 설정도 여기에 들어갑니다.", "These changes were proposed without a recorded way back. Settings that cannot be turned off again are counted here too."),
              facts: [
                [ovCtrlTx("되돌릴 방법 없음", "Without a way back"), ovCtrlCount(n)], [ovCtrlTx("조치 종류", "Kinds of change"), ovCtrlCount(left.length, "가지")],
                [ovCtrlTx("기간", "Period"), ovCtrlWindow()],
              ],
              sections: left.length ? [{ title: ovCtrlTx("조치 종류별", "By kind of change"), count: ovCtrlCount(n), list: ovCtrlActionRows(left) }] : [],
              next: n ? { text: ovCtrlTx("승인하기 전에 백업이나 복구 방법이 있는지 확인하세요.", "Before you approve one, check that a backup or another way to recover exists."), links: [ovCtrlLinkTo("queue")].filter(Boolean) } : null,
            };
          },
          stage: () => {
            const m = data.maturity || {};
            return {
              title: ovCtrlTx("감시로만 처리한 비율", "Handled without a change"),
              badge: [typeof m.shadow_share === "number" ? ovPctText(m.shadow_share * 100) : none, "neutral"],
              summary: ovCtrlTx("FDAI는 먼저 감시만 하면서 판단이 맞는지 기록합니다. 판단이 충분히 정확하면 심사를 거쳐 실행을 허용할 수 있습니다.", "FDAI first only watches and records whether its verdicts are right. When they are accurate enough, you can allow it to act after a review."),
              facts: [
                [ovCtrlTx("감시로만 처리", "Only watched"), ovCtrlCount(m.shadow_count)], [ovCtrlTx("실행까지 허용", "Allowed to act"), ovCtrlCount(m.enforce_count)],
                [ovCtrlTx("문제가 생겼을 때", "When something goes wrong"), m.recall_precedence ? ovCtrlTx("바로 감시 단계로 되돌립니다", "Goes back to watching at once") : null], [ovCtrlTx("기간", "Period"), ovCtrlWindow()],
              ],
              next: { text: ovCtrlTx("실행을 허용할 조치는 자동화 적용 심사에서 고르세요.", "Pick the changes that may run in the automation review."), links: [ovCtrlLinkTo("gates")].filter(Boolean) },
            };
          },
        };
        if (kind === "undo") {
          const guard = (data.guards || []).find((g) => g.code === "rollback_rehearsal_guard");
          return guard ? ovCtrlOpenGuard(guard, trigger) : false;
        }
        const view = views[kind]?.();
        return view ? window.FdaiParts.drawer.open({ ...view, id: `control-kpi:${kind}`, badge: { text: view.badge[0], tone: view.badge[1] }, context: { entity_kind: "metric" } }, trigger) : false;
      }

      function ovCtrlDrawGuards() {
        const data = liveCtrlData;
        if (!data || !window.FdaiParts) return;
        const parts = window.FdaiParts;
        const input = document.getElementById("ovCtrlGuardSearch");
        const q = input.value.trim().toLowerCase();
        const all = Array.isArray(data.guards) ? data.guards : [];
        const count = (key) => all.filter((g) => ovCtrlGroupOf(g) === key).length;
        document.getElementById("ovCtrlGuardSearchClear").hidden = !q;
        document.getElementById("ovCtrlResetFilterBtn").hidden = !q && ovCtrlPick === "all";
        document.getElementById("ovCtrlGuardMeta").textContent = ovCtrlTx(`${ovCtrlWindow()} · ${fmtNum(all.length - count("unknown"))}개 판단`, `${ovCtrlWindow()} · ${fmtNum(all.length - count("unknown"))} judged`);
        document.getElementById("ovCtrlGuardChips").replaceChildren(parts.chips({
          label: ovCtrlTx("안전 기준 상태", "State of the rules"),
          active: ovCtrlPick,
          items: [
            { key: "all", label: ovCtrlTx("전체", "All"), count: all.length },
            ...[["open", "확인 필요", "Needs a check"], ["met", "충족", "Met"], ["unknown", "판단 못 함", "Undecided"]].filter(([key]) => key === ovCtrlPick || count(key)).map(([key, ko, en]) => ({ key, label: ovCtrlTx(ko, en), count: count(key) })),
          ],
          onChange: (key) => { ovCtrlPick = key; ovCtrlDrawGuards(); },
        }));
        const order = { open: 0, met: 1, unknown: 2 };
        const rows = all.filter((g) => (ovCtrlPick === "all" || ovCtrlGroupOf(g) === ovCtrlPick)
          && (!q || [ovCtrlName(g), g.title, ovCtrlDetail(g), g.code].some((v) => String(v || "").toLowerCase().includes(q))))
          .map((g, i) => [g, i]).sort((a, b) => order[ovCtrlGroupOf(a[0])] - order[ovCtrlGroupOf(b[0])] || a[1] - b[1]).map(([g]) => g);
        const box = parts.list(rows.map((g) => {
          const st = OV_CTRL_STATES[ovCtrlStateOf(g)];
          return { badge: parts.badge(ovCtrlTx(st.ko, st.en), st.tone), title: ovCtrlName(g), sub: ovCtrlDetail(g), end: ovPctText(g.value_pct), onOpen: (n) => ovCtrlOpenGuard(g, n) };
        }), { empty: ovCtrlTx("조건에 맞는 안전 기준이 없습니다", "No rule matches") });
        box.classList.add("ov-ctrl-rows");
        document.getElementById("ovCtrlGuards").replaceChildren(box);
      }

      function applyLiveControlAssurance(data) {
        liveCtrlData = data;
        ovWithParts(() => {
          if (liveCtrlData !== data) return;
          const parts = window.FdaiParts;
          const none = ovCtrlTx("미측정", "Not measured");
          const p = data.control_path;
          const m = data.maturity;
          const undo = data.undo;
          const sig = data.intervention_signals || {};
          const wait = ovCtrlWaits(data);
          const undoPct = undo?.total ? (undo.prepared / undo.total) * 100 : null;
          document.getElementById("ovCtrlPeriod").textContent = `${ovCtrlWindow()} · ${ovScopeText(data)}`;
          document.getElementById("ovCtrlFigures").replaceChildren(...[
            { label: ovCtrlTx("실행한 변경", "Changes that ran"), value: p?.sent, unit: ovCtrlTx("건", ""), note: p ? ovCtrlTx(`제안 ${fmtNum(p.total)}건`, `${fmtNum(p.total)} proposed`) : "", onOpen: (n) => ovCtrlOpenFigure("ran", n) },
            { label: ovCtrlTx("승인 대기", "Waiting for approval"), value: wait.queued, unit: ovCtrlTx("건", ""), note: wait.all !== null && wait.queued !== null ? ovCtrlTx(`차례를 기다리는 조치 ${fmtNum(Math.max(0, wait.all - wait.queued))}건`, `${fmtNum(Math.max(0, wait.all - wait.queued))} wait for their turn`) : "", onOpen: (n) => ovCtrlOpenFigure("waiting", n) },
            { label: ovCtrlTx("되돌릴 방법 준비", "Undo is prepared"), value: ovPctText(undoPct).replace("%", "") || null, unit: "%", note: undo?.total ? ovCtrlTx(`제안 ${fmtNum(undo.total)}건 중 ${fmtNum(undo.prepared)}건`, `${fmtNum(undo.prepared)} of ${fmtNum(undo.total)} proposed changes`) : "", onOpen: (n) => ovCtrlOpenFigure("undo", n) },
            { label: ovCtrlTx("감시로만 처리", "Handled without a change"), value: typeof m?.shadow_share === "number" ? ovPctText(m.shadow_share * 100).replace("%", "") : null, unit: "%", note: m ? ovCtrlTx(`기록 ${fmtNum(m.total_events)}건`, `${fmtNum(m.total_events)} records`) : "", onOpen: (n) => ovCtrlOpenFigure("stage", n) },
          ].map(parts.figure));

          ovCtrlDrawGuards();

          const waiting = p?.waiting_by_action || [];
          const most = Math.max(...waiting.map((x) => x.count), 1);
          document.getElementById("ovCtrlWaitCount").textContent = ovCtrlCount(wait.all);
          document.getElementById("ovCtrlWaiting").replaceChildren(...(!p ? [ovKvRow(ovCtrlTx("상태", "State"), none)]
            : waiting.length ? waiting.map((x) => ovShareRow({ label: ovActionName(x.action_type), value: ovCtrlCount(x.count), pct: (x.count / most) * 100, color: "--sig-human" }))
              : [parts.state("empty", { title: ovCtrlTx("승인을 기다리는 조치가 없습니다", "Nothing waits for approval") })]));

          const missing = undo ? undo.total - undo.prepared : 0;
          document.getElementById("ovCtrlFirst").replaceChildren(parts.list([
            ...(wait.queued ? [{ title: ovCtrlTx("담당자 승인 대기", "Requests waiting for a decision"), sub: ovCtrlTx("승인하거나 거절하면 다음 조치를 묻습니다", "The next change is asked about after you decide"), end: ovCtrlCount(wait.queued), onOpen: (n) => ovCtrlOpenFigure("waiting", n) }] : []),
            ...(sig.baseline_violated ? [{ title: ovCtrlTx("기준선 규칙 위반", "Violated rules"), sub: sig.baseline_checked_at ? ovCtrlTx(`마지막 점검 ${ovHumanize.timestamp(sig.baseline_checked_at)}`, `Last check ${ovHumanize.timestamp(sig.baseline_checked_at)}`) : "", end: ovCtrlCount(sig.baseline_violated), href: "/overview/operating-outcomes" }] : []),
            ...(missing > 0 ? [{ title: ovCtrlTx("되돌릴 방법이 없는 조치", "Changes without a way back"), sub: ovCtrlTx("승인하기 전에 백업을 확인하세요", "Check the backup before you approve"), end: ovCtrlCount(missing), onOpen: (n) => ovCtrlOpenFigure("missing", n) }] : []),
          ], { empty: ovCtrlTx("먼저 확인할 일이 없습니다", "Nothing to check first") }));

          const share = (v) => (typeof v === "number" ? v * 100 : 0);
          document.getElementById("ovCtrlStage").replaceChildren(...(m ? [
            ovShareRow({ label: ovCtrlTx("감시만 함", "Only watches"), value: ovPctText(share(m.shadow_share)), pct: share(m.shadow_share), color: "--sig-auto" }),
            ovShareRow({ label: ovCtrlTx("실행까지 허용", "May act"), value: ovPctText(share(m.enforce_share)), pct: share(m.enforce_share), color: "--sig-live" }),
            ovKvRow(ovCtrlTx("문제가 생겼을 때", "When something goes wrong"), m.recall_precedence ? ovCtrlTx("바로 감시로 되돌림", "Back to watching at once") : none),
          ] : [ovKvRow(ovCtrlTx("상태", "State"), none)]));

          document.getElementById("ovCtrlPathCount").textContent = ovCtrlCount(p?.total);
          document.getElementById("ovCtrlPath").replaceChildren(...(p?.total ? [
            [ovCtrlTx("자동으로 처리", "Handled automatically"), p.auto, "--sig-auto"], [ovCtrlTx("승인 요청", "Asked for approval"), p.approval, "--sig-human"],
            [ovCtrlTx("보류 · 거부", "Held back or denied"), Number(p.deferred || 0) + Number(p.denied || 0), "--sig-sre"],
          ].map(([label, n, color]) => ovShareRow({ label, value: `${ovCtrlCount(n)} · ${ovPctText((n / p.total) * 100)}`, pct: (n / p.total) * 100, color }))
            : [ovKvRow(ovCtrlTx("상태", "State"), p ? ovCtrlTx("제안한 조치 없음", "Nothing was proposed") : none)]));

          const c = data.catalog_counts;
          document.getElementById("ovCtrlCatalog").replaceChildren(...(c ? [
            ovKvRow(ovCtrlTx("운영 규칙", "Rules"), ovCtrlCount(c.rules, "개")), ovKvRow(ovCtrlTx("정책 파일", "Policy files"), ovCtrlCount(c.policy_artifacts, "개")),
            ovKvRow(ovCtrlTx("할 수 있는 조치", "Kinds of change"), ovCtrlCount(c.action_types, "개")), ovKvRow(ovCtrlTx("외부 보안 기준 항목", "Items of security frameworks"), ovCtrlCount(c.framework_controls, "개")),
            ovKvRow(ovCtrlTx("코드로 확인한 시험 시나리오", "Test scenarios confirmed in the code"), ovCtrlTx(`${fmtNum(c.benchmark_validations)}개 중 ${fmtNum(c.benchmark_passed)}개`, `${fmtNum(c.benchmark_passed)} of ${fmtNum(c.benchmark_validations)}`)),
            ...(ovScopePicked(data) ? [createEl("p", "fp-figure-note", ovCtrlTx("이 기준과 절감액 청구서 대조는 모든 구독에 똑같이 적용됩니다.", "These rules and the comparison of savings with the bill cover all subscriptions."))] : []),
          ] : [ovKvRow(ovCtrlTx("상태", "State"), none)]));

          parts.drawer.onLink("control-assurance", (raw) => {
            const id = String(raw);
            const figure = id.match(/^control-kpi:(\w+)$/);
            if (figure) return ovCtrlOpenFigure(figure[1]);
            const code = id === "signal:unattributed" ? "unattributed_effect_guard" : id.replace(/^guard:/, "").replace(/:sidebar$/, "");
            const hit = (liveCtrlData?.guards || []).find((g) => g.code === code);
            return hit ? ovCtrlOpenGuard(hit) : false;
          });
        });
      }

      /** The screen without figures: still loading, or not measured. */
      function resetControlAssurance(msg, waiting) {
        liveCtrlData = null;
        ovWithParts(() => {
          if (liveCtrlData) return;
          const parts = window.FdaiParts;
          document.getElementById("ovCtrlFigures").replaceChildren(...[["실행한 변경", "Changes that ran"], ["승인 대기", "Waiting for approval"], ["되돌릴 방법 준비", "Undo is prepared"], ["감시로만 처리", "Handled without a change"]].map(([ko, en]) => parts.figure({ label: parts.tx(ko, en) })));
          ["ovCtrlPeriod", "ovCtrlGuardMeta", "ovCtrlWaitCount", "ovCtrlPathCount"].forEach((id) => { document.getElementById(id).textContent = ""; });
          document.getElementById("ovCtrlGuardChips").replaceChildren();
          document.getElementById("ovCtrlGuards").replaceChildren(waiting ? parts.loading(6) : parts.state("unavailable", { text: msg, onRetry: () => hydrateActivePanel("control-assurance", { force: true }) }));
          ["ovCtrlWaiting", "ovCtrlFirst", "ovCtrlStage", "ovCtrlPath", "ovCtrlCatalog"].forEach((id) => document.getElementById(id).replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured"))));
        });
      }

      document.getElementById("ovCtrlGuardSearch")?.addEventListener("input", ovCtrlDrawGuards);
      ["ovCtrlGuardSearchClear", "ovCtrlResetFilterBtn"].forEach((id) => document.getElementById(id)?.addEventListener("click", () => {
        const input = document.getElementById("ovCtrlGuardSearch");
        input.value = "";
        if (id === "ovCtrlResetFilterBtn") ovCtrlPick = "all";
        ovCtrlDrawGuards();
        input.focus();
      }));
      document.getElementById("ovCtrlChecklistBtn")?.addEventListener("click", () => {
        if (!liveCtrlData) return window.fdaiAnnounce?.(ovCtrlTx("아직 불러온 안전 기준이 없습니다.", "No safety rules are loaded yet."));
        const open = (liveCtrlData.guards || []).filter((g) => ovCtrlGroupOf(g) === "open");
        const wait = ovCtrlWaits(liveCtrlData);
        ovAddChecklistItem(open.length
          ? ovCtrlTx(`[안전 통제] ${open.map(ovCtrlName).join(", ")} 확인`, `[Safety] Check: ${open.map(ovCtrlName).join(", ")}`)
          : ovCtrlTx(`[안전 통제] 승인 대기 ${fmtNum(wait.queued)}건 확인`, `[Safety] Check ${fmtNum(wait.queued)} approval requests`), "/overview/control-assurance");
      });
      window.addEventListener("fdai:i18n-ready", () => { if (liveCtrlData) applyLiveControlAssurance(liveCtrlData); });

