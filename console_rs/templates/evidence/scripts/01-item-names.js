// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- READABLE NAMES FOR RECORDED ITEMS (side panels and drawers) ---------------- */
    function evTargetNameKo(raw) {
      var t = String(raw || "").trim();
      var whole = /^(?:scope-[0-9a-f]{8,}|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$/i.test(t);
      return whole ? window.fdaiSubscriptionName?.(t) || "연결된 Azure 구독" : t;
    }

    /**
     * Splits a recorded finding title into a readable name, its target and the reason.
     * `known` is false when nothing in the title could be read, and `name` is then the recorded text.
     */
    function evFindingName(raw, summary) {
      var src = String(raw || "").trim();
      var affected = String(summary || "").match(/Affected resources \((\d+)\):\s*([^|]+)/i);
      var names = affected ? affected[2].split(",").map(function (n) { return n.trim(); }).filter(Boolean) : [];
      var total = affected ? Number(affected[1]) : 0;
      var out = { name: src, target: "", reason: "", ruleId: "", known: false };

      var rule = src.match(/^([a-z0-9_-]+(?:\.[a-z0-9_-]+)+)\s+-\s+(\S+)(?:\s+\(([^()]+)\))?/i);
      var policy = src.match(/^Azure Policy NonCompliant:\s*([0-9a-f-]{8,36})/i);
      if (rule) {
        out.ruleId = rule[1];
        out.reason = opsReasonKo(rule[3]);
        if (names.length === 0) names = [rule[2]];
        if (opsRuleNameKo(rule[1])) {
          out.name = opsUnmetPolicyKo(opsRuleNameKo(rule[1]));
          out.known = true;
        }
      } else if (policy) {
        var policyId = policy[1].toLowerCase();
        out.name = opsUnmetPolicyKo(AZURE_POLICY_DEF_KO[policyId] || ("Azure Policy (" + policyId.slice(0, 8) + ")"));
        out.known = true;
      } else {
        var tail = src.match(/^(.+?)\s*\(([^()]+)\)$/);
        var counted = tail ? tail[2].match(/^(\d+) resources?$/i) : null;
        if (counted) total = total || Number(counted[1]);
        else if (tail && names.length === 0 && /^[a-z0-9][a-z0-9._-]{2,}$/i.test(tail[2])) names = [tail[2]];
        if (tail && (counted || names.indexOf(tail[2]) !== -1)) out.name = tail[1];
        var posture = opsPostureTitleKo(out.name);
        if (posture) {
          out.name = posture;
          out.known = true;
        }
      }
      var first = evTargetNameKo(names[0]);
      out.target = total > 1 ? (first ? (first + " 외 " + (total - 1) + "개") : ("리소스 " + total + "개")) : first;
      return out;
    }

    /** `name · target` for a list row, or the recorded text when it cannot be read. */
    function evFindingLabel(raw, summary) {
      var f = evFindingName(raw, summary);
      return f.name + (f.target ? (" · " + f.target) : "");
    }

    /** Names an inline side panel after the selected item, in the panel head and for screen readers. */
    function evNameInspector(aside, label) {
      if (!aside) return;
      aside.setAttribute("aria-label", label);
      var head = aside.querySelector(":scope > .cs-float-inline-head .cs-float-inline-title");
      if (head) head.textContent = label;
    }

    /** Plain wording of one operations-history record for its side panel. The recorded text stays in the export. */
    function evAuditPlain(rec) {
      var isBundle = /\.rego$/i.test(String(rec.target || "").trim());
      var isCheck = /^control_loop\.t0_evaluate/i.test(rec.action || "");
      var ruleName = isBundle ? "" : (opsRuleNameKo(rec.ruleId) || rec.ruleLabel || (rec.ruleId ? hzRuleId(rec.ruleId) : ""));
      var target = isBundle ? "전체 정책 규칙" : (rec.targetLabel || (rec.target ? hzResourceType(rec.target) : ""));
      var out = {
        title: rec.title,
        summary: rec.summaryNote,
        status: isCheck ? "규칙 점검" : rec.status,
        rule: ruleName,
        target: target,
        action: rec.remediationLabel || rec.actionLabel || ""
      };
      if (isCheck) {
        var found = String(rec.summaryNote || "").match(/평가했습니다\.\s*(.+)$/);
        var why = found ? found[1].trim().replace(/^\((.+)\)$/, "$1").replace(/\s+\(/g, "(").replace(/^필수 태그 누락:\s*(.+)$/, "필수 태그 $1 없음") : "";
        why = opsReasonKo(why) || why;
        // A check without a stored problem, or one that found none, is not a problem.
        var clean = /^(?:compliant|resolved)|위반 (?:항목 )?없음|정책 준수|기준 충족/i.test(why);
        var held = /^abstain|보류|정보(?:가)? 부족/i.test(why);
        if (!why || why === "T0 정해진 규칙 평가") found = null;
        if (ruleName) out.title = ruleName + " 점검";
        out.summary = found && clean
          ? (target + "에서 위반을 찾지 못했습니다.")
          : found && held
          ? (target + "에 대한 정보가 부족해 판단을 보류했습니다.")
          : found
          ? (target + "에서 확인된 문제: " + why + ".")
          : (ruleName ? (target + " 점검을 마쳤습니다. 적용한 규칙: " + ruleName + ".") : rec.summaryNote);
        out.action = "점검만 함";
      } else if (isBundle && /^measurement\.control_loop/i.test(rec.action || "")) {
        out.title = "전체 정책 규칙 점검 완료";
        out.summary = "정책 규칙 점검을 마치고 그때의 운영 상태를 기록했습니다.";
        out.action = "상태 기록만 함";
      }
      return out;
    }
