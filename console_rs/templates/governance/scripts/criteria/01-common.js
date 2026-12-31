// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Shared by the screens about the criteria of automation: how judgments are made, which changes are
    // standard and what a change affects. Each screen registers itself with gcScreen() and draws from its
    // last answer. An answer that could not be read is never shown as an empty one.
    /* @include: shared/rule-text.js */
    const gcPage = {
      en: isGovEnglishLocale,
      svg: mkSvgEl,
      debounce: govDebounce,
      when: govFormatTimezone,
      fetch: govFetchAbortable,
      panel: activeGovernancePanelId,
      status(id, state, source, at) {
        panelStates.set(id, state);
        if (at) {
          panelSources.set(id, source);
          panelLastFetchedAt.set(id, at);
        }
        updateLiveStatusBadge(id, state, source);
      },
      copy: govCopyJsonSafe,
      todo: govAddChecklistItem,
      icon: iconForResourceType,
    };
    /* @include: shared/screen-kit.js */

    /* ---- names of what was judged ---- */
    /** Judged things that the Console has no other name for. */
    const GC_KINDS = {
      "observability.log-error-burst": ["오류 로그 급증", "Burst of error logs"],
      "inventory.arg-deep": ["리소스 전체 조사", "Full resource scan"],
      "inventory.arm-fast": ["리소스 변경 조사", "Resource change scan"],
      "workflow.logic-app": ["로직 앱", "Logic app"],
      "network.private-dns-zone-link": ["프라이빗 DNS 네트워크 연결", "Private DNS network link"],
    };
    const gcTypeName = (type, ko) => {
      const key = String(type || "").trim();
      if (!key || key === "unknown") return gcTx("종류 기록 없음", "Kind not recorded");
      if (GC_KINDS[key]) return gcT(GC_KINDS[key]);
      return gcNamed(ko && gcHangul(ko) ? ko : hResourceType(key), key);
    };
    /** The problem that a rule or a signal names, never its id. */
    function gcProblem(ruleId) {
      const id = String(ruleId || "").trim().toLowerCase();
      if (!id) return "";
      const signal = fdaiSignalName(id);
      if (signal) return gcT(signal);
      if (id.startsWith("azure-policy.")) {
        const ko = AZURE_POLICY_DEF_KO[id.slice(13)];
        return (ko && gcTx(opsUnmetPolicyKo(ko), gcEnglish(opsUnmetPolicyKo(ko)))) || gcTx("Azure Policy 기준 미충족", "Azure Policy is not met");
      }
      if (id.startsWith("defender.assessment.")) {
        const words = id.slice(20).replace(/-/g, " ");
        const ko = opsPostureTitleKo(words);
        return gcTx(ko || "Defender 권장 사항 미충족", gcEnglish(ko) || `${words.charAt(0).toUpperCase()}${words.slice(1)}`);
      }
      const ko = opsRuleNameKo(id);
      if (ko) return gcTx(opsUnmetPolicyKo(ko), gcEnglish(opsUnmetPolicyKo(ko)) || `${gcKeyWords(id)} not met`);
      return window.fdaiRuleTitle?.(id) || gcTx("운영 규칙 미준수", "Operating rule not met");
    }
    window.fdaiRuleProblem = gcProblem;
    /** What the check saw. A code without words here is left out, because its rule already says what it is about. */
    function gcFound(reason) {
      const raw = String(reason || "").trim();
      if (!raw || raw === "reported_by_the_cloud_provider") return raw ? gcTx("Azure가 보고한 내용입니다", "Reported by Azure") : "";
      const ko = opsReasonKo(raw);
      if (ko) return gcTx(ko, gcEnglish(ko));
      if (/^[a-z0-9_:.]+$/i.test(raw)) return "";
      const log = opsLogReading(raw);
      if (log) return gcTx(...log);
      const sentence = fdaiAgentSentence(raw);
      if (sentence) return gcTx(...sentence);
      const cost = raw.match(/^(.+) cost ([\d.,]+) (\w+), usually ([\d.,]+)$/);
      if (cost) return gcTx(`${cost[1]} 비용 ${cost[2]} ${cost[3]} (평소 ${cost[4]})`, raw);
      // Records from before the redaction name the resource by its whole reference.
      return /scope-[0-9a-f]+\//.test(raw) || gcHangul(raw) !== !isGovEnglishLocale() ? "" : raw;
    }
    window.fdaiCriteria = { has: (id) => gcScreens.has(id), refresh: gcRefresh };
