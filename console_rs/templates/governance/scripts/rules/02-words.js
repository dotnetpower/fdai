    // Words of the operating rules screen, always as [Korean, English].
    const THEMES = [
      ["all", ["전체", "All"]], ["door", ["접근 권한과 노출", "Access"]], ["data", ["데이터 보호", "Data protection"]],
      ["pkg", ["취약한 패키지", "Packages"]], ["log", ["로그", "Logs"]], ["ops", ["안정성과 관리", "Reliability"]],
    ];
    const counted = (unit, n) => { const u = UNIT[unit] || UNIT.res; return T(`${u[0]} ${num(n)}개`, many(n, u[1], u[2])); };
    // Optional hardening goes last in its group.
    const LAST = new Set(["object-storage.encryption-at-rest.required"]);
    const KIND_UNIT = { "resource-group": "rg", "object-storage": "st", "compute.vm": "vm" };

    // ---- the other tabs ----
    const STANDARD = {
      msrc: ["Microsoft 긴급 보안 권고 (MSRC)", "Microsoft security updates (MSRC)"], mcsb: ["Microsoft 보안 기준 (MCSB)", "Microsoft cloud security benchmark (MCSB)"],
      caf: ["클라우드 도입 (CAF)", "Cloud Adoption Framework (CAF)"], waf: ["아키텍처 모범 사례 (WAF)", "Well-Architected Framework (WAF)"], wara: ["신뢰성 (WARA)", "Reliability assessment (WARA)"],
      casa: ["보안 성숙도 (CASA)", "Security maturity (CASA)"], golive: ["운영 전환 준비 (Go-Live)", "Go-live readiness"], "alz-review": ["랜딩 존 (ALZ)", "Azure landing zone (ALZ)"],
      "mission-critical": ["중요 업무 시스템", "Mission-critical workloads"], "waf-maturity": ["아키텍처 성숙도 (WAF)", "Architecture maturity (WAF)"], finops: ["비용 관리 (FinOps)", "Cost management (FinOps)"], devops: ["DevOps 역량", "DevOps capability"],
      "unknown-vuln": ["취약점 사전 점검", "Early vulnerability check"],
    };
    const ANSWER = {
      implemented_verified: ["적용 완료, 증적 있음", "Done, with evidence"], partial_with_mitigation: ["일부 적용", "Partly done"], planned_remediation: ["미적용", "Not done"], not_applicable_scope: ["해당 없음", "Does not apply"],
      patched_verified: ["수정 버전 적용 완료", "Fixed version installed"], mitigation_applied: ["다른 방법으로 막아 둠", "Blocked in another way"], not_affected_component: ["쓰지 않음", "Not used here"], remediation_scheduled: ["영향 있음, 수정 예정", "Affected, fix planned"],
      reviewed_false_positive: ["문제 아님", "Not a problem"], mitigation_in_place: ["이미 막아 둠", "Already blocked"], needs_dynamic_proof: ["검증과 수정 필요", "Needs a check and a fix"],
    };
    const COMMON_ANSWERS = ["implemented_verified", "partial_with_mitigation", "planned_remediation", "not_applicable_scope"];
    const RESULT = {
      bad: ["개선 필요", "Needs work"], ask: ["답변 필요", "Needs an answer"], wait: ["자료 대기", "Waiting for data"], ok: ["충족", "Met"], out: ["대상 없음", "Does not apply"], none: ["미확인", "Not checked"],
    };
    const RESULT_OF = { auto_compliant: "ok", auto_violated: "bad", not_in_scope: "out", interview_required: "ask", awaiting_evidence: "wait" };
    /** An answer counts as met only when it says so. An answer that names a gap is still something to improve. */
    const ANSWERED = { satisfied: "ok", violated: "bad", mitigated: "bad", unverified: "bad", not_applicable: "out" };
    const resultOf = (c) => (c.assessment_state === "operator_interviewed" ? ANSWERED[c.satisfaction] : RESULT_OF[c.assessment_state]) || "none";
    const RETIRE = {
      "adv.ret.keyvault-api-2026": [["Key Vault 이전 API를 쓰나요?", "Do you still use the old Key Vault API?"], ["API 버전을 2026-02-01 이상으로 올리세요.", "Move to API version 2026-02-01 or later."]],
      "adv.ret.logs-ingestion-api": [["로그 수집 이전 API를 쓰나요?", "Do you still use the old log ingestion API?"], ["새 수집 방식(데이터 수집 규칙)으로 옮기세요.", "Move to the new way of ingestion (data collection rules)."]],
    };
    const DOWNTIME = { zero_downtime: ["중단 없음", "No interruption"], low_risk_network_cutover: ["연결이 잠깐 끊길 수 있음", "Connections can drop for a moment"], restart_required: ["다시 시작 필요", "Needs a restart"], redeploy_required: ["다시 배포 필요", "Needs a redeployment"] };
    const COST = { no_cost_impact: ["추가 비용 없음", "No extra cost"], low_cost_impact: ["조금 늘어남", "A little more"], low: ["조금 늘어남", "A little more"], medium: ["늘어남", "More"] };
    const PILLAR = { security: ["보안", "Security"], reliability: ["신뢰성", "Reliability"], cost: ["비용", "Cost"], performance: ["성능", "Performance"], operational_excellence: ["운영", "Operations"] };
    const EVENT = { ServiceIssue: ["Azure 장애", "Azure outage"], PlannedMaintenance: ["예정된 점검", "Planned maintenance"], HealthAdvisory: ["변경 안내", "Health advisory"], SecurityAdvisory: ["보안 안내", "Security advisory"] };
    const EVENT_TODO = {
      HealthAdvisory: ["원문을 읽고 기한 전에 바꾸세요.", "Read the notice and make the change before the date."],
      PlannedMaintenance: ["점검 시간에 연결이 끊겨도 되는지 확인하세요.", "Check whether a lost connection is acceptable at that time."],
      SecurityAdvisory: ["원문을 읽고 영향이 있는지 확인하세요.", "Read the notice and check whether you are affected."],
      ServiceIssue: ["Azure가 복구할 때까지 다른 지역이나 크기를 쓰세요.", "Use another region or size until Azure has fixed it."],
    };
    const WATCH = [["hit", ["이상 발견", "Problem found"]], ["set", ["설정 필요", "Needs setup"]], ["off", ["작동 안 함", "Not running"]], ["none", ["자료 부족", "Not enough data"]], ["ok", ["정상", "Running"]], ["", ["상태 모름", "Unknown"]]];
    const WATCH_WHY = {
      ok: ["정상적으로 지켜보고 있습니다.", "It is watching as it should."], hit: ["기준에 맞지 않는 상태가 발견됐습니다.", "Something was found that breaks the rule."],
      set: ["필요한 설정이 비어 있습니다. 정상 작업도 알리거나 일부를 놓칠 수 있습니다.", "A needed setting is empty. It may report normal work or miss something."],
      off: ["지금은 지켜보지 못합니다.", "It is not watching right now."], none: ["아직 자료가 부족해 판단하지 못합니다.", "There is not enough data to judge yet."], "": ["관제 서비스에 연결되지 않아 알 수 없습니다.", "Unknown, because the monitoring service did not answer."],
    };
    // The names of MITRE ATT&CK are the same in every language.
    const MITRE = {
      "T1041": "Exfiltration Over C2 Channel", "T1048": "Exfiltration Over Alternative Protocol", "T1053": "Scheduled Task/Job",
      "T1059": "Command and Scripting Interpreter", "T1070": "Indicator Removal", "T1071": "Application Layer Protocol", "T1078": "Valid Accounts",
      "T1078.004": "Cloud Accounts", "T1098": "Account Manipulation", "T1098.001": "Additional Cloud Credentials",
      "T1098.003": "Additional Cloud Roles", "T1110": "Brute Force", "T1190": "Exploit Public-Facing Application", "T1199": "Trusted Relationship",
      "T1484.002": "Trust Modification", "T1485": "Data Destruction", "T1490": "Inhibit System Recovery", "T1496": "Resource Hijacking",
      "T1505.003": "Web Shell", "T1530": "Data from Cloud Storage", "T1537": "Transfer Data to Cloud Account",
      "T1550.001": "Application Access Token", "T1552": "Unsecured Credentials", "T1552.001": "Credentials In Files", "T1552.007": "Container API",
      "T1556": "Modify Authentication Process", "T1556.006": "Multi-Factor Authentication", "T1562": "Impair Defenses",
      "T1562.001": "Disable or Modify Tools", "T1562.004": "Disable or Modify System Firewall", "T1562.007": "Disable or Modify Cloud Firewall",
      "T1562.008": "Disable or Modify Cloud Logs", "T1578": "Modify Cloud Compute Infrastructure", "T1578.002": "Create Cloud Instance",
      "T1609": "Container Administration Command",
    };
    const AREA = { activity_log: ["활동 로그", "Activity log"], periodic_query: ["주기 점검", "Periodic check"], extended: ["ID, 네트워크, 비용, Defender", "Identity, network, cost, Defender"] };
    const LENS = {
      "missing-authorization": ["권한 확인 누락", "Missing permission check"], "authentication-bypass": ["로그인 우회", "Sign-in bypass"], "sql-injection": ["SQL 삽입", "SQL injection"], "command-injection": ["운영체제 명령 삽입", "Command injection"],
      "path-traversal": ["허용하지 않은 파일 접근", "Access to files outside the allowed folder"], "server-side-request-forgery": ["서버를 통한 내부 접속 (SSRF)", "Internal access through the server (SSRF)"], "unsafe-deserialization": ["위험한 데이터 변환", "Unsafe deserialization"],
      "memory-safety": ["메모리 오류", "Memory errors"], "xml-external-entity": ["XML 외부 파일 읽기", "XML external files (XXE)"], "weak-cryptography": ["약한 암호화", "Weak encryption"],
    };
    // What each weakness makes possible, and how to fix it.
    const LENS_HELP = {
      "missing-authorization": [["요청의 ID만 바꿔서 다른 사용자의 데이터를 볼 수 있습니다.", "Someone can read the data of another user by changing the id in a request."], ["조회와 변경마다 그 대상에 권한이 있는지 서버에서 확인하세요.", "Check on the server, for every read and change, that the caller may use that item."]],
      "authentication-bypass": [["로그인하지 않고 관리자 기능을 쓸 수 있습니다.", "Admin functions can be used without signing in."], ["모든 비공개 주소에 로그인을 요구하고, 역할은 서버가 검증한 토큰에서만 읽으세요.", "Require a sign-in on every private address, and read the role only from a token that the server has verified."]],
      "sql-injection": [["입력값으로 데이터베이스 내용을 빼내거나 바꿀 수 있습니다.", "Input can be used to read or change the database."], ["SQL에 값을 이어 붙이지 말고 매개 변수로 넘기세요.", "Pass values as parameters. Do not join them into the SQL text."]],
      "command-injection": [["입력값으로 서버에서 명령을 실행할 수 있습니다.", "Input can run commands on the server."], ["셸을 거치지 말고 명령과 인수를 따로 넘기세요.", "Do not use a shell. Pass the command and its arguments separately."]],
      "path-traversal": [["`../`를 넣어 비밀 값이 든 파일을 읽을 수 있습니다.", "Files that hold secrets can be read with `../`."], ["실제 경로를 구한 다음 허용한 폴더 안인지 확인하세요.", "Resolve the real path, then check that it is inside the allowed folder."]],
      "server-side-request-forgery": [["서버가 대신 접속하게 만들어 Azure 인증 토큰을 빼낼 수 있습니다.", "The server can be made to connect elsewhere and give away an Azure sign-in token."], ["접속할 주소를 허용 목록으로 제한하고 내부 주소는 막으세요.", "Allow only listed addresses, and block internal ones."]],
      "unsafe-deserialization": [["조작한 데이터로 서버에서 코드를 실행할 수 있습니다.", "Crafted data can run code on the server."], ["JSON처럼 데이터만 담는 형식을 쓰고 구조를 검사하세요.", "Use a format that holds only data, such as JSON, and check its structure."]],
      "memory-safety": [["너무 긴 입력으로 메모리를 망가뜨리거나 내용을 읽을 수 있습니다.", "Input that is too long can damage the memory or reveal it."], ["길이와 위치를 확인한 뒤 읽고 쓰세요. 안전하지 않은 코드는 줄이세요.", "Check length and position before reading or writing. Keep unsafe code small."]],
      "xml-external-entity": [["XML 파일을 올려 서버의 파일을 읽을 수 있습니다.", "An uploaded XML file can read files of the server."], ["XML을 읽을 때 DTD와 외부 파일 읽기를 끄세요.", "Turn off DTDs and external files when reading XML."]],
      "weak-cryptography": [["토큰을 추측하거나 비밀번호를 풀 수 있습니다.", "Tokens can be guessed and passwords recovered."], ["암호화는 AES-GCM, 서명은 SHA-256 이상, 비밀번호는 Argon2id를 쓰세요.", "Use AES-GCM to encrypt, SHA-256 or stronger to sign, and Argon2id for passwords."]],
    };
    const TOOL = {
      "python-stdlib-ast": ["Python AST", ["Python 코드의 구조를 읽습니다.", "Reads the structure of Python code."]], "tree-sitter": ["Tree-sitter", ["Java 코드의 구조를 읽습니다.", "Reads the structure of Java code."]],
      "tree-sitter-java": ["Tree-sitter Java", ["Java 문법을 제공합니다.", "Holds the grammar of Java."]], typescript: ["TypeScript", ["TypeScript 코드의 타입과 이름을 확인합니다.", "Resolves types and names of TypeScript code."]],
      "openjdk-javac": ["OpenJDK javac", ["Java 코드의 타입과 이름을 확인합니다.", "Resolves types and names of Java code."]], roslyn: ["Roslyn", ["C# 코드의 타입과 데이터 흐름을 확인합니다.", "Resolves types and data flow of C# code."]],
      joern: ["Joern", ["연구와 비교에만 씁니다.", "Used only for research and comparison."]], "codeql-cli": ["CodeQL", ["비교에만 씁니다. 제품에는 들어 있지 않습니다.", "Used only for comparison. It is not part of the product."]],
    };
    const POLICY = {
      "fdai.code-security.severity": [["심각도 기준", "How severity is set"], ["영향, 공격 방법, 필요한 권한을 보고 심각도를 정합니다.", "Severity follows the impact, the way of attack, and the permissions it needs."]],
      "fdai.code-security.priority": [["조치 기한 기준", "How the deadline is set"], ["실제 악용 여부와 외부 노출을 보고 조치 기한을 정합니다.", "The deadline follows real attacks and exposure to the internet."]],
      "fdai.code-security.weakness-classes": [["약점 분류", "Kinds of weakness"], ["약점마다 무엇으로 확인하고 증명하는지 정합니다.", "Says how each weakness is checked and proven."]],
      "fdai.code-security.remediation": [["자동 수정 범위", "What an automatic fix may change"], ["자동 수정이 바꿀 수 없는 파일과 꼭 통과할 테스트를 정합니다.", "Names the files a fix may not change and the tests it must pass."]],
    };
    const STAGE = {
      hypothesis: [["AI가 찾은 신호", "Signal found by AI"], ["AI 모델 여러 개가 함께 검토합니다. 확인된 취약점이 아닙니다.", "Several AI models review it. It is not a confirmed vulnerability."]],
      reported: [["스캐너가 찾음", "Found by a scanner"], ["Trivy, OSV-Scanner, Gitleaks가 찾은 결과입니다.", "Results of Trivy, OSV-Scanner, and Gitleaks."]],
      corroborated: [["여러 도구가 함께 찾음", "Found by several tools"], ["둘 이상의 도구가 같은 결과를 냈습니다.", "Two or more tools gave the same result."]],
      verified: [["코드에서 확인", "Checked in the code"], ["데이터가 실제로 위험한 코드까지 가는지 확인합니다.", "Checks whether data really reaches the dangerous code."]],
      proven: [["재현 성공", "Reproduced"], ["격리된 환경에서 실제로 재현합니다.", "Really reproduced in an isolated environment."]],
    };
    const TOPIC = { log: ["로그", "Logs"], net: ["네트워크", "Network"], enc: ["암호화와 키", "Encryption and keys"], id: ["인증과 권한", "Sign-in and access"], ha: ["백업과 가용성", "Backup and availability"], threat: ["취약점과 위협", "Vulnerabilities and threats"], tag: ["태그와 비용", "Tags and cost"], cfg: ["기본 설정", "Basic settings"] };
    const SOURCE = { azure_policy: "Azure Policy", kube_bench: "CIS Kubernetes", defender: "Defender", "subscription-shield": "FDAI", fdai: "FDAI", custom: "FDAI", mcsb: "MCSB", waf: "WAF", cis: "CIS Azure", aks_baseline: "AKS baseline" };
    const LIVE = { bad: ["조치 필요", "To fix"], ok: ["문제 없음", "No problem"], none: ["미확인", "Not checked"], off: ["꺼짐", "Off"], ref: ["검사 안 함", "Not checked by FDAI"] };
