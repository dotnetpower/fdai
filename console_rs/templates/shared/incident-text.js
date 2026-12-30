// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // <fdai-incident-text>
    /* Plain words for the titles that FDAI itself writes into an incident, as [Korean, English] pairs.
       The incident screen, root cause analysis and the audit log name the same incident the same way. */
    const INCIDENT_TEXT = [
      [/^Azure Resource Health: unplanned outage$|^Azure ResourceHealth Unavailable/i, {
        title: ["Azure 쪽 문제로 리소스 중단", "Resource down, reported by Azure"],
        what: ["Azure가 이 리소스를 쓸 수 없다고 알렸습니다. 계획된 작업이 아닌 갑작스러운 중단입니다.", "Azure reported that this resource is not available. It was not planned maintenance."],
        cause: ["Azure 플랫폼 쪽 문제", "A problem on the Azure side"],
        next: ["리소스가 다시 응답하는지 확인하고, 멈춘 동안 실패한 작업이 있으면 다시 실행하세요.", "Check that the resource answers again, and rerun any work that failed while it was down."],
      }],
      [/^Azure Resource Health: (?:planned|maintenance)/i, {
        title: ["Azure 정기 작업으로 리소스 중단", "Resource down for Azure maintenance"],
        what: ["Azure가 계획된 작업 때문에 이 리소스를 쓸 수 없다고 알렸습니다.", "Azure reported that this resource is not available because of planned maintenance."],
        next: ["Azure 포털에서 작업이 끝나는 시각을 확인하세요.", "Check in the Azure portal when the maintenance ends."],
      }],
      [/^Azure Resource Health:/i, {
        title: ["Azure가 알린 리소스 상태 이상", "Resource problem reported by Azure"],
        what: ["Azure가 이 리소스의 상태에 문제가 있다고 알렸습니다.", "Azure reported a problem with the state of this resource."],
        next: ["Azure 포털의 리소스 상태에서 자세한 이유를 확인하세요.", "See the reason under Resource health in the Azure portal."],
      }],
      [/^One actor gained privilege, removed logs, and read (?:credentials|keys)/i, {
        title: ["권한 획득 뒤 로그 삭제와 키 조회", "Privilege gained, logs removed, keys read"],
        what: ["한 계정이 1시간 안에 권한을 얻고, 로그를 지우고, 키를 읽었습니다. 침해일 수 있습니다.", "One account gained privilege, removed logs and read keys within one hour. This may be an intrusion."],
        next: ["누가 한 일인지 확인하고, 모르는 작업이면 그 계정의 권한을 거두고 읽힌 키를 바꾸세요.", "Find out who did it. If nobody knows, remove the access of that account and replace the keys it read."],
      }],
      [/^(?:Elevated container restart rate|Container restart (?:threshold|loop))/i, {
        title: ["컨테이너 재시작 급증", "Containers restart too often"],
        what: ["컨테이너가 평소보다 자주 다시 시작했습니다.", "Containers restarted more often than usual."],
        next: ["컨테이너 로그에서 종료 이유를 확인하세요. 메모리 부족이나 시작 오류가 흔한 원인입니다.", "Check the container logs for the exit reason. Lack of memory and start errors are common causes."],
      }],
      [/^Configuration (?:baseline )?drift/i, {
        title: ["설정이 기준과 달라짐", "Settings moved away from the baseline"],
        what: ["리소스 설정이 정해 둔 기준과 달랐습니다.", "The settings of the resource differed from the baseline."],
        next: ["설정을 바꾼 사람이나 배포가 있는지 확인하세요.", "Find out whether a person or a deployment changed the settings."],
      }],
    ];

    /** Words for a recorded incident title: { title, what, next, cause? }, each as [Korean, English], or null when it is not known here. */
    function incidentWords(raw) {
      const hit = INCIDENT_TEXT.find(([form]) => form.test(String(raw || "").trim()));
      return hit ? hit[1] : null;
    }

    /** Incident lifecycle state as [Korean, English, tone]. "open" here is not a circuit breaker state. */
    const INCIDENT_STATE_TEXT = {
      open: ["진행 중", "In progress", "sre"],
      opened: ["진행 중", "In progress", "sre"],
      in_progress: ["진행 중", "In progress", "sre"],
      investigating: ["조사 중", "Investigating", "sre"],
      triaged: ["조사 중", "Investigating", "sre"],
      review: ["조치 검토", "Reviewing the fix", "sre"],
      responding: ["대응 진행 중", "Responding", "sre"],
      mitigating: ["대응 진행 중", "Responding", "sre"],
      mitigated: ["완화됨", "Mitigated", "live"],
      verifying: ["효과 확인 중", "Verifying", "sre"],
      resolved: ["해결됨", "Resolved", "live"],
      closed: ["종결됨", "Closed", "neutral"],
    };
    function incidentStateWords(raw) {
      const key = String(raw || "").trim().toLowerCase().replace(/[\s-]+/g, "_");
      return INCIDENT_STATE_TEXT[key] || ["상태 기록 없음", "State not recorded", "neutral"];
    }
    // </fdai-incident-text>
