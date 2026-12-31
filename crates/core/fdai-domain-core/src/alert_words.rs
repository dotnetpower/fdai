// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the alerts of the live checks say: what is wrong, on which resource, and what to do. Core writes new
//! alerts with it. The Console rewrites those that an earlier version stored with addresses and scores.
//!
//! The marks at the start of a title, such as `[FDAI HIGH][INV-02]`, stay. The rule switches read them, and
//! every place that shows a title leaves them out.
#![deny(clippy::all)]

mod acts;
mod listed;
mod stored;
mod threats;

use acts::{act, check};
pub use listed::{listed_finding, ListedFinding};
pub use stored::{words_of_end, words_of_stored};

/// The parts of a body are joined with this.
pub const PART: &str = " | ";
const TARGET: (&str, &str) = ("대상: ", "Resource: ");
const ACCOUNT: (&str, &str) = ("계정: ", "Account: ");
const NEXT: (&str, &str) = ("할 일: ", "To do: ");
const PATH: (&str, &str) = ("경로: ", "Path: ");
const ADDRESS: (&str, &str) = ("IP 주소: ", "IP address: ");
const OPERATION: (&str, &str) = ("작업 이름: ", "Operation: ");

/// Korean and English.
type Pair = (&'static str, &'static str);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertWords {
    pub title_ko: String,
    pub title_en: String,
    pub body_ko: String,
    pub body_en: String,
}

/// What a check found. `gap` is a key of [`texts`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Told<'a> {
    pub gap: &'a str,
    pub target: &'a str,
    pub actor: &'a str,
    /// Other resources with a gap of the same check.
    pub others: usize,
    /// The resources from the open one to the important one.
    pub path: &'a str,
    pub address: &'a str,
    /// The name of the act in Azure, for one without words.
    pub operation: &'a str,
}

/// Title, what is wrong, and what to do.
fn texts(gap: &str) -> Option<[Pair; 3]> {
    Some(match gap {
        "open_to_internet" => [
            ("인터넷에서 바로 접속할 수 있는 중요 리소스", "Important resource open to the internet"),
            ("중요한 리소스가 인터넷에 열려 있어 누구나 접속을 시도할 수 있습니다.", "An important resource is open to the internet, so anyone can try to connect."),
            ("인터넷에서 들어오는 접속을 막고 필요한 네트워크만 허용하세요.", "Block access from the internet and allow only the networks that need it."),
        ],
        "open_network" => [
            ("공용 네트워크 접속이 켜진 중요 리소스", "Important resource with public network access"),
            ("중요한 리소스의 공용 네트워크 접속이 켜져 있습니다. 접속하려면 로그인이 필요하지만 외부에서 시도할 수 있습니다.", "Public network access is on. A sign-in is still needed, but anyone outside can try."),
            ("프라이빗 엔드포인트를 연결한 뒤 공용 네트워크 접속을 끄세요.", "Connect a private endpoint, then turn off public network access."),
        ],
        "reachable" => [
            ("외부에 열린 곳을 거쳐 닿을 수 있는 중요 리소스", "Important resource within reach from outside"),
            ("외부에 열린 다른 리소스를 거쳐 이 중요한 리소스까지 닿을 수 있습니다.", "This important resource can be reached through another one that is open to the outside."),
            ("열린 리소스의 외부 접속을 막고, 그 리소스에 준 권한을 줄이세요.", "Close the open resource and reduce the permissions that it has."),
        ],
        "standing_admin" => [
            ("항상 켜져 있는 관리자 권한", "Administrator rights that are always on"),
            ("다른 사람의 권한까지 바꿀 수 있는 역할이 항상 켜져 있습니다.", "A role that can change the rights of others is always active."),
            ("꼭 필요한 계정만 남기고, 나머지는 PIM에서 필요할 때만 켜도록 바꾸세요.", "Keep only the accounts that need it, and let the others activate it in PIM when needed."),
        ],
        "rights_raised" => [
            ("관리자 권한이 새로 주어짐", "Administrator rights were given"),
            ("다른 사람의 권한까지 바꿀 수 있는 권한이 방금 주어졌습니다.", "Someone just received rights that can change the rights of others."),
            ("승인된 작업인지 확인하고, 아니면 권한을 바로 회수하세요.", "Check that it was approved. If not, remove the rights at once."),
        ],
        "exposed_or_admin" => [
            ("외부에 열린 중요 리소스 또는 항상 켜진 관리자 권한", "Open important resource, or administrator rights that are always on"),
            ("중요한 리소스가 외부에 열려 있거나, 권한을 바꿀 수 있는 역할이 항상 켜져 있습니다.", "An important resource is open to the outside, or a role that can change rights is always active."),
            ("외부 접속 설정과 구독의 소유자 권한을 확인하세요.", "Check the network access and who owns the subscription."),
        ],
        "purge_off" => [
            ("Key Vault 영구 삭제 방지 꺼짐", "Key Vault purge protection is off"),
            ("Key Vault의 영구 삭제 방지가 꺼져 있어, 지운 키와 비밀값을 되살리지 못할 수 있습니다.", "Purge protection is off, so deleted keys and secrets may be lost for good."),
            ("Key Vault의 속성에서 영구 삭제 방지를 켜세요. 한번 켜면 끌 수 없습니다.", "Turn on purge protection in the properties of the Key Vault. It cannot be turned off again."),
        ],
        "no_lock" => [
            ("삭제 잠금 없음", "No delete lock"),
            ("중요한 리소스에 삭제 잠금이 없어 실수로 지워질 수 있습니다.", "An important resource has no delete lock, so it can be deleted by mistake."),
            ("리소스의 잠금 메뉴에서 삭제 잠금을 추가하세요.", "Add a delete lock under Locks of the resource."),
        ],
        "records_changeable" => [
            ("감사 기록을 지울 수 있는 저장소", "Storage whose records can be deleted"),
            ("감사 기록을 두는 저장소의 변경 방지가 잠겨 있지 않아, 기록을 고치거나 지울 수 있습니다.", "The immutability policy of this storage is not locked, so records can be changed or deleted."),
            ("저장소의 변경 불가능한 저장소 정책을 만들고 잠그세요. 잠그면 보존 기간을 줄일 수 없습니다.", "Create an immutability policy and lock it. After that the retention time cannot be shortened."),
        ],
        "deletion_unprotected" => [
            ("삭제 방지 설정 부족", "Deletion protection is missing"),
            ("삭제를 막는 설정이 부족해, 지워지면 되살리지 못할 수 있습니다.", "Settings that prevent a deletion are missing, so a deleted resource may be lost for good."),
            ("삭제 잠금을 추가하고, Key Vault라면 영구 삭제 방지도 켜세요.", "Add a delete lock. For a Key Vault, turn on purge protection too."),
        ],
        "keys_allowed" => [
            ("암호와 공유 키 접속 허용", "Passwords and shared keys are accepted"),
            ("Entra ID 대신 암호나 공유 키로 접속할 수 있어, 키가 새어 나가면 바로 쓰일 수 있습니다.", "Passwords or shared keys are accepted besides Entra ID, so a leaked key works at once."),
            ("키를 쓰는 앱을 Entra ID 인증으로 바꾼 뒤 암호와 공유 키 접속을 끄세요.", "Move the apps that use a key to Entra ID, then turn off passwords and shared keys."),
        ],
        "several_identities" => [
            ("한 리소스에 관리 ID 여러 개", "Several managed identities on one resource"),
            ("한 리소스에 관리 ID가 여러 개 연결되어 있어, 침해되면 여러 권한이 함께 노출됩니다.", "Several managed identities are attached, so an intruder would get all of their rights at once."),
            ("관리 ID를 하나만 남기고 필요한 권한만 주세요.", "Keep one managed identity with only the rights that it needs."),
        ],
        "identity_weak" => [
            ("느슨한 인증 설정", "Weak sign-in settings"),
            ("암호나 공유 키 접속이 허용되어 있거나, 한 리소스에 관리 ID가 여러 개 연결되어 있습니다.", "Passwords or shared keys are accepted, or several managed identities share one resource."),
            ("Entra ID 인증으로 바꾸고 관리 ID는 하나만 남기세요.", "Move to Entra ID sign-in and keep one managed identity."),
        ],
        "log_limit_reached" => [
            ("로그 수집이 멈춤", "Logs are no longer collected"),
            ("하루 수집 한도에 닿아 로그가 더 쌓이지 않습니다. 그동안의 일은 기록되지 않습니다.", "The daily limit was reached, so nothing is recorded any more."),
            ("한도를 늘리고, 로그가 갑자기 늘어난 이유를 확인하세요.", "Raise the limit and find out why the logs grew."),
        ],
        "policy_deleted" => [
            ("보안 정책 할당 삭제", "Security policy assignment deleted"),
            ("잘못된 설정을 막던 Azure Policy 할당이 삭제되었습니다.", "An Azure Policy assignment that prevented wrong settings was deleted."),
            ("승인된 작업인지 확인하고, 아니면 정책을 다시 할당하세요.", "Check that it was approved. If not, assign the policy again."),
        ],
        "lock_deleted" => [
            ("삭제 잠금 해제", "Delete lock removed"),
            ("리소스를 지우지 못하게 하던 잠금이 없어졌습니다. 이어서 삭제가 일어날 수 있습니다.", "A lock that prevented a deletion was removed. A deletion can follow."),
            ("승인된 작업인지 확인하고, 아니면 잠금을 다시 추가하세요.", "Check that it was approved. If not, add the lock again."),
        ],
        "defender_off" => [
            ("Defender for Cloud 꺼짐", "Defender for Cloud is off"),
            ("이 구독에 켜진 Defender for Cloud 보호 요금제가 없어 공격을 알아채기 어렵습니다.", "No Defender for Cloud plan is on in this subscription, so attacks are hard to notice."),
            ("Defender for Cloud의 환경 설정에서 필요한 보호 요금제를 켜세요. 비용이 늘어납니다.", "Turn on the plans that you need in the environment settings of Defender for Cloud. They cost extra."),
        ],
        "policy_off" => [
            ("Azure Policy 적용 안 됨", "No Azure Policy in force"),
            ("이 구독에 적용 중인 Azure Policy가 없어 위험한 설정을 미리 막지 못합니다.", "No Azure Policy is in force in this subscription, so risky settings are not prevented."),
            ("필요한 기본 정책을 구독에 할당하세요.", "Assign the basic policies to the subscription."),
        ],
        "log_limit" => [
            ("보안 로그 하루 수집량 제한", "Security logs have a daily limit"),
            ("로그 저장소에 하루 수집 한도가 있어, 한도에 닿으면 그 뒤의 일이 기록되지 않습니다.", "The log workspace has a daily limit. After it is reached, nothing is recorded."),
            ("한도를 없애거나 보안 로그를 전용 저장소로 나누세요. 수집량이 늘면 비용도 늘어납니다.", "Remove the limit or move security logs to a workspace of their own. More data costs more."),
        ],
        "watch_weak" => [
            ("보안 감시 설정 부족 또는 변경", "Security monitoring is weak or was changed"),
            ("Defender for Cloud, Azure Policy, 로그 수집, 삭제 잠금 가운데 하나가 꺼져 있거나 바뀌었습니다.", "Defender for Cloud, Azure Policy, the log collection, or a delete lock is off or was changed."),
            ("최근에 바뀐 설정이 있는지 확인하고, 꺼진 보호 기능을 켜세요.", "Check what changed lately and turn the protection on again."),
        ],
        "open_outbound" => [
            ("인터넷으로 나가는 통신 제한 없음", "Outbound traffic is not limited"),
            ("인터넷으로 나가는 통신에 제한이 없어, 침해되면 데이터가 밖으로 나갈 수 있습니다.", "Outbound traffic to the internet is not limited, so an intruder could send data out."),
            ("방화벽을 거치게 하고 필요한 주소만 허용하세요.", "Route it through a firewall and allow only the addresses that are needed."),
        ],
        "runner_unprotected" => [
            ("배포용 서버의 부팅 보호 꺼짐", "Build server without boot protection"),
            ("배포에 쓰는 가상 머신에 신뢰할 수 있는 시작이 켜져 있지 않아, 부팅 단계의 변조를 막지 못합니다.", "Trusted Launch is off on a virtual machine that deploys, so a change of its boot files goes unnoticed."),
            ("신뢰할 수 있는 시작을 켜세요. 다시 시작해야 하며, 1세대 가상 머신은 먼저 2세대로 바꿔야 합니다.", "Turn on Trusted Launch. It needs a restart, and a generation 1 machine must become generation 2 first."),
        ],
        "unsigned_image" => [
            ("서명되지 않은 이미지 배포", "Unsigned image deployed"),
            ("누가 만들었는지 확인되지 않은 컨테이너 이미지가 배포되었습니다.", "A container image was deployed without proof of who built it."),
            ("이미지의 출처를 확인하고, 모르는 이미지면 이전 버전으로 되돌리세요.", "Check where the image comes from. If nobody knows it, go back to the earlier version."),
        ],
        "supply_weak" => [
            ("배포와 외부 통신 보호 부족", "Deployments or outbound traffic are not protected"),
            ("인터넷으로 나가는 통신이 열려 있거나, 배포용 서버나 이미지의 보호가 부족합니다.", "Outbound traffic is open, or a build server or image is not protected."),
            ("나가는 통신을 필요한 주소로 제한하고, 배포에 쓰는 서버와 이미지를 확인하세요.", "Limit outbound traffic to the addresses that are needed, and check the build servers and images."),
        ],
        "many_risky_acts" => [
            ("한 계정에서 위험한 작업이 이어짐", "Several risky actions of one account"),
            ("한 계정이 위험한 작업을 짧은 시간에 여러 번 했습니다.", "One account did several risky things in a short time."),
            CHECK_ACCOUNT,
        ],
        "cost_burst" => [
            ("비싼 리소스가 갑자기 늘어남", "Expensive resources were created suddenly"),
            ("비용이 많이 드는 리소스나 AI 모델이 짧은 시간에 여러 개 만들어졌습니다.", "Expensive resources or AI models were created within a short time."),
            ("누가 왜 만들었는지 확인하고, 필요 없으면 지우세요.", "Ask who created them and why, and delete what nobody needs."),
        ],
        "create_and_use" => [
            ("새로 만든 뒤 바로 사용량 급증", "Heavy use right after creation"),
            ("리소스를 만들거나 바꾼 직후 사용량이 크게 늘었습니다. 도용된 계정이 쓰는 방식과 비슷합니다.", "The use rose sharply right after something was created or changed, as with a stolen account."),
            CHECK_ACCOUNT,
        ],
        "unusual_place" => [
            ("쓰지 않던 지역이나 숨은 접근 수단", "Unused region or hidden way in"),
            ("평소 쓰지 않던 지역에 리소스가 생겼거나, 나중에 다시 들어올 수 있는 접근 수단이 만들어졌습니다.", "A resource appeared in a region that is not used, or someone created a way to come back later."),
            ("승인된 작업인지 확인하고, 아니면 만든 것을 지우고 계정을 잠그세요.", "Check that it was approved. If not, delete what was created and block the account."),
        ],
        "guardrail_bypass" => [
            ("보호 정책을 피하는 변경", "A change that avoids the protection"),
            ("정책 예외 등록, 할당량 늘리기, 보호 설정 삭제처럼 안전장치를 피하는 변경이 있었습니다.", "Someone added a policy exemption, raised a quota, or deleted a protection."),
            ("승인된 작업인지 확인하고, 아니면 되돌리세요.", "Check that it was approved. If not, undo it."),
        ],
        "fast_spread" => [
            ("1분 안에 여러 리소스를 잇달아 변경", "Many resources changed within a minute"),
            ("한 계정이나 자동화가 1분 안에 여러 리소스를 잇달아 바꿨습니다.", "One account or automation changed many resources within a minute."),
            ("예정된 자동화인지 확인하고, 아니면 멈추고 계정을 확인하세요.", "Check that it is a planned automation. If not, stop it and check the account."),
        ],
        "denied_then_in" => [
            ("거부가 이어진 뒤 성공한 접근", "Access that worked after many refusals"),
            ("접근이 여러 번 거부된 뒤 성공했거나, 거부가 평소보다 크게 늘었습니다.", "Access worked after many refusals, or far more attempts than usual were refused."),
            CHECK_ACCOUNT,
        ],
        "ransomware" => [
            ("랜섬웨어와 비슷한 작업 순서", "Actions that look like ransomware"),
            ("백업 삭제, 암호화 키 변경, 많은 데이터 쓰기처럼 랜섬웨어에서 보이는 작업이 이어졌습니다.", "Actions known from ransomware followed each other, such as deleting backups or changing encryption keys."),
            ("작업을 한 계정을 바로 확인하고, 백업이 남아 있는지 보세요.", "Check the account at once, and make sure that the backups still exist."),
        ],
        "unusual_run" => [
            ("평소와 다른 실행이나 자료 수집", "Unusual program or data collection"),
            ("평소와 다른 프로그램이 실행되었거나, 개인정보를 일정한 간격으로 읽는 움직임이 있습니다.", "An unusual program ran, or personal data is read at regular intervals."),
            ("실행된 내용과 계정을 확인하고, 모르는 작업이면 그 리소스를 격리하세요.", "Check what ran and by whom. If nobody knows it, isolate the resource."),
        ],
        "ai_leak" => [
            ("AI를 거친 정보 유출 시도", "Attempt to leak data through AI"),
            ("AI가 읽은 외부 내용에 숨은 지시가 있었고, 정보를 밖으로 보내려는 움직임이 이어졌습니다.", "Outside content that the AI read held hidden instructions, and an attempt to send data out followed."),
            ("해당 AI 작업을 멈추고, 밖으로 나간 정보가 있는지 확인하세요.", "Stop the AI task and check whether data left."),
        ],
        "linked_acts" => [
            ("한 계정의 여러 이상 행동이 연결됨", "Unusual actions of one account belong together"),
            ("한 계정이 서로 다른 곳에서 이상한 행동을 잇달아 했습니다. 하나씩은 약하지만 함께 보면 위험합니다.", "One account did unusual things in different places. Each one is weak, but together they are a risk."),
            CHECK_ACCOUNT,
        ],
        "new_account" => [
            ("이 구독에서 처음 보는 계정의 활동", "First activity of an account in this subscription"),
            ("이 구독에서 한 번도 보지 못한 계정이나 주소가 활동했습니다.", "An account or address that was never seen in this subscription was active."),
            CHECK_ACCOUNT,
        ],
        "watch_silent" => [
            ("보안 신호가 들어오지 않음", "A security signal stopped"),
            ("계속 들어와야 하는 보안 신호가 끊겨, 그동안의 일을 알 수 없습니다.", "A security signal that must arrive all the time has stopped, so events go unnoticed."),
            ("수집하는 연결과 권한이 그대로인지 확인하세요.", "Check that the collection still has its connection and its rights."),
        ],
        "machine_rhythm" => [
            ("기계처럼 일정한 간격의 반복 요청", "Requests at a steady, mechanical pace"),
            ("한 계정이 사람이 하기 어려운 일정한 간격으로 요청을 되풀이했습니다.", "One account repeated requests at a pace that no person keeps."),
            ("예정된 자동화인지 확인하고, 아니면 계정을 잠그세요.", "Check that it is a planned automation. If not, block the account."),
        ],
        "strange_chain" => [
            ("비밀 정보 접근 뒤 외부 통신이나 새 프로그램 실행", "Secrets read, then outside traffic or a new program"),
            ("비밀 정보나 권한에 접근한 일과 외부 통신, 새 프로그램 실행이 평소와 다르게 이어졌습니다.", "Access to secrets or rights was followed by outside traffic or a new program, which is unusual here."),
            CHECK_ACCOUNT,
        ],
        "exposed" => [
            ("인터넷에서 닿을 수 있는 중요 리소스", "Important resource within reach from the internet"),
            ("중요한 리소스에 인터넷에서 바로, 또는 다른 리소스를 거쳐 닿을 수 있습니다.", "An important resource can be reached from the internet, directly or through another one."),
            ("외부 접속을 막고, 이어진 리소스에 준 권한을 줄이세요.", "Block the access from outside and reduce the permissions on the way."),
        ],
        "rights_reachable" => [
            ("외부에 열린 곳에서 관리자 권한까지 이어짐", "Administrator rights within reach from outside"),
            ("외부에 열린 리소스가 침해되면 다른 사람의 권한까지 바꿀 수 있습니다.", "If the open resource is broken into, the rights of others can be changed."),
            ("열린 리소스에 준 역할을 줄이고, 외부 접속을 막으세요.", "Reduce the role of the open resource and block its access from outside."),
        ],
        "guard_removable" => [
            ("보안 규칙을 끌 수 있는 넓은 권한", "Rights that can switch off security rules"),
            ("이 리소스의 권한으로 구독의 보안 규칙을 약하게 만들 수 있습니다.", "The rights of this resource can weaken the security rules of the subscription."),
            ("필요한 권한만 남기고, 구독에 차단하는 Azure Policy를 할당하세요.", "Keep only the rights that it needs and assign Azure Policy rules that block."),
        ],
        "guard_change" => [
            ("평소와 다른 보안 설정 변경", "Unusual change of a security setting"),
            ("보안에 영향을 주는 설정이 평소와 다르게 바뀌었습니다.", "A setting that affects security was changed in an unusual way."),
            ("승인된 작업인지 확인하고, 아니면 되돌리세요.", "Check that it was approved. If not, undo it."),
        ],
        "guard_change_then_access" => [
            ("보안 설정을 바꾼 뒤 수상한 접근", "Suspicious access after a security setting was changed"),
            ("보안 설정이 바뀐 직후 데이터나 비밀값에 평소와 다르게 접근했습니다. 실제 침해일 수 있습니다.", "Right after a security setting was changed, data or secrets were accessed in an unusual way. This can be a real intrusion."),
            ("작업한 계정을 바로 막고, 바뀐 설정을 되돌린 뒤 접근한 내용을 확인하세요.", "Block the account at once, undo the change, and check what was accessed."),
        ],
        "decoy_used" => [
            ("미끼 자격 증명 사용", "Decoy credential used"),
            ("정상 작업에서는 쓰지 않는 미끼 자격 증명이나 주소가 사용되었습니다.", "A decoy credential or address that no normal work uses was used."),
            ("사용한 주체의 접근을 차단하고 같은 주체의 다른 활동을 확인하세요.", "Block the caller and check what else it did."),
        ],
        "prompt_attack" => [
            ("AI에 숨은 지시를 넣으려는 시도", "Attempt to slip instructions to an AI"),
            ("AI가 규칙을 어기도록 속이는 문장이 들어왔습니다.", "Text arrived that tries to make the AI break its rules."),
            ("AI가 실행한 내용을 확인하고, 콘텐츠 필터가 켜져 있는지 보세요.", "Check what the AI did, and make sure that its content filter is on."),
        ],
        "ai_created" => [
            ("승인되지 않은 AI 모델 여러 개 배포", "Several AI models deployed without approval"),
            ("승인 기록이 없는 AI 모델이 짧은 시간에 여러 개 만들어졌거나, 외부에 열린 채 만들어졌습니다.", "AI models without an approval were created within a short time, or were created open to the outside."),
            ("필요한 모델인지 확인하고, 아니면 배포를 삭제하세요.", "Check that the models are needed. If not, delete the deployments."),
        ],
        "ai_created_and_used" => [
            ("승인되지 않은 AI 모델을 만든 뒤 사용량 급증", "Unapproved AI model created and heavily used"),
            ("승인 기록이 없는 AI 모델을 만든 직후 사용량이 크게 늘었습니다. 도용된 계정이 쓰는 방식과 비슷합니다.", "The use rose sharply right after an unapproved AI model was created, as with a stolen account."),
            CHECK_ACCOUNT,
        ],
        "ai_loop" => [
            ("AI 에이전트가 같은 요청을 계속 되풀이", "AI agent repeats its requests"),
            ("AI 모델을 만든 직후 요청이 크게 늘었습니다. 에이전트가 잘못 동작하고 있을 수 있습니다.", "Requests rose sharply right after an AI model was created. An agent may not work as intended."),
            ("에이전트를 멈추고 최근에 바뀐 설정을 확인하세요.", "Stop the agent and check what changed lately."),
        ],
        "ai_use_burst" => [
            ("AI 사용량 급증", "Sharp rise in the use of AI"),
            ("AI 요청이 평소보다 크게 늘었습니다. 비용도 함께 늘어납니다.", "AI requests rose far above the usual amount, and so does the cost."),
            ("계획된 사용인지 확인하고, 아니면 사용한 앱이나 계정의 접근을 막으세요.", "Check that the use was planned. If not, block the app or the account."),
        ],
        "ai_misuse" => [
            ("AI 서비스의 평소와 다른 생성이나 사용", "Unusual creation or use of an AI service"),
            ("승인되지 않은 AI 모델이 만들어졌거나 AI 사용량이 크게 늘었습니다.", "An unapproved AI model was created, or the use of AI rose sharply."),
            ("계획된 작업인지 확인하고, 아니면 배포를 삭제하고 계정을 막으세요.", "Check that it was planned. If not, delete the deployment and block the account."),
        ],
        ACCOUNT_ATTACK => [
            ("진행 중인 계정 공격", "Attack on an account in progress"),
            ("한 계정을 노린 공격이 여러 단계로 이어지고 있습니다.", "An attack on one account goes on in several steps."),
            ("계정을 바로 잠그고 로그인을 모두 끊은 뒤, 아래에 나온 변경을 되돌리세요.", "Block the account at once, end all of its sessions, and undo the listed changes."),
        ],
        "like_attack" => [
            ("공격에 쓰이는 방법과 비슷한 작업", "Action that resembles an attack"),
            ACT_SEEN,
            ("계획된 작업인지 확인하고, 아니면 작업한 계정을 막고 대상 리소스를 점검하세요.", "Check that it was planned. If not, block the account and check the resource."),
        ],
        "risky_change" => [
            ("중요한 Azure 설정 변경", "Important Azure setting changed"),
            ACT_SEEN,
            ("승인된 작업인지 확인하고, 아니면 되돌리세요.", "Check that it was approved. If not, undo it."),
        ],
        "role_removed" => [
            ("역할 할당 삭제", "Role assignment removed"),
            ("누군가의 접근 권한이 회수되었습니다.", "Someone lost access rights."),
            ("계획된 회수인지 확인하고, 아니면 역할을 다시 할당하세요.", "Check that it was planned. If not, assign the role again."),
        ],
        "risky_deletion" => [
            ("중요한 리소스 삭제", "Important resource deleted"),
            ACT_SEEN,
            ("계획된 삭제인지 확인하고, 아니면 되살릴 수 있는지 바로 확인하세요.", "Check that it was planned. If not, check at once whether it can be restored."),
        ],
        gap => {
            if let Some(known) = threats::texts(gap) {
                return Some(known);
            }
            if gap.contains('/') {
                let [title, next] = act(gap)?;
                return Some([title, ACT_SEEN, next]);
            }
            let rule = gap.strip_prefix(ACCOUNT_RULE)?;
            return Some(threats::account_texts(rule));
        }
    })
}

/// The start of the key for a rule about an account.
pub(crate) const ACCOUNT_RULE: &str = "account:";
pub(crate) const ACCOUNT_ATTACK: &str = "account_attack";
const ACT_SEEN: Pair = ("보안에 영향을 줄 수 있는 작업이 활동 로그에 기록되었습니다.", "The activity log has an action that can affect security.");

const CHECK_ACCOUNT: Pair = (
    "계정의 주인이 한 작업인지 확인하고, 아니면 계정을 잠그고 권한을 회수하세요.",
    "Ask the owner of the account. If it was someone else, block the account and remove its rights.",
);

/// The key for a check when nothing more precise is known.
fn gap_of_code(code: &str) -> &'static str {
    match code {
        "INV-01" => "exposed_or_admin",
        "INV-02" => "deletion_unprotected",
        "INV-03" => "identity_weak",
        "INV-04" => "watch_weak",
        "INV-05" => "supply_weak",
        "INV-06" => "many_risky_acts",
        "INV-07" => "cost_burst",
        "INV-08" => "create_and_use",
        "INV-09" => "unusual_place",
        "INV-10" => "guardrail_bypass",
        "INV-11" => "fast_spread",
        "INV-12" => "denied_then_in",
        "INV-13" => "ransomware",
        "INV-14" => "unusual_run",
        "INV-15" => "ai_leak",
        "MULTILAYER-CHAIN" => "linked_acts",
        "INV-04/10" => "watch_silent",
        "AP-01" => "exposed",
        "AP-02" => "deletion_unprotected",
        "AP-03" => "rights_reachable",
        "AP-04" => "watch_weak",
        "AP-05" => "several_identities",
        "AP-06" => "open_outbound",
        "AP-07" => "keys_allowed",
        "AP-08" => "log_limit",
        "AP-09" => "records_changeable",
        "AP-10" => "unsigned_image",
        "AP-11" => "guard_removable",
        "AP-12" => "guard_change",
        "AP-13" => "decoy_used",
        "AP-14" => "prompt_attack",
        "AP-15" => "ai_misuse",
        code => threats::path_of(code),
    }
}

/// The key from the evidence of an invariant.
#[must_use]
pub fn gap_of<'a>(code: &str, evidence: &'a str) -> &'a str {
    let value = |key: &str| evidence.split([',', '|']).find_map(|part| part.trim().strip_prefix(key)?.strip_prefix('='));
    if let Some(gap) = value("gap").filter(|gap| texts(gap).is_some()) {
        return gap;
    }
    let is_true = |key: &str| value(key) == Some("true");
    // Records of earlier versions.
    match code {
        "INV-01" if is_true("exposed_crown") => "open_to_internet",
        "INV-01" if is_true("multi_hop_exposed_crown") => "reachable",
        "INV-01" if is_true("unconstrained_rbac") => "standing_admin",
        "INV-03" if is_true("local_auth_gap") => "keys_allowed",
        "INV-03" if is_true("multi_mi_colocation") => "several_identities",
        "AP-02" if evidence.contains("purge protection is off") => "purge_off",
        "AP-02" if evidence.contains("no CanNotDelete lock") => "no_lock",
        "AP-04" if evidence.contains("Defender=false") => "defender_off",
        "AP-04" if evidence.contains("Azure Policy=false") => "policy_off",
        "AP-01" if evidence.contains("is directly exposed to") => "open_to_internet",
        "AP-01" if evidence.contains("accepts connections from every network") => "open_network",
        "AP-01" if evidence.contains("Multi-hop attack path") => "reachable",
        "AP-08" if evidence.contains("quota exhausted") => "log_limit_reached",
        "AP-12" if evidence.starts_with("ACTIVE ATTACK CHAIN") => "guard_change_then_access",
        "AP-12" => evidence
            .split(|c: char| !(c.is_ascii_alphanumeric() || "./_-".contains(c)))
            .find(|word| word.get(..10).is_some_and(|start| start.eq_ignore_ascii_case("microsoft.")) && act(word).is_some())
            .unwrap_or("guard_change"),
        "AP-15" if evidence.starts_with("MALICIOUS") => "ai_created_and_used",
        "AP-15" if evidence.starts_with("RUNAWAY") => "ai_loop",
        "AP-15" if evidence.starts_with("UNAPPROVED") => "ai_created",
        "AP-15" if evidence.starts_with("EXCESSIVE") => "ai_use_burst",
        // `[DET-015][AP-18] …`
        _ if evidence.get(..5) == Some("[DET-") => evidence.get(1..8).filter(|id| threats::texts(id).is_some()).unwrap_or_else(|| gap_of_code(code)),
        _ => gap_of_code(code),
    }
}

/// How many other resources the evidence names.
#[must_use]
pub fn others_of(evidence: &str) -> usize {
    evidence.split([',', '|']).find_map(|part| part.trim().strip_prefix("other_resources=")?.parse().ok()).unwrap_or(0)
}

/// Azure Resource Manager types in words.
fn kind_of(raw: &str) -> Option<Pair> {
    Some(match raw.to_ascii_lowercase().as_str() {
        "microsoft.keyvault/vaults" => ("Key Vault", "Key Vault"),
        "microsoft.storage/storageaccounts" => ("스토리지 계정", "Storage account"),
        "microsoft.compute/virtualmachines" => ("가상 머신", "Virtual machine"),
        "microsoft.compute/virtualmachinescalesets" => ("가상 머신 확장 집합", "VM scale set"),
        "microsoft.compute/disks" => ("디스크", "Disk"),
        "microsoft.compute/snapshots" => ("디스크 스냅샷", "Disk snapshot"),
        "microsoft.compute/restorepointcollections" => ("복원 지점 모음", "Restore point collection"),
        "microsoft.containerservice/managedclusters" => ("AKS 클러스터", "AKS cluster"),
        "microsoft.containerregistry/registries" => ("컨테이너 레지스트리", "Container registry"),
        "microsoft.app/containerapps" => ("컨테이너 앱", "Container app"),
        "microsoft.app/managedenvironments" => ("컨테이너 앱 환경", "Container app environment"),
        "microsoft.app/jobs" => ("컨테이너 앱 작업", "Container app job"),
        "microsoft.dbforpostgresql/flexibleservers" => ("PostgreSQL 서버", "PostgreSQL server"),
        "microsoft.dbformysql/flexibleservers" => ("MySQL 서버", "MySQL server"),
        "microsoft.sql/servers" => ("SQL 서버", "SQL server"),
        "microsoft.documentdb/databaseaccounts" => ("Cosmos DB 계정", "Cosmos DB account"),
        "microsoft.cognitiveservices/accounts" => ("AI 서비스", "AI service"),
        "microsoft.managedidentity/userassignedidentities" => ("관리 ID", "Managed identity"),
        "microsoft.network/networksecuritygroups" => ("네트워크 보안 그룹", "Network security group"),
        "microsoft.network/publicipaddresses" => ("공용 IP", "Public IP address"),
        "microsoft.network/virtualnetworks" => ("가상 네트워크", "Virtual network"),
        "microsoft.operationalinsights/workspaces" => ("로그 저장소", "Log workspace"),
        "microsoft.recoveryservices/vaults" | "microsoft.dataprotection/backupvaults" => ("백업 저장소", "Backup vault"),
        "microsoft.web/sites" => ("웹앱", "Web app"),
        "microsoft.web/serverfarms" => ("App Service 요금제", "App Service plan"),
        "microsoft.network/networkinterfaces" => ("네트워크 인터페이스", "Network interface"),
        "microsoft.network/privateendpoints" => ("프라이빗 엔드포인트", "Private endpoint"),
        "microsoft.network/privatednszones" => ("프라이빗 DNS 영역", "Private DNS zone"),
        "microsoft.network/routetables" => ("경로 테이블", "Route table"),
        "microsoft.network/loadbalancers" => ("부하 분산 장치", "Load balancer"),
        "microsoft.network/natgateways" => ("NAT Gateway", "NAT gateway"),
        "microsoft.network/bastionhosts" => ("Bastion", "Bastion"),
        "microsoft.network/applicationgateways" => ("Application Gateway", "Application gateway"),
        "microsoft.network/applicationgatewaywebapplicationfirewallpolicies" | "microsoft.network/frontdoorwebapplicationfirewallpolicies" => ("웹 방화벽 정책", "Web firewall policy"),
        "microsoft.network/azurefirewalls" => ("Azure Firewall", "Azure Firewall"),
        "microsoft.network/firewallpolicies" => ("방화벽 정책", "Firewall policy"),
        "microsoft.network/virtualnetworkgateways" => ("VPN 게이트웨이", "VPN gateway"),
        "microsoft.servicebus/namespaces" => ("Service Bus", "Service Bus"),
        "microsoft.eventhub/namespaces" => ("Event Hubs", "Event Hubs"),
        "microsoft.cache/redis" => ("Redis", "Redis"),
        "microsoft.search/searchservices" => ("AI Search", "AI Search"),
        "microsoft.automation/automationaccounts" => ("Automation 계정", "Automation account"),
        "microsoft.logic/workflows" => ("Logic App", "Logic App"),
        "microsoft.machinelearningservices/workspaces" => ("머신러닝 작업 영역", "Machine learning workspace"),
        "microsoft.insights/components" => ("Application Insights", "Application Insights"),
        _ => return None,
    })
}

/// Whether the reference is an address in Azure that a screen can open.
#[must_use]
pub fn is_azure_address(target: &str) -> bool {
    target.trim().get(..15).is_some_and(|start| start.eq_ignore_ascii_case("/subscriptions/"))
}

fn is_guid(text: &str) -> bool {
    text.len() == 36 && text.bytes().enumerate().all(|(at, b)| if matches!(at, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// The name for a title, and the line for the body, in Korean and English. Empty when the target is no resource.
fn place(target: &str) -> [(String, String); 2] {
    let both = |ko: &str, en: &str| (String::from(ko), String::from(en));
    let target = target.trim().trim_end_matches('/');
    let low = target.to_ascii_lowercase();
    // The observers write `scope-<hash>/resource-group/<name>/providers/…`.
    if is_azure_address(target) || low.starts_with("scope-") {
        let parts: Vec<&str> = target.split('/').collect();
        let after = |keys: [&str; 2]| parts.iter().position(|part| keys.iter().any(|key| part.eq_ignore_ascii_case(key))).and_then(|at| parts.get(at + 1)).copied();
        let group = after(["resourceGroups", "resource-group"]);
        // The last provider names the resource; an address below it is a part of it.
        let Some(at) = parts.iter().rposition(|part| part.eq_ignore_ascii_case("providers")).filter(|at| parts.len() > at + 3) else {
            return match group {
                Some(group) => [both(group, group), (format!("{group} · 리소스 그룹"), format!("{group} · Resource group"))],
                None => [both("구독 전체", "whole subscription"), both("구독 전체", "Whole subscription")],
            };
        };
        let name = parts[at + 3];
        // The number of a role assignment tells nothing; the resource that it opens does.
        if is_guid(name) && parts[at + 1].eq_ignore_ascii_case("microsoft.authorization") {
            return place(&parts[..at].join("/"));
        }
        let kind = kind_of(&format!("{}/{}", parts[at + 1], parts[at + 2]));
        let line = |kind: Option<&str>, group_word: &str| {
            let group = group.map(|group| format!("{group_word} {group}"));
            [Some(String::from(name)), kind.map(String::from), group].into_iter().flatten().collect::<Vec<_>>().join(" · ")
        };
        return [both(name, name), (line(kind.map(|k| k.0), "리소스 그룹"), line(kind.map(|k| k.1), "resource group"))];
    }
    if low.starts_with("entra:") {
        let entra = both("Entra ID", "Entra ID");
        return [entra.clone(), entra];
    }
    if low == "external:internet" || low == "subscription" {
        return [both("구독 전체", "whole subscription"), both("구독 전체", "Whole subscription")];
    }
    if let Some(count) = low.strip_prefix("mass-delete:").filter(|count| count.bytes().all(|b| b.is_ascii_digit())) {
        let deleted = (format!("삭제 {count}건"), format!("{count} deletions"));
        return [deleted.clone(), deleted];
    }
    if let Some(address) = low.strip_prefix("ip:").filter(|address| address.parse::<core::net::IpAddr>().is_ok()) {
        return [both(address, address), (format!("IP 주소 {address}"), format!("IP address {address}"))];
    }
    if is_guid(target) {
        return [both("", ""), (format!("이름을 확인하지 못한 앱이나 계정 (ID {target})"), format!("App or account without a known name (ID {target})"))];
    }
    // An inner name says nothing to a reader.
    if target.is_empty() || target.contains(':') || target.contains('/') {
        return [both("", ""), both("", "")];
    }
    [both(target, target), both(target, target)]
}

/// The names on a way through the resources, without numbers.
#[must_use]
pub fn path_words(names: &[&str]) -> String {
    let names: Vec<&str> = names.iter().map(|name| name.trim()).map(|name| name.rsplit('/').next().unwrap_or(name)).filter(|name| !name.is_empty() && !is_guid(name)).collect();
    if names.len() > 1 { names.join(" > ") } else { String::new() }
}

/// The account in words. Empty for the checks of FDAI, which are no account.
fn account(actor: &str) -> (String, String) {
    let actor = actor.trim();
    let actor = actor.strip_prefix("ip:").unwrap_or(actor);
    if actor.parse::<core::net::IpAddr>().is_ok() {
        return (format!("IP 주소 {actor}"), format!("IP address {actor}"));
    }
    let is_check = ["-posture", "-guard", "-resilience", "-monitor", "-policy"].iter().any(|end| actor.ends_with(end));
    if actor.is_empty() || actor.contains(':') || (is_check && !actor.contains('@')) || actor.get(..10).is_some_and(|start| start.eq_ignore_ascii_case("microsoft.")) {
        return Default::default();
    }
    if actor.starts_with("distributed-") {
        return (String::from("여러 주소에서 함께 한 활동"), String::from("Several addresses together"));
    }
    if is_guid(actor) {
        return (format!("이름을 확인하지 못한 계정 (ID {actor})"), format!("Account without a known name (ID {actor})"));
    }
    if actor.eq_ignore_ascii_case("managed service identity") {
        return (String::from("이름을 확인하지 못한 관리 ID"), String::from("Managed identity without a known name"));
    }
    (String::from(actor), String::from(actor))
}

/// Title and body without marks. `None` when the key is not known.
#[must_use]
pub fn words(told: &Told<'_>) -> Option<AlertWords> {
    let [title, what, next] = texts(told.gap)?;
    let [name, line] = place(told.target);
    let who = account(told.actor);
    let line = if told.actor.eq_ignore_ascii_case(told.target) && !who.0.is_empty() { Default::default() } else { line };
    let titled = |title: &str, name: &str| if name.is_empty() { String::from(title) } else { format!("{title}: {name}") };
    let (path, address) = (told.path, told.address.parse::<core::net::IpAddr>().map_or("", |_| told.address));
    let operation = if told.gap.contains('/') { "" } else { told.operation };
    let body = |what: &str, others: String, line: (&str, &str), who: (&str, &str), next: (&str, &str)| {
        let mut parts = vec![format!("{what}{others}")];
        let of = |label: (&'static str, &'static str)| if next.0 == NEXT.0 { label.0 } else { label.1 };
        parts.extend([line, (of(PATH), path), who, (of(ADDRESS), address), (of(OPERATION), operation), next].into_iter().filter(|(_, text)| !text.is_empty()).map(|(label, text)| format!("{label}{text}")));
        parts.join(PART)
    };
    let n = told.others;
    let others = if n == 0 {
        Default::default()
    } else {
        (format!(" 같은 점검에서 문제가 있는 리소스가 {n}개 더 있습니다."), format!(" {n} more resource{} did not pass this check.", if n > 1 { "s" } else { "" }))
    };
    Some(AlertWords {
        title_ko: titled(title.0, &name.0),
        title_en: titled(title.1, &name.1),
        body_ko: body(what.0, others.0, (TARGET.0, &line.0), (ACCOUNT.0, &who.0), (NEXT.0, next.0)),
        body_en: body(what.1, others.1, (TARGET.1, &line.1), (ACCOUNT.1, &who.1), (NEXT.1, next.1)),
    })
}

/// The words with the marks that a stored title needs.
#[must_use]
pub fn marked(marks: &str, words: AlertWords) -> AlertWords {
    AlertWords { title_ko: format!("{marks} {}", words.title_ko), title_en: format!("{marks} {}", words.title_en), ..words }
}

/// A body without what to do, and then what to do. The line about the resource leaves too when the screen
/// shows the resource itself.
#[must_use]
pub fn split_body(body: &str, shows_target: bool) -> (String, Option<String>) {
    let mut next = None;
    let rest: Vec<&str> = body
        .split(PART)
        .filter(|part| {
            if let Some(text) = part.strip_prefix(NEXT.0).or_else(|| part.strip_prefix(NEXT.1)) {
                next = Some(String::from(text));
                return false;
            }
            !(shows_target && (part.starts_with(TARGET.0) || part.starts_with(TARGET.1)))
        })
        .collect();
    (rest.join(PART), next)
}

/// The title without its marks, and the marks: `[FDAI HIGH][INV-09][NOVELTY] …`.
fn split_marks(title: &str) -> (Vec<&str>, &str) {
    let (mut marks, mut rest) = (Vec::new(), title.trim());
    while let Some((mark, after)) = rest.strip_prefix('[').and_then(|after| after.split_once(']')) {
        marks.push(mark);
        rest = after.trim_start();
    }
    (marks, rest)
}

/// What the other findings on the same resource are, without their codes. Those without words are only counted.
/// Two rules that check the same setting say the same, so the second one is no other problem.
#[must_use]
pub fn others_on_resource(first_en: &str, titles_en: &[&str]) -> (String, String) {
    let mut names: Vec<Pair> = Vec::new();
    let mut said = vec![split_marks(first_en).1];
    for title in titles_en {
        let (marks, plain) = split_marks(title);
        if said.contains(&plain) {
            continue;
        }
        said.push(plain);
        let code = marks.get(1).copied().unwrap_or_default();
        if let Some([name, ..]) = texts(gap_of_code(code)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    others_line(said.len() - 1, &names)
}

fn others_line(count: usize, names: &[Pair]) -> (String, String) {
    if count == 0 {
        return Default::default();
    }
    const NAMED: usize = 3;
    let list = |pick: fn(&Pair) -> &'static str| names.iter().take(NAMED).map(pick).collect::<Vec<_>>().join(", ");
    let (ko, en) = (list(|name| name.0), list(|name| name.1));
    let tail = |list: &str, more: &str| if list.is_empty() { String::new() } else { format!(": {list}{}", if count > names.len().min(NAMED) { more } else { "" }) };
    (
        format!("{PART}같은 리소스에서 함께 발견된 문제 {count}건{}", tail(&ko, " 등")),
        format!("{PART}{count} more finding(s) on the same resource{}", tail(&en, " and others")),
    )
}

/// An act of the activity log. `is_threat` is one that a threat rule knows.
#[must_use]
pub fn words_of_act(operation: &str, resource: &str, actor: &str, address: &str, is_threat: bool) -> Option<AlertWords> {
    let low = operation.to_ascii_lowercase();
    let gap = match (act(operation), is_threat) {
        (Some(_), _) => operation,
        (None, _) if low.ends_with("/roleassignments/delete") => "role_removed",
        (None, true) => "like_attack",
        (None, false) if low.ends_with("/delete") => "risky_deletion",
        (None, false) => "risky_change",
    };
    words(&Told { gap, target: resource, actor, address, operation, ..Told::default() })
}

/// A finding about an account. `more` are other accounts with the same.
#[must_use]
pub fn words_of_account(rule: &str, who: &str, detail: &str, more: usize) -> Option<AlertWords> {
    let gap = format!("{ACCOUNT_RULE}{rule}");
    let address = detail.split(|c: char| !(c.is_ascii_hexdigit() || ".:".contains(c))).find(|word| word.len() > 6 && word.parse::<core::net::IpAddr>().is_ok());
    let mut told = words(&Told { gap: &gap, actor: who, address: address.filter(|address| !who.contains(address)).unwrap_or_default(), ..Told::default() })?;
    if more > 0 {
        told.body_ko.push_str(&format!("{PART}같은 일이 있는 계정 {more}개 더"));
        told.body_en.push_str(&format!("{PART}{more} more account{} with the same", if more > 1 { "s" } else { "" }));
    }
    Some(named(told, who))
}

/// The joined steps of an attack on one account. `story` is what happened, in Korean and English.
#[must_use]
pub fn words_of_account_attack(who: &str, story: (&str, &str)) -> Option<AlertWords> {
    let mut told = words(&Told { gap: ACCOUNT_ATTACK, actor: who, ..Told::default() })?;
    if !story.1.is_empty() {
        told.body_ko.push_str(&format!("{PART}이어진 일: {}", story.0.replace(" | ", ", ")));
        told.body_en.push_str(&format!("{PART}What happened: {}", story.1.replace(" | ", ", ")));
    }
    Some(named(told, who))
}

/// The account after the title.
fn named(words: AlertWords, who: &str) -> AlertWords {
    let (ko, en) = account(who);
    let title = |title: String, name: String| if name.is_empty() || name.contains("(ID ") { title } else { format!("{title}: {name}") };
    AlertWords { title_ko: title(words.title_ko, ko), title_en: title(words.title_en, en), ..words }
}

/// The name of a kind of resource such as `microsoft.compute/disks`, or the kind itself.
#[must_use]
pub fn kind_words(kind: &str) -> (String, String) {
    kind_of(kind).map_or_else(|| (String::from(kind), String::from(kind)), |(ko, en)| (String::from(ko), String::from(en)))
}

/// An important resource that was changed or deleted.
#[must_use]
pub fn words_of_change(is_deleted: bool, resource: &str, actor: &str, when: &str, parts: &str) -> AlertWords {
    let [(name, _), (line_ko, line_en)] = place(resource);
    let name = if name.is_empty() { resource.rsplit('/').next().unwrap_or_default() } else { &name };
    let (who_ko, who_en) = account(actor);
    let when = when.get(..16).unwrap_or(when).replace('T', " ");
    let parts = parts.split(", ").map(|part| part.strip_prefix("properties.").unwrap_or(part)).collect::<Vec<_>>().join(", ");
    let (did_ko, did_en, next_ko, next_en) = if is_deleted {
        ("삭제됐습니다", "deleted", "계획된 삭제인지 확인하고, 아니면 되살릴 수 있는지 바로 확인하세요.", "Check that it was planned. If not, check at once whether it can be restored.")
    } else {
        ("바뀌었습니다", "changed", "승인된 변경인지 확인하고, 아니면 되돌리세요.", "Check that it was approved. If not, undo it.")
    };
    let body = |rows: [(&str, &str); 5]| rows.into_iter().filter(|(_, text)| !text.is_empty()).map(|(label, text)| format!("{label}{text}")).collect::<Vec<_>>().join(PART);
    AlertWords {
        title_ko: format!("보안에 중요한 리소스가 {did_ko}: {name}"),
        title_en: format!("Important resource {did_en}: {name}"),
        body_ko: body([("변경 시각(UTC): ", &when), (TARGET.0, &line_ko), (ACCOUNT.0, &who_ko), ("바뀐 항목: ", &parts), (NEXT.0, next_ko)]),
        body_en: body([("Time (UTC): ", &when), (TARGET.1, &line_en), (ACCOUNT.1, &who_en), ("What changed: ", &parts), (NEXT.1, next_en)]),
    }
}

/// Many resources of one kind that were deleted. `at_once` is within a short time.
#[must_use]
pub fn words_of_deletions(count: usize, at_once: bool, kind: &str, names: &str) -> AlertWords {
    let (kind_ko, kind_en) = kind_words(kind);
    let names = |label: &str| if names.is_empty() { String::new() } else { format!("{PART}{label}{names}") };
    AlertWords {
        title_ko: format!("{}리소스 {count}개가 삭제됐습니다", if at_once { "짧은 시간에 " } else { "" }),
        title_en: format!("{count} resources deleted{}", if at_once { " in a short time" } else { "" }),
        body_ko: format!("종류: {kind_ko}{}{PART}{}계획된 정리 작업인지 확인하고, 아니면 해당 계정의 접근을 먼저 막으세요.", names("삭제된 리소스: "), NEXT.0),
        body_en: format!("Kind: {kind_en}{}{PART}{}Check that this was a planned cleanup. If not, block the account first.", names("Deleted: "), NEXT.1),
    }
}

/// A resource that Azure reports as not available.
#[must_use]
pub fn words_of_outage(resource: &str) -> AlertWords {
    let [(name, _), (line_ko, line_en)] = place(resource);
    let titled = |title: &str| if name.is_empty() { String::from(title) } else { format!("{title}: {name}") };
    let target = |label: &str, line: &str| if line.is_empty() { String::new() } else { format!("{PART}{label}{line}") };
    AlertWords {
        title_ko: titled("리소스를 사용할 수 없습니다"),
        title_en: titled("A resource is not available"),
        body_ko: format!("Azure가 이 리소스의 장애를 보고했습니다.{}{PART}{}Azure Portal의 리소스 상태에서 원인과 복구 안내를 확인하세요.", target(TARGET.0, &line_ko), NEXT.0),
        body_en: format!("Azure reported an outage of this resource.{}{PART}{}Check the cause and the recovery notice under Resource health in the Azure portal.", target(TARGET.1, &line_en), NEXT.1),
    }
}

/// What a rule found that people or the agents wrote. Such a rule brings its own title and explanation.
#[must_use]
pub fn words_of_rule(title: (&str, &str), what: (&str, &str), target: &str, actor: &str) -> AlertWords {
    let [name, line] = place(target);
    let who = account(actor);
    let titled = |title: &str, name: &str| if name.is_empty() { String::from(title) } else { format!("{title}: {name}") };
    let body = |rows: [(&str, &str); 4]| rows.into_iter().filter(|(_, text)| !text.is_empty()).map(|(label, text)| format!("{label}{text}")).collect::<Vec<_>>().join(PART);
    AlertWords {
        title_ko: titled(title.0, &name.0),
        title_en: titled(title.1, &name.1),
        body_ko: body([("", what.0), (TARGET.0, &line.0), (ACCOUNT.0, &who.0), (NEXT.0, CHECK_ACCOUNT.0)]),
        body_en: body([("", what.1), (TARGET.1, &line.1), (ACCOUNT.1, &who.1), (NEXT.1, CHECK_ACCOUNT.1)]),
    }
}

/// A vulnerability that is used in real attacks.
#[must_use]
pub fn words_of_used_vulnerability(id: &str) -> AlertWords {
    AlertWords {
        title_ko: format!("실제 공격에 쓰이는 취약점: {id}"),
        title_en: format!("Vulnerability used in real attacks: {id}"),
        body_ko: format!("이 취약점을 이용한 공격이 확인되어 앞으로 며칠 동안 더 자세히 살펴봅니다.{PART}{}영향받는 리소스가 있는지 확인하고, 있으면 고쳐진 버전으로 업데이트하세요.", NEXT.0),
        body_en: format!("Attacks use this vulnerability, so FDAI looks closer for the next days.{PART}{}Check whether a resource is affected. If so, update it to a fixed version.", NEXT.1),
    }
}

/// A resource that was just opened to the internet, for which FDAI prepared the change that closes it.
#[must_use]
pub fn words_of_opening(resource: &str) -> Option<AlertWords> {
    words(&Told { gap: "open_to_internet", target: resource, ..Told::default() })
}

/// What a required check (`ex-12`, or its kind `fdai.mon.ex-12`) or a threat in the activity log found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckWords {
    /// Korean and English.
    pub title: (String, String),
    pub next: (String, String),
}

/// Title and next step of a stored alert, from its kind, its English title and the act that it names. The
/// Console decides the same in `opsReadAlert`. `None` when the kind is neither a check nor a threat.
#[must_use]
pub fn words_of_check(kind: &str, title_en: &str, operation: &str) -> Option<CheckWords> {
    let id = kind.strip_prefix("fdai.mon.").unwrap_or_default();
    if id.is_empty() && kind != "activity_threat_hit" {
        return None;
    }
    let quoted = title_en.split('`').nth(1).filter(|word| word.contains('/')).unwrap_or_default();
    let known = act(if operation.is_empty() { quoted } else { operation });
    let own = |(ko, en): Pair| (String::from(ko), String::from(en));
    if title_en.contains("Repeated Failed/Denied ") {
        let [(ko, en), _] = known.unwrap_or([("고위험 작업", "High-risk operation"), ("", "")]);
        return Some(CheckWords {
            title: (format!("{ko} 시도 반복 실패"), format!("{en}: repeated failed attempts")),
            next: own(("시도한 주체를 활동 로그에서 확인하고, 자동화이면 필요한 권한과 설정을 점검하세요.", "Find the caller in the activity log. If it is an automation, check its permissions and settings.")),
        });
    }
    let intended = ("의도한 작업인지 확인하고, 모르는 작업이면 되돌리세요.", "Check that this was intended. If you do not know it, undo it.");
    let low = title_en.to_ascii_lowercase();
    let (title, next) = if let Some([title, next]) = known {
        (title, next)
    } else if id == "pq-02" && low.contains("publicnetworkaccess") {
        (("공용 네트워크 접근 켜짐", "Public network access turned on"), intended)
    } else if id == "pq-02" && !low.contains("public ip") {
        (("네트워크 노출 설정 변경", "Network exposure setting changed"), intended)
    } else if let Some((title, next)) = check(id) {
        (title, next.unwrap_or(intended))
    } else {
        let [title, _, next] = texts("like_attack")?;
        (title, next)
    };
    Some(CheckWords { title: own(title), next: own(next) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAULT: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app";

    /// No address, inner code, score or English word of the engine.
    fn is_plain(text: &str) -> bool {
        !["/subscriptions/", "INV-", "AP-0", "score", "점수", "불변식", "nvariant", "Zero-Day", "HIL", "remediate.", "`", "=", "—"].iter().any(|odd| text.contains(odd))
    }

    #[test]
    fn a_vault_without_purge_protection_says_what_where_and_what_to_do() {
        let told = words(&Told { gap: gap_of("INV-02", "gap=purge_off, other_resources=2"), target: VAULT, actor: "", others: others_of("gap=purge_off, other_resources=2"), ..Told::default() }).expect("words");
        assert_eq!(told.title_ko, "Key Vault 영구 삭제 방지 꺼짐: kv-app");
        assert_eq!(told.title_en, "Key Vault purge protection is off: kv-app");
        assert!(told.body_ko.contains("리소스가 2개 더") && told.body_ko.contains("대상: kv-app · Key Vault · 리소스 그룹 rg-app | 할 일: Key Vault의 속성에서"), "{}", told.body_ko);
        let (rest, next) = split_body(&told.body_ko, true);
        assert!(!rest.contains("대상:") && !rest.contains(PART), "{rest}");
        assert!(next.is_some_and(|next| next.contains("영구 삭제 방지를 켜세요")));
        assert!(split_body(&told.body_en, true).1.is_some_and(|next| next.starts_with("Turn on purge protection")));
        assert!(marked("[FDAI HIGH][INV-02]", told).title_en.starts_with("[FDAI HIGH][INV-02] Key Vault"));
    }

    #[test]
    fn every_invariant_has_plain_words() {
        for code in 1..=15 {
            let code = format!("INV-{code:02}");
            let told = words(&Told { gap: gap_of(&code, ""), target: VAULT, actor: "ann@example.com", others: 1, ..Told::default() }).expect("words");
            for text in [&told.title_ko, &told.title_en, &told.body_ko, &told.body_en] {
                assert!(is_plain(text), "{code}: {text}");
            }
        }
    }

    #[test]
    fn records_of_earlier_versions_are_read_in_the_same_words() {
        let old = |code: &str, target: &str, evidence: &str, actor: &str, more: &str| {
            words_of_stored(
                &format!("[FDAI CRITICAL][{code}] Zero-Day Invariant Violated — Target: {target}"),
                &format!("Invariant `{code}` violated (score=96) | Evidence: {evidence} | Actor: `{actor}` | Recommended HIL Action (shadow mode): `remediate.enable-purge-protection`{more}"),
            )
            .expect("known")
        };
        let (vault, target) = old("INV-02", VAULT, "anti_wiper_or_worm_gap=true", "subscription-posture", " | 2 more finding(s) on the same resource: AP-01, INV-04");
        assert_eq!((vault.title_ko.as_str(), target.as_str()), ("삭제 방지 설정 부족: kv-app", VAULT));
        assert!(vault.body_ko.ends_with("함께 발견된 문제 2건: 인터넷에서 닿을 수 있는 중요 리소스, 보안 감시 설정 부족 또는 변경"), "{}", vault.body_ko);
        assert!(!vault.body_ko.contains("계정:"));
        let (rights, target) = old("INV-01", "external:internet", "exposed_crown=false, multi_hop_exposed_crown=false, unconstrained_rbac=true", "subscription-posture", "");
        assert_eq!((rights.title_ko.as_str(), target.as_str()), ("항상 켜져 있는 관리자 권한", ""));
        let disk = VAULT.replace("Microsoft.KeyVault/vaults/kv", "Microsoft.Compute/disks/disk");
        assert_eq!(old("INV-02", &disk, "anti_wiper_or_worm_gap=true", "subscription-posture", "").0.title_ko, "삭제 잠금 없음: disk-app");
        let (deleted, _) = old("INV-08", "mass-delete:68", "closed_loop_cp_dp_pairs=6", "11111111-2222-3333-4444-555555555555", "");
        assert!(deleted.title_en.ends_with(": 68 deletions") && deleted.body_ko.contains("이름을 확인하지 못한 계정"), "{}", deleted.body_ko);
        let (new, _) = words_of_stored(
            "[FDAI HIGH][INV-09][NOVELTY] First activity of an account not seen here before — Actor: 203.0.113.7",
            "First-seen 5-tuple (203.0.113.7, action=DeniedProbeAttempt, rg=rg-app, asn=arm-control-plane) scored 95 (first_seen_actor_in_subscription).",
        )
        .expect("known");
        assert!(new.body_ko.contains("대상: rg-app | 계정: IP 주소 203.0.113.7"), "{}", new.body_ko);
        for told in [vault, rights, deleted, new] {
            for text in [&told.title_ko, &told.title_en, &told.body_ko, &told.body_en] {
                assert!(is_plain(text), "{text}");
            }
        }
        assert_eq!(words_of_stored("[FDAI HIGH][ENTRA-01] Something else", "body"), None);
        assert_eq!(words_of_stored("Open to the internet: x", ""), None);
    }

    #[test]
    fn two_rules_about_one_setting_are_one_problem() {
        let first = "[FDAI HIGH][AP-02] Key Vault purge protection is off: kv";
        let same = "[FDAI HIGH][INV-02] Key Vault purge protection is off: kv";
        assert_eq!(others_on_resource(first, &[same]), Default::default());
        let (ko, en) = others_on_resource(first, &[same, "[FDAI HIGH][INV-03] Passwords and shared keys are accepted: kv", "[FDAI HIGH][ENTRA-01] Else"]);
        assert_eq!(ko, " | 같은 리소스에서 함께 발견된 문제 2건: 느슨한 인증 설정 등");
        assert!(en.starts_with(" | 2 more finding(s) on the same resource: Weak sign-in settings"), "{en}");
    }

    #[test]
    fn an_end_names_the_problem_once() {
        let old = words_of_end(&format!("[FDAI CRITICAL][INV-02] Zero-Day Invariant Violated — Target: {VAULT}"), "", VAULT);
        assert_eq!(old.title_ko, "더 이상 발견되지 않습니다: 삭제 방지 설정 부족: kv-app");
        let new = words_of_end("[FDAI HIGH][INV-02] Key Vault purge protection is off: kv-app", "[FDAI HIGH][INV-02] Key Vault 영구 삭제 방지 꺼짐: kv-app", VAULT);
        assert_eq!(new.title_en, "No longer found: Key Vault purge protection is off: kv-app");
        assert!(is_plain(&new.body_ko) && new.body_ko.ends_with("리소스 그룹 rg-app"));
    }
}
