// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // <record-words>
    /* ---------------- PLAIN WORDS FOR RECORDED WORK (audit log and execution trace) ----------------
       A record keeps codes written for machines. This block turns one record into what a reader sees:
       a short title, one or two sentences, the outcome and, when it is needed, what to do.
       Every text is already in the reader's language. */
    /* The page sets its language before any script runs, but the English catalog comes last. A sentence
       written before that is written again once the catalog is there (evWordsEarly). */
    var evWordsEarly = false;
    function evTx(ko, en) {
      if (!window.__FDAI_I18N_CATALOG__) evWordsEarly = true;
      return String(document.documentElement.lang || "").toLowerCase().indexOf("en") === 0 ? en : ko;
    }

    /** Writes a screen again when it was filled before the English words had been loaded. */
    function evWhenWordsReady(rewrite) {
      window.addEventListener("fdai:i18n-ready", function () { if (evWordsEarly) rewrite(); });
    }

    /** Only the time of day (14:03:22), in the time zone the reader chose. */
    function evClock(raw) {
      var m = String(safeFormatTimezone(raw, "full")).match(/\b\d{1,2}:\d{2}(?::\d{2})?\b/);
      return m ? m[0] : safeFormatTimezone(raw, "full");
    }

    var EV_METRIC_NAMES = {
      cpupercentage: ["CPU 사용률", "CPU use", "%"],
      memorypercentage: ["메모리 사용률", "Memory use", "%"],
      available_memory_bytes: ["남은 메모리", "Free memory", "bytes"],
      clienterrors: ["클라이언트 오류", "Client errors", ""],
      servererrors: ["서버 오류", "Server errors", ""],
      serviceapilatency: ["서비스 응답 시간", "Service response time", "ms"],
      "observability.log-error-burst": ["로그 오류 급증", "Burst of log errors", ""]
    };

    function evMetricText(raw, value) {
      var unit = (EV_METRIC_NAMES[String(raw || "").toLowerCase()] || [])[2] || "";
      var n = Number(value);
      if (unit === "bytes" && Number.isFinite(n)) return (n / 1073741824).toFixed(1) + " GB";
      if (unit === "%") return value + "%";
      return unit ? value + " " + unit : String(value);
    }

    function evMetricName(raw) {
      var known = EV_METRIC_NAMES[String(raw || "").toLowerCase()] || opsLogSignal(raw);
      if (known) return evTx(known[0], known[1]);
      return String(raw || "").replace(/_/g, " ");
    }

    var EV_RECORD_REASONS = {
      reported_by_the_cloud_provider: ["Azure가 알려 준 문제", "Reported by Azure"],
      the_cloud_provider_no_longer_reports_it: ["Azure가 더 이상 이 문제를 알리지 않음", "Azure no longer reports it"],
      the_resource_was_deleted: ["리소스가 삭제됨", "The resource was deleted"],
      the_policy_check_now_passes: ["정책 점검을 통과함", "The policy check now passes"],
      no_rule_denied: ["어긋난 규칙 없음", "No rule was broken"],
      no_rule_matches_resource_and_signal_type: ["이 리소스와 신호에 맞는 규칙이 없음", "No rule fits this resource and signal"],
      its_content_does_not_match_its_hash: ["기록 내용이 저장할 때 남긴 확인 값과 다름", "The record does not match the check value stored with it"],
      the_newest_entry_of_the_last_check_is_missing: ["지난 점검 때 있던 기록이 지금은 없음", "A record of the last check is missing now"],
      the_oldest_entries_of_the_last_check_are_missing: ["지난 점검 때 있던 오래된 기록이 지금은 없음", "Old records of the last check are missing now"],
      a_repeated_signal_has_no_action: ["반복되는 신호에 정해진 조치가 없음", "A repeated signal has no action"],
      approval_expired: ["승인 기한이 지남", "The approval time ran out"]
    };

    /** Why something was recorded, as a short phrase, or "" when the stored text is a code nobody can read. */
    function evRecordReason(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var tag = s.match(/^missing_required_tag:\s*(.+)$/i);
      if (tag) return evTx("필수 태그 " + tag[1] + " 없음", "Required tag " + tag[1] + " is missing");
      var known = EV_RECORD_REASONS[s.toLowerCase()] || OPS_REASON_TEXT[s.toLowerCase()];
      if (known) return evTx(known[0], known[1]);
      if (opsReasonKo(s)) return evTr(opsReasonKo(s));
      var m = s.match(/^(\d+) configuration changes within one hour$/i);
      if (m) return evTx("1시간 안에 설정이 " + m[1] + "번 바뀜", m[1] + " configuration changes within one hour");
      m = s.match(/^delay is ([\d.]+) s, usually ([\d.]+) s$/i);
      if (m) return evTx("응답까지 " + m[1] + "초, 평소 " + m[2] + "초", "Took " + m[1] + " s, usually " + m[2] + " s");
      m = s.match(/^(.+) cost ([\d.]+) USD, usually ([\d.]+)$/i);
      if (m) return evTx(m[1] + " 비용 " + m[2] + " USD, 평소 " + m[3] + " USD", m[1] + " cost " + m[2] + " USD, usually " + m[3] + " USD");
      var log = opsLogReading(s);
      if (log) return evTx(log[0], log[1]);
      m = s.match(/^(\S+) is ([\d.]+), usually ([\d.]+)$/i);
      if (m) return evTx(evMetricName(m[1]) + " " + evMetricText(m[1], m[2]) + ", 평소 " + evMetricText(m[1], m[3]), evMetricName(m[1]) + " " + evMetricText(m[1], m[2]) + ", usually " + evMetricText(m[1], m[3]));
      m = s.match(/^(\S+) reaches ([\d.]+)% in ([\d.]+) hours?$/i);
      if (m) return evTx(evMetricName(m[1]) + "이 " + m[3] + "시간 안에 " + m[2] + "%에 이를 것으로 예상", evMetricName(m[1]) + " is expected to reach " + m[2] + "% within " + m[3] + " h");
      m = s.match(/^Resilience score ([\d.]+) of ([\d.]+)$/i);
      if (m) return evTx("복원력 점수 " + m[2] + "점 중 " + m[1] + "점", "Resilience score " + m[1] + " of " + m[2]);
      m = s.match(/^([\d.]+) of ([\d.]+) verdicts would be different now$/i);
      if (m) return evTx("지난 판정 " + m[2] + "건을 다시 확인해 " + m[1] + "건이 달라짐", m[1] + " of " + m[2] + " earlier decisions would be different now");
      if (/^anomaly on \S+$/i.test(s)) return evTx("평소와 다른 신호가 나타남", "An unusual signal appeared");
      var sentence = fdaiAgentSentence(s);
      if (sentence) return evTx(sentence[0], sentence[1]);
      if (/lock timeout/i.test(s)) return evTx("데이터베이스를 기다리다 시간이 초과됨", "Waiting for the database took too long");
      if (/postgres|SERROR/i.test(s)) return evTx("데이터베이스 오류", "A database error");
      if (/^[a-z0-9]+(?:[_.:-][a-z0-9*]+)+$/.test(s)) return "";
      return evTx(/[가-힣]/.test(s) ? s : "", s);
    }

    /** Readable name of a recorded finding, or "" when nothing readable is recorded. */
    function evFindingText(raw) {
      var src = String(raw || "").trim();
      if (!src) return "";
      var found = evFindingName(src);
      var ko = found.known || /[가-힣]/.test(found.name) ? found.name : "";
      if (!evTx("", "en")) return ko;
      var en = ko ? evTr(ko) : "";
      if (en && !/[가-힣]/.test(en)) return en;
      var plain = src.replace(/^Azure Policy NonCompliant:\s*/i, "").replace(/\s*\([^()]*\)$/, "");
      return /[가-힣]/.test(plain) || /^[0-9a-f-]{8,36}$/i.test(plain) ? evTx("", "Azure Policy is not met") : plain;
    }

    /** Title of an incident in the reader's language, or "" when nothing readable is recorded. */
    function evIncidentTitle(raw) {
      var known = incidentWords(raw);
      return known ? evTx(known.title[0], known.title[1]) : evFindingText(raw);
    }

    /** Name of the problem a rule looks for, or "" when neither the title nor the rule id is known. */
    function evRecordProblem(ruleTitle, ruleId) {
      var id = String(ruleId || "").trim().toLowerCase();
      if (id.indexOf("signal.") === 0) {
        if (id.indexOf("signal.drift") === 0) return evTx("짧은 시간에 반복된 변경", "Repeated changes in a short time");
        if (id.indexOf("signal.cost-anomaly") === 0) return evTx("비용 이상", "Unusual cost");
        if (id.indexOf("signal.resilience") === 0) return evTx("낮은 복원력", "Low resilience");
        if (id.indexOf("signal.capacity") === 0 || id.indexOf("signal.forecast") === 0) return evTx("용량 부족 예상", "Expected capacity shortage");
        if (id.indexOf("signal.detection-not-ready") === 0) return evTx("탐지 준비 부족", "Detection is not ready");
        return evTx("평소와 다른 신호", "Unusual signal");
      }
      // The same short words as the operating rules screen and the dashboard.
      if (typeof PROBLEM !== "undefined" && PROBLEM[id]) return evTx(PROBLEM[id][2][0], PROBLEM[id][2][1]);
      if (opsRuleNameKo(id)) return evTx(opsUnmetPolicyKo(opsRuleNameKo(id)), opsRuleNameEn(id).replace(/ (baseline|standard|policy)$/i, "") + (opsCveOfRule(id) ? "" : ": not met"));
      var said = reportedWords(ruleTitle);
      if (said) return evTx(said[0], said[1]);
      if (evFindingText(ruleTitle)) return evFindingText(ruleTitle);
      var policy = id.match(/^azure-policy\.([0-9a-f-]{36})$/);
      if (policy) return AZURE_POLICY_DEF_KO[policy[1]] ? evTr(opsUnmetPolicyKo(AZURE_POLICY_DEF_KO[policy[1]])) : evTx("Azure Policy 기준 미충족", "Azure Policy is not met");
      return "";
    }

    /** Name of the applied rule. An Azure policy that has no name here is not named by its id. */
    function evRuleText(ruleId, label) {
      var policy = String(ruleId || "").toLowerCase().match(/^azure-policy\.([0-9a-f-]{36})$/);
      if (policy) return AZURE_POLICY_DEF_KO[policy[1]] ? evNameOf(AZURE_POLICY_DEF_KO[policy[1]], "Azure Policy") : evTx("Azure Policy 기준", "Azure Policy");
      // A signal is what was seen, not a rule.
      if (!ruleId || /^signal\./i.test(ruleId)) return "";
      return opsRuleNameKo(ruleId) ? evTx(opsRuleNameKo(ruleId), opsRuleNameEn(ruleId)) : evNameOf(label || "", ruleId);
    }

    /** What each agent does, in words a reader knows. */
    var EV_AGENT_WORK = {
      saga: ["운영 이력", "Audit Ledger"], forseti: ["정책 판정", "Policy Judgment"], heimdall: ["이상 감지", "Anomaly Detection"],
      huginn: ["원천 수집", "Source Ingestion"], mimir: ["규칙 관리", "Rule Management"], var: ["승인 중재", "Approval Mediation"],
      thor: ["격리 실행", "Isolated Execution"], vidar: ["복구 검증", "Recovery Verification"], odin: ["총괄 조정", "Lead Orchestration"],
      bragi: ["대화 서술", "Dialogue Narration"], muninn: ["기억 저장", "Memory Store"], norns: ["회고 학습", "Retrospective Learning"],
      njord: ["비용 자문", "Cost Advisory"], freyr: ["용량 예측", "Capacity Forecasting"], loki: ["카오스 검증", "Chaos Verification"]
    };
    function evAgentText(name) {
      var n = String(name || "").trim();
      var work = EV_AGENT_WORK[n.toLowerCase()];
      return work ? n + " (" + evTx(work[0], work[1]) + ")" : n;
    }

    /** Name of the person in `field` of a record, or "" when an agent or a service is written there. */
    function evPersonText(rec, field) {
      var shared = typeof window === "object" ? window.fdaiV1Humanize : null;
      var account = (shared && shared.account && shared.account(rec && rec[field])) || "";
      return account && (rec[field + "_name"] || account);
    }

    /** Settings of the monitoring that people change in the Console, by their stored kind. */
    var EV_SETTING_NAMES = {
      egress_address: ["허용한 외부 주소", "Allowed internet address"], ai_model: ["승인한 AI 모델", "Approved AI model"],
      ai_sku: ["승인한 AI 배포 방식", "Approved AI deployment type"], ai_subscription: ["AI를 써도 되는 구독", "Subscription that may use AI"],
      ai_region: ["AI를 써도 되는 지역", "Region that may use AI"], emergency_account: ["비상 계정", "Emergency account"],
      slot_name: ["평소 쓰는 배포 슬롯", "Usual deployment slot"], web_job: ["평소 쓰는 WebJob", "Usual WebJob"],
      key_vault_caller: ["Key Vault를 읽는 계정", "Account that reads Key Vault"], egress_volume_mb: ["한 번에 나가면 알리는 양", "Amount leaving at once that alerts", " MB"],
      mass_delete: ["한꺼번에 지우면 알리는 개수", "Deletions at once that alert"], secret_reads: ["비밀을 연달아 읽으면 알리는 횟수", "Secret reads in a row that alert"],
      log_retention_days: ["감사 기록을 지켜야 하는 날수", "Days that audit records must be kept"], work_hours: ["업무 시간", "Working hours"],
      work_weekdays_only: ["쉬는 날", "Days off"]
    };
    var EV_SETTING_LISTS = {
      egress: ["허용한 외부 주소", "Allowed internet addresses"], ai: ["승인한 AI 사용", "Approved use of AI"], emergency: ["비상 계정", "Emergency accounts"],
      apps: ["평소 쓰는 앱 구성", "Usual app parts"], limits: ["알림 기준", "Alert limits"]
    };
    var EV_AZURE_SETTINGS = {
      entra: ["로그인 · 관리자 기록 받기", "Sign-in and admin logs"], resources: ["앱 · Key Vault · AI 서비스 기록 받기", "App, Key Vault and AI service logs"],
      flow: ["네트워크 흐름 기록 받기", "Network flow logs"], activity: ["구독 활동 로그 받기", "Activity log of subscriptions"], budget: ["구독 예산 알림", "Budget alerts of subscriptions"],
      defender: ["Defender 요금제", "Defender plan"], policy: ["Azure Policy로 위험한 설정 찾기", "Finding risky settings with Azure Policy"],
      access: ["FDAI 관리 ID의 권한", "Permissions of FDAI identities"], software: ["설치된 프로그램 읽기", "Reading installed programs"]
    };
    var EV_WORK_NAMES = {
      deploy: ["배포와 설정 변경", "deployments and setting changes"], key_read: ["키 읽기", "reading keys"], role_assignment: ["권한 부여", "role assignments"],
      disk_export: ["디스크 내보내기", "disk exports"], high_cost_compute: ["비싼 컴퓨팅 만들기", "creating expensive compute"]
    };

    /** A changed number as people read it: working hours are stored as 918 for 9 to 18. */
    function evSettingValue(kind, amount) {
      if (amount == null || amount === "") return "";
      var n = Number(amount);
      if (kind === "work_hours") return Math.floor(n / 100) + ":00~" + (n % 100) + ":00";
      if (kind === "work_weekdays_only") return n ? evTx("토요일과 일요일", "Saturday and Sunday") : evTx("없음", "None");
      return n + (EV_SETTING_NAMES[kind][2] || "");
    }

    /** Who asked and who decided, for records that hold a person. */
    function evPeopleFacts(e) {
      return [
        [evTx("요청한 사람", "Requested by"), evPersonText(e, "requested_by")],
        [evTx("결정한 사람", "Decided by"), evPersonText(e, "approver")]
      ];
    }

    var EV_ROLLBACK_WAYS = {
      scripted: ["정해진 절차로 되돌리기", "Undo by a prepared procedure"],
      pr_revert: ["변경 요청(PR) 되돌리기", "Revert the pull request"],
      snapshot_restore: ["저장해 둔 상태로 복원", "Restore a snapshot"],
      pitr: ["지정한 시점으로 복원", "Restore to a point in time"],
      state_forward_only: ["되돌릴 수 없음, 새 변경으로만 고침", "Cannot be undone, only fixed by a new change"]
    };

    /** Words of a dotted key, for English screens without a catalog entry: "compute.container-app-job". */
    function evKeyWords(raw) {
      var w = String(raw || "").trim().split(".").pop().replace(/[-_]+/g, " ").trim();
      return w ? w.charAt(0).toUpperCase() + w.slice(1) : "";
    }

    /** The Korean name in Korean, and in English the catalog name or the words of the key. */
    function evNameOf(ko, raw) {
      var en = evTx("", evTr(ko));
      return evTx(ko, en && !/[가-힣]/.test(en) ? en : evKeyWords(raw));
    }

    /** Name of a resource out of its reference. A whole subscription gets its own name when it is known. */
    function evRecordTarget(ref, label) {
      var s = String(ref || "").trim().replace(/^resource:/, "");
      if (/^(?:scope-[0-9a-f]{8,}|(?:\/?subscriptions\/)?[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$/i.test(s)) return window.fdaiSubscriptionName?.(s) || evTx("연결된 Azure 구독", "Connected Azure subscription");
      var known = EV_METRIC_NAMES[s.toLowerCase()];
      if (known) return evTx(known[0], known[1]);
      if (/(?:^|\/)\*\.rego$/.test(s)) return evTx("전체 정책", "All policies");
      if (s.indexOf("/") !== -1) return s.replace(/\/+$/, "").split("/").pop();
      var l = String(label || "").trim();
      return l && l !== "대상 미지정" && l !== "플랫폼 시스템" ? evNameOf(l, s) : (s && s !== "system" ? evNameOf(hzResourceType(s), s) : "");
    }

    /**
     * Plain words of one record.
     * rec: { kind, entry, target, ruleId, actionLabel, watchOnly }
     * Returns { title, summary, status, tone, next, facts } or null when the kind is not known here.
     */
    function evRecordWords(rec) {
      var kind = String((rec && rec.kind) || "").trim().toLowerCase();
      var e = (rec && rec.entry) || {};
      var on = rec.target || "";
      var why = evRecordReason(e.reason);
      var problem = evRecordProblem(e.rule_title, rec.ruleId) || why;
      var found = why || problem;
      // Without the name of the action the title ends after its first word, not with "조치 계획: 조치".
      var named = function (ko, en) { return evTx(ko, en) + (rec.actionLabel ? ": " + rec.actionLabel : ""); };
      var words = function (title, summary, status, tone, more) {
        return Object.assign({ title: title, summary: summary, status: status, tone: tone || "neutral", next: "", facts: [] }, more || {});
      };
      var noted = evTx("기록됨", "Recorded");
      var unchanged = rec.watchOnly ? evTx(" 관찰 전용이라 리소스는 바꾸지 않았습니다.", " The resource was not changed, because FDAI only watches.") : "";
      var agent = String(e.agent || (String(e.title || "").match(/^Agent (\S+) is /) || [])[1] || "");
      var route = String(e.gate_route || e.route || e.decision || "").toLowerCase();

      var place = evTx("관제 설정", "Monitoring settings");

      switch (kind) {
      case "agent.event":
        return words(evTx("이상 신호 수신", "Signal received"), on ? evTx(on + "에서 평소와 다른 신호를 받았습니다.", "An unusual signal came from " + on + ".") : evTx("평소와 다른 신호를 받았습니다.", "An unusual signal came in."), noted, "neutral", {
          facts: [[evTx("신호 종류", "Signal"), EV_METRIC_NAMES[e.resource_type] ? evMetricName(e.resource_type) : ""]]
        });
      case "agent.anomaly":
        return words(evTx("이상 징후 감지", "Unusual behaviour found"), (on ? evTx(on + "에서 평소와 다른 움직임을 찾았습니다.", on + " behaves differently from usual.") : evTx("평소와 다른 움직임을 찾았습니다.", "Something behaves differently from usual.")) + (why && !/^anomaly on/i.test(e.reason) ? " " + why + "." : ""), evTx("감지", "Found"), "sre");
      case "agent.cost-anomaly":
        return words(evTx("비용 이상 감지", "Unusual cost found"), evTx("평소보다 비용이 많이 나왔습니다.", "The cost is higher than usual.") + (why ? " " + why + "." : ""), evTx("감지", "Found"), "sre");
      case "agent.drift":
        if (e.kind === "resource_readiness") return words(evTx("리소스 준비 상태 확인", "Resource readiness checked"), evTx("리소스마다 문제를 감시하고 대응할 준비가 됐는지 확인했습니다.", "FDAI checked whether each resource is ready to be watched and handled."), evTx("점검함", "Checked"), "neutral");
        if (e.kind === "detection_readiness") return words(evTx("탐지 준비 상태 확인", "Detection readiness checked"), e.state === "ready" ? evTx("문제를 찾는 데 필요한 기록이 들어오고 있습니다.", "The records needed to find problems are arriving.") : evTx("문제를 찾는 데 필요한 기록이 일부 들어오지 않습니다.", "Some records needed to find problems are not arriving."), e.state === "ready" ? evTx("준비됨", "Ready") : evTx("준비 부족", "Not ready"), e.state === "ready" ? "live" : "sre");
        return words(evTx("반복된 설정 변경 감지", "Repeated changes found"), (on ? evTx(on + "의 설정이 짧은 시간에 여러 번 바뀌었습니다.", "The settings of " + on + " changed several times in a short time.") : evTx("설정이 짧은 시간에 여러 번 바뀌었습니다.", "Settings changed several times in a short time.")) + (why ? " " + why + "." : ""), evTx("감지", "Found"), "sre");
      case "agent.agent-health":
        if (e.state === "stopped") return words(evTx("에이전트 " + agent + " 멈춤", "Agent " + agent + " stopped"), evTx("에이전트 " + evAgentText(agent) + "의 응답이 끊겼습니다.", "Agent " + evAgentText(agent) + " no longer answered.") + (why ? " " + evTx("이유: ", "Reason: ") + why + "." : ""), evTx("멈춤", "Stopped"), "sre");
        if (e.state === "slower_than_usual") return words(evTx("에이전트 " + agent + " 느려짐", "Agent " + agent + " slowed down"), evTx("에이전트 " + evAgentText(agent) + "의 응답이 평소보다 늦었습니다.", "Agent " + evAgentText(agent) + " answered later than usual.") + (why ? " " + why + "." : ""), evTx("느림", "Slow"), "sre");
        return words(evTx("에이전트 " + agent + " 다시 동작", "Agent " + agent + " works again"), evTx("에이전트 " + evAgentText(agent) + "의 응답이 돌아왔습니다.", "Agent " + evAgentText(agent) + " answers again."), evTx("정상", "Working"), "live");
      case "agent.issue":
      case "agent.handoff-escalation": {
        var changed = String(e.title || "").match(/^Audit entry (\d+) was changed after it was written$/i);
        var handed = kind === "agent.handoff-escalation";
        if (changed) return words(evTx("감사 기록 #" + changed[1] + " 변경 의심", "Audit record #" + changed[1] + " may have been changed"), evTx("감사 기록 #" + changed[1] + "의 내용이 저장할 때 남긴 확인 값과 다릅니다.", "The content of audit record #" + changed[1] + " does not match the check value stored with it."), handed ? evTx("담당자에게 전달", "Handed to a person") : evTx("확인 필요", "Needs a check"), "sec", {
          next: evTx("해당 기록을 열어 내용이 실제로 바뀌었는지 확인하세요.", "Open that record and check whether its content really changed."), openSeq: Number(changed[1])
        });
        var gone = String(e.title || "").match(/^Audit entry (\d+) was removed after it was written$/i);
        if (gone) return words(evTx("감사 기록 #" + gone[1] + " 삭제 의심", "Audit record #" + gone[1] + " may have been removed"), evTx("지난 점검 때 있던 감사 기록 #" + gone[1] + "이 지금은 없습니다.", "Audit record #" + gone[1] + " existed at the last check and is missing now."), handed ? evTx("담당자에게 전달", "Handed to a person") : evTx("확인 필요", "Needs a check"), "sec", {
          next: evTx("백업에서 빠진 기록을 찾고, 누가 데이터베이스에서 지웠는지 확인하세요.", "Look for the missing records in a backup, and find out who removed them from the database.")
        });
        if (e.title === "The oldest audit entries were removed after they were written") return words(evTx("오래된 감사 기록 삭제 의심", "Old audit records may have been removed"), evTx("지난 점검 때 있던 오래된 감사 기록이 지금은 없습니다.", "Old audit records existed at the last check and are missing now."), handed ? evTx("담당자에게 전달", "Handed to a person") : evTx("확인 필요", "Needs a check"), "sec", {
          next: evTx("백업에서 빠진 기록을 찾고, 누가 데이터베이스에서 지웠는지 확인하세요.", "Look for the missing records in a backup, and find out who removed them from the database.")
        });
        if (agent) {
          var slow = /slower_than_usual/i.test(e.title);
          return words(slow ? evTx("에이전트 " + agent + " 지연을 담당자에게 전달", "Slow agent " + agent + " handed to a person") : evTx("에이전트 " + agent + " 멈춤을 담당자에게 전달", "Stopped agent " + agent + " handed to a person"),
            (slow ? evTx("에이전트 " + evAgentText(agent) + "의 응답이 평소보다 늦어 담당자에게 알렸습니다.", "Agent " + evAgentText(agent) + " answered later than usual, so a person was told.") : evTx("에이전트 " + evAgentText(agent) + "의 응답이 끊겨 담당자에게 알렸습니다.", "Agent " + evAgentText(agent) + " no longer answered, so a person was told.")) + (why ? " " + evTx("이유: ", "Reason: ") + why + "." : ""),
            evTx("담당자에게 전달", "Handed to a person"), "sre", { next: evTx("에이전트 현황에서 지금 동작하는지 확인하세요.", "Check on the agents screen whether it works now."), panel: "agents" });
        }
        return words(evTx("담당자 판단 요청", "A person has to decide"), (on ? evTx(on + "의 문제를 자동으로 판단할 수 없어 담당자에게 넘겼습니다.", "The problem of " + on + " could not be judged automatically, so it went to a person.") : evTx("자동으로 판단할 수 없어 담당자에게 넘겼습니다.", "It could not be judged automatically, so it went to a person.")) + (why ? " " + why + "." : ""), handed ? evTx("담당자에게 전달", "Handed to a person") : evTx("확인 필요", "Needs a check"), "human", {
          next: evTx("대상 리소스의 상태를 확인하고 조치할지 정하세요.", "Check the state of the resource and decide whether to act.")
        });
      }
      case "agent.action_run.planned":
        return words(named("조치 계획", "Change planned"), (found ? evTx("찾은 문제: " + found + ". 고칠 방법을 정했습니다.", "Problem: " + found + ". A way to fix it was chosen.") : evTx("고칠 방법을 정했습니다.", "A way to fix it was chosen.")) + unchanged, evTx("계획만 함", "Planned only"), "neutral");
      case "agent.action_run.awaiting_approval":
        return words(named("승인이 필요하다고 판단", "Approval needed"), (found ? evTx("찾은 문제: " + found + ". 고치려면 담당자의 승인이 필요합니다.", "Problem: " + found + ". A person has to approve the fix.") : evTx("고치려면 담당자의 승인이 필요합니다.", "A person has to approve the fix.")) + unchanged, evTx("승인 대기로 넘김", "Sent for approval"), "human", {
          next: evTx("승인 대기 화면에서 아직 결정할 것이 남았는지 확인하세요.", "Check on the approvals screen whether a decision is still open."), panel: "hil-queue"
        });
      case "agent.action_run.recommended":
        return words(named("권장 조치", "Recommended action"), (found ? evTx("찾은 문제: " + found + ". 고칠 방법을 권장 조치로 남겼습니다.", "Problem: " + found + ". The way to fix it was left as a recommended action.") : evTx("고칠 방법을 권장 조치로 남겼습니다.", "The way to fix it was left as a recommended action.")) + unchanged, evTx("권장", "Recommended"), "human", {
          next: evTx("운영 규칙 화면에서 고치는 방법을 확인하세요.", "See how to fix it on the operating rules screen."), panel: "rules"
        });
      case "agent.action_run.recorded":
        return words(named("조치 결과 기록", "Result recorded"), (found ? evTx("문제: " + found + ". 결정된 결과를 남겼습니다.", "Problem: " + found + ". The result was recorded.") : evTx("결정된 결과를 남겼습니다.", "The result was recorded.")) + unchanged, noted, "neutral");
      case "agent.action_run.superseded":
        return words(named("앞선 조치 요청 종료", "Earlier request closed"), evTx("같은 문제의 새 요청이 생겼거나 문제가 사라져 앞선 요청을 끝냈습니다.", "A newer request replaced this one, or the problem is gone.") + unchanged, evTx("종료", "Closed"), "neutral");
      case "agent.rollback":
        if (e.state === "unavailable") return words(evTx("되돌릴 방법 없음", "No way to undo"), (on ? evTx(on + "의 조치를 되돌릴 방법을 찾지 못했습니다.", "No way to undo the change on " + on + " was found.") : evTx("조치를 되돌릴 방법을 찾지 못했습니다.", "No way to undo the change was found.")) + unchanged, evTx("방법 없음", "Not available"), "sre", { facts: [[evTx("되돌리는 방법", "Way to undo"), EV_ROLLBACK_WAYS[e.contract] ? evTx(EV_ROLLBACK_WAYS[e.contract][0], EV_ROLLBACK_WAYS[e.contract][1]) : ""]] });
        return words(e.state === "prepared" || !e.state ? evTx("되돌릴 방법 준비", "Way to undo prepared") : evTx("되돌리기 기록", "Rollback recorded"), evTx("조치가 잘못될 때 되돌릴 방법을 미리 정해 두었습니다.", "A way to undo the change was prepared in case it goes wrong.") + unchanged, e.state === "prepared" ? evTx("준비만 함", "Prepared only") : noted, "neutral", { facts: [[evTx("되돌리는 방법", "Way to undo"), EV_ROLLBACK_WAYS[e.contract] ? evTx(EV_ROLLBACK_WAYS[e.contract][0], EV_ROLLBACK_WAYS[e.contract][1]) : ""]] });
      case "agent.prospective-lineage":
        return words(evTx("변경 영향 예측", "Effect of the change estimated"), evTx("조치하면 어떻게 될지 미리 계산했습니다.", "FDAI worked out what the change would do.") + unchanged, e.predicted_outcome === "succeeded" ? evTx("성공 예상", "Expected to work") : e.predicted_outcome ? evTx("실패 가능", "May fail") : noted, e.predicted_outcome && e.predicted_outcome !== "succeeded" ? "sre" : "neutral");
      case "agent.context-index": {
        var ended = { resolved_without_action: ["조치 없이 끝남", "Ended without a change"], agreed_in_shadow: ["제안에 동의함", "Proposal accepted"], succeeded: ["조치 성공", "Change worked"], failed: ["조치 실패", "Change failed"], rejected: ["제안 거절", "Proposal rejected"], rolled_back: ["되돌림", "Undone"], expired: ["승인 기한 지남", "Approval ran out"], unverified: ["효과 확인 못 함", "Effect not confirmed"] }[e.outcome];
        return words(evTx("처리 결과 정리", "Result of the case stored"), (problem ? evTx("문제: " + problem + ". ", "Problem: " + problem + ". ") : "") + evTx("다음에 참고하도록 처리 결과를 정리했습니다.", "The result was stored for later cases."), ended ? evTx(ended[0], ended[1]) : noted, e.outcome === "failed" ? "sre" : e.outcome === "succeeded" || e.outcome === "agreed_in_shadow" ? "live" : "neutral");
      }
      case "agent.state-snapshot":
      case "runtime.operational-state-recorded":
        return words(evTx("운영 상태 저장", "Operating state saved"), evTx("그때의 FDAI 운영 상태를 저장했습니다.", "The state of FDAI at that moment was saved."), noted, "neutral");
      case "agent.chaos-experiment":
        return words(evTx("복원력 실험 제안", "Resilience test proposed"), (on ? evTx(on + "에서 일부가 고장 나도 스스로 회복하는지 확인하는 실험을 제안했습니다.", "A test was proposed to see whether " + on + " recovers by itself from a partial failure.") : evTx("일부 고장에도 스스로 회복하는지 확인하는 실험을 제안했습니다.", "A test was proposed to see whether the resource recovers by itself from a partial failure.")) + (why ? " " + why + "." : ""), e.state === "proposed" ? evTx("제안만 함", "Proposed only") : noted, "neutral");
      case "agent.resilience-score":
        return words(evTx("복원력 점수 계산", "Resilience score worked out"), (on ? evTx(on + "의 고장 대비 수준을 점수로 냈습니다.", "FDAI scored how well " + on + " stands a failure.") : evTx("고장에 얼마나 잘 버티는지 점수를 냈습니다.", "FDAI scored how well the resource stands a failure.")) + (why ? " " + why + "." : ""), Number.isFinite(Number(e.score)) && e.score !== "" && e.score != null ? evTx(e.score + "점", e.score + " points") : noted, Number(e.score) < 50 ? "sre" : "neutral");
      case "agent.capacity-forecast":
        return words(evTx("용량 부족 예상", "Capacity shortage expected"), (on ? evTx(on + "의 용량이 곧 부족해질 것으로 보입니다.", on + " may soon run out of capacity.") : evTx("용량이 곧 부족해질 것으로 보입니다.", "The resource may soon run out of capacity.")) + (why ? " " + why + "." : ""), evTx("예상", "Forecast"), "sre");
      case "agent.retrieval-validation":
        return words(evTx("검색 근거 확인", "Search evidence checked"), evTx("답변에 쓰는 자료를 제대로 찾는지 확인했습니다.", "FDAI checked whether it finds the right sources for its answers."), evTx("점검함", "Checked"), "neutral");
      case "agent.policy":
        return words(evTx("정책 초안 기록", "Policy draft recorded"), e.state === "draft_needs_author" ? evTx("새 정책 초안을 만들었습니다. 사람이 내용을 완성해야 쓸 수 있습니다.", "A new policy draft was made. A person has to finish it before it is used.") : e.state === "refused" ? evTx("근거가 부족해 정책 초안을 받아들이지 않았습니다.", "The policy draft was refused, because its evidence was not good enough.") : evTx("정책 초안을 기록했습니다.", "A policy draft was recorded."), e.state === "draft_needs_author" ? evTx("작성 필요", "Needs an author") : noted, e.state === "draft_needs_author" ? "human" : "neutral");
      case "agent.rule-candidate":
        return words(evTx("새 규칙 후보", "New rule candidate"), evTx("앞으로 쓸 만한 규칙을 찾았습니다.", "FDAI found a rule that may be useful.") + (why ? " " + evTx("이유: ", "Reason: ") + why + "." : ""), evTx("후보", "Candidate"), "neutral");
      case "agent.verdict":
        return words(evTx("판정 기준 재확인", "Earlier decisions checked again"), (why || evTx("지난 판정을 다시 확인했습니다", "Earlier decisions were checked again")) + ".", evTx("점검함", "Checked"), "neutral");
      case "control_loop.t0_evaluate":
        if (!e.kind && !e.rule_title) return null;
        return words(evTx("규칙 점검: ", "Rule check: ") + (problem || evTx("이름 없는 규칙", "unnamed rule")),
          (e.reason === "reported_by_the_cloud_provider" ? evTx("Azure가 알려 준 문제입니다. ", "Azure reported this problem. ") : why && why !== problem ? why + ". " : (on ? evTx(on + "에서 찾은 문제입니다. ", "Found on " + on + ". ") : "")) +
          (route === "hil" ? evTx("고치려면 담당자의 승인이 필요합니다.", "A person has to approve the fix.") : route === "compliant" ? evTx("지금은 기준을 지키고 있습니다.", "The resource meets the rule now.") : evTx("자동으로 조치하지 않기로 했습니다.", "FDAI decided not to act on its own.")),
          route === "hil" ? evTx("승인 필요", "Needs approval") : route === "compliant" ? evTx("기준 충족", "Meets the rule") : evTx("조치 안 함", "No change"), route === "hil" ? "human" : route === "compliant" ? "live" : "neutral");
      case "control_loop.t1_evaluate":
        return words(evTx("비슷한 과거 사례 확인", "Similar earlier cases checked"), evTx("규칙으로 판단할 수 없어 비슷한 과거 사례를 찾아봤습니다.", "No rule could decide, so FDAI looked for similar earlier cases."), evTx("점검함", "Checked"), "neutral");
      case "control_loop.abstain":
        return words(evTx("판단 보류", "No decision"), (why ? why + ". " : "") + evTx("근거가 부족해 판단하지 않았습니다.", "There was not enough evidence to decide."), evTx("판단 보류", "No decision"), "neutral");
      case "control_loop.compliant":
        if (e.kind === "finding_resolved") return words(evTx("문제 해결 확인", "Problem is gone"), (on ? evTx(on + "의 문제가 사라진 것을 확인했습니다.", "The problem on " + on + " is gone.") : evTx("문제가 사라진 것을 확인했습니다.", "The problem is gone.")) + (why ? " " + why + "." : ""), evTx("해결됨", "Resolved"), "live");
        return words(evTx("규칙 점검 통과", "Rule check passed"), on ? evTx(on + "에서 어긋난 규칙을 찾지 못했습니다.", "No broken rule was found on " + on + ".") : evTx("어긋난 규칙을 찾지 못했습니다.", "No broken rule was found."), evTx("문제 없음", "No problem"), "live");
      case "measurement.control_loop.v1":
        // A summary of the round. What needs an approval gets a request of its own, so this record never asks for one.
        return words(evTx("점검 한 차례 완료", "One round of checks finished"), (on ? evTx(on + " 점검을 마치고 결과를 남겼습니다.", "The checks of " + on + " finished and the result was stored.") : evTx("점검을 마치고 결과를 남겼습니다.", "The checks finished and the result was stored.")) + (route === "hil" ? evTx(" 승인이 필요한 조치가 있으면 승인 요청으로 따로 기록됩니다.", " A change that needs an approval is recorded as its own request.") : ""), route === "compliant" ? evTx("문제 없음", "No problem") : route === "abstain" ? evTx("판단 보류", "No decision") : evTx("점검함", "Checked"), route === "compliant" ? "live" : "neutral");
      case "risk_gate.unified":
        return words(evTx("위험도 판정", "Risk judged"), route === "hil" ? evTx("바로 고치기에는 위험이 있어 담당자의 승인을 받도록 정했습니다.", "The fix is too risky to run alone, so a person has to approve it.") : route === "deny" ? evTx("위험이 커서 조치를 막았습니다.", "The change was blocked, because it is too risky.") : evTx("조치의 위험도를 판정했습니다.", "The risk of the change was judged."), route === "hil" ? evTx("승인 필요", "Needs approval") : route === "deny" ? evTx("막음", "Blocked") : noted, route === "deny" ? "sec" : "human");
      case "hil.requested":
        return words(named("승인 요청", "Approval requested"), (problem ? evTx("문제: " + problem + ". ", "Problem: " + problem + ". ") : "") + (on ? evTx(on + "의 조치를 담당자에게 승인 요청했습니다.", "A person was asked to approve the change on " + on + ".") : evTx("담당자에게 승인을 요청했습니다.", "A person was asked to approve the change.")), evTx("승인 요청함", "Requested"), "human", { next: evTx("승인 대기 화면에서 아직 결정할 것이 남았는지 확인하세요.", "Check on the approvals screen whether a decision is still open."), panel: "hil-queue" });
      case "hil.request.dispatch_unavailable":
        return words(evTx("승인 알림을 보내지 못함", "Approval notice not sent"), evTx("담당자에게 승인 요청을 알릴 연락 수단이 연결되어 있지 않았습니다.", "No channel was connected to tell a person about the approval."), evTx("보내지 못함", "Not sent"), "sre", { next: evTx("알림 연결이 설정되어 있는지 확인하세요.", "Check that a notification channel is set up.") });
      case "hil.own_restart_on":
      case "hil.own_restart_off": {
        var allows = kind === "hil.own_restart_on";
        var chooser = evPersonText(e, "approver");
        return words(evTx("본인 요청 재시작 승인: ", "Approving own restarts: ") + (allows ? evTx("허용", "allowed") : evTx("금지", "not allowed")),
          (chooser ? evTx(chooser + " 님이 ", chooser + " ") : evTx("소유자가 ", "An owner "))
            + (allows ? evTx("재시작을 요청한 사람이 직접 승인할 수 있게 했습니다.", "let people approve a restart that they asked for.") : evTx("요청한 사람이 직접 승인할 수 없게 했습니다.", "took back that people approve their own restarts.")),
          allows ? evTx("허용함", "Allowed") : evTx("금지함", "Not allowed"), allows ? "sre" : "neutral");
      }
      case "governance.monitoring_setting_changed": {
        var owner = evPersonText(e, "actor_id") || e.actor_name || "";
        var by = owner ? evTx(owner + " 님이 ", owner + " ") : evTx("소유자가 ", "An owner ");
        var list = e.kind === "none" && EV_SETTING_LISTS[e.name];
        if (list) return words(evTx("등록할 것 없음 확인: ", "Nothing to register: ") + evTx(list[0], list[1]),
          by + evTx("'" + list[0] + "' 목록에 넣을 것이 없다고 확인했습니다.", "confirmed that nothing belongs on the list “" + list[1] + "”."), evTx("확인함", "Confirmed"), "neutral", { target: place });
        var setting = EV_SETTING_NAMES[e.kind];
        if (!setting) return null;
        var kept = String(e.kept) === "true";
        var before = evSettingValue(e.kind, e.amount_before), after = kept ? evSettingValue(e.kind, e.amount) : "";
        var label = evTx(setting[0], setting[1]);
        var facts = [[evTx("이전 값", "Before"), before], [evTx("바꾼 값", "After"), after]];
        var state = kept ? evTx("적용함", "Saved") : evTx("되돌림", "Removed");
        if (!e.name) return words(evTx("관제 기준 변경: ", "Monitoring limit changed: ") + label,
          by + (kept ? evTx("'" + label + "' 값을 바꿨습니다. 새 값은 " + after + "입니다.", "set “" + label + "” to " + after + ".") : evTx("'" + label + "' 값을 원래 기준으로 되돌렸습니다.", "put “" + label + "” back to the default.")), state, "neutral", { facts: facts, target: place });
        return words(label + (kept ? (before ? evTx(" 변경: ", " changed: ") : evTx(" 추가: ", " added: ")) : evTx(" 삭제: ", " removed: ")) + e.name,
          by + (kept && before ? evTx("'" + label + "' 목록에서 " + e.name + "의 최대 용량을 바꿨습니다.", "changed the largest capacity of " + e.name + " on the list “" + label + "”.") : kept ? evTx("'" + label + "' 목록에 넣었습니다.", "added " + e.name + " to the list “" + label + "”.") : evTx("'" + label + "' 목록에서 뺐습니다.", "took " + e.name + " off the list “" + label + "”.")), state, "neutral", { facts: facts, target: place });
      }
      case "governance.azure_setting_changed": {
        var azureSetting = EV_AZURE_SETTINGS[e.kind];
        if (!azureSetting) return null;
        var what = evTx(azureSetting[0], azureSetting[1]);
        var who = evPersonText(e, "actor_id") || e.actor_name || "";
        var undo = String(e.phase).indexOf("und") === 0;
        var step = { started: ["변경 시작", "Change started", "neutral"], applied: ["적용함", "Applied", "live"], failed: ["바꾸지 못함", "Not changed", "sre"], undo_started: ["되돌리기 시작", "Undo started", "neutral"], undone: ["되돌림", "Undone", "neutral"] }[e.phase] || ["기록됨", "Recorded", "neutral"];
        var number = function (n, unit) { return n == null ? evTx("없음", "None") : Number(n).toLocaleString() + (unit ? " " + unit : ""); };
        if (e.kind === "access") {
          var rows = Array.isArray(e.details) ? e.details : [], count = Number(e.changed) || 0;
          var given = { started: ["권한 주기 시작", "Started", "neutral"], applied: ["권한 줌", "Given", "live"], failed: ["바꾸지 못함", "Not changed", "sre"], undo_started: ["회수 시작", "Started", "neutral"], undone: ["회수함", "Taken back", "neutral"] }[e.phase] || ["기록됨", "Recorded", "neutral"];
          var actor = who ? evTx(who + " 님이 ", who + " ") : evTx("소유자가 ", "An owner ");
          return words(undo ? evTx("FDAI 권한 회수", "Permission of FDAI taken back") : e.phase === "failed" ? evTx("FDAI 권한 변경 실패", "Permission of FDAI not changed") : evTx("FDAI에 권한 부여", "Permission given to FDAI"),
            actor + (e.phase === "failed" ? evTx("관리 ID의 권한을 바꾸려 했지만 바뀐 것은 없습니다.", "tried to change permissions of a managed identity, but nothing was changed.")
              : /started$/.test(e.phase) ? (undo ? evTx("관리 ID의 권한을 회수하기 시작했습니다.", "started to take back permissions of a managed identity.") : evTx("관리 ID에 권한을 주기 시작했습니다.", "started to give permissions to a managed identity."))
              : undo ? evTx("관리 ID의 권한 " + count + "개를 회수했습니다.", "took back " + count + " permission(s) of a managed identity.") : evTx("관리 ID에 권한 " + count + "개를 줬습니다.", "gave " + count + " permission(s) to a managed identity."))
              + (Number(e.failed) && count ? evTx(" " + e.failed + "개는 바꾸지 못했습니다.", " " + e.failed + " could not be changed.") : ""),
            evTx(given[0], given[1]), given[2], { target: "Azure", facts: [[evTx("Azure 계정", "Azure account"), e.azure_account || ""]].concat(rows.slice(0, 20).map(function (d) {
              var at = String(d.scope || "").split("/");
              return [d.name, d.role + " · " + (at.length === 3 ? evTx("구독 ", "subscription ") + (window.fdaiSubscriptionName?.(at[2]) || at[2]) : at.pop())]; })) });
        }
        if (e.kind === "software") {
          var readN = Number(e.changed) || 0, begun = e.phase === "started";
          return words(what,
            (who ? evTx(who + " 님이 ", who + " ") : evTx("소유자가 ", "An owner "))
              + (begun ? evTx("설치된 프로그램 목록을 읽도록 승인했습니다. 설정이나 파일은 바꾸지 않습니다.", "allowed reading the list of installed programs. No setting and no file is changed.")
                : e.phase === "failed" ? evTx("설치된 프로그램 목록을 읽으려 했지만 읽지 못했습니다.", "tried to read the list of installed programs, but could not.")
                : evTx("대상 " + readN + "개에서 설치된 프로그램 목록을 읽었습니다.", "read the list of installed programs in " + readN + " target(s).") + (Number(e.failed) ? evTx(" " + e.failed + "개는 읽지 못했습니다.", " " + e.failed + " could not be read.") : "")),
            begun ? evTx("승인함", "Approved") : e.phase === "failed" ? evTx("읽지 못함", "Not read") : evTx("읽음", "Read"), begun ? "neutral" : e.phase === "failed" ? "sre" : "live",
            { target: "Azure", facts: [[evTx("Azure 계정", "Azure account"), e.azure_account || ""]].concat((Array.isArray(e.details) ? e.details : []).slice(0, 20).map(function (d) {
              return [d.name, [d.subscription, d.group].filter(Boolean).join(" / ")]; })) });
        }
        return words(evTx("Azure 설정 변경: ", "Azure setting changed: ") + what,
          (who ? evTx(who + " 님이 ", who + " ") : evTx("담당자가 ", "A person "))
            + (e.phase === "started" || e.phase === "undo_started" ? (undo ? evTx("이 설정을 되돌리기 시작했습니다.", "started to undo this setting.") : evTx("이 설정을 바꾸기 시작했습니다.", "started to change this setting."))
              : e.phase === "failed" ? evTx("이 설정을 바꾸려 했지만 바뀐 것은 없습니다.", "tried to change this setting, but nothing was changed.")
              : (undo ? evTx("이 설정 " + e.changed + "개를 되돌렸습니다.", "undid " + e.changed + " of these settings.") : evTx("이 설정 " + e.changed + "개를 바꿨습니다.", "changed " + e.changed + " of these settings.")) + (Number(e.failed) ? evTx(" " + e.failed + "개는 바꾸지 못했습니다.", " " + e.failed + " could not be changed.") : "")),
          evTx(step[0], step[1]), step[2], { target: "Azure", facts: (Array.isArray(e.details) ? e.details : []).slice(0, 20).map(function (d) {
            if (d.plan) return [d.name, d.plan + ": " + (undo ? evTx("켜짐 → 꺼짐", "On → Off") : evTx("꺼짐 → 켜짐", "Off → On"))];
            if (Array.isArray(d.checks)) return [d.name, evTx("정책 할당 " + d.checks.length + "개: ", d.checks.length + " assignment(s): ") + d.checks.join(", ")];
            return [d.name, number(d.amount_before, d.unit) + " → " + number(d.amount, d.unit)]; }) });
      }
      case "governance.normal_work_changed": {
        var work = EV_WORK_NAMES[e.kind];
        if (!work) return null;
        var person = evPersonText(e, "actor_id") || e.actor_name || "";
        var registered = String(e.registered) === "true";
        return words(registered ? evTx("정상 작업 등록: ", "Normal work registered: ") + evTx(work[0], work[1]) : evTx("정상 작업 등록 해제: ", "Normal work removed: ") + evTx(work[0], work[1]),
          (person ? evTx(person + " 님이 ", person + " ") : evTx("소유자가 ", "An owner "))
            + (registered ? evTx("계정 " + e.principal + "의 '" + work[0] + "' 작업은 알리지 않게 했습니다.", "turned off alerts about " + work[1] + " by the account " + e.principal + ".") : evTx("계정 " + e.principal + "의 '" + work[0] + "' 작업을 다시 알리게 했습니다.", "turned alerts about " + work[1] + " by the account " + e.principal + " on again.")),
          registered ? evTx("등록함", "Registered") : evTx("해제함", "Removed"), "neutral", { target: place });
      }
      case "hil.approved":
      case "hil.rejected": {
        var yes = kind === "hil.approved";
        var decider = evPersonText(e, "approver");
        return words((yes ? evTx("조치 승인", "Change approved") : evTx("조치 거절", "Change rejected")) + (rec.actionLabel ? ": " + rec.actionLabel : ""),
          (decider ? evTx(decider + " 님이 ", decider + " ") : evTx("담당자가 ", "A person "))
            + (yes ? evTx((on ? on + "의 " : "") + "조치를 승인했습니다.", "approved the change" + (on ? " on " + on : "") + ".") + (String(e.own_request) === "true" ? evTx(" 요청한 사람이 직접 승인했고, 소유자가 이를 허용해 두었습니다.", " The person who asked approved it, which an owner allows.") : "") : evTx((on ? on + "의 " : "") + "조치를 거절했습니다. 리소스는 바꾸지 않습니다.", "rejected the change" + (on ? " on " + on : "") + ". The resource stays as it is.")),
          yes ? evTx("승인됨", "Approved") : evTx("거절됨", "Rejected"), yes ? "live" : "neutral");
      }
      case "hil.timeout":
        return words(evTx("승인 기한 지남", "Approval time ran out"), evTx("정해진 시간 안에 결정이 없어 조치하지 않고 끝냈습니다.", "Nobody decided in time, so it ended without a change."), evTx("기한 지남", "Expired"), "sre");
      case "incident.open": {
        var opened = evIncidentTitle(e.title) || problem || evTx("확인할 문제", "a problem");
        return words(evTx("장애 등록: ", "Incident opened: ") + opened, on ? evTx(on + "의 문제를 장애로 등록했습니다.", "The problem on " + on + " was opened as an incident.") : evTx("문제를 장애로 등록했습니다.", "The problem was opened as an incident."), evTx("열림", "Open"), "sre");
      }
      case "incident.transition":
        if (e.state === "resolved") return words(evTx("장애 해결", "Incident resolved"), /provider reports recovery/i.test(e.title) ? evTx("Azure가 복구됐다고 알려 장애를 닫았습니다.", "Azure reported the recovery, so the incident was closed.") : (on ? evTx(on + "의 장애를 닫았습니다.", "The incident of " + on + " was closed.") : evTx("장애를 닫았습니다.", "The incident was closed.")), evTx("해결됨", "Resolved"), "live");
        return words(evTx("장애 상태 변경", "Incident state changed"), evTx("장애의 진행 상태가 바뀌었습니다.", "The state of the incident changed."), noted, "neutral");
      case "observation-campaign.source-transition": {
        var ran = { started: ["시작", "Started", "neutral"], completed: ["완료", "Finished", "live"], degraded: ["일부 실패", "Partly failed", "sre"], failed: ["실패", "Failed", "sre"] }[e.outcome];
        return words(evTx("데이터 수집 상태 변경", "Data collection changed"), e.outcome === "degraded" ? evTx("데이터 일부를 가져오지 못했습니다.", "Some of the data could not be collected.") : evTx("데이터를 가져오는 작업의 상태가 바뀌었습니다.", "The state of a data collection run changed."), ran ? evTx(ran[0], ran[1]) : noted, ran ? ran[2] : "neutral");
      }
      case "pantheon.deliberation.sealed":
        return words(evTx("에이전트 협의 완료", "Agents finished a discussion"), evTx("에이전트들이 운영 상황을 함께 검토하고 결과를 남겼습니다.", "The agents reviewed the operation together and stored the result."), noted, "neutral");
      case "rca.hypothesis":
        return words(evTx("원인 후보 기록", "Possible cause recorded"), (on ? evTx(on + "에서 일어난 문제의 원인 후보를 남겼습니다.", "A possible cause for the problem on " + on + " was recorded.") : evTx("원인 후보를 남겼습니다.", "A possible cause was recorded.")) + (problem ? " " + evTx("문제: ", "Problem: ") + problem + "." : ""), evTx("후보", "Candidate"), "neutral");
      case "handover.readiness.observed":
        return words(evTx("인계 준비 상태 확인", "Handover readiness checked"), evTx("운영을 넘겨받을 준비가 됐는지 확인했습니다.", "FDAI checked whether the operation is ready to be handed over."), evTx("점검함", "Checked"), "neutral");
      case "semantic.graph_evidence_refresh":
        return words(evTx("리소스 관계 정보 갱신", "Resource relations updated"), route === "hold" ? evTx("새 근거가 부족해 갱신을 미뤘습니다.", "There was not enough new evidence, so the update waits.") : evTx("리소스 사이의 관계 정보를 새로 읽었습니다.", "The relations between resources were read again."), route === "hold" ? evTx("보류", "On hold") : evTx("갱신함", "Updated"), "neutral");
      case "audit.record":
        return words(evTx("리소스 정보 변경 기록", "Change of resource data recorded"), on ? evTx(on + "의 정보가 바뀐 것을 기록했습니다.", "A change in the data of " + on + " was recorded.") : evTx("운영 기록을 남겼습니다.", "An operating record was stored."), noted, "neutral");
      default:
        return null;
      }
    }
    // </record-words>
