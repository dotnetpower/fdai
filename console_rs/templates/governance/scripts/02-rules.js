    /* ── 1. Rules & Framework Controls Data (14 Rules + 5 Frameworks) ─────── */
    const RULES = [
      {
        id: "RULE-SRE-014",
        title: "AKS 노드 풀 CPU 포화 5분 전 조기 예측",
        origin: "active",
        category: "SRE",
        severity: "긴급",
        source: "Atomic",
        mode: "Enforce",
        findings24h: 18,
        icon: "/azure-icons/kubernetes-services.svg",
        resLabel: "Azure Kubernetes Service",
        objType: "Resource / KubernetesCluster",
        beforeAfter: "고정 3노드 → HPA + 예측 확장",
        summary: "Freyr 5분 예측 모델과 노드 풀 CPU 시계열이 동시에 85% 이상을 5분 지속할 때 Huginn 진단 수집과 노드 확장 제안을 트리거합니다.",
        condition: `package fdai.rules.sre_014\ndefault trigger = false\ntrigger if {\n  input.resource.type == "kubernetes-cluster"\n  input.metrics.node_cpu_p95 >= 85\n  input.forecast.cpu_5m_pct >= 90\n  input.sustain_seconds >= 300\n}`,
        actState: "활성 (Enforce · 정책 원장 등록)",
        actActors: "sre-lead@corp → platform-owner@corp",
        actAt: "2026-11-24 14:20 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-24 14:20 · Shadow 18일 · 오탐 0건 검증" },
          { title: "Shadow 모의 검증 시작", meta: "2026-11-06 09:10 · 초안 PR #1842 병합" }
        ],
        citations: [
          { id: "WARA-AKS-04", fw: "fw-wara" },
          { id: "WAF-RE-07", fw: "fw-waf" },
          { id: "CAF-OPS-12", fw: "fw-caf" }
        ],
        findings: [
          { res: "prod-aks-02 / nodepool-user", meta: "19:40:00 · CPU 87% (5분 예측 91%) · 승인 요청 생성" },
          { res: "prod-aks-02 / orders-api", meta: "18:15:00 · HPA 확장 후 정상 회복 검증" }
        ]
      },
      {
        id: "RULE-SEC-008",
        title: "Key Vault 임시 방화벽 예외 만료 자동 감지",
        origin: "active",
        category: "보안",
        severity: "긴급",
        source: "MCSB",
        mode: "Enforce",
        findings24h: 2,
        icon: "/azure-icons/key-vault.svg",
        resLabel: "Azure Key Vault",
        objType: "Resource / KeyVault",
        beforeAfter: "만료 IP 방치 → 자동 회수 승인 요청",
        summary: "Key Vault 네트워크 ACL에 등록된 임시 허용 IP가 승인 만료 시각을 경과하면 Var 승인 요청을 즉시 생성합니다.",
        condition: `package fdai.rules.sec_008\ndefault trigger = false\ntrigger if {\n  input.resource.type == "key-vault"\n  some rule in input.network_acls.ip_rules\n  rule.expires_at_epoch < input.now_epoch\n}`,
        actState: "활성 (Enforce · 보안 필수 기준)",
        actActors: "sec-ops@corp → ciso-delegate@corp",
        actAt: "2026-11-18 11:05 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-18 11:05 · MCSB-NS-02 필수 매핑" }
        ],
        citations: [
          { id: "MCSB-NS-02", fw: "fw-mcsb" },
          { id: "MCSB-DP-06", fw: "fw-mcsb" }
        ],
        findings: [
          { res: "kv-prod-kr", meta: "19:36:00 · 만료된 임시 IP 2건 발견 · 회수 승인 대기" }
        ]
      },
      {
        id: "RULE-SRE-022",
        title: "PostgreSQL 연결 풀 90% 포화 및 락 대기 감지",
        origin: "active",
        category: "SRE",
        severity: "긴급",
        source: "WARA",
        mode: "Enforce",
        findings24h: 6,
        icon: "/azure-icons/postgresql.svg",
        resLabel: "PostgreSQL Flexible",
        objType: "Resource / PostgresFlexibleServer",
        beforeAfter: "연결 풀 150 포화 → PgBouncer/풀 안전 증설",
        summary: "PostgreSQL 활성 연결 비율이 90% 이상이고 대기 트랜잭션이 10건을 넘으면 변경 영향 분석과 함께 연결 풀 조정 초안을 제안합니다.",
        condition: `package fdai.rules.sre_022\ndefault trigger = false\ntrigger if {\n  input.resource.type == "postgresql-flexible"\n  input.metrics.active_connections_pct >= 90\n  input.metrics.lock_wait_count >= 10\n}`,
        actState: "활성 (Enforce · A3 승인 필수 연계)",
        actActors: "dba-lead@corp → platform-owner@corp",
        actAt: "2026-11-21 16:40 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-21 16:40 · 롤백 18초 검증 통과" }
        ],
        citations: [
          { id: "WARA-PG-02", fw: "fw-wara" },
          { id: "WAF-PE-04", fw: "fw-waf" }
        ],
        findings: [
          { res: "pg-orders-kr", meta: "19:38:00 · 연결 138/150 (92%) · 승인 #8841 생성" }
        ]
      },
      {
        id: "RULE-COST-011",
        title: "야간 유휴 GPU · 범용 노드 풀 스케일 다운 후보",
        origin: "active",
        category: "비용",
        severity: "보통",
        source: "WAF",
        mode: "Shadow",
        findings24h: 4,
        icon: "/azure-icons/vm-scale-sets.svg",
        resLabel: "VM Scale Sets",
        objType: "Resource / VirtualMachineScaleSet",
        beforeAfter: "야간 유휴 6노드 유지 → 최소 2노드 축소 ($1,420/월)",
        summary: "평일 23:00~06:00 구간 평균 CPU 8% 미만인 비운영·배치 노드 풀을 식별해 모의 검증(Shadow) 절감 보고를 생성합니다.",
        condition: `package fdai.rules.cost_011\ndefault trigger = false\ntrigger if {\n  input.window.is_off_peak == true\n  input.metrics.cpu_avg_6h < 8\n  input.tags.tier != "mission-critical"\n}`,
        actState: "모의 검증 (Shadow · 표본 수집 14/20건)",
        actActors: "finops-lead@corp (심사 대기)",
        actAt: "2026-11-22 09:00 KST",
        history: [
          { title: "Shadow 모의 검증 등록", meta: "2026-11-22 09:00 · 월 $1,420 절감 추정 기록" }
        ],
        citations: [
          { id: "WAF-CO-05", fw: "fw-waf" },
          { id: "CAF-GOV-04", fw: "fw-caf" }
        ],
        findings: [
          { res: "vmss-batch-worker-kr", meta: "19:12:00 · 최근 7일 야간 CPU 평균 4.2%" }
        ]
      },
      {
        id: "RULE-SEC-019",
        title: "AKS 워크로드 관리 ID(MI) 과다 권한(Owner/Contributor) 탐지",
        origin: "active",
        category: "보안",
        severity: "높음",
        source: "MCSB",
        mode: "Enforce",
        findings24h: 1,
        icon: "/azure-icons/managed-identity.svg",
        resLabel: "Managed Identity",
        objType: "Resource / ManagedIdentity",
        beforeAfter: "구독 Contributor → 리소스 그룹 최소 권한",
        summary: "워크로드 관리 ID에 구독 단위 쓰기 권한이 부여된 경우 최소 권한 원칙 위반으로 즉시 보고합니다.",
        condition: `package fdai.rules.sec_019\ndefault trigger = false\ntrigger if {\n  input.resource.type == "managed-identity"\n  input.rbac.scope_level == "subscription"\n  input.rbac.role in {"Owner", "Contributor"}\n}`,
        actState: "활성 (Enforce · 정책 원장 등록)",
        actActors: "sec-ops@corp → iam-owner@corp",
        actAt: "2026-11-15 10:15 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-15 10:15 · MCSB-IM-03 매핑" }
        ],
        citations: [
          { id: "MCSB-IM-03", fw: "fw-mcsb" },
          { id: "CAF-SEC-02", fw: "fw-caf" }
        ],
        findings: [
          { res: "mi-legacy-importer", meta: "17:55:00 · prod-data-platform 구독 Contributor 탐지" }
        ]
      },
      {
        id: "RULE-CHG-004",
        title: "피크 시간대 무검증 배포 · 영향 반경 A3 미승인 차단",
        origin: "active",
        category: "변경안전",
        severity: "긴급",
        source: "Atomic",
        mode: "Enforce",
        findings24h: 3,
        icon: "/azure-icons/application-gateway.svg",
        resLabel: "Application Gateway",
        objType: "ChangeRecord / Deployment",
        beforeAfter: "무검증 배포 → 영향 분석 + 드라이런 필수",
        summary: "트래픽 2,000 RPS 이상 구간에서 변경 영향 분석과 롤백 계획이 누락된 배포 요청을 사전 차단합니다.",
        condition: `package fdai.rules.chg_004\ndefault trigger = false\ntrigger if {\n  input.change.risk_class == "A3"\n  not input.change.has_tested_rollback\n}`,
        actState: "활성 (Enforce · 7대 안전장치 불변식)",
        actActors: "release-mgr@corp → platform-owner@corp",
        actAt: "2026-11-10 15:00 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-10 15:00 · 정책 위반 0건 유지" }
        ],
        citations: [
          { id: "WAF-OE-08", fw: "fw-waf" },
          { id: "WARA-CHG-01", fw: "fw-wara" }
        ],
        findings: [
          { res: "orders-api / release-2026.11.25-rc2", meta: "16:20:00 · 롤백 검증 누락 보완 요청 후 통과" }
        ]
      },
      {
        id: "RULE-SRE-031",
        title: "Redis 캐시 메모리 단편화 및 적중률 85% 미만 하락",
        origin: "active",
        category: "SRE",
        severity: "높음",
        source: "WARA",
        mode: "Enforce",
        findings24h: 5,
        icon: "/azure-icons/cache-redis.svg",
        resLabel: "Azure Cache for Redis",
        objType: "Resource / RedisCache",
        beforeAfter: "단편화 방치 → 만료 키 정리 · TTL 최적화",
        summary: "Redis 메모리 단편화 비율이 1.6을 초과하거나 캐시 적중률이 85% 미만으로 10분 지속되면 경보와 TTL 진단을 실행합니다.",
        condition: `package fdai.rules.sre_031\ndefault trigger = false\ntrigger if {\n  input.resource.type == "cache-redis"\n  input.metrics.cache_hit_ratio < 0.85\n}`,
        actState: "활성 (Enforce · 자동 진단 연계)",
        actActors: "sre-lead@corp → platform-owner@corp",
        actAt: "2026-11-19 13:10 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-19 13:10 · 19:41 지연 회복 검증" }
        ],
        citations: [
          { id: "WARA-RD-03", fw: "fw-wara" }
        ],
        findings: [
          { res: "kr-central-redis", meta: "19:41:00 · 만료 키 정리 후 적중률 98.4% 회복" }
        ]
      },
      {
        id: "RULE-SEC-034",
        title: "컨테이너 레지스트리 미서명 이미지 배포 시도 차단",
        origin: "active",
        category: "보안",
        severity: "긴급",
        source: "MCSB",
        mode: "Enforce",
        findings24h: 0,
        icon: "/azure-icons/container-registry.svg",
        resLabel: "Container Registry",
        objType: "Resource / ContainerRegistry",
        beforeAfter: "미서명 태그 허용 → 다이제스트 서명 검증 강제",
        summary: "ACR에서 신뢰된 서명(Notation/Cosign)이 없는 컨테이너 이미지가 운영 클러스터에 배포되지 않도록 차단합니다.",
        condition: `package fdai.rules.sec_034\ndefault trigger = false\ntrigger if {\n  input.image.signature_verified != true\n  input.target.env == "production"\n}`,
        actState: "활성 (Enforce · 공급망 보호)",
        actActors: "sec-ops@corp → platform-owner@corp",
        actAt: "2026-11-12 09:30 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-12 09:30 · 미서명 0건 유지" }
        ],
        citations: [
          { id: "MCSB-DS-04", fw: "fw-mcsb" },
          { id: "MSRC-2026-014", fw: "fw-msrc" }
        ],
        findings: [
          { res: "acr-prod-kr", meta: "최근 24시간 미서명 위반 0건 (정상)" }
        ]
      },
      {
        id: "RULE-SEC-041",
        title: "스토리지 계정 공용 Blob 익명 액세스 활성화 탐지",
        origin: "collected",
        category: "보안",
        severity: "높음",
        source: "MCSB",
        mode: "Advise",
        findings24h: 1,
        icon: "/azure-icons/storage-account.svg",
        resLabel: "Storage Account",
        objType: "Resource / StorageAccount",
        beforeAfter: "공용 익명 허용 → Private Endpoint 전용 전환",
        summary: "외부 수집 규칙: Azure Storage 계정에서 allowBlobPublicAccess가 true인 구성을 탐지합니다.",
        condition: `package fdai.collected.sec_041\ndefault trigger = false\ntrigger if {\n  input.resource.type == "storage-account"\n  input.properties.allowBlobPublicAccess == true\n}`,
        actState: "외부 수집 규칙 (권고 안내 · 활성화 요청 가능)",
        actActors: "미활성 (활성 카탈로그 편입 전)",
        actAt: "-",
        history: [
          { title: "외부 수집 규칙 등록", meta: "2026-11-01 · MCSB v2 기준 동기화" }
        ],
        citations: [
          { id: "MCSB-DP-01", fw: "fw-mcsb" }
        ],
        findings: [
          { res: "st-legacy-archive-kr", meta: "15:10:00 · 익명 읽기 플래그 감지 (검토 권고)" }
        ]
      },
      {
        id: "RULE-SRE-045",
        title: "Service Bus 데드레터 큐(DLQ) 급증 및 소비자 정체",
        origin: "active",
        category: "SRE",
        severity: "높음",
        source: "WARA",
        mode: "Shadow",
        findings24h: 3,
        icon: "/azure-icons/service-bus.svg",
        resLabel: "Azure Service Bus",
        objType: "Resource / ServiceBusNamespace",
        beforeAfter: "DLQ 누적 방치 → 소비자 재처리 알림 · 백프레셔",
        summary: "주문 이벤트 큐의 Dead-Letter 메시지 수가 10분 내 50건 이상 증가하면 소비자 장애 징후로 분류합니다.",
        condition: `package fdai.rules.sre_045\ndefault trigger = false\ntrigger if {\n  input.resource.type == "service-bus"\n  input.metrics.dead_letter_delta_10m >= 50\n}`,
        actState: "모의 검증 (Shadow · 관찰 11일차)",
        actActors: "sre-lead@corp (관찰 중)",
        actAt: "2026-11-14 17:00 KST",
        history: [
          { title: "Shadow 모의 검증 시작", meta: "2026-11-14 17:00 · 오탐 0건 기록 중" }
        ],
        citations: [
          { id: "WARA-SB-01", fw: "fw-wara" }
        ],
        findings: [
          { res: "sb-orders-events / orders.created", meta: "18:42:00 · DLQ +14건 (임계 미만 정상)" }
        ]
      },
      {
        id: "RULE-COST-018",
        title: "미연결 관리 디스크(Orphaned Managed Disk) 비용 누수",
        origin: "collected",
        category: "비용",
        severity: "보통",
        source: "WAF",
        mode: "Shadow",
        findings24h: 7,
        icon: "/azure-icons/disks.svg",
        resLabel: "Managed Disks",
        objType: "Resource / ManagedDisk",
        beforeAfter: "미연결 디스크 7개 → 스냅샷 보관 후 삭제 제안",
        summary: "VM 또는 PVC에 14일 이상 연결되지 않은 프리미엄 SSD 디스크를 탐지해 월 비용 절감 제안을 산출합니다.",
        condition: `package fdai.collected.cost_018\ndefault trigger = false\ntrigger if {\n  input.resource.type == "managed-disk"\n  input.properties.diskState == "Unattached"\n  input.unattached_days >= 14\n}`,
        actState: "모의 검증 (Shadow · 수집 코퍼스)",
        actActors: "finops-lead@corp",
        actAt: "2026-11-20 10:30 KST",
        history: [
          { title: "Shadow 관찰 등록", meta: "2026-11-20 10:30 · 미연결 디스크 7개 식별" }
        ],
        citations: [
          { id: "WAF-CO-09", fw: "fw-waf" }
        ],
        findings: [
          { res: "disk-old-analytics-03 외 6건", meta: "14:00:00 · 월 $460 절감 가능" }
        ]
      },
      {
        id: "RULE-SEC-052",
        title: "NSG 외부(0.0.0.0/0) SSH/RDP 관리 포트 개방 차단",
        origin: "active",
        category: "보안",
        severity: "긴급",
        source: "MCSB",
        mode: "Enforce",
        findings24h: 0,
        icon: "/azure-icons/network-security-group.svg",
        resLabel: "Network Security Group",
        objType: "Resource / NetworkSecurityGroup",
        beforeAfter: "0.0.0.0/0 개방 → Bastion 전용 접근 강제",
        summary: "네트워크 보안 그룹(NSG)에 인터넷 전체 대상 22/3389 포트 인바운드 허용 규칙이 생성되면 즉시 차단 권고합니다.",
        condition: `package fdai.rules.sec_052\ndefault trigger = false\ntrigger if {\n  some r in input.nsg.inbound_rules\n  r.source == "*"\n  r.port in {22, 3389}\n}`,
        actState: "활성 (Enforce · 영구 보안 가드)",
        actActors: "sec-ops@corp → platform-owner@corp",
        actAt: "2026-11-05 08:00 KST",
        history: [
          { title: "Enforce 승격 승인", meta: "2026-11-05 08:00 · 위반 0건 유지" }
        ],
        citations: [
          { id: "MCSB-NS-01", fw: "fw-mcsb" },
          { id: "CAF-NET-05", fw: "fw-caf" }
        ],
        findings: [
          { res: "nsg-aks-ingress", meta: "최근 24시간 위반 0건 (안전)" }
        ]
      },
      {
        id: "RULE-CHG-012",
        title: "Azure OpenAI 배포 TPM 할당량 85% 초과 및 스로틀링 예방",
        origin: "collected",
        category: "변경안전",
        severity: "높음",
        source: "CAF",
        mode: "Advise",
        findings24h: 2,
        icon: "/azure-icons/azure-openai.svg",
        resLabel: "Azure OpenAI",
        objType: "Resource / LlmModelDeployment",
        beforeAfter: "단일 리전 429 지연 → 할당량·폴백 사전 점검",
        summary: "LLM 모델 배포의 분당 토큰(TPM) 사용량이 85%를 넘고 429 응답이 발생하면 T0/T1 규칙 승격 후보와 할당량 조정을 안내합니다.",
        condition: `package fdai.collected.chg_012\ndefault trigger = false\ntrigger if {\n  input.resource.type == "llm-model-deployment"\n  input.metrics.tpm_utilization_pct >= 85\n}`,
        actState: "외부 수집 규칙 (권고 안내)",
        actActors: "ai-platform@corp",
        actAt: "2026-11-23 15:40 KST",
        history: [
          { title: "외부 수집 규칙 편입", meta: "2026-11-23 15:40 · AI 거버넌스 규칙 추가" }
        ],
        citations: [
          { id: "CAF-AI-03", fw: "fw-caf" }
        ],
        findings: [
          { res: "aoai-prod-kr / gpt-deployment", meta: "19:05:00 · 피크 시 TPM 87% 도달 (429 0건)" }
        ]
      },
      {
        id: "RULE-SEC-060",
        title: "MSRC 긴급 CVE 영향 컨테이너/노드 패치 누락 탐지",
        origin: "collected",
        category: "보안",
        severity: "긴급",
        source: "MCSB",
        mode: "Shadow",
        findings24h: 1,
        icon: "/azure-icons/cosmos-db.svg",
        resLabel: "Azure Workload / Node",
        objType: "Resource / KubernetesNode",
        beforeAfter: "취약 런타임 방치 → MSRC CSAF 연계 패치 PR",
        summary: "MSRC CSAF 권고 피드와 실행 중인 노드 커널/컨테이너 런타임 버전을 대조해 긴급 패치 대상을 식별합니다.",
        condition: `package fdai.collected.sec_060\ndefault trigger = false\ntrigger if {\n  input.advisory.cvss >= 8.5\n  input.node.runtime_version in input.advisory.affected_versions\n}`,
        actState: "모의 검증 (Shadow · MSRC 피드 연계)",
        actActors: "sec-ops@corp",
        actAt: "2026-11-25 09:15 KST",
        history: [
          { title: "MSRC CSAF 2026-11 피드 동기화", meta: "2026-11-25 09:15 · 1건 검토 대기" }
        ],
        citations: [
          { id: "MSRC-2026-014", fw: "fw-msrc" },
          { id: "MCSB-PV-05", fw: "fw-mcsb" }
        ],
        findings: [
          { res: "prod-aks-02 / node-pool-legacy-01", meta: "19:00:00 · CVE-2026-31042 패치 권장" }
        ]
      }
    ];

    const FRAMEWORKS = {
      "fw-mcsb": {
        title: "보안 벤치마크 (MCSB: Microsoft Cloud Security Benchmark)",
        desc: "네트워크 보안, 신원 관리, 데이터 보호, 취약점 관리 도메인별 기준 충족 여부와 연결된 탐지 규칙을 평가합니다.",
        summary: "자동 점검 <strong>4</strong> · 부분 매핑 <strong>1</strong> · 수동 검토 <strong>1</strong> · 미측정 <strong>1</strong>",
        items: [
          { id: "MCSB-NS-01", title: "네트워크 세그먼테이션 및 인터넷 관리 포트 차단", domain: "네트워크 보안", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SEC-052"], guidance: "NSG에서 0.0.0.0/0 대상 22/3389 인바운드를 차단하고 Azure Bastion 경유만 허용합니다." },
          { id: "MCSB-NS-02", title: "Private Endpoint 기반 핵심 PaaS 네트워크 보호", domain: "네트워크 보안", cov: "자동 점검", status: "미충족 (예외 2건)", tone: "sec", citing: ["RULE-SEC-008"], guidance: "Key Vault 및 PostgreSQL의 공용 접근을 비활성화하고 만료된 임시 IP 예외를 회수합니다." },
          { id: "MCSB-IM-03", title: "비밀값 없는 Managed Identity 및 최소 권한 RBAC", domain: "신원 · 접근", cov: "자동 점검", status: "주의 (1건)", tone: "sre", citing: ["RULE-SEC-019"], guidance: "구독 단위 Contributor 대신 리소스 그룹 범위 최소 권한 역할로 축소합니다." },
          { id: "MCSB-DP-01", title: "미분류 · 공용 익명 스토리지 접근 차단", domain: "데이터 보호", cov: "부분 매핑", status: "주의 (1건)", tone: "sre", citing: ["RULE-SEC-041"], guidance: "레거시 스토리지 계정의 익명 Blob 접근 플래그를 비활성화합니다." },
          { id: "MCSB-DS-04", title: "서명된 컨테이너 이미지 공급망 무결성 검증", domain: "공급망 보안", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SEC-034"], guidance: "ACR 신뢰 서명 검증 정책을 운영 AKS 클러스터에 강제 적용합니다." },
          { id: "MCSB-PV-05", title: "긴급 취약점 72시간 이내 패치 적용 추적", domain: "취약점 관리", cov: "부분 매핑", status: "검토 중", tone: "human", citing: ["RULE-SEC-060"], guidance: "MSRC CSAF 권고와 노드 런타임 버전을 자동 대조해 패치 PR을 생성합니다." },
          { id: "MCSB-IR-02", title: "분기별 모의 침해 대응 훈련 기록", domain: "사고 대응", cov: "수동 검토", status: "미측정 (-)", tone: "neutral", citing: [], guidance: "외부 훈련 증적이 아직 연결되지 않아 0으로 대체하지 않고 미측정(-)으로 분리 표기합니다." }
        ]
      },
      "fw-caf": {
        title: "클라우드 도입 기준 (CAF: Cloud Adoption Framework)",
        desc: "랜딩 존 거버넌스, 운영 자동화, 비용 관리 및 AI 워크로드 도입 준비도를 기준별로 점검합니다.",
        summary: "자동 점검 <strong>3</strong> · 부분 매핑 <strong>1</strong> · 미측정 <strong>1</strong>",
        items: [
          { id: "CAF-OPS-12", title: "핵심 워크로드 예측 기반 용량 탄력성 확보", domain: "운영 관리", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SRE-014"], guidance: "AKS HPA와 예측 기반 스케일링을 결합해 CPU 포화를 사전 완화합니다." },
          { id: "CAF-SEC-02", title: "구독 경계 및 직무 분리(SoD) RBAC 통제", domain: "보안 기준선", cov: "자동 점검", status: "주의 (1건)", tone: "sre", citing: ["RULE-SEC-019"], guidance: "승인자와 실행자 신원을 분리하고 과다 권한 관리 ID를 정리합니다." },
          { id: "CAF-GOV-04", title: "비운영·유휴 리소스 야간 자동 절감 정책", domain: "비용 거버넌스", cov: "자동 점검", status: "모의 검증", tone: "human", citing: ["RULE-COST-011"], guidance: "야간 유휴 노드 풀 축소 규칙을 모의 검증(Shadow) 후 적용합니다." },
          { id: "CAF-NET-05", title: "허브-스포크 VNet 인그레스 중앙화", domain: "네트워크 토폴로지", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SEC-052"], guidance: "Application Gateway + WAF 단일 진입점 외 직접 노출을 금지합니다." },
          { id: "CAF-AI-03", title: "AI 모델 배포 할당량(TPM) 및 안전 폴백 관리", domain: "AI 거버넌스", cov: "부분 매핑", status: "권고", tone: "neutral", citing: ["RULE-CHG-012"], guidance: "T0/T1 규칙 우선 처리로 AI 호출 의존도를 최소화하고 TPM 임계값을 관측합니다." }
        ]
      },
      "fw-wara": {
        title: "신뢰성 평가 기준 (WARA: Well-Architected Reliability Assessment)",
        desc: "Azure 핵심 서비스(AKS, PostgreSQL, Redis, Service Bus)의 고가용성·장애 복구 권고 사항을 추적합니다.",
        summary: "자동 점검 <strong>4</strong> · 미충족/주의 <strong>1</strong>",
        items: [
          { id: "WARA-AKS-04", title: "AKS 노드 풀 자동 확장 및 Pod 중단 예산(PDB) 보호", domain: "AKS 신뢰성", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SRE-014"], guidance: "CPU 포화 5분 전 확장 및 노드 드레인 시 PDB 위반을 차단합니다." },
          { id: "WARA-PG-02", title: "PostgreSQL 연결 풀 포화 방지 및 읽기 복제본 분리", domain: "데이터베이스", cov: "자동 점검", status: "주의 (92%)", tone: "sre", citing: ["RULE-SRE-022"], guidance: "연결 풀 90% 초과 시 영향 반경 확인 후 안전 증설을 승인 요청합니다." },
          { id: "WARA-RD-03", title: "Redis 캐시 메모리 단편화 및 만료 정책 관리", domain: "캐시 · 상태", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SRE-031"], guidance: "적중률 85% 이상 유지 및 만료 키 정리 자동화를 운영합니다." },
          { id: "WARA-SB-01", title: "Service Bus 데드레터 큐(DLQ) 경보 및 재처리 절차", domain: "메시징", cov: "자동 점검", status: "모의 검증", tone: "human", citing: ["RULE-SRE-045"], guidance: "DLQ 급증을 조기 감지해 소비자 장애 전파를 차단합니다." },
          { id: "WARA-CHG-01", title: "고위험(A3) 변경 전 테스트된 롤백 계획 의무화", domain: "변경 안전", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-CHG-004"], guidance: "롤백 경로가 검증되지 않은 변경은 정책 가드에서 사전 차단합니다." }
        ]
      },
      "fw-msrc": {
        title: "보안 권고 (MSRC CSAF: 취약점 권고 매핑)",
        desc: "Microsoft Security Response Center CSAF 피드와 실제 운영 리소스 버전을 대조해 긴급 패치 대상을 추적합니다.",
        summary: "긴급 CVE 매핑 <strong>2</strong> · 영향 리소스 <strong>1</strong> · 패치 완료 <strong>1</strong>",
        items: [
          { id: "MSRC-2026-014", title: "CVE-2026-31042 · 컨테이너 런타임 권한 상승 취약점", domain: "컨테이너 런타임", cov: "자동 점검", status: "패치 검토 (1노드)", tone: "sec", citing: ["RULE-SEC-060", "RULE-SEC-034"], guidance: "legacy 노드 풀 1대의 런타임 버전을 1.7.24 이상으로 롤링 업그레이드하세요." },
          { id: "MSRC-2026-009", title: "CVE-2026-29811 · TLS 세션 재협상 DoS 권고", domain: "네트워크 · TLS", cov: "자동 점검", status: "충족 (패치 완료)", tone: "live", citing: ["RULE-SEC-052"], guidance: "Application Gateway TLS 1.3 정책 적용 완료로 영향 없음." }
        ]
      },
      "fw-waf": {
        title: "아키텍처 권장 모범 사례 (Azure Well-Architected)",
        desc: "신뢰성(RE), 성능 효율성(PE), 비용 최적화(CO), 운영 우수성(OE) 4대 기둥별 모범 사례와 규칙 인용 현황입니다.",
        summary: "자동 점검 <strong>4</strong> · 모의 검증 <strong>2</strong>",
        items: [
          { id: "WAF-RE-07", title: "예측형 오토스케일링으로 트래픽 급증 흡수", domain: "신뢰성 (RE)", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-SRE-014"], guidance: "Freyr 예측 지표와 HPA를 연계해 과부하를 사전에 흡수합니다." },
          { id: "WAF-PE-04", title: "데이터베이스 연결 풀 병목 해소 및 지연 관리", domain: "성능 효율 (PE)", cov: "자동 점검", status: "주의 (1건)", tone: "sre", citing: ["RULE-SRE-022"], guidance: "pg-orders-kr 연결 풀 증설 승인 요청 #8841 검토가 필요합니다." },
          { id: "WAF-CO-05", title: "비피크 시간대 유휴 컴퓨팅 자동 축소", domain: "비용 최적화 (CO)", cov: "자동 점검", status: "모의 검증", tone: "human", citing: ["RULE-COST-011"], guidance: "월 $1,420 절감 효과를 Shadow 모드에서 검증 중입니다." },
          { id: "WAF-CO-09", title: "미연결 디스크 · 고아 리소스 정기 정리", domain: "비용 최적화 (CO)", cov: "자동 점검", status: "모의 검증", tone: "human", citing: ["RULE-COST-018"], guidance: "14일 이상 미연결 디스크 7건에 대한 스냅샷 후 정리 초안을 생성합니다." },
          { id: "WAF-OE-08", title: "모든 운영 변경의 7대 안전장치 사전 검증", domain: "운영 우수성 (OE)", cov: "자동 점검", status: "충족", tone: "live", citing: ["RULE-CHG-004"], guidance: "중지 조건·롤백·영향 반경·드라이런·잠금·멱등키·2단계 감사를 강제합니다." }
        ]
      }
    };

    const SAMPLE_RULES = deepClone(RULES);
    const SAMPLE_FRAMEWORKS = deepClone(FRAMEWORKS);
    let activeRail = "rules-all";
    let selectedRuleId = RULES[0].id;
    let rulesLiveTotal = null;
    let rulesLiveActive = null;
    let rulesLiveCollected = null;
    let rulesLiveSecurity = null;
    let rulesLiveSubShield = null;
    let rulesLiveLockedMandatory = null;
    let rulesLiveSeverityFacets = null;
    let rulesLiveMandatoryTotal = null;
    let rulesLiveEnabledTotal = null;
    let rulesLiveDisabledTotal = null;
    let rulesLiveNoEvaluatorTotal = null;
    let rulesLoadedRail = "rules-all";
    let rulesRequestedQuery = "";
    let rulesLoadedQuery = "";
    let rulesSourceMode = "sample";
    let rulesLiveStatusText = "";

    function clearRuleInspector(titleText, summaryText) {
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      set("inspRuleId", "-");
      set("inspRuleTitle", titleText || "선택된 규칙 없음");
      setRuleDrawerHead(titleText || "선택된 규칙 없음", "");
      const titleEnEl = document.getElementById("inspRuleTitleEn");
      if (titleEnEl) { titleEnEl.textContent = ""; titleEnEl.hidden = true; }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", "");
      clearEl(document.getElementById("inspRuleBadges"));
      // The identifiers and the result line belong to the rule that was shown before.
      document.querySelectorAll("#govRuleInspector details[data-gov-tech]").forEach((el) => el.remove());
      set("inspRuleSummary", summaryText || "실측 규칙이 로드되면 상세 평가 조건과 권장 구성이 표시됩니다.");
      set("inspRuleObjType", "-");
      set("inspRuleResource", "-");
      set("inspRuleBeforeAfter", "-");
      const srcRow = document.getElementById("inspRuleSourceRow");
      if (srcRow) srcRow.hidden = true;
      set("inspRuleCurrentState", "-");
      set("inspRuleRecommended", "-");
      set("inspRuleBenefit", "-");
      set("inspRuleVerify", "-");
      setBadgeEl(document.getElementById("inspRuleBaselineBadge"), "neutral", "미측정", false);
      const remRef = document.getElementById("inspRuleRemediationRef");
      if (remRef) remRef.hidden = true;
      const evalProps = document.getElementById("inspRuleEvalProps");
      if (evalProps) evalProps.hidden = true;
      renderGovCodeHost("inspRuleCondition", "# 선택된 규칙 없음", "auto", "규칙 기반 평가 조건");
      set("inspActState", "-");
      set("inspActPolicy", "-");
      set("inspActActors", "-");
      set("inspActAt", "-");
      clearEl(document.getElementById("inspActHistory"));
      clearEl(document.getElementById("inspRuleCitations"));
      clearEl(document.getElementById("inspRuleFindings"));
      const qBtn = document.getElementById("inspQuickToggleBtn");
      if (qBtn) qBtn.disabled = true;
    }

    function isMandatorySeverity(sev) {
      const s = String(sev || "").trim().toLowerCase();
      return s === "critical" || s === "high" || s === "sev1" || s === "sev2" || s === "p0" || s === "p1" || s === "긴급" || s === "높음";
    }
    function normalizeSeverityLabel(sev) {
      const s = String(sev || "").trim().toLowerCase();
      if (s === "critical" || s === "sev1" || s === "p0" || s === "긴급") return "긴급";
      if (s === "high" || s === "sev2" || s === "p1" || s === "높음") return "높음";
      if (s === "low" || s === "info" || s === "낮음") return "낮음";
      return "보통";
    }
    function normalizeRuleActivation(rule) {
      rule.severity = normalizeSeverityLabel(rule.severity);
      // Only Azure evaluates some collected rules. Here they are never active, whatever their severity.
      const noEvaluator = rule.evaluatorAvailable === false;
      rule.mandatoryActive = !noEvaluator && isMandatorySeverity(rule.severity);
      if (noEvaluator) {
        rule.enabled = false;
        rule.origin = "collected";
        rule.mode = "Disabled";
        rule.actState = "FDAI가 평가하지 않음 (Azure Policy에 할당해 확인)";
      } else if (rule.mandatoryActive) {
        rule.enabled = true;
        rule.origin = "active";
        if (!rule.mode || rule.mode === "Disabled" || rule.mode === "Advise") {
          rule.mode = "Enforce";
        }
        rule.actState = `필수 활성화 (${rule.severity} 잠금 · 비활성화 불가)`;
      } else {
        if (typeof rule.enabled !== "boolean") {
          rule.enabled = rule.origin === "active" && rule.mode !== "Disabled";
        }
        rule.origin = rule.enabled ? "active" : "collected";
        if (!rule.enabled) {
          rule.mode = "Disabled";
          rule.actState = "비활성화 (OFF · 관리자가 즉시 활성화 가능)";
        } else {
          if (!rule.mode || rule.mode === "Disabled") rule.mode = "Enforce";
          rule.actState = `활성화됨 (ON · ${hMode(rule.mode)} · 관리자 전환 가능)`;
        }
      }
      return rule;
    }
    RULES.forEach(normalizeRuleActivation);

    function toneForSev(sev) {
      return sev === "긴급" ? "sec" : sev === "높음" ? "sre" : "neutral";
    }
    function toneForMode(mode) {
      return mode === "Enforce" ? "live" : mode === "Shadow" ? "human" : mode === "Disabled" ? "neutral" : "neutral";
    }
    function showRuleToggleToast(message, tone, undoAction) {
      const box = document.getElementById("govRuleToggleToast");
      if (!box) return;
      clearEl(box);
      box.appendChild(mkEl("span", null, String(message || "")));
      const right = mkEl("div", { className: "toolbar-inline", style: "gap:8px" });
      if (typeof undoAction === "function") {
        const undoBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "되돌리기");
        undoBtn.addEventListener("click", () => {
          undoBtn.disabled = true;
          Promise.resolve(undoAction()).finally(() => { undoBtn.disabled = false; });
        });
        right.appendChild(undoBtn);
      }
      right.appendChild(mkStatusInline(tone || "live", tone === "sec" ? "정책 잠금" : tone === "sre" ? "안내" : "적용됨"));
      box.appendChild(right);
      box.hidden = false;
    }
    function updateRuleSummaryBadges() {
      const mandatoryCnt = RULES.filter((r) => r.mandatoryActive).length;
      const enabledCnt = RULES.filter((r) => r.enabled).length;
      const disabledCnt = RULES.length - enabledCnt;
      const badge = document.getElementById("govRulePolicySummaryBadge");
      const tabRules = document.getElementById("govTabCountRules");
      const railAll = document.getElementById("govRailCountAll");
      const cntMand = document.getElementById("govCountMandatory");
      const cntOptOn = document.getElementById("govCountOptionalEnabled");
      const cntDis = document.getElementById("govCountDisabled");
      const railSec = document.getElementById("govRailCountSecurity");
      const railSubShield = document.getElementById("govRailCountSubShield");
      const subShieldLoadedCnt = RULES.filter((r) => r.source === "Subscription Shield" || String(r.id || "").startsWith("sub-shield.")).length;
      if (rulesSourceMode === "live" && rulesLiveTotal == null) {
        setBadgeEl(badge, "neutral", rulesLiveStatusText || "운영 규칙 확인 중...", true);
        if (tabRules) tabRules.textContent = "-";
        if (railAll) railAll.textContent = "-";
        if (cntMand) cntMand.textContent = "-";
        if (cntOptOn) cntOptOn.textContent = "-";
        if (cntDis) cntDis.textContent = "-";
        if (railSec) railSec.textContent = "-";
        if (railSubShield) railSubShield.textContent = subShieldLoadedCnt > 0 ? String(subShieldLoadedCnt) : "-";
        return;
      }
      const useLiveCounts = rulesSourceMode === "live" && rulesLiveTotal != null && rulesLiveMandatoryTotal != null;
      const dispTotal = useLiveCounts ? rulesLiveTotal : RULES.length;
      const dispMand = useLiveCounts ? rulesLiveMandatoryTotal : mandatoryCnt;
      const dispEn = useLiveCounts && rulesLiveEnabledTotal != null ? rulesLiveEnabledTotal : enabledCnt;
      const dispOptOn = Math.max(0, dispEn - dispMand);
      const dispDis = useLiveCounts && rulesLiveDisabledTotal != null
        ? rulesLiveDisabledTotal
        : Math.max(0, dispTotal - dispEn);
      setBadgeEl(
        badge,
        "live",
        `필수 잠금 ${Number(dispMand).toLocaleString("ko-KR")} · 선택 활성 ${Number(dispOptOn).toLocaleString("ko-KR")} · 비활성 ${Number(dispDis).toLocaleString("ko-KR")}`,
        true
      );
      const fmtCount = (n) => Number(n).toLocaleString("ko-KR");
      if (tabRules) tabRules.textContent = fmtCount(dispTotal);
      if (railAll) railAll.textContent = fmtCount(dispTotal);
      if (cntMand) cntMand.textContent = fmtCount(dispMand);
      if (cntOptOn) cntOptOn.textContent = fmtCount(dispOptOn);
      if (cntDis) cntDis.textContent = fmtCount(dispDis);
      if (rulesSourceMode === "live" && rulesLiveTotal != null) {
        if (railSec && rulesLiveSecurity != null) railSec.textContent = fmtCount(rulesLiveSecurity);
        if (railSubShield) railSubShield.textContent = String(rulesLiveSubShield != null ? rulesLiveSubShield : (subShieldLoadedCnt > 0 ? subShieldLoadedCnt : "-"));
      } else {
        if (railSec) railSec.textContent = fmtCount(RULES.filter((r) => r.category === "보안").length);
        if (railSubShield) railSubShield.textContent = String(subShieldLoadedCnt > 0 ? subShieldLoadedCnt : 35);
      }
      if (typeof window.__renderGovRulesVisualSummary === "function") {
        window.__renderGovRulesVisualSummary();
      }
      if (typeof window.__renderGovRulesSideRail === "function") {
        window.__renderGovRulesSideRail();
      }
    }

    const inFlightRuleToggles = new Set();
    async function toggleRuleActivation(ruleId, desiredEnabled, customReason, trigger) {
      const rule = RULES.find((r) => r.id === ruleId);
      if (!rule || rule.evaluatorAvailable === false || inFlightRuleToggles.has(ruleId)) return;
      if (rule.mandatoryActive && !desiredEnabled) {
        const msg = (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor")
          ? `${rule.id} 규칙은 헌법적 절대 잠금(locked_constitutional_floor) 대상으로 비활성화 및 예외 생성이 영구 차단됩니다.`
          : `${rule.id} (${rule.severity}) 규칙은 Critical/High 필수 활성화 정책에 따라 비활성화할 수 없습니다.`;
        showRuleToggleToast(msg, "sec");
        const fb = document.getElementById("inspActFeedback");
        if (fb) {
          fb.style.color = "var(--sig-sec-text)";
          fb.textContent = msg;
          fb.hidden = false;
        }
        return;
      }
      inFlightRuleToggles.add(ruleId);
      const epoch = governanceDataEpoch;
      const prevEnabled = Boolean(rule.enabled);
      const nextMode = desiredEnabled ? (rule.mode === "Shadow" ? "Shadow" : "Enforce") : "Disabled";
      const reasonText = (customReason || "").trim() || (desiredEnabled ? "관리자 확인 후 활성화" : "관리자 확인 후 비활성화");
      try {
        const accepted = await confirmGovernanceAction(
          trigger || document.getElementById("inspQuickToggleBtn"),
          `${rule.id} · ${desiredEnabled ? "활성화" : "비활성화"} 검토`,
          isGovernanceLiveMode()
            ? `탐지 정책의 활성 상태를 ${desiredEnabled ? "ON" : "OFF"}으로 저장합니다. 비활성화하면 이 규칙의 탐지가 중단될 수 있습니다. 서버 권한 검증과 독립 재조회가 필요합니다. ${reasonText}`
            : "Sample 표본의 활성 표시만 변경합니다. 운영 원장과 리소스에는 요청을 보내지 않습니다.",
          () => {
            const current = RULES.find((r) => r.id === ruleId);
            return epoch === governanceDataEpoch && current && Boolean(current.enabled) === prevEnabled
              && (trigger?.id !== "inspQuickToggleBtn" || selectedRuleId === ruleId);
          }
        );
        if (!accepted) return;
        let persistMsg = "Sample 표본 변경 · 운영 요청 없음";
        if (isGovernanceLiveMode()) {
          const resp = await fetch(`/api/v1/governance/rules/${encodeURIComponent(rule.id)}/activation`, {
            method: "PATCH",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ enabled: desiredEnabled, mode: nextMode, severity: rule.severity, reason: reasonText })
          });
          const payload = await resp.json();
          if (!resp.ok || !governanceMutationPersisted(payload)) {
            throw new Error(`Rule activation persistence was not confirmed (HTTP ${resp.status}).`);
          }
          const detailRb = await fetch(`/api/v1/governance/rules/${encodeURIComponent(rule.id)}`, { cache: "no-store", headers: { Accept: "application/json" } });
          const detailObs = detailRb.ok ? await detailRb.json().catch(() => null) : null;
          let current = detailObs?.measurement_state === "measured" && detailObs?.data?.rule ? detailObs.data.rule : null;
          if (!current || current.enabled !== desiredEnabled) {
            const readback = await fetch(`/api/v1/governance/rules?limit=200&view=summary&search=${encodeURIComponent(rule.id)}`, { cache: "no-store", headers: { Accept: "application/json" } });
            const observed = await readback.json();
            const rows = observed?.data?.rules || observed?.data?.items || [];
            current = (readback.ok && observed.measurement_state === "measured" && Array.isArray(rows))
              ? rows.find((r) => (r.id || r.rule_id) === rule.id)
              : null;
          }
          if (!current || current.enabled !== desiredEnabled) {
            throw new Error("Rule activation readback is unavailable or mismatched.");
          }
          window.__govRulesPageCache?.clear();
          persistMsg = "운영 원장 저장 · 독립 재조회 일치";
        }
        if (epoch !== governanceDataEpoch) return;
        const currentRule = RULES.find((r) => r.id === ruleId);
        if (!currentRule) {
          showRuleToggleToast("변경 대상이 현재 목록에 없습니다. 원장을 새로 조회하세요.", "sre");
          return;
        }
        currentRule.enabled = desiredEnabled;
        currentRule.mode = nextMode;
        normalizeRuleActivation(currentRule);
        currentRule.actAt = "방금 전";
        renderRulesTable();
        const summaryMsg = `${rule.id} → ${desiredEnabled ? "활성화(ON)" : "비활성화(OFF)"} 확인 · ${persistMsg}`;
        showRuleToggleToast(summaryMsg, "live", !desiredEnabled && prevEnabled ? () => toggleRuleActivation(rule.id, true, "비활성화 되돌리기 확인") : null);
        const fb = document.getElementById("inspActFeedback");
        if (fb) { fb.textContent = summaryMsg; fb.hidden = false; }
      } catch (error) {
        console.error("Governance rule activation could not be verified.", error);
        if (epoch !== governanceDataEpoch) return;
        const message = "변경 완료를 확인하지 못했습니다. 현재 화면 상태를 유지합니다. 원장을 새로 조회해 저장 여부를 확인하세요.";
        showRuleToggleToast(message, "sec");
        const fb = document.getElementById("inspActFeedback");
        if (fb) { fb.textContent = message; fb.hidden = false; }
      } finally {
        inFlightRuleToggles.delete(ruleId);
      }
    }

    function safeExternalHttpsUrl(raw) {
      const s = String(raw || "").trim();
      return /^https:\/\/[^\s"'<>]+$/i.test(s) ? s : "";
    }

    function renderObservationEvidenceList(findEl, obsEv, opts) {
      if (!findEl) return false;
      if (!obsEv || typeof obsEv !== "object") return false;
      const tier = String(obsEv.observability_tier || "");
      const agent = hActor(obsEv.observed_by_agent || "fdai.pantheon.huginn");
      const sum = obsEv.summary || {};
      const matched = Array.isArray(obsEv.matched_resources) ? obsEv.matched_resources : [];
      const tierLabelMap = {
        auto_observed: "에이전트 자동 관측 완료",
        partially_observed: "리소스 식별 · 일부 속성 관측 대기",
        unobservable_manual: "자동 관측 불가 · 최소 확인 인터뷰 대상",
        not_in_scope: "구독 내 해당 리소스 없음"
      };
      const tierToneMap = {
        auto_observed: Number(sum.violated_count || 0) > 0 ? "sec" : "live",
        partially_observed: "human",
        unobservable_manual: "human",
        not_in_scope: "neutral"
      };
      const headerLi = mkEl("li", { className: "gov-timeline-item" });
      const headRow = mkEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap" });
      headRow.appendChild(mkEl("strong", null, `${agent} · ${tierLabelMap[tier] || "관측 결과"}`));
      headRow.appendChild(mkStatusInline(tierToneMap[tier] || "neutral", `대상 ${Number(sum.matched_total || matched.length)}개`));
      headerLi.appendChild(headRow);
      const checkedTxt = obsEv.last_checked_at ? `최근 확인 ${hTimestamp(obsEv.last_checked_at)}` : "인벤토리 스냅샷 기준";
      headerLi.appendChild(mkEl(
        "span",
        { className: "cell-muted" },
        [["위반", sum.violated_count], ["준수", sum.compliant_count], ["보류", sum.abstained_count]]
          .filter(([, n]) => n !== undefined && n !== null)
          .map(([label, n]) => `${label} ${Number(n)}건`)
          .concat(checkedTxt)
          .join(" · ")
      ));
      const scopeReason = String(obsEv.scope_reason_ko || "").trim();
      if (scopeReason) {
        headerLi.appendChild(mkEl(
          "span",
          { className: "cell-muted", style: "display:block;margin-top:4px;color:var(--cs-text)" },
          scopeReason
        ));
      }
      if (opts && opts.ruleId && isGovernanceLiveMode()) {
        const verifyBtn = mkEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          style: "margin-top:6px;align-self:flex-start"
        }, "에이전트 재확인 요청");
        const verifyFb = mkEl("span", { className: "cell-muted", style: "font-size:12px;margin-top:4px", hidden: true });
        verifyBtn.addEventListener("click", async () => {
          verifyBtn.disabled = true;
          verifyFb.hidden = false;
          verifyFb.textContent = "에이전트 관측 재확인 요청을 기록하는 중...";
          try {
            const headers = { "Idempotency-Key": `gov-rule-verify-${Date.now()}` };
            if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
              Object.assign(headers, window.fdaiV1Live.getAuthHeaders() || {});
            }
            const resp = await fetch(`/api/v1/governance/rules/${encodeURIComponent(opts.ruleId)}/request-verify`, {
              method: "POST",
              credentials: "same-origin",
              headers
            });
            const body = await resp.json().catch(() => ({}));
            if (resp.status === 401) {
              verifyFb.textContent = "인증이 필요합니다. 운영자 토큰 또는 로그인 세션을 확인하세요.";
            } else if (resp.ok && body.persisted) {
              verifyFb.textContent = `${hActor(body.data?.request?.assigned_agent || obsEv.observed_by_agent)} 관측 재확인 큐에 등록되었습니다 (조회 전용).`;
            } else {
              verifyFb.textContent = String(body?.error?.message || "에이전트 재확인 요청 기록에 실패했습니다.");
            }
          } catch (_err) {
            verifyFb.textContent = "네트워크 오류로 재확인 요청을 보내지 못했습니다.";
          } finally {
            verifyBtn.disabled = false;
          }
        });
        headerLi.appendChild(verifyBtn);
        headerLi.appendChild(verifyFb);
      }
      findEl.appendChild(headerLi);

      if (matched.length) {
        const verdictLabel = {
          violated: ["sec", "위반"],
          compliant: ["live", "준수"],
          abstained: ["sre", "보류"],
          observed: ["neutral", "관측됨"],
          candidate: ["human", "확인 후보"]
        };
        matched.forEach((m) => {
          const li = mkEl("li", { className: "gov-timeline-item" });
          const top = mkEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap" });
          const link = mkEl("a", {
            href: m.ontology_link || `/governance/ontology?item=${encodeURIComponent(m.resource_id || "")}`,
            className: "gov-source-link",
            style: "font-weight:600;font-size:12.5px"
          }, String(m.name || m.resource_id || "-"));
          top.appendChild(link);
          const vMeta = verdictLabel[m.verdict] || ["neutral", String(m.verdict || "관측")];
          top.appendChild(mkStatusInline(vMeta[0], vMeta[1]));
          li.appendChild(top);
          const sameName = String(m.resource_group || "").toLowerCase() === String(m.name || "").toLowerCase();
          // The badge already says the verdict.
          const reason = /^에이전트 실측 (기준 준수|위반 감지)$/.test(String(m.reason_ko || "").trim()) ? "" : m.reason_ko;
          const metaParts = [hResourceType(m.resource_type || ""), sameName ? "" : m.resource_group || "", reason || ""].filter(Boolean);
          li.appendChild(mkEl("span", { className: "cell-muted" }, metaParts.join(" · ")));
          findEl.appendChild(li);
        });
        if (obsEv.truncated) {
          const moreLi = mkEl("li", { className: "gov-timeline-item" });
          moreLi.appendChild(mkEl("span", { className: "cell-muted" }, `외 추가 관련 리소스 ${Math.max(0, Number(sum.matched_total || 0) - matched.length)}개는 온톨로지 그래프에서 전체 확인할 수 있습니다.`));
          findEl.appendChild(moreLi);
        }
      } else if (tier === "not_in_scope") {
        const li = mkEl("li", { className: "gov-timeline-item" });
        li.appendChild(mkEl("strong", null, "구독 인벤토리 매칭 리소스 0개"));
        li.appendChild(mkEl("span", { className: "cell-muted" }, "현재 연결된 구독에 해당 리소스 유형이 없어 별도 조치·인터뷰가 필요하지 않습니다."));
        findEl.appendChild(li);
      }
      return true;
    }

    /* <fdai-inspector-rule> */
    // The rule the detail pane shows, or "" while it shows a CVE, control or policy document.
    let inspectorRuleId = "";
    function setInspectorRule(id) {
      inspectorRuleId = id || "";
      ["inspRuleCopyJsonBtn", "inspRuleChecklistBtn"].forEach((btnId) => {
        const btn = document.getElementById(btnId);
        if (btn) btn.hidden = !inspectorRuleId;
      });
    }
    /* </fdai-inspector-rule> */

    // Action IDs inside a sentence become the action's name; the ID stays in the tracking section.
    function govNamedRemediations(text) {
      const src = String(text || "");
      if (!isGovEnglishLocale()) {
        return src.replace(/remediate\.[a-z0-9-]+/g, (id) => `'${hRemediation(id).replace(/ 조치$/, "")}'`);
      }
      return src.replace(/`?(remediate\.[a-z0-9-]+)`?/g, (whole, id) => {
        const name = window.fdaiV1I18n?.translate?.(hRemediation(id)) || "";
        return !name || /[가-힣]/.test(name) || name === id ? whole : `'${name}'`;
      });
    }

    // A Korean catalog sentence on the English screen: the catalog's English, a translation, or `fallback`.
    // The catalog ends some sentences with an evaluation snapshot of raw resource paths. The results card
    // already lists those resources by name, so the snapshot is left out.
    function govRuleTextFor(ko, fallback, catalogEn) {
      const plain = (raw) => String(raw || "").replace(/\s*\[(?:실제 운영 평가 현황|Live evaluation):[\s\S]*$/, "");
      const src = plain(ko);
      if (!isGovEnglishLocale()) return src;
      if (catalogEn) return plain(catalogEn);
      if (!/[가-힣]/.test(src)) return src;
      const en = window.fdaiV1I18n?.translate?.(src) || src;
      return /[가-힣]/.test(en) ? fallback : src;
    }

    // What the agents measured, as one sentence. Empty when nothing was judged.
    function govObservedResultKo(ev) {
      const sum = ev?.summary || {};
      const bad = Number(sum.violated_count || 0);
      const ok = Number(sum.compliant_count || 0);
      if (bad > 0) return `지금 리소스 ${bad}개가 이 기준을 어기고 있습니다.`;
      if (ok > 0) return `확인한 리소스 ${ok}개가 모두 이 기준을 지킵니다.`;
      if (ev?.observability_tier === "unobservable_manual") return "자동으로 확인할 수 없어 담당자 확인이 필요합니다.";
      if (ev?.observability_tier === "not_in_scope") return "연결된 구독에 해당하는 리소스가 없습니다.";
      return "";
    }

    // The drawer is named after the item it shows; `result` is what the last evaluation found.
    function setRuleDrawerHead(title, result) {
      const aside = document.getElementById("govRuleInspector");
      if (aside && title) aside.setAttribute("aria-label", title);
      setGovInspectorTitle(aside, title);
      const el = document.getElementById("inspRuleResult");
      if (el) {
        el.textContent = result || "";
        el.hidden = !result;
      }
    }

    function renderInspectorRule(rule) {
      if (!rule) return;
      selectedRuleId = rule.id;
      setInspectorRule(rule.id);
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const setRich = (id, text) => {
        const el = document.getElementById(id);
        if (!el) return;
        const val = String(text ?? "");
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(el, val);
        } else {
          el.textContent = val;
        }
      };
      set("inspRuleId", rule.id);
      const isEn = isGovEnglishLocale();
      const primaryTitle = isEn ? (rule.titleEn || rule.title || rule.id) : (rule.titleKo || rule.title || rule.id);
      set("inspRuleTitle", primaryTitle);
      const ruleBo = rule.baselineOutcomes;
      setRuleDrawerHead(primaryTitle, ruleBo?.evaluated
        ? (ruleBo.violated > 0
          ? `지금 리소스 ${ruleBo.violated}개가 이 규칙을 어기고 있습니다.`
          : (ruleBo.compliant > 0 ? "마지막 평가에서 어긴 리소스가 없었습니다." : "판단할 근거가 부족해 평가를 보류했습니다."))
        : (govObservedResultKo(rule.observationEvidence) || "아직 평가 결과가 없습니다."));
      const enEl = document.getElementById("inspRuleTitleEn");
      if (enEl) {
        const rawEn = String(rule.titleEn || "").trim();
        if (!isEn && rawEn && rawEn !== primaryTitle && rawEn !== rule.id) {
          enEl.textContent = rawEn;
          enEl.hidden = false;
        } else {
          enEl.textContent = "";
          enEl.hidden = true;
        }
      }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", rule.id);
      const badgesEl = document.getElementById("inspRuleBadges");
      if (badgesEl) {
        clearEl(badgesEl);
        if (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor") {
          badgesEl.appendChild(mkStatusInline("sec", "절대 잠금 (비활성화·예외 불가)"));
        } else if (rule.source === "Subscription Shield" && rule.exemptionAllowed) {
          badgesEl.appendChild(mkStatusInline("live", "필수 활성 (기한부 담당자 승인 예외 허용)"));
        } else {
          badgesEl.appendChild(mkStatusInline(rule.enabled ? "live" : "neutral", rule.enabled ? (rule.mandatoryActive ? "필수 활성 (ON)" : "활성 (ON)") : (rule.evaluatorAvailable === false ? "FDAI 평가기 없음" : "비활성 (OFF)")));
        }
        badgesEl.appendChild(mkStatusInline(toneForMode(rule.mode), hMode(rule.mode)));
        badgesEl.appendChild(mkStatusInline(toneForSev(rule.severity), rule.severity));
        badgesEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `${rule.category} · ${rule.source === "Subscription Shield" ? "구독 보안 가드" : rule.source}`));
      }
      setRich("inspRuleSummary", govRuleTextFor(rule.descriptionKo || rule.summary, rule.descriptionEn || rule.descriptionKo));
      const resKoLabel = hResourceType(rule.resLabel);
      // The category is in the badge line above and the resource type in the next row.
      set("inspRuleObjType", resKoLabel);
      const objTypeRow = document.getElementById("inspRuleObjTypeRow");
      if (objTypeRow) objTypeRow.hidden = true;
      const resEl = document.getElementById("inspRuleResource");
      if (resEl) {
        clearEl(resEl);
        resEl.appendChild(mkEl("img", { src: safeAssetPath(rule.icon), width: "16", height: "16", alt: "" }));
        resEl.appendChild(document.createTextNode(resKoLabel));
      }
      set("inspRuleBeforeAfter", hRemediation(rule.remediationAction || rule.beforeAfter));
      const inspCard1 = document.getElementById("inspRuleSummary")?.closest(".insp-card");
      renderInspectorTechDetails(inspCard1, [
        ["규칙 ID", rule.id],
        ["원본 ObjectType", rule.objType],
        ["원본 리소스 유형", rule.resLabel],
        ["원본 교정 액션", rule.remediationAction || ""],
        ["교정 템플릿 참조", rule.remediationTemplateRef || ""],
        ["평가 속성", rule.evaluatedProperties || ""],
        ["관련 신호", rule.triggerSignals || ""],
        ["원본 변경 주체", rule.actActors || ""]
      ], "inspRuleTechDetails");
      // An open drawer sits under <body>, outside the panel.
      const rulePanel = document.getElementById("govRuleInspector");
      const ruleOntoLink = rulePanel?.querySelector('a[href*="/governance/ontology"]');
      if (ruleOntoLink) ruleOntoLink.setAttribute("href", selBuildUrl("ontology", rule.resLabel || rule.id));
      const ruleBlastLink = rulePanel?.querySelector('a[href*="/governance/blast-radius"]');
      if (ruleBlastLink) ruleBlastLink.setAttribute("href", selBuildUrl("blast-radius", rule.resLabel || rule.id));

      const srcRow = document.getElementById("inspRuleSourceRow");
      const srcLink = document.getElementById("inspRuleSourceLink");
      const safeUrl = safeExternalHttpsUrl(rule.sourceUrl);
      if (srcRow && srcLink) {
        srcRow.hidden = !safeUrl;
        if (safeUrl) srcLink.setAttribute("href", safeUrl);
      }

      const guideCard = document.getElementById("inspRuleGuidanceCard");
      const benCard = document.getElementById("inspRuleBenefitCard");
      if (guideCard) guideCard.hidden = false;
      if (benCard) benCard.hidden = false;
      const activationTitle = document.querySelector("#inspActivationBlock > .insp-title");
      if (activationTitle) activationTitle.textContent = "규칙 켜기 · 끄기";
      set("inspRuleGuidanceTitle", "위반 조건과 권장 설정");
      set("inspRuleCurrentStateLabel", "위반으로 보는 조건");
      set("inspRuleRecommendedLabel", "권장 설정");

      const bo = rule.baselineOutcomes || null;
      const baseBadge = document.getElementById("inspRuleBaselineBadge");
      if (baseBadge) {
        let tone = "neutral";
        let label = "기준선 미평가";
        if (bo && bo.evaluated) {
          if (bo.violated > 0) {
            tone = "sec";
            label = `운영 위반 ${bo.violated}건 · 준수 ${bo.compliant}건`;
          } else if (bo.compliant > 0) {
            tone = "live";
            label = `운영 준수 ${bo.compliant}건 · 위반 0건`;
          } else {
            tone = "sre";
            label = `운영 보류 ${bo.abstained}건`;
          }
        }
        baseBadge.title = bo?.not_evaluated_reason_ko || "";
        baseBadge.className = `cs-badge tone-${tone}`;
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        baseBadge.replaceChildren(dot, document.createTextNode(label));
      }
      const notEvaluated = bo && !bo.evaluated && bo.not_evaluated_reason_ko ? `미평가: ${bo.not_evaluated_reason_ko}` : "";
      setRich("inspRuleCurrentState", govRuleTextFor(
        notEvaluated || rule.currentStateKo || `${rule.resLabel} 리소스가 '${rule.titleKo || rule.title}' 기준을 충족하지 못할 때 위반으로 탐지됩니다.`,
        notEvaluated ? "FDAI does not evaluate this rule yet." : `A resource counts as a violation when it does not meet '${rule.titleEn || rule.id}'.`,
        notEvaluated ? "" : rule.currentStateEn
      ));
      setRich("inspRuleRecommended", govRuleTextFor(
        govNamedRemediations(rule.recommendedConfigKo || rule.beforeAfter),
        `${hRemediation(rule.remediationAction || rule.beforeAfter)}`,
        govNamedRemediations(rule.recommendedConfigEn)
      ));
      const remRefEl = document.getElementById("inspRuleRemediationRef");
      if (remRefEl) {
        remRefEl.textContent = "";
        remRefEl.hidden = true;
      }
      const verifyDefault = "다음 인벤토리 스냅샷 재평가에서 준수(Compliant) 전환 여부를 확인합니다.";
      const benefitText = govRuleTextFor(rule.benefitKo, "", rule.benefitEn);
      setRich("inspRuleBenefit", benefitText);
      const benefitBox = document.getElementById("inspRuleBenefit")?.closest(".gov-guide-box");
      if (benefitBox) benefitBox.hidden = !benefitText;
      setRich("inspRuleVerify", govRuleTextFor(rule.verifyKo || verifyDefault, verifyDefault, rule.verifyEn));
      const evalEl = document.getElementById("inspRuleEvalProps");
      if (evalEl) {
        evalEl.textContent = "";
        evalEl.hidden = true;
      }

      const codeCard = document.getElementById("inspRuleCondition")?.closest(".insp-card");
      if (codeCard) codeCard.hidden = false;
      set("inspCodeTitle", "평가 조건 원문");
      renderGovCodeHost("inspRuleCondition", rule.condition || "# 정의된 평가 조건 없음", "auto", "규칙 기반 평가 조건");

      const actBlock = document.getElementById("inspActivationBlock");
      if (actBlock) actBlock.hidden = false;
      const ivCard = document.getElementById("inspAssessmentInterviewCard");
      if (ivCard) ivCard.hidden = true;
      set("inspActState", rule.actState);
      // An always-on rule says so once, in the state row.
      const policyRow = document.getElementById("inspActPolicyRow");
      if (policyRow) policyRow.hidden = Boolean(rule.mandatoryActive);
      set("inspActPolicy", rule.mandatoryActive ? "필수 활성화 (긴급·높음: 비활성화 불가)" : "선택 관리 (보통·낮음: 관리자 ON/OFF 전환 가능)");
      const actorRaw = String(rule.actActors || "").trim();
      const actorDisplay = ["mandatory-policy", "subscription-security-policy"].includes(actorRaw)
        ? "필수 보호 정책 자동 적용"
        : (actorRaw === "catalog-projection" || actorRaw === "system-policy" ? "기본 운영 정책" : actorRaw);
      set("inspActActors", actorDisplay);
      set("inspActAt", rule.actAt);

      if (isGovernanceLiveMode() && rule.detailLoaded === false && typeof fetchLazyRuleDetail === "function") {
        fetchLazyRuleDetail(rule);
      }

      const quickBtn = document.getElementById("inspQuickToggleBtn");
      const quickHint = document.getElementById("inspQuickToggleHint");
      if (quickBtn) {
        if (rule.origin === "candidate" || String(rule.id || "").startsWith("rc-")) {
          quickBtn.disabled = false;
          quickBtn.setAttribute("data-action-id", "govCandidatePromoteBtn");
          quickBtn.textContent = "실제 적용 심사 열기 (담당자 승인 필요)";
          quickBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
        } else if (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor") {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "항상 켜짐 (끌 수 없음)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.evaluatorAvailable === false) {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "켤 수 없음 (FDAI 평가기 없음)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.mandatoryActive) {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "필수 활성 잠금 (기한부 담당자 승인 예외만 허용)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.enabled) {
          quickBtn.disabled = false;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "규칙 끄기";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else {
          quickBtn.disabled = false;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "규칙 켜기";
          quickBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
        }
      }
      if (quickHint) {
        quickHint.textContent = rule.mandatoryActive || rule.evaluatorAvailable === false ? "" : "영향 검토 → 별도 확인 → 저장 상태 재조회";
      }

      const histEl = document.getElementById("inspActHistory");
      if (histEl) {
        clearEl(histEl);
        (rule.history || []).forEach((h) => {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, String(h.title || "")));
          li.appendChild(mkEl("span", { className: "cell-muted" }, String(h.meta || "")));
          histEl.appendChild(li);
        });
      }
      const fb = document.getElementById("inspActFeedback");
      if (fb) fb.hidden = true;

      set("inspCiteTitle", "평가 결과와 해당 리소스");
      const citeEl = document.getElementById("inspRuleCitations");
      if (citeEl) {
        clearEl(citeEl);
        if (rule.citations && rule.citations.length) {
          rule.citations.forEach((c) => {
            citeEl.appendChild(mkEl("button", { type: "button", className: "gov-chip-btn", "data-jump-fw": String(c.fw || "") }, String(c.id || "")));
          });
        }
        citeEl.hidden = !citeEl.childElementCount;
      }

      const findEl = document.getElementById("inspRuleFindings");
      if (findEl) {
        clearEl(findEl);
        if (rule.findings && rule.findings.length) {
          rule.findings.forEach((f) => {
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, String(f.res || "")));
            li.appendChild(mkEl("span", { className: "cell-muted" }, String(f.meta || "")));
            findEl.appendChild(li);
          });
        } else if (rule.observationEvidence && renderObservationEvidenceList(findEl, rule.observationEvidence, { ruleId: rule.id })) {
          // Rendered real agent observation & matched ontology resources
        } else if (bo && bo.evaluated) {
          const li0 = mkEl("li", { className: "gov-timeline-item" });
          li0.appendChild(mkEl("strong", null, `운영 기준선 평가 집계 (${bo.total_evaluated}건)`));
          li0.appendChild(mkEl("span", { className: "cell-muted" }, `위반 ${bo.violated}건 · 준수 ${bo.compliant}건 · 보류 ${bo.abstained}건`));
          findEl.appendChild(li0);
          const samples = Array.isArray(bo.sample_violated_resources) ? bo.sample_violated_resources : [];
          samples.forEach((s) => {
            const resRef = String(s || "").trim();
            if (!resRef) return;
            const li = mkEl("li", { className: "gov-timeline-item" });
            const link = mkEl("a", {
              href: `/governance/ontology?item=${encodeURIComponent(resRef)}&tab=instances`,
              className: "insp-action-item",
              style: "padding:4px 8px;min-height:28px"
            });
            link.appendChild(mkEl("span", { style: "min-width:0;overflow-wrap:anywhere" }, shortRefName(resRef)));
            link.appendChild(mkEl("span", { className: "cell-muted", style: "flex:0 0 auto;font-size:12px" }, "위반 · 열기"));
            li.appendChild(link);
            findEl.appendChild(li);
          });
        } else {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "기준선 평가 결과 대기 중"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "다음 인벤토리 수집 주기에서 규칙 기반 평가가 수행됩니다."));
          findEl.appendChild(li);
        }
      }
    }

    function renderInspectorControl(fwKey, ctrl) {
      setInspectorRule("");
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const isEn = isGovEnglishLocale();
      const dispTitle = isEn ? (ctrl.titleEn || ctrl.title || ctrl.id) : (ctrl.titleKo || ctrl.title || ctrl.id);
      const dispDomain = isEn ? (ctrl.domainEn || ctrl.domain || "General") : (ctrl.domainKo || ctrl.domain || "일반 기준");
      const dispGuidance = isEn ? (ctrl.guidanceEn || ctrl.guidance || "") : (ctrl.guidanceKo || ctrl.guidance || "");
      set("inspRuleId", ctrl.id);
      set("inspRuleTitle", dispTitle);
      setRuleDrawerHead(dispTitle, govObservedResultKo(ctrl.observationEvidence) || "아직 평가 결과가 없습니다.");
      const enEl = document.getElementById("inspRuleTitleEn");
      if (enEl) {
        enEl.textContent = "";
        enEl.hidden = true;
      }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", ctrl.id);
      const badgesEl = document.getElementById("inspRuleBadges");
      if (badgesEl) {
        clearEl(badgesEl);
        badgesEl.appendChild(mkStatusInline(ctrl.tone || "neutral", ctrl.status));
        badgesEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `${dispDomain} · ${ctrl.cov}`));
      }
      set("inspRuleSummary", dispGuidance);
      set("inspRuleObjType", "프레임워크 통제 기준 · " + fwKey.replace("fw-", "").toUpperCase());
      const ctrlTypeRow = document.getElementById("inspRuleObjTypeRow");
      if (ctrlTypeRow) ctrlTypeRow.hidden = false;
      const cveDet = ctrl.cveDetail || null;
      const obsMatched = Array.isArray(ctrl.observationEvidence?.matched_resources)
        ? ctrl.observationEvidence.matched_resources
        : [];
      const obsMatchedTotal = Number(ctrl.observationEvidence?.summary?.matched_total || obsMatched.length || 0);
      const resEl = document.getElementById("inspRuleResource");
      if (resEl) {
        if (cveDet) {
          const prodName = String(cveDet.primary_product_name || dispDomain);
          resEl.textContent = cveDet.runtime_detected
            ? (isEn ? `${prodName} · Runtime scanner detected` : `${prodName} · 런타임 스캐너 실측 탐지`)
            : (obsMatchedTotal > 0
              ? (isEn ? `${prodName} · ${obsMatchedTotal} ontology candidates` : `${prodName} · 구독 온톨로지 후보 ${obsMatchedTotal}개`)
              : (ctrl.assessmentState === "not_in_scope"
                ? (isEn ? `${prodName} · 0 matching resources in subscription` : `${prodName} · 구독 내 해당 리소스 0개`)
                : (isEn ? `${prodName} · No auto-mapped resources` : `${prodName} · 자동 매핑 리소스 없음`)));
        } else {
          resEl.textContent = obsMatchedTotal > 0
            ? (isEn ? `${dispDomain} · ${obsMatchedTotal} observed resources` : `${dispDomain} · 관측 리소스 ${obsMatchedTotal}개`)
            : (isEn ? `All resources in ${dispDomain}` : `${dispDomain} 영역 전체 리소스`);
        }
      }
      if (cveDet) {
        const cvssVal = Number(cveDet.cvss_base_score || 0);
        const cvssTxt = cvssVal > 0 ? `CVSS ${cvssVal.toFixed(1)}` : (isEn ? "CVSS N/A" : "CVSS 미기재");
        const slaTxt = isEn
          ? String(cveDet.kev_sla_tier || "standard").replace(/_/g, " ")
          : String(cveDet.kev_sla_ko || "표준 조치");
        const sampleNames = obsMatched.slice(0, 3).map((r) => String(r.name || r.resource_id || "")).filter(Boolean);
        const sampleLabel = cveDet.runtime_detected
          ? (isEn ? "Target" : "탐지 대상")
          : (isEn ? "Candidates" : "후보");
        set(
          "inspRuleBeforeAfter",
          sampleNames.length
            ? `${cvssTxt} · ${slaTxt} · ${sampleLabel}: ${sampleNames.join(", ")}`
            : `${cvssTxt} · ${slaTxt}`
        );
      } else {
        set("inspRuleBeforeAfter", ctrl.citing.length
          ? (isEn ? `Check the ${ctrl.citing.length} linked rule${ctrl.citing.length === 1 ? "" : "s"} below` : `아래 연결된 탐지 규칙 ${ctrl.citing.length}건 확인`)
          : (isEn ? "See the official document for the fix" : "공식 문서에서 조치 방법 확인"));
      }
      const srcRow = document.getElementById("inspRuleSourceRow");
      const srcLink = document.getElementById("inspRuleSourceLink");
      const safeUrl = safeExternalHttpsUrl(ctrl.sourceUrl);
      const rawOps = cveDet && typeof cveDet.operations_link === "string" ? cveDet.operations_link : "";
      const safeOpsLink = rawOps.length > 1 && rawOps.charAt(0) === "/" && !/^\/[\t\r\n]*[\\/]/.test(rawOps) ? rawOps : "";
      const targetHref = safeUrl || (cveDet?.runtime_detected ? safeOpsLink : "");
      if (srcRow && srcLink) {
        srcRow.hidden = !targetHref;
        if (targetHref) {
          srcLink.setAttribute("href", targetHref);
          if (!safeUrl && safeOpsLink) {
            srcLink.removeAttribute("target");
          } else {
            srcLink.setAttribute("target", "_blank");
          }
        }
      }
      renderInspectorTechDetails(document.getElementById("inspRuleSummary")?.closest(".insp-card"), [
        ["기준 ID", ctrl.id],
        ["연결된 규칙 ID", (ctrl.citing || []).join(", ")]
      ], "inspRuleTechDetails");
      // The status is in the badge and the guidance is the summary, so this card has nothing to add.
      const guideCard = document.getElementById("inspRuleGuidanceCard");
      const benCard = document.getElementById("inspRuleBenefitCard");
      if (guideCard) guideCard.hidden = true;
      if (benCard) benCard.hidden = true;
      const codeCard = document.getElementById("inspRuleCondition")?.closest(".insp-card");
      if (codeCard) codeCard.hidden = true;

      const actBlock = document.getElementById("inspActivationBlock");
      if (actBlock) actBlock.hidden = true;

      const ivCard = document.getElementById("inspAssessmentInterviewCard");
      if (ivCard) {
        const ivReq = ctrl.interviewRequest || null;
        const effectiveChoices = (Array.isArray(ctrl.choices) && ctrl.choices.length)
          ? ctrl.choices
          : (Array.isArray(ivReq?.choices) ? ivReq.choices : []);
        const showInterview = Boolean((ctrl.isCsaAssessment || ivReq || ctrl.interview) && effectiveChoices.length);
        ivCard.hidden = !showInterview;
        const ivTitle = ivCard.querySelector(".insp-title");
        if (ivTitle) ivTitle.textContent = "담당자 확인이 필요한 항목";
        if (showInterview) {
          const ivBadge = document.getElementById("inspInterviewStatusBadge");
          const ivGuide = document.getElementById("inspInterviewGuide");
          const ivChoicesEl = document.getElementById("inspInterviewChoices");
          const ivNote = document.getElementById("inspInterviewNote");
          const ivSaveBtn = document.getElementById("inspInterviewSaveBtn");
          const ivAskBtn = document.getElementById("inspInterviewAskAgentBtn");
          const ivFb = document.getElementById("inspInterviewFeedback");
          const savedChoices = new Set(Array.isArray(ctrl.interview?.selected_choices) ? ctrl.interview.selected_choices : []);
          setBadgeEl(
            ivBadge,
            ctrl.interview ? "live" : (ctrl.assessmentState === "auto_violated" ? "sec" : "human"),
            ctrl.interview ? "인터뷰 응답 저장됨" : "최소 확인 인터뷰 요청",
            true
          );
          if (ivGuide) {
            const reasonPrefix = ivReq?.reason_unobservable_ko ? `${ivReq.reason_unobservable_ko} ` : "";
            ivGuide.textContent = `${reasonPrefix}${dispGuidance || "관측 불가 항목을 확인해 선택하세요."} (담당: ${ctrl.ownerSlot || "governance-owner"} · 주기 ${ctrl.cadenceDays || 90}일)`;
          }
          if (ivChoicesEl) {
            clearEl(ivChoicesEl);
            const inputType = ctrl.questionType === "singleSelect" ? "radio" : "checkbox";
            const groupName = `csa_iv_${ctrl.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
            effectiveChoices.forEach((ch) => {
              const lbl = mkEl("label", {
                style: "display:flex;align-items:flex-start;gap:8px;padding:6px 8px;border:1px solid var(--cs-hairline);border-radius:3px;background:var(--cs-bg);font-size:12.5px;line-height:1.45;cursor:pointer"
              });
              const choiceLabel = isEn ? (ch.title_en || ch.title_ko || ch.code) : (ch.title_ko || ch.title_en || ch.code);
              const inp = mkEl("input", {
                type: inputType,
                name: groupName,
                value: String(ch.code || ""),
                "aria-label": String(choiceLabel || ch.code || ""),
                style: "margin-top:3px;flex:0 0 auto"
              });
              if (savedChoices.has(String(ch.code || ""))) inp.checked = true;
              lbl.appendChild(inp);
              lbl.appendChild(mkEl("span", null, choiceLabel));
              ivChoicesEl.appendChild(lbl);
            });
          }
          if (ivNote) ivNote.value = String(ctrl.interview?.note || "");
          if (ivFb) { ivFb.hidden = true; ivFb.textContent = ""; }
          if (ivSaveBtn) {
            if (ivSaveBtn.__fdaiClickHandler) ivSaveBtn.removeEventListener("click", ivSaveBtn.__fdaiClickHandler);
            ivSaveBtn.__fdaiClickHandler = async () => {
              const selected = [];
              ivChoicesEl?.querySelectorAll("input:checked").forEach((el) => {
                if (el.value) selected.push(el.value);
              });
              const noteVal = (ivNote?.value || "").trim();
              if (!selected.length && !noteVal) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "최소 1개 선택지를 체크하거나 인터뷰 메모를 입력해 주세요.";
                  ivFb.hidden = false;
                }
                return;
              }
              ivSaveBtn.disabled = true;
              try {
                const idemKey = `gov-iv-${String(ctrl.assessmentKey || fwKey).replace(/[^a-zA-Z0-9_-]/g, "")}-${String(ctrl.id || "").replace(/[^a-zA-Z0-9:_-]/g, "")}-${Date.now()}`;
                const headers = {
                  "Content-Type": "application/json",
                  "Idempotency-Key": idemKey
                };
                if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
                  Object.assign(headers, window.fdaiV1Live.getAuthHeaders() || {});
                }
                const resp = await fetch("/api/v1/governance/assessments/interviews", {
                  method: "POST",
                  credentials: "same-origin",
                  headers,
                  body: JSON.stringify({
                    assessment_key: ctrl.assessmentKey || fwKey.replace(/^fw-/, ""),
                    control_id: ctrl.id,
                    selected_choices: selected,
                    note: noteVal,
                    responder: "console-operator"
                  })
                });
                const body = await resp.json().catch(() => ({}));
                if (resp.ok && body.persisted) {
                  ctrl.interview = body.data?.response || { selected_choices: selected, note: noteVal };
                  if (ctrl.interviewRequest) ctrl.interviewRequest.status = "answered";
                  const isActiveRuntimeViolation =
                    ctrl.assessmentState === "auto_violated"
                    || Number(ctrl.autoPrefill?.violated || 0) > 0;
                  if (isActiveRuntimeViolation) {
                    ctrl.assessmentState = "auto_violated";
                    ctrl.tone = "sec";
                  } else {
                    ctrl.assessmentState = "operator_interviewed";
                    if (selected.includes("patched_verified")) {
                      ctrl.status = "인터뷰 응답 완료";
                      ctrl.tone = "live";
                    } else if (selected.includes("not_affected_component")) {
                      ctrl.status = "비영향 확인 (인터뷰)";
                      ctrl.tone = "neutral";
                      ctrl.inScope = false;
                    } else if (selected.includes("mitigation_applied")) {
                      ctrl.status = "완화 적용 확인 (인터뷰)";
                      ctrl.tone = "live";
                    } else if (selected.includes("remediation_scheduled")) {
                      ctrl.status = "패치 일정 수립 (인터뷰)";
                      ctrl.tone = "sre";
                    } else {
                      ctrl.status = "인터뷰 응답 완료";
                      ctrl.tone = "live";
                    }
                  }
                  setBadgeEl(ivBadge, "live", "인터뷰 응답 저장됨", true);
                  if (ivFb) {
                    ivFb.style.color = "var(--sig-live-text)";
                    ivFb.textContent = `운영 이력에 저장되었습니다 (선택 ${selected.length}건 · 실행 권한 부여 없음).`;
                    ivFb.hidden = false;
                  }
                  if (typeof renderFrameworkMatrix === "function") renderFrameworkMatrix(fwKey);
                } else {
                  if (ivFb) {
                    ivFb.style.color = "var(--sig-sec-text)";
                    ivFb.textContent = body?.error?.message || "인터뷰 응답을 저장하지 못했습니다.";
                    ivFb.hidden = false;
                  }
                }
              } catch (_err) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "네트워크 오류로 저장하지 못했습니다.";
                  ivFb.hidden = false;
                }
              } finally {
                ivSaveBtn.disabled = false;
              }
            };
            ivSaveBtn.addEventListener("click", ivSaveBtn.__fdaiClickHandler);
          }
          if (ivAskBtn) {
            if (ivAskBtn.__fdaiClickHandler) ivAskBtn.removeEventListener("click", ivAskBtn.__fdaiClickHandler);
            ivAskBtn.__fdaiClickHandler = () => {
              const optLines = effectiveChoices.map((ch, idx) => `${idx + 1}. [${ch.code}] ${ch.title_ko || ch.title_en}`);
              const prompt = [
                `[평가 문항 에이전트 인터뷰: ${ctrl.id}]`,
                `평가: ${fwKey.replace(/^fw-/, "").toUpperCase()} / 영역: ${dispDomain}`,
                `질문: ${dispTitle}`,
                `현재 FDAI 상태: ${ctrl.status} (${ctrl.cov})`,
                ``,
                `공식 선택지 (${optLines.length}개):`,
                ...optLines,
                ``,
                `이 문항에서 FDAI가 Azure 인벤토리·규칙으로 이미 확인한 사실과 아직 미식별된 정보를 구분해 설명하고, 제가 어떤 선택지에 해당하는지 판단할 수 있도록 핵심 질문 2~3개를 먼저 물어봐 주세요.`
              ].join("\n");
              if (typeof window.fdaiOpenChatWithPrompt === "function") {
                window.fdaiOpenChatWithPrompt(prompt);
              }
            };
            ivAskBtn.addEventListener("click", ivAskBtn.__fdaiClickHandler);
          }
        }
      }

      set("inspCiteTitle", "연결된 탐지 규칙과 관측 리소스");
      const citeEl = document.getElementById("inspRuleCitations");
      if (citeEl) {
        clearEl(citeEl);
        citeEl.hidden = false;
        if (ctrl.citing && ctrl.citing.length) {
          ctrl.citing.forEach((rid) => {
            citeEl.appendChild(mkEl("button", { type: "button", className: "gov-chip-btn", "data-jump-rule": String(rid) }, String(rid)));
          });
        } else {
          citeEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12.5px" }, govControlLinkNote(ctrl)));
        }
      }
      const findEl = document.getElementById("inspRuleFindings");
      if (findEl) {
        clearEl(findEl);
        if (!ctrl.observationEvidence || !renderObservationEvidenceList(findEl, ctrl.observationEvidence, null)) {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "기준 평가 결과"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, `${ctrl.status} · 미측정 항목은 0으로 대체하지 않습니다.`));
          findEl.appendChild(li);
        }
      }
    }

    function renderRulesTable() {
      const tbody = document.getElementById("govRulesTbody");
      if (!tbody) return;
      updateRuleSummaryBadges();
      const q = (document.getElementById("govRuleSearch")?.value || "").trim().toLowerCase();
      const cat = document.getElementById("govRuleCat")?.value || "all";
      const sev = document.getElementById("govRuleSev")?.value || "all";
      const src = document.getElementById("govRuleSrc")?.value || "all";
      const mode = document.getElementById("govRuleMode")?.value || "all";
      const actState = document.getElementById("govRuleActState")?.value || "all";

      // The server already applied these filters over the full list, on more fields than a row holds.
      const servedFiltered = rulesSourceMode === "live" && rulesLoadedQuery === buildLiveRulesQuery().toString();
      const filtered = RULES.filter((r) => {
        if (rulesSourceMode !== "live" || rulesLoadedRail !== activeRail) {
          if (activeRail === "rules-active" && !r.enabled) return false;
          if (activeRail === "rules-collected" && r.enabled) return false;
        }
        if (activeRail === "rules-subscription-shield" && r.source !== "Subscription Shield" && !String(r.id || "").startsWith("sub-shield.")) return false;
        const shieldFam = activeRail === "rules-subscription-shield" ? String(window.__govShieldFamilyFilter || "all") : "all";
        if (shieldFam !== "all") {
          const ridLow = String(r.id || "").toLowerCase();
          const famPrefixMap = {
            attack_path: ["sub-shield.ap-", "sub-shield.attack-path", "sub-shield.edge-", "sub-shield.lateral-"],
            entra_user_defense: ["sub-shield.entra-", "sub-shield.id-", "sub-shield.iam-"],
            unknown_vuln_invariant: ["sub-shield.uv-", "sub-shield.0day-", "sub-shield.inv-"],
            supply_chain: ["sub-shield.sc-", "sub-shield.supply-"],
            ai_mcp_defense: ["sub-shield.ai-", "sub-shield.mcp-"]
          };
          const prefixes = famPrefixMap[shieldFam] || [];
          const famField = String(r.family || r.subFamily || r.ruleFamily || "").toLowerCase();
          if (famField !== shieldFam && !prefixes.some((p) => ridLow.startsWith(p)) && !ridLow.includes(shieldFam.replace(/_/g, "-"))) {
            return false;
          }
        }
        if (servedFiltered) return true;
        if (cat !== "all" && r.category !== cat) return false;
        if (sev !== "all" && r.severity !== sev) return false;
        if (src !== "all" && r.source !== src) return false;
        if (mode !== "all" && r.mode !== mode) return false;
        if (actState === "enabled" && !r.enabled) return false;
        if (actState === "disabled" && r.enabled) return false;
        if (actState === "mandatory" && !r.mandatoryActive) return false;
        if (actState === "optional|enabled" && (r.mandatoryActive || !r.enabled)) return false;
        if (actState === "optional" && r.mandatoryActive) return false;
        if (actState === "locked_constitutional_floor" && !r.lockedMandatory && r.activationPolicy !== "locked_constitutional_floor") return false;
        if (q && !(r.id + " " + r.title + " " + r.resLabel + " " + hResourceType(r.resLabel) + " " + r.category + " " + r.source).toLowerCase().includes(q)) return false;
        return true;
      });
      if (rulesSourceMode !== "live") {
        const sevRank = { "긴급": 0, "높음": 1, "보통": 2, "낮음": 3 };
        filtered.sort((a, b) => {
          const aTier = a.mandatoryActive ? 0 : (a.enabled ? 1 : 2);
          const bTier = b.mandatoryActive ? 0 : (b.enabled ? 1 : 2);
          if (aTier !== bTier) return aTier - bTier;
          return (sevRank[a.severity] ?? 4) - (sevRank[b.severity] ?? 4);
        });
      }
      if (typeof syncRuleQuickChipsAndFilterBadge === "function") {
        syncRuleQuickChipsAndFilterBadge();
      }
      const sevSelEl = document.getElementById("govRuleSev");
      if (sevSelEl && sevSelEl.options.length >= 5) {
        const useServerSev = rulesSourceMode === "live" && rulesLiveSeverityFacets != null;
        const hasLoadedRules = RULES.length > 0 || rulesSourceMode !== "live";
        if (useServerSev) {
          const c = Number(rulesLiveSeverityFacets.critical || 0);
          const h = Number(rulesLiveSeverityFacets.high || 0);
          const m = Number(rulesLiveSeverityFacets.medium || 0);
          const l = Number(rulesLiveSeverityFacets.low || 0);
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = `긴급 (${c.toLocaleString("ko-KR")})`;
          sevSelEl.options[2].textContent = `높음 (${h.toLocaleString("ko-KR")})`;
          sevSelEl.options[3].textContent = `보통 (${m.toLocaleString("ko-KR")})`;
          sevSelEl.options[4].textContent = `낮음 (${l.toLocaleString("ko-KR")})`;
        } else if (hasLoadedRules) {
          const sevCounts = { "긴급": 0, "높음": 0, "보통": 0, "낮음": 0 };
          RULES.forEach((r) => {
            if (Object.prototype.hasOwnProperty.call(sevCounts, r.severity)) sevCounts[r.severity] += 1;
          });
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = `긴급 (${sevCounts["긴급"]})`;
          sevSelEl.options[2].textContent = `높음 (${sevCounts["높음"]})`;
          sevSelEl.options[3].textContent = `보통 (${sevCounts["보통"]})`;
          sevSelEl.options[4].textContent = `낮음 (${sevCounts["낮음"]})`;
        } else {
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = "긴급";
          sevSelEl.options[2].textContent = "높음";
          sevSelEl.options[3].textContent = "보통";
          sevSelEl.options[4].textContent = "낮음";
        }
      }
      const copyJsonBtn = document.getElementById("inspRuleCopyJsonBtn");
      if (copyJsonBtn && !copyJsonBtn.dataset.govJsonWired) {
        copyJsonBtn.dataset.govJsonWired = "1";
        copyJsonBtn.addEventListener("click", () => {
          const curRule = RULES.find((r) => r.id === inspectorRuleId) || null;
          if (!curRule) return;
          govCopyJsonSafe({
            rule_id: curRule.id,
            title: curRule.title,
            category: curRule.category,
            severity: curRule.severity,
            source: curRule.source,
            resource_type: curRule.resLabel,
            enabled: curRule.enabled,
            mode: curRule.mode,
            mandatory_active: Boolean(curRule.mandatoryActive),
            summary: curRule.summary || ""
          }, "규칙 정책 JSON", copyJsonBtn);
        });
      }
      const ruleChkBtn = document.getElementById("inspRuleChecklistBtn");
      if (ruleChkBtn && !ruleChkBtn.dataset.govChkWired) {
        ruleChkBtn.dataset.govChkWired = "1";
        ruleChkBtn.addEventListener("click", () => {
          const curRule = RULES.find((r) => r.id === inspectorRuleId) || null;
          if (!curRule) return;
          govAddChecklistItem(
            `[규칙 점검] ${curRule.id} · ${curRule.titleKo || curRule.title}`,
            { rule_id: curRule.id, severity: curRule.severity, mode: curRule.mode, findings_24h: curRule.findings24h ?? null },
            ruleChkBtn
          );
        });
      }
      govAttachColumnPicker("tbl-rules", "govRulesColPickerHost", "fdai:gov:cols:rules");
      const rulesJsonlBtn = document.getElementById("govRulesJsonlBtn");
      if (rulesJsonlBtn && !rulesJsonlBtn.dataset.govJsonlWired) {
        rulesJsonlBtn.dataset.govJsonlWired = "1";
        rulesJsonlBtn.addEventListener("click", () => {
          const recs = RULES.map((r) => ({
            rule_id: r.id,
            title: r.titleKo || r.title,
            category: r.category,
            severity: r.severity,
            source: r.source,
            resource_type: r.resLabel,
            enabled: Boolean(r.enabled),
            mode: r.mode,
            mandatory_active: Boolean(r.mandatoryActive),
            findings_24h: r.findings24h ?? null
          }));
          govExportJsonlSafe(recs, "governance-rules.jsonl", rulesJsonlBtn);
        });
      }
      const rulesBriefBtn = document.getElementById("govRulesBriefBtn");
      if (rulesBriefBtn && !rulesBriefBtn.dataset.govBriefWired) {
        rulesBriefBtn.dataset.govBriefWired = "1";
        rulesBriefBtn.addEventListener("click", () => {
          const enabledCnt = RULES.filter((r) => r.enabled).length;
          const activeRate = RULES.length > 0 ? govFormatPercent((enabledCnt / RULES.length) * 100, 1) : "미측정";
          const critCnt = RULES.filter((r) => r.severity === "긴급").length;
          const highCnt = RULES.filter((r) => r.severity === "높음").length;
          const md = [
            `## 운영 규칙 요약 브리핑 (${document.getElementById("govRulesCenterTitle")?.textContent || "전체 규칙"})`,
            `- 로드된 규칙: ${govFormatNumber(RULES.length)}건 (활성 ${govFormatNumber(enabledCnt)}건 · 활성/준수율 ${activeRate})`,
            `- 심각도 분포: 긴급(Critical) ${govFormatNumber(critCnt)}건 · 높음(High) ${govFormatNumber(highCnt)}건`,
            `- 모드 구분: ${rulesSourceMode === "live" ? "Live 실측 원장" : "Sample 표본"}`
          ].join("\n");
          govCopyMarkdownSafe(md, "운영 규칙 요약 브리핑", rulesBriefBtn);
        });
      }

      const totalDisplay = rulesSourceMode === "live"
        ? (rulesLiveTotal != null ? rulesLiveTotal : RULES.length)
        : RULES.length;
      const hasActiveRuleFilters = Boolean(
        q || cat !== "all" || sev !== "all" || src !== "all" || mode !== "all" || actState !== "all"
      );
      const scopeTotalDisplay = rulesSourceMode === "live"
        && (activeRail !== "rules-all" || hasActiveRuleFilters)
        && typeof rulesLiveFilteredTotal === "number"
        ? rulesLiveFilteredTotal
        : totalDisplay;
      const activeRailCount = rulesSourceMode === "live"
        ? (activeRail === "rules-active" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveActive != null ? rulesLiveActive : filtered.length))
        : RULES.filter((r) => r.enabled).length;
      const collectedRailCount = rulesSourceMode === "live"
        ? (activeRail === "rules-collected" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveCollected != null ? rulesLiveCollected : filtered.length))
        : RULES.filter((r) => !r.enabled).length;
      const securityRailCount = rulesSourceMode === "live"
        ? (activeRail === "rules-security" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveSecurity != null ? rulesLiveSecurity : filtered.length))
        : filtered.length;
      const subShieldRailCount = rulesSourceMode === "live"
        ? (rulesLiveSubShield != null ? rulesLiveSubShield : filtered.length)
        : filtered.length;
      const lockedFloorCnt = rulesLiveLockedMandatory != null ? rulesLiveLockedMandatory : (rulesSourceMode === "live" ? null : 44);
      const rulesAllLabel = actState === "mandatory"
        ? `필수 잠금 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
        : actState === "optional|enabled"
          ? `선택 활성 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
          : actState === "disabled"
            ? `비활성 규칙 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
            : actState === "enabled"
              ? `활성화됨 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
              : `전체 규칙 (${Number(totalDisplay).toLocaleString("ko-KR")}건)`;
      const titleMap = {
        "rules-all": rulesSourceMode === "live" && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 전체 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · ${rulesAllLabel}`,
        "rules-active": rulesSourceMode === "live" && rulesLiveEnabledTotal == null && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 활성화됨 (미측정)"
          : `탐지 규칙 카탈로그 · 활성화됨 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`,
        "rules-collected": rulesSourceMode === "live" && rulesLiveDisabledTotal == null && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 비활성 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · 비활성 규칙 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`,
        "rules-security": rulesSourceMode === "live" && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 보안 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · 보안 규칙 (${Number(securityRailCount).toLocaleString("ko-KR")}건)`,
        "rules-subscription-shield": `탐지 규칙 카탈로그 · 구독 보안 가드 (${Number(subShieldRailCount).toLocaleString("ko-KR")}건 · 절대 잠금 ${lockedFloorCnt == null ? "수 미측정" : `${Number(lockedFloorCnt).toLocaleString("ko-KR")}종`})`
      };
      const titleEl = document.getElementById("govRulesCenterTitle");
      if (titleEl && titleMap[activeRail]) titleEl.textContent = titleMap[activeRail];
      const countEl = document.getElementById("govRulesResultCount");
      if (countEl) {
        if (rulesSourceMode === "live" && rulesLiveTotal == null) {
          countEl.textContent = rulesLiveStatusText || "미측정";
        } else {
          countEl.textContent = `표시 ${filtered.length} / ${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건`;
        }
      }

      {
        const chips = [];
        const qVal = (document.getElementById("govRuleSearch")?.value || "").trim();
        const cVal = document.getElementById("govRuleCat")?.value || "all";
        const sVal = document.getElementById("govRuleSev")?.value || "all";
        const rVal = document.getElementById("govRuleSrc")?.value || "all";
        const mVal = document.getElementById("govRuleMode")?.value || "all";
        const aVal = document.getElementById("govRuleActState")?.value || "all";
        const triggerRefetchOrRender = () => {
          syncRulesFacetUrl();
          if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function") {
            fetchLiveRulesPage({ reset: true });
          } else {
            renderRulesTable();
          }
        };
        if (qVal) chips.push({ label: `검색: ${qVal}`, onRemove: () => { const el = document.getElementById("govRuleSearch"); if (el) el.value = ""; triggerRefetchOrRender(); } });
        if (cVal !== "all") chips.push({ label: `분류: ${cVal}`, onRemove: () => { const el = document.getElementById("govRuleCat"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (sVal !== "all") chips.push({ label: `심각도: ${sVal}`, onRemove: () => { const el = document.getElementById("govRuleSev"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (rVal !== "all") chips.push({ label: `출처: ${rVal}`, onRemove: () => { const el = document.getElementById("govRuleSrc"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (mVal !== "all") chips.push({ label: `모드: ${mVal}`, onRemove: () => { const el = document.getElementById("govRuleMode"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (aVal !== "all") {
          const actLabelMap = {
            enabled: "활성화됨 (ON 전체)",
            disabled: "비활성화됨 (OFF)",
            mandatory: "필수 잠금 (긴급·높음)",
            "optional|enabled": "선택 활성 (보통·낮음 ON)",
            optional: "선택 제어 가능 (보통·낮음 전체)",
            locked_constitutional_floor: "절대 잠금 (예외 불가)"
          };
          chips.push({ label: `활성: ${actLabelMap[aVal] || aVal}`, onRemove: () => { const el = document.getElementById("govRuleActState"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        }
        renderActiveFilterBar("govRuleActiveFilters", chips, () => document.getElementById("govRuleReset")?.click());
      }

      if (!filtered.length) {
        clearEl(tbody);
        const tr = mkEl("tr");
        const isUnloaded = rulesSourceMode === "live" && !RULES.length && (rulesLiveTotal == null || !hasActiveRuleFilters);
        const msg = isUnloaded
          ? (rulesLiveStatusText || "수집된 운영 규칙이 없습니다.")
          : "검색 · 필터 조건에 일치하는 탐지 규칙이 없습니다.";
        const resetRules = isUnloaded ? null : () => {
          document.getElementById("govRuleReset")?.click();
          window.fdaiAnnounce?.("규칙 검색 필터가 초기화되었습니다.");
        };
        tr.appendChild(mkFilterEmptyTd(7, msg, resetRules, "필터 초기화"));
        tbody.appendChild(tr);
        if (!RULES.length) {
          clearRuleInspector("선택된 규칙 없음", msg);
        }
        return;
      }
      if (!filtered.some((r) => r.id === selectedRuleId)) selectedRuleId = filtered[0].id;
      clearEl(tbody);
      const frag = document.createDocumentFragment();
      filtered.forEach((r) => {
        const tr = mkEl("tr", {
          className: `gov-rule-row${r.id === selectedRuleId ? " is-selected" : ""}`,
          "data-select-rule": r.id,
          "data-fdai-nav-row": "1",
          "aria-selected": String(r.id === selectedRuleId),
          tabindex: "0"
        });
        const tdTitle = mkEl("td");
        const primaryTitleText = govRuleTextFor(r.titleKo || r.title, r.titleEn || r.titleKo || r.title);
        const titleSpan = mkEl("span", { className: "gov-rule-title" });
        govHighlightInto(titleSpan, primaryTitleText, q);
        tdTitle.appendChild(titleSpan);
        const enHint = String(r.titleEn || "").trim();
        if (enHint && enHint !== primaryTitleText && enHint !== r.id && !primaryTitleText.includes(enHint.slice(0, 24))) {
          const enSpan = mkEl("span", { className: "gov-rule-en-sub" });
          govHighlightInto(enSpan, enHint, q);
          tdTitle.appendChild(enSpan);
        }
        const subId = mkEl("span", { className: "gov-rule-id", title: String(r.id || "") });
        const humanRuleSub = (rawId, rawRes) => {
          const s = String(rawId || "").trim();
          const resCandidate = hResourceType(rawRes || "");
          if (resCandidate && /[\uAC00-\uD7A3]/.test(resCandidate)) {
            return `${resCandidate} 기준`;
          }
          if (!s) return "운영 규칙";
          const parts = s.split(".").filter(Boolean);
          if (parts.length >= 2) {
            const pairHit = hResourceType(`${parts[0]}.${parts[1]}`);
            if (pairHit && /[\uAC00-\uD7A3]/.test(pairHit)) return `${pairHit} 기준`;
            const part1Hit = hResourceType(parts[1]);
            if (part1Hit && /[\uAC00-\uD7A3]/.test(part1Hit)) return `${part1Hit} 기준`;
          }
          if (s.includes("snapshot")) return "디스크 스냅샷 정책";
          if (s.includes("policy")) return "필수 정책 기준";
          const fallbackHit = hResourceType(s);
          if (fallbackHit && /[\uAC00-\uD7A3]/.test(fallbackHit)) return `${fallbackHit} 기준`;
          return "운영 규칙";
        };
        subId.appendChild(document.createTextNode(`${humanRuleSub(r.id, r.resLabel)} · ${r.source}`));
        const bo = r.baselineOutcomes || null;
        const oe = r.observationEvidence || null;
        if (bo && bo.evaluated) {
          subId.appendChild(document.createTextNode(" · "));
          if (bo.violated > 0) {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-sec-text);font-weight:600" }, `위반 ${bo.violated}`));
          } else if (bo.compliant > 0) {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-live-text);font-weight:600" }, `준수 ${bo.compliant}`));
          } else {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600" }, `보류 ${bo.abstained}`));
          }
        } else if (bo && bo.not_evaluated_reason_ko) {
          subId.appendChild(document.createTextNode(" · "));
          subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600", title: bo.not_evaluated_reason_ko }, "미평가"));
        } else if (oe && oe.summary && Number(oe.summary.matched_total || 0) > 0) {
          subId.appendChild(document.createTextNode(" · "));
          subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600" }, `확인 리소스 ${oe.summary.matched_total}개`));
        }
        tdTitle.appendChild(subId);
        tr.appendChild(tdTitle);

        const tdRes = mkEl("td");
        const resCell = mkEl("span", { className: "gov-res-cell" });
        resCell.appendChild(mkEl("img", { src: safeAssetPath(r.icon), width: "16", height: "16", alt: "" }));
        resCell.appendChild(document.createTextNode(hResourceType(r.resLabel)));
        tdRes.appendChild(resCell);
        tr.appendChild(tdRes);

        tr.appendChild(mkEl("td", { className: "cell-muted" }, r.category));

        const tdSev = mkEl("td");
        tdSev.appendChild(mkStatusInline(toneForSev(r.severity), r.severity));
        tr.appendChild(tdSev);

        const tdSw = mkEl("td");
        const swWrap = mkEl("div", {
          className: "gov-switch-wrap",
          "data-ut-tip": r.mandatoryActive
            ? "심각도 긴급·높음 규칙은 필수 활성화 대상입니다 (비활성화 불가)"
            : r.evaluatorAvailable === false
              ? "FDAI에 이 규칙을 판정하는 평가기가 없습니다. Azure Policy에 할당해 확인하세요."
              : (r.enabled ? "클릭하여 이 규칙을 비활성화(OFF)합니다" : "클릭하여 이 규칙을 활성화(ON)합니다")
        });
        const swBtn = mkEl("button", {
          type: "button",
          className: r.mandatoryActive ? "gov-switch is-mandatory" : "gov-switch",
          role: "switch",
          "aria-checked": r.mandatoryActive || r.enabled ? "true" : "false",
          "aria-disabled": r.mandatoryActive || r.evaluatorAvailable === false ? "true" : null,
          "data-toggle-rule": r.id,
          "data-ut-title": r.mandatoryActive ? "필수 규칙 · 비활성화 불가" : "탐지 정책 변경 · 별도 확인 필요",
          "data-ut-body": "확인 전에는 저장 요청을 보내지 않습니다. Live에서는 서버 승인·저장·독립 재조회 후 표시를 바꾸며, Sample에서는 표본만 변경합니다.",
          "aria-label": r.mandatoryActive ? `${r.id} 필수 활성화 잠금` : `${r.id} 활성화 토글`
        });
        const swLbl = mkEl(
          "span",
          { className: `gov-switch-label${r.mandatoryActive ? " is-mandatory" : (r.enabled ? " is-on" : "")}` },
          (r.lockedMandatory || r.activationPolicy === "locked_constitutional_floor")
            ? "절대 잠금"
            : (r.mandatoryActive ? "필수 ON" : (r.enabled ? "활성" : (r.evaluatorAvailable === false ? "평가기 없음" : "비활성")))
        );
        swWrap.appendChild(swBtn);
        swWrap.appendChild(swLbl);
        tdSw.appendChild(swWrap);
        tr.appendChild(tdSw);

        tr.appendChild(mkEl("td", { className: "cell-muted" }, hMode(r.mode)));

        const findingsText = r.findings24h == null ? "미측정" : `${Number(r.findings24h).toLocaleString("ko-KR")}건`;
        tr.appendChild(mkEl("td", { className: r.findings24h == null ? "cell-muted" : "", style: "font-variant-numeric:tabular-nums" }, findingsText));
        frag.appendChild(tr);
      });
      tbody.appendChild(frag);
      const currentRule = filtered.find((r) => r.id === selectedRuleId) || filtered[0];
      renderInspectorRule(currentRule);
    }

