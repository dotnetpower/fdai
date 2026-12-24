    /* deferred via registerPanelRenderer("gpu") (Wave 4 R040) */

    /* ---------------- 3. INCIDENTS 3-PANE WORKBENCH ---------------- */
    const INCIDENTS = [
      {
        id: "INC-2026-441", title: "pg-orders-kr 연결 풀 포화 및 응답 지연", sub: "prod-core-kr",
        resource: "pg-orders-kr", origin: "자동 탐지 (Heimdall)",
        icon: "/azure-icons/postgresql.svg", tone: "human", status: "승인 대기", severity: "치명", sevCode: "SEV-1",
        time: "19:38:10", elapsed: "경과 6분", sla: "SLA 15분 (잔여 9분)",
        blastRadius: "주문 결제 API · 3개 서비스", confidence: "규칙 검증", authorityMode: "A3 승인 필수 · 사전 검증 통과",
        vertical: "복원력(SRE)", agents: ["Heimdall", "Mimir", "Forseti", "Vidar", "Var"],
        linkedHil: "HIL-8841",
        headline: "결제 트래픽 1.9배 급증으로 PgBouncer 풀(150) 포화: 240 증설 승인(HIL-8841) 대기",
        summary: "연결 풀 92.4% 포화, API p95 지연 1,840ms 및 대기열 48건이 누적되었습니다.",
        hypothesis: "프로모션 결제 트래픽이 평시 대비 1.9배 급증해 트랜잭션 풀 상한(150)에 도달했습니다 (락·배포 회귀 배제).",
        recommendedAction: "연결 풀 150 → 240 증설 적용 (Vidar Dry-Run 통과 · 18초 롤백 검증 완료).",
        limitation: "읽기 복제본으로 우회 가능한 쿼리는 24%뿐이어서 쓰기 커넥션 풀 확장이 필요합니다.",
        hops: ["Front Door WAF", "orders-api (AKS-02)", "PgBouncer Pool", "pg-orders-kr (Primary)"],
        focusHops: [2, 3],
        metrics: [
          { label: "연결 풀 점유율", val: "92.4%", th: "임계 85% 초과", tone: "sec", tip: "139 / 150 활성 세션" },
          { label: "API p95 응답", val: "1,840ms", th: "목표 < 400ms", tone: "sre", tip: "평시 165ms 대비 11.1배" },
          { label: "연결 대기 큐", val: "48건", th: "임계 10건 초과", tone: "human", tip: "평균 대기 620ms" },
          { label: "결제 5xx 오류율", val: "4.2%", th: "SLO < 0.5%", tone: "sec", tip: "최근 5분 63건 타임아웃" },
        ],
        checklist: [
          { done: true, label: "트래픽 급증 및 DB 세션 락 원인 분리", owner: "Mimir" },
          { done: true, label: "연결 풀 증설 Dry-Run 및 18초 롤백 검증", owner: "Vidar" },
          { done: false, label: "HIL-8841 명시적 승인 대기 (만료 12분 전)", owner: "운영자 · Var" },
          { done: false, label: "적용 후 15분 p95 지연·오류율 독립 재검증", owner: "Vidar · Saga" },
        ],
        aiSummary: "최근 15분 결제 트래픽이 평소 대비 1.9배 증가해 연결 대기열 48건이 누적되었습니다. Vidar 사전 모의 검증과 롤백(18초) 검증이 완료되어 HIL-8841 승인 시 즉시 안정화가 예상됩니다.",
        phases: [
          { n: "1. 조사", st: "done", badge: "완료 · 54초", tone: "live", who: "Heimdall · Mimir" },
          { n: "2. 승인", st: "current", badge: "대기 · 12분 전", tone: "human", who: "Var · HIL-8841" },
          { n: "3. 대응", st: "wait", badge: "준비됨", tone: "neutral", who: "Thor 격리 실행" },
          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
        ],
        timeline: [
          {
            time: "19:35:10", delta: "+00:00", actor: "Heimdall", actorIcon: "/agent-icons/heimdall.svg",
            category: "observe", catLabel: "이상 탐지", tone: "sec",
            title: "pg-orders-kr 연결 풀 포화(92.4%) 및 p95 지연 급증 감지",
            detail: "Azure Monitor 및 PostgreSQL 메트릭 스트림에서 3회 연속 임계치(85%) 초과와 결제 API 타임아웃 급증을 포착해 상관 이벤트(corr-441)를 개시했습니다.",
            chips: ["pool_util=92.4%", "p95=1,840ms", "queue=48", "tier=T0"],
            artifact: "rule_id=rule.pg.pool_saturation | metric_window=3m | active_conns=139/150 | correlation_id=INC-2026-441"
          },
          {
            time: "19:35:38", delta: "+00:28", actor: "Mimir", actorIcon: "/agent-icons/mimir.svg",
            category: "analyze", catLabel: "상관 분석", tone: "sre",
            title: "트래픽 급증(1.9x) 확인 · 장기 락·배포 회귀 배제 완료",
            detail: "직전 24시간 배포 변경분과 pg_stat_activity 락 대기 트리를 대조한 결과, 데드락이나 슬로우 쿼리 회귀가 아닌 프로모션 트래픽 집중에 의한 풀 한계 도달로 판정했습니다.",
            chips: ["traffic=1.9x", "deadlocks=0", "recent_deploy=none", "confidence=verified"],
            artifact: "investigation_rounds=2/4 | queries=6/20 | topology_hops=FrontDoor->orders-api->PgBouncer->pg-orders-kr"
          },
          {
            time: "19:36:04", delta: "+00:54", actor: "Forseti", actorIcon: "/agent-icons/forseti.svg",
            category: "analyze", catLabel: "정책 판정", tone: "human",
            title: "승인 필수 변경(A3) 판정 · 자동 실행 차단 및 안전장치 검증",
            detail: "운영 DB 연결 풀 상한 변경(ops.scale-connection-pool: 150→240)은 A3 위험 등급에 해당해 자동 실행을 차단하고 7대 안전장치 사전 조건을 확인했습니다.",
            chips: ["risk=A3", "auto_exec=BLOCKED", "policy_violations=0", "scope=prod-core-kr"],
            artifact: "policy_eval=opa.fdai.db.pool_scale | decision=REQUIRE_HUMAN_APPROVAL | blast_radius=single_db_instance"
          },
          {
            time: "19:36:25", delta: "+01:15", actor: "Vidar", actorIcon: "/agent-icons/vidar.svg",
            category: "execute", catLabel: "모의 검증", tone: "live",
            title: "사전 모의 검증(Dry-Run) 및 18초 롤백 계획 검증 통과",
            detail: "최대 연결 수 240 확장 시 메모리 여유율(41% 잔존)과 무중단 리로드 가능성, 실패 시 18초 내 150 복원 스크립트 정상 동작을 검증했습니다.",
            chips: ["dry_run=PASS", "rollback=18s", "mem_headroom=41%", "idem=idem-8841-3f2c"],
            artifact: "dry_run_digest=sha256:8841f92c0a1e | stop_condition=err_rate>2% | target_lock=acquired"
          },
          {
            time: "19:36:40", delta: "+01:30", actor: "Var", actorIcon: "/agent-icons/var.svg",
            category: "approval", catLabel: "승인 요청", tone: "human",
            title: "승인 요청 HIL-8841 등록 · Teams/Console 채널 도달 2/2 확인",
            detail: "명시적 승인 없이는 실행되지 않는 Fail-Closed 승인 카드(만료 15분)를 발행했으며, 운영자 Teams 채널과 콘솔 인박스에 240ms 내 도달을 확인했습니다.",
            chips: ["hil=HIL-8841", "ttl=15m", "delivery=2/2", "silence=DENY"],
            artifact: "approval_id=HIL-8841 | channels=[Teams:240ms,Console:OK] | audit_seq=#86641"
          },
        ],
      },
      {
        id: "INC-2026-439", title: "prod-aks-02 결제 파드 메모리 부족 강제 종료(OOMKill)", sub: "prod-core-kr",
        resource: "prod-aks-02 / payment-worker", origin: "자동 탐지 (Huginn)",
        icon: "/azure-icons/kubernetes-services.svg", tone: "sre", status: "조사 중", severity: "높음", sevCode: "SEV-2",
        time: "19:24:05", elapsed: "경과 18분", sla: "SLA 30분 (잔여 12분)",
        blastRadius: "결제 비동기 정산 워커 · 4개 파드", confidence: "교차 확인", authorityMode: "A3 롤백 초안 준비 중",
        vertical: "복원력(SRE)", agents: ["Huginn", "Mimir", "Vidar"],
        linkedHil: null,
        headline: "v2.14.3 배포 직후 payment-worker 힙 누수(+48MiB/m): v2.14.2 롤백 초안 준비",
        summary: "prod-aks-02 payment-worker 파드 4개가 10분 내 ExitCode 137(OOMKill)로 반복 재시작되었습니다.",
        hypothesis: "v2.14.3 배포 이후 HTTP 커넥션 버퍼 캐시가 해제되지 않아 힙이 분당 48MiB씩 선형 증가하고 있습니다.",
        recommendedAction: "이전 안정 리비전 v2.14.2 롤링 롤백 (Dry-Run 통과 · 예상 복구 45초).",
        limitation: "힙 덤프 심층 프로파일 분석이 75% 진행 중이며, 근본 패치 전까지 롤백이 가장 안전합니다.",
        hops: ["Event Hub (payment)", "prod-aks-02", "payment-worker (4 pods)", "pg-orders-kr"],
        focusHops: [2],
        metrics: [
          { label: "OOMKill 재시작", val: "4회 / 10분", th: "임계 2회 초과", tone: "sec", tip: "ExitCode 137" },
          { label: "힙 증가 속도", val: "+48 MiB/m", th: "평시 < 2 MiB/m", tone: "sre", tip: "제한 1.5GiB 도달" },
          { label: "정산 큐 적체", val: "312건", th: "임계 100건", tone: "sre", tip: "처리율 38% 저하" },
          { label: "정상 가용 파드", val: "4 / 8", th: "최소 6 파드", tone: "human", tip: "HPA 스케일 대기" },
        ],
        checklist: [
          { done: true, label: "ExitCode 137 파드 이벤트 및 힙 추이 수집", owner: "Huginn" },
          { done: true, label: "v2.14.3 배포 커밋 상관 관계 대조", owner: "Mimir" },
          { done: true, label: "v2.14.2 리비전 롤백 Dry-Run 검증 통과", owner: "Vidar" },
          { done: false, label: "롤백 승인 요청 초안 등록 및 검토", owner: "Var" },
        ],
        aiSummary: "배포 v2.14.3 이후 힙 사용량이 분당 48MiB씩 상승하는 선형 패턴이 확인되었습니다. Vidar가 이전 리비전 롤백 모의 검증(Dry-Run)을 통과했습니다.",
        phases: [
          { n: "1. 조사", st: "current", badge: "진행 중 · 75%", tone: "sre", who: "Mimir · Huginn" },
          { n: "2. 승인", st: "wait", badge: "초안 준비", tone: "neutral", who: "Var 대기" },
          { n: "3. 대응", st: "wait", badge: "예정", tone: "neutral", who: "Thor 대기" },
          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 대기" },
        ],
        timeline: [
          {
            time: "19:18:12", delta: "+00:00", actor: "Huginn", actorIcon: "/agent-icons/huginn.svg",
            category: "observe", catLabel: "클러스터 관측", tone: "sec",
            title: "payment-worker 파드 4개 ExitCode 137(OOMKill) 연속 관측",
            detail: "Kubernetes 이벤트 스트림에서 memory limit(1,536MiB) 초과에 따른 컨테이너 강제 종료 4건과 CrashLoopBackOff 진입을 확인했습니다.",
            chips: ["exit_code=137", "pods=4/8", "mem_limit=1.5GiB"],
            artifact: "cluster=prod-aks-02 | ns=payments | deploy=payment-worker | rev=v2.14.3"
          },
          {
            time: "19:20:44", delta: "+02:32", actor: "Mimir", actorIcon: "/agent-icons/mimir.svg",
            category: "analyze", catLabel: "원인 상관", tone: "sre",
            title: "v2.14.3 배포 시점(18:40)과 분당 +48MiB 힙 증가 상관 확인",
            detail: "과거 유사 장애 3건 및 최근 배포 이력을 교차 분석해 v2.14.3 직후부터 메모리 회수 실패 패턴이 시작되었음을 확인했습니다.",
            chips: ["slope=+48MiB/min", "deploy=v2.14.3", "similar_cases=3"],
            artifact: "commit_diff=v2.14.2..v2.14.3 | suspect_module=http_buffer_pool"
          },
          {
            time: "19:22:30", delta: "+04:18", actor: "Huginn", actorIcon: "/agent-icons/huginn.svg",
            category: "observe", catLabel: "영향 측정", tone: "sre",
            title: "정산 큐 적체 312건 확인 · 사용자 실시간 결제 성공률 정상",
            detail: "비동기 정산 큐만 312건 지연 중이며 동기 결제 승인 경로에는 직접 오류가 없음을 온톨로지 의존 그래프에서 확인했습니다.",
            chips: ["backlog=312", "sync_checkout=OK", "scope=async_worker"],
            artifact: "queue=payment-settlement | consumer_lag=312 | impact=degraded_async"
          },
          {
            time: "19:24:05", delta: "+05:53", actor: "Vidar", actorIcon: "/agent-icons/vidar.svg",
            category: "execute", catLabel: "모의 검증", tone: "live",
            title: "v2.14.2 롤백 사전 모의 검증(Dry-Run) 통과 · 승인 초안 준비",
            detail: "이전 안정 리비전(v2.14.2) 롤백 시 스키마 호환성 및 무중단 롤링 업데이트 가능 여부를 검증 완료했습니다.",
            chips: ["dry_run=PASS", "target_rev=v2.14.2", "schema_compat=true"],
            artifact: "rollback_plan=k8s.rollout_undo | estimated_recovery=45s"
          },
        ],
      },
      {
        id: "INC-2026-437", title: "kv-prod-kr 만료 임시 방화벽 예외 잔존", sub: "sec-shared-hub",
        resource: "kv-prod-kr", origin: "기준선 이탈 탐지 (Forseti)",
        icon: "/azure-icons/key-vault.svg", tone: "sre", status: "대응 중", severity: "높음", sevCode: "SEV-2",
        time: "19:12:30", elapsed: "경과 29분", sla: "보안 기준 30분",
        blastRadius: "운영 비밀 저장소 ACL · 2개 IP 규칙", confidence: "실행 입증", authorityMode: "A3 보안 회수 · HIL-8839",
        vertical: "보안·변경 안전", agents: ["Forseti", "Var", "Thor"],
        linkedHil: "HIL-8839",
        headline: "kv-prod-kr 만료 임시 IP 예외 2건 45분 잔존: HIL-8839 즉시 회수 대기",
        summary: "점검용 임시 IP 예외 2건이 만료 시각을 45분 경과해 보안 기준선(v2026.11.24)에서 이탈했습니다.",
        hypothesis: "점검 종료 후 자동 회수 타이머가 유지보수 창 연장 플래그와 충돌해 예외 규칙이 남았습니다.",
        recommendedAction: "만료 IP 2건 즉시 회수 및 기준선 복원 (최근 1h 접근 0건 · 서비스 영향 없음).",
        limitation: "공용 네트워크 허용 상태가 유지 중이므로 만료 전 승인(HIL-8839)이 필요합니다.",
        hops: ["외부 임시 IP (2건)", "kv-prod-kr Firewall", "운영 비밀 저장소"],
        focusHops: [1],
        metrics: [
          { label: "만료 초과 시간", val: "45분", th: "허용 0분", tone: "sec", tip: "18:20 만료 예정" },
          { label: "잔존 IP 예외", val: "2건", th: "기준선 0건", tone: "sec", tip: "203.0.113.42/32 외 1" },
          { label: "최근 1h 접근", val: "0건", th: "비정상 0건", tone: "live", tip: "실제 악용 흔적 없음" },
          { label: "기준선 준수율", val: "94%", th: "목표 100%", tone: "sre", tip: "v2026.11.24 대비 이탈" },
        ],
        checklist: [
          { done: true, label: "설정 기준선 v2026.11.24 대비 Diff 확정", owner: "Forseti" },
          { done: true, label: "최근 1시간 감사 로그 비정상 접근 0건 확인", owner: "Forseti" },
          { done: false, label: "HIL-8839 회수 승인 완료 대기", owner: "운영자 · Var" },
          { done: false, label: "Thor 격리 회수 및 Saga 해시 봉인", owner: "Thor · Saga" },
        ],
        aiSummary: "만료 예외 IP에서 최근 1시간 내 실제 접근 이력은 0건입니다. 즉시 회수해도 운영 서비스 영향이 없음을 변경 영향 분석으로 확인했습니다.",
        phases: [
          { n: "1. 조사", st: "done", badge: "완료 · 4분", tone: "live", who: "Forseti" },
          { n: "2. 승인", st: "done", badge: "요청됨", tone: "human", who: "Var · HIL-8839" },
          { n: "3. 대응", st: "current", badge: "승인 대기", tone: "sre", who: "Thor 회수 준비" },
          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "Saga 감사 봉인" },
        ],
        timeline: [
          {
            time: "19:05:00", delta: "+00:00", actor: "Forseti", actorIcon: "/agent-icons/forseti.svg",
            category: "observe", catLabel: "기준선 이탈", tone: "sec",
            title: "kv-prod-kr 방화벽 예외 2건 만료 45분 경과 탐지",
            detail: "설정 기준선 v2026.11.24 스냅샷 대비 허용 IP 2건이 만료 TTL을 초과해 잔존함을 확인했습니다.",
            chips: ["drift=2_rules", "expired=+45m", "baseline=v2026.11.24"],
            artifact: "resource=kv-prod-kr | extra_ips=[203.0.113.42/32,198.51.100.14/32]"
          },
          {
            time: "19:07:12", delta: "+02:12", actor: "Forseti", actorIcon: "/agent-icons/forseti.svg",
            category: "analyze", catLabel: "접근 감사", tone: "live",
            title: "최근 1시간 예외 IP 비밀 조회 0건 · 서비스 영향 없음 확인",
            detail: "Key Vault 감사 로그와 온톨로지 소비 서비스를 교차 확인해 회수 시 정상 워크로드 중단이 없음을 확인했습니다.",
            chips: ["ip_hits_1h=0", "service_impact=NONE"],
            artifact: "audit_query=kv_secret_get_last_60m | matched_from_temp_ips=0"
          },
          {
            time: "19:09:18", delta: "+04:18", actor: "Var", actorIcon: "/agent-icons/var.svg",
            category: "approval", catLabel: "승인 요청", tone: "human",
            title: "긴급 보안 회수 승인 요청 HIL-8839 등록",
            detail: "보안 방화벽 규칙 회수(net.revoke-kv-temp-ip) 승인 요청을 등록하고 만료 카운트다운을 시작했습니다.",
            chips: ["hil=HIL-8839", "ttl=6m", "risk=A3"],
            artifact: "approval_id=HIL-8839 | executor=isolated-executor"
          },
        ],
      },
      {
        id: "INC-2026-435", title: "kr-central-redis 일시적 응답 지연 급증", sub: "prod-core-kr",
        resource: "kr-central-redis", origin: "자동 탐지 (Heimdall)",
        icon: "/azure-icons/cache-redis.svg", tone: "live", status: "해결됨", severity: "보통", sevCode: "SEV-3",
        time: "18:55:20", elapsed: "5분 18초 만에 해결", sla: "SLA 30분 준수",
        blastRadius: "세션 캐시 클러스터 · 단일 인스턴스", confidence: "실행 입증", authorityMode: "A2 정책 자동 처리 완료",
        vertical: "복원력(SRE)", agents: ["Odin", "Heimdall", "Thor", "Vidar", "Saga"],
        linkedHil: null,
        headline: "Redis 지연 142ms → 18ms 정상 복구: A2 자동 정리 및 감사 봉인(#86638) 완료",
        summary: "세션 캐시 클러스터 지연이 142ms까지 상승했으나 A2 정책 범위 자동 정리 후 18ms로 회복되었습니다.",
        hypothesis: "세션 키 만료 스파이크로 인한 백그라운드 회수 작업이 일시적으로 CPU 88%를 점유했습니다.",
        recommendedAction: "후속 점검(15분 주기) 3회 연속 정상 확인 완료 · volatile-lru 정책 적용 완료.",
        limitation: "추가 재발 징후 없음 (운영 이력 #86638 해시 봉인 종결).",
        hops: ["web-gateway", "kr-central-redis", "session-store"],
        focusHops: [1],
        metrics: [
          { label: "최대 지연 → 현재", val: "142 → 18ms", th: "정상 < 25ms", tone: "live", tip: "87% 지연 회복" },
          { label: "CPU 점유율", val: "24%", th: "피크 88% 해소", tone: "live", tip: "정상 범위 복귀" },
          { label: "캐시 히트율", val: "98.4%", th: "목표 > 95%", tone: "live", tip: "정상 유지" },
          { label: "운영 이력", val: "#86638", th: "SHA-256 봉인", tone: "live", tip: "재현 검증 완료" },
        ],
        checklist: [
          { done: true, label: "Redis 지연 142ms 및 만료 키 스파이크 탐지", owner: "Heimdall" },
          { done: true, label: "A2 정책 범위 내 안전 캐시 정리 실행", owner: "Odin · Thor" },
          { done: true, label: "18ms 회복 독립 관측 및 후속 점검 예약", owner: "Vidar" },
          { done: true, label: "2단계 운영 이력(#86638) 해시 봉인", owner: "Saga" },
        ],
        aiSummary: "추가 재발 징후는 없으며 예약된 후속 점검(15분 주기)이 정상 상태를 3회 연속 확인했습니다.",
        phases: [
          { n: "1. 조사", st: "done", badge: "완료 · 1분", tone: "live", who: "Heimdall" },
          { n: "2. 승인", st: "done", badge: "A2 자동", tone: "live", who: "Odin 정책 통과" },
          { n: "3. 대응", st: "done", badge: "완료 · 2분", tone: "live", who: "Thor 실행" },
          { n: "4. 검증", st: "done", badge: "검증됨", tone: "live", who: "효과 검증기 · 운영 이력" },
        ],
        timeline: [
          {
            time: "18:50:02", delta: "+00:00", actor: "Heimdall", actorIcon: "/agent-icons/heimdall.svg",
            category: "observe", catLabel: "이상 탐지", tone: "sre",
            title: "kr-central-redis 지연 142ms 급증 감지",
            detail: "세션 캐시 p95 지연이 18ms에서 142ms로 상승하고 CPU 점유율이 88%에 도달했습니다.",
            chips: ["p95=142ms", "cpu=88%", "evicted_keys=14.2k"],
            artifact: "resource=kr-central-redis | metric=redis_cmd_p95"
          },
          {
            time: "18:51:15", delta: "+01:13", actor: "Odin", actorIcon: "/agent-icons/odin.svg",
            category: "analyze", catLabel: "정책 자동 승인", tone: "live",
            title: "저위험 A2 자동 캐시 정리(ops.flush-cache) 위임",
            detail: "승격 등록된 A2 저위험 복구 정책에 일치해 격리 실행기(Thor)에 멱등키와 함께 실행을 위임했습니다.",
            chips: ["risk=A2", "mode=ENFORCE", "action=ops.flush-cache"],
            artifact: "policy=auto_cache_reclaim_v2 | idem=idem-435-77a1"
          },
          {
            time: "18:55:20", delta: "+05:18", actor: "Vidar", actorIcon: "/agent-icons/vidar.svg",
            category: "execute", catLabel: "효과 검증 · 종결", tone: "live",
            title: "응답 지연 18ms 회복 독립 관측 검증 및 감사 봉인(#86638)",
            detail: "실행 결과 통지가 아닌 독립 관측 지표로 지연 18ms 회복을 확인하고 Saga 원장에 해시 봉인 후 종결했습니다.",
            chips: ["p95=18ms", "verified=true", "audit=#86638"],
            artifact: "continuation_id=cont-881 | sha256=4a9c8f12e0b4"
          },
        ],
      },
    ];
    let incFilter = "all";
    let incSevFilter = "all";
    let incSortMode = "recent";
    let incQuery = "";
    let incTimelineFilter = "all";
    let incTimelineExpandAll = false;
    let incActionTab = "dryrun";
    const incBulkSelected = new Set();
    let selectedIncId = INCIDENTS[0].id;
    let nextManualIncSeq = 442;

    function isAzureSubUuid(v) {
      return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(v || "").trim());
    }

    function toAzureArmResourceId(rawResource, subId) {
      const s = String(rawResource || "").trim();
      if (!s) return "";
      if (/^\/subscriptions\//i.test(s)) return s;
      const m = s.match(/^scope-[^/]+\/resource-?groups?\/([^/]+)\/providers\/(.+)$/i);
      if (m) {
        return `/subscriptions/${subId}/resourceGroups/${m[1]}/providers/${m[2]}`;
      }
      const mShort = s.match(/^scope-[^/]+\/resource-?groups?\/([^/]+)\/storage-?accounts\/([^/]+)$/i);
      if (mShort) {
        return `/subscriptions/${subId}/resourceGroups/${mShort[1]}/providers/Microsoft.Storage/storageAccounts/${mShort[2]}`;
      }
      return /^scope-/i.test(s) ? "" : s;
    }

    async function copyTextWithFallback(txt) {
      const text = String(txt || "");
      if (!text) return false;
      try {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(text);
          return true;
        }
      } catch (_e) {
        // Fall through to legacy textarea copy (works over non-HTTPS HTTP origins too)
      }
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.top = "-9999px";
        ta.style.left = "-9999px";
        document.body.appendChild(ta);
        ta.focus();
        ta.select();
        const ok = document.execCommand("copy");
        document.body.removeChild(ta);
        return Boolean(ok);
      } catch (_e2) {
        return false;
      }
    }

    function safeTfId(name) {
      const cleaned = String(name || "target").replace(/[^a-z0-9_]/gi, "_").replace(/^_+|_+$/g, "") || "target";
      return /^[0-9]/.test(cleaned) ? `r_${cleaned}` : cleaned;
    }

    function detectIncidentAdvisory(cur, allItems, curPlan) {
      const rawTitleLow = String(cur.rawTitle || "").toLowerCase();
      const ruleLow = String(cur.ruleId || "").toLowerCase();
      const rawResLow = String(cur.rawResource || "").toLowerCase();
      const resLeafLow = leafResourceName(rawResLow.replace(/^resource:/i, "")).toLowerCase();
      const related = [];

      const groupKeyFor = (it, plan) => {
        const t = String(it.rawTitle || "").toLowerCase();
        const r = String(it.ruleId || "").toLowerCase();
        const leaf = leafResourceName(String(it.rawResource || "").toLowerCase().replace(/^resource:/i, ""));
        if (/https-only|secure transfer to storage/.test(`${t} ${r}`)) return `https-only:${leaf}`;
        if (plan?.actionType === "security.defender.enable_opensourcerelationaldatabases") return `defender-oss-db:${it.rawSub || it.sub || ""}`;
        if (/encryptionathost|disk encryption|ca88aadc-6e2b|fc4d8e41-e223/.test(`${t} ${r}`)) return `vm-encryption:${it.rawSub || it.sub || ""}`;
        return "";
      };
      const myGroup = groupKeyFor(cur, curPlan);
      if (myGroup && Array.isArray(allItems)) {
        allItems.forEach((other) => {
          if (!other || other.id === cur.id || other.tone === "live") return;
          const op = buildIncidentRemediationPlan(other);
          if (groupKeyFor(other, op) === myGroup) {
            related.push({ id: other.id, title: other.title });
          }
        });
      }

      let caution = "";
      if (/https-only|secure transfer to storage/.test(`${rawTitleLow} ${ruleLow}`) && /nfs/i.test(resLeafLow)) {
        caution = "오탐 주의 (NFS FileStorage): Azure는 NFS 공유가 활성화된 FileStorage 계정에서 HTTPS 전용 강제(--https-only true)를 허용하지 않습니다. 네트워크 격리(VNet/PE)를 확인한 뒤 '상태 · 예외 ▾'에서 기한부 예외로 관리하는 것을 권장합니다.";
      } else if (/private-endpoint/.test(`${rawTitleLow} ${ruleLow}`) && /\/resource-?groups?\/mcapsgovernance\//i.test(rawResLow)) {
        caution = "예외 검토 권장 (관리형 거버넌스 리소스): mcapsgovernance 리소스 그룹의 공용 접근 차단(PublicNetworkAccess=Disabled) 계정입니다. 조직 정책상 관리형 계정이면 '상태 · 예외 ▾'에서 기한부 예외를 적용할 수 있습니다.";
      }
      return { related, caution };
    }

    function isLiteOpsMode() {
      return typeof window._fdaiIsLiteOpsMode === "function" && window._fdaiIsLiteOpsMode();
    }

    function resolveFallbackSubUuid() {
      const sel = document.getElementById("opsSubSelect");
      if (sel && sel.options) {
        const uuids = Array.from(sel.options)
          .map((o) => String(o.value || "").trim())
          .filter((v) => isAzureSubUuid(v));
        if (uuids.length === 1) return uuids[0];
      }
      return "";
    }

    function resolveSubDisplayLabel(rawSub) {
      const s = String(rawSub || "").trim();
      if (!s) return "구독 미지정 · 워크로드";
      const sel = document.getElementById("opsSubSelect");
      if (sel && sel.options) {
        const match = Array.from(sel.options).find((o) => String(o.value || "").trim().toLowerCase() === s.toLowerCase());
        if (match && match.textContent) {
          const lbl = match.textContent.trim();
          if (lbl && !/^전체/.test(lbl)) return lbl;
        }
      }
      return hSub(s);
    }

    function buildIncidentRemediationPlan(cur) {
      const ruleLow = String(cur.ruleId || "").toLowerCase();
      const rawTitleLow = String(cur.rawTitle || "").toLowerCase();
      const raw = `${rawTitleLow} ${ruleLow} ${String(cur.title || "").toLowerCase()}`;
      const rawSubCandidate = String(cur.rawSub || cur.sub || "").trim();
      const fallbackSubUuid = !isAzureSubUuid(rawSubCandidate) ? resolveFallbackSubUuid() : "";
      const subId = isAzureSubUuid(rawSubCandidate)
        ? rawSubCandidate
        : (fallbackSubUuid || "<subscription-id>");
      const rawResStr = String(cur.rawResource || cur.resource || "");
      const resLeaf = leafResourceName(rawResStr.replace(/^resource:/i, "") || "target-resource");
      const rgMatch = rawResStr.match(/\/resource-?groups?\/([^/]+)/i);
      const rgName = rgMatch ? rgMatch[1] : "<resource-group>";
      const isAzureRes = /^\/subscriptions\//i.test(rawResStr) || /^scope-[^/]+\/resource-?groups?\//i.test(rawResStr);
      const armId = isAzureRes ? toAzureArmResourceId(rawResStr, subId) : "";
      const cnt = Number(cur.resourceCount) || 1;
      const blast = cnt > 1 ? `영향 리소스 ${cnt.toLocaleString()}건 (${cur.resource || subId})` : `단일 대상 (${cur.resource || resLeaf})`;
      const affectedList = String(cur.affectedText || "")
        .split(",")
        .map((s) => s.trim())
        .filter((s) => s && !/^scope-/i.test(s));

      // 1) Azure Policy NonCompliant MUST match first so policy UUIDs (e.g. fc4d8e41, ca88aadc)
      //    are never hijacked by generic resource-keyword heuristics.
      //    Every known built-in policy definition emits a real, verified batch remediation script
      //    (not just read-only inspection) plus matching Terraform IaC and compliance rescan.
      if (ruleLow.startsWith("azure-policy.") || /azure policy noncompliant/.test(rawTitleLow)) {
        const pidMatch = [cur.policyDefinitionId, cur.ruleId, cur.rawTitle].join(" ").match(/[0-9a-f]{8}-[0-9a-f-]{27}/i);
        const pid = pidMatch ? pidMatch[0].toLowerCase() : "<policy-definition-id>";
        const policyKo = (window._fdaiAzurePolicyDefKo && window._fdaiAzurePolicyDefKo[pid]) || opsPolicyNameFromTitle(cur.rawTitle) || `정책 정의 ${pid.slice(0, 8)}…`;
        const POLICY_SPEC = {
          "fc9b3da7-8347-4380-8e70-0a0361d8dedd": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (관리 ID · Guest Config · 기준선 할당)`,
            actionType: "governance.policy.batch_linux_security_baseline",
            riskClass: "A2 · 대량 보안 기준선 적용 (무중단 · 승인 권장)",
            rollback: "대상 VM의 AzureLinuxBaseline 게스트 구성 할당 및 ConfigurationforLinux 확장 제거",
            stopCondition: "확장 설치 실패율 5% 초과 시 일괄 루프 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 주요 사유: GCExtensionIdentityMissing / GCExtensionMissing)`,
              `- 참고: AuditIfNotExists 할당이므로 az policy remediation create 대신 리소스 레벨 일괄 조치 수행`,
            ],
            after: [
              `+ 1) 비준수 Linux VM 전체에 시스템 할당 관리 ID(SystemAssigned) 활성화`,
              `+ 2) Microsoft.GuestConfiguration / ConfigurationforLinux 확장 일괄 설치`,
              `+ 3) AzureLinuxBaseline 게스트 구성 할당 후 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회 (중복 제거)
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 시스템 관리 ID + Guest Configuration 확장 + AzureLinuxBaseline 기준선 일괄 적용
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] 조치 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration \\
    --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/AzureLinuxBaseline?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"AzureLinuxBaseline\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `# 대상 Linux VM들에 Guest Configuration 확장 및 AzureLinuxBaseline 기준선 일괄 적용
resource "azurerm_virtual_machine_extension" "guest_config_linux" {
  for_each                   = toset(var.noncompliant_linux_vm_ids)
  name                       = "ConfigurationforLinux"
  virtual_machine_id         = each.value
  publisher                  = "Microsoft.GuestConfiguration"
  type                       = "ConfigurationforLinux"
  type_handler_version       = "1.26"
  auto_upgrade_minor_version = true
  automatic_upgrade_enabled  = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "linux_baseline" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "AzureLinuxBaseline"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
  depends_on = [azurerm_virtual_machine_extension.guest_config_linux]
}`,
          },
          "ae89ebca-1c92-4898-ac2c-9f63decb045c": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (OS별 확장 · 관리 ID 자동 설치)`,
            actionType: "governance.policy.batch_guest_config_extension",
            riskClass: "A2 · 대량 에이전트 확장 설치 (무중단 · 승인 권장)",
            rollback: "대상 VM에서 ConfigurationforLinux / ConfigurationforWindows 확장 제거",
            stopCondition: "확장 프로비저닝 실패율 5% 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · Guest Configuration 확장 미설치)`,
            ],
            after: [
              `+ 1) 비준수 VM 전체에 시스템 할당 관리 ID 활성화`,
              `+ 2) VM OS 유형(Linux/Windows) 자동 판별 후 Guest Configuration 확장 일괄 설치`,
              `+ 3) 설치 완료 후 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) Guest Configuration 확장 미설치 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 관리 ID 부여 및 OS별 Guest Configuration 확장 일괄 설치
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  OS_TYPE=$(az vm show --ids "$VM_ID" --query "storageProfile.osDisk.osType" -o tsv)
  EXT_NAME="ConfigurationforLinux"
  [ "$OS_TYPE" = "Windows" ] && EXT_NAME="ConfigurationforWindows"
  echo "[\${IDX}/\${TOTAL}] \${EXT_NAME} 설치 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration \\
    --name "$EXT_NAME" \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_virtual_machine_extension" "guest_config" {
  for_each                   = toset(var.noncompliant_vm_ids)
  name                       = "ConfigurationforLinux"
  virtual_machine_id         = each.value
  publisher                  = "Microsoft.GuestConfiguration"
  type                       = "ConfigurationforLinux"
  type_handler_version       = "1.26"
  auto_upgrade_minor_version = true
  automatic_upgrade_enabled  = true
}`,
          },
          "630c64f9-8b6b-4c64-b511-6544ceff6fd6": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (공개키 검증 가드 + sshd 강화)`,
            actionType: "governance.policy.batch_linux_ssh_key_only",
            riskClass: "A3 · 원격 접속 인증 변경 (승인 필수 · 잠김 방지 가드 포함)",
            rollback: "대상 VM에서 /etc/ssh/sshd_config.d/99-fdai-ssh-key-only.conf 삭제 후 sshd 재로드",
            stopCondition: "SSH 공개키 미등록 VM은 자동 건너뜀(Lockout 방지) · sshd 구문 오류 시 변경 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · SSH 비밀번호 인증 허용 또는 Guest Config 미구성)`,
            ],
            after: [
              `+ 1) authorized_keys 존재 여부 사전 검증 후(잠김 방지) PasswordAuthentication no 일괄 적용`,
              `+ 2) Guest Configuration 확장 및 LinuxNoPasswordForSSH 기준선 할당`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 공개키 사전 검증(잠김 방지) 후 sshd 비밀번호 인증 비활성화 + Guest Config 할당
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] SSH 키 인증 강제 적용 중: \${VM_ID}"
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  az vm run-command invoke --ids "$VM_ID" --command-id RunShellScript --scripts '
    if ! find /home /root -maxdepth 3 -path "*/.ssh/authorized_keys" -size +0c 2>/dev/null | grep -q .; then
      echo "SKIP: authorized_keys 없음 (원격 잠김 방지를 위해 변경 건너뜀)"
      exit 0
    fi
    mkdir -p /etc/ssh/sshd_config.d
    printf "PasswordAuthentication no\nChallengeResponseAuthentication no\n" > /etc/ssh/sshd_config.d/99-fdai-ssh-key-only.conf
    sshd -t && (systemctl reload sshd || systemctl reload ssh)
    echo "APPLIED: PasswordAuthentication no"
  ' --query "value[0].message" -o tsv
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/LinuxNoPasswordForSSH?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"LinuxNoPasswordForSSH\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "ssh_key_enforced" {
  for_each                        = var.linux_vms
  name                            = each.key
  resource_group_name             = each.value.resource_group_name
  disable_password_authentication = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "ssh_key_only" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "LinuxNoPasswordForSSH"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
}`,
          },
          "fc4d8e41-e223-45ea-9bf5-eada37891d87": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (구독 기능 등록 + VM 배치 재할당)`,
            actionType: "governance.policy.batch_encryption_at_host",
            riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
            rollback: "대상 VM 할당 해제 후 --set securityProfile.encryptionAtHost=false 적용 및 재시작",
            stopCondition: "VM 재시작 실패 또는 미지원 VM SKU 감지 시 해당 VM 중단 후 원인 확인",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · securityProfile.encryptionAtHost != true)`,
            ],
            after: [
              `+ 1) 구독 Microsoft.Compute/EncryptionAtHost 기능 등록 확인`,
              `+ 2) 비준수 VM 순차 할당 해제 -> encryptionAtHost=true -> 재시작 일괄 적용`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인 및 활성화
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 2단계를 실행하세요."
  exit 0
fi

# 2) 비준수 VM 순차 일괄 조치 (유지보수 창 권장 · 할당 해제 -> 암호화 활성화 -> 재시작)
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  CUR=$(az vm show --ids "$VM_ID" --query "securityProfile.encryptionAtHost" -o tsv || true)
  [ "$CUR" = "true" ] && { echo "[\${IDX}/\${TOTAL}] 이미 적용됨: \${VM_ID}"; continue; }
  echo "[\${IDX}/\${TOTAL}] EncryptionAtHost 적용 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "encrypted_host" {
  for_each                   = var.noncompliant_vms
  name                       = each.key
  resource_group_name        = each.value.resource_group_name
  encryption_at_host_enabled = true
}`,
          },
          "ca88aadc-6e2b-416c-9de2-5a0f01d1693f": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (EncryptionAtHost + Guest Config 검증)`,
            actionType: "governance.policy.batch_linux_disk_encryption",
            riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
            rollback: "대상 VM 할당 해제 후 securityProfile.encryptionAtHost=false 원복 및 재시작",
            stopCondition: "VM 재시작 실패 또는 미지원 SKU 발생 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · 암호화 미적용 또는 Guest Config 확장 누락)`,
            ],
            after: [
              `+ 1) 비준수 Linux VM 순차 EncryptionAtHost 활성화`,
              `+ 2) 관리 ID + ConfigurationforLinux 확장 + AzureLinuxVMEncryptionCompliance 할당`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 다시 실행하세요."
  exit 0
fi

# 2) 비준수 Linux VM 일괄 EncryptionAtHost 활성화 + Guest Config 암호화 준수 할당
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 Linux VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] 조치 중: \${VM_ID}"
  CUR=$(az vm show --ids "$VM_ID" --query "securityProfile.encryptionAtHost" -o tsv || true)
  if [ "$CUR" != "true" ]; then
    az vm deallocate --ids "$VM_ID"
    az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
    az vm start --ids "$VM_ID"
  fi
  az vm identity assign --ids "$VM_ID" --only-show-errors >/dev/null
  az vm extension set --ids "$VM_ID" \\
    --publisher Microsoft.GuestConfiguration --name ConfigurationforLinux \\
    --enable-auto-upgrade true --only-show-errors >/dev/null
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  az rest --method PUT \\
    --uri "https://management.azure.com\${VM_ID}/providers/Microsoft.GuestConfiguration/guestConfigurationAssignments/AzureLinuxVMEncryptionCompliance?api-version=2024-04-05" \\
    --body "{\\"location\\":\\"\${LOC}\\",\\"properties\\":{\\"guestConfiguration\\":{\\"name\\":\\"AzureLinuxVMEncryptionCompliance\\",\\"version\\":\\"1.*\\",\\"assignmentType\\":\\"Audit\\"}}}" \\
    --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "disk_encrypted" {
  for_each                   = var.noncompliant_linux_vms
  name                       = each.key
  resource_group_name        = each.value.resource_group_name
  encryption_at_host_enabled = true
}

resource "azurerm_policy_virtual_machine_configuration_assignment" "encryption_compliance" {
  for_each           = toset(var.noncompliant_linux_vm_ids)
  name               = "AzureLinuxVMEncryptionCompliance"
  location           = var.location
  virtual_machine_id = each.value
  configuration {
    assignment_type = "Audit"
    version         = "1.*"
  }
}`,
          },
          "013e242c-8828-4970-87b3-ab247555486d": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (리전별 Vault 자동 확보 + 백업 등록)`,
            actionType: "governance.policy.batch_vm_backup",
            riskClass: "A2 · 백업 보호 일괄 등록 (무중단 · 과금 발생)",
            rollback: "az backup protection disable --backup-management-type AzureIaasVM --delete-backup-data false",
            stopCondition: "Vault 생성 실패 또는 백업 정책 바인딩 오류 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · Azure Backup 미등록)`,
            ],
            after: [
              `+ 1) 비준수 VM 리전별 기존 Recovery Services Vault 재사용 (미존재 시 리전 Vault 자동 생성)`,
              `+ 2) DefaultPolicy 백업 정책으로 대상 VM 일괄 보호 활성화`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 백업 미등록 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "백업 미등록 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) VM 리전별 Recovery Services Vault 확보 후 DefaultPolicy 백업 일괄 등록
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  LOC=$(az vm show --ids "$VM_ID" --query "location" -o tsv)
  VAULT_INFO=$(az backup vault list --subscription "$SUB_ID" --query "[?location=='\${LOC}'] | [0].[resourceGroup, name]" -o tsv || true)
  if [ -z "$VAULT_INFO" ]; then
    VAULT_RG="rg-fdai-backup-\${LOC}"
    VAULT_NAME="rsv-fdai-backup-\${LOC}"
    az group create --subscription "$SUB_ID" -n "$VAULT_RG" -l "$LOC" --only-show-errors >/dev/null
    az backup vault create --subscription "$SUB_ID" -g "$VAULT_RG" -n "$VAULT_NAME" -l "$LOC" --only-show-errors >/dev/null
  else
    read -r VAULT_RG VAULT_NAME <<< "$VAULT_INFO"
  fi
  echo "[\${IDX}/\${TOTAL}] 백업 등록 (\${VAULT_NAME}): \${VM_ID}"
  az backup protection enable-for-vm --subscription "$SUB_ID" \\
    -g "$VAULT_RG" -v "$VAULT_NAME" \\
    --vm "$VM_ID" --policy-name "DefaultPolicy" --only-show-errors >/dev/null
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_recovery_services_vault" "fdai_backup" {
  name                = "rsv-fdai-backup-\${var.location}"
  location            = var.location
  resource_group_name = var.backup_resource_group_name
  sku                 = "Standard"
}

resource "azurerm_backup_protected_vm" "vm_backup" {
  for_each            = toset(var.noncompliant_vm_ids)
  resource_group_name = azurerm_recovery_services_vault.fdai_backup.resource_group_name
  recovery_vault_name = azurerm_recovery_services_vault.fdai_backup.name
  source_vm_id        = each.value
  backup_policy_id    = "\${azurerm_recovery_services_vault.fdai_backup.id}/backupPolicies/DefaultPolicy"
}`,
          },
          "f85bf3e0-d513-442e-89c3-1784ad63382b": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (Critical·Security 패치 일괄 설치)`,
            actionType: "governance.policy.batch_vm_security_patches",
            riskClass: "A3 · OS 보안 패치 및 조건부 재부팅 (승인 필수 · 유지보수 창 권장)",
            rollback: "패치 적용 직전 OS 디스크 스냅샷 복원 또는 패키지 버전 롤백",
            stopCondition: "실행 중이 아닌(Deallocated) VM은 자동 건너뜀 · 패치 실패율 5% 초과 시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 보안 업데이트 미적용)`,
            ],
            after: [
              `+ 1) 실행 중(VM running)인 비준수 VM에 Critical·Security 보안 패치 일괄 트리거`,
              `+ 2) 플랫폼 자동 패치 평가(AutomaticByPlatform) 활성화`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 보안 업데이트 미준수 VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "보안 업데이트 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) 실행 중인 VM에 Critical·Security 패치 일괄 설치 (--no-wait 비동기 트리거)
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  POWER=$(az vm show --ids "$VM_ID" -d --query "powerState" -o tsv || true)
  if [ "$POWER" != "VM running" ]; then
    echo "[\${IDX}/\${TOTAL}] 건너뜀(\${POWER:-unknown}): \${VM_ID}"
    continue
  fi
  echo "[\${IDX}/\${TOTAL}] Critical·Security 패치 설치 요청: \${VM_ID}"
  az vm install-patches --ids "$VM_ID" \\
    --classifications-to-include-linux Critical Security \\
    --maximum-duration PT2H \\
    --reboot-setting IfRequired --no-wait
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "auto_patched" {
  for_each              = var.noncompliant_linux_vms
  name                  = each.key
  resource_group_name   = each.value.resource_group_name
  patch_assessment_mode = "AutomaticByPlatform"
  patch_mode            = "AutomaticByPlatform"
}`,
          },
          "501541f7-f7e7-4cd6-868c-4190fdad3ac9": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for Servers P2 + VA 활성화)`,
            actionType: "governance.policy.enable_vm_vulnerability_assessment",
            riskClass: "A2 · 구독 단위 보안 평가 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name VirtualMachines --tier Free`,
            stopCondition: "구독 권한 부족 또는 Defender 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - 취약점 평가 솔루션 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Servers P2 + AgentlessVmScanning + MdeDesignatedSubscription 구독 일괄 활성화`,
              `+ 2) 전 VM 자동 취약점 평가(MDVM) 개시 및 정책 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 단위 Defender for Servers P2 + 에이전트리스/MDE 취약점 평가 일괄 활성화 (대상 VM ${cnt}대 전체 적용)
az security pricing create --subscription "$SUB_ID" \\
  --name VirtualMachines --tier Standard --subplan P2 \\
  --extensions name=AgentlessVmScanning isEnabled=True \\
  --extensions name=MdeDesignatedSubscription isEnabled=True

# 2) 적용 상태 확인 및 정책 준수 재평가 트리거
az security pricing show --subscription "$SUB_ID" --name VirtualMachines \\
  --query "{name:name, tier:pricingTier, subPlan:subPlan, extensions:extensions}" -o json
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "vm_va" {
  tier          = "Standard"
  resource_type = "VirtualMachines"
  subplan       = "P2"

  extension {
    name = "AgentlessVmScanning"
  }
  extension {
    name = "MdeDesignatedSubscription"
  }
}`,
          },
          "090c7b07-b4ed-4561-ad20-e9075f3ccaff": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for Containers + ACR 취약점 점검)`,
            actionType: "governance.policy.enable_acr_vulnerability_scanning",
            riskClass: "A2 · 구독 단위 ACR 이미지 스캔 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name Containers --tier Free`,
            stopCondition: "구독 권한 부족 또는 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} ACR · 사유: AssessmentNotFound - Defender 이미지 스캔 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Containers 활성화로 구독 내 전체 ACR(${cnt}개) 취약점 자동 스캔 개시`,
              `+ 2) 탐지된 CVE 이미지 목록 확인 후 베이스 이미지 재빌드 및 정책 재평가`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) Defender for Containers 활성화 - 구독 내 비준수 ACR ${cnt}개 전체 취약점 평가 자동 개시
az security pricing create --subscription "$SUB_ID" \\
  --name Containers --tier Standard

# 2) 탐지된 ACR 컨테이너 이미지 취약점 세부 항목 확인 (CVE 패치·재빌드 대상)
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "c0b7cfc6-3172-465a-b378-53c7ff2cc0d5" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, resource:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "containers" {
  tier          = "Standard"
  resource_type = "Containers"
}`,
          },
          "3ac7c827-eea2-4bde-acc7-9568cd320efa": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (에이전트리스 시크릿 스캔 활성화 + 탐지 조회)`,
            actionType: "governance.policy.enable_vm_secret_scanning",
            riskClass: "A2 · 구독 단위 시크릿 스캔 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name CloudPosture --tier Free`,
            stopCondition: "노출 시크릿 탐지 시 즉시 회전·Key Vault 이관 진행",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - 시크릿 스캔 미활성화)`,
            ],
            after: [
              `+ 1) Defender for Servers P2(AgentlessVmScanning) + Defender CSPM 활성화로 전체 VM 시크릿 스캔 개시`,
              `+ 2) 탐지된 평문 시크릿 목록 조회 후 Key Vault 이전·회전 및 정책 재평가`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 전체 VM 대상 에이전트리스 시크릿 스캔 일괄 활성화
az security pricing create --subscription "$SUB_ID" \\
  --name VirtualMachines --tier Standard --subplan P2 \\
  --extensions name=AgentlessVmScanning isEnabled=True
az security pricing create --subscription "$SUB_ID" \\
  --name CloudPosture --tier Standard

# 2) 탐지된 시크릿 노출 항목 확인 (발견 시 즉시 회전 후 Key Vault로 이전)
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "17618b1a-ed14-49bb-b37f-9f8ba967be8b" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, id:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "vm_secret_scan" {
  tier          = "Standard"
  resource_type = "VirtualMachines"
  subplan       = "P2"
  extension {
    name = "AgentlessVmScanning"
  }
}

resource "azurerm_security_center_subscription_pricing" "cspm_secret_scan" {
  tier          = "Standard"
  resource_type = "CloudPosture"
}`,
          },
          "6ba6d016-e7c3-4842-b8f2-4992ebc0d72d": {
            title: `Azure Policy · ${policyKo} 구독 일괄 조치 (Defender for SQL on Machines 활성화)`,
            actionType: "governance.policy.enable_sql_vm_vulnerability_assessment",
            riskClass: "A2 · 구독 단위 SQL VM 취약점 평가 일괄 활성화 (무중단 · 과금 발생)",
            rollback: `az security pricing create --subscription "${subId}" --name SqlServerVirtualMachines --tier Free`,
            stopCondition: "구독 권한 부족 또는 과금 한도 초과 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VMs · 사유: NotFound - SqlServerVirtualMachines 플랜 미활성화)`,
            ],
            after: [
              `+ 1) Defender for SQL Servers on Machines(SqlServerVirtualMachines) 구독 일괄 활성화`,
              `+ 2) SQL 취약점 평가(VA) 탐지 결과 조회 및 정책 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 단위 Defender for SQL Servers on Machines 일괄 활성화 (VM 내 SQL Server 취약점 평가)
az security pricing create --subscription "$SUB_ID" \\
  --name SqlServerVirtualMachines --tier Standard

# 2) 탐지된 SQL Server 취약점 평가(VA) 세부 항목 조회
az security sub-assessment list --subscription "$SUB_ID" \\
  --assessment-name "f97aa83c-9b63-4f9a-99f6-b22c4398f936" \\
  --query "[?status.code=='Unhealthy'].{title:displayName, severity:status.severity, id:id}" -o table || true

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_security_center_subscription_pricing" "sql_on_machines" {
  tier          = "Standard"
  resource_type = "SqlServerVirtualMachines"
}`,
          },
          "13a6c84f-49a5-410a-b5df-5b880c3fe009": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (Gen2 VM Trusted Launch 업그레이드)`,
            actionType: "governance.policy.batch_trusted_launch",
            riskClass: "A3 · VM 재할당 및 부팅 보안 전환 (승인 필수 · 유지보수 창 권장)",
            rollback: "Trusted Launch 전환은 보안 부팅/vTPM을 활성화하며 기존 OS 스냅샷으로 복원 가능",
            stopCondition: "Gen1 VM은 인플레이스 전환 불가하므로 자동 건너뜀 · 재시작 오류 시 즉시 중단",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} Linux VMs · 서명된 신뢰 부팅 미검증/미구성)`,
            ],
            after: [
              `+ 1) Gen2(V2) 비준수 Linux VM 순차 Trusted Launch(Secure Boot + vTPM) 일괄 활성화`,
              `+ 2) Gen1(V1) VM은 안전하게 건너뛰고 재생성 필요 목록으로 리포트`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 비준수 Linux VM 목록 조회
mapfile -t VM_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
TOTAL=\${#VM_IDS[@]}
echo "비준수 대상 VM: \${TOTAL}대"
[ "$TOTAL" -eq 0 ] && exit 0

# 2) Gen2 VM만 선별해 Trusted Launch (Secure Boot + vTPM) 일괄 전환 (Gen1은 인플레이스 미지원으로 건너뜀)
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  GEN=$(az vm show --ids "$VM_ID" -d --query "instanceView.hyperVGeneration" -o tsv || true)
  if [ "$GEN" != "V2" ]; then
    echo "[\${IDX}/\${TOTAL}] 건너뜀(Gen=\${GEN:-unknown}, Gen2 이미지로 재생성 필요): \${VM_ID}"
    continue
  fi
  echo "[\${IDX}/\${TOTAL}] Trusted Launch 활성화 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --security-type TrustedLaunch --enable-secure-boot true --enable-vtpm true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_linux_virtual_machine" "trusted_launch" {
  for_each            = var.noncompliant_gen2_vms
  name                = each.key
  resource_group_name = each.value.resource_group_name
  secure_boot_enabled = true
  vtpm_enabled        = true
}`,
          },
          "fc5e4038-4584-4632-8c85-c0448d374b2c": {
            title: `Azure Policy · ${policyKo} 일괄 조치 (비준수 VNet 서브넷 UDR 일괄 연결)`,
            actionType: "governance.policy.batch_firewall_udr",
            riskClass: "A3 · 네트워크 아웃바운드 라우팅 변경 (승인 필수 · 트래픽 단절 주의)",
            rollback: "az network vnet subnet update --ids <SUBNET_ID> --remove routeTable",
            stopCondition: "배포된 Azure Firewall이 없거나 예약 서브넷(AzureFirewallSubnet 등)인 경우 안전 중단/제외",
            before: [
              `- policyDefinitionName = ${pid} (${policyKo})`,
              `- complianceState = NonCompliant (${cnt} VNets · 인터넷 트래픽 Firewall 미경유)`,
            ],
            after: [
              `+ 1) 구독 내 배포된 Azure Firewall 프라이빗 IP 자동 조회 (미배포 시 안전 종료)`,
              `+ 2) 비준수 VNet별 Route Table(0.0.0.0/0 -> Firewall IP) 생성 및 워크로드 서브넷 일괄 연결`,
              `+ 3) 정책 준수 재평가 트리거`,
            ],
            cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1개 VNet만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 내 배포된 Azure Firewall 프라이빗 IP 조회 (확장 설치 불필요)
FW_ID=$(az resource list --subscription "$SUB_ID" --resource-type "Microsoft.Network/azureFirewalls" --query "[0].id" -o tsv || true)
if [ -z "$FW_ID" ]; then
  echo "중단: 구독에 배포된 Azure Firewall이 없습니다. 먼저 허브 VNet에 Azure Firewall을 배포하거나, 개발/격리 VNet은 '상태 · 예외 ▾'로 예외 처리하세요."
  exit 1
fi
FW_IP=$(az resource show --ids "$FW_ID" --query "properties.ipConfigurations[0].properties.privateIPAddress" -o tsv)
echo "감지된 Azure Firewall IP: \${FW_IP}"

# 2) 비준수 VNet별 UDR(0.0.0.0/0 -> Firewall) 생성 및 워크로드 서브넷 일괄 연결
mapfile -t VNET_IDS < <(az policy state list --subscription "$SUB_ID" \\
  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\
  --query "[].resourceId" -o tsv | sort -u)
IDX=0
for VNET_ID in "\${VNET_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  read -r VNET_RG VNET_NAME VNET_LOC < <(az network vnet show --ids "$VNET_ID" --query "[resourceGroup, name, location]" -o tsv)
  RT_NAME="rt-fdai-fw-\${VNET_NAME}"
  echo "[\${IDX}/\${#VNET_IDS[@]}] UDR 적용 중: \${VNET_NAME} (\${VNET_RG})"
  RT_ID=$(az network route-table create --subscription "$SUB_ID" -g "$VNET_RG" -n "$RT_NAME" -l "$VNET_LOC" --query id -o tsv)
  az network route-table route create --subscription "$SUB_ID" -g "$VNET_RG" --route-table-name "$RT_NAME" \\
    -n "default-via-firewall" --address-prefix "0.0.0.0/0" --next-hop-type VirtualAppliance --next-hop-ip-address "$FW_IP" --only-show-errors >/dev/null
  mapfile -t SUBNET_IDS < <(az network vnet subnet list --subscription "$SUB_ID" -g "$VNET_RG" --vnet-name "$VNET_NAME" \\
    --query "[?name!='AzureFirewallSubnet' && name!='AzureFirewallManagementSubnet' && name!='GatewaySubnet' && name!='AzureBastionSubnet'].id" -o tsv)
  for SUBNET_ID in "\${SUBNET_IDS[@]}"; do
    az network vnet subnet update --ids "$SUBNET_ID" --route-table "$RT_ID" --only-show-errors >/dev/null
  done
done

# 3) 정책 준수 상태 재평가 트리거
az policy state trigger-scan --subscription "$SUB_ID" --no-wait`,
            terraformHcl: `resource "azurerm_route_table" "fw_udr" {
  name                = "rt-fdai-fw-\${var.vnet_name}"
  location            = var.location
  resource_group_name = var.resource_group_name

  route {
    name                   = "default-via-firewall"
    address_prefix         = "0.0.0.0/0"
    next_hop_type          = "VirtualAppliance"
    next_hop_ip_address    = var.azure_firewall_private_ip
  }
}

resource "azurerm_subnet_route_table_association" "workload_subnets" {
  for_each       = toset(var.noncompliant_subnet_ids)
  subnet_id      = each.value
  route_table_id = azurerm_route_table.fw_udr.id
}`,
          },
        };
        const spec = POLICY_SPEC[pid];
        if (spec) {
          return {
            title: spec.title,
            actionType: spec.actionType,
            riskClass: spec.riskClass,
            mode: "enforce",
            rollback: spec.rollback,
            stopCondition: spec.stopCondition,
            blastRadius: blast,
            before: spec.before,
            after: spec.after,
            cliCmd: spec.cliCmd,
            terraformHcl: spec.terraformHcl,
          };
        }
        return {
          title: `Azure Policy · ${policyKo} 비준수 대상 점검 및 재평가`,
          actionType: "governance.policy.inspect_and_remediate",
          inspectOnly: true,
          riskClass: "A3 · 대량 정책 점검·시정 (승인 필수)",
          mode: "enforce",
          rollback: "정책 할당은 Audit 기준 유지 · 리소스별 설정 변경 시 직전 구성 스냅샷 복원",
          stopCondition: "대상 리소스 점검 실패 또는 변경 오류율 5% 초과 시 즉시 중지",
          blastRadius: blast,
          before: [
            `- policyDefinitionName = ${pid} (${policyKo})`,
            `- complianceState = NonCompliant (${cnt} resources)`,
          ],
          after: [
            `+ 1) az policy state list로 실제 할당명(policyAssignmentName)·효과(effect)·비준수 리소스 목록 확인`,
            `+ 2) 비준수 리소스 구성 보정 후 az policy state trigger-scan으로 준수 재평가`,
          ],
          cliCmd: `# 1) 정책 정의(이름·기본 효과) 확인 - UUID는 policyDefinitionName\naz policy definition show --name "${pid}" \\\n  --query "{name:displayName, effect:parameters.effect.defaultValue, mode:mode}" -o table\n\n# 2) 현재 구독의 비준수 리소스 · 실제 정책 할당명(assignment) · 효과(effect) 조회\naz policy state list --subscription "${subId}" \\\n  --filter "policyDefinitionName eq '${pid}' and complianceState eq 'NonCompliant'" \\\n  --query "[].{resource:resourceId, assignment:policyAssignmentName, effect:policyDefinitionAction}" -o table\n\n# 3) 리소스 조치 완료 후 정책 준수 상태 재평가 트리거\naz policy state trigger-scan --subscription "${subId}" --no-wait`,
          terraformHcl: `# 정책 정의 ID: ${pid} (${policyKo})\n# Audit / AuditIfNotExists 정책은 대상 리소스 Terraform 구성을 준수 상태로 갱신한 뒤 재평가합니다.\nterraform plan -refresh-only`,
        };
      }

      // 2) Defender for Storage PLAN (match Microsoft Defender for Storage explicitly -
      //    do NOT match generic defender.assessment.* storage findings like secure-transfer/HTTPS!)
      const isDefenderPlanRule =
        ruleLow.startsWith("defender.assessment.microsoft-defender-") ||
        /microsoft defender (?:for|cspm)/i.test(rawTitleLow);
      if (isDefenderPlanRule && /storage/.test(rawTitleLow + " " + ruleLow)) {
        return {
          title: "스토리지용 Microsoft Defender 플랜 활성화 (V2 · 악성코드·민감정보 탐지)",
          actionType: "security.defender.enable_storage_plan",
          riskClass: "A2 · 표준 보안 강화 (승인 권장)",
          mode: "enforce",
          rollback: `az security pricing create --subscription "${subId}" --name StorageAccounts --tier Free (약 15초)`,
          stopCondition: "구독 정책 거부 또는 과금 한도 초과 시 즉시 중단",
          blastRadius: blast,
          before: ["- defender_pricing.StorageAccounts.tier = Free", "- malware_scanning = disabled", "- sensitive_data_discovery = disabled"],
          after: ["+ defender_pricing.StorageAccounts.tier = Standard (subplan = DefenderForStorageV2)", "+ OnUploadMalwareScanning = True", "+ SensitiveDataDiscovery = True"],
          cliCmd: `# 1) 현재 Defender for Storage 플랜 상태 확인 (읽기 전용)\naz security pricing show --subscription "${subId}" --name StorageAccounts --query "{name:name, tier:pricingTier, subPlan:subPlan, extensions:extensions}" -o json\n\n# 2) Defender for Storage V2 + 악성코드 검사·민감정보 탐지 확장 활성화\naz security pricing create --subscription "${subId}" \\\n  --name StorageAccounts --tier Standard --subplan DefenderForStorageV2 \\\n  --extensions name=OnUploadMalwareScanning isEnabled=True \\\n  --extensions name=SensitiveDataDiscovery isEnabled=True`,
          terraformHcl: `resource "azurerm_security_center_subscription_pricing" "storage" {\n  tier          = "Standard"\n  resource_type = "StorageAccounts"\n  subplan       = "DefenderForStorageV2"\n\n  extension {\n    name = "OnUploadMalwareScanning"\n  }\n  extension {\n    name = "SensitiveDataDiscovery"\n  }\n}`,
        };
      }

      // 3) Defender PLANS - IMPORTANT: only match actual Defender plan enablement rules
      //    (never generic defender.assessment.* like Key Vault secret expiration), and match
      //    open-source/relational/postgresql BEFORE generic /servers/ so PostgreSQL SQL Defender
      //    maps to OpenSourceRelationalDatabases instead of VirtualMachines.
      if (isDefenderPlanRule && /(open-source|relational|postgresql|\bsql\b|servers|key\s*vault|containers|app\s*service|resource\s*manager|cspm)/.test(rawTitleLow + " " + ruleLow)) {
        const svcMap = [
          [/open-source|relational|postgresql/, "OpenSourceRelationalDatabases", "오픈소스 관계형 DB용 Defender (OpenSourceRelationalDatabases)", ""],
          [/\bsql\b/, "SqlServers", "SQL용 Defender (SqlServers)", ""],
          [/key\s*vault/, "KeyVaults", "Key Vault용 Defender (KeyVaults)", ""],
          [/containers/, "Containers", "컨테이너용 Defender (Containers)", ""],
          [/app\s*service/, "AppServices", "App Service용 Defender (AppServices)", ""],
          [/resource\s*manager/, "Arm", "Resource Manager용 Defender (Arm)", ""],
          [/cspm/, "CloudPosture", "Defender CSPM (CloudPosture)", ""],
          [/servers/, "VirtualMachines", "서버용 Defender (VirtualMachines · P2)", "P2"],
        ];
        const hit = svcMap.find(([rx]) => rx.test(raw)) || [null, "CloudPosture", "Microsoft Defender 보호 플랜", ""];
        const planName = hit[1];
        const subplan = hit[3];
        const subplanFlag = subplan ? ` --subplan ${subplan}` : "";
        const extraPreCheck = /postgresql/.test(raw)
          ? `# 보호 대상 PostgreSQL 유연한 서버 확인 (읽기 전용)\naz postgres flexible-server list --subscription "${subId}" --query "[].{name:name, rg:resourceGroup, location:location, state:state}" -o table\n\n`
          : "";
        return {
          title: `${hit[2]} 활성화 (Standard)`,
          actionType: `security.defender.enable_${planName.toLowerCase()}`,
          riskClass: "A2 · 표준 보안 강화 (승인 권장)",
          mode: "enforce",
          rollback: `az security pricing create --subscription "${subId}" --name ${planName} --tier Free (약 15초)`,
          stopCondition: "구독 권한 부족 또는 정책 거부 시 즉시 중단",
          blastRadius: blast,
          before: [`- defender_pricing.${planName}.tier = Free`],
          after: [`+ defender_pricing.${planName}.tier = Standard${subplan ? ` (subplan = ${subplan})` : ""}`],
          cliCmd: `${extraPreCheck}# 1) 현재 플랜 상태 확인 (읽기 전용)\naz security pricing show --subscription "${subId}" --name ${planName} --query "{name:name, tier:pricingTier, subPlan:subPlan}" -o table\n\n# 2) Defender Standard 플랜 활성화\naz security pricing create --subscription "${subId}" --name ${planName} --tier Standard${subplanFlag}`,
          terraformHcl: `resource "azurerm_security_center_subscription_pricing" "${planName.toLowerCase()}" {\n  tier          = "Standard"\n  resource_type = "${planName}"${subplan ? `\n  subplan       = "${subplan}"` : ""}\n}`,
        };
      }

      // 4) Storage HTTPS-only - batch-remediate all non-NFS accounts while auto-skipping NFS FileStorage!
      if (/https-only|secure transfer to storage/.test(raw)) {
        const likelyNfs = /nfs/i.test(resLeaf);
        const isMulti = cnt > 1;
        const singleCmd = `set -euo pipefail
SUB_ID="${subId}"
# 1) 스토리지 유형(kind) 및 NFS 파일 공유 여부 확인 (NFS 계정은 자동 건너뜀)
KIND=$(az storage account show --subscription "$SUB_ID" -g "${rgName}" -n "${resLeaf}" --query "kind" -o tsv)
HAS_NFS=$(az storage share-rm list --subscription "$SUB_ID" -g "${rgName}" --storage-account "${resLeaf}" --query "[?enabledProtocols=='NFS'] | length(@)" -o tsv 2>/dev/null || echo 0)
if [ "$KIND" = "FileStorage" ] || [ "\${HAS_NFS:-0}" -gt 0 ]; then
  echo "SKIP: ${resLeaf} 는 NFS FileStorage 계정입니다. Azure 제약상 --https-only true 적용이 불가하므로 VNet/Private Endpoint 격리 + 기한부 예외로 관리하세요."
  exit 0
fi

# 2) 일반 스토리지 계정 HTTPS 전용 전송 및 TLS 1.2 적용
az storage account update --subscription "$SUB_ID" -g "${rgName}" -n "${resLeaf}" --https-only true --min-tls-version TLS1_2`;
        const batchCmd = `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 HTTPS 비활성화 스토리지 계정 일괄 조회 후, NFS(FileStorage)만 자동 제외하고 HTTPS 전용 일괄 적용
mapfile -t SA_ROWS < <(az storage account list --subscription "$SUB_ID" \\
  --query "[?enableHttpsTrafficOnly==\`false\`].[id, resourceGroup, name, kind]" -o tsv)
echo "HTTPS 비활성화 스토리지 계정: \${#SA_ROWS[@]}건"
for ROW in "\${SA_ROWS[@]}"; do
  read -r SA_ID SA_RG SA_NAME SA_KIND <<< "$ROW"
  HAS_NFS=$(az storage share-rm list --subscription "$SUB_ID" -g "$SA_RG" --storage-account "$SA_NAME" --query "[?enabledProtocols=='NFS'] | length(@)" -o tsv 2>/dev/null || echo 0)
  if [ "$SA_KIND" = "FileStorage" ] || [ "\${HAS_NFS:-0}" -gt 0 ]; then
    echo "SKIP (NFS FileStorage 보호): \${SA_NAME} - 프라이빗 네트워크 격리 + '상태 · 예외 ▾' 등록 권장"
    continue
  fi
  echo "APPLY (--https-only true): \${SA_NAME} (\${SA_RG})"
  az storage account update --ids "$SA_ID" --https-only true --min-tls-version TLS1_2 --only-show-errors >/dev/null
done`;
        return {
          title: isMulti
            ? `스토리지 계정(${cnt}건) NFS 자동 제외 후 HTTPS 전용 전송 일괄 활성화`
            : likelyNfs
              ? `스토리지 계정(${resLeaf}) NFS 공유 여부 확인 및 HTTPS/네트워크 격리 조치`
              : `스토리지 계정(${resLeaf}) HTTPS 전용 전송 활성화`,
          actionType: likelyNfs ? "storage.verify_nfs_or_enforce_https" : "storage.enforce_https_only",
          riskClass: (likelyNfs || isMulti) ? "A3 · NFS 호환성 자동 가드 포함 (승인 권장)" : "A2 · 보안 기준선 복구 (승인 권장)",
          mode: "enforce",
          rollback: `az storage account update --subscription "${subId}" -g "${rgName}" -n "${resLeaf}" --https-only false (약 10초)`,
          stopCondition: "NFS FileStorage 계정은 자동 건너뜀(마운트 보호 · 프라이빗 네트워크 격리 + 기한부 예외 적용)",
          blastRadius: blast,
          before: (likelyNfs || isMulti)
            ? [
                `- storage_account(${isMulti ? `${cnt}건` : resLeaf}).enable_https_traffic_only = false`,
                `- 주의: FileStorage(NFSv4.1) 공유 계정은 Azure 정책상 --https-only true 거부(SecureTransferRequiredNotAllowedWithNfs) -> 스크립트가 자동 판별해 안전 건너뜀`,
              ]
            : [`- storage_account(${resLeaf}).enable_https_traffic_only = false`],
          after: [
            `+ 1) 일반 Blob/SMB 스토리지 계정 전체에 --https-only true --min-tls-version TLS1_2 일괄 적용`,
            `+ 2) NFS FileStorage 계정은 자동 보호(건너뜀) 및 VNet/Private Endpoint 격리 + 기한부 예외 안내`,
          ],
          cliCmd: isMulti ? batchCmd : singleCmd,
          terraformHcl: `# 주의: kind == "FileStorage"이고 NFS 공유를 사용하는 경우 https_traffic_only_enabled = false 유지가 필수입니다(네트워크 격리 + 예외 적용).\nresource "azurerm_storage_account" "${safeTfId(resLeaf)}" {\n  name                       = "${resLeaf}"\n  resource_group_name        = "${rgName}"\n  https_traffic_only_enabled = true\n  min_tls_version            = "TLS1_2"\n}`,
        };
      }

      // 5) Storage Private Endpoint
      if (/private-endpoint/.test(raw)) {
        return {
          title: `스토리지 계정(${resLeaf}) 프라이빗 엔드포인트 연결 구성`,
          actionType: "network.storage.attach_private_endpoint",
          riskClass: "A3 · 네트워크 경계 변경 (승인 필수)",
          mode: "enforce",
          rollback: `az network private-endpoint delete --subscription "${subId}" -g "${rgName}" -n "pe-${resLeaf}-blob" (약 60초)`,
          stopCondition: "DNS 해석 실패 또는 앱 연결 오류 시 즉시 중단",
          blastRadius: blast,
          before: [`- storage_account(${resLeaf}).private_endpoints = []`],
          after: [`+ private_endpoint = pe-${resLeaf}-blob (VNet 서브넷 바인딩)`, `+ private_dns_zone = privatelink.blob.core.windows.net`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
SA_ID="${armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.Storage/storageAccounts/${resLeaf}`}"

# 1) 스토리지 리전 자동 조회 및 동일 리전 VNet/서브넷 확인
LOC=$(az storage account show --ids "$SA_ID" --query "location" -o tsv)
echo "스토리지 리전: \${LOC} - 아래 VNet/서브넷 중 연결할 대상을 지정하세요:"
az network vnet list --subscription "$SUB_ID" --query "[?location=='\${LOC}'].{name:name, rg:resourceGroup, subnets:subnets[].name}" -o table

# 2) 프라이빗 엔드포인트 생성 (VNET_RG / VNET_NAME / PE_SUBNET 지정 후 실행)
VNET_NAME="<vnet-name>"
PE_SUBNET="<pe-subnet>"
az network private-endpoint create --subscription "$SUB_ID" -g "${rgName}" -l "$LOC" \\
  -n "pe-${resLeaf}-blob" --vnet-name "$VNET_NAME" --subnet "$PE_SUBNET" \\
  --private-connection-resource-id "$SA_ID" \\
  --group-id blob --connection-name "conn-${resLeaf}"`,
          terraformHcl: `resource "azurerm_private_endpoint" "pe_${safeTfId(resLeaf)}" {\n  name                = "pe-${resLeaf}-blob"\n  location            = var.location\n  resource_group_name = "${rgName}"\n  subnet_id           = var.private_endpoint_subnet_id\n  private_service_connection {\n    name                           = "conn-${resLeaf}"\n    private_connection_resource_id = "${armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.Storage/storageAccounts/${resLeaf}`}"\n    subresource_names              = ["blob"]\n    is_manual_connection           = false\n  }\n}`,
        };
      }

      // 6) Key Vault Diagnostic Settings - auto-resolves Log Analytics Workspace ID
      if (/diagnostic-settings|secret-store/.test(raw)) {
        const kvArm = armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.KeyVault/vaults/${resLeaf}`;
        return {
          title: `Key Vault(${resLeaf}) 진단 로그 설정 활성화`,
          actionType: "observability.keyvault.enable_diagnostics",
          riskClass: "A2 · 관측성 보강 (무중단)",
          mode: "enforce",
          rollback: `az monitor diagnostic-settings delete --subscription "${subId}" --name fdai-kv-audit --resource "${kvArm}" (약 10초)`,
          stopCondition: "Log Analytics 워크스페이스 미존재 시 안전 중단",
          blastRadius: blast,
          before: [`- key_vault(${resLeaf}).diagnostic_settings = []`],
          after: [`+ diagnostic_setting = "fdai-kv-audit" (AuditEvent + AllMetrics -> Log Analytics)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 첫 번째 Log Analytics 워크스페이스 ID 자동 조회 (특정 워크스페이스 지정 시 LAW_ID 직접 입력)
LAW_ID=$(az monitor log-analytics workspace list --subscription "$SUB_ID" --query "[0].id" -o tsv)
if [ -z "$LAW_ID" ]; then
  echo "중단: 구독에 Log Analytics 워크스페이스가 없습니다. 먼저 워크스페이스를 생성하세요."
  exit 1
fi
echo "연결 워크스페이스: \${LAW_ID}"

# 2) Key Vault 진단 로그 설정(Audit + AllMetrics) 생성
az monitor diagnostic-settings create --subscription "$SUB_ID" \\
  --name "fdai-kv-audit" \\
  --resource "${kvArm}" \\
  --workspace "$LAW_ID" \\
  --logs '[{"categoryGroup":"audit","enabled":true}]' \\
  --metrics '[{"category":"AllMetrics","enabled":true}]'`,
          terraformHcl: `resource "azurerm_monitor_diagnostic_setting" "kv_audit" {\n  name                       = "fdai-kv-audit"\n  target_resource_id         = "${kvArm}"\n  log_analytics_workspace_id = var.log_analytics_workspace_id\n  enabled_log { category_group = "audit" }\n  metric { category = "AllMetrics" }\n}`,
        };
      }

      // 7) Key Vault Secret Expiration - batch-sets UTC expiration on all secrets missing expires
      if (/key-vault-secrets-should-have-an-expiration|key vault secrets should have an expiration|비밀 만료일/.test(raw)) {
        const kvArm = armId || `/subscriptions/${subId}/resourceGroups/${rgName}/providers/Microsoft.KeyVault/vaults/${resLeaf}`;
        return {
          title: `Key Vault(${resLeaf}) 미설정 비밀 만료일 일괄 설정 (+180일)`,
          actionType: "security.keyvault.set_secret_expiration",
          riskClass: "A2 · 자격증명 수명주기 일괄 관리 (무중단)",
          mode: "enforce",
          rollback: `az keyvault secret set-attributes --subscription "${subId}" --vault-name "${resLeaf}" --name "<secret-name>" --expires "2028-12-31T00:00:00Z"`,
          stopCondition: "PublicNetworkAccess=Disabled인 경우 승인된 VNet/Private Link 호스트에서 실행 필요",
          blastRadius: blast,
          before: [
            `- key_vault(${resLeaf}).secrets[*].attributes.expires = null`,
            `- 주의: PublicNetworkAccess=Disabled인 Key Vault는 승인된 VNet/Private Link(점프박스·Bastion) 내부에서 실행 필요`,
          ],
          after: [`+ key_vault(${resLeaf}).secrets[*].attributes.expires = +180일 UTC (만료일 누락 비밀 전체 일괄 적용)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
VAULT="${resLeaf}"
EXPIRES_UTC=$(date -u -d "+180 days" +"%Y-%m-%dT00:00:00Z")

# 1) Key Vault 네트워크 접근 정책 확인 (관리 플레인)
az keyvault show --subscription "$SUB_ID" -g "${rgName}" -n "$VAULT" \\
  --query "{name:name, publicAccess:properties.publicNetworkAccess, rbac:properties.enableRbacAuthorization}" -o table

# 2) 만료일이 없는 모든 비밀을 조회해 UTC 만료일(+180일) 일괄 적용
# (주의: PublicNetworkAccess=Disabled인 경우 승인된 VNet/Private Endpoint 호스트에서 실행)
mapfile -t SECRETS < <(az keyvault secret list --subscription "$SUB_ID" --vault-name "$VAULT" \\
  --query "[?attributes.expires==null && attributes.enabled==\`true\`].name" -o tsv)
echo "만료일 미설정 활성 비밀: \${#SECRETS[@]}건 (적용 만료일: \${EXPIRES_UTC})"
for SECRET_NAME in "\${SECRETS[@]}"; do
  echo "만료일 설정 중: \${SECRET_NAME}"
  az keyvault secret set-attributes --subscription "$SUB_ID" --vault-name "$VAULT" \\
    --name "$SECRET_NAME" --expires "$EXPIRES_UTC" --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_key_vault_secret" "rotated_secret" {\n  name            = var.secret_name\n  value           = var.secret_value\n  key_vault_id    = "${kvArm}"\n  expiration_date = "2027-06-30T00:00:00Z"\n}`,
        };
      }

      // 8) Linux VM Disk Encryption / EncryptionAtHost (Defender assessment, batch across all noncompliant VMs)
      if (/azure disk encryption|encryptionathost|디스크 암호화/.test(raw)) {
        return {
          title: `Linux VM(${cnt > 1 ? `${resLeaf} 외 ${cnt - 1}대` : resLeaf}) 호스트 기반 암호화(EncryptionAtHost) 일괄 활성화`,
          actionType: "security.compute.enable_encryption_at_host",
          riskClass: "A3 · 대량 VM 재할당 필요 (승인 필수 · 유지보수 창 권장)",
          mode: "enforce",
          rollback: `az vm deallocate --ids "<VM_ID>" && az vm update --ids "<VM_ID>" --set securityProfile.encryptionAtHost=false && az vm start --ids "<VM_ID>"`,
          stopCondition: "VM 재시작 실패 또는 디스크 마운트 오류 시 즉시 중단",
          blastRadius: blast,
          before: [`- vm(${resLeaf}${cnt > 1 ? ` 등 ${cnt}대` : ""}).securityProfile.encryptionAtHost != true`],
          after: [`+ 구독 내 미적용 Linux VM 전체에 securityProfile.encryptionAtHost = true 일괄 배치 적용`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"
LIMIT=0   # 0=전체 일괄 조치, 시범 1대만 먼저 검증하려면 LIMIT=1 로 변경

# 1) 구독 EncryptionAtHost 기능 등록 확인 및 활성화
STATE=$(az feature show --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost --query "properties.state" -o tsv)
if [ "$STATE" != "Registered" ]; then
  az feature register --subscription "$SUB_ID" --namespace Microsoft.Compute --name EncryptionAtHost
  az provider register --subscription "$SUB_ID" --namespace Microsoft.Compute
  echo "EncryptionAtHost 기능 등록 진행 중(현재: \${STATE}). Registered 완료 후 다시 실행하세요."
  exit 0
fi

# 2) EncryptionAtHost 미적용 Linux VM 순차 일괄 조치 (할당 해제 -> 활성화 -> 재시작)
mapfile -t VM_IDS < <(az vm list --subscription "$SUB_ID" \\
  --query "[?storageProfile.osDisk.osType=='Linux' && securityProfile.encryptionAtHost!=\`true\`].id" -o tsv)
TOTAL=\${#VM_IDS[@]}
echo "EncryptionAtHost 미적용 Linux VM: \${TOTAL}대"
IDX=0
for VM_ID in "\${VM_IDS[@]}"; do
  IDX=$((IDX + 1))
  [ "$LIMIT" -gt 0 ] && [ "$IDX" -gt "$LIMIT" ] && break
  echo "[\${IDX}/\${TOTAL}] EncryptionAtHost 적용 중 (재할당 발생): \${VM_ID}"
  az vm deallocate --ids "$VM_ID"
  az vm update --ids "$VM_ID" --set securityProfile.encryptionAtHost=true --only-show-errors >/dev/null
  az vm start --ids "$VM_ID"
done`,
          terraformHcl: `resource "azurerm_linux_virtual_machine" "${safeTfId(resLeaf)}" {\n  for_each                   = var.noncompliant_linux_vms\n  name                       = each.key\n  resource_group_name        = each.value.resource_group_name\n  encryption_at_host_enabled = true\n}`,
        };
      }

      // 9) PostgreSQL Flexible Server High Availability - batch across all non-Burstable HA=Disabled servers
      if (/high-availability|postgresql/.test(raw)) {
        return {
          title: `PostgreSQL 유연한 서버(${cnt > 1 ? `${resLeaf} 외 ${cnt - 1}대` : resLeaf}) 영역 중복 고가용성(HA) 일괄 활성화`,
          actionType: "database.postgres.enable_zone_redundant_ha",
          riskClass: "A3 · DB 가용성 변경 (승인 필수 · 유지보수 창 권장)",
          mode: "enforce",
          rollback: `az postgres flexible-server update --ids "<PG_ID>" --zonal-resiliency Disabled`,
          stopCondition: "Burstable SKU는 자동 건너뜀 · 복제 지연 > 30초 또는 연결 오류 발생 시 중단",
          blastRadius: blast,
          before: [`- postgres(${resLeaf}${cnt > 1 ? ` 등 ${cnt}대` : ""}).high_availability.mode = Disabled`],
          after: [`+ postgres[*].high_availability.mode = ZoneRedundant (--zonal-resiliency Enabled · GeneralPurpose/MemoryOptimized 전체 일괄 적용)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) HA 비활성화 PostgreSQL 유연한 서버 전체 조회 후 GeneralPurpose/MemoryOptimized 서버에 일괄 HA 적용
mapfile -t PG_ROWS < <(az postgres flexible-server list --subscription "$SUB_ID" \\
  --query "[?highAvailability.mode=='Disabled'].[id, name, sku.tier, sku.name]" -o tsv)
echo "HA 비활성화 PostgreSQL 서버: \${#PG_ROWS[@]}대"
for ROW in "\${PG_ROWS[@]}"; do
  read -r PG_ID PG_NAME PG_TIER PG_SKU <<< "$ROW"
  if [ "$PG_TIER" = "Burstable" ]; then
    echo "SKIP (Burstable SKU는 HA 미지원 · GeneralPurpose로 스케일업 필요): \${PG_NAME} (\${PG_SKU})"
    continue
  fi
  echo "APPLY (--zonal-resiliency Enabled): \${PG_NAME} (\${PG_TIER}/\${PG_SKU})"
  az postgres flexible-server update --ids "$PG_ID" --zonal-resiliency Enabled --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_postgresql_flexible_server" "${safeTfId(resLeaf)}" {\n  for_each            = var.noncompliant_postgres_servers\n  name                = each.key\n  resource_group_name = each.value.resource_group_name\n  high_availability {\n    mode = "ZoneRedundant"\n  }\n}`,
        };
      }

      // 10) Web App Managed Identity - batch across ALL web apps with identity==null in ANY resource group
      if (/managed identity.*web apps/.test(raw)) {
        const apps = affectedList.length > 1 ? affectedList : [resLeaf];
        return {
          title: `웹 앱(${apps.length > 1 ? `${apps[0]} 외 ${apps.length - 1}건` : resLeaf}) 시스템 할당 관리 ID 일괄 활성화`,
          actionType: "identity.webapp.enable_managed_identity",
          riskClass: "A2 · 보안 기준선 복구 (무중단)",
          mode: "enforce",
          rollback: `az webapp identity remove --ids "<WEBAPP_ID>"`,
          stopCondition: "앱 재시작 오류 감지 시 즉시 중단",
          blastRadius: blast,
          before: [`- webapp(${apps.join(", ")}).identity.type = None`],
          after: [`+ 구독 내 관리 ID 미설정 웹 앱 전체에 identity.type = SystemAssigned 일괄 활성화 (리소스 그룹 자동 매칭)`],
          cliCmd: `set -euo pipefail
SUB_ID="${subId}"

# 1) 구독 내 관리 ID가 비활성화된 모든 웹 앱 ID 조회 (리소스 그룹 무관 자동 매칭)
mapfile -t APP_IDS < <(az webapp list --subscription "$SUB_ID" --query "[?identity==null].id" -o tsv)
echo "관리 ID 미설정 웹 앱: \${#APP_IDS[@]}건"
[ "\${#APP_IDS[@]}" -eq 0 ] && exit 0

# 2) 대상 웹 앱 전체에 시스템 할당 관리 ID 일괄 활성화
for APP_ID in "\${APP_IDS[@]}"; do
  echo "관리 ID 활성화 중: \${APP_ID}"
  az webapp identity assign --ids "$APP_ID" --only-show-errors >/dev/null
done`,
          terraformHcl: `resource "azurerm_linux_web_app" "${safeTfId(resLeaf)}" {\n  for_each            = var.noncompliant_web_apps\n  name                = each.key\n  resource_group_name = each.value.resource_group_name\n  identity { type = "SystemAssigned" }\n}`,
        };
      }

      // 11) Container restart / workload stability (non-Azure resource ref e.g. resource:compute/vm/gpu-validation)
      if (/container restart|컨테이너.*재시작/.test(raw)) {
        return {
          title: `${resLeaf} 워크로드 컨테이너 반복 재시작 원인 진단 및 안정화`,
          actionType: "sre.workload.diagnose_container_restarts",
          inspectOnly: true,
          riskClass: "A2 · 워크로드 진단·안정화 (승인 권장)",
          mode: "shadow",
          rollback: "직전 정상 리비전으로 롤아웃 복원 (kubectl rollout undo)",
          stopCondition: "재시작 빈도 증가 또는 CrashLoopBackOff 확산 시 즉시 중단",
          blastRadius: blast,
          before: [`- workload(${resLeaf}): 컨테이너 재시작 임계치 초과 (${cur.status})`],
          after: [`+ 원인(OOMKilled / Probe 실패 / 환경변수) 식별 후 리소스·프로브 기준선 안정화`],
          cliCmd: `set -euo pipefail
# 1) 비정상·재시작 누적 파드 및 최근 Warning 이벤트 확인
kubectl get pods -A --sort-by='.status.containerStatuses[0].restartCount' | tail -n 15
kubectl get events -A --sort-by='.lastTimestamp' --field-selector type=Warning | tail -n 20

# 2) 최다 재시작 파드 자동 선택 후 상세 상태·직전 종료 로그 점검
read -r NS POD < <(kubectl get pods -A --no-headers --sort-by='.status.containerStatuses[0].restartCount' | tail -n 1 | awk '{print $1, $2}')
if [ -n "\${NS:-}" ] && [ -n "\${POD:-}" ]; then
  echo "최다 재시작 파드: \${NS}/\${POD}"
  kubectl describe pod -n "$NS" "$POD"
  kubectl logs -n "$NS" "$POD" --previous --tail=100 || true
fi`,
          terraformHcl: `# 컨테이너 리소스 한도(requests/limits) 및 liveness/readiness 프로브 기준선 점검\n# kubectl rollout status deployment/<deployment-name> -n <namespace>\n# 문제 지속 시 직전 정상 버전으로 롤백:\n# kubectl rollout undo deployment/<deployment-name> -n <namespace>`,
        };
      }

      // 12) Reconciled / baseline drift or generic non-Azure incident
      if (/baseline drift|기준선 이탈|reconciled|정합화/.test(raw) || cur.tone === "live") {
        return {
          title: `${resLeaf} 기준선 정합화 검증 및 재발 방지 점검`,
          actionType: "governance.baseline.verify_reconciled",
          riskClass: "A1 · 사후 검증 (읽기 전용)",
          mode: "shadow",
          rollback: "변경 없음 (종결된 기준선 유지 상태)",
          stopCondition: "신규 드리프트 재감지 시 즉시 조사 재개",
          blastRadius: blast,
          before: [`- 대상(${resLeaf}): 설정 기준선 이탈 감지 이력`],
          after: [`+ 현재 상태: 기준선 정합화 완료 · 정기 드리프트 감시 유지`],
          cliCmd: subId !== "<subscription-id>"
            ? `# 구독 정책 준수 요약 확인 (읽기 전용)\naz policy state summarize --subscription "${subId}" --query "results.{nonCompliantResources:nonCompliantResources, nonCompliantPolicies:nonCompliantPolicies}" -o table`
            : `# 운영 기준선 및 최신 인벤토리 정합 상태 확인 (읽기 전용)\naz account list --query "[].{name:name, id:id, state:state}" -o table`,
          terraformHcl: `# Terraform 상태와 실제 리소스 간 드리프트 재검증 (변경 없음)\nterraform plan -refresh-only`,
        };
      }

      // Fallback for any other Azure or non-Azure incident
      return {
        title: `${cur.title} 권장 시정 조치 계획`,
        actionType: cur.ruleId ? `remediate.${String(cur.ruleId).replace(/[^a-z0-9._-]/gi, "_")}` : "operations.incident.remediate",
        inspectOnly: true,
        riskClass: "A3 · 승인 필수 변경 (격리 실행기 경유)",
        mode: "shadow",
        rollback: "직전 검증된 기준선 스냅샷으로 자동 복원",
        stopCondition: "오류율 상승 또는 헬스 체크 실패 시 즉시 중단",
        blastRadius: blast,
        before: [`- 현재 상태: ${cur.status} (${cur.sevCode || "SEV"} · ${cur.resource || resLeaf})`],
        after: [`+ 목표 상태: 기준선 준수 및 독립 효과 검증 통과`],
        cliCmd: armId
          ? `# 대상 리소스 상태 점검 (읽기 전용)\naz resource show --ids "${armId}" --output table`
          : isHashedResourceName(resLeaf)
          ? `# 저장된 대상 이름(${resLeaf})은 해시 값이라 리소스를 검색할 수 없습니다. 구독과 상태를 확인하세요 (읽기 전용)\naz account list --query "[].{name:name, id:id, state:state}" -o table`
          : `# 대상(${resLeaf}) 리소스 검색 (읽기 전용)\naz resource list${subId !== "<subscription-id>" ? ` --subscription "${subId}"` : ""} --query "[?contains(name, '${resLeaf}')].{name:name, type:type, rg:resourceGroup}" -o table`,
        terraformHcl: `# 대상(${resLeaf}) 기준선 드리프트 확인\nterraform plan -refresh-only`,
      };
    }

    function nowClockStr() {
      const d = new Date();
      return [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
    }

    function syncIncidentCounts() {
      const liteOps = isLiteOpsMode();
      const scoped = INCIDENTS.filter((it) => matchesSub(it.sub));
      const counts = {
        all: scoped.length,
        unresolved: scoped.filter((it) => it.tone !== "live").length,
        human: scoped.filter((it) => it.tone === "human").length,
        sre: scoped.filter((it) => it.tone !== "live" && it.tone !== "human").length,
        live: scoped.filter((it) => it.tone === "live").length,
      };
      const reviewCnt = scoped.filter((it) => it.tone !== "live" && it.tone !== "human" && it.status === "조치 검토").length;
      const sreLabel = liteOps
        ? `조치 검토 ${counts.sre}`
        : (reviewCnt > 0 ? `검토·대응 ${counts.sre}` : `대응 ${counts.sre}`);
      const labels = {
        all: `전체 ${counts.all}`,
        unresolved: `미해결 ${counts.unresolved}`,
        human: `승인 ${counts.human}`,
        sre: sreLabel,
        live: `해결 ${counts.live}`,
      };
      document.querySelectorAll("[data-inc-filter]").forEach((btn) => {
        const k = btn.getAttribute("data-inc-filter") || "all";
        if (k === "human") btn.hidden = liteOps;
        if (labels[k]) btn.textContent = labels[k];
      });
      const bulkHilBtn = document.getElementById("incBulkHilBtn");
      if (bulkHilBtn) bulkHilBtn.hidden = liteOps;
      const openCnt = counts.human + counts.sre;
      if (!isLiveDataMode() || hydratedPanels.has("incidents")) {
        setHubBadge("hubBadgeIncidents", String(openCnt), `진행 중 ${openCnt}건`);
      }
    }

    function incidentSevRank(it) {
      if (typeof it.sevRank === "number" && Number.isFinite(it.sevRank)) return it.sevRank;
      const raw = `${it.sevCode || ""} ${it.severity || ""}`.toLowerCase();
      if (/sev-?1|crit|p0|치명/.test(raw)) return 1;
      if (/sev-?2|high|p1|높음/.test(raw)) return 2;
      if (/sev-?3|med|p2|보통/.test(raw)) return 3;
      return 4;
    }

    function filteredIncidents() {
      const q = incQuery.trim().toLowerCase();
      const matched = INCIDENTS.filter((it) => {
        const subOk = matchesSub(it.sub);
        const fOk = incFilter === "all"
          || (incFilter === "unresolved" ? it.tone !== "live"
            : (incFilter === "sre" ? (it.tone !== "live" && it.tone !== "human") : it.tone === incFilter));
        const sevRaw = String(it.severity || "").toLowerCase();
        const sevOk = incSevFilter === "all"
          || (incSevFilter === "critical" && /sev-?1|crit|p0|치명/.test(sevRaw))
          || (incSevFilter === "high" && /sev-?2|high|p1|높음/.test(sevRaw))
          || (incSevFilter === "medium" && /sev-?3|med|p2|보통/.test(sevRaw))
          || (incSevFilter === "low" && /sev-?4|low|p3|낮음/.test(sevRaw))
          || sevRaw.includes(incSevFilter);
        const qOk = !q || `${it.id} ${it.canonicalId || ""} ${it.correlationId || ""} ${it.rawTitle || ""} ${it.title} ${it.summary || ""} ${it.sub} ${it.rawResource || ""} ${it.resource || ""} ${it.affectedText || ""} ${it.ruleId || ""} ${it.ruleLabelKo || ""} ${it.owner || ""} ${it.linkedHil || ""} ${it.status || ""} ${it.agents.join(" ")} ${it.severity}`.toLowerCase().includes(q);
        return subOk && fOk && sevOk && qOk && matchesOpsQuery("incidents", it);
      });
      if (incSortMode === "severity") {
        matched.sort((a, b) => {
          const resolvedDiff = (a.tone === "live" ? 1 : 0) - (b.tone === "live" ? 1 : 0);
          if (resolvedDiff !== 0) return resolvedDiff;
          const sevDiff = incidentSevRank(a) - incidentSevRank(b);
          if (sevDiff !== 0) return sevDiff;
          return (Number(b.openedMs) || 0) - (Number(a.openedMs) || 0);
        });
      } else if (incSortMode === "impact") {
        matched.sort((a, b) => {
          const cntDiff = (Number(b.resourceCount) || 1) - (Number(a.resourceCount) || 1);
          if (cntDiff !== 0) return cntDiff;
          const sevDiff = incidentSevRank(a) - incidentSevRank(b);
          if (sevDiff !== 0) return sevDiff;
          return (Number(b.openedMs) || 0) - (Number(a.openedMs) || 0);
        });
      } else if (incSortMode === "recent") {
        matched.sort((a, b) => (Number(b.openedMs) || 0) - (Number(a.openedMs) || 0));
      }
      return matched;
    }

    function renderIncidents() {
      syncIncidentCounts();
      const listEl = document.getElementById("incListBody");
      const centerEl = document.getElementById("incCenterPane");
      const inspEl = document.getElementById("incInspectorPane");
      const countEl = document.getElementById("incListCount");
      if (!listEl || !centerEl || !inspEl) return;
      if (isLiveDataMode() && !hydratedPanels.has("incidents") && !INCIDENTS.length) {
        if (countEl) countEl.textContent = "실측 데이터 불러오는 중…";
        const skelCards = Array.from({ length: 5 }, () =>
          domEl(
            "div",
            { className: "ops-inc-skeleton-card", attrs: { "aria-hidden": "true" } },
            domEl("div", { className: "ops-inc-skeleton-line", style: "width:42%" }),
            domEl("div", { className: "ops-inc-skeleton-line", style: "width:88%" }),
            domEl("div", { className: "ops-inc-skeleton-line", style: "width:56%" })
          )
        );
        listEl.replaceChildren(domEl("div", { className: "ops-inc-skeleton-list", attrs: { "aria-busy": "true" } }, ...skelCards));
        centerEl.replaceChildren(
          domEl(
            "div",
            { className: "wb-center-body", attrs: { "aria-busy": "true" } },
            domEl("p", { className: "ops-muted", text: "실제 운영 장애 데이터를 불러오는 중입니다…" }),
            domEl("div", { className: "ops-inc-skeleton-card", style: "margin-top:12px" },
              domEl("div", { className: "ops-inc-skeleton-line", style: "width:55%;height:16px" }),
              domEl("div", { className: "ops-inc-skeleton-line", style: "width:92%" }),
              domEl("div", { className: "ops-inc-skeleton-line", style: "width:76%" })
            )
          )
        );
        return;
      }
      const rows = filteredIncidents();
      const filterNames = { all: "전체", unresolved: "미해결만", human: "승인 대기", sre: "조사·대응", live: "해결됨" };
      if (countEl) countEl.textContent = `${rows.length} / ${INCIDENTS.length}건 · ${filterNames[incFilter] || incFilter}`;
      if (!rows.length) {
        const resetBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          id: "incResetAll",
          text: "필터 초기화",
          attrs: { "data-no-float-open": "true" },
          on: {
            click: () => {
              incFilter = "all"; incSevFilter = "all"; incQuery = "";
              const inp = document.getElementById("incSearchInput"); if (inp) inp.value = "";
              document.getElementById("incSearchClear")?.setAttribute("hidden", "");
              document.querySelectorAll("[data-inc-filter]").forEach((c) => {
                const on = c.getAttribute("data-inc-filter") === "all";
                c.classList.toggle("is-active", on);
                c.setAttribute("aria-pressed", String(on));
              });
              document.querySelectorAll("[data-inc-sev]").forEach((s) => {
                const on = s.getAttribute("data-inc-sev") === "all";
                s.classList.toggle("is-active", on);
                s.setAttribute("aria-pressed", String(on));
              });
              if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
                window.FdaiUrlState.set({ status: null, severity: null, q: null });
              } else if (typeof window.fdaiOpsUrlSet === "function") {
                window.fdaiOpsUrlSet({ status: null, severity: null, q: null });
              }
              renderIncidents();
              window.fdaiAnnounce?.(`장애 필터 초기화: ${filteredIncidents().length}건 표시`);
            },
          },
        });
        listEl.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty" }, domEl("span", { text: "조건에 일치하는 장애가 없습니다." }), resetBtn));
        centerEl.replaceChildren(mkEmptyBox("표시할 장애 항목이 없습니다", "최근 7일 범위 또는 현재 필터 조건에 일치하는 장애가 없습니다."));
        replaceInspectorBody(
          inspEl,
          domEl(
            "div",
            { className: "insp-card" },
            domEl("div", { className: "insp-title", text: "상태 요약" }),
            domEl("p", { className: "insp-summary", text: "활성 필터 조건에 해당하는 장애가 없습니다. 필터를 초기화하거나 새 인시던트를 수동 등록할 수 있습니다." })
          )
        );
        return;
      }
      if (!rows.some((r) => r.id === selectedIncId)) selectedIncId = rows[0].id;
      // A filter that hides the linked incident shows another one, so the address must name that one.
      if (activePanelId() === "incidents" && isHiddenLinkedIncident(window.fdaiV1Selection?.getSelectedItem?.(), INCIDENTS, rows)) {
        reflectSelectedItemUrl(selectedIncId);
      }
      // Sync bulk selection bar & header checkbox
      const visibleIds = new Set(rows.map((r) => r.id));
      Array.from(incBulkSelected).forEach((id) => { if (!visibleIds.has(id)) incBulkSelected.delete(id); });
      const bulkBarEl = document.getElementById("incBulkBar");
      const bulkCntEl = document.getElementById("incBulkCount");
      const bulkAllEl = document.getElementById("incBulkAllChk");
      if (bulkBarEl) bulkBarEl.hidden = incBulkSelected.size === 0;
      if (bulkCntEl) bulkCntEl.textContent = `${incBulkSelected.size}건 선택`;
      if (bulkAllEl) {
        bulkAllEl.checked = rows.length > 0 && incBulkSelected.size === rows.length;
        bulkAllEl.indeterminate = incBulkSelected.size > 0 && incBulkSelected.size < rows.length;
      }

      const incListFrag = document.createDocumentFragment();
      rows.forEach((it) => {
        const isSel = it.id === selectedIncId;
        const isBulk = incBulkSelected.has(it.id);
        const sevT = it.tone === "live" ? "live" : it.severity === "치명" ? "sec" : "sre";
        incListFrag.appendChild(
          domEl(
            "button",
            {
              type: "button",
              className: `wb-item${isSel ? " is-active" : ""}${isBulk ? " is-bulk-checked" : ""}`,
              attrs: { role: "option", "aria-selected": String(isSel), "data-inc-id": it.id, "data-fdai-nav-row": "1" },
              on: {
                click: (e) => {
                  if (e.target && e.target.closest && e.target.closest(".ops-inc-bulk-chk")) return;
                  selectedIncId = it.id;
                  incTimelineFilter = "all";
                  clearDeepLinkNotFound("incidents");
                  reflectSelectedItemUrl(selectedIncId);
                  renderIncidents();
                },
              },
            },
            domEl(
              "div",
              { className: "wb-item-top" },
              domEl(
                "span",
                { className: "ops-inline-flex", style: "gap:6px;min-width:0" },
                domEl("input", {
                  type: "checkbox",
                  className: "ops-inc-bulk-chk",
                  attrs: { "aria-label": `${it.id} 일괄 선택`, "data-no-float-open": "true", ...(isBulk ? { checked: "checked" } : {}) },
                  on: {
                    click: (ev) => ev.stopPropagation(),
                    change: (ev) => {
                      ev.stopPropagation();
                      if (ev.currentTarget.checked) incBulkSelected.add(it.id);
                      else incBulkSelected.delete(it.id);
                      renderIncidents();
                    },
                  },
                }),
                mkIcon(it.icon, "ops-ico-sm"),
                domEl("span", { text: it.id })
              ),
              mkBadge(sevT, it.sevCode || it.severity, false)
            ),
            domEl("div", { className: "wb-item-sub", attrs: { title: it.rawTitle || it.title }, text: it.title }),
            domEl(
              "div",
              { className: "wb-item-meta" },
              domEl(
                "span",
                { className: "ops-inline-flex", style: "gap:5px;min-width:0;flex-wrap:wrap" },
                mkBadge(it.tone, it.status, true),
                it.linkedHil
                  ? domEl("span", { className: "ops-inc-impact-pill", text: it.linkedHil })
                  : null,
                it.exemption
                  ? domEl("span", { className: "ops-inc-impact-pill", text: `예외 ${it.exemption.ttl_days || 30}일` })
                  : null,
                (Number(it.resourceCount) || 1) > 1
                  ? domEl("span", { className: "ops-inc-impact-pill", text: `${Number(it.resourceCount).toLocaleString()}개 리소스` })
                  : null
              ),
              domEl("span", { className: "ops-mono ops-wb-item-time", style: "white-space:nowrap;flex-shrink:0", attrs: { title: it.time }, text: it.shortTime || it.time })
            )
          )
        );
      });
      listEl.replaceChildren(incListFrag);

      const cur = rows.find((r) => r.id === selectedIncId) || rows[0];
      const liteOps = isLiteOpsMode();
      const incPlan = liteOps ? opsPlanForLite(buildIncidentRemediationPlan(cur)) : buildIncidentRemediationPlan(cur);
      const inspectOnly = liteOps && Boolean(incPlan.inspectOnly);
      const guide = inspectOnly ? opsInspectOnlyTexts(cur) : cur;
      const allTl = Array.isArray(cur.timeline) ? cur.timeline : [];
      const showTlFilters = allTl.length > 3;
      if (!showTlFilters && incTimelineFilter !== "all") incTimelineFilter = "all";
      const tlItems = allTl.filter((ev) => incTimelineFilter === "all" || ev.category === incTimelineFilter);
      const hasTlArtifact = allTl.some((ev) => Boolean(ev && ev.artifact));
      const sevTone = cur.tone === "live" ? "live" : cur.severity === "치명" ? "sec" : "sre";
      const focusSet = new Set(cur.focusHops || [Math.max(0, (cur.hops || [cur.resource || cur.sub]).length - 1)]);
      const hopsNodes = [];
      (cur.hops || [cur.resource || cur.sub]).forEach((h, idx, arr) => {
        const isFocus = focusSet.has(idx);
        const dotColor = sevTone === "neutral" ? "auto" : safeTone(sevTone);
        hopsNodes.push(
          domEl(
            "span",
            { className: `ops-inc-hop${isFocus ? " is-focus" : ""}` },
            isFocus ? domEl("span", { className: "cs-dot", style: `background:var(--sig-${dotColor})` }) : null,
            String(h ?? "")
          )
        );
        if (idx < arr.length - 1) {
          hopsNodes.push(domEl("span", { className: "ops-inc-hop-arrow", attrs: { "aria-hidden": "true" }, text: "›" }));
        }
      });
      const metricsNodes = (cur.metrics || []).map((m) =>
        domEl(
          "div",
          {
            className: "ops-inc-metric",
            attrs: {
              tabindex: "0",
              "data-ut-title": `${cur.id} · ${m.label}`,
              "data-ut-val": String(m.val ?? ""),
              "data-ut-meta": `${m.th ?? ""} · ${m.tip || ""}`,
              "data-ut-tone": safeTone(m.tone),
            },
          },
          domEl(
            "span",
            { className: "ops-inc-metric-k" },
            domEl("span", { className: "cs-dot", style: `background:var(--sig-${m.tone === "neutral" ? "auto" : safeTone(m.tone)})` }),
            String(m.label ?? "")
          ),
          domEl("span", { className: "ops-inc-metric-v", text: m.val }),
          domEl("span", { className: "ops-inc-metric-th", text: m.th })
        )
      );
      const checklistNodes = (guide.checklist || []).map((c) =>
        domEl(
          "li",
          { className: c.done ? "is-done" : "" },
          domEl("span", { text: `${c.done ? "✓" : "○"} ${c.label}` }),
          domEl("span", { className: "ops-inc-check-owner", text: c.owner })
        )
      );

      const cleanTitle = hCleanParens(cur.title);
      const cleanRes = hCleanParens(cur.resource || cur.sub);
      const showHeadline = Boolean(cur.headline) && hCleanParens(cur.headline).trim() !== cleanTitle.trim();
      const curPhase = (guide.phases || []).find((p) => p.st === "current") || (guide.phases || [])[(guide.phases || []).length - 1] || { n: "진행", badge: cur.status, who: "운영 제어" };
      const slaSub = cur.sla && !/^SLA 미설정/.test(String(cur.sla)) ? cur.sla : `관측 이력 ${allTl.length}건`;
      const incOntologyUrl = buildPanelItemUrl("ontology", cur.rawResource || cur.id);
      const incTraceQuickUrl = buildPanelItemUrl("trace", cur.correlationId || cur.id);
      const incRcaQuickUrl = buildPanelItemUrl("rca", cur.correlationId || cur.id);
      const incAuditQuickUrl = buildSafeAuditHref(cur.lastSeq ? `audit-${cur.lastSeq}` : (cur.correlationId || cur.id), cur.rawResource || cur.id);
      const incInterveneOpen = Boolean(window._opsIncInterveneOpen);

      // Lite has no approval queue: a stored approval link must not surface approval controls.
      const linkedApproval = liteOps ? null : cur.linkedHil;
      const isResolved = cur.tone === "live" || cur.status === "해결됨";
      const hypUnconfirmed = !cur.hypothesis || /대기|미확정|추정|가능성|1차|진행 중|분석 중|조사 중|추적|초기 관측|in progress|pending|investigating/i.test(String(cur.hypothesis));
      // The incident record has no cause analysis: a rule breach says what is wrong, not why.
      const causeMissing = cur.causeAnalyzed === false;
      const hasImpactPath = (cur.hops || []).length > 1;
      const causeTag = causeMissing
        ? "원인 미분석"
        : (isResolved ? "확인 완료" : (hypUnconfirmed ? "원인 확인 중" : "원인 분석 완료"));
      const causeLabel = causeMissing ? (isResolved ? "종결 내용" : "확인된 사실") : (isResolved ? "확인 원인" : "추정 원인");
      const impactLine = hasImpactPath ? `- 영향 경로: ${cur.hops.join(" > ")}` : `- 영향 대상: ${(cur.hops || [cleanRes])[0] || cleanRes} (영향 경로 미측정)`;
      const cleanSummarySentence = String(cur.summary || cleanTitle).trim().replace(/\.$/, "");
      const ruleBlufScope = [cur.affectedText || "영향 대상 1건", cur.ruleLabelKo || cur.vertical].filter(Boolean).join(" · ");
      const blufLine = isResolved
        ? `${cleanTitle} 건이 정상화되어 종결되었습니다. 사후 효과 검증과 기준선 유지 확인을 마쳤습니다.`
        : (liteOps
          ? (inspectOnly
            ? `${cleanSummarySentence}. 이 장애에는 조치 명령이 없고 상태를 확인하는 조회 명령만 제공합니다. 직접 조치한 뒤 '상태 재검증'으로 해소를 확인하세요.`
            : cur.isRuleConfirmed
            ? `규칙 위반(${ruleBlufScope})이 확인되었으며 Dry-Run · az CLI · Terraform 실행 가이드가 준비되었습니다. 조치 후 '상태 재검증'으로 해소를 확인하세요.`
            : `${cleanSummarySentence}. 권장 조치안(Dry-Run · az CLI · Terraform)을 검토·적용한 뒤 '상태 재검증'으로 해소를 확인하세요.`)
          : (cur.linkedHil
            ? `${cleanSummarySentence}. 자동 복구 전 담당자 승인(${cur.linkedHil})이 필요합니다.`
            : (cur.isRuleConfirmed
              ? `규칙 위반(${ruleBlufScope})이 확인되었으며 권장 조치안(Dry-Run · az CLI · Terraform)이 준비되었습니다. 조치안을 검토한 뒤 승인 요청을 상정하거나 직접 조치하세요.`
              : `${cleanSummarySentence}. 정확한 원인을 확인한 뒤 필요 시 개입 메모 또는 승인 요청을 진행하세요.`)));
      const blufActionLabel = isResolved
        ? "종결 완료 · 사후 검토"
        : (liteOps
          ? (inspectOnly ? "조회 명령만 제공 · 직접 조치 필요" : "조치 가이드 준비됨 · CLI/Terraform")
          : (cur.linkedHil ? `승인 결정 필요 · ${cur.linkedHil}` : (cur.isRuleConfirmed ? "조치안 준비됨 · 검토 및 승인" : "원인 확인 · 개입 검토")));
      const incBriefText = isResolved
        ? [
            `[사후 검토 보고 · ${cur.id}] ${cleanTitle}`,
            ``,
            `■ 핵심 결론`,
            `${blufLine}`,
            ``,
            `■ 1. 발생 경위 및 실제 결과 (검증된 사실)`,
            `- 발생 시각: ${cur.time} (${cur.elapsed || "종결됨"})`,
            `- 대상 리소스: ${cleanRes} · ${cur.vertical} (${hSub(cur.sub)})`,
            `- 심각도: ${cur.sevCode || "SEV"} (${cur.severity}) · 관측 이력 ${allTl.length}건`,
            `- 실제 결과: ${cur.summary}`,
            ``,
            `■ 2. ${causeMissing ? "종결 내용 (원인 미분석)" : "원인 분석"}`,
            `- ${cur.hypothesis || "기준선 대사 및 상태 복구 확인"}`,
            impactLine,
            ``,
            `■ 3. 독립 효과 검증 및 후속 조치`,
            ...(guide.checklist || []).map((c) => `- [${c.done ? "완료" : "미완료"}] ${c.label} (${c.owner})`),
            `- 후속 조치: ${cur.recommendedAction || "기준선 유지 관찰"}`,
          ].join("\n")
        : [
            `[상황 보고 · ${cur.id}] ${cleanTitle}`,
            ``,
            `■ 핵심 결론`,
            `${blufLine}`,
            ``,
            `■ 1. 검증된 사실`,
            `- 발생 시각: ${cur.time} (${cur.elapsed || "진행 중"})`,
            `- 대상 리소스: ${cleanRes} · ${cur.vertical} (${hSub(cur.sub)})`,
            `- 심각도: ${cur.sevCode || "SEV"} (${cur.severity}) · 현재 단계: ${curPhase.n} (${curPhase.badge})`,
            `- 관측 현상: ${cur.summary}`,
            ...(cur.metrics && cur.metrics.length
              ? cur.metrics.map((m) => `- 실측 지표 · ${m.label}: ${m.val} (${m.th})`)
              : [`- 실측 메트릭: 미측정 (연결된 표본 없음)`]),
            ``,
            `■ 2. 영향 및 원인 평가 (${causeMissing ? causeTag : (hypUnconfirmed ? "가설 · 미확정" : "확인됨")})`,
            `- ${causeLabel}: ${cur.hypothesis || "추가 원인 수집 대기 중"}`,
            impactLine,
            ``,
            `■ 3. 진행 조치`,
            ...(guide.checklist || []).map((c) => `- [${c.done ? "완료" : "대기"}] ${c.label} (${c.owner})`),
            ``,
            `■ 4. 다음 단계 및 필요한 지원`,
            `- 권장 조치: ${guide.recommendedAction || "대응 타임라인 확인 후 개입 여부 결정"}`,
            `- 권한 경계: ${liteOps ? "조회 전용 · 클라우드 변경은 담당자가 직접 수행" : "조회 전용 · 클라우드 변경 시 담당자 명시적 승인 필수"}`,
          ].join("\n");

      const incHeaderEl = domEl(
        "div",
        { className: "cs-workbench-header wb-center-head" },
        domEl(
          "div",
          { className: "cs-wb-head-row" },
          domEl(
            "div",
            { className: "cs-wb-title-col" },
            domEl(
              "h3",
              { className: "cs-wb-title" },
              domEl("img", { className: "ops-ico", src: safeIcon(cur.icon, "/azure-icons/monitor.svg"), alt: "" }),
              domEl("span", { text: `${cur.id} · ${cleanTitle}` })
            ),
            domEl("p", {
              className: "cs-wb-meta",
              attrs: { title: `${cur.rawSub || cur.sub || ""} · ${cur.rawResource || cleanRes}`.trim() },
              text: [
                resolveSubDisplayLabel(cur.sub),
                !(cur.sub && /^구독 범위\s*\(/.test(cleanRes)) ? cleanRes : "",
                cur.vertical,
                cur.origin || "자동 탐지",
                cur.owner ? `담당: ${cur.owner}` : "",
                cur.exemption ? `기한부 예외(${cur.exemption.ttl_days || 30}일)` : "",
              ].filter(Boolean).join(" · "),
            })
          ),
          domEl(
            "div",
            { className: "cs-wb-actions" },
            domEl("span", { className: `cs-badge tone-${safeTone(cur.tone)}` }, domEl("span", { className: "cs-dot" }), String(cur.status ?? "")),
            linkedApproval
              ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent", attrs: { "data-jump-hil": linkedApproval, "data-no-float-open": "true", "data-action-surface": "navigate" }, text: `연결 승인(${linkedApproval})` })
              : null,
            domEl("button", {
              type: "button",
              className: `cs-btn cs-btn-sm${incInterveneOpen ? " is-active" : ""}`,
              id: "incQuickInterveneToggle",
              attrs: { "aria-expanded": String(incInterveneOpen), "data-no-float-open": "true", "data-action-surface": "menu" },
              text: incInterveneOpen ? "개입 입력 접기" : "+ 개입 메모",
            }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incOpenInspectorBtn", attrs: { "data-action-surface": "sidebar" }, text: "AI 분석 요약" })
          )
        ),
        domEl(
          "div",
          { className: "cs-wb-linkbar", attrs: { "aria-label": "장애 교차 추적 바로가기" } },
          domEl(
            "div",
            { className: "cs-wb-links" },
            domEl("a", { className: "cs-wb-link", href: incOntologyUrl, attrs: { "data-action-surface": "navigate" }, text: "연결 리소스 영향" }),
            domEl("a", { className: "cs-wb-link", href: incTraceQuickUrl, attrs: { "data-action-surface": "navigate" }, text: "실행 추적" }),
            domEl("a", { className: "cs-wb-link", href: incRcaQuickUrl, attrs: { "data-action-surface": "navigate" }, text: "원인 분석" }),
            domEl("a", { className: "cs-wb-link", href: incAuditQuickUrl, attrs: { "data-action-surface": "navigate" }, text: "운영 이력" })
          ),
          domEl(
            "div",
            { className: "cs-wb-links" },
            domEl("button", { type: "button", className: "cs-wb-link", id: "incCopyBriefBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: isResolved ? "사후 보고서 복사" : "1분 상황 보고서 복사" }),
            domEl("button", { type: "button", className: "cs-wb-link", id: "incQuickCopyLink", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: "링크 복사" })
          )
        )
      );

      const incInterveneSection = domEl(
        "section",
        { className: "ops-inc-intervene-bar", id: "incInterveneDrawer", attrs: { "aria-label": "운영자 개입 요청" } },
        domEl("h4", { className: "cs-editorial-sec-title", text: "운영자 개입 요청 (조회 전용 운영 이력 기록 · 즉시 실행 안 함)" }),
        domEl(
          "div",
          { className: "toolbar-inline" },
          domEl(
            "select",
            { className: "cs-select", id: "incInterveneAction", attrs: { "aria-label": "개입 유형" } },
            domEl("option", { value: "guidance", text: "운영 가이드 메모 기록" }),
            domEl("option", { value: "dev_exception", text: "개발 예외 생성 요청" }),
            domEl("option", { value: "close", text: "개발 환경 종결 요청" })
          ),
          domEl("input", {
            type: "text",
            className: "cs-input",
            id: "incInterveneReason",
            style: "flex:1 1 200px",
            attrs: { maxlength: "2000", placeholder: "개입 사유 5자 이상 (변화 타임라인에 즉시 기록)...", "aria-label": "개입 사유" },
          }),
          domEl("button", { type: "button", className: "cs-btn cs-btn-accent", id: "incInterveneBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "modal", "data-action-risk": "write" }, text: "운영 개입 메모 기록 (변경 없음)" })
        )
      );
      incInterveneSection.hidden = !incInterveneOpen;

      const incTriageOpen = Boolean(window._opsIncTriageOpen);

      const curStatusVal = isResolved
        ? "resolved"
        : (cur.status === "효과 확인 중"
          ? "verifying"
          : (cur.status === "대응 진행 중"
            ? "responding"
            : (cur.status === "조치 검토" ? "review" : "investigating")));
      const incTriageStatusSelEl = domEl(
        "select",
        { className: "cs-select", id: "incTriageStatusSel", attrs: { "aria-label": "장애 상태 선택" } },
        ...[
          ["review", "조치 검토"],
          ["investigating", "조사 중"],
          ["responding", "대응 진행 중"],
          ["verifying", "효과 확인 중"],
          ["resolved", "해결 종결"],
        ].map(([val, text]) =>
          domEl("option", { value: val, attrs: val === curStatusVal ? { selected: "selected" } : undefined, text })
        )
      );

      const incTriageSection = domEl(
        "section",
        { className: "ops-inc-triage-bar", id: "incTriageBar", attrs: { "aria-label": "장애 상태·담당자·예외 및 에스컬레이션 관리" } },
        domEl(
          "div",
          { className: "ops-inc-triage-grid" },
          domEl(
            "div",
            { className: "ops-inc-triage-group is-compact" },
            domEl("label", { className: "ops-inc-triage-lbl", attrs: { for: "incTriageStatusSel" }, text: "상태 전환" }),
            domEl(
              "div",
              { className: "ops-inc-triage-row" },
              incTriageStatusSelEl,
              domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incApplyStatusBtn", attrs: { "data-no-float-open": "true" }, text: "상태 적용" })
            )
          ),
          domEl(
            "div",
            { className: "ops-inc-triage-group is-grow" },
            domEl("label", { className: "ops-inc-triage-lbl", attrs: { for: "incOwnerInput" }, text: "담당자 지정" }),
            domEl(
              "div",
              { className: "ops-inc-triage-row" },
              domEl("input", { type: "text", className: "cs-input", id: "incOwnerInput", attrs: { value: cur.owner || "", placeholder: "이름 또는 이메일", maxlength: "120" } }),
              domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incAssignOwnerBtn", attrs: { "data-no-float-open": "true" }, text: "담당 지정" })
            )
          ),
          domEl(
            "div",
            { className: "ops-inc-triage-group is-compact" },
            domEl("label", { className: "ops-inc-triage-lbl", attrs: { for: "incExemptDaysSel" }, text: "기한부 예외 · 오탐" }),
            domEl(
              "div",
              { className: "ops-inc-triage-row" },
              domEl(
                "select",
                { className: "cs-select", id: "incExemptDaysSel", attrs: { "aria-label": "예외 유효 기간" } },
                domEl("option", { value: "7", text: "7일 예외" }),
                domEl("option", { value: "14", text: "14일 예외" }),
                domEl("option", { value: "30", attrs: { selected: "selected" }, text: "30일 예외" }),
                domEl("option", { value: "90", text: "90일 예외" })
              ),
              domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incExemptTtlBtn", attrs: { "data-no-float-open": "true" }, text: "예외 적용" })
            )
          ),
          domEl(
            "div",
            { className: "ops-inc-triage-group is-share" },
            domEl("label", { className: "ops-inc-triage-lbl", text: "채널 에스컬레이션" }),
            domEl(
              "div",
              { className: "ops-inc-triage-row" },
              domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incEscalateSlackBtn", attrs: { "data-no-float-open": "true" }, text: "Slack 공유" }),
              domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incEscalateTeamsBtn", attrs: { "data-no-float-open": "true" }, text: "Teams 공유" })
            )
          )
        )
      );
      incTriageSection.hidden = !incTriageOpen;

      const incAdvisory = detectIncidentAdvisory(cur, INCIDENTS, incPlan);
      const incBlufSection = domEl(
        "section",
        { className: "cs-bluf-summary", attrs: { "aria-label": isResolved ? "장애 종결 핵심 결론" : "장애 상황 핵심 결론" } },
        domEl(
          "div",
          { className: "cs-bluf-main" },
          domEl(
            "span",
            { className: "cs-bluf-kicker" },
            domEl("span", { className: "cs-dot", style: `background:var(--sig-${safeTone(sevTone)})` }),
            `${isResolved ? "종결 결론 · 사후 검토" : "핵심 결론 · 현재 상황"} · ${cur.sevCode || "SEV"} ${cur.severity}${cur.elapsed && cur.elapsed !== "종결됨" ? ` · ${cur.elapsed}` : ""}`
          ),
          domEl("p", { className: "cs-bluf-text", text: blufLine }),
          (incAdvisory.caution || incAdvisory.related.length > 0)
            ? domEl(
                "div",
                { className: "ops-inc-advisory", id: "incAdvisoryStrip" },
                incAdvisory.caution
                  ? domEl(
                      "div",
                      { className: "ops-inc-advisory-row" },
                      domEl("span", { className: "ops-inc-advisory-txt", text: incAdvisory.caution }),
                      domEl("button", {
                        type: "button",
                        className: "cs-btn cs-btn-xs",
                        id: "incAdvisoryExemptBtn",
                        attrs: { "data-no-float-open": "true" },
                        text: "예외 · 오탐 검토 열기",
                      })
                    )
                  : null,
                incAdvisory.related.length > 0
                  ? domEl(
                      "div",
                      { className: "ops-inc-advisory-related" },
                      domEl("span", { className: "ops-inc-advisory-lbl", text: "연관·중복 탐지:" }),
                      ...incAdvisory.related.map((rel) =>
                        domEl("button", {
                          type: "button",
                          className: "ops-inc-related-chip",
                          attrs: { "data-jump-inc": rel.id, "data-no-float-open": "true", title: rel.title },
                          text: `${rel.id} →`,
                        })
                      )
                    )
                  : null
              )
            : null
        ),
        domEl(
          "div",
          { className: "cs-bluf-aside ops-inc-bluf-actions" },
          linkedApproval
            ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", id: "incPrimaryCtaBtn", attrs: { "data-jump-hil": linkedApproval, "data-no-float-open": "true", "data-action-surface": "navigate" }, text: `승인 결정하러 가기 (${linkedApproval})` })
            : (!isResolved
              ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", id: "incPrimaryCtaBtn", attrs: { "data-no-float-open": "true" }, text: inspectOnly ? "확인 방법 보기" : "조치안 · Dry-Run 보기" })
              : domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", id: "incPrimaryCtaBtn", attrs: { "data-no-float-open": "true" }, text: "해결 여부 재검증" })),
          domEl(
            "div",
            { className: "ops-inc-bluf-subbtns" },
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incReprobeBtn", attrs: { "data-no-float-open": "true", title: "권위 소스에서 최신 상태를 즉시 재관측합니다 (리소스 미변경)" }, text: "상태 재검증" }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incReanalyzeBtn", attrs: { "data-no-float-open": "true", title: "최신 이력과 토폴로지 기준으로 원인을 재분석합니다" }, text: "원인 재분석" }),
            domEl("button", { type: "button", className: `cs-btn cs-btn-sm${incTriageOpen ? " is-active" : ""}`, id: "incTriageToggleBtn", attrs: { "aria-expanded": String(incTriageOpen), "data-no-float-open": "true", "data-action-surface": "menu" }, text: "상태 · 예외" })
          )
        )
      );

      const incStepperEl = domEl(
        "ol",
        { className: "ops-inc-stepper", attrs: { "aria-label": liteOps ? "장애 대응 3단계 수명주기" : "장애 대응 4단계 수명주기" } },
        ...(guide.phases || []).map((p) => {
          const stClass = p.st === "done" ? "is-done" : (p.st === "current" ? "is-current" : "is-wait");
          const sym = p.st === "done" ? "✓" : p.st === "current" ? "●" : "○";
          const rawWho = String(p.who || "");
          const cleanWho = rawWho.replace(/\s*\([A-Z][a-z]+\)/g, "").trim() || rawWho;
          return domEl(
            "li",
            { className: `ops-inc-step ${stClass}` },
            domEl(
              "div",
              { className: "ops-inc-step-top" },
              domEl("span", { className: `ops-inc-step-sym ${stClass}`, text: sym }),
              domEl("span", { className: "ops-inc-step-name", text: p.n }),
              domEl("span", { className: "ops-inc-step-line", attrs: { "aria-hidden": "true" } })
            ),
            domEl(
              "div",
              { className: "ops-inc-step-meta", attrs: { title: rawWho } },
              domEl("span", { className: "ops-inc-step-state", text: p.badge }),
              domEl("span", { className: "ops-inc-step-who", text: `· ${cleanWho}` })
            )
          );
        })
      );

      const incTlFilterBtns = [
        ["all", "전체"],
        ["observe", "탐지·관측"],
        ["analyze", "분석·정책"],
        ["approval", liteOps ? "개입" : "승인·개입"],
        ["execute", "검증·실행"],
      ].map(([k, lbl]) =>
        domEl("button", { type: "button", className: `wb-chip${incTimelineFilter === k ? " is-active" : ""}`, attrs: { "data-tl-filter": k }, text: lbl })
      );

      const incTlItemNodes = tlItems.length
        ? tlItems.map((ev, idx) =>
            domEl(
              "li",
              { className: "ops-tl-item" },
              domEl("div", { className: "ops-tl-time" }, domEl("strong", { text: ev.time }), domEl("span", { text: ev.delta || "" })),
              domEl("div", { className: "ops-tl-rail", attrs: { "aria-hidden": "true" } }, domEl("span", { className: `ops-tl-node tone-${safeTone(ev.tone || "live")}` })),
              domEl(
                "div",
                { className: "ops-tl-body" },
                domEl(
                  "div",
                  { className: "ops-tl-row-head" },
                  domEl(
                    "span",
                    { className: "ops-tl-actor" },
                    ev.actorIcon
                      ? domEl("img", { className: "ops-ico-sm", src: safeIcon(ev.actorIcon, "/azure-icons/monitor.svg"), alt: "" })
                      : domEl("span", { className: "cs-dot", style: "background:var(--sig-human)" }),
                    domEl("span", { text: ev.actor }),
                    domEl("span", { className: "ops-tl-cat", text: `· ${ev.catLabel || "기록"}` })
                  ),
                  domEl("button", { type: "button", className: "ops-tl-link-btn", attrs: { "data-tl-open": String(idx), "data-action-surface": "sidebar" }, text: "상세 보기" })
                ),
                domEl("div", { className: "ops-tl-title", text: ev.title }),
                domEl("p", { className: "ops-tl-detail", text: ev.detail }),
                ev.chips && ev.chips.length
                  ? domEl("div", { className: "ops-tl-meta-inline" }, ...ev.chips.map((c) => domEl("span", { text: c })))
                  : null,
                incTimelineExpandAll && ev.artifact
                  ? domEl("div", { className: "ops-tl-artifact", text: ev.artifact })
                  : null
              )
            )
          )
        : [domEl("li", { className: "ops-wb-empty", style: "margin-top:8px" }, domEl("span", { text: "선택한 카테고리에 해당하는 타임라인 이벤트가 없습니다." }))];

      const incBodyEl = domEl(
        "div",
        { className: "wb-center-body" },
        domEl(
          "div",
          { className: "ops-inc-shell" },
          incInterveneSection,
          incBlufSection,
          incTriageSection,
          incStepperEl,
          domEl(
            "div",
            { className: "ops-inc-grid-2" },
            domEl(
              "div",
              { className: "ops-inc-left-col ops-inc-evidence-col" },
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "발생 경위 및 실제 결과" : "검증된 사실" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "01" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "발생 경위 및 실제 결과" : "검증된 사실" })),
                  domEl("span", { className: "cs-brief-tag", text: "확인된 사실" })
                ),
                domEl(
                  "dl",
                  { className: "cs-fact-grid is-single" },
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "발생 시각" }), domEl("dd", { text: `${cur.time}${cur.elapsed ? ` · ${cur.elapsed}` : ""}` })),
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "심각도 · 이력" }), domEl("dd", { text: `${cur.sevCode || "SEV"} (${cur.severity}) · ${slaSub}` })),
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "대상 · 영역" }), domEl("dd", { attrs: { title: cur.rawResource || "" }, text: `${cleanRes} · ${cur.vertical}` })),
                  cur.ruleLabelKo
                    ? domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "탐지 규칙" }), domEl("dd", { attrs: { title: cur.ruleId || "" }, text: cur.ruleLabelKo }))
                    : null,
                  cur.affectedText
                    ? domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "영향 범위" }), domEl("dd", { text: cur.affectedText }))
                    : domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "확인된 현상" }), domEl("dd", { text: cur.summary }))
                ),
                metricsNodes.length
                  ? domEl("div", { className: "ops-inc-metric-list" }, ...metricsNodes)
                  : domEl("p", { className: "cs-editorial-note", text: "연결된 실시간 성능 지표가 아직 수집되지 않았습니다." })
              ),
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "원인 분석 및 영향 경로" : "영향 및 원인 평가" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "02" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "원인 분석 및 영향 경로" : "영향 및 원인 평가" })),
                  domEl("span", { className: `cs-brief-tag ${causeMissing ? "is-warn" : (isResolved ? "is-ok" : (hypUnconfirmed ? "is-warn" : ""))}`.trim(), text: causeTag })
                ),
                domEl(
                  "dl",
                  { className: "cs-editorial-dl" },
                  cur.hypothesis ? domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: causeLabel }), domEl("dd", { text: cur.hypothesis })) : null,
                  domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: hasImpactPath ? "영향 경로" : "영향 대상" }), domEl("dd", null, domEl("div", { className: "ops-inc-hops" }, ...hopsNodes), hasImpactPath ? null : domEl("p", { className: "cs-editorial-note", text: "다른 리소스로 이어지는 영향 경로는 수집되지 않았습니다 (미측정)." }))),
                  guide.limitation ? domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: "판단 한계" }), domEl("dd", { style: "color:var(--cs-text-soft);font-size:13px", text: guide.limitation })) : null
                )
              ),
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "독립 효과 검증" : "진행 조치 및 체크리스트" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "03" }), domEl("h4", { className: "cs-brief-title", text: `${isResolved ? "독립 효과 검증" : "진행 조치 및 체크리스트"} (${(guide.checklist || []).filter((c) => c.done).length} / ${(guide.checklist || []).length})` })),
                  domEl("span", { className: `cs-brief-tag ${isResolved ? "is-ok" : ""}`.trim(), text: isResolved ? "검증 완료" : "진행 추적" })
                ),
                domEl("ul", { className: "ops-inc-checklist" }, ...checklistNodes)
              )
            ),
            domEl(
              "div",
              { className: "ops-inc-remediation-col" },
              domEl(
                "section",
                { className: "cs-brief-section", id: "incRemediationSection", attrs: { "aria-label": isResolved ? "기준선 유지 및 후속 조치" : "다음 단계 및 실행 가능한 조치안" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "04" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "기준선 유지 및 후속 조치" : (liteOps ? (inspectOnly ? "상태 확인 명령 (조회 전용)" : "권장 조치안 · Dry-Run 및 실행 가이드 (CLI · Terraform)") : "권장 조치안 · Dry-Run 및 승인 상정") })),
                  domEl("span", { className: "cs-brief-tag", text: incPlan.riskClass })
                ),
                domEl(
                  "div",
                  { className: "ops-inc-action-card", id: "incActionCard" },
                  domEl(
                    "div",
                    { className: "ops-inc-action-head" },
                    domEl("div", null,
                      domEl("strong", { className: "ops-inc-action-title", text: incPlan.title }),
                      domEl("p", { className: "ops-inc-action-meta", text: `영향 반경: ${incPlan.blastRadius} · 롤백: ${incPlan.rollback}` })
                    ),
                    domEl(
                      "div",
                      { className: "seg-group", attrs: { role: "tablist", "aria-label": "조치안 보기 전환" } },
                      domEl("button", { type: "button", className: `seg-btn${incActionTab === "dryrun" ? " is-active" : ""}`, attrs: { "data-inc-plan-tab": "dryrun", "aria-selected": String(incActionTab === "dryrun"), "data-no-float-open": "true" }, text: "Dry-Run Diff" }),
                      domEl("button", { type: "button", className: `seg-btn${incActionTab === "cli" ? " is-active" : ""}`, attrs: { "data-inc-plan-tab": "cli", "aria-selected": String(incActionTab === "cli"), "data-no-float-open": "true" }, text: "az CLI" }),
                      domEl("button", { type: "button", className: `seg-btn${incActionTab === "terraform" ? " is-active" : ""}`, attrs: { "data-inc-plan-tab": "terraform", "aria-selected": String(incActionTab === "terraform"), "data-no-float-open": "true" }, text: "Terraform" })
                    )
                  ),
                  incActionTab === "dryrun"
                    ? domEl(
                        "div",
                        { className: "ops-inc-diff-box" },
                        domEl("div", { className: "ops-inc-diff-col" },
                          domEl("span", { className: "ops-inc-diff-lbl", text: "변경 전 (현재 관측)" }),
                          ...incPlan.before.map((ln) => domEl("div", { className: "diff-line-del ops-mono", text: ln }))
                        ),
                        domEl("div", { className: "ops-inc-diff-col" },
                          domEl("span", { className: "ops-inc-diff-lbl", text: inspectOnly ? "조회 후 할 일" : "변경 후 (예상 시뮬레이션)" }),
                          ...incPlan.after.map((ln) => domEl("div", { className: "diff-line-add ops-mono", text: ln }))
                        )
                      )
                    : domEl(
                        "div",
                        { className: "ops-inc-code-wrap" },
                        domEl(
                          "div",
                          { className: "ops-inc-code-head" },
                          domEl("span", { className: "ops-inc-code-lang", text: incActionTab === "cli" ? "Azure CLI (bash)" : "Terraform (HCL)" }),
                          domEl("button", {
                            type: "button",
                            className: "cs-btn cs-btn-xs ops-inc-code-copy-btn",
                            id: "incCodeInlineCopyBtn",
                            attrs: {
                              "data-no-float-open": "true",
                              "data-action-surface": "copy",
                              "aria-label": incActionTab === "cli" ? "Azure CLI 명령어 복사" : "Terraform 코드 복사",
                            },
                            text: incActionTab === "cli" ? "명령어 복사" : "코드 복사",
                          })
                        ),
                        domEl(
                          "pre",
                          { className: "ops-inc-code-box ops-mono", text: incActionTab === "cli" ? incPlan.cliCmd : incPlan.terraformHcl }
                        )
                      ),
                  domEl(
                    "div",
                    { className: "ops-inc-safeguard-chips", attrs: { "aria-label": liteOps ? "실행 가이드 안전 점검" : "7대 안전장치 요약" } },
                    domEl("span", { className: "ops-inc-sg-chip", text: `중지 조건: ${incPlan.stopCondition}` }),
                    domEl("span", {
                      className: "ops-inc-sg-chip",
                      text: liteOps ? (inspectOnly ? "조회 명령만 제공 · 조치 후 상태 재검증" : "읽기 전용 관측 · Dry-Run 사전 검증 · 조치 후 상태 재검증") : "승인자 ≠ 실행자 · 2단계 감사 · 멱등키 고정",
                    })
                  ),
                  domEl(
                    "div",
                    { className: "ops-inc-action-foot" },
                    liteOps
                      ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", id: "incCopyPlanCodeBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: incActionTab === "terraform" ? "Terraform 복사" : "az CLI 복사" })
                      : (linkedApproval
                        ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", attrs: { "data-jump-hil": linkedApproval, "data-no-float-open": "true", "data-action-surface": "navigate" }, text: `연결된 승인 요청 열기 (${linkedApproval})` })
                        : domEl("button", { type: "button", className: "cs-btn cs-btn-sm ops-inc-btn-primary", id: "incCreateHilBtn", attrs: { "data-no-float-open": "true", "data-action-risk": "write" }, text: "승인 요청 생성" })),
                    liteOps
                      ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incCardReprobeBtn", attrs: { "data-no-float-open": "true" }, text: "상태 재검증" })
                      : domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incCopyPlanCodeBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: incActionTab === "terraform" ? "Terraform 복사" : "az CLI 복사" }),
                    domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incCardEscalateBtn", attrs: { "data-no-float-open": "true" }, text: "Slack/Teams 공유" })
                  )
                ),
                domEl("p", {
                  className: "cs-editorial-note",
                  text: liteOps
                    ? (inspectOnly ? guide.limitation : "Lite 모드 안내: 관찰 및 조치 가이드 전용 환경입니다. 제공된 az CLI·Terraform으로 직접 조치한 뒤 '상태 재검증' 또는 다음 자동 수집 주기에 해소가 반영됩니다.")
                    : "권한 경계: 이 화면은 직접 클라우드 리소스를 변경하지 않습니다. 승인 요청 상정 후 담당자 승인을 거쳐 격리 실행기에서만 수행됩니다.",
                })
              )
            ),
            domEl(
              "div",
              { className: "ops-tl-col", attrs: { role: "region", "aria-label": "변화 타임라인" } },
              domEl(
                "div",
                { className: "ops-tl-head" },
                domEl(
                  "div",
                  { className: "ops-tl-head-top" },
                  domEl("h4", { className: "cs-editorial-sec-title", text: `변화 타임라인 (${tlItems.length} / ${allTl.length}건)` }),
                  hasTlArtifact
                    ? domEl("button", { type: "button", className: "cs-wb-link", id: "incTlExpandBtn", attrs: { "aria-pressed": String(incTimelineExpandAll), "data-no-float-open": "true" }, text: incTimelineExpandAll ? "기록 ID 접기" : "기록 ID 펼치기" })
                    : null
                ),
                showTlFilters
                  ? domEl("div", { className: "wb-filter-chips", attrs: { role: "group", "aria-label": "타임라인 카테고리 필터" } }, ...incTlFilterBtns)
                  : null
              ),
              domEl("ol", { className: "ops-tl-list", attrs: { "aria-label": "장애 상세 타임라인 목록" } }, ...incTlItemNodes)
            )
          )
        )
      );
      centerEl.replaceChildren(incHeaderEl, incBodyEl);

      document.getElementById("incQuickInterveneToggle")?.addEventListener("click", () => {
        window._opsIncInterveneOpen = !window._opsIncInterveneOpen;
        const drawer = document.getElementById("incInterveneDrawer");
        const toggle = document.getElementById("incQuickInterveneToggle");
        if (drawer) drawer.hidden = !window._opsIncInterveneOpen;
        if (toggle) {
          toggle.setAttribute("aria-expanded", String(window._opsIncInterveneOpen));
          toggle.textContent = window._opsIncInterveneOpen ? "개입 입력 접기" : "+ 개입 메모";
        }
        if (window._opsIncInterveneOpen) document.getElementById("incInterveneReason")?.focus();
      });

      // Action Launchpad handlers: Primary CTA, Reprobe, Reanalyze, Triage, Plan Tabs, HIL Request, Escalate
      document.getElementById("incPrimaryCtaBtn")?.addEventListener("click", (e) => {
        const hilId = e.currentTarget.getAttribute("data-jump-hil");
        if (hilId) {
          window.location.href = `/operations/hil-queue?item=${encodeURIComponent(hilId)}`;
          return;
        }
        if (isResolved) {
          document.getElementById("incReprobeBtn")?.click();
          return;
        }
        if (incActionTab !== "dryrun") {
          incActionTab = "dryrun";
          renderIncidents();
        }
        const sec = document.getElementById("incRemediationSection");
        sec?.scrollIntoView({ behavior: "smooth", block: "nearest" });
      });

      document.getElementById("incAdvisoryExemptBtn")?.addEventListener("click", () => {
        window._opsIncTriageOpen = true;
        const bar = document.getElementById("incTriageBar");
        const btn = document.getElementById("incTriageToggleBtn");
        if (bar) bar.hidden = false;
        if (btn) { btn.classList.add("is-active"); btn.setAttribute("aria-expanded", "true"); }
        document.getElementById("incExemptDaysSel")?.focus();
      });

      document.querySelectorAll("[data-jump-inc]").forEach((jBtn) => {
        jBtn.addEventListener("click", () => {
          const targetId = jBtn.getAttribute("data-jump-inc");
          if (targetId && INCIDENTS.some((x) => x.id === targetId)) {
            selectedIncId = targetId;
            incTimelineFilter = "all";
            reflectSelectedItemUrl(selectedIncId);
            renderIncidents();
          }
        });
      });

      document.getElementById("incTriageToggleBtn")?.addEventListener("click", () => {
        window._opsIncTriageOpen = !window._opsIncTriageOpen;
        const bar = document.getElementById("incTriageBar");
        const btn = document.getElementById("incTriageToggleBtn");
        if (bar) bar.hidden = !window._opsIncTriageOpen;
        if (btn) {
          btn.classList.toggle("is-active", window._opsIncTriageOpen);
          btn.setAttribute("aria-expanded", String(window._opsIncTriageOpen));
        }
      });

      document.querySelectorAll("[data-inc-plan-tab]").forEach((tabBtn) => {
        tabBtn.addEventListener("click", () => {
          incActionTab = tabBtn.getAttribute("data-inc-plan-tab") || "dryrun";
          renderIncidents();
        });
      });

      const handlePlanCodeCopy = async (e) => {
        const txt = incActionTab === "terraform" ? incPlan.terraformHcl : incPlan.cliCmd;
        const ok = await copyTextWithFallback(txt);
        if (ok) {
          flashBtnFeedback(e.currentTarget, "복사됨 ✓", 1600);
          showToast(incActionTab === "terraform" ? "Terraform 코드를 클립보드에 복사했습니다." : "Azure CLI 명령어를 클립보드에 복사했습니다.");
        } else {
          showToast("클립보드 복사에 실패했습니다.");
        }
      };
      document.getElementById("incCopyPlanCodeBtn")?.addEventListener("click", handlePlanCodeCopy);
      document.getElementById("incCodeInlineCopyBtn")?.addEventListener("click", handlePlanCodeCopy);

      const runIncidentObservation = async (mode, btn) => {
        const prevTxt = btn?.textContent || "";
        if (btn) { btn.disabled = true; btn.textContent = mode === "reanalyze" ? "재분석 중…" : "재검증 중…"; }
        try {
          if (isLiveDataMode() && window.fdaiV1Live?.fetchJson) {
            const res = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/reprobe", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({ correlation_id: cur.correlationId || cur.id, mode }),
            });
            if (res.ok && res.data) {
              const stLabel = res.data.observed_state || cur.status;
              cur.timeline.push({
                time: nowClockStr(),
                delta: mode === "reanalyze" ? "재분석" : "재검증",
                actor: mode === "reanalyze" ? "원인 분석 (Mimir)" : "효과 검증기 (Vidar)",
                actorIcon: mode === "reanalyze" ? "/agent-icons/mimir.svg" : "/agent-icons/vidar.svg",
                category: mode === "reanalyze" ? "analyze" : "verify",
                catLabel: mode === "reanalyze" ? "원인 재분석" : "실시간 재검증",
                tone: "live",
                title: mode === "reanalyze" ? "최신 이력 기반 원인 재분석 완료" : "권위 소스 실시간 상태 재검증 완료",
                detail: `관측 출처: ${res.data.source || "live"} · 현재 상태: ${stLabel} · 누적 관측 이력 ${res.data.history_count ?? allTl.length}건 확인.`,
                chips: [mode === "reanalyze" ? "읽기 전용 재분석" : "독립 재관측", `상태: ${stLabel}`],
                artifact: `mode=${mode} · observed_unix_ms=${res.data.observed_unix_ms || Date.now()}`,
              });
              showToast(`${cur.id} ${mode === "reanalyze" ? "원인 재분석" : "실시간 상태 재검증"}을 완료했습니다.`);
              renderIncidents();
              opsPanelFetchedAt.delete("incidents");
              probeActivePanelApi("incidents", { force: true });
              return;
            }
            showToast("재관측 요청을 완료하지 못했습니다. 연결 상태를 확인하세요.");
            return;
          }
          showToast(`${cur.id} 최신 관측 상태를 확인했습니다.`);
        } catch (_err) {
          showToast("재관측 요청을 완료하지 못했습니다. 연결 상태를 확인하세요.");
        } finally {
          if (btn) { btn.disabled = false; btn.textContent = prevTxt; }
        }
      };
      document.getElementById("incReprobeBtn")?.addEventListener("click", (e) => runIncidentObservation("reprobe", e.currentTarget));
      document.getElementById("incCardReprobeBtn")?.addEventListener("click", (e) => runIncidentObservation("reprobe", e.currentTarget));
      document.getElementById("incReanalyzeBtn")?.addEventListener("click", (e) => runIncidentObservation("reanalyze", e.currentTarget));

      const submitGovernedTriage = async (payload, btn, successMsg, onLocalApply) => {
        const prevTxt = btn?.textContent || "";
        if (btn) { btn.disabled = true; btn.textContent = "처리 중…"; }
        try {
          if (isLiveDataMode() && window.fdaiV1Live?.fetchJson) {
            const res = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/intervention", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({ correlation_id: cur.correlationId || cur.id, ...payload }),
            });
            if (res.ok && res.data?.recorded) {
              if (typeof onLocalApply === "function") onLocalApply(res.data);
              showToast(successMsg);
              renderIncidents();
              opsPanelFetchedAt.delete("incidents");
              probeActivePanelApi("incidents", { force: true });
              probeSummaryForBadges();
              return true;
            }
            showToast(`${cur.id}: 운영 원장 저장이 거부되었습니다 (${res.data?.error || res.data?.reason || "권한 확인 필요"}).`);
            return false;
          } else {
            if (typeof onLocalApply === "function") onLocalApply({ sample: true });
            showToast(`${successMsg} (Sample 모드)`);
            renderIncidents();
            return true;
          }
        } catch (_err) {
          showToast("요청 처리 중 오류가 발생했습니다.");
          return false;
        } finally {
          if (btn) { btn.disabled = false; btn.textContent = prevTxt; }
        }
      };

      document.getElementById("incApplyStatusBtn")?.addEventListener("click", async (e) => {
        const btn = e.currentTarget;
        const stVal = document.getElementById("incTriageStatusSel")?.value || "responding";
        const stTextMap = { review: "조치 검토", investigating: "조사 중", responding: "대응 진행 중", verifying: "효과 확인 중", resolved: "해결됨" };
        const reason = `운영자가 장애 상태를 '${stTextMap[stVal] || stVal}'(으)로 전환했습니다.`;
        if (!await confirmOpsAction({
          button: btn, target: `${cur.id} · ${cur.title}`,
          impact: `장애 상태를 '${stTextMap[stVal] || stVal}'(으)로 기록합니다 (클라우드 리소스 직접 변경 없음).`,
          reason, snapshot: () => JSON.stringify([cur.id, stVal]),
        })) return;
        await submitGovernedTriage(
          { action: "triage_status", target_status: stVal, reason },
          btn,
          `${cur.id} 상태가 '${stTextMap[stVal]}'(으)로 반영되었습니다.`,
          () => {
            cur.status = stTextMap[stVal] || cur.status;
            cur.tone = stVal === "resolved" ? "live" : (cur.tone === "live" ? "sre" : cur.tone);
            const leadWho = hActor((cur.agents && cur.agents[0]) || "Heimdall");
            if (liteOps) {
              if (stVal === "resolved") {
                cur.phases = [
                  { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadWho },
                  { n: "2. 조치 가이드", st: "done", badge: "확인 완료", tone: "live", who: "운영자 · CLI/Terraform" },
                  { n: "3. 해소 재검증", st: "done", badge: "검증됨", tone: "live", who: "상태 재검증 · 자동 수집" },
                ];
              } else if (stVal === "verifying") {
                cur.phases = [
                  { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadWho },
                  { n: "2. 조치 가이드", st: "done", badge: "적용 완료", tone: "live", who: "운영자 · CLI/Terraform" },
                  { n: "3. 해소 재검증", st: "current", badge: "효과 확인 중", tone: "sre", who: "상태 재검증 · 자동 수집" },
                ];
              } else if (stVal === "responding") {
                cur.phases = [
                  { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadWho },
                  { n: "2. 조치 가이드", st: "current", badge: "대응 진행 중", tone: "sre", who: "운영자 · CLI/Terraform" },
                  { n: "3. 해소 재검증", st: "wait", badge: "예정", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                ];
              } else if (stVal === "review") {
                cur.phases = [
                  { n: "1. 탐지·관측", st: "done", badge: "규칙 확인", tone: "live", who: leadWho },
                  { n: "2. 조치 가이드", st: "current", badge: "조치 검토", tone: "sre", who: "CLI · Terraform 준비됨" },
                  { n: "3. 해소 재검증", st: "wait", badge: "대기", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                ];
              } else {
                cur.phases = [
                  { n: "1. 탐지·관측", st: "current", badge: "조사 중", tone: "sre", who: leadWho },
                  { n: "2. 조치 가이드", st: "wait", badge: "준비 시", tone: "neutral", who: "운영자 · CLI/Terraform" },
                  { n: "3. 해소 재검증", st: "wait", badge: "예정", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                ];
              }
            } else if (stVal === "resolved") {
              cur.phases = [
                { n: "1. 조사", st: "done", badge: "완료", tone: "live", who: leadWho },
                { n: "2. 승인", st: "done", badge: "해당 완료", tone: "live", who: hActor("Var") },
                { n: "3. 대응", st: "done", badge: "완료", tone: "live", who: hActor("Thor") },
                { n: "4. 검증", st: "done", badge: "검증됨", tone: "live", who: "효과 검증기 · 운영 이력" },
              ];
            } else if (stVal === "verifying") {
              cur.phases = [
                { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: leadWho },
                { n: "2. 승인", st: "done", badge: "확인됨", tone: "live", who: hActor("Var") },
                { n: "3. 대응", st: "done", badge: "완료", tone: "live", who: hActor("Thor") },
                { n: "4. 검증", st: "current", badge: "효과 확인 중", tone: "sre", who: "효과 검증기 · 운영 이력" },
              ];
            } else if (stVal === "responding") {
              cur.phases = [
                { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: leadWho },
                { n: "2. 승인", st: "done", badge: "확인됨", tone: "live", who: hActor("Var") },
                { n: "3. 대응", st: "current", badge: "조치 중", tone: "sre", who: hActor("Thor") },
                { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
              ];
            } else if (stVal === "review") {
              cur.phases = [
                { n: "1. 조사", st: "done", badge: "규칙 확인", tone: "live", who: leadWho },
                { n: "2. 조치·승인", st: "current", badge: "조치 검토", tone: "sre", who: `권장안 준비 · ${hActor("Var")}` },
                { n: "3. 대응", st: "wait", badge: "대기", tone: "neutral", who: hActor("Thor") },
                { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
              ];
            } else {
              cur.phases = [
                { n: "1. 조사", st: "current", badge: "조사 중", tone: "sre", who: leadWho },
                { n: "2. 승인", st: "wait", badge: "필요 시", tone: "neutral", who: hActor("Var") },
                { n: "3. 대응", st: "wait", badge: "대기", tone: "neutral", who: hActor("Thor") },
                { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
              ];
            }
            cur.timeline.push({ time: nowClockStr(), delta: "상태", actor: "운영자", actorIcon: "", category: stVal === "resolved" ? "verify" : "approval", catLabel: "상태 전환", tone: stVal === "resolved" ? "live" : "human", title: `상태 전환 (${stTextMap[stVal]})`, detail: reason, chips: ["운영 이력 저장"] });
          }
        );
      });

      document.getElementById("incAssignOwnerBtn")?.addEventListener("click", async (e) => {
        const btn = e.currentTarget;
        const owner = (document.getElementById("incOwnerInput")?.value || "").trim();
        if (owner.length < 2) { showToast("담당자 이름 또는 이메일을 2자 이상 입력하세요."); return; }
        const reason = `장애 대응 담당자를 '${owner}'(으)로 지정했습니다.`;
        await submitGovernedTriage(
          { action: "assign_owner", owner, reason },
          btn,
          `${cur.id} 담당자가 '${owner}'(으)로 지정되었습니다.`,
          () => {
            cur.owner = owner;
            cur.timeline.push({ time: nowClockStr(), delta: "담당", actor: "운영자", actorIcon: "", category: "approval", catLabel: "담당 지정", tone: "human", title: `담당자 지정 (${owner})`, detail: reason, chips: ["운영 이력 저장"] });
          }
        );
      });

      document.getElementById("incExemptTtlBtn")?.addEventListener("click", async (e) => {
        const btn = e.currentTarget;
        const ttlDays = Number(document.getElementById("incExemptDaysSel")?.value || 30);
        const reason = `운영자 검토 결과 ${ttlDays}일간 기한부 예외(오탐·의도된 구성)로 분류합니다.`;
        if (!await confirmOpsAction({
          button: btn, target: `${cur.id} · ${cur.title}`,
          impact: `${ttlDays}일간 기한부 예외 기록을 운영 이력에 저장합니다 (만료 후 자동 재평가).`,
          reason, snapshot: () => JSON.stringify([cur.id, ttlDays]),
        })) return;
        await submitGovernedTriage(
          { action: "exempt_ttl", ttl_days: ttlDays, reason },
          btn,
          `${cur.id}에 ${ttlDays}일 기한부 예외가 기록되었습니다.`,
          () => {
            cur.exemption = { ttl_days: ttlDays, reason };
            cur.timeline.push({ time: nowClockStr(), delta: "예외", actor: "운영자", actorIcon: "", category: "approval", catLabel: "기한부 예외", tone: "human", title: `기한부 예외 적용 (${ttlDays}일)`, detail: reason, chips: [`유효기간 ${ttlDays}일`, "운영 이력 저장"] });
          }
        );
      });

      const runEscalate = async (channel, btn) => {
        const reason = `[${cur.id}] ${cur.title} (${cur.sevCode || "SEV"} · ${cur.resource || cur.sub}) 운영 채널 에스컬레이션`;
        try { await navigator.clipboard.writeText(incBriefText); } catch (_e) {}
        await submitGovernedTriage(
          { action: "escalate", channel, reason },
          btn,
          `${cur.id} 브리핑을 복사하고 ${channel.toUpperCase()} 에스컬레이션 이력을 기록했습니다.`,
          (resp) => {
            const whNote = resp?.webhook_configured ? "Webhook 연동 확인됨" : "브리핑 클립보드 복사 + 로컬 원장 기록";
            cur.timeline.push({ time: nowClockStr(), delta: "전파", actor: "운영자", actorIcon: "", category: "approval", catLabel: "에스컬레이션", tone: "human", title: `${channel.toUpperCase()} 채널 에스컬레이션`, detail: `${reason} (${whNote})`, chips: [channel.toUpperCase(), whNote] });
          }
        );
      };
      document.getElementById("incEscalateSlackBtn")?.addEventListener("click", (e) => runEscalate("slack", e.currentTarget));
      document.getElementById("incEscalateTeamsBtn")?.addEventListener("click", (e) => runEscalate("teams", e.currentTarget));
      document.getElementById("incCardEscalateBtn")?.addEventListener("click", (e) => runEscalate("ops-channel", e.currentTarget));

      document.getElementById("incCreateHilBtn")?.addEventListener("click", async (e) => {
        const btn = e.currentTarget;
        const reason = `[${cur.id}] ${incPlan.title} - 7대 안전장치 및 Dry-Run 검토 후 승인 요청 상정`;
        if (!await confirmOpsAction({
          button: btn,
          target: `${cur.id} · ${incPlan.title}`,
          impact: `7대 안전장치(중지 조건·롤백·영향 반경·Dry-Run·대상 잠금·멱등키·2단계 감사)를 포함해 승인 요청함(/operations/hil-queue)에 상정합니다. 실제 변경은 담당자 승인 후에만 실행됩니다.`,
          reason,
          snapshot: () => JSON.stringify([cur.id, incPlan.actionType]),
        })) return;
        const prevTxt = btn.textContent;
        btn.disabled = true;
        btn.textContent = "승인 요청 생성 중…";
        try {
          if (isLiveDataMode() && window.fdaiV1Live?.fetchJson) {
            const res = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/hil-request", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({
                correlation_id: cur.correlationId || cur.id,
                action_type: incPlan.actionType,
                target_resource_ref: cur.rawResource || cur.resource || cur.sub,
                title: incPlan.title,
                severity: cur.filterFacts?.severity || "high",
                rule_id: cur.ruleId || incPlan.actionType,
                mode: incPlan.mode,
                rollback_ref: incPlan.rollback,
                stop_condition: incPlan.stopCondition,
                blast_radius: incPlan.blastRadius,
                dry_run_summary: `${incPlan.before.join("; ")} -> ${incPlan.after.join("; ")}`,
                reason,
              }),
            });
            if (res.ok && res.data?.recorded && res.data?.approval_id) {
              const aid = res.data.approval_id;
              cur.linkedHil = aid;
              cur.status = "승인 대기";
              cur.tone = "human";
              cur.timeline.push({
                time: nowClockStr(),
                delta: "승인 상정",
                actor: "운영자 (Action Launchpad)",
                actorIcon: "",
                category: "approval",
                catLabel: "승인 요청",
                tone: "human",
                title: `승인 요청 상정 (${aid})`,
                detail: `${incPlan.title} 건을 7대 안전장치와 함께 승인 요청함에 등록했습니다.`,
                chips: [`연결 승인: ${aid}`, "승인 대기"],
                artifact: `approval_id=${aid}`,
              });
              showToast(`${aid} 승인 요청이 승인 요청함에 등록되었습니다.`);
              renderIncidents();
              opsPanelFetchedAt.delete("incidents");
              opsPanelFetchedAt.delete("hil-queue");
              probeActivePanelApi("incidents", { force: true });
              probeSummaryForBadges();
              return;
            }
            showToast(`승인 요청 생성 실패 (${res.data?.error || "권한/DB 설정 확인 필요"}).`);
          } else {
            const aid = `HIL-SAMPLE-${Math.floor(1000 + Math.random() * 9000)}`;
            cur.linkedHil = aid;
            cur.status = "승인 대기";
            cur.tone = "human";
            showToast(`${aid} 승인 요청이 생성되었습니다 (Sample 모드).`);
            renderIncidents();
          }
        } catch (_err) {
          showToast("승인 요청 생성 중 오류가 발생했습니다.");
        } finally {
          btn.disabled = false;
          btn.textContent = prevTxt;
        }
      });
      document.getElementById("incOpenInspectorBtn")?.addEventListener("click", (e) => {
        openInlineInspectorPane(inspEl, e.currentTarget);
      });
      document.getElementById("incCopyBriefBtn")?.addEventListener("click", async (e) => {
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(incBriefText);
          }
          flashBtnFeedback(e.currentTarget, "보고서 복사됨 ✓", 1800);
          showToast(isResolved ? "사후 검토 보고서를 클립보드에 복사했습니다." : "1분 상황 보고서를 클립보드에 복사했습니다.");
        } catch (_err) {
          showToast("클립보드 복사 권한을 확인해 주세요.");
        }
      });
      document.getElementById("incQuickCopyLink")?.addEventListener("click", async (e) => {
        const shareHref = new URL(buildPanelItemUrl("incidents", cur.id), location.origin).href;
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(shareHref);
          }
          flashBtnFeedback(e.currentTarget, "복사됨 ✓", 1800);
          showToast("장애 고유 링크를 클립보드에 복사했습니다.");
        } catch (_err) {
          showToast(shareHref);
        }
      });

      centerEl.querySelector("[data-jump-hil]")?.addEventListener("click", (e) => {
        const hid = e.currentTarget.getAttribute("data-jump-hil");
        if (hid) selectedHilId = hid;
        renderHilQueue();
        if (window.fdaiNavigatePanel) window.fdaiNavigatePanel("hil-queue");
        else location.hash = "tab=hil-queue";
      });
      centerEl.querySelectorAll("[data-tl-filter]").forEach((btn) => {
        btn.addEventListener("click", () => {
          incTimelineFilter = btn.getAttribute("data-tl-filter") || "all";
          renderIncidents();
        });
      });
      document.getElementById("incTlExpandBtn")?.addEventListener("click", () => {
        incTimelineExpandAll = !incTimelineExpandAll;
        renderIncidents();
      });
      centerEl.querySelectorAll("[data-tl-open]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const ev = tlItems[Number(btn.getAttribute("data-tl-open"))];
          if (!ev) return;
          openDetailDrawer(
            `${cur.id} · ${ev.title}`,
            `${ev.time} (${ev.delta || "+00:00"}) · ${ev.actor} · ${ev.catLabel || "타임라인"}`,
            [
              ["장애 ID", cur.id],
              ["대상 리소스", cur.resource || cur.sub],
              ["행위자", ev.actor],
              ["이벤트 분류", ev.catLabel || "기록"],
              ["관련 기록", ev.artifact || "추가 기록 없음"],
            ],
            ev.detail,
            {
              badgeText: ev.catLabel || "타임라인 기록",
              badgeTone: ev.tone || "live",
              footerLinks: [
                { label: "실행 추적 보기 →", href: "/evidence/trace" },
                { label: "운영 이력 보기 →", href: "/evidence/audit" },
              ],
            }
          );
        });
      });

      let incInterveneInFlight = false;
      const incReasonEl = document.getElementById("incInterveneReason");
      const incInterveneBtn = document.getElementById("incInterveneBtn");
      setOpsActionHint(incInterveneBtn, "write", "대상 장애와 사유 확인 후 운영 원장에 개입 요청을 기록합니다. 이 버튼은 클라우드 리소스를 직접 변경하지 않습니다.");
      const syncIncInterveneState = () => {
        if (!incInterveneBtn || !incReasonEl) return;
        incInterveneBtn.disabled = incInterveneInFlight || incReasonEl.value.trim().length < 5;
      };
      incReasonEl?.addEventListener("input", syncIncInterveneState);
      syncIncInterveneState();
      incInterveneBtn?.addEventListener("click", async () => {
        if (incInterveneInFlight) return;
        const btn = incInterveneBtn;
        const reason = (incReasonEl?.value || "").trim();
        const action = document.getElementById("incInterveneAction")?.value || "guidance";
        if (reason.length < 5) {
          showToast("개입 사유를 5자 이상 입력해야 기록할 수 있습니다.");
          incReasonEl?.focus();
          return;
        }
        if (!await confirmOpsAction({
          button: btn, target: `${cur.id} · ${cur.title}`,
          impact: `개입 요청(${action})을 운영 원장에 기록합니다. 종결 요청은 장애 상태에 영향을 줄 수 있으며 클라우드 변경 권한은 부여하지 않습니다.`,
          reason, snapshot: () => JSON.stringify([selectedIncId, incReasonEl?.value.trim(), document.getElementById("incInterveneAction")?.value]),
        })) return;
        incInterveneInFlight = true;
        const prevBtnTxt = btn ? btn.textContent : "";
        if (btn) { btn.disabled = true; btn.textContent = "기록 중…"; }
        const actionLabels = { guidance: "운영 가이드 메모", dev_exception: "개발 예외 요청", close: "종결 요청" };
        try {
          const live = window.fdaiV1Live;
          if (isLiveDataMode()) {
            if (!live?.isLiveMode?.() || typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
            const res = await live.fetchJson("/api/v1/operations/incidents/intervention", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({ correlation_id: cur.correlationId || cur.id, action, reason }),
            });
            if (res.ok && res.data?.recorded) {
              cur.timeline.push({
                time: nowClockStr(),
                delta: "방금",
                actor: "운영자 (수동 개입)",
                actorIcon: "",
                category: "approval",
                catLabel: actionLabels[action] || "운영자 개입",
                tone: "human",
                title: `${actionLabels[action] || "운영자 개입"} 기록 완료`,
                detail: reason,
                chips: [actionLabels[action] || "운영자 개입", "운영 이력 저장", "조회 전용 · 자동 실행 차단"],
                artifact: `사건 번호 ${cur.id} · ${actionLabels[action] || "운영자 개입"} · 운영 이력`,
              });
              showToast(`${cur.id} 운영자 개입 메모가 운영 이력에 기록되었습니다.`);
              renderIncidents();
              opsPanelFetchedAt.delete("incidents");
              probeActivePanelApi("incidents", { force: true });
              if (action === "close") probeSummaryForBadges();
              return;
            } else {
              showToast(`${cur.id}: 운영 서비스가 연결되지 않아 개입 기록이 안전 차단되었습니다.`);
              return;
            }
          } else {
            cur.timeline.push({
              time: nowClockStr(),
              delta: "방금",
              actor: "운영자 (Sample)",
              actorIcon: "",
              category: "approval",
              catLabel: actionLabels[action] || "운영자 개입",
              tone: "human",
              title: `${actionLabels[action] || "운영자 개입"} 기록 (Sample 모드)`,
              detail: reason,
              chips: [actionLabels[action] || "운영자 개입", "Sample 시연", "조회 전용 · 자동 실행 차단"],
              artifact: `사건 추적 번호 ${cur.id} · ${actionLabels[action] || "운영자 개입"} · Sample 초안`,
            });
            showToast(`${cur.id} 운영자 개입 요청이 타임라인에 기록되었습니다 (Sample 모드).`);
            renderIncidents();
            return;
          }
        } catch (_err) {
          showToast("운영 개입 기록 결과를 확인하지 못했습니다. 원장에서 저장 여부를 확인해 주세요.");
        } finally {
          incInterveneInFlight = false;
          if (btn) { btn.textContent = prevBtnTxt || "운영 개입 메모 기록 (변경 없음)"; syncIncInterveneState(); }
        }
      });

      const incShareUrl = new URL(buildPanelItemUrl("incidents", cur.id), location.origin).href;
      const incTraceUrl = buildPanelItemUrl("trace", cur.correlationId || cur.id);
      const incRcaUrl = buildPanelItemUrl("rca", cur.correlationId || cur.id);
      const incAuditUrl = buildSafeAuditHref(cur.lastSeq ? `audit-${cur.lastSeq}` : (cur.correlationId || cur.id), cur.rawResource || cur.id);
      const incTechRows = [
        cur.correlationId ? ["상관 ID", cur.correlationId] : (cur.canonicalId ? ["인시던트 ID", cur.canonicalId] : null),
        cur.rawResource ? ["대상 리소스 ID", cur.rawResource] : (cur.lastSeq ? ["감사 시퀀스", `#${cur.lastSeq}`] : null),
      ].filter(Boolean).slice(0, 2);

      const incActionChildren = [
        domEl("div", { className: "insp-title", text: "권장 조치 · 즉시 연계" }),
        domEl("p", { className: "insp-summary", text: guide.recommendedAction || "근거 타임라인을 확인하고 필요 시 승인 요청으로 진행합니다." }),
      ];
      if (linkedApproval) {
        incActionChildren.push(
          domEl(
            "button",
            {
              type: "button",
              className: "insp-action-item",
              on: {
                click: () => {
                  const dstId = linkedApproval;
                  selectedHilId = dstId;
                  if (window.fdaiNavigatePanel) window.fdaiNavigatePanel("hil-queue");
                  else location.hash = "tab=hil-queue";
                  window.setTimeout(() => {
                    reflectSelectedItemUrl(dstId);
                    applyDeepLinkSelection("hil-queue", dstId);
                  }, 40);
                },
              },
            },
            domEl("span", { text: "연결 승인 요청 열기" }),
            domEl("span", { text: "→" })
          )
        );
      }
      incActionChildren.push(
        domEl("a", { className: "insp-action-item", href: incTraceUrl, attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "실행 추적 열기" })),
        domEl("a", { className: "insp-action-item", href: cur.linkedHil ? incAuditUrl : incRcaUrl, attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: cur.linkedHil ? "운영 이력 열기" : "원인 분석 열기" })),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px;margin-top:4px" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "요약 데이터 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                id: cur.id,
                canonical_id: cur.canonicalId || null,
                correlation_id: cur.correlationId || null,
                title: cur.title,
                severity: cur.severity,
                status: cur.status,
                subscription: cur.sub,
                resource: cur.rawResource || cur.resource || null,
                agents: cur.agents || [],
                summary: cur.aiSummary || "",
                recommended_action: guide.recommendedAction || "",
                trace_url: incTraceUrl,
              }, "장애 요약 데이터", ev.currentTarget),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "체크리스트 추가",
            attrs: { "data-no-float-open": "true" },
            on: {
              click: (ev) => opsAddChecklist(
                `[${cur.id}] ${cur.title}`,
                { panel: "incidents", entityId: cur.id, severity: cur.severity || "" },
                ev.currentTarget
              ),
            },
          })
        )
      );

      replaceInspectorBody(
        inspEl,
        mkSummaryCard(hCleanParens(cur.aiSummary)),
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "insp-title", text: "참여 에이전트 · AI 지원" }),
          domEl("p", { className: "insp-summary", text: `담당: ${(cur.agents || []).map(hActor).join(", ")}` }),
          domEl(
            "div",
            { className: "toolbar-inline", style: "flex-wrap:wrap" },
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm cs-btn-accent",
              attrs: { "data-action-surface": "chat" },
              text: "AI 채팅으로 이어서 질문",
              on: {
                click: () => openChatWithPrompt(
                  `${cur.id} (${cur.title}) 장애의 원인 근거와 권장 대응 절차를 요약해 줘.`,
                  {
                    source_domain: "operations",
                    source_panel: "incidents",
                    entity_kind: "incident",
                    entity_id: String(cur.correlationId || cur.id || ""),
                    display_title: `${cur.id} · ${cur.title}`,
                  }
                ),
              },
            }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "copy" },
              text: "링크 복사",
              on: {
                click: () => {
                  reflectSelectedItemUrl(cur.id);
                  if (navigator.clipboard?.writeText) navigator.clipboard.writeText(incShareUrl).catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
                  showToast("현재 장애 항목의 고유 URL을 복사했습니다.");
                },
              },
            })
          )
        ),
        domEl("div", { className: "insp-card" }, ...incActionChildren),
        incTechRows.length ? mkTechDetails(incTechRows) : null
      );
      window.fdaiTip?.enhance?.(centerEl);
    }

    /* Manual Incident Creation Modal (Human Operator Direct Registration) */
    const incCreateModal = document.getElementById("incCreateModal");
    const incCreateForm = document.getElementById("incCreateForm");
    const incCreateOfflineNotice = document.getElementById("incCreateOfflineNotice");
    let pendingDraftPayload = null;
    let incCreateInFlight = false;
    let incCreateAttempt = null;

    function openIncCreateModal() {
      if (!incCreateModal) return;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
      pendingDraftPayload = null;
      const subSel = document.getElementById("incNewSub");
      if (subSel && currentSub !== "all") subSel.value = currentSub;
      incCreateModal.hidden = false;
      document.getElementById("incNewTitle")?.focus();
    }

    function closeIncCreateModal() {
      if (!incCreateModal) return;
      incCreateModal.hidden = true;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
      pendingDraftPayload = null;
    }

    function appendCreatedIncident(data, modeTag) {
      const sevMap = {
        critical: { label: "치명", code: "SEV-1", tone: "sec", sla: "SLA 15분 (즉시 조사)" },
        high: { label: "높음", code: "SEV-2", tone: "sre", sla: "SLA 30분 (우선 조사)" },
        medium: { label: "보통", code: "SEV-3", tone: "sre", sla: "SLA 2시간" },
        low: { label: "낮음", code: "SEV-4", tone: "neutral", sla: "업무 시간 추적" },
      };
      const vertMap = {
        sre: { label: "복원력(SRE)", icon: "/azure-icons/monitor.svg", agents: ["Heimdall", "Mimir", "Vidar"] },
        security: { label: "보안·변경 안전", icon: "/azure-icons/key-vault.svg", agents: ["Forseti", "Var", "Saga"] },
        finops: { label: "비용 거버넌스", icon: "/azure-icons/subscriptions.svg", agents: ["Njord", "Freyr"] },
      };
      const sev = sevMap[data.severity] || sevMap.high;
      const vert = vertMap[data.vertical] || vertMap.sre;
      const id = data.id || `INC-2026-${nextManualIncSeq++}`;
      const clk = nowClockStr();
      const statusText = modeTag === "live" ? "조사 중 (원장 등록)" : modeTag === "draft" ? "로컬 초안 (미기록)" : "조사 중 (수동 등록)";
      const newInc = {
        id,
        title: data.title,
        sub: data.subscription,
        resource: data.resource,
        origin: modeTag === "draft" ? "운영자 로컬 초안 (미기록)" : "운영자 수동 등록",
        icon: vert.icon,
        tone: sev.tone === "sec" ? "sre" : sev.tone === "neutral" ? "sre" : sev.tone,
        status: statusText,
        severity: sev.label,
        sevCode: sev.code,
        time: clk,
        elapsed: "방금 등록",
        sla: sev.sla,
        blastRadius: `${data.resource} · 영향 조사 중`,
        confidence: "수동 보고 (operator-reported)",
        authorityMode: "조회 전용 초기 조사 · 변경 차단",
        vertical: vert.label,
        agents: vert.agents,
        linkedHil: null,
        headline: `${data.resource} ${sev.code}(${sev.label}) 수동 인시던트 등록: 조회 전용 초기 조사 대기`,
        summary: data.summary,
        hypothesis: "운영자 수동 제보를 기반으로 관측 에이전트가 메트릭·로그·최근 변경분을 수집하는 초기 조사 단계입니다.",
        recommendedAction: "조회 전용 초기 근거 수집 완료 후 원인 확정 및 완화안 사전 모의 검증(Dry-Run) 진행.",
        limitation: modeTag === "draft"
          ? "운영 제어 서비스 미연결로 공식 원장에 저장되지 않은 로컬 미리보기 초안입니다."
          : "자동 원인 확정 전 단계이며, 실제 리소스 변경은 별도 사전 검증과 승인(A3)이 필요합니다.",
        hops: [data.subscription, data.resource, "연결 의존성 탐색 중"],
        focusHops: [1],
        metrics: [
          { label: "수집 상태", val: modeTag === "live" ? "조사 개시" : "미측정", th: "표본 대기", tone: "neutral", tip: "에이전트 초기 프로브 대기" },
          { label: "심각도 등급", val: sev.code, th: sev.label, tone: sev.tone, tip: "운영자 지정 등급" },
          { label: "등록 출처", val: "Human", th: "수동 생성", tone: "human", tip: "감사 추적 기록" },
          { label: "실행 권한", val: "READ-ONLY", th: "변경 차단", tone: "live", tip: "승인 없이 실행 불가" },
        ],
        checklist: [
          { done: true, label: "운영자 초기 상황·대상 리소스 등록 완료", owner: "운영자" },
          { done: false, label: "최근 1시간 메트릭·로그·배포 변경분 자동 상관 수집", owner: vert.agents[0] },
          { done: false, label: "근본원인 가설 수립 및 영향 반경 확정", owner: vert.agents[1] || "Mimir" },
          { done: false, label: "완화안 모의 검증 및 필요 시 승인 요청", owner: "Vidar · Var" },
        ],
        aiSummary: `운영자가 ${data.resource} 대상으로 ${sev.code}(${sev.label}) 인시던트를 직접 등록했습니다. ${vert.agents.join(", ")} 에이전트가 조회 전용 초기 근거 수집을 준비 중입니다.`,
        phases: [
          { n: "1. 조사", st: "current", badge: "방금 시작", tone: "sre", who: vert.agents.slice(0, 2).join(" · ") },
          { n: "2. 승인", st: "wait", badge: "예정", tone: "neutral", who: "필요 시 Var" },
          { n: "3. 대응", st: "wait", badge: "예정", tone: "neutral", who: "Thor 대기" },
          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
        ],
        timeline: [
          {
            time: clk,
            delta: "+00:00",
            actor: "운영자 (수동 등록)",
            actorIcon: "",
            category: "approval",
            catLabel: "수동 생성",
            tone: "human",
            title: `${sev.code} 인시던트 직접 등록 (${data.resource})`,
            detail: data.summary,
            chips: [`severity=${data.severity}`, `sub=${data.subscription}`, `origin=human-manual`, `mode=${modeTag}`],
            artifact: `incident_id=${id} | resource=${data.resource} | vertical=${data.vertical} | execution_authority=false`,
          },
          {
            time: clk,
            delta: "+00:01",
            actor: vert.agents[0],
            actorIcon: `/agent-icons/${vert.agents[0].toLowerCase()}.svg`,
            category: "observe",
            catLabel: "조사 대기",
            tone: "sre",
            title: `${data.resource} 조회 전용 초기 관측 프로브 큐잉`,
            detail: `${data.subscription} 범위의 최근 메트릭, 활동 로그 및 온톨로지 의존 경로 수집을 읽기 전용으로 준비합니다.`,
            chips: ["read_only=true", "target=" + data.resource, "auto_mutation=false"],
            artifact: `assigned_agents=[${vert.agents.join(",")}] | state=${modeTag === "live" ? "queued" : "preview-only"}`,
          },
        ],
      };
      INCIDENTS.unshift(newInc);
      incFilter = "all";
      incQuery = "";
      incTimelineFilter = "all";
      const sInp = document.getElementById("incSearchInput");
      if (sInp) sInp.value = "";
      document.getElementById("incSearchClear")?.setAttribute("hidden", "");
      document.querySelectorAll("[data-inc-filter]").forEach((c) => c.classList.toggle("is-active", c.getAttribute("data-inc-filter") === "all"));
      selectedIncId = newInc.id;
      renderIncidents();
      closeIncCreateModal();
      incCreateForm?.reset();
      const cnt = document.getElementById("incNewSummaryCount");
      if (cnt) cnt.textContent = "0 / 2000";
    }

    document.getElementById("incCreateOpenBtn")?.addEventListener("click", openIncCreateModal);
    document.getElementById("incCreateCloseBtn")?.addEventListener("click", closeIncCreateModal);
    document.getElementById("incCreateCancelBtn")?.addEventListener("click", closeIncCreateModal);
    incCreateModal?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeIncCreateModal();
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && incCreateModal && !incCreateModal.hidden) closeIncCreateModal();
    });
    document.getElementById("incNewSummary")?.addEventListener("input", (e) => {
      const cnt = document.getElementById("incNewSummaryCount");
      if (cnt) cnt.textContent = `${(e.currentTarget.value || "").length} / 2000`;
    });
    document.getElementById("incCreateLocalDraftBtn")?.addEventListener("click", () => {
      if (!pendingDraftPayload) return;
      if (isLiveDataMode()) {
        showToast("Live 목록에 로컬 초안을 추가하지 않습니다. Sample 모드에서 미리보기를 사용해 주세요.");
        return;
      }
      appendCreatedIncident(pendingDraftPayload, "draft");
      showToast("로컬 초안(원장 미기록)으로 인시던트를 목록에 추가했습니다.");
    });
    incCreateForm?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      if (incCreateInFlight) return;
      const title = (document.getElementById("incNewTitle")?.value || "").trim();
      const severity = document.getElementById("incNewSeverity")?.value || "high";
      const vertical = document.getElementById("incNewVertical")?.value || "sre";
      const subscription = document.getElementById("incNewSub")?.value || "";
      const resource = (document.getElementById("incNewResource")?.value || "").trim();
      const summary = (document.getElementById("incNewSummary")?.value || "").trim();
      if (!subscription || title.length < 5 || resource.length < 2 || summary.length < 10) {
        showToast("제목(5자+), 대상 리소스(2자+), 초기 상황(10자+)을 모두 입력해 주세요.");
        return;
      }
      const payload = { title, severity, vertical, subscription, resource, summary };
      const submitBtn = document.getElementById("incCreateSubmitBtn");
      if (!await confirmOpsAction({
        button: submitBtn, target: `${subscription} · ${resource}`,
        impact: `새 인시던트 '${title}'를 운영 원장에 등록하고 조사를 시작합니다. 실제 리소스를 즉시 변경하지 않습니다.`,
        snapshot: () => JSON.stringify(Array.from(incCreateForm.querySelectorAll("input, select, textarea"), (input) => input.value)),
      })) return;
      const previousLabel = submitBtn?.textContent;
      incCreateInFlight = true;
      if (submitBtn) { submitBtn.disabled = true; submitBtn.textContent = "인시던트 등록 중..."; }
      try {
        const live = window.fdaiV1Live;
        if (isLiveDataMode()) {
          if (!live?.isLiveMode?.() || typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
          const fingerprint = JSON.stringify(payload);
          if (incCreateAttempt?.fingerprint !== fingerprint) {
            incCreateAttempt = { fingerprint, key: crypto.randomUUID() };
          }
          const res = await live.fetchJson("/api/v1/operations/incidents", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ ...payload, idempotency_key: incCreateAttempt.key }),
          });
          if (res.ok && res.data?.recorded) {
            const upstreamId = res.data?.data?.id || res.data?.data?.incident_id || null;
            appendCreatedIncident(Object.assign({}, payload, { id: upstreamId }), "live");
            incCreateAttempt = null;
            showToast("새 인시던트가 운영 원장에 정식 등록되었습니다.");
            opsPanelFetchedAt.delete("incidents");
            probeActivePanelApi("incidents", { force: true });
            probeSummaryForBadges();
            return;
          }
          pendingDraftPayload = payload;
          if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = false;
          showToast("Live 모드: 운영 제어 서비스 미연결로 원장 등록이 차단되었습니다 (Fail-Closed).");
          return;
        }
        appendCreatedIncident(payload, "sample");
        showToast("새 인시던트가 생성되어 타임라인 추적을 시작했습니다 (Sample 모드).");
      } catch (_err) {
        showToast("인시던트 등록 결과를 확인하지 못했습니다. 원장에서 등록 여부를 확인해 주세요.");
      } finally {
        incCreateInFlight = false;
        if (submitBtn) { submitBtn.disabled = false; submitBtn.textContent = previousLabel; }
      }
    });

    let incFilterSeq = 0;
    document.querySelectorAll("[data-inc-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const nextFilter = chip.getAttribute("data-inc-filter") || "all";
        incFilter = nextFilter;
        incFilterSeq += 1;
        if (nextFilter === "all") {
          incSevFilter = "all";
          incQuery = "";
          incTimelineFilter = "all";
          const inp = document.getElementById("incSearchInput");
          if (inp) inp.value = "";
          document.getElementById("incSearchClear")?.setAttribute("hidden", "");
          document.querySelectorAll("[data-inc-sev]").forEach((s) => {
            const on = s.getAttribute("data-inc-sev") === "all";
            s.classList.toggle("is-active", on);
            s.setAttribute("aria-pressed", String(on));
          });
        }
        document.querySelectorAll("[data-inc-filter]").forEach((c) => {
          const on = c === chip;
          c.classList.toggle("is-active", on);
          c.setAttribute("aria-pressed", String(on));
        });
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({
            status: incFilter === "all" ? null : incFilter,
            severity: incSevFilter === "all" ? null : incSevFilter,
          });
        } else if (typeof window.fdaiOpsUrlSet === "function") {
          window.fdaiOpsUrlSet({
            status: incFilter === "all" ? null : incFilter,
            severity: incSevFilter === "all" ? null : incSevFilter,
          });
        }
        renderIncidents();
        const cntEl = document.getElementById("incListCount");
        if (cntEl) cntEl.setAttribute("data-filter-seq", String(incFilterSeq));
        const cnt = filteredIncidents().length;
        const lbl = nextFilter === "all" ? `전체 장애 ${cnt}건 복원` : `${chip.textContent || nextFilter} 필터 적용 (${cnt}건)`;
        window.fdaiAnnounce?.(lbl);
        showToast(lbl);
      });
    });
    document.querySelectorAll("[data-inc-sev]").forEach((chip) => {
      chip.addEventListener("click", () => {
        incSevFilter = chip.getAttribute("data-inc-sev") || "all";
        document.querySelectorAll("[data-inc-sev]").forEach((c) => {
          const on = c === chip;
          c.classList.toggle("is-active", on);
          c.setAttribute("aria-pressed", String(on));
        });
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ severity: incSevFilter === "all" ? null : incSevFilter });
        } else if (typeof window.fdaiOpsUrlSet === "function") {
          window.fdaiOpsUrlSet({ severity: incSevFilter === "all" ? null : incSevFilter });
        }
        renderIncidents();
        window.fdaiAnnounce?.(`장애 심각도 필터 적용: ${filteredIncidents().length}건 표시`);
      });
    });
    document.getElementById("incHandoverBtn")?.addEventListener("click", (ev) => {
      try {
        if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
          window.fdaiShiftHandover.download();
        } else {
          const rows = filteredIncidents();
          const md = [
            `# FDAI Operations Shift Handover (${opsFormatTime(new Date().toISOString())})`,
            `Active Incidents: ${rows.filter((r) => r.tone !== "live").length} / Total: ${rows.length}`,
            "",
            ...rows.slice(0, 15).map((r) => `- **${r.id}** [${r.severity || "-"} · ${r.status || "-"}] ${r.title}: ${r.recommendedAction || r.aiSummary || ""}`),
          ].join("\n");
          const blob = new Blob([md + "\n"], { type: "text/markdown;charset=utf-8;" });
          const url = URL.createObjectURL(blob);
          const a = domEl("a", { attrs: { href: url, download: "fdai-shift-handover.md" } });
          document.body.appendChild(a);
          a.click();
          a.remove();
          setTimeout(() => URL.revokeObjectURL(url), 1000);
        }
        flashBtnFeedback(ev.currentTarget, "다운로드 ✓", 1600);
        opsPushActivity("shift_handover_download", "incidents");
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    });
    document.getElementById("incSortSelect")?.addEventListener("change", (ev) => {
      incSortMode = ev.currentTarget.value || "recent";
      renderIncidents();
      window.fdaiAnnounce?.(`장애 목록 정렬 변경: ${ev.currentTarget.selectedOptions?.[0]?.textContent || incSortMode}`);
    });
    document.getElementById("incBulkAllChk")?.addEventListener("change", (ev) => {
      const rows = filteredIncidents();
      if (ev.currentTarget.checked) rows.forEach((r) => incBulkSelected.add(r.id));
      else incBulkSelected.clear();
      renderIncidents();
    });
    document.getElementById("incBulkClearBtn")?.addEventListener("click", () => {
      incBulkSelected.clear();
      renderIncidents();
    });
    const runBulkIncidentAction = async (kind, btn) => {
      const targets = filteredIncidents().filter((r) => incBulkSelected.has(r.id));
      if (!targets.length) return;
      let ownerName = "";
      if (kind === "assign") {
        ownerName = (window.prompt(`선택한 ${targets.length}건에 지정할 담당자 이름 또는 이메일을 입력하세요:`, "sre-oncall") || "").trim();
        if (ownerName.length < 2) return;
      }
      const labelMap = { hil: "일괄 승인 요청 상정", exempt: "30일 기한부 예외 일괄 적용", assign: `담당자(${ownerName}) 일괄 지정` };
      if (!await confirmOpsAction({
        button: btn,
        target: `선택한 장애 ${targets.length}건 (${targets.slice(0, 3).map((t) => t.id).join(", ")}${targets.length > 3 ? " 외" : ""})`,
        impact: `${labelMap[kind]} 작업을 각 장애의 운영 이력에 순차 기록합니다 (클라우드 리소스 직접 변경 없음).`,
        reason: `${targets.length}건 ${labelMap[kind]}`,
        snapshot: () => JSON.stringify([kind, targets.map((t) => t.id), ownerName]),
      })) return;
      const prevTxt = btn.textContent;
      btn.disabled = true;
      let okCnt = 0;
      try {
        for (const it of targets) {
          btn.textContent = `${okCnt}/${targets.length}…`;
          if (kind === "hil") {
            const p = buildIncidentRemediationPlan(it);
            if (isLiveDataMode() && window.fdaiV1Live?.fetchJson) {
              const r = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/hil-request", {
                method: "POST",
                headers: { "Content-Type": "application/json", Accept: "application/json" },
                body: JSON.stringify({
                  correlation_id: it.correlationId || it.id,
                  action_type: p.actionType,
                  target_resource_ref: it.rawResource || it.resource || it.sub,
                  title: p.title,
                  severity: it.filterFacts?.severity || "high",
                  rule_id: it.ruleId || p.actionType,
                  mode: p.mode,
                  rollback_ref: p.rollback,
                  stop_condition: p.stopCondition,
                  blast_radius: p.blastRadius,
                  reason: `[일괄 승인 요청] ${it.id} · ${p.title}`,
                }),
              });
              if (r.ok && r.data?.recorded) { it.linkedHil = r.data.approval_id; it.status = "승인 대기"; it.tone = "human"; okCnt += 1; }
            } else { okCnt += 1; }
          } else {
            const body = kind === "exempt"
              ? { correlation_id: it.correlationId || it.id, action: "exempt_ttl", ttl_days: 30, reason: `[일괄 예외 30일] ${it.id} 운영자 일괄 검토` }
              : { correlation_id: it.correlationId || it.id, action: "assign_owner", owner: ownerName, reason: `[일괄 담당 지정] ${it.id} -> ${ownerName}` };
            if (isLiveDataMode() && window.fdaiV1Live?.fetchJson) {
              const r = await window.fdaiV1Live.fetchJson("/api/v1/operations/incidents/intervention", {
                method: "POST",
                headers: { "Content-Type": "application/json", Accept: "application/json" },
                body: JSON.stringify(body),
              });
              if (r.ok && r.data?.recorded) {
                if (kind === "exempt") it.exemption = { ttl_days: 30 };
                if (kind === "assign") it.owner = ownerName;
                okCnt += 1;
              }
            } else { okCnt += 1; }
          }
        }
        incBulkSelected.clear();
        showToast(`${okCnt} / ${targets.length}건 ${labelMap[kind]} 완료.`);
        renderIncidents();
        opsPanelFetchedAt.delete("incidents");
        if (kind === "hil") opsPanelFetchedAt.delete("hil-queue");
        probeActivePanelApi("incidents", { force: true });
        probeSummaryForBadges();
      } finally {
        btn.disabled = false;
        btn.textContent = prevTxt;
      }
    };
    document.getElementById("incBulkHilBtn")?.addEventListener("click", (e) => runBulkIncidentAction("hil", e.currentTarget));
    document.getElementById("incBulkExemptBtn")?.addEventListener("click", (e) => runBulkIncidentAction("exempt", e.currentTarget));
    document.getElementById("incBulkAssignBtn")?.addEventListener("click", (e) => runBulkIncidentAction("assign", e.currentTarget));
    document.getElementById("incExportJsonlBtn")?.addEventListener("click", (ev) => {
      const moreMenu = document.getElementById("incMoreMenu");
      if (moreMenu) moreMenu.open = false;
      opsExportJsonl(filteredIncidents(), "fdai-incidents.jsonl", ev.currentTarget);
    });
    document.getElementById("incBriefBtn")?.addEventListener("click", (ev) => {
      const moreMenu = document.getElementById("incMoreMenu");
      if (moreMenu) moreMenu.open = false;
      const rows = filteredIncidents();
      const unresolved = rows.filter((r) => r.tone !== "live");
      opsExportBrief(
        "FDAI 운영 장애 대응 브리핑",
        [
          `- 전체 표시: ${rows.length}건 (미해결 ${unresolved.length}건)`,
          ...rows.slice(0, 10).map((r) => `- **${r.id}** [${r.severity || "-"} / ${r.status || "-"}] ${r.title} (${r.resource || r.sub || "-"})`),
        ],
        ev.currentTarget
      );
    });
    const incSearch = document.getElementById("incSearchInput");
    const incClear = document.getElementById("incSearchClear");
    const incSearchDebounced = opsDebounce(() => renderIncidents(), 220);
    incSearch?.addEventListener("input", () => {
      incQuery = incSearch.value || "";
      if (incClear) incClear.hidden = !incQuery;
      incSearchDebounced();
    });
    incClear?.addEventListener("click", () => {
      if (incSearch) { incSearch.value = ""; incSearch.focus(); }
      incQuery = "";
      incClear.hidden = true;
      renderIncidents();
    });

    /* ---------------- 4. HIL-QUEUE 3-PANE WORKBENCH ---------------- */
    const HIL_ITEMS = [
      {
        id: "HIL-8841", title: "pg-orders-kr 연결 풀 증설", action: "ops.scale-connection-pool",
        sub: "prod-core-kr", icon: "/azure-icons/postgresql.svg", tone: "human", status: "승인 대기",
        urgent: true, pending: true, ttlMin: 12, mode: "실제 적용 (Enforce)", risk: "승인 필수 변경 (A3)",
        time: "19:40:00", linkedInc: "INC-2026-441",
        what: "pg-orders-kr max_connections 값을 150에서 240으로 증설합니다.",
        why: "5분간 연결 대기열 48건 지속 및 p95 응답 1.8초 초과 (규칙 rule.pg.conn_saturation).",
        before: ["- max_connections = 150", "- pool_mode = transaction (점유 92%)"],
        after: ["+ max_connections = 240", "+ rollback_window = 18s (자동 복귀 검증)"],
        safeguards: [
          ["중지 조건", "오류율 2% 초과 시 중지"], ["롤백 검증", "18초 자동 복귀 통과"],
          ["영향 반경", "단일 DB (pg-orders-kr)"], ["사전 모의 검증", "Dry-Run 통과"],
          ["대상 잠금", "lock:pg-orders-kr"], ["멱등키 고정", "idem-8841-a9f2"],
          ["2단계 감사", "Saga 해시 체인 준비"],
        ],
        aiSummary: "트래픽 피크로 연결 대기열이 포화되었습니다. 단일 DB로 영향 반경이 제한되며 7대 안전장치를 모두 통과했습니다.",
      },
      {
        id: "HIL-8839", title: "kv-prod-kr 만료 임시 IP 예외 회수", action: "sec.revoke-kv-firewall-exception",
        sub: "sec-shared-hub", icon: "/azure-icons/key-vault.svg", tone: "sec", status: "긴급 승인",
        urgent: true, pending: true, ttlMin: 6, mode: "실제 적용 (Enforce)", risk: "보안 필수 변경 (A3)",
        time: "19:37:00", linkedInc: "INC-2026-437",
        what: "만료 시각을 45분 경과한 임시 IP 허용 규칙 2건을 방화벽 목록에서 회수합니다.",
        why: "Key Vault 보안 기준선 이탈 복원 (규칙 rule.kv.no_expired_ip_exception).",
        before: ["- allow_ip_temp_01 = 203.0.113.42/32 (만료)", "- allow_ip_temp_02 = 198.51.100.14/32 (만료)"],
        after: ["+ allow_ip_temp_01 = 제거됨", "+ allow_ip_temp_02 = 제거됨 (Private Endpoint 유지)"],
        safeguards: [
          ["중지 조건", "인증 실패 1건 발생 시 중지"], ["롤백 검증", "ACL 스냅샷 9초 복구"],
          ["영향 반경", "단일 Key Vault"], ["사전 모의 검증", "최근 1h 트래픽 0건 확인"],
          ["대상 잠금", "lock:kv-prod-kr"], ["멱등키 고정", "idem-8839-c41b"],
          ["2단계 감사", "Saga 해시 체인 준비"],
        ],
        aiSummary: "해당 임시 IP에서 최근 1시간 동안 실제 접근이 없었으며 Private Endpoint 경로에는 영향이 없습니다.",
      },
      {
        id: "HIL-8836", title: "aks-batch-pool 야간 노드 풀 축소", action: "ops.scale-in-nodepool",
        sub: "prod-data-platform", icon: "/azure-icons/kubernetes-services.svg", tone: "human", status: "승인 대기",
        urgent: false, pending: true, ttlMin: 38, mode: "모의 실행 (Shadow)", risk: "비용 거버넌스 (A3)",
        time: "19:22:00", linkedInc: null,
        what: "유휴 배치 노드 풀 최소 노드를 6대에서 2대로 축소합니다 (예상 절감 $1,420/월).",
        why: "최근 14일 야간 평균 CPU 8.4% · Njord 유휴 용량 분석 기반.",
        before: ["- min_count = 6 (월 $2,130)", "- idle_ratio_14d = 88.2%"],
        after: ["+ min_count = 2 (월 $710)", "+ autoscaler_burst = 10 유지"],
        safeguards: [
          ["중지 조건", "대기 파드 3개 이상 시 중단"], ["롤백 검증", "노드 확장 45초 검증"],
          ["영향 반경", "배치 전용 풀 1개"], ["사전 모의 검증", "PodDisruptionBudget 통과"],
          ["대상 잠금", "lock:aks-batch-pool"], ["멱등키 고정", "idem-8836-e7d0"],
          ["2단계 감사", "Saga 해시 체인 준비"],
        ],
        aiSummary: "모의 실행 (Shadow) 상태의 비용 최적화 제안입니다. 주간 트래픽 급증 시 오토스케일러 상한(10대)은 그대로 유지됩니다.",
      },
      {
        id: "HIL-8832", title: "kr-central-redis 메모리 정책 조정", action: "ops.update-redis-eviction",
        sub: "prod-core-kr", icon: "/azure-icons/cache-redis.svg", tone: "live", status: "승인 완료",
        urgent: false, pending: false, ttlMin: 0, mode: "실제 적용 (Enforce)", risk: "승인 필수 변경 (A3)",
        time: "19:05:00", linkedInc: "INC-2026-435",
        what: "maxmemory-policy를 noeviction에서 volatile-lru로 조정하고 적용을 마쳤습니다.",
        why: "세션 캐시 메모리 포화 예방 및 응답 지연 18ms 회복 확인.",
        before: ["- maxmemory-policy = noeviction"],
        after: ["+ maxmemory-policy = volatile-lru (검증 완료)"],
        safeguards: [
          ["중지 조건", "적용 완료"], ["롤백 검증", "복구 스크립트 보관"],
          ["영향 반경", "단일 캐시 인스턴스"], ["사전 모의 검증", "통과"],
          ["대상 잠금", "해제됨"], ["멱등키 고정", "idem-8832-991a"],
          ["2단계 감사", "원장 #86638 봉인됨"],
        ],
        aiSummary: "운영자 승인 후 격리 실행기가 적용을 완료했으며 Vidar 독립 관측으로 정상 동작을 확인했습니다.",
      },
    ];
    let hilFilter = "all";
    let hilQuery = "";
    let selectedHilId = HIL_ITEMS[0].id;
    let hilTotalCountFromDb = null;
    const hilDecisions = {};

