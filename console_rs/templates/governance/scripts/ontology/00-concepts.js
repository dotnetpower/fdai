// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── What concepts are called, their icon and their group ── */
      function humanizeSchemaTypeKo(rawName) {
        const s = String(rawName || "").trim();
        const map = {
          AdvisorScopeConfig: "권장사항 검토 범위",
          AdvisorScoreSnapshot: "권장사항 점수",
          AttackPath: "공격 경로",
          AdvisorAlertRule: "권장사항 알림 규칙",
          AgenticKillchainEvent: "AI 에이전트 공격 징후",
          RecommendationRule: "권장사항 규칙",
          SecurityControl: "보안 통제",
          StructuralSecurityViolation: "잘못된 보안 설정",
          VulnerabilityFinding: "취약점 탐지 결과",
          CloudZeroDayAnomaly: "새로운 유형의 이상",
          CodeRepository: "코드 저장소",
          ContainerImage: "컨테이너 이미지",
          LlmUsageBurst: "AI 사용량 급증",
          RecommendationInstance: "권장사항",
          ServiceHealthEvent: "Azure 서비스 상태 알림",
          ServiceRetirementNotice: "서비스 종료 예정",
          ShadowAiDeployment: "승인 안 된 AI 배포",
          SoftwareComponent: "소프트웨어 패키지",
          WeaknessClass: "약점 유형 (CWE)",
          Resource: "클라우드 리소스",
          ResourceType: "리소스 유형",
          ResourceClass: "리소스 분류",
          Property: "리소스 속성",
          ActionType: "조치 유형",
          Framework: "보안·운영 프레임워크",
          FrameworkControl: "보안·운영 표준 항목",
          ControlObjective: "지켜야 할 목표",
          Rule: "탐지 운영 규칙",
          RuleObjectiveBinding: "규칙과 목표 연결",
          PolicyArtifact: "정책 기준 자료",
          BenchmarkValidation: "진단 시험 결과",
          DiagnosticMechanism: "진단 방법",
          SignalType: "수집 신호 종류",
          Incident: "장애 인시던트",
          Alert: "모니터링 알림",
          AlertRule: "알림 규칙",
          ChangeRecord: "변경 이력",
          Deployment: "배포 레코드",
          ApprovalRequest: "승인 요청",
          AccessGrant: "접근 권한 부여",
          PromotionGate: "실제 적용 조건",
          Workflow: "자동화 워크플로",
          Agent: "FDAI 에이전트",
          ReviewCase: "검토 건",
          ReviewCheck: "검토 점검",
          Scope: "관리 범위",
          Subscription: "클라우드 구독",
          ResourceGroup: "리소스 그룹",
          Vulnerability: "보안 취약점",
          Finding: "탐지 결과",
          Evidence: "감사 증거",
          AuditRecord: "운영 이력 레코드",
          SLO: "서비스 수준 목표",
          CostItem: "비용 항목",
          CapacityForecast: "용량 예측",
          CapacityGraduationRecommendation: "용량 확장 권장",
          Change: "변경 작업",
          CostAnomaly: "비용 이상 징후",
          CostObservation: "비용 관측",
          ConfigurationDriftCheck: "설정 변경 점검",
          ConfigurationDriftEvidence: "설정이 달라진 근거",
          ConfigurationDriftFinding: "기준과 달라진 설정",
          ConfigurationDrift: "기준과 달라진 설정",
          DiagnosticFinding: "진단 탐지 결과",
          DiagnosticEvidence: "진단 근거",
          Observation: "관측 기록",
          ObservedOutcome: "관측된 실행 결과",
          Process: "운영 프로세스",
          Principal: "사용자와 앱 계정",
          Workload: "운영 워크로드",
          BusinessCapability: "비즈니스 역량",
          BusinessService: "비즈니스 서비스",
          Ownership: "소유권 · 책임 매핑",
          Conversation: "운영 대화 세션",
          ConversationPolicy: "대화 정책",
          Environment: "운영 환경",
          EquivalenceValidationReceipt: "동일 여부 확인 결과",
          ExecutionProfile: "실행 프로필",
          ExpectedEffect: "예상 효과",
          Experiment: "검증 실험",
          Forecast: "운영 예측",
          HandoffEscalation: "인계 · 에스컬레이션",
          Issue: "운영 이슈",
          Pattern: "운영 패턴",
          ProspectiveLineage: "예상 데이터 계통",
          ProviderPermissionSet: "권한별 Azure 작업 목록",
          PythonTask: "분석 태스크",
          RecoveryObjective: "복구 목표",
          SizingRecommendation: "크기 조정 권장",
          Turn: "대화 턴",
          UserMemoryFact: "운영 기억 항목",
          UserPreference: "운영자 선호 설정",
          ImpactEnvelope: "허용된 영향 범위",
          ServiceObjective: "서비스 수준 목표",
          CostObjective: "비용 목표",
          Budget: "예산 한도",
          Decision: "운영 의사결정",
          DecisionCase: "의사결정 케이스",
          EvidenceArtifact: "근거 자료",
          EvidenceConflict: "서로 맞지 않는 근거",
          CausalHypothesis: "추정 원인",
          RecoveryPlan: "복구 계획",
          ChangeWindow: "변경 가능·금지 시간",
          ChangeSummary: "변경 요약",
          ActionOption: "조치 선택지",
          ActionRun: "조치 실행 이력",
          BriefingRun: "브리핑 실행",
          BriefingSubscription: "브리핑 구독",
          WorkflowDefinition: "워크플로 정의",
          WorkflowBinding: "자동화 연결",
          Signal: "수집 신호",
          Approval: "승인 기록",
          SecurityEvent: "보안 이벤트",
          PolicyArtifact: "정책 기준 자료",
          ControlObjective: "지켜야 할 목표",
          RuleCandidate: "규칙 후보",
          PostTurnReview: "답변 품질 검토",
          AuthorizationOutcome: "인가 판정 결과",
          AuthorizationRequest: "인가 요청",
          AuthorizationRequirement: "필요한 권한",
          AuthorizationPolicy: "권한 정책",
          AuthorizationPolicyAssignment: "권한 정책 적용",
          AuthorizationDecision: "허용 여부 판단",
          AuthorizationCapability: "권한 종류",
          AuthorizationObservation: "실제 권한 확인 기록",
          AuthorizationGrant: "권한 승인",
          AuthorizationBoundary: "권한 경계",
          ArchitectureConstraint: "아키텍처 제약 조건",
          AccessGrantRequest: "접근 권한 요청",
          ConfigurationBaseline: "기준 설정",
          ConfigurationDiff: "구성 변경 차이",
          DiagnosticMechanism: "진단 방법",
          BenchmarkValidation: "진단 시험 결과",
          RuleObjectiveBinding: "규칙과 목표 연결",
          PythonTaskRun: "분석 태스크 실행",
          VmTaskRun: "가상 머신 작업 실행",
          ScopeDraft: "관리 범위 초안",
          SecurityAdvisory: "보안 공지"
        };
        if (map[s]) return map[s];
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.objectType === "function") {
          const res = window.fdaiV1Humanize.objectType(s);
          if (res && res !== s) return res;
        }
        const low = s.toLowerCase();
        if (low.includes("vuln") || low.includes("cve") || low.includes("security")) return `보안 · ${s}`;
        if (low.includes("incident") || low.includes("rca") || low.includes("fault")) return `장애/RCA · ${s}`;
        if (low.includes("alert") || low.includes("metric") || low.includes("signal") || low.includes("telemetry") || low.includes("diag")) return `관측 · ${s}`;
        if (low.includes("rule") || low.includes("policy") || low.includes("control") || low.includes("framework") || low.includes("gate") || low.includes("approval")) return `거버넌스 · ${s}`;
        if (low.includes("action") || low.includes("workflow") || low.includes("remediat") || low.includes("agent") || low.includes("task")) return `실행 · ${s}`;
        return s;
      }

      // An FDAI concept is not an Azure product, so it gets a plain drawing that says what it means.
      // The drawings are in concept_icons.rs. Every known concept is listed here; a test compares the list with the definitions.
      const CONCEPT_ICONS = {
        hypothesis: ["CausalHypothesis"],
        finding: ["Finding", "DiagnosticFinding"],
        incident: ["Incident", "Issue"],
        evidence: ["EvidenceArtifact", "DiagnosticEvidence", "ConfigurationDriftEvidence"],
        conflict: ["EvidenceConflict"],
        drift: ["ConfigurationDriftFinding", "ConfigurationDriftCheck", "ConfigurationBaseline"],
        resource: ["Resource", "Workload", "ContainerImage", "SoftwareComponent"],
        type: ["ResourceType", "ResourceClass", "Property", "SignalType", "WeaknessClass", "ActionType"],
        environment: ["Environment"],
        business: ["BusinessCapability", "BusinessService"],
        code: ["CodeRepository", "PythonTask"],
        change: ["Change", "ChangeSummary"],
        calendar: ["ChangeWindow", "ExternalSlaContract"],
        action: ["ActionOption", "ActionRun", "ExecutionProfile", "VmTaskRun"],
        workflow: ["WorkflowDefinition", "WorkflowBinding", "Process"],
        agent: ["Agent", "ShadowAiDeployment"],
        rule: ["Rule", "RuleCandidate", "RecommendationRule", "AdvisorAlertRule", "ReviewCheck", "AuthorizationRequirement"],
        policy: ["Framework", "FrameworkControl", "PolicyArtifact", "ConversationPolicy", "ArchitectureConstraint"],
        goal: ["ControlObjective", "ServiceObjective", "RecoveryObjective", "CostObjective", "ExpectedEffect"],
        link: ["RuleObjectiveBinding", "ProspectiveLineage"],
        shield: ["SecurityControl", "SecurityEvent"],
        threat: ["AgenticKillchainEvent", "CloudZeroDayAnomaly", "StructuralSecurityViolation", "VulnerabilityFinding"],
        path: ["AttackPath"],
        key: ["AccessGrant", "AccessGrantRequest", "AuthorizationCapability", "AuthorizationObservation", "AuthorizationPolicyAssignment", "ProviderPermissionSet"],
        decision: ["Approval", "AuthorizationDecision", "Decision", "DecisionCase", "ReviewCase", "PostTurnReview", "EquivalenceValidationReceipt"],
        person: ["Principal", "Ownership", "HandoffEscalation", "UserPreference", "UserMemoryFact"],
        chat: ["Conversation", "Turn"],
        notice: ["ServiceHealthEvent", "ServiceRetirementNotice", "BriefingRun", "BriefingSubscription"],
        signal: ["Signal", "Observation", "ObservedOutcome", "DiagnosticMechanism"],
        measure: ["BenchmarkValidation", "AdvisorScoreSnapshot", "SizingRecommendation"],
        trend: ["Forecast", "CapacityForecast", "LlmUsageBurst"],
        idea: ["RecommendationInstance", "CapacityGraduationRecommendation"],
        cost: ["Budget", "CostAnomaly", "CostObservation", "CostAllocation"],
        experiment: ["Experiment"],
        recovery: ["RecoveryPlan"],
        scope: ["AdvisorScopeConfig", "ImpactEnvelope"],
        pattern: ["Pattern"],
      };
      const conceptIcon = new Map(Object.entries(CONCEPT_ICONS).flatMap(([icon, names]) => names.map((n) => [n, icon])));
      const iconForSchemaType = (rawName) => `/concept-icons/${conceptIcon.get(String(rawName || "")) || "concept"}.svg`;

      function classifySchemaCluster(rawName) {
        const low = String(rawName || "").toLowerCase();
        if (low.includes("vuln") || low.includes("sec") || low.includes("cve") || low.includes("access") || low.includes("auth") || low.includes("secret") || low.includes("identity") || low.includes("rbac")) {
          return { key: "security", label: "② 보안 · 취약점 · 접근 통제", color: "#dc2626" };
        }
        if (low.includes("rule") || low.includes("policy") || low.includes("control") || low.includes("framework") || low.includes("gate") || low.includes("approval") || low.includes("audit") || low.includes("scope") || low.includes("exemption") || low.includes("review")) {
          return { key: "governance", label: "③ 거버넌스 · 정책 · 승인", color: "#7c3aed" };
        }
        if (low.includes("alert") || low.includes("signal") || low.includes("metric") || low.includes("diag") || low.includes("observ") || low.includes("telemetry") || low.includes("benchmark") || low.includes("slo") || low.includes("log")) {
          return { key: "observe", label: "④ 관측 · 알림 · 진단", color: "#0284c7" };
        }
        if (low.includes("incident") || low.includes("rca") || low.includes("finding") || low.includes("hypothes") || low.includes("evidence") || low.includes("drift") || low.includes("failure")) {
          return { key: "incident", label: "⑤ 장애 · 원인분석 · 증거", color: "#d97706" };
        }
        if (low.includes("action") || low.includes("workflow") || low.includes("remediat") || low.includes("agent") || low.includes("change") || low.includes("deploy") || low.includes("run") || low.includes("task") || low.includes("plan")) {
          return { key: "execution", label: "⑥ 자율 실행 · 조치 · 에이전트", color: "#059669" };
        }
        return { key: "infra", label: "① 클라우드 인프라 · 리소스", color: "#2563eb" };
      }
