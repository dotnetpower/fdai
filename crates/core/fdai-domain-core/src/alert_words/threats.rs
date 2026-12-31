// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Names of the threat rules (`AP-01` to `AP-30`, `DET-001` to `DET-148`) and of the account rules in plain words.

use super::{Pair, CHECK_ACCOUNT};

/// What a group of threats leads to, and what to do.
#[derive(Clone, Copy)]
enum Risk {
    SignIn,
    App,
    Ai,
    Agent,
    Guard,
    Remote,
    Data,
    Network,
    Logs,
    Deploy,
    Spread,
    Outage,
    Loop,
}
use Risk::*;

const fn risk(kind: Risk) -> [Pair; 2] {
    match kind {
        SignIn => [
            ("로그인 보호를 피하거나 계정을 몰래 계속 쓰려는 방법과 비슷합니다.", "This resembles a way around the sign-in protection, or a way to keep using an account."),
            CHECK_ACCOUNT,
        ],
        App => [
            ("앱이나 관리 ID의 권한을 몰래 쓰거나 늘리는 방법과 비슷합니다.", "This resembles a way to use or widen the rights of an app or a managed identity."),
            ("누가 왜 바꿨는지 확인하고, 모르는 변경이면 되돌리고 앱의 비밀값을 새로 만드세요.", "Ask who changed it and why. If nobody knows it, undo it and renew the secrets of the app."),
        ],
        Ai => [
            ("AI 서비스의 데이터가 새어 나가거나 비용이 크게 늘 수 있습니다.", "Data of the AI service could leak, or its cost could rise sharply."),
            ("계획된 작업인지 확인하고, 아니면 AI 서비스의 키를 바꾸고 접속을 막으세요.", "Check that it was planned. If not, renew the keys of the AI service and block the access."),
        ],
        Agent => [
            ("AI 에이전트가 속아서 원하지 않는 일을 할 수 있습니다.", "An AI agent could be tricked into doing something that nobody wants."),
            ("해당 AI 작업을 멈추고, 연결된 도구와 실행한 내용을 확인하세요.", "Stop the AI task, then check its tools and what it did."),
        ],
        Guard => [
            ("위험한 변경을 막던 보호 장치가 약해지거나 빠질 수 있습니다.", "A protection against risky changes gets weaker or is gone."),
            ("승인된 작업인지 확인하고, 아니면 되돌리세요.", "Check that it was approved. If not, undo it."),
        ],
        Remote => [
            ("서버나 앱에서 명령을 실행하거나 접속 정보를 꺼내는 방법입니다.", "This is a way to run commands on a server or an app, or to take its credentials."),
            ("실행한 계정과 내용을 확인하고, 모르는 작업이면 계정을 막고 접속 정보를 새로 만드세요.", "Check who ran what. If nobody knows it, block the account and renew the credentials."),
        ],
        Data => [
            ("저장된 데이터가 밖으로 나가거나 지워질 수 있습니다.", "Stored data could leave or be deleted."),
            ("대상의 접속 설정과 최근 작업을 확인하고, 승인되지 않은 변경이면 되돌리세요.", "Check the access settings and the latest actions of the resource. Undo what was not approved."),
        ],
        Network => [
            ("외부와 이어지는 통로가 생기거나 방화벽을 피할 수 있습니다.", "This can open a way to the outside or around the firewall."),
            ("필요한 연결인지 확인하고, 아니면 연결을 끊거나 규칙을 되돌리세요.", "Check that the connection is needed. If not, remove it or undo the rule."),
        ],
        Logs => [
            ("감시에 쓰는 기록이 빠져 공격을 알아채지 못할 수 있습니다.", "Records that the monitoring needs are missing, so an attack could go unnoticed."),
            ("기록이 계속 쌓이는지 확인하고, 꺼진 설정이 있으면 다시 켜세요.", "Check that records still arrive, and turn on what was turned off."),
        ],
        Deploy => [
            ("배포 과정이나 클러스터가 바뀌면 여러 앱이 함께 위험해집니다.", "A change of the deployment or the cluster puts many apps at risk at once."),
            ("누가 왜 했는지 확인하고, 모르는 작업이면 배포를 멈추고 되돌리세요.", "Ask who did it and why. If nobody knows it, stop the deployment and undo it."),
        ],
        Spread => [
            ("여러 리소스나 구독에 걸친 작업이라 피해가 빠르게 커질 수 있습니다.", "It reaches many resources or subscriptions, so damage can grow fast."),
            ("계획된 작업인지 확인하고, 아니면 해당 계정의 접근을 먼저 막으세요.", "Check that it was planned. If not, block the account first."),
        ],
        Outage => [
            ("공격은 아니지만, 그대로 두면 서비스가 멈추거나 연결이 끊길 수 있습니다.", "This is no attack, but a service could stop or lose its connection if it stays."),
            ("대상의 설정을 확인하고 업무에 영향이 생기기 전에 고치세요.", "Check the settings of the resource and fix them before they affect your work."),
        ],
        Loop => [
            ("자동 조치나 승인 과정이 평소와 다르게 움직이고 있습니다.", "Automatic actions or approvals do not behave as usual."),
            ("반복되는 자동 조치를 멈추고, 실행된 내용과 승인 기록을 확인하세요.", "Stop the repeated automation, then check what ran and who approved it."),
        ],
    }
}

/// The words for a detector, a rule about an account, or a rule without a more precise key.
pub(super) fn texts(gap: &str) -> Option<[Pair; 3]> {
    let (title, kind) = if let Some(number) = gap.strip_prefix("DET-") {
        let (kind, ko, en) = *DETECTORS.get(number.parse::<usize>().ok()?.checked_sub(1)?)?;
        ((ko, en), kind)
    } else if let Some((_, kind, ko, en)) = PATHS.iter().find(|(code, ..)| *code == gap) {
        ((*ko, *en), *kind)
    } else {
        return None;
    };
    let [what, next] = risk(kind);
    Some([title, what, next])
}

/// The key for a rule without a more precise one.
pub(super) fn path_of(code: &str) -> &'static str {
    PATHS.iter().find(|(known, ..)| *known == code).map_or("", |(known, ..)| known)
}

const PATHS: [(&str, Risk, &str, &str); 15] = [
    ("AP-16", Ai, "계정 탈취에서 AI 사용으로 이어진 움직임", "A taken account that went on to use AI"),
    ("AP-17", SignIn, "로그인 보호를 피하는 움직임", "A way around the sign-in protection"),
    ("AP-18", App, "앱이나 관리 ID의 권한 악용", "Misuse of an app or a managed identity"),
    ("AP-19", Ai, "AI 서비스의 위험한 변경이나 사용", "Risky change or use of an AI service"),
    ("AP-20", Agent, "AI 에이전트를 속이려는 시도", "Attempt to trick an AI agent"),
    ("AP-21", Guard, "보호 정책을 피하는 변경", "A change that avoids the protection"),
    ("AP-22", Remote, "서버나 앱의 원격 실행 또는 접속 정보 조회", "Remote command, or credentials read, on a server or an app"),
    ("AP-23", Data, "데이터가 새거나 지워질 수 있는 변경", "A change that can leak or delete data"),
    ("AP-24", Network, "네트워크 보호를 피하는 변경", "A change that avoids the network protection"),
    ("AP-25", Logs, "감시 기록을 줄이는 변경", "A change that reduces the monitoring"),
    ("AP-26", Deploy, "배포나 클러스터의 위험한 작업", "Risky action on a deployment or a cluster"),
    ("AP-27", Spread, "여러 리소스에 걸친 위험한 작업", "Risky action across many resources"),
    ("AP-28", Outage, "장애로 이어질 수 있는 설정", "A setting that can lead to an outage"),
    ("AP-29", Guard, "서비스 보호 설정의 약화", "Weaker protection of a service"),
    ("AP-30", Loop, "자동 조치나 승인의 이상", "Unusual automation or approvals"),
];

/// `DET-001` is the first one.
#[rustfmt::skip]
const DETECTORS: [(Risk, &str, &str); 148] = [
    // AP-17
    (SignIn, "로그인을 끊은 뒤에도 계속 쓰이는 로그인 정보", "Sign-in still used after it was revoked"),
    (SignIn, "다단계 인증에 막힌 뒤 오래된 방식으로 로그인", "Old sign-in method used after MFA stopped it"),
    (SignIn, "한 앱의 로그인 정보로 다른 Microsoft 앱에 접속", "Sign-in of one Microsoft app reused in another"),
    (SignIn, "오래전 로그인 정보를 가끔씩 계속 사용", "Old sign-in kept alive with rare use"),
    (SignIn, "로그인 정책의 예외 그룹에 계정 추가", "Account added to a group that the sign-in policy skips"),
    (SignIn, "로그인 정책의 신뢰 위치에 새 주소 추가", "New address added to the trusted locations"),
    (SignIn, "외부 조직의 다단계 인증만 믿고 들어온 게스트", "Guest let in on the MFA of another organization"),
    (SignIn, "온프레미스 로그인 연동 키 위조 의심", "Forged key of the on-premises sign-in suspected"),
    (SignIn, "오래 쓰지 않던 기기로 로그인", "Sign-in from a device unused for a long time"),
    (SignIn, "다른 조직과의 계정 연동 설정 변경", "Account sharing with another organization changed"),
    (SignIn, "임시 액세스 패스로 새 인증 수단 등록", "New sign-in method added with a Temporary Access Pass"),
    // AP-18
    (App, "앱 인증서를 만들고 곧바로 삭제", "App certificate created and deleted shortly after"),
    (App, "앱을 다른 조직도 쓸 수 있게 변경", "App opened to other organizations"),
    (App, "앱 소유자가 바뀐 뒤 비밀값 추가", "Secret added after the app got a new owner"),
    (App, "앱 외부 로그인 연동의 조건이 너무 넓음", "Too broad condition for outside sign-in to an app"),
    (App, "앱 코드가 바뀐 뒤 관리 ID의 평소와 다른 호출", "Unusual use of a managed identity after a code change"),
    (App, "권한이 큰 관리 ID를 잠깐 다른 서버에 연결", "Powerful managed identity briefly attached to another server"),
    (App, "앱에 지나치게 많은 권한을 요청", "App asked for far too many permissions"),
    (App, "오래 쓰지 않던 앱 계정의 갑작스러운 변경 작업", "Changes by an app account unused for a long time"),
    (App, "앱이 스스로 자기 권한을 늘림", "App raised its own permissions"),
    (App, "앱의 로그인 뒤 이동 주소 변경", "Redirect address of an app changed"),
    (App, "로그인 유지 시간을 길게 늘리는 정책 변경", "Sign-in lifetime extended by a policy"),
    // AP-19
    (Ai, "AI 일괄 처리나 모델 학습의 사용량 급증", "Sharp rise of AI batch jobs or model training"),
    (Ai, "오래된 AI 보조 키로 계속 접속", "Old second key of an AI service still used"),
    (Ai, "AI Foundry 연결의 접속 정보를 한꺼번에 조회", "Many AI Foundry connection secrets read at once"),
    (Ai, "지웠던 AI 리소스를 다시 살림", "Deleted AI resource restored"),
    (Ai, "여러 지역에 나누어 AI 용량 확보", "AI capacity spread over several regions"),
    (Ai, "AI 검색을 거쳐 내부 문서가 새는 움직임", "Internal documents leaking through AI search"),
    (Ai, "AI 콘텐츠 필터 약화", "AI content filter weakened"),
    (Ai, "머신러닝 서버 외부 공개 또는 접속 정보 조회", "Machine learning server opened, or its secrets read"),
    (Ai, "승인되지 않은 AI 모델 파일 실행", "Unapproved AI model file run"),
    (Ai, "다른 사용자의 AI 대화나 자료 열람", "AI chats or files of another user read"),
    (Ai, "키 접속을 다시 허용하는 중간 서비스 배치", "Proxy that allows key access again"),
    // AP-20
    (Agent, "연결된 도구가 AI에 거꾸로 지시를 보냄", "Connected tool sent instructions back to the AI"),
    (Agent, "연결된 도구를 통한 서버의 비밀 파일 읽기", "Secret files of the server read through a tool"),
    (Agent, "이름이 비슷한 가짜 AI 도구", "Fake AI tool with a similar name"),
    (Agent, "여러 AI 에이전트를 거쳐 권한 우회", "Rights bypassed through several AI agents"),
    (Agent, "AI의 기억에 잘못된 내용 심기", "False content planted in the memory of an AI"),
    (Agent, "AI 도구 설명 안에 숨은 지시", "Hidden instruction in the description of an AI tool"),
    (Agent, "웹 페이지를 통한 내 컴퓨터의 AI 도구 접속", "Web page reached an AI tool on a computer"),
    (Agent, "AI 실행 환경에서 내부 네트워크 탐색", "Internal network searched from an AI sandbox"),
    (Agent, "승인 화면의 설명과 실제 작업 내용이 다름", "Approval text differs from the actual change"),
    (Agent, "AI 답변에 섞인 실행 코드", "Active code inside an AI answer"),
    (Agent, "알림이 쏟아지는 동안 일어난 다른 침해", "Another intrusion hidden behind a flood of alerts"),
    // AP-21
    (Guard, "정책을 피하려고 구독을 잠시 옮김", "Subscription moved briefly to avoid policies"),
    (Guard, "구독 전체 관리 권한이 두 시간 넘게 켜짐", "Access to all subscriptions on for over two hours"),
    (Guard, "정책의 제외 범위 확대", "Policy now skips more resources"),
    (Guard, "정책의 자동 수정 계정 변경", "Account that repairs policy problems changed"),
    (Guard, "사용자 지정 역할에 지나치게 넓은 데이터 권한", "Custom role with far too broad data rights"),
    (Guard, "배포 스택의 변경 방지 해제", "Protection of a deployment stack removed"),
    (Guard, "관리자 역할을 켤 때의 승인이나 인증 완화", "Approval or MFA for administrator roles relaxed"),
    (Guard, "관리 범위 밖에 새 구독 생성", "New subscription outside the managed scope"),
    (Guard, "정책을 피하려고 리소스 태그 변경", "Resource tags changed to avoid a policy"),
    (Guard, "배포 스크립트로 외부 코드 실행", "Outside code run by a deployment script"),
    (Guard, "외부 테넌트에 관리 권한 위임", "Management access delegated to another tenant"),
    // AP-22
    (Remote, "가상 머신에서 원격 명령 실행", "Remote command run on a virtual machine"),
    (Remote, "가상 머신 콘솔이나 접속 링크 공유", "Console or access link of a virtual machine shared"),
    (Remote, "가상 머신 디스크 복사 링크 발급", "Copy link for a virtual machine disk issued"),
    (Remote, "웹앱 배포용 암호 조회", "Deployment password of a web app read"),
    (Remote, "Azure Functions 관리자 키 조회", "Administrator key of Azure Functions read"),
    (Remote, "Logic App에 외부 전송 단계 추가", "Step that sends data out added to a Logic App"),
    (Remote, "컨테이너에서 원격 명령 실행", "Remote command run in a container"),
    (Remote, "Azure 서비스 예외로 Key Vault 방화벽을 지나 접속", "Key Vault firewall passed as a trusted Azure service"),
    (Remote, "Automation에 저장된 암호 꺼내기", "Stored passwords of Automation read"),
    (Remote, "사내 서버의 관리 ID로 클라우드에 접속", "Cloud reached with the identity of an on-premises server"),
    (Remote, "빌드가 없는 시간에 빌드 서버의 접속 정보 조회", "Credentials of a build server read outside a build"),
    // AP-23
    (Data, "스토리지 접근 링크를 많이 또는 길게 발급", "Many or long-lived storage access links issued"),
    (Data, "스토리지를 잠깐 외부에 공개", "Storage opened to the public for a short time"),
    (Data, "데이터 암호화에 쓰는 키 사용 중지", "Key that encrypts data disabled"),
    (Data, "데이터베이스를 모든 Azure 주소에 허용", "Database open to every Azure address"),
    (Data, "SQL 관리자 교체 또는 암호 로그인 다시 허용", "SQL administrator replaced, or passwords allowed again"),
    (Data, "Cosmos DB 키 조회와 대량 읽기", "Cosmos DB keys and much of its data read"),
    (Data, "Service Bus 또는 Event Hubs 최상위 키 조회", "Top key of Service Bus or Event Hubs read"),
    (Data, "암호화 없는 Redis 접속 또는 키 노출", "Redis without encryption, or its key exposed"),
    (Data, "백업 보호 해제 또는 백업 삭제", "Backup protection turned off, or backups deleted"),
    (Data, "데이터 통합 작업으로 외부에 데이터 전송", "Data sent out by a data integration job"),
    (Data, "컨테이너 레지스트리 관리자 계정 켜기 또는 이미지 덮어쓰기", "Registry administrator turned on, or image overwritten"),
    // AP-24
    (Network, "다른 구독의 프라이빗 엔드포인트 연결 승인", "Private endpoint of another subscription approved"),
    (Network, "다른 조직의 네트워크와 연결", "Network connected to another organization"),
    (Network, "잠깐 열린 방화벽 규칙", "Firewall rule opened for a short time"),
    (Network, "방화벽을 거치지 않도록 경로 변경", "Route changed to go around the firewall"),
    (Network, "DNS로 데이터를 내보내는 움직임", "Data sent out through DNS"),
    (Network, "웹 방화벽이 차단하지 않도록 변경", "Web firewall no longer blocks"),
    (Network, "승인되지 않은 외부 스토리지로 데이터 전송", "Data sent to a storage account outside"),
    (Network, "없앤 공용 IP를 가리키는 DNS 기록", "DNS record that points to a released public IP"),
    (Network, "VPN에 새 인증서 추가", "New certificate added to a VPN"),
    (Network, "API 게이트웨이가 요청을 다른 곳에도 전송", "API gateway sends requests to another place too"),
    (Network, "IPv6 네트워크 규칙 없음", "No network rules for IPv6"),
    // AP-25
    (Logs, "진단 로그 일부 끄기", "Some diagnostic logs turned off"),
    (Logs, "특정 계정의 로그만 버리도록 변경", "Logs of certain accounts dropped"),
    (Logs, "경보 규칙 끄기 또는 자동으로 닫기", "Alert rule turned off or closed automatically"),
    (Logs, "로그 보존 기간 단축 또는 로그 삭제", "Log retention shortened, or logs deleted"),
    (Logs, "진단 로그를 다른 구독으로 보내도록 변경", "Diagnostic logs sent to another subscription"),
    (Logs, "서버의 보안 프로그램 삭제 또는 신호 끊김", "Security agent of a server removed or silent"),
    (Logs, "감시하지 않는 로그 저장소로 보내도록 변경", "Logs sent to a workspace that nobody monitors"),
    (Logs, "작업 시간 중 계획에 없던 리소스 변경", "Unplanned resource changed during a change window"),
    (Logs, "많은 변경을 한 번에 또는 천천히 나누어 실행", "Many changes at once, or slowly over days"),
    (Logs, "Defender for Cloud 요금제 낮춤", "Defender for Cloud plan lowered"),
    (Logs, "데이터 접근 로그가 켜져 있지 않음", "Data access is not logged"),
    // AP-26
    (Deploy, "AKS 관리자 자격 증명 조회", "AKS admin credential read"),
    (Deploy, "AKS 앱의 관리 ID 바꿔치기", "Identity of an AKS app replaced"),
    (Deploy, "AKS에 외부로 연결되는 검사 서비스 등록", "Outside webhook registered in AKS"),
    (Deploy, "권한이 큰 컨테이너의 비밀값 읽기", "Secrets read by a powerful container"),
    (Deploy, "Terraform 상태 파일의 비밀값 열람", "Secrets in a Terraform state file read"),
    (Deploy, "운영 배포의 승인 절차 해제", "Approval for production deployments removed"),
    (Deploy, "같은 이름의 가짜 패키지 내려받기", "Fake package with the same name downloaded"),
    (Deploy, "여러 구독에 GPU 서버 대량 생성", "Many GPU servers created across subscriptions"),
    (Deploy, "메일이나 메시지 대량 발송 권한 악용", "Misuse of a right to send mail in bulk"),
    (Deploy, "Marketplace 유료 상품 구매", "Paid product bought in the Marketplace"),
    (Deploy, "배포 원본 저장소 주소 변경", "Source repository of a deployment changed"),
    // AP-27
    (Spread, "짧은 시간에 여러 구독에서 이어진 작업", "Actions across several subscriptions in a short time"),
    (Spread, "구독을 다른 조직으로 옮기려는 시도", "Attempt to move a subscription to another organization"),
    (Spread, "시험용 네트워크와 운영 네트워크 연결", "Test network connected to production"),
    (Spread, "여러 구독의 정책이 한꺼번에 달라짐", "Policies of many subscriptions changed at once"),
    (Spread, "끝나는 날이 없거나 너무 긴 정책 예외", "Policy exemption without an end or far too long"),
    (Spread, "여러 서비스의 키를 잇달아 조회", "Keys of several services read in a row"),
    (Spread, "승인되지 않은 지역에 리소스 생성", "Resources created in a region that is not approved"),
    (Spread, "차단한 설정을 곧바로 되돌림", "Block undone shortly after it was set"),
    (Spread, "짧은 시간에 많은 리소스 삭제", "Many resources deleted in a short time"),
    (Spread, "비상용 계정으로 로그인", "Sign-in with an emergency account"),
    (Spread, "사용 중지된 계정에 남은 권한이나 활동", "Disabled account with rights or activity left"),
    // AP-28
    (Outage, "곧 끝나는 인증서나 비밀값", "Certificate or secret that ends soon"),
    (Outage, "구독 할당량이나 IP 주소가 거의 다 참", "Quota or addresses nearly used up"),
    (Outage, "외부로 나가는 연결 수가 부족해질 위험", "Outbound connections may run out"),
    (Outage, "Azure 상태 확인 신호를 막는 네트워크 규칙", "Network rule blocks the Azure health probe"),
    (Outage, "Key Vault 접속 제한으로 앱 연결이 끊길 위험", "Apps may lose their Key Vault"),
    (Outage, "프라이빗 DNS 영역의 네트워크 연결 부족", "Private DNS zone without a network link or a second server"),
    (Outage, "재해 복구용 환경의 설정이 운영과 다름", "Recovery site differs from production"),
    (Outage, "AKS 버전 지원 종료 또는 업데이트가 막히는 설정", "AKS version out of support, or updates blocked"),
    (Outage, "읽기 전용 잠금 때문에 자동 작업이 막힐 위험", "Read-only lock may stop automatic work"),
    (Outage, "구독의 지출 한도나 크레딧이 곧 끝남", "Spending limit or credit ends soon"),
    (Outage, "요청이 너무 많아 데이터 서비스가 거부하기 시작함", "Data service refuses requests because there are too many"),
    // AP-29
    (Network, "Front Door를 거치지 않고 앱에 바로 접속 가능", "App reachable without Front Door"),
    (Guard, "배포 슬롯의 보안 설정이 운영보다 약함", "Deployment slot less protected than production"),
    (Guard, "웹앱 배포용 암호 로그인이나 FTP 다시 켜짐", "Password sign-in or FTP turned on for a web app"),
    (Deploy, "웹앱이 외부 주소의 코드를 실행하도록 변경", "Web app runs code from an outside address"),
    (Network, "없는 리소스를 가리키는 도메인 기록", "Domain record that points to a deleted resource"),
    (Data, "스토리지에 SFTP나 별도 계정 접속 켜짐", "SFTP or local users turned on for storage"),
    (Data, "스토리지의 웹사이트 공개 기능 켜짐", "Public website turned on for storage"),
    (Data, "이벤트를 외부 주소로도 보내도록 등록", "Events also sent to an outside address"),
    (Data, "암호화 키 여러 개를 한꺼번에 중지하거나 삭제", "Several encryption keys disabled or deleted at once"),
    (Guard, "백업 저장소의 추가 승인 절차 해제", "Second approval for a backup vault removed"),
    (Network, "AKS 관리 주소가 모든 인터넷 주소에 열림", "AKS management address open to the whole internet"),
    // AP-30
    (Loop, "자동 조치가 같은 변경을 계속 되풀이", "Automation repeats the same change"),
    (Loop, "쏟아지는 승인 요청에 섞인 위험한 변경", "Risky change among a flood of approval requests"),
    (Loop, "에이전트가 요청한 사람의 권한 밖에서 변경", "Agent changed something beyond the rights of the person"),
    (Loop, "에이전트 대화에 다른 사용자의 내용이 섞임", "Agent session mixed with content of another user"),
    (Logs, "보안 기록이 30분 넘게 늦게 도착", "Security records arrive over 30 minutes late"),
];

#[derive(Clone, Copy)]
enum Account {
    Guessing,
    Taken,
    Bypass,
    Directory,
    AppSecret,
    Files,
}
use Account::*;

const fn account_risk(kind: Account) -> [Pair; 2] {
    match kind {
        Guessing => [
            ("암호를 맞춰 보거나 로그인을 막으려는 시도가 이어졌습니다.", "Someone kept guessing passwords or tried to block sign-ins."),
            ("그 뒤에 성공한 로그인이 있는지 확인하고, 시도한 주소를 막으세요.", "Check whether a sign-in worked afterwards, and block the address."),
        ],
        Taken => [
            ("다른 사람이 이 계정을 쓰고 있을 수 있습니다.", "Someone else may be using this account."),
            ("계정 주인에게 확인하고, 아니면 로그인을 모두 끊고 암호를 바꾸세요.", "Ask the owner of the account. If it was someone else, end all sessions and change the password."),
        ],
        Bypass => [
            ("다단계 인증이나 로그인 정책의 보호를 받지 않는 로그인입니다.", "This sign-in is not protected by MFA or by the sign-in policies."),
            ("계정 주인이 한 로그인인지 확인하고, 이 방식의 로그인을 정책으로 막으세요.", "Ask the owner of the account, and block this kind of sign-in with a policy."),
        ],
        Directory => [
            ("디렉터리의 권한이나 보호 설정이 바뀌어 계정이 위험해질 수 있습니다.", "Rights or protections of the directory changed, which can put accounts at risk."),
            ("승인된 작업인지 확인하고, 아니면 되돌리고 작업한 계정을 잠그세요.", "Check that it was approved. If not, undo it and block the account that did it."),
        ],
        AppSecret => [
            ("앱의 비밀값이 새어 나가 다른 곳에서 쓰이고 있을 수 있습니다.", "The secret of an app may have leaked and be used elsewhere."),
            ("앱의 비밀값을 새로 만들고 이전 비밀값을 지우세요.", "Create a new secret for the app and delete the old one."),
        ],
        Files => [
            ("계정이 메일이나 파일을 평소와 다르게 다뤘습니다.", "The account handled mail or files in an unusual way."),
            CHECK_ACCOUNT,
        ],
    }
}

/// The words for the name of an account rule, such as `entra-mfa-fatigue`. The longest name wins.
pub(super) fn account_texts(rule: &str) -> [Pair; 3] {
    let known = ACCOUNT_RULES.iter().filter(|(name, ..)| rule.starts_with(name)).max_by_key(|(name, ..)| name.len());
    let (title, kind) = known.map_or((("계정의 위험한 활동", "Risky activity of an account"), Taken), |(_, kind, ko, en)| ((*ko, *en), *kind));
    let [what, next] = account_risk(kind);
    [title, what, next]
}

#[rustfmt::skip]
const ACCOUNT_RULES: [(&str, Account, &str, &str); 78] = [
    ("entra-account-burst", Guessing, "계정을 겨냥한 시도가 짧은 시간에 몰림", "Many attempts against accounts in a short time"),
    ("entra-distributed-account-burst", Guessing, "여러 곳에서 계정을 겨냥한 시도가 몰림", "Many attempts against accounts from many places"),
    ("entra-account-cluster", Taken, "같은 도구로 여러 계정에 로그인", "One tool signed in to several accounts"),
    ("entra-account-compromised", Taken, "침해가 확인된 계정", "Account confirmed as compromised"),
    ("entra-admin-off-network", Directory, "회사 네트워크 밖에서 한 디렉터리 변경", "Directory changed from outside the company network"),
    ("entra-app-cred", Directory, "앱에 비밀값 추가", "Secret added to an app"),
    ("entra-attacker-ip-return", Taken, "암호를 맞춰 보던 주소에서 로그인 성공", "Sign-in from an address that had guessed passwords"),
    ("entra-auth-policy", Directory, "조직 전체의 로그인 정책 변경", "Sign-in policy of the organization changed"),
    ("entra-batch-relogin", Taken, "한 주소에서 여러 계정이 잇달아 로그인", "Several accounts signed in from one address in a row"),
    ("entra-blocked-address-success", Taken, "정책이 막는 주소에서 로그인 성공", "Sign-in from an address that the policy blocks"),
    ("entra-blocked-loc", Bypass, "차단한 지역에서 로그인", "Sign-in from a blocked place"),
    ("entra-breakout", Taken, "여러 번 실패한 뒤 로그인 성공", "Sign-in worked after many failures"),
    ("entra-post-denial-breakout", Taken, "여러 번 실패한 뒤 로그인 성공", "Sign-in worked after many failures"),
    ("entra-ca-block-burst", Guessing, "로그인 정책에 막힌 시도가 이어짐", "Sign-ins blocked by a policy again and again"),
    ("entra-ca-policy", Directory, "로그인 정책 변경", "Sign-in policy changed"),
    ("entra-cog-token", Bypass, "AI 서비스에 쓰는 로그인 정보 발급", "Sign-in for AI services issued"),
    ("entra-compromised-dismissed", Directory, "침해된 계정의 위험 표시 해제", "Risk of a compromised account dismissed"),
    ("entra-contained-account-enabled", Directory, "공격 때문에 막은 계정을 다시 켬", "Account blocked after an attack was switched on again"),
    ("entra-cross-tenant-policy", Directory, "다른 조직과의 접근 설정 변경", "Access settings with other organizations changed"),
    ("entra-device-code", Bypass, "기기 코드로 로그인", "Sign-in with a device code"),
    ("entra-device-code-burst", Guessing, "기기 코드 로그인 시도가 이어짐", "Repeated attempts to sign in with a device code"),
    ("entra-dismissed-risk", Taken, "위험 표시를 해제한 계정의 침해 의심", "Account suspected again after its risk was dismissed"),
    ("entra-distributed-spray", Guessing, "여러 주소에서 암호를 맞춰 보는 시도", "Passwords guessed from many addresses"),
    ("entra-distributed-spray-valid-pwd", Taken, "맞는 암호를 넣었지만 다단계 인증에서 막힌 시도", "Right password, stopped by MFA"),
    ("entra-domain-federation", Directory, "도메인의 로그인 방식 변경", "Sign-in method of a domain changed"),
    ("entra-high-risk", Taken, "Entra ID가 위험하다고 본 로그인", "Sign-in that Entra ID rates as risky"),
    ("entra-risk", Taken, "Entra ID가 위험하다고 본 로그인", "Sign-in that Entra ID rates as risky"),
    ("entra-risk-dismissal-burst", Directory, "여러 계정의 위험 표시를 한꺼번에 해제", "Risk of many accounts dismissed at once"),
    ("entra-impossible-travel", Taken, "짧은 시간에 멀리 떨어진 곳에서 로그인", "Sign-ins from places too far apart"),
    ("entra-ip-spray", Guessing, "한 주소에서 여러 계정의 암호를 맞춰 보는 시도", "Passwords of many accounts guessed from one address"),
    ("entra-password-spray", Guessing, "여러 계정의 암호를 맞춰 보는 시도", "Passwords of many accounts guessed"),
    ("entra-ip-spray-compromise", Taken, "암호를 맞춰 보던 주소에서 로그인 성공", "Sign-in from an address that had guessed passwords"),
    ("entra-spray-compromise", Taken, "암호를 맞춰 보던 주소에서 로그인 성공", "Sign-in from an address that had guessed passwords"),
    ("entra-ip-spray-valid-pwd-mfa", Taken, "맞는 암호를 넣었지만 다단계 인증에서 막힌 시도", "Right password, stopped by MFA"),
    ("entra-legacy-auth-success", Bypass, "오래된 메일 방식으로 암호만 써서 로그인", "Password-only sign-in through an old mail protocol"),
    ("entra-lockout-dos", Guessing, "여러 계정을 잠기게 하는 시도", "Attempts that lock many accounts"),
    ("entra-mass-account-enable", Directory, "여러 계정을 한꺼번에 켬", "Many accounts switched on at once"),
    ("entra-mass-app-mutation", Directory, "여러 앱을 한꺼번에 변경", "Many apps changed at once"),
    ("entra-mass-user-delete", Directory, "여러 사용자를 한꺼번에 삭제", "Many users deleted at once"),
    ("entra-mass-user-restore", Directory, "삭제한 사용자를 한꺼번에 복원", "Many deleted users restored at once"),
    ("entra-mfa-block", Bypass, "다단계 인증에 막힌 뒤 암호만으로 로그인", "Password-only sign-in after MFA stopped it"),
    ("entra-mfa-delete", Directory, "인증 수단 삭제", "Sign-in method deleted"),
    ("entra-mfa-fatigue", Guessing, "다단계 인증 요청을 되풀이해 보냄", "Repeated MFA requests to one person"),
    ("entra-mfa-fatigue-compromise", Taken, "되풀이된 다단계 인증 요청 뒤 로그인 성공", "Sign-in worked after repeated MFA requests"),
    ("entra-mfa-removal-burst", Directory, "여러 사용자의 인증 수단을 한꺼번에 삭제", "Sign-in methods of many users deleted at once"),
    ("entra-mfa-xcountry-jump", Taken, "다단계 인증 뒤 곧바로 다른 나라에서 로그인", "Sign-in from another country right after MFA"),
    ("entra-mfaless-ai", Bypass, "다단계 인증 없이 AI 앱에 로그인", "Sign-in to an AI app without MFA"),
    ("entra-off-nat-admin", Directory, "회사 네트워크 밖에서 한 관리 작업", "Administrator work from outside the company network"),
    ("entra-owner-then-secret", Directory, "앱의 소유자가 된 뒤 비밀값 추가", "Secret added after becoming owner of an app"),
    ("entra-parallel-client", Taken, "같은 순간에 서로 다른 기기에서 로그인", "Sign-ins from different devices at the same moment"),
    ("entra-persistence-after-signin", Taken, "수상한 로그인 뒤 다시 들어올 방법을 만듦", "Way back in created after a suspicious sign-in"),
    ("entra-pim-permanent-role", Directory, "항상 켜져 있는 관리자 역할 부여", "Administrator role given for good"),
    ("entra-prior-ioc", Taken, "공격에 쓰인 적이 있는 주소의 활동", "Activity from an address known from an attack"),
    ("entra-proxy-pool-takeover", Taken, "주소를 계속 바꾸며 로그인", "Sign-ins with an ever changing address"),
    ("entra-return-after-response", Taken, "조치한 뒤에 다시 들어온 로그인", "Attacker signed in again after the response"),
    ("entra-ropc-bypass", Bypass, "다단계 인증을 피해 암호만으로 로그인", "Password-only sign-in that avoids MFA"),
    ("entra-single-factor", Bypass, "암호만으로 로그인", "Password-only sign-in"),
    ("entra-xtenant-ropc-bypass", Bypass, "암호만으로 다른 조직에 로그인", "Password-only sign-in into another organization"),
    ("entra-script-ua", Bypass, "사람 계정으로 스크립트가 로그인", "Script signed in with the account of a person"),
    ("entra-sensitive-token", Bypass, "암호만으로 중요한 서비스의 로그인 정보 발급", "Password-only sign-in to an important service"),
    ("entra-sp-", AppSecret, "앱 계정의 평소와 다른 로그인", "Unusual sign-in of an app"),
    ("entra-sp-expired-secret", AppSecret, "기간이 끝난 앱 비밀값으로 로그인 시도", "Sign-in with an ended app secret"),
    ("entra-sp-revoked-secret", AppSecret, "폐기한 앱 비밀값으로 로그인 시도", "Sign-in with a revoked app secret"),
    ("entra-user-bruteforce", Guessing, "한 계정의 암호를 계속 맞춰 보는 시도", "Password of one account guessed again and again"),
    ("ual-bec-rule", Files, "메일함 자동 전달 규칙 변경", "Mail forwarding rule changed"),
    ("ual-cred-fail", Guessing, "암호를 계속 틀리는 로그인 시도", "Repeated sign-ins with a wrong password"),
    ("ual-entra-cred", Directory, "앱에 비밀값 추가", "Secret added to an app"),
    ("ual-ephemeral-secret", Directory, "앱 비밀값을 만들고 곧바로 삭제", "App secret created and deleted shortly after"),
    ("ual-temp-secret", Directory, "앱에 임시 비밀값 추가", "Temporary secret added to an app"),
    ("ual-ip-spray", Guessing, "한 주소에서 여러 계정의 암호를 맞춰 보는 시도", "Passwords of many accounts guessed from one address"),
    ("ual-mfa-tamper", Directory, "인증 수단 변경", "Sign-in method changed"),
    ("ual-oauth", Directory, "앱에 권한 허용", "App given access"),
    ("ual-role-esc", Directory, "디렉터리 관리자 역할 부여", "Directory administrator role given"),
    ("ual-", Files, "메일이나 파일의 평소와 다른 사용", "Unusual use of mail or files"),
    ("wave1-ca-drift", Directory, "로그인 정책이 꺼져 있거나 느슨함", "Sign-in policy off or weak"),
    ("wave1-auth", Directory, "조직의 로그인 허용 설정이 느슨함", "Weak sign-in settings of the organization"),
    ("wave1-oauth-grant", Directory, "앱에 넓은 권한이 허용되어 있음", "App with broad access"),
    ("wave1-risky-user", Taken, "Entra ID가 위험하다고 본 계정", "Account that Entra ID rates as risky"),
];

#[cfg(test)]
pub(super) fn every_title() -> impl Iterator<Item = Pair> {
    let detectors = DETECTORS.iter().map(|(_, ko, en)| (*ko, *en));
    let paths = PATHS.iter().map(|(_, _, ko, en)| (*ko, *en));
    detectors.chain(paths).chain(ACCOUNT_RULES.iter().map(|(_, _, ko, en)| (*ko, *en)))
}
