// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /** What a signal is about, by the start of its code: [Korean, English]. The longest codes come first. */
    const FDAI_SIGNALS = [
      ["signal.drift", ["짧은 시간에 반복된 변경", "Repeated changes in a short time"]],
      ["signal.cost", ["비용 이상", "Unusual cost"]],
      ["signal.budget", ["예산 초과 예상", "Budget at risk"]],
      ["signal.resilience", ["낮은 복원력", "Low resilience"]],
      ["signal.idle-capacity", ["쓰지 않는 용량", "Unused capacity"]],
      ["signal.lasting-capacity", ["계속되는 용량 부족", "Lasting capacity shortage"]],
      ["signal.capacity", ["용량 부족 예상", "Expected capacity shortage"]],
      ["signal.forecast.error", ["오류 증가 예상", "Expected rise in errors"]],
      ["signal.forecast", ["용량 부족 예상", "Expected capacity shortage"]],
      ["signal.detection", ["탐지 준비 부족", "Detection is not ready"]],
      ["signal.finding-not-judged", ["판단하지 못한 발견 항목", "Finding without a judgment"]],
      ["signal.judgment-changed", ["바뀐 판단", "Changed judgment"]],
      ["signal.undo-rehearsal", ["되돌리기 연습", "Rehearsal of the way back"]],
      ["signal.security.defender_threat", ["Defender가 찾은 위협", "Threat found by Defender"]],
      ["signal.security", ["보안 위험", "Security risk"]],
      ["signal.symptom", ["장애 증상", "Symptom of an outage"]],
      ["signal.schedule", ["정기 점검", "Scheduled check"]],
      ["signal.handover", ["담당 인계", "Handover"]],
      ["signal.anomaly.log_error_burst", ["로그 오류 급증", "Sudden rise of errors in a log"]],
      ["signal.anomaly.metric_stress", ["지표가 평소보다 높음", "Metric above its usual level"]],
      ["signal.anomaly.available_memory", ["남은 메모리가 평소와 다름", "Unusual amount of free memory"]],
      ["signal.anomaly.memory", ["평소와 다른 메모리 사용률", "Unusual memory usage"]],
      ["signal.anomaly.percentage_cpu", ["평소와 다른 CPU 사용률", "Unusual CPU usage"]],
      ["signal.anomaly.cpu", ["평소와 다른 CPU 사용률", "Unusual CPU usage"]],
      ["signal.anomaly.http", ["평소와 다른 웹 응답", "Unusual web responses"]],
      ["signal.", ["평소와 다른 신호", "Unusual signal"]],
    ];
    /** Name of a signal code such as "signal.drift", or null for any other code. */
    function fdaiSignalName(code) {
      const id = String(code || "").trim().toLowerCase();
      const metric = FDAI_METRICS[id.replace(/^signal\.anomaly\./, "")];
      const known = FDAI_SIGNALS.find(([start]) => id.startsWith(start));
      if (known?.[0] === "signal." && metric) return [`평소와 다른 ${metric[0]}`, `Unusual ${metric[1].replace(/^[A-Z](?=[a-z])/, (c) => c.toLowerCase())}`];
      return known?.[1] || null;
    }

    /** Topics that the agents discuss at set times. The stored title is a long working title. */
    const FDAI_DISCUSSIONS = [
      [/취약점·외부 노출|Attack-Surface/i, ["취약점과 외부 노출 점검", "Review of vulnerabilities and exposure"]],
      [/용량 적정화|용량·비용 교차 검증|Right-Sizing/i, ["용량과 비용을 줄일 곳 검토", "Review of capacity and cost"]],
      [/고가용성 공백|HA Gaps/i, ["장애에 약한 곳 점검", "Review of weak spots in resilience"]],
      [/런북 문서 증류|Knowledge Distillation/i, ["운영 절차 문서 정리", "Review of the runbooks"]],
      [/정확도 및 보류율|Abstain Reduction/i, ["규칙과 수집의 정확도 점검", "Review of the accuracy of rules and collectors"]],
    ];
    /** Title of an agent discussion in plain words. `en` chooses the English one. */
    function fdaiDiscussionTitle(title, en) {
      const text = String(title || "");
      const topic = FDAI_DISCUSSIONS.find(([pattern]) => pattern.test(text));
      if (topic) return topic[1][en ? 1 : 0];
      const known = text.replace(/signal\.[a-z0-9_.-]*[a-z0-9_]/gi, (code) => fdaiSignalName(code)[en ? 1 : 0]);
      return known.replace(/^해결책이 없는 신호 검토: /, "해결책을 찾는 신호: ").replace(/^Unsolved signal: /, "Signal without a solution: ");
    }

    /** Metrics that agents name by their code: [Korean, English, unit]. */
    const FDAI_METRICS = {
      cpupercentage: ["CPU 사용률", "CPU usage", "%"],
      percentage_cpu: ["CPU 사용률", "CPU usage", "%"],
      memorypercentage: ["메모리 사용률", "Memory usage", "%"],
      available_memory_bytes: ["남은 메모리", "Free memory", "bytes"],
      clienterrors: ["클라이언트 오류", "Client errors", ""],
      servererrors: ["서버 오류", "Server errors", ""],
      serviceapilatency: ["서비스 응답 시간", "Service response time", "ms"],
      averageresponsetime: ["평균 응답 시간", "Average response time", "ms"],
      http5xx: ["서버 오류 응답", "Server error responses", ""],
    };
    function fdaiMetricReading(code, value) {
      const unit = FDAI_METRICS[code.toLowerCase()]?.[2] || "";
      const n = Number(value);
      if (unit === "bytes") return n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${(n / 1e6).toFixed(1)} MB`;
      return unit === "%" ? `${n}%` : unit ? `${n.toLocaleString()} ${unit}` : n.toLocaleString();
    }
    /** Each form of sentence that an agent writes as a reason, and its [Korean, English] words. */
    const FDAI_SENTENCES = (() => {
      const metric = (code) => FDAI_METRICS[code.toLowerCase()] || [code, code];
      const hours = (n) => `${n} ${n === "1" ? "hour" : "hours"}`;
      return [
        [/^(\w+) is (-?[\d.]+), usually (-?[\d.]+)$/, (m) => [`${metric(m[1])[0]} ${fdaiMetricReading(m[1], m[2])}, 평소 ${fdaiMetricReading(m[1], m[3])}`, `${metric(m[1])[1]} ${fdaiMetricReading(m[1], m[2])}, usually ${fdaiMetricReading(m[1], m[3])}`]],
        [/^(\S+) reaches ([\d.]+)% in (\d+) hours?$/, (m) => [`약 ${m[3]}시간 뒤 ${metric(m[1])[0]} ${m[2]}% 예상`, `${metric(m[1])[1]} expected to reach ${m[2]}% in about ${hours(m[3])}`]],
        [/^(\S+) doubles in about (\d+) hours?$/, (m) => [`약 ${m[2]}시간 뒤 ${metric(m[1])[0]} 두 배 예상`, `${metric(m[1])[1]} expected to double in about ${hours(m[2])}`]],
        [/^(\S+) stayed below ([\d.]+)% while cost rose$/, (m) => [`비용이 늘었는데 ${metric(m[1])[0]} ${m[2]}% 미만`, `${metric(m[1])[1]} stayed below ${m[2]}% while the cost rose`]],
        [/^(\S+) is at a critical level(?:: (-?[\d.]+))?$/, (m) => (m[2] ? [`${metric(m[1])[0]} ${fdaiMetricReading(m[1], m[2])}, 위험 수준`, `${metric(m[1])[1]} ${fdaiMetricReading(m[1], m[2])}, a critical level`] : [`${metric(m[1])[0]} 위험 수준`, `${metric(m[1])[1]} at a critical level`])],
        [/^(.+) cost ([\d.]+) USD, usually ([\d.]+)(?:\. Below the alert minimum of ([\d.]+) USD a day)?$/, (m) => [`${m[1]} 하루 비용 ${m[2]}달러, 평소 ${m[3]}달러${m[4] ? ` (알림 기준 ${m[4]}달러보다 적음)` : ""}`, `${m[1]} cost ${m[2]} USD a day, usually ${m[3]} USD${m[4] ? ` (below the alert minimum of ${m[4]} USD)` : ""}`]],
        [/^(\d+) configuration changes within one hour$/, (m) => [`1시간 안에 설정이 ${m[1]}번 바뀜`, m[0]]],
        [/^Resilience score (\d+) of 100$/, (m) => [`복원력 점수 100점 중 ${m[1]}점`, m[0]]],
        [/^(\d+) of (\d+) verdicts would be different now$/, (m) => [`지난 판단 ${m[2]}건을 다시 확인해 ${m[1]}건이 달라짐`, `${m[1]} of ${m[2]} earlier decisions would be different now`]],
        [/^Weekly drill for the resource with the lowest resilience score$/, () => ["복원력 점수가 가장 낮은 리소스의 주간 훈련", "Weekly drill for the resource with the lowest resilience score"]],
        [/^Monthly proof that a change can be undone\. It adds (one instance|one tag) and removes it again$/, (m) => [`매달 하는 되돌리기 시험: ${m[1] === "one tag" ? "태그 하나를 붙였다가" : "인스턴스 하나를 늘렸다가"} 되돌림`, `Monthly test of the way back: ${m[1] === "one tag" ? "adds one tag" : "adds one instance"} and removes it again`]],
        [/^Handover (\w+): (\d+) open findings, (\d+) of them severe/, (m) => [`담당 인계: 열린 항목 ${m[2]}건, 그중 심각 ${m[3]}건`, `Handover: ${m[2]} open findings, ${m[3]} of them severe`]],
        [/^(\S+) could not be judged: /, () => ["규칙을 평가하다 오류가 나서 판단하지 못함", "Not judged, because the rule check failed"]],
        [/^(\S+) of (\d+) cases: (\d+) agreed or worked, (\d+) refused, (\d+) failed$/, (m) => [`지난 ${m[2]}건 중 동의하거나 성공 ${m[3]}건, 거절 ${m[4]}건, 실패 ${m[5]}건`, `${m[2]} earlier cases: ${m[3]} agreed or worked, ${m[4]} refused, ${m[5]} failed`]],
        [/^(\d+) of (\d+) forecasts of (\S+) were wrong$/, (m) => [`${metric(m[3])[0]} 예측 ${m[2]}건 중 ${m[1]}건이 틀림`, `${m[1]} of ${m[2]} forecasts of ${metric(m[3])[1]} were wrong`]],
        [/^anomaly on \S+$/, () => ["로그 오류가 평소보다 급증함", "Far more error logs than usual"]],
      ];
    })();
    /** What an agent wrote as a reason, as [Korean, English], or null for any other text. */
    function fdaiAgentSentence(reason) {
      const text = String(reason || "").trim();
      for (const [form, words] of FDAI_SENTENCES) {
        const hit = text.match(form);
        if (hit) return words(hit);
      }
      return null;
    }
