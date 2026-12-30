// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sentences for the codes of an investigation, so that reports and screens say the same.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::InvestigationReport;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub ko: String,
    pub en: String,
}

const LABELS: &[(&str, &str, &str)] = &[
    // Verdicts
    ("confirmed_breach", "확인된 침해", "Confirmed breach"),
    ("suspected", "의심", "Suspected"),
    ("attempt", "시도", "Attempt"),
    ("needs_review", "확인 필요", "Needs review"),
    ("response", "대응", "Response"),
    ("presumed_normal", "정상 추정", "Presumed normal"),
    ("automation", "자동화", "Automation"),
    ("backup", "백업", "Backup"),
    ("service", "Azure 서비스", "Azure service"),
    ("user", "평소 사용자", "Usual user"),
    ("fact", "기록으로 확인", "Stated by a record"),
    ("estimate", "추정", "Estimate"),
    // Topics
    ("secret_exposure", "비밀 값 조회", "Secret read"),
    ("temporary_access", "디스크 임시 접근", "Temporary disk access"),
    ("role_assignment", "역할 할당", "Role assignment"),
    ("ai_account", "AI 계정 생성", "AI account created"),
    ("remote_command", "원격 명령 실행", "Remote command"),
    ("identity_credential", "앱과 관리 ID의 비밀 추가", "Credential added to an application or identity"),
    ("bulk_read", "대량 조회", "Many secrets read"),
    ("control_change", "보호 설정과 구독 변경", "Protection or subscription changed"),
    ("countermeasure", "대응 조치", "Countermeasure"),
    ("unfamiliar_sign_in", "처음 보는 네트워크의 로그인", "Sign-in from a new network"),
    // State of the remediation
    ("open", "조치 안 됨", "Open"),
    ("partial", "일부만 조치됨", "Partly done"),
    ("done", "조치 완료", "Done"),
    ("unknown", "알 수 없음", "Unknown"),
    ("not_needed", "조치 필요 없음", "Not needed"),
    // Reasons
    ("identity_compromised", "이 계정이 탈취된 것이 다른 탐지에서 확인됐습니다.", "Another detection confirmed that this identity was taken over."),
    ("identity_suspected", "이 계정이 다른 탐지에서 의심 대상으로 나왔습니다.", "Another detection suspects this identity."),
    ("many_secrets_after_new_right", "권한을 새로 받은 직후 하루 동안 여러 리소스의 비밀 값을 조회했습니다.", "The identity read secrets of many resources within a day, shortly after it got a new right."),
    ("prepared_by_suspect", "의심 계정이 이 계정에 권한이나 비밀을 추가했습니다.", "A suspected identity gave this identity a right or a credential."),
    ("same_address_as_suspect", "의심 계정이 쓴 주소에서 작업했습니다.", "The identity worked from an address that a suspected identity used."),
    ("azure_refused", "Azure가 권한이 없다고 거부했습니다.", "Azure refused the request for lack of rights."),
    ("ended_with_error", "요청이 오류로 끝났습니다. 권한 거부인지는 기록에 없습니다.", "The request ended with an error. The record does not say that it was a refusal."),
    ("succeeded_after_refusal", "거부된 뒤에 다시 시도해 성공했습니다.", "It succeeded after an earlier refusal."),
    ("registered_work", "등록된 정상 업무입니다.", "People registered this as normal work."),
    ("azure_service_acts", "Azure 서비스가 스스로 한 작업입니다.", "An Azure service did this by itself."),
    ("same_act_on_earlier_days", "같은 작업을 앞선 여러 날에도 했습니다.", "The same act happened on several earlier days."),
    ("usual_address", "평소 쓰던 주소 또는 회사 주소에서 했습니다.", "It came from a usual address or a company address."),
    ("address_not_usual", "이 계정이 평소 쓰지 않던 주소입니다.", "The identity does not usually work from this address."),
    ("role_named_for_reading_allows_it", "이름은 조회용인 역할이 이 작업을 허용했습니다.", "A role whose name promises reading only allowed this act."),
    ("role_changed_before_use", "작업 전에 이 역할의 허용 범위가 바뀌었습니다.", "The content of the role was changed before the act."),
    ("first_use_after_read", "키 조회 뒤 처음 보는 네트워크에서 이 리소스를 쓰기 시작했습니다. 같은 키를 썼다는 직접 기록은 아닙니다.", "After the read, a new network began to use this resource. The records do not prove that it used the same key."),
    ("calls_go_on", "그 네트워크의 성공한 호출이 최근 하루에도 있습니다.", "Successful calls from that network go on within the last day."),
    ("no_revoke_record", "임시 접근을 회수한 기록이 없습니다.", "No record shows that the temporary access was taken back."),
    ("issued_and_revoked_in_pairs", "같은 앱이 발급과 회수를 매번 짝지어 했습니다. 백업의 방식입니다.", "The same application issued and took back each access, as a backup does."),
    ("role_given", "역할을 부여했습니다.", "A role was given."),
    ("requests_to_account", "이 AI 계정으로 온 성공한 요청이 있습니다.", "Requests to this AI account succeeded."),
    ("subscription_canceled", "구독을 취소했습니다.", "The subscription was canceled."),
    ("access_elevated", "전체 구독을 관리하는 권한으로 스스로 올렸습니다.", "The identity elevated itself to manage every subscription."),
    ("policy_changed", "Azure Policy의 할당, 정의 또는 예외가 바뀌었습니다.", "An assignment, definition, or exemption of Azure Policy was changed."),
    ("quota_changed", "할당량을 바꿨습니다.", "A quota was changed."),
    ("model_deployed", "AI 모델 배포를 만들거나 바꿨습니다.", "An AI model deployment was created or changed."),
    ("publishing_access_opened", "앱 관리 사이트(SCM)의 암호 접속을 켰거나 이 사이트에 접속했습니다.", "Password access to the management site (SCM) was switched on or used."),
    ("little_history_and_new_network", "기록이 적은 사용자가 처음 보는 네트워크와 통신사에서 로그인했습니다.", "A user with little history signed in from a new network and carrier."),
    ("network_became_usual", "그 뒤로도 여러 날 같은 네트워크를 썼습니다.", "The user kept using this network on later days."),
    ("target_is_suspect", "비밀이 추가된 앱이나 관리 ID가 의심 대상입니다.", "The application or identity that got the credential is suspected."),
    ("many_secrets_in_a_day", "하루 동안 여러 리소스의 비밀 값을 조회했습니다.", "Secrets of many resources were read within a day."),
    ("answers_a_case", "앞서 찾은 항목에 대한 조치입니다.", "This answers an earlier case."),
    ("replaced_by_suspect", "의심 계정이 키를 바꿨습니다. 새 키도 노출된 것으로 봅니다.", "A suspected identity replaced the key, so the new key counts as exposed."),
    // What the records do not show
    ("caller_not_recorded", "누가 했는지 기록에 없습니다.", "The record does not say who did it."),
    ("address_not_recorded", "어느 주소에서 했는지 기록에 없습니다.", "The record does not say from which address."),
    ("end_not_recorded", "Azure가 요청을 받은 기록만 있고 끝난 결과가 없습니다.", "Azure accepted the request, but no record says how it ended."),
    ("use_of_the_key_not_visible", "이 키가 쓰였는지 볼 수 있는 기록이 연결되지 않았습니다.", "No connected record shows whether the key was used."),
    ("use_before_the_read_not_known", "키 조회 전에 누가 썼는지 기록이 없어, 처음 보는 네트워크인지 확실하지 않습니다.", "Earlier use is not on record, so the network may not be new."),
    ("duration_not_recorded", "임시 접근이 언제 끝나는지 기록에 없습니다.", "The record does not say when the temporary access ends."),
    ("download_not_visible", "디스크 내용을 내려받았는지는 Azure 기록에 남지 않습니다.", "Azure keeps no record of whether the disk was downloaded."),
    ("command_text_not_visible", "실행한 명령의 내용은 활동 로그에 없습니다.", "The Activity Log does not hold the text of the command."),
    ("carrier_not_recorded", "로그인 기록에 통신사가 없습니다.", "The sign-in record has no carrier."),
    ("kind_of_app_not_known", "앱인지 관리 ID인지 구분되지 않습니다. 관리 ID라면 바꿀 비밀이 없습니다.", "It is not known whether this is an application or a managed identity. A managed identity has no secret to replace."),
    ("evidence_list_shortened", "근거가 많아 최근 것만 보여 줍니다.", "There is more evidence than shown here; the latest is kept."),
    // Priority
    ("breach_confirmed_and_open", "침해가 확인됐고 조치가 끝나지 않았습니다.", "The breach is confirmed and not fixed yet."),
    ("attacker_may_be_active", "의심되는 사용이 최근 하루에도 계속됩니다.", "The suspicious use goes on within the last day."),
    ("whole_tenant_at_risk", "의심 계정이 구독 또는 전체 권한에 영향을 주는 변경을 했습니다.", "A suspect made a change that affects whole subscriptions."),
    ("suspected_and_open", "공격이 의심되고 조치가 끝났다는 기록이 없습니다.", "An attack is suspected, and no record shows that it is fixed."),
    ("breach_confirmed_but_fixed", "침해가 확인됐지만 필요한 조치는 기록으로 확인됐습니다. 그동안의 피해는 따로 확인해야 합니다.", "The breach is confirmed and the fix is on record. What was lost before still has to be checked."),
    ("rare_change_of_wide_effect", "드물고 영향이 넓은 변경이라 바로 확인해야 합니다.", "The change is rare and has a wide effect, so it has to be checked soon."),
    ("not_reviewed_yet", "정상인지 아직 확인되지 않았습니다.", "Nobody has checked yet whether this is normal."),
    ("suspected_but_fixed", "공격이 의심되지만 조치는 기록으로 확인됐습니다.", "An attack is suspected, and the fix is on record."),
    ("attempt_by_suspect", "의심 계정의 시도이지만 성공하지 못했습니다.", "A suspect tried it without success."),
    ("no_work_left", "지금 할 일이 없습니다.", "Nothing has to be done now."),
    // Links
    ("used", "사용됨", "Used"),
    ("reachable", "닿을 수 있음", "Reachable"),
    ("blocked", "막힘", "Blocked"),
    ("management", "Azure 관리 작업", "Azure management"),
    ("key", "조회된 키", "Key that was read"),
    ("disk_link", "디스크 임시 접근", "Temporary disk access"),
    ("role", "부여된 역할", "Role that was given"),
    ("credential", "추가된 비밀이나 연합 자격 증명", "Credential that was added"),
    // Accounts
    ("directory_read_refused", "Entra 조회 권한이 없어 계정 상태를 모릅니다.", "FDAI may not read this account in Entra, so its state is unknown."),
    ("account_not_found", "Entra에 없는 계정입니다. 삭제됐을 수 있습니다.", "Entra does not know this account. It may be deleted."),
    ("vault_rights_not_checked", "Key Vault 안의 권한은 확인하지 않아 왜 읽을 수 있었는지 모릅니다.", "Rights inside the Key Vault are not checked, so why the read was allowed is not known."),
    ("directory_not_read_now", "이번에는 Entra를 읽지 못해 계정 상태를 모릅니다. FDAI가 다시 읽습니다.", "Entra could not be read this time, so the state of the account is unknown. FDAI reads it again."),
    ("directory_reads_switched_off", "이 설치에서 Entra 조회를 꺼 두어 계정 상태를 모릅니다.", "This installation does not read Entra, so the state of the account is unknown."),
    ("roles_read_refused", "FDAI에 역할을 볼 권한이 없어 남은 역할을 모릅니다. 구독에 읽기 권한자(Reader) 역할이 필요합니다.", "FDAI may not see roles, so the roles that are left are unknown. It needs the Reader role on the subscription."),
    ("roles_not_read_now", "시간이 모자라거나 Azure 조회가 실패해 남은 역할을 모릅니다. FDAI가 다시 읽습니다.", "The read ran out of time or failed, so the roles that are left are unknown. FDAI reads them again."),
    ("object_id_not_recorded", "기록에 계정의 개체 ID가 없어 남은 역할을 찾지 못했습니다.", "The record has no object ID of the account, so its roles could not be looked up."),
    ("roles_of_some_subscriptions_only", "일부 구독의 역할만 읽었습니다.", "Only the roles in some subscriptions were read."),
    ("not_checked_yet", "아직 확인하지 않았습니다.", "Not checked yet."),
    ("sessions_not_applicable", "앱과 관리 ID에는 취소할 로그인 세션이 없습니다.", "An application or managed identity has no sign-in session to revoke."),
    // Why a read is not complete
    ("read_failed", "읽지 못했습니다.", "The read failed."),
    ("read_refused", "읽을 권한이 없습니다.", "FDAI has no right to read it."),
    ("answer_was_cut", "양이 많아 일부만 읽었습니다.", "Only a part was read, because there is too much."),
    ("no_workspace", "연결된 Log Analytics 작업 영역이 없습니다.", "No Log Analytics workspace is connected."),
    ("only_some_resource_groups", "지정한 리소스 그룹만 읽습니다.", "Only the chosen resource groups are read."),
    ("no_record_ever_arrived", "이 자료에서 기록이 온 적이 없습니다.", "No record ever arrived from this source."),
    ("out_of_time", "시간이 모자라 다 읽지 못했습니다.", "There was not enough time to read everything."),
    ("older_than_azure_keeps", "Azure가 보관하는 기간이 지났습니다.", "Azure does not keep records that long."),
    // Steps
    ("every_key_replaced", "조회된 모든 키 교체", "Replace every key that was read"),
    ("see_each_resource", "리소스별 항목에서 확인", "See the case of each resource"),
    ("secret_replaced", "비밀 값 교체", "Replace the secret"),
    ("first_key_replaced", "첫 번째 키 교체", "Replace the first key"),
    ("second_key_replaced", "두 번째 키 교체", "Replace the second key"),
    ("access_revoked", "임시 접근 회수", "Take back the temporary access"),
    ("role_removed", "역할 회수", "Remove the role"),
    ("account_removed", "AI 계정 삭제", "Delete the AI account"),
    ("credential_removed", "추가된 비밀이나 연합 자격 증명 삭제", "Remove the added credential"),
    ("app_secrets_replaced", "앱의 비밀 교체", "Replace the secrets of the application"),
    ("address_blocked", "주소 차단", "Block the address"),
    ("machine_checked", "명령이 실행된 대상 점검", "Check the machine or cluster"),
    ("change_reverted", "변경이 의도한 것인지 확인하고 되돌리기", "Check the change and revert it"),
    ("user_asked", "본인에게 확인", "Ask the user"),
    // How a step is known
    ("activity_record", "실제 작업 기록으로 확인", "Proven by an activity record"),
    ("resource_deleted", "리소스가 삭제됨", "The resource was deleted"),
    ("resource_read", "Azure의 현재 상태로 확인", "Proven by the current state in Azure"),
    ("expired", "발급된 시간이 지나 끝남", "The issued time is over"),
    ("no_removal_record", "삭제한 기록 없음", "No record of a removal"),
    ("no_replacement_record", "교체한 기록 없음", "No record of a replacement"),
    ("no_end_record", "회수한 기록 없음", "No record of an end"),
    ("replacement_not_recorded", "이 서비스는 교체 여부를 기록으로 알 수 없음", "This service leaves no record that proves a replacement"),
    ("key_name_not_recorded", "교체 기록은 있으나 어느 키인지 없음", "A key was replaced, but the record does not say which one"),
    ("entra_changes_not_connected", "Entra 변경 기록이 연결되지 않음", "Entra change records are not connected"),
    ("needs_a_person", "사람이 확인해야 함", "A person has to check"),
    // Why it was allowed
    ("not_actions_do_not_deny", "다른 역할의 NotActions에 있지만 거부는 아니므로 이 역할로 허용됩니다.", "Another role excludes it in NotActions. That is not a denial, so this role still allows it."),
    ("excluded_by_not_actions", "알려진 역할은 이 작업을 NotActions로 뺍니다. 다른 역할이 허용했을 수 있습니다.", "The known role leaves this act out through NotActions. Another role must have allowed it."),
    ("groups_not_known", "이 계정이 속한 그룹을 알 수 없습니다.", "The groups of this identity are not known."),
    ("role_content_not_known", "허용 내용을 읽지 못한 역할이 있습니다.", "The content of a role could not be read."),
    ("roles_not_readable_here", "FDAI에 이곳의 역할을 볼 권한이 없습니다.", "FDAI may not see the roles at this place."),
    ("no_known_role_allows_it", "허용한 역할을 찾지 못했습니다. 왜 허용됐는지 모릅니다.", "No known role allows it. The reason is unknown."),
    ("activation_not_known", "한시적으로 켠 권한(PIM)인지는 기록에 없습니다.", "The records do not show whether the role was activated for a limited time (PIM)."),
    // Messages about a case
    ("key_used_by_stranger", "조회된 키의 리소스를 처음 보는 네트워크가 쓰기 시작했습니다.", "A new network began to use the resource whose key was read."),
    ("still_open_after_a_day", "하루가 지났지만 조치한 기록이 없습니다.", "A day has passed without a record of a fix."),
    // Sources
    ("activity_log", "Azure 활동 로그(구독)", "Azure Activity Log (subscription)"),
    ("management_group_log", "Azure 활동 로그(관리 그룹)", "Azure Activity Log (management group)"),
    ("tenant_log", "Azure 활동 로그(테넌트 루트)", "Azure Activity Log (tenant root)"),
    ("entra_sign_ins", "Entra 로그인 기록", "Entra sign-in logs"),
    ("entra_changes", "Entra 감사 기록", "Entra audit logs"),
    ("ai_requests", "AI 서비스 요청 로그", "AI service request logs"),
    ("storage_requests", "저장소 요청 로그", "Storage request logs"),
    ("key_vault", "Key Vault 감사 로그", "Key Vault audit logs"),
    ("publishing", "App Service 게시 접속 로그", "App Service publishing logs"),
    ("roles", "역할 할당(RBAC)", "Role assignments (RBAC)"),
    ("observed", "모두 읽음", "Read completely"),
    ("not_connected", "연결 안 됨", "Not connected"),
    ("who_asked_for_a_secret", "누가 비밀 값을 조회했나", "Who asked for a secret"),
    ("who_issued_a_disk_link", "누가 디스크 임시 접근을 발급했나", "Who issued access to a disk"),
    ("who_ran_a_command", "누가 원격 명령을 실행했나", "Who ran a remote command"),
    ("was_a_key_replaced", "키가 교체됐나", "Was a key replaced"),
    ("policy_changes_above_the_subscription", "구독 위에서 정책이 바뀌었나", "Were policies changed above the subscription"),
    ("roles_given_above_the_subscription", "구독 위에서 역할이 부여됐나", "Were roles given above the subscription"),
    ("who_elevated_their_access", "누가 전체 관리 권한으로 올렸나", "Who elevated their access"),
    ("was_the_account_taken_over", "계정이 탈취됐나", "Was the account taken over"),
    ("which_network_did_the_user_come_from", "사용자가 어느 네트워크에서 왔나", "Which network did the user come from"),
    ("who_added_an_app_secret", "누가 앱에 비밀을 추가했나", "Who added a secret to an application"),
    ("was_an_app_secret_replaced", "앱의 비밀이 교체됐나", "Was an application secret replaced"),
    ("who_used_an_ai_key", "누가 AI 키를 썼나", "Who used an AI key"),
    ("do_calls_go_on", "성공한 호출이 계속되나", "Do successful calls go on"),
    ("was_a_storage_key_used", "저장소 키가 쓰였나", "Was a storage key used"),
    ("who_read_a_vault_secret", "누가 Key Vault 비밀을 읽었나", "Who read a Key Vault secret"),
    ("who_reached_the_management_site", "누가 앱 관리 사이트에 접속했나", "Who reached the management site"),
    ("why_was_it_allowed", "왜 허용됐나", "Why was it allowed"),
    ("does_the_role_still_exist", "의심 계정이 준 역할이 남아 있나", "Does the role still exist"),
    ("reader_on_subscription", "FDAI에 구독의 읽기 권한(Reader)", "Reader on the subscription for FDAI"),
    ("reader_on_management_group", "FDAI에 관리 그룹의 읽기 권한(Reader)", "Reader on the management group for FDAI"),
    ("monitoring_reader_at_root", "FDAI에 테넌트 루트의 읽기 권한", "Reader at the tenant root for FDAI"),
    ("entra_logs_to_log_analytics", "Entra 진단 설정에서 로그인과 감사 로그를 Log Analytics로 보내기", "Send Entra sign-in and audit logs to Log Analytics"),
    ("ai_request_logs", "AI 계정의 진단 설정에서 RequestResponse 켜기", "Switch on RequestResponse in the diagnostic settings of the AI accounts"),
    ("storage_request_logs", "저장소의 진단 설정에서 StorageRead와 StorageWrite 켜기", "Switch on StorageRead and StorageWrite in the diagnostic settings of the storage services"),
    ("key_vault_logs", "Key Vault의 진단 설정에서 AuditEvent 켜기", "Switch on AuditEvent in the diagnostic settings of the vaults"),
    ("app_service_audit_logs", "앱의 진단 설정에서 AppServiceAuditLogs 켜기", "Switch on AppServiceAuditLogs in the diagnostic settings of the apps"),
    ("plain_get_requests", "단순 조회(GET). 무엇을 둘러봤는지 알 수 없습니다.", "Plain GET requests, so what someone looked at stays unknown"),
    ("content_of_the_answer", "응답에 담긴 비밀 값과 내용", "The secret or content in the answer"),
    ("user_agent", "요청한 프로그램(User-Agent)", "The program that sent the request (user agent)"),
    ("commands_inside_the_cluster", "AKS 안에서 직접 실행한 명령. AKS 감사 로그가 따로 필요합니다.", "Commands run directly inside a cluster. They need the AKS audit logs."),
    ("who_held_a_stolen_token", "훔친 토큰을 실제로 가진 사람", "Who really held a stolen token"),
    ("which_key_was_used", "두 키 중 어느 것이 쓰였는지", "Which of the two keys was used"),
    ("text_of_the_request", "질문과 답변의 내용", "The text of prompts and answers"),
    ("use_of_a_disk_link", "발급된 링크로 디스크를 내려받았는지", "Whether a disk was downloaded through an issued link"),
    ("commands_in_the_management_site", "관리 사이트에서 실행한 명령", "Commands run in the management site"),
    ("roles_at_the_time_of_the_act", "작업 당시의 역할. 지금 있는 역할로 추정합니다.", "The roles at the time of the act. FDAI concludes from the roles that it knows now."),
];

#[must_use]
pub fn label(code: &str) -> Option<Label> {
    LABELS.iter().find(|(c, _, _)| *c == code).map(|(_, ko, en)| Label { ko: (*ko).to_string(), en: (*en).to_string() })
}

/// Sentences for the codes that these cases and sources use.
#[must_use]
pub fn labels_for(report: &InvestigationReport) -> BTreeMap<String, Label> {
    let text = |v: serde_json::Value| v.as_str().map(String::from).unwrap_or_default();
    let mut codes: Vec<String> = Vec::new();
    for c in &report.cases {
        codes.extend([
            serde_json::json!(c.verdict), serde_json::json!(c.certainty), serde_json::json!(c.topic), serde_json::json!(c.normal_reason),
            serde_json::json!(c.remediation.state),
        ].map(text));
        codes.extend(c.reasons.iter().flat_map(|r| [r.code.clone(), text(serde_json::json!(r.certainty))]));
        codes.extend(c.why_allowed.iter().flat_map(|w| w.notes.clone()));
        codes.extend(c.remediation.steps.iter().flat_map(|s| [s.code.clone(), s.basis.clone(), text(serde_json::json!(s.state))]));
        codes.extend(c.unknowns.iter().chain(&c.priority_because).cloned());
        codes.extend(c.history.iter().flat_map(|h| h.because.iter().cloned().chain([h.from.clone(), h.to.clone()])));
    }
    for s in &report.coverage {
        codes.extend([s.source.clone(), text(serde_json::json!(s.state))]);
        codes.extend(s.open_questions.iter().chain(&s.enable).chain(&s.never_shows).cloned());
        codes.extend(s.collections.iter().map(|c| c.why_not.clone()));
    }
    for l in report.incidents.iter().flat_map(|i| &i.links) {
        codes.extend([l.via.clone(), text(serde_json::json!(l.state))]);
    }
    codes.extend(report.accounts.iter().flat_map(|a| a.not_known_because.clone()));
    codes.extend(report.keys.iter().flat_map(|k| &k.keys).flat_map(|k| [k.code.clone(), text(serde_json::json!(k.state))]));
    codes.into_iter().filter_map(|c| label(&c).map(|l| (c, l))).collect()
}
