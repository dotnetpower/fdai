    /* ---------------- READABLE NAMES FOR RECORDED ITEMS (side panels and drawers) ---------------- */
    function evTargetNameKo(raw) {
      var t = String(raw || "").trim();
      return /^(?:scope-[0-9a-f]{8,}|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$/i.test(t) ? "연결된 Azure 구독" : t;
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

    /** Recorded cause-analysis sentences in plain words. Text that is not recognised is returned as it is.
     *  `named` says that the rule name already stands right above the sentence, so it is not said again. */
    function evPlainCause(text, named) {
      var s = String(text || "").trim();
      var drift = s.match(/^config_drift control violated: rule '([^']+)'/i);
      if (drift && named) return "규칙 평가에서 이 문제가 확인됐습니다.";
      if (drift) return "규칙 평가에서 확인된 문제: " + (opsRuleNameKo(drift[1]) ? opsUnmetPolicyKo(opsRuleNameKo(drift[1])) : drift[1]) + ".";
      if (/직접 연결된 상태 전이·배포 변경 이력 미수집/.test(s)) return "이 사건과 직접 연결된 상태 변경·배포 기록이 없습니다.";
      if (/(?:correlation_id|사건 추적 번호) 및 .*불일치로 원인에서 배제/.test(s)) return "이 사건과 추적 번호도 리소스 연결 관계도 맞지 않아 원인에서 제외했습니다.";
      if (/^OPA Rego 결정론 규칙 평가로 검증됨/.test(s)) return "규칙 평가로 확인했습니다. 리소스는 변경하지 않았습니다.";
      return s
        .replace(/^인시던트 투영 이력 (\d+)건 관측/, "사건 기록 $1건")
        .replace(/^시각 (.+) 관측$/, "$1에 관측");
    }

    /** When an item was recorded. An item without `evidenceAt` belongs to the incident itself and has its time. */
    function evItemTimeText(item, caseTime, format) {
      if (!item || item.evidenceAt === undefined) return caseTime;
      return item.evidenceAt ? format(item.evidenceAt) : "기록되지 않음";
    }

    function evVerdictKo(verdict, recorded) {
      if (verdict === "refuted") return "원인 아님";
      if (verdict === "abstained") return "판단 보류";
      return recorded || "근거 확인";
    }

    /** Names an inline side panel after the selected item, in the panel head and for screen readers. */
    function evNameInspector(aside, label) {
      if (!aside) return;
      aside.setAttribute("aria-label", label);
      var head = aside.querySelector(":scope > .cs-float-inline-head .cs-float-inline-title");
      if (head) head.textContent = label;
    }

    /** Collapsed identifiers at the end of a side panel. Rows without a value are left out. */
    function evTrackingDetails(rows) {
      var shown = rows.filter(function (r) { return r[1] && r[1] !== "-"; });
      if (shown.length === 0) return null;
      return mk("details", { className: "drawer-tech-details" }, [
        mk("summary", null, [
          mk("span", { text: "추적 정보" }),
          mk("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
        ]),
        mk("div", { className: "drawer-tech-list" }, shown.map(function (r) { return makeTechRow(r[0], r[1]); }))
      ]);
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
        if (!why || why === "T0 결정론 규칙 평가") found = null;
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
