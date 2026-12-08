    /* deferred via registerPanelRenderer("gpu") (Wave 4 R040) */

    /* ---------------- 3. INCIDENTS 3-PANE WORKBENCH ---------------- */
    const INCIDENTS = [
      {
        id: "INC-2026-441", title: "pg-orders-kr 연결 풀 포화 및 응답 지연", sub: "prod-core-kr",
        resource: "pg-orders-kr", origin: "자동 탐지 (Heimdall)",
        icon: "/azure-icons/postgresql.svg", tone: "human", status: "승인 대기", severity: "치명", sevCode: "SEV-1",
        time: "19:38:10", elapsed: "경과 6분", sla: "SLA 15분 (잔여 9분)",
        blastRadius: "주문 결제 API · 3개 서비스", confidence: "검증됨 (verified)", authorityMode: "A3 승인 필수 · Shadow 통과",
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
        blastRadius: "결제 비동기 정산 워커 · 4개 파드", confidence: "교차확인 (corroborated)", authorityMode: "A3 롤백 초안 준비 중",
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
        blastRadius: "운영 비밀 저장소 ACL · 2개 IP 규칙", confidence: "입증됨 (proven)", authorityMode: "A3 보안 회수 · HIL-8839",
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
        blastRadius: "세션 캐시 클러스터 · 단일 인스턴스", confidence: "입증됨 (proven)", authorityMode: "A2 정책 자동 처리 완료",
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
    let incQuery = "";
    let incTimelineFilter = "all";
    let incTimelineExpandAll = false;
    let selectedIncId = INCIDENTS[0].id;
    let nextManualIncSeq = 442;

    function nowClockStr() {
      const d = new Date();
      return [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
    }

    function syncIncidentCounts() {
      const scoped = INCIDENTS.filter((it) => matchesSub(it.sub));
      const counts = {
        all: scoped.length,
        unresolved: scoped.filter((it) => it.tone !== "live").length,
        human: scoped.filter((it) => it.tone === "human").length,
        sre: scoped.filter((it) => it.tone === "sre" || it.tone === "sec").length,
        live: scoped.filter((it) => it.tone === "live").length,
      };
      const labels = {
        all: `전체 ${counts.all}`,
        unresolved: `미해결만 ${counts.unresolved}`,
        human: `승인 ${counts.human}`,
        sre: `대응 ${counts.sre}`,
        live: `해결 ${counts.live}`,
      };
      document.querySelectorAll("[data-inc-filter]").forEach((btn) => {
        const k = btn.getAttribute("data-inc-filter") || "all";
        if (labels[k]) btn.textContent = labels[k];
      });
      const openCnt = counts.human + counts.sre;
      if (!isLiveDataMode() || hydratedPanels.has("incidents")) {
        setHubBadge("hubBadgeIncidents", String(openCnt), `진행 중 ${openCnt}건`);
      }
    }

    function filteredIncidents() {
      const q = incQuery.trim().toLowerCase();
      return INCIDENTS.filter((it) => {
        const subOk = matchesSub(it.sub);
        const fOk = incFilter === "all"
          || (incFilter === "unresolved" ? it.tone !== "live"
            : (incFilter === "sre" ? (it.tone === "sre" || it.tone === "sec") : it.tone === incFilter));
        const sevRaw = String(it.severity || "").toLowerCase();
        const sevOk = incSevFilter === "all"
          || (incSevFilter === "critical" && /sev-?1|crit|p0|치명/.test(sevRaw))
          || (incSevFilter === "high" && /sev-?2|high|p1|높음/.test(sevRaw))
          || (incSevFilter === "medium" && /sev-?3|med|p2|보통/.test(sevRaw))
          || sevRaw.includes(incSevFilter);
        const qOk = !q || `${it.id} ${it.canonicalId || ""} ${it.correlationId || ""} ${it.rawTitle || ""} ${it.title} ${it.sub} ${it.rawResource || ""} ${it.resource || ""} ${it.agents.join(" ")} ${it.severity}`.toLowerCase().includes(q);
        return subOk && fOk && sevOk && qOk && matchesOpsQuery("incidents", it);
      });
    }

    function renderIncidents() {
      syncIncidentCounts();
      const listEl = document.getElementById("incListBody");
      const centerEl = document.getElementById("incCenterPane");
      const inspEl = document.getElementById("incInspectorPane");
      const countEl = document.getElementById("incListCount");
      if (!listEl || !centerEl || !inspEl) return;
      const rows = filteredIncidents();
      const filterNames = { all: "전체", human: "승인 대기", sre: "조사·대응", live: "해결됨" };
      if (countEl) countEl.textContent = `표시 ${rows.length} / 전체 ${INCIDENTS.length} · 필터: ${filterNames[incFilter] || incFilter}`;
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
        centerEl.replaceChildren(mkEmptyBox("표시할 장애 항목이 없습니다", "최근 7일 PostgreSQL 실측 범위 또는 현재 필터 조건에 일치하는 장애가 없습니다."));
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
      const incListFrag = document.createDocumentFragment();
      rows.forEach((it) => {
        const isSel = it.id === selectedIncId;
        const sevT = it.tone === "live" ? "live" : it.severity === "치명" ? "sec" : "sre";
        incListFrag.appendChild(
          domEl(
            "button",
            {
              type: "button",
              className: `wb-item${isSel ? " is-active" : ""}`,
              attrs: { role: "option", "aria-selected": String(isSel), "data-inc-id": it.id, "data-fdai-nav-row": "1" },
              on: {
                click: () => {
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
              domEl("span", { className: "ops-inline-flex" }, mkIcon(it.icon, "ops-ico-sm"), domEl("span", { text: it.id })),
              mkBadge(sevT, it.sevCode || it.severity, false)
            ),
            domEl("div", { className: "wb-item-sub", text: it.title }),
            domEl("div", { className: "wb-item-meta" }, mkBadge(it.tone, it.status, true), domEl("span", { className: "ops-mono", text: it.time }))
          )
        );
      });
      listEl.replaceChildren(incListFrag);

      const cur = rows.find((r) => r.id === selectedIncId) || rows[0];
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
      const checklistNodes = (cur.checklist || []).map((c) =>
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
      const curPhase = (cur.phases || []).find((p) => p.st === "current") || (cur.phases || [])[(cur.phases || []).length - 1] || { n: "진행", badge: cur.status, who: "운영 제어" };
      const slaSub = cur.sla && !/^SLA 미설정/.test(String(cur.sla)) ? cur.sla : `관측 이력 ${allTl.length}건`;
      const incOntologyUrl = buildPanelItemUrl("ontology", cur.rawResource || cur.id);
      const incTraceQuickUrl = buildPanelItemUrl("trace", cur.correlationId || cur.id);
      const incRcaQuickUrl = buildPanelItemUrl("rca", cur.correlationId || cur.id);
      const incAuditQuickUrl = buildSafeAuditHref(cur.lastSeq ? `audit-${cur.lastSeq}` : (cur.correlationId || cur.id), cur.rawResource || cur.id);
      const incInterveneOpen = Boolean(window._opsIncInterveneOpen);

      const isResolved = cur.tone === "live" || cur.status === "해결됨";
      const hypUnconfirmed = !cur.hypothesis || /대기|미확정|추정|가능성|1차/.test(String(cur.hypothesis));
      const cleanSummarySentence = String(cur.summary || cleanTitle).trim().replace(/\.$/, "");
      const blufLine = isResolved
        ? `${cleanTitle} 건이 정상화되어 종결되었습니다. 사후 효과 검증과 기준선 유지 확인을 마쳤습니다.`
        : `${cleanSummarySentence}. ${cur.linkedHil ? `자동 복구 전 담당자 승인(${cur.linkedHil})이 필요합니다.` : "정확한 원인을 확인한 뒤 필요 시 개입 메모 또는 승인 요청을 진행하세요."}`;
      const blufActionLabel = isResolved
        ? "종결 완료 · 사후 검토"
        : (cur.linkedHil ? `승인 결정 필요 · ${cur.linkedHil}` : "원인 확인 · 개입 검토");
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
            `■ 2. 원인 분석`,
            `- ${cur.hypothesis || "기준선 대사 및 상태 복구 확인"}`,
            `- 영향 경로: ${(cur.hops || [cleanRes]).join(" > ")}`,
            ``,
            `■ 3. 독립 효과 검증 및 후속 조치`,
            ...(cur.checklist || []).map((c) => `- [${c.done ? "완료" : "미완료"}] ${c.label} (${c.owner})`),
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
              : [`- 실측 메트릭: 연결된 표본 없음 (미측정 0 대체 금지)`]),
            ``,
            `■ 2. 영향 및 원인 평가 (${hypUnconfirmed ? "가설 · 미확정" : "확인됨"})`,
            `- 추정 원인: ${cur.hypothesis || "추가 원인 수집 대기 중"}`,
            `- 영향 경로: ${(cur.hops || [cleanRes]).join(" > ")}`,
            ``,
            `■ 3. 진행 조치`,
            ...(cur.checklist || []).map((c) => `- [${c.done ? "완료" : "대기"}] ${c.label} (${c.owner})`),
            ``,
            `■ 4. 다음 단계 및 필요한 지원`,
            `- 권장 조치: ${cur.recommendedAction || "대응 타임라인 확인 후 개입 여부 결정"}`,
            `- 권한 경계: 조회 전용 · 클라우드 변경 시 담당자 명시적 승인 필수`,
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
            domEl("p", { className: "cs-wb-meta", text: `${hSub(cur.sub)} · ${cleanRes} · ${cur.vertical} · ${cur.origin || "자동 탐지"}` })
          ),
          domEl(
            "div",
            { className: "cs-wb-actions" },
            domEl("span", { className: `cs-badge tone-${safeTone(cur.tone)}` }, domEl("span", { className: "cs-dot" }), String(cur.status ?? "")),
            cur.linkedHil
              ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm cs-btn-accent", attrs: { "data-jump-hil": cur.linkedHil, "data-no-float-open": "true", "data-action-surface": "navigate" }, text: `연결 승인(${cur.linkedHil})` })
              : null,
            domEl("button", {
              type: "button",
              className: cur.linkedHil ? "cs-btn cs-btn-sm" : "cs-btn cs-btn-sm cs-btn-accent",
              id: "incQuickInterveneToggle",
              attrs: { "aria-expanded": String(incInterveneOpen), "data-no-float-open": "true", "data-action-surface": "menu" },
              text: incInterveneOpen ? "개입 입력 접기" : "+ 개입 메모",
            }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "incOpenInspectorBtn", attrs: { "data-action-surface": "sidebar" }, text: "AI 요약 · 기술 상세" })
          )
        ),
        domEl(
          "div",
          { className: "cs-wb-linkbar", attrs: { "aria-label": "장애 교차 추적 바로가기" } },
          domEl(
            "div",
            { className: "cs-wb-links" },
            domEl("a", { className: "cs-wb-link", href: incOntologyUrl, attrs: { "data-action-surface": "navigate" }, text: "온톨로지 영향" }),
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
            attrs: { maxlength: "2000", placeholder: "개입 사유 5자 이상 (우측 타임라인에 즉시 기록)...", "aria-label": "개입 사유" },
          }),
          domEl("button", { type: "button", className: "cs-btn cs-btn-accent", id: "incInterveneBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "modal", "data-action-risk": "write" }, text: "운영 개입 메모 기록 (변경 없음)" })
        )
      );
      incInterveneSection.hidden = !incInterveneOpen;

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
            `${isResolved ? "종결 결론 · 사후 검토" : "핵심 결론 · 현재 상황"} · ${cur.sevCode || "SEV"} ${cur.severity}`
          ),
          domEl("p", { className: "cs-bluf-text", text: blufLine })
        ),
        domEl(
          "div",
          { className: "cs-bluf-aside" },
          domEl("span", { className: "cs-bluf-meta-strong", text: blufActionLabel }),
          domEl("span", { className: "cs-bluf-deadline", text: `${cur.time}${cur.elapsed && cur.elapsed !== "종결됨" ? ` · ${cur.elapsed}` : ""}` })
        )
      );

      const incStepperEl = domEl(
        "ol",
        { className: "ops-inc-stepper", attrs: { "aria-label": "장애 대응 4단계 수명주기" } },
        ...(cur.phases || []).map((p) => {
          const sym = p.st === "done" ? "✓" : p.st === "current" ? "●" : "○";
          const symColor = p.tone === "neutral" ? "var(--cs-text-soft)" : `var(--sig-${safeTone(p.tone)})`;
          return domEl(
            "li",
            { className: `ops-inc-step${p.st === "current" ? " is-current" : ""}` },
            domEl(
              "div",
              { className: "ops-inc-step-top" },
              domEl("span", { className: "ops-inc-step-sym", style: `color:${symColor}`, text: sym }),
              domEl("span", { text: p.n }),
              domEl("span", { className: "ops-inc-step-line", attrs: { "aria-hidden": "true" } })
            ),
            domEl(
              "div",
              { className: "ops-inc-step-meta" },
              domEl("span", { className: "ops-inc-step-state", text: p.badge }),
              domEl("span", { text: `· ${p.who}` })
            )
          );
        })
      );

      const incTlFilterBtns = [
        ["all", "전체"],
        ["observe", "탐지·관측"],
        ["analyze", "분석·정책"],
        ["approval", "승인·개입"],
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
                  domEl("button", { type: "button", className: "ops-tl-link-btn", attrs: { "data-tl-open": String(idx), "data-action-surface": "sidebar" }, text: "근거 상세" })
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
          incStepperEl,
          domEl(
            "div",
            { className: "ops-inc-grid-2" },
            domEl(
              "div",
              { className: "ops-inc-left-col" },
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "발생 경위 및 실제 결과" : "검증된 사실" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "01" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "발생 경위 및 실제 결과" : "검증된 사실" })),
                  domEl("span", { className: "cs-brief-tag", text: "관측 팩트" })
                ),
                domEl(
                  "dl",
                  { className: "cs-fact-grid is-single" },
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "발생 시각" }), domEl("dd", { text: `${cur.time}${cur.elapsed ? ` · ${cur.elapsed}` : ""}` })),
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "심각도 · 이력" }), domEl("dd", { text: `${cur.sevCode || "SEV"} (${cur.severity}) · ${slaSub}` })),
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "대상 · 영역" }), domEl("dd", { text: `${cleanRes} · ${cur.vertical}` })),
                  domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "관측 현상" }), domEl("dd", { text: cur.summary }))
                ),
                metricsNodes.length
                  ? domEl("div", { className: "ops-inc-metric-list" }, ...metricsNodes)
                  : domEl("p", { className: "cs-editorial-note", text: "연결된 실시간 메트릭 표본이 아직 없습니다 · 미수집 항목은 0으로 대체하지 않습니다." })
              ),
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "원인 분석 및 영향 경로" : "영향 및 원인 평가" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "02" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "원인 분석 및 영향 경로" : "영향 및 원인 평가" })),
                  domEl("span", { className: `cs-brief-tag ${isResolved ? "is-ok" : (hypUnconfirmed ? "is-warn" : "")}`.trim(), text: isResolved ? "확인 완료" : (hypUnconfirmed ? "추정 가설 · 미확정" : "원인 분석 완료") })
                ),
                domEl(
                  "dl",
                  { className: "cs-editorial-dl" },
                  cur.hypothesis ? domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: isResolved ? "확인 원인" : "추정 원인" }), domEl("dd", { text: cur.hypothesis })) : null,
                  domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: "영향 경로" }), domEl("dd", null, domEl("div", { className: "ops-inc-hops" }, ...hopsNodes))),
                  cur.limitation ? domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: "판단 한계" }), domEl("dd", { style: "color:var(--cs-text-soft);font-size:13px", text: cur.limitation })) : null
                )
              ),
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "독립 효과 검증" : "진행 조치 및 체크리스트" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "03" }), domEl("h4", { className: "cs-brief-title", text: `${isResolved ? "독립 효과 검증" : "진행 조치 및 체크리스트"} (${(cur.checklist || []).filter((c) => c.done).length} / ${(cur.checklist || []).length})` })),
                  domEl("span", { className: `cs-brief-tag ${isResolved ? "is-ok" : ""}`.trim(), text: isResolved ? "검증 완료" : "진행 추적" })
                ),
                domEl("ul", { className: "ops-inc-checklist" }, ...checklistNodes)
              ),
              domEl(
                "section",
                { className: "cs-brief-section", attrs: { "aria-label": isResolved ? "기준선 유지 및 후속 조치" : "다음 단계 및 필요한 지원" } },
                domEl(
                  "div",
                  { className: "cs-brief-head" },
                  domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "04" }), domEl("h4", { className: "cs-brief-title", text: isResolved ? "기준선 유지 및 후속 조치" : "다음 단계 및 필요한 지원" })),
                  domEl("span", { className: "cs-brief-tag", text: isResolved ? "사후 관리" : "권고 · 지원" })
                ),
                domEl("p", { className: "cs-recommendation-line", text: cur.recommendedAction || "대응 타임라인 확인 후 필요 시 운영 개입 또는 승인 요청을 진행합니다." }),
                domEl("p", { className: "cs-editorial-note", text: "권한 경계: 조회 전용 관측 화면이며, 클라우드 리소스 변경은 담당자 승인 후 격리 실행기에서만 수행됩니다." })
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
                    ? domEl("button", { type: "button", className: "cs-wb-link", id: "incTlExpandBtn", attrs: { "aria-pressed": String(incTimelineExpandAll), "data-no-float-open": "true" }, text: incTimelineExpandAll ? "기술 상세 접기" : "기술 상세 펼치기" })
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
              ["원시 근거", ev.artifact || "연결된 원시 페이로드 없음"],
            ],
            ev.detail,
            {
              badgeText: ev.catLabel || "타임라인 근거",
              badgeTone: ev.tone || "live",
              footerLinks: [
                { label: "실행 추적 (Trace) →", href: "/evidence/trace" },
                { label: "감사 로그 (Audit) →", href: "/evidence/audit" },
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
          const live = window.fdaiV4Live;
          if (isLiveDataMode()) {
            if (!live?.isLiveMode?.() || typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
            const res = await live.fetchJson("/api/v4/operations/incidents/intervention", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({ correlation_id: cur.id, action, reason }),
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
                title: `${actionLabels[action] || "운영자 개입"} 원장 기록 완료`,
                detail: reason,
                chips: [`action=${action}`, "recorded=operator-service", "exec_auth=false"],
                artifact: `correlation_id=${cur.id} | action=${action} | source=operator-service`,
              });
              showToast(`${cur.id} 운영자 개입 메모가 운영 원장에 기록되었습니다.`);
              renderIncidents();
              opsPanelFetchedAt.delete("incidents");
              probeActivePanelApi("incidents", { force: true });
              if (action === "close") probeSummaryForBadges();
              return;
            } else {
              showToast(`${cur.id} Live 모드: operator-service 미연결로 개입 기록이 차단되었습니다 (Fail-Closed).`);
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
              chips: [`action=${action}`, "mode=sample", "exec_auth=false"],
              artifact: `correlation_id=${cur.id} | action=${action} | mode=sample-draft`,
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
        ["장애 번호", cur.id],
        cur.rawTitle && cur.rawTitle !== cur.title ? ["원본 영문 제목", cur.rawTitle] : null,
        cur.rawSub ? ["원본 구독 ID", cur.rawSub] : null,
        cur.canonicalId ? ["정규 인시던트 ID", cur.canonicalId] : null,
        cur.correlationId ? ["상관 ID (Correlation)", cur.correlationId] : null,
        cur.lastSeq ? ["원장 시퀀스", `#${cur.lastSeq}`] : null,
        cur.rawResource ? ["원본 리소스 경로", cur.rawResource] : null,
      ].filter(Boolean);

      const incActionChildren = [
        domEl("div", { className: "insp-title", text: "권장 조치 · 연결 증적" }),
        domEl("p", { className: "insp-summary", text: cur.recommendedAction || "근거 타임라인을 확인하고 필요 시 승인 요청으로 진행합니다." }),
      ];
      if (cur.linkedHil) {
        incActionChildren.push(
          domEl(
            "button",
            {
              type: "button",
              className: "insp-action-item",
              on: {
                click: () => {
                  const dstId = cur.linkedHil || selectedHilId;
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
        domEl("a", { className: "insp-action-item", href: buildPanelItemUrl("ontology", cur.rawResource || cur.id), attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "온톨로지 영향 보기" })),
        domEl("a", { className: "insp-action-item", href: incTraceUrl, attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "실행 추적 (Trace) 열기" })),
        domEl("a", { className: "insp-action-item", href: incRcaUrl, attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "원인 분석 (RCA) 열기" })),
        domEl("a", { className: "insp-action-item", href: incAuditUrl, attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "운영 이력 (Audit) 열기" })),
        domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: "장애 근거 JSON 복사",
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
              recommended_action: cur.recommendedAction || "",
              trace_url: incTraceUrl,
            }, "장애 근거 JSON", ev.currentTarget),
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
        cur.linkedHil ? domEl("div", { className: "insp-card" }, ...incActionChildren) : null,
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
          ? "operator-service 미연결로 공식 원장에 저장되지 않은 로컬 미리보기 초안입니다."
          : "자동 원인 확정 전 단계이며, 실제 리소스 변경은 별도 사전 모의 검증과 승인(A3)이 필요합니다.",
        hops: [data.subscription, data.resource, "연결 의존성 탐색 중"],
        focusHops: [1],
        metrics: [
          { label: "수집 상태", val: modeTag === "live" ? "조사 개시" : "미측정", th: "0 대체 금지", tone: "neutral", tip: "에이전트 초기 프로브 대기" },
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
        const live = window.fdaiV4Live;
        if (isLiveDataMode()) {
          if (!live?.isLiveMode?.() || typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
          const res = await live.fetchJson("/api/v4/operations/incidents", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify(payload),
          });
          if (res.ok && res.data?.recorded) {
            const upstreamId = res.data?.data?.id || res.data?.data?.incident_id || null;
            appendCreatedIncident(Object.assign({}, payload, { id: upstreamId }), "live");
            showToast("새 인시던트가 운영 원장에 정식 등록되었습니다.");
            opsPanelFetchedAt.delete("incidents");
            probeActivePanelApi("incidents", { force: true });
            probeSummaryForBadges();
            return;
          }
          pendingDraftPayload = payload;
          if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = false;
          showToast("Live 모드: operator-service 미연결로 원장 등록이 차단되었습니다 (Fail-Closed).");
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
    document.getElementById("incExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(filteredIncidents(), "fdai-incidents.jsonl", ev.currentTarget);
    });
    document.getElementById("incBriefBtn")?.addEventListener("click", (ev) => {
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

