// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ENTRA ID SIGN-INS AND DIRECTORY CHANGES ---------------- */
    (() => {
      /** name, what it means, what to do, and whether it is a recorded change rather than an attack sign. */
      const CATEGORY = {
        password_spray: { name: ["여러 계정에 암호 대입", "Password spray"], why: ["한 곳에서 여러 계정에 암호를 넣어 본 흔적입니다.", "One source tried passwords on many accounts."] },
        impossible_travel: { name: ["먼 두 곳에서 잇따른 로그인", "Impossible travel"], why: ["짧은 시간에 오갈 수 없는 두 곳에서 같은 계정이 로그인했습니다.", "One account signed in from two places too far apart for the time between."], todo: ["본인이 VPN 등을 쓴 것인지 확인하세요. 아니면 로그인 세션을 끊고 최근 인증 수단 변경을 확인하세요.", "Ask whether the person used a VPN. If not, end the sessions and check recent changes to the sign-in methods."] },
        mfa_fatigue: { name: ["MFA 승인 요청 반복", "Repeated MFA prompts"], why: ["짧은 시간에 MFA 승인 요청이 여러 번 갔습니다.", "Many MFA prompts were sent in a short time."] },
        revoked_sp_secret: { name: ["만료 · 폐기된 앱 암호 사용", "Expired or revoked app secret in use"], why: ["앱이 더는 쓸 수 없는 암호나 인증서로 로그인을 시도했습니다.", "An app tried to sign in with a secret or certificate that is no longer valid."], todo: ["호출한 앱을 찾아 새 암호나 관리 ID로 바꾸고, 쓰지 않는 앱이면 호출을 멈추세요.", "Find the calling app and move it to a new secret or a managed identity. If the app is unused, stop the calls."] },
        sp_secret_replay: { name: ["한 앱 암호를 여러 곳에서 사용", "App secret used from many places"], why: ["같은 앱 암호로 서로 다른 주소에서 로그인했습니다.", "The same app secret was used to sign in from different addresses."], todo: ["모두 아는 서버인지 확인하세요. 모르는 주소가 있으면 앱 암호를 바꾸고 허용 IP를 정하세요.", "Check that every address is a server you know. If not, replace the secret and limit the allowed IPs."] },
        legacy_auth: { name: ["오래된 방식의 로그인", "Legacy authentication"], why: ["MFA를 쓸 수 없는 오래된 방식으로 로그인했습니다.", "The sign-in used an old protocol that cannot use MFA."] },
        ca_block_burst: { name: ["조건부 액세스 차단 급증", "Burst of Conditional Access blocks"], why: ["조건부 액세스가 막은 로그인이 갑자기 늘었습니다.", "Conditional Access blocked many more sign-ins than usual."] },
        high_risk_signin: { name: ["위험한 로그인", "Risky sign-in"], why: ["Microsoft Entra ID가 위험하다고 판정한 로그인입니다.", "Microsoft Entra ID rated this sign-in as risky."], todo: ["본인이 한 로그인인지 확인하세요. 아니면 세션을 끊고 암호를 바꾸세요.", "Ask whether the person signed in. If not, end the sessions and change the password."] },
        script_ua_anomaly: { name: ["사용자 계정의 스크립트 로그인", "Script sign-in with a user account"], why: ["사람 계정으로 스크립트나 명령줄 도구가 로그인했습니다.", "A script or command line tool signed in with a personal account."], todo: ["승인된 자동화인지 확인하세요. 아니면 세션을 끊고 암호를 바꾸세요.", "Check that the automation is approved. If not, end the sessions and change the password."] },
        signin_anomaly: { name: ["평소와 다른 로그인", "Unusual sign-in"], why: ["평소와 다른 로그인 기록이 있습니다.", "The sign-in differs from the usual pattern."] },
        privileged_role_change: { change: true, name: ["관리자 역할 변경", "Administrator role change"], why: ["높은 권한이 있는 관리자 역할이 부여되거나 바뀌었습니다.", "A highly privileged administrator role was granted or changed."], todo: ["승인받은 변경인지 확인하고, 상시 권한이 필요 없으면 필요할 때만 켜는 방식(PIM)으로 바꾸세요.", "Check that the change was approved. If standing access is not needed, make it eligible through PIM."] },
        app_credential_change: { change: true, name: ["앱 암호 · 인증서 변경", "App secret or certificate change"], why: ["앱에 새 암호, 인증서, 연합 자격 증명 또는 소유자가 추가되었습니다.", "A secret, certificate, federated credential or owner was added to an app."], todo: ["승인받은 변경인지 확인하고, 모르는 자격 증명은 지우세요.", "Check that the change was approved and remove credentials that nobody knows."] },
        mass_app_mutation: { change: true, name: ["짧은 시간에 앱 여러 개 변경", "Many app changes at once"], why: ["짧은 시간에 앱 설정이 여러 번 바뀌었습니다.", "App settings changed many times in a short time."] },
        ca_policy_change: { change: true, name: ["조건부 액세스 정책 변경", "Conditional Access policy change"], why: ["로그인 조건을 정하는 정책이 바뀌었습니다.", "A policy that controls who can sign in was changed."] },
        consent_grant_change: { change: true, name: ["앱 권한 동의", "App permission consent"], why: ["앱에 조직 데이터를 읽거나 바꿀 권한을 동의했습니다.", "An app was given permission to read or change organization data."], todo: ["앱과 권한 범위를 확인하고, 필요 없는 동의는 거두세요.", "Check the app and its permissions, and revoke consent that is not needed."] },
        device_code_flow: { name: ["기기 코드로 로그인", "Device code sign-in"], why: ["다른 기기에 코드를 넣는 방식으로 로그인했습니다. 코드를 가로채는 공격에 자주 쓰이는 방식입니다.", "The sign-in used a code typed on another device, a method that is often abused."], todo: ["본인이 직접 한 로그인인지 확인하세요. 아니면 세션을 끊고, 필요 없으면 이 로그인 방식을 막으세요.", "Ask whether the person did this. If not, end the sessions, and block this method if nobody needs it."] },
        mfa_bypass_suspect: { name: ["MFA 우회 의심", "Possible MFA bypass"], why: ["MFA를 거치지 않았거나 피해 간 것으로 보이는 로그인입니다.", "The sign-in seems to have avoided MFA."] },
        cross_tenant_ropc_bypass: { name: ["다른 조직을 거친 암호 직접 로그인", "Password sign-in through another tenant"], why: ["다른 조직을 거쳐 MFA 없이 암호만으로 로그인한 흔적입니다.", "A password-only sign-in went through another tenant and avoided MFA."] },
        proxy_pool_takeover: { name: ["여러 주소를 바꿔 가며 로그인", "Sign-in from rotating addresses"], why: ["주소를 계속 바꾸면서 같은 계정에 로그인했습니다. 계정이 넘어갔을 수 있습니다.", "One account was used from constantly changing addresses. It may be taken over."] },
        lockout_dos: { name: ["계정 잠김 반복", "Repeated account lockouts"], why: ["잘못된 암호가 반복되어 계정이 잠겼습니다.", "Accounts were locked by repeated wrong passwords."] },
        legacy_auth_blocked: { name: ["막힌 오래된 방식의 로그인", "Blocked legacy authentication"], why: ["오래된 방식의 로그인 시도를 정책이 막았습니다. 로그인되지는 않았습니다.", "A policy blocked sign-ins with an old protocol. Nobody got in."] },
        account_creation_burst: { change: true, name: ["짧은 시간에 계정 여러 개 생성", "Many accounts created at once"], why: ["짧은 시간에 새 계정이 여러 개 만들어졌습니다.", "Many new accounts were created in a short time."] },
        risk_dismissal_burst: { change: true, name: ["사용자 위험 표시를 한꺼번에 해제", "Many user risks dismissed at once"], why: ["위험하다고 표시된 사용자를 짧은 시간에 여러 명 정상으로 바꾸었습니다.", "Many users flagged as risky were marked safe in a short time."] },
        mass_user_delete: { change: true, name: ["짧은 시간에 사용자 여러 명 삭제", "Many users deleted at once"], why: ["짧은 시간에 사용자가 여러 명 삭제되었습니다.", "Many users were deleted in a short time."] },
        mass_user_restore: { change: true, name: ["짧은 시간에 사용자 여러 명 복원", "Many users restored at once"], why: ["삭제된 사용자가 짧은 시간에 여러 명 복원되었습니다.", "Many deleted users were restored in a short time."] },
        account_attack: { name: ["한 계정에서 이어진 공격", "Attack on one account"], why: ["한 계정에서 시작한 공격 단계가 이어졌습니다.", "Several steps of one attack on an account followed each other."], todo: ["이 계정의 세션을 끊고 암호를 바꾼 뒤, 단계에 나온 인증 수단, 앱 비밀값, 역할을 모두 되돌리세요.", "End the sessions, change the password, and undo every sign-in method, app secret and role in the steps."] },
        account_cluster: { name: ["같은 도구로 여러 계정 로그인", "One tool signed in to many accounts"], why: ["같은 도구가 한 시간 안에 여러 계정으로 MFA 없이 로그인했습니다.", "The same tool signed in to several accounts within an hour without MFA."], todo: ["이 계정들의 세션을 모두 끊고 암호를 바꾸세요. 공격 목록에 같은 암호를 쓴 계정이 더 있는지 확인하세요.", "End the sessions of all these accounts, change their passwords, and look for more accounts with the same password."] },
        sensitive_token: { name: ["스크립트가 중요한 서비스 접근 권한을 받음", "Script got access to a sensitive service"], why: ["암호만으로 로그인한 스크립트가 중요한 서비스의 토큰을 받았습니다.", "A script that signed in with only a password got a token for a sensitive service."], todo: ["세션을 끊고, 그 서비스에서 최근에 읽거나 바꾼 데이터를 확인하세요.", "End the sessions and check what was read or changed in that service."] },
        blocked_address_signin: { name: ["막아야 할 주소에서 로그인 성공", "Sign-in from a blocked address"], why: ["정책이 막기로 한 주소에서 로그인에 성공했습니다.", "A sign-in succeeded from an address the policies are meant to block."], todo: ["세션을 끊고, 이 로그인을 막지 못한 정책의 예외와 대상을 확인하세요.", "End the sessions and check the exclusions and scope of the policy that let it through."] },
        attacker_address_return: { name: ["공격에 쓰인 주소에서 로그인", "Sign-in from an attacker's address"], why: ["앞서 공격에 쓰인 주소에서 로그인했습니다.", "A sign-in came from an address used in an earlier attack."], todo: ["본인이 한 로그인인지 확인하고, 아니면 세션을 끊고 그 주소를 막으세요.", "Ask whether the person signed in. If not, end the sessions and block the address."] },
        sp_new_source: { name: ["앱이 처음 보는 주소에서 로그인", "App signed in from a new address"], why: ["앱이 처음 보는 주소와 비밀값으로 로그인했습니다.", "An app signed in from a new address with a secret it had not used before."], todo: ["아는 서버인지 확인하고, 모르면 비밀값을 지우고 앱이 한 일을 확인하세요.", "Check that you know the server. If not, delete the secret and review what the app did."] },
        return_after_response: { name: ["대응 뒤 다시 로그인", "Sign-in after the response"], why: ["대응한 뒤에도 공격자 방식의 로그인이 다시 성공했습니다.", "After the response, a sign-in in the attacker's way succeeded again."], todo: ["남은 세션, 앱 비밀값, 인증 수단, 등록된 기기를 모두 확인하고 다시 끊으세요.", "Check and remove remaining sessions, app secrets, sign-in methods and registered devices."] },
        admin_off_network: { change: true, name: ["회사 네트워크 밖에서 관리 작업", "Admin change from outside the network"], why: ["회사 네트워크 밖에서 중요한 관리 작업을 했습니다.", "A sensitive administrative change was made from outside the company network."], todo: ["담당자가 직접 한 작업인지 확인하세요.", "Ask the administrator whether they made this change."] },
        persistence_after_signin: { change: true, urgent: true, name: ["의심스러운 로그인 뒤 재접속 수단 추가", "Way back in after a suspicious sign-in"], why: ["의심스러운 로그인 뒤에 다시 들어올 수단을 남겼습니다.", "After a suspicious sign-in the account kept a way back in."], todo: ["추가된 인증 수단, 앱 비밀값, 계정, 기기를 지우고 세션을 끊으세요.", "Remove the added sign-in method, app secret, account or device, and end the sessions."] },
        early_risk_dismissal: { change: true, urgent: true, name: ["침해된 계정의 위험 표시 해제", "Risk of a compromised account dismissed"], why: ["침해로 확정된 계정의 위험 표시를 암호 재설정 없이 해제했습니다.", "The risk of a compromised account was dismissed without a password reset."], todo: ["암호를 바꾸고 세션을 끊은 뒤에만 위험 표시를 해제하세요.", "Dismiss the risk only after the password was changed and the sessions were ended."] },
        contained_account_enabled: { change: true, urgent: true, name: ["막은 계정을 다시 켬", "Blocked account switched on again"], why: ["공격 흔적 때문에 막은 계정을 암호 재설정 없이 다시 켰습니다.", "An account blocked after signs of an attack was switched on again without a new password."], todo: ["누가 왜 켰는지 확인하고, 암호와 인증 수단을 새로 정하기 전에는 다시 막으세요.", "Ask who switched it on and why. Block it again until the password and sign-in methods are new."] },
        owner_then_secret: { change: true, urgent: true, name: ["앱 소유자가 된 뒤 암호 추가", "New app owner added a secret"], why: ["앱의 소유자가 된 계정이 곧이어 그 앱에 비밀값을 추가했습니다.", "An account became owner of an app and then added a secret to it."], todo: ["승인받은 작업인지 확인하고, 아니면 비밀값과 소유자를 지우세요.", "Check that this was approved. If not, remove the secret and the owner."] },
        domain_federation_change: { change: true, urgent: true, name: ["도메인 로그인 방식 변경", "Domain federation change"], why: ["도메인의 로그인 방식이 바뀌었습니다. 새 설정을 가진 사람은 누구로든 로그인할 수 있습니다.", "How a domain signs in was changed. Whoever controls the new setting can sign in as anyone."], todo: ["승인받은 작업인지 바로 확인하고, 아니면 원래 설정으로 되돌리세요.", "Check at once that this was approved. If not, restore the earlier setting."] },
        auth_policy_change: { change: true, name: ["조직 전체 로그인 정책 변경", "Tenant-wide sign-in policy change"], why: ["조직 전체의 로그인 정책이 바뀌었습니다.", "A tenant-wide sign-in policy was changed."], todo: ["약한 인증 방법을 켜거나 보호를 끈 것이 아닌지 확인하세요.", "Check that no weak method was switched on and no protection was switched off."] },
        mass_account_enable: { change: true, name: ["짧은 시간에 계정 여러 개 켬", "Many accounts switched on at once"], why: ["짧은 시간에 계정을 여러 개 켰습니다.", "Many accounts were switched on in a short time."], todo: ["승인받은 작업인지 확인하고, 사용하지 않는 계정은 다시 막으세요.", "Check that this was approved and block accounts that nobody uses."] },
        mfa_removal_burst: { change: true, urgent: true, name: ["짧은 시간에 인증 수단 여러 개 삭제", "Many sign-in methods removed at once"], why: ["짧은 시간에 여러 사용자의 인증 수단을 지웠습니다.", "The sign-in methods of many users were removed in a short time."], todo: ["승인받은 작업인지 확인하고, 해당 사용자가 직접 다시 등록하게 하세요.", "Check that this was approved and have the users register again themselves."] },
        short_lived_secret: { change: true, urgent: true, name: ["잠깐 쓰고 지운 앱 암호", "Short-lived app secret"], why: ["짧게 쓰고 지웠거나 임시 이름을 단 앱 비밀값이 있습니다.", "An app secret was removed soon after it was added, or has a throwaway name."], todo: ["그 사이에 앱이 로그인하고 한 일을 확인하세요.", "Check what the app did while the secret was valid."] },
        risk_dismissal: { change: true, name: ["사용자 위험 표시 해제", "User risk dismissed"], why: ["위험하다고 표시된 사용자를 정상으로 바꾸었습니다.", "A user flagged as risky was marked safe."] },
        account_compromised_confirmed: { name: ["계정 침해 확정", "Account confirmed as compromised"], why: ["관리자나 보안 도구가 이 계정이 침해되었다고 표시했습니다.", "An administrator or a security tool marked this account as compromised."] },
        mfa_auth_method_change: { change: true, name: ["인증 수단 변경", "Sign-in method change"], why: ["MFA나 다른 인증 수단이 바뀌었습니다.", "MFA or another sign-in method was changed."] },
      };
      const EVENT_NAME = {
        audit_credential_added: ["새 암호나 인증서 추가", "Secret or certificate added"],
        audit_credential_removed: ["암호나 인증서 삭제", "Secret or certificate removed"],
        revoked_secret: ["만료 · 폐기된 암호 사용", "Expired or revoked secret in use"],
      };
      const REASON = {
        graph_token_unavailable: ["Microsoft Graph에 로그인하지 못해 기록을 불러오지 못했습니다.", "The records could not be read because the Microsoft Graph sign-in failed."],
        graph_permission_denied: ["Microsoft Graph 읽기 권한이 없어 기록을 불러오지 못했습니다.", "The records could not be read because the Microsoft Graph read permission is missing."],
        no_live_snapshot_yet: ["아직 한 번도 수집하지 않았습니다. '지금 수집 · 재분석'을 누르세요.", "Nothing has been collected yet. Select Collect and analyze now."],
        signin_protocol_unavailable: ["로그인 기록 일부만 읽었습니다. 비밀번호를 앱에 직접 보내는 로그인(ROPC)이나 비대화형 로그인은 놓칠 수 있습니다. Entra 로그인 로그를 Log Analytics로 보내면 모두 확인합니다.", "Only part of the sign-in log was read. Sign-ins that hand the password to an app (ROPC) or that are non-interactive can be missed. Send the Entra sign-in logs to Log Analytics to check all of them."],
        graph_query_failed: ["일부 기록을 불러오지 못했습니다. 아래 숫자는 읽은 기록만 센 것입니다.", "Some records could not be read. The numbers below count only the records that were read."],
      };
      const PAGE = 10;
      const state = { plane: "all", severity: "all", window: "7d", page: 1, grouped: true, snapshot: null, failed: null, run: 0 };

      const tr = (ko, en) => opsTx(ko, en);
      const byId = (id) => document.getElementById(id);
      const num = (v) => Number(v || 0);
      const list = (v) => (Array.isArray(v) ? v : []);
      const items = (n) => tr(`${n.toLocaleString()}건`, n.toLocaleString());
      const pick = (ko, en) => opsTx(ko || en || "", en || ko || "");
      const when = (iso) => (iso ? opsFormatTime(iso) : "");
      const categoryName = (c) => (CATEGORY[c] ? opsPair(CATEGORY[c].name) : tr("이름이 없는 신호", "Unnamed signal"));
      const planeName = (p) => ({ entra_audit: tr("변경 기록", "Change log"), entra_signin: tr("로그인 기록", "Sign-in log") }[p] || tr("기록 없음", "Not recorded"));
      const shortId = (raw) => String(raw || "").replace(/^(?:actor|app|ip)_/, "").slice(0, 8);
      const person = (raw) => (raw && !/unknown/.test(raw) ? tr(`사용자 ${shortId(raw)}`, `User ${shortId(raw)}`) : tr("사용자 미확인", "Unknown user"));
      const severityName = (s) => opsPair(OPS_SEVERITY_TEXT[s] || OPS_SEVERITY_TEXT.unknown);
      const unread = (d) => d.measurement_state === "not-measured";

      /** A recorded change is something to confirm, not an alarm, so it does not get the red badge. A change that follows an attack does. */
      function verdict(sig) {
        if ((CATEGORY[sig.category]?.change && !CATEGORY[sig.category].urgent) || sig.unlisted) return { text: CATEGORY[sig.category]?.change ? tr("승인 확인", "Confirm approval") : tr("확인 필요", "To check"), tone: "human" };
        return { text: severityName(sig.severity), tone: { critical: "critical", high: "sre" }[sig.severity] || "neutral" };
      }

      function openDrawer(spec, trigger) {
        const off = Boolean(window.fdaiIsPanelDisabled?.("reports"));
        const { links = [], ...next } = spec.next || {};
        const report = off ? [] : [{ label: tr("보안 보고서 열기", "Open the security report"), href: "/evidence/reports?report_id=security-posture-live" }];
        window.FdaiParts.drawer.open({
          ...spec,
          next: spec.next === null ? null : { ...next, links: [...links, ...report] },
          context: { source_domain: "operations", source_panel: "vulnerability-risk", entity_kind: "audit_event", ...spec.context },
        }, trigger);
      }

      /** Total of a kind: the whole period when no filter is on, else the rows that were sent. */
      function kindTotal(category, listed) {
        const all = num(state.snapshot?.category_counts?.[category]);
        return state.plane === "all" && state.severity === "all" ? Math.max(all, listed) : listed;
      }

      function renderFigures(data) {
        const host = byId("entraLogKpiGrid");
        const sum = data?.summary || {};
        const counts = data?.category_counts || {};
        const blind = !data || unread(data);
        const total = (change, only) => Object.entries(counts).reduce((n, [k, v]) => n + (Boolean(CATEGORY[k]?.change) === change && (!only || only.includes(k)) ? num(v) : 0), 0);
        const admin = ["privileged_role_change", "ca_policy_change", "mfa_auth_method_change", "admin_off_network", "persistence_after_signin", "early_risk_dismissal", "contained_account_enabled", "domain_federation_change", "auth_policy_change", "mass_account_enable", "mfa_removal_burst", "risk_dismissal", "risk_dismissal_burst"];
        const odd = total(false);
        const adminChanges = total(true, admin);
        const value = (v) => (state.failed ? undefined : !data ? "…" : blind ? undefined : v);
        const note = (text) => (blind ? "" : text);
        host.replaceChildren(...window.FdaiParts.figures([
          { label: tr("평소와 다른 로그인", "Unusual sign-ins"), value: value(odd), note: note(odd ? tr("본인이 한 로그인인지 확인", "Check who signed in") : tr("최근 7일 동안 없음", "None in 7 days")), alert: !blind && odd > 0, onOpen: !blind && odd ? () => showPlane("entra_signin") : undefined },
          { label: tr("관리 권한 · 로그인 정책 변경", "Admin role and policy changes"), value: value(adminChanges), note: note(tr("승인받은 변경인지 확인", "Check that they were approved")), onOpen: !blind && adminChanges ? () => showPlane("entra_audit") : undefined },
          { label: tr("앱 암호 · 권한 변경", "App secret and permission changes"), value: value(total(true) - adminChanges), note: note(tr("최근 7일", "Last 7 days")), onOpen: !blind && total(true) > adminChanges ? () => showPlane("entra_audit") : undefined },
          { label: tr("살펴본 기록", "Records checked"), value: value(num(sum.signins_evaluated) + num(sum.audit_events_evaluated)), note: note(tr(`로그인 ${num(sum.signins_evaluated).toLocaleString()} · 변경 ${num(sum.audit_events_evaluated).toLocaleString()}`, `${num(sum.signins_evaluated).toLocaleString()} sign-ins · ${num(sum.audit_events_evaluated).toLocaleString()} changes`)) },
        ]).childNodes);
      }

      function showPlane(plane) {
        state.plane = plane;
        state.page = 1;
        const select = byId("entraLogPlaneFilter");
        if (select) select.value = plane;
        fetchEntraLogs();
        byId("entraLogSignalsBody")?.closest(".fp-card")?.scrollIntoView({ block: "start", behavior: "smooth" });
      }

      /** Rows that say the same thing at the same moment are shown once. */
      function uniqueSignals(data) {
        const seen = new Map();
        list(data.recent_signals).forEach((sig) => {
          const key = [sig.timestamp_utc, sig.plane, sig.category, sig.severity, sig.actor_hmac, sig.ip_hmac, sig.summary_ko || sig.summary_en].join("|");
          if (seen.has(key)) seen.get(key).same += 1;
          else seen.set(key, { ...sig, same: 1 });
        });
        return Array.from(seen.values());
      }

      function openSignal(sig, trigger) {
        const kind = CATEGORY[sig.category];
        const v = verdict(sig);
        const ip = sig.ip_hmac && sig.ip_hmac !== "ip_unknown" ? String(sig.ip_hmac) : "";
        const summary = kind ? opsPair(kind.why) : pick(sig.summary_ko, sig.summary_en);
        openDrawer({
          title: categoryName(sig.category),
          badge: v,
          summary: summary || tr("신호의 설명이 기록되지 않았습니다.", "No description was recorded for this signal."),
          facts: [
            [tr("시각", "Time"), when(sig.timestamp_utc)],
            [tr("기록 종류", "Log"), planeName(sig.plane)],
            [tr("사용자", "User"), person(sig.actor_hmac)],
            [tr("접속 주소", "Address"), ip ? tr(`주소 ${shortId(ip)}`, `Address ${shortId(ip)}`) : "", tr("이 기록에는 주소가 없습니다", "This record has no address")],
            [tr("기록된 심각도", "Recorded severity"), severityName(sig.severity)],
            sig.same > 1 ? [tr("같은 신호", "Same signal"), tr(`${sig.same}건을 하나로 표시`, `${sig.same} shown as one`)] : null,
          ].filter(Boolean),
          next: { text: kind?.todo ? opsPair(kind.todo) : pick(sig.recommended_action_ko, sig.recommended_action_en) || tr("Entra 관리 센터에서 이 시각의 기록을 확인하세요.", "Check the record of this time in the Entra admin center.") },
          refs: [
            [tr("공격 기법 (MITRE ATT&CK)", "Attack technique (MITRE ATT&CK)"), sig.mitre_technique],
            [tr("사용자 (가명 처리)", "User (pseudonym)"), sig.actor_hmac],
            [tr("접속 IP (가명 처리)", "Source IP (pseudonym)"), ip],
            [tr("신호 ID", "Signal ID"), sig.signal_id],
          ],
          context: { event_type: sig.category, actor: sig.actor_hmac || "", observed_at: sig.timestamp_utc || "", raw_reason: sig.summary_ko || "" },
          ask: tr(`Entra ID 신호 '${categoryName(sig.category)}'(${when(sig.timestamp_utc)})의 보안 영향과 권장 대응 절차를 설명해 줘.`, `Explain the security impact of the Entra ID signal "${categoryName(sig.category)}" (${when(sig.timestamp_utc)}) and how to respond.`),
        }, trigger);
      }

      const signalLine = (sig) => ({ name: person(sig.actor_hmac), sub: when(sig.timestamp_utc), badge: verdict(sig), onOpen: () => openSignal(sig, true) });

      function openKind(entry, trigger) {
        const sig = entry.rows[0];
        if (entry.rows.length === 1 && entry.total === 1) return openSignal(sig, trigger);
        const kind = CATEGORY[sig.category];
        const people = new Set(entry.rows.map((r) => r.actor_hmac)).size;
        const unlisted = tr("건수만 받았고 목록에는 없습니다", "Only the number was sent, not the records");
        openDrawer({
          title: categoryName(sig.category),
          badge: verdict(sig),
          meta: items(entry.total),
          summary: [kind ? opsPair(kind.why) : pick(sig.summary_ko, sig.summary_en), tr(`최근 7일 동안 ${entry.total.toLocaleString()}건 있었습니다.`, `This happened ${entry.total.toLocaleString()} times in the last 7 days.`)].filter(Boolean),
          facts: [
            [tr("최근 시각", "Latest"), when(sig.timestamp_utc), unlisted],
            [tr("기록 종류", "Log"), planeName(sig.plane)],
            [tr("관련 사용자", "Users"), sig.unlisted ? "" : tr(`${people.toLocaleString()}명`, people.toLocaleString()), unlisted],
            sig.unlisted ? null : [tr("기록된 심각도", "Recorded severity"), severityName(sig.severity)],
          ].filter(Boolean),
          sections: sig.unlisted ? [] : [{
            title: entry.rows.length < entry.total ? tr("최근 기록", "Latest records") : tr("기록", "Records"),
            count: entry.rows.length < entry.total ? tr(`${entry.total.toLocaleString()}건 중 ${entry.rows.length.toLocaleString()}건`, `${entry.rows.length.toLocaleString()} of ${entry.total.toLocaleString()}`) : items(entry.rows.length),
            list: entry.rows.map(signalLine),
          }],
          next: { text: kind?.todo ? opsPair(kind.todo) : pick(sig.recommended_action_ko, sig.recommended_action_en) },
          refs: [[tr("공격 기법 (MITRE ATT&CK)", "Attack technique (MITRE ATT&CK)"), sig.mitre_technique]],
          context: { event_type: sig.category, raw_reason: sig.summary_ko || "" },
          ask: tr(`Entra ID에서 '${categoryName(sig.category)}' 신호가 7일 동안 ${entry.total}건 있었어. 무엇부터 확인하면 되는지 알려 줘.`, `Entra ID recorded "${categoryName(sig.category)}" ${entry.total} times in 7 days. What should I check first?`),
        }, trigger);
      }

      function renderSignals(data) {
        const tbody = byId("entraLogSignalsBody");
        const wrap = byId("entraLogTableWrap");
        const host = byId("entraLogState");
        const pager = byId("entraLogTablePager");
        const count = byId("entraLogCount");
        const blank = (node) => {
          wrap.hidden = true;
          tbody.replaceChildren();
          pager.replaceChildren();
          host.replaceChildren(node);
          count.textContent = "";
        };
        if (state.failed) return blank(window.FdaiParts.failure(state.failed, () => fetchEntraLogs()));
        if (!data) return blank(window.FdaiParts.loading(5, tr("Entra ID 신호를 읽는 중", "Reading Entra ID signals")));
        if (unread(data)) return blank(window.FdaiParts.state("unavailable", { title: tr("아직 읽은 기록이 없습니다", "No records have been read"), text: tr("신호가 없다는 뜻이 아닙니다.", "This does not mean that there are no signals.") }));
        const rows = uniqueSignals(data);
        if (!rows.length) {
          return blank(window.FdaiParts.state("empty", { title: state.plane === "all" && state.severity === "all" ? tr("확인할 신호가 없습니다", "No signals to check") : tr("조건에 맞는 신호가 없습니다", "Nothing matches") }));
        }
        host.replaceChildren();
        wrap.hidden = false;
        const kinds = new Map();
        rows.forEach((sig) => {
          const key = state.grouped ? `${sig.category}|${sig.severity}` : `row-${kinds.size}`;
          if (!kinds.has(key)) kinds.set(key, { rows: [], total: 0 });
          kinds.get(key).rows.push(sig);
        });
        const entries = Array.from(kinds.values());
        entries.forEach((e) => {
          const listed = e.rows.reduce((n, r) => n + r.same, 0);
          const alone = entries.filter((x) => x.rows[0].category === e.rows[0].category).length === 1;
          e.total = state.grouped && alone ? kindTotal(e.rows[0].category, listed) : listed;
        });
        // The answer holds the first 120 signals. Kinds that did not fit are counted but not listed.
        if (state.grouped && state.plane === "all" && state.severity === "all") {
          Object.entries(data.category_counts || {}).forEach(([category, n]) => {
            if (num(n) && !rows.some((x) => x.category === category)) entries.push({ total: num(n), rows: [{ category, unlisted: true, plane: CATEGORY[category]?.change ? "entra_audit" : "entra_signin" }] });
          });
        }
        const order = { critical: 0, high: 1, medium: 2, low: 3 };
        // Signs of an attack come before recorded changes.
        if (state.grouped) {
          entries.sort((a, b) => Number(Boolean(CATEGORY[a.rows[0].category]?.change)) - Number(Boolean(CATEGORY[b.rows[0].category]?.change))
            || (order[a.rows[0].severity] ?? 4) - (order[b.rows[0].severity] ?? 4) || b.total - a.total);
        }
        const whole = state.plane === "all" && state.severity === "all" ? Math.max(num(data.summary?.total_signals), rows.length) : rows.length;
        count.textContent = [
          whole > rows.length ? tr(`${whole.toLocaleString()}건 중 ${rows.length.toLocaleString()}건`, `${rows.length.toLocaleString()} of ${whole.toLocaleString()}`) : items(rows.length),
          state.grouped ? tr(`${entries.length.toLocaleString()}가지`, `${entries.length.toLocaleString()} kinds`) : "",
        ].filter(Boolean).join(" · ");
        state.page = Math.min(Math.max(1, state.page), Math.ceil(entries.length / PAGE));
        const start = (state.page - 1) * PAGE;
        const cell = (ko, en, ...kids) => domEl("td", { attrs: { "data-label": tr(ko, en) } }, ...kids);
        tbody.replaceChildren(...entries.slice(start, start + PAGE).map((entry, i) => {
          const sig = entry.rows[0];
          const v = verdict(sig);
          const people = new Set(entry.rows.map((r) => r.actor_hmac)).size;
          const why = CATEGORY[sig.category] ? opsPair(CATEGORY[sig.category].why) : pick(sig.summary_ko, sig.summary_en);
          const row = domEl("tr", { attrs: { "data-entra-sig-idx": String(start + i) } },
            domEl("td", { className: "ops-cell-main" },
              domEl("strong", { text: entry.total > 1 ? `${categoryName(sig.category)} · ${items(entry.total)}` : categoryName(sig.category) }),
              domEl("small", { text: why })),
            cell("판단", "Verdict", window.FdaiParts.badge(v.text, v.tone)),
            cell("기록 종류", "Log", planeName(sig.plane)),
            cell("사용자", "User", sig.unlisted ? "-" : people > 1 ? tr(`${people.toLocaleString()}명`, `${people.toLocaleString()} users`) : person(sig.actor_hmac)),
            domEl("td", { className: "ops-cell-time", text: sig.unlisted ? tr("목록에 없음", "Not listed") : when(sig.timestamp_utc) })
          );
          return window.FdaiParts.drawer.bindRow(row, (node) => openKind(entry, node));
        }));
        pager.replaceChildren(...(entries.length > PAGE ? [buildTablePager(entries.length, PAGE, state.page, (next) => { state.page = next; renderSignals(data); })] : []));
      }

      function openDay(day, data, trigger) {
        const total = num(day.total_events);
        const risky = num(day.high_risk_events);
        const changes = num(day.audit_changes);
        const rows = uniqueSignals(data).filter((s) => String(s.timestamp_utc || "").startsWith(String(day.date)));
        openDrawer({
          title: tr(`${day.date} 로그인 · 변경 기록`, `Sign-ins and changes on ${day.date}`),
          badge: risky ? { text: tr(`확인할 신호 ${risky.toLocaleString()}건`, `${risky.toLocaleString()} to check`), tone: "human" } : { text: tr("확인할 신호 없음", "Nothing to check"), tone: "live" },
          summary: [
            tr(`이날 기록 ${total.toLocaleString()}건을 살펴봤습니다.`, `${total.toLocaleString()} records of this day were checked.`),
            day.spike_flag ? tr("평소보다 신호가 많은 날입니다.", "This day had more signals than usual.") : "",
          ].filter(Boolean),
          facts: [
            [tr("살펴본 기록", "Records checked"), items(total)],
            [tr("확인할 신호", "Signals to check"), items(risky)],
            [tr("그중 설정 변경", "Of these, changes"), items(changes)],
          ],
          sections: [{ title: tr("이날의 신호", "Signals of this day"), count: items(rows.length), list: rows.map((r) => ({ ...signalLine(r), name: categoryName(r.category), sub: `${person(r.actor_hmac)} · ${when(r.timestamp_utc)}` })), empty: risky ? tr("목록에는 최근 신호만 있어 이날의 신호가 빠져 있습니다.", "The list holds only the latest signals, so this day is not included.") : tr("없습니다.", "None.") }],
          next: risky ? { text: tr("신호를 눌러 승인받은 변경인지, 본인이 한 로그인인지 확인하세요.", "Open each signal and check that the change was approved or that the person really signed in.") } : null,
          context: { observed_at: String(day.date || "") },
          ask: tr(`${day.date} Entra ID 기록(전체 ${total}건, 확인할 신호 ${risky}건, 설정 변경 ${changes}건)의 원인과 점검 순서를 알려 줘.`, `Explain the Entra ID records of ${day.date} (${total} in total, ${risky} signals, ${changes} changes) and what to check first.`),
        }, trigger);
      }

      function renderDays(data) {
        const host = byId("entraLogDailyBars");
        if (state.failed || !data || unread(data) || !list(data.daily_summary).length) {
          host.replaceChildren(state.failed || !data ? window.FdaiParts.loading(3) : window.FdaiParts.state("unavailable", { title: tr("날짜별 기록이 없습니다", "No daily records") }));
          if (state.failed) host.replaceChildren(window.FdaiParts.state("unavailable", {}));
          return;
        }
        const days = data.daily_summary.slice().reverse();
        const top = Math.max(1, ...days.map((d) => num(d.high_risk_events)));
        host.replaceChildren(domEl("ul", { className: "fp-list" }, ...days.map((day, i) => {
          const risky = num(day.high_risk_events);
          const row = window.FdaiParts.row({
            title: String(day.date || ""),
            sub: tr(`기록 ${num(day.total_events).toLocaleString()}건`, `${num(day.total_events).toLocaleString()} records`),
            end: risky ? tr(`신호 ${risky.toLocaleString()}건`, `${risky.toLocaleString()} signals`) : tr("신호 없음", "No signals"),
            onOpen: (node) => openDay(day, data, node),
          });
          row.setAttribute("data-entra-day-idx", String(i));
          row.querySelector(".fp-row-text").append(domEl("i", { className: "ops-bar", attrs: { "aria-hidden": "true", style: `--w:${Math.round((risky / top) * 100)}%` } }));
          return domEl("li", null, row);
        })));
      }

      function openActor(a, data, trigger) {
        const hits = num(a.hit_count);
        const rows = uniqueSignals(data).filter((s) => s.actor_hmac === a.actor_hmac);
        openDrawer({
          title: person(a.actor_hmac),
          badge: { text: tr(`신호 ${hits.toLocaleString()}건`, `${hits.toLocaleString()} signals`), tone: "human" },
          summary: tr(`이 사용자에게서 신호 ${hits.toLocaleString()}건이 나왔습니다. 가장 많은 종류는 '${categoryName(a.top_category)}'입니다.`, `${hits.toLocaleString()} signals belong to this user. The most common kind is "${categoryName(a.top_category)}".`),
          facts: [
            [tr("기록 종류", "Logs"), list(a.planes).map(planeName).join(" · ")],
            [tr("이름 표시", "Name"), tr("개인정보 보호를 위해 가명으로 표시", "Shown as a pseudonym to protect personal data")],
          ],
          sections: [{ title: tr("이 사용자의 신호", "Signals of this user"), count: items(rows.length), list: rows.map((r) => ({ ...signalLine(r), name: categoryName(r.category) })), empty: tr("최근 신호 목록에는 없습니다.", "None in the latest signals.") }],
          next: { text: tr("같은 시각의 기록을 Entra 관리 센터에서 찾아 본인이 한 작업인지 확인하세요.", "Find the records of the same time in the Entra admin center and check that the person did the work.") },
          refs: [[tr("사용자 (가명 처리)", "User (pseudonym)"), a.actor_hmac]],
          context: { actor: a.actor_hmac || "", event_type: a.top_category || "" },
          ask: tr(`Entra ID ${person(a.actor_hmac)}에게서 '${categoryName(a.top_category)}' 등 신호 ${hits}건이 나왔어. 점검 방법을 알려 줘.`, `${person(a.actor_hmac)} in Entra ID has ${hits} signals, mostly "${categoryName(a.top_category)}". How should I check this?`),
        }, trigger);
      }

      function openApp(sp, trigger) {
        const n = num(sp.count);
        const name = tr(`앱 ${shortId(sp.app_pseudonym)}`, `App ${shortId(sp.app_pseudonym)}`);
        const event = EVENT_NAME[sp.event_type] ? opsPair(EVENT_NAME[sp.event_type]) : tr("앱 로그인 정보 관련 기록", "App credential record");
        openDrawer({
          title: `${name} · ${event}`,
          badge: { text: tr("승인 확인", "Confirm approval"), tone: "human" },
          summary: tr(`이 앱의 암호나 인증서와 관련된 기록이 ${n.toLocaleString()}건 있습니다.`, `There ${n === 1 ? "is 1 record" : `are ${n.toLocaleString()} records`} about the secret or certificate of this app.`),
          facts: [
            [tr("기록된 일", "What happened"), event],
            [tr("처음 본 시각", "First seen"), when(sp.first_seen_utc)],
            [tr("마지막으로 본 시각", "Last seen"), when(sp.last_seen_utc)],
            [tr("기록된 심각도", "Recorded severity"), severityName(sp.severity)],
          ],
          next: { text: pick(sp.recommendation_ko, sp.recommendation_en) || tr("암호와 인증서의 만료일과 최근 변경을 확인하세요.", "Check when the secret and certificate expire and what changed recently.") },
          refs: [[tr("앱 (가명 처리)", "App (pseudonym)"), sp.app_pseudonym], [tr("이벤트 이름", "Event name"), sp.event_type], [tr("오류 코드", "Error code"), sp.error_code]],
          context: { event_type: sp.event_type || "", actor: sp.app_pseudonym || "", observed_at: sp.last_seen_utc || "" },
          ask: tr(`${name}의 '${event}' 기록 ${n}건의 원인과 앱 암호 교체 절차를 안내해 줘.`, `Explain the ${n} records "${event}" of ${name} and how to replace the app secret.`),
        }, trigger);
      }

      function renderActors(data) {
        const host = byId("entraLogActorsList");
        if (state.failed || !data) {
          host.replaceChildren(state.failed ? window.FdaiParts.state("unavailable", {}) : window.FdaiParts.loading(3));
          return;
        }
        const actors = list(data.top_pseudonymized_actors);
        const apps = list(data.sp_secret_tracking);
        const mark = (box, attr) => {
          box.querySelectorAll(".fp-row").forEach((row, i) => row.setAttribute(attr, String(i)));
          return box;
        };
        const part = (title, rows, attr) => (rows.length ? [domEl("h4", { className: "ops-sub", text: title }), mark(window.FdaiParts.list(rows, { page: 5 }), attr)] : []);
        const kids = [
          ...part(tr("사용자", "Users"), actors.map((a) => ({
            title: person(a.actor_hmac),
            sub: categoryName(a.top_category),
            end: tr(`신호 ${num(a.hit_count).toLocaleString()}건`, `${num(a.hit_count).toLocaleString()} signals`),
            onOpen: (node) => openActor(a, data, node),
          })), "data-entra-actor-idx"),
          ...part(tr("앱 암호 · 인증서", "App secrets and certificates"), apps.map((sp) => ({
            title: tr(`앱 ${shortId(sp.app_pseudonym)}`, `App ${shortId(sp.app_pseudonym)}`),
            sub: EVENT_NAME[sp.event_type] ? opsPair(EVENT_NAME[sp.event_type]) : tr("앱 로그인 정보 관련 기록", "App credential record"),
            end: items(num(sp.count)),
            onOpen: (node) => openApp(sp, node),
          })), "data-entra-sp-idx"),
        ];
        host.replaceChildren(...(kids.length ? kids : [window.FdaiParts.state(unread(data) ? "unavailable" : "empty", unread(data) ? {} : { title: tr("신호가 있는 사용자나 앱이 없습니다", "No user or app has signals") })]));
      }

      function renderNotice(data) {
        const box = byId("entraLogGuidanceBox");
        const partial = data?.measurement_state === "partial";
        box.hidden = !data || Boolean(state.failed) || !(partial || unread(data));
        if (box.hidden) return box.replaceChildren();
        const known = REASON[String(data.reason || "")];
        const perms = unread(data) ? list(data.setup_guidance?.required_permissions) : [];
        box.className = "ops-notice";
        box.replaceChildren(
          domEl("strong", { text: known ? opsPair(known) : partial ? opsPair(REASON.graph_query_failed) : tr("기록을 불러오지 못했습니다.", "The records could not be read.") }),
          ...(unread(data) ? [domEl("p", { text: tr(`FDAI 실행 ID나 로그인한 계정에 Microsoft Graph 읽기 권한 ${(perms.length ? perms : ["AuditLog.Read.All", "Directory.Read.All", "Policy.Read.All"]).join(", ")}을 주면 기록을 읽습니다.`, `Give the FDAI identity or the signed-in account the Microsoft Graph read permissions ${(perms.length ? perms : ["AuditLog.Read.All", "Directory.Read.All", "Policy.Read.All"]).join(", ")}.`) })] : [])
        );
      }

      function renderHead(data) {
        const badge = byId("vrViewBadgeEntra");
        if (badge) badge.textContent = state.failed || !data ? "" : unread(data) ? tr("미측정", "N/A") : opsFormatNumber(Math.max(num(data.summary?.total_signals), list(data.recent_signals).length));
        const mark = byId("entraLogStatusBadge");
        const partial = data?.measurement_state === "partial";
        mark.replaceChildren(...(data && !state.failed && partial ? [window.FdaiParts.badge(tr("일부만 읽음", "Partly read"), "human")] : []));
        const foot = byId("entraLogUpdatedAt");
        if (state.failed || !data) foot.textContent = "";
        else {
          const min = Math.max(1, Math.round(num(data.poll_interval_secs || 900) / 60));
          foot.textContent = [
            data.collected_at_utc ? tr(`마지막 수집 ${when(data.collected_at_utc)}`, `Last collected ${when(data.collected_at_utc)}`) : "",
            tr(`${min}분마다 읽기 전용으로 수집`, `Collected every ${min} min, read only`),
            tr("사용자와 앱은 가명으로 표시", "Users and apps are shown as pseudonyms"),
          ].filter(Boolean).join(" · ");
        }
      }

      function renderAll() {
        if (!window.FdaiParts) return;
        const data = state.failed ? null : state.snapshot;
        renderHead(data);
        renderNotice(data);
        renderFigures(data);
        renderSignals(data);
        renderDays(data);
        renderActors(data);
        byId("entraLogGroupBtn")?.setAttribute("aria-pressed", String(state.grouped));
      }

      async function fetchEntraLogs() {
        if (!byId("entraLogMonitorSection")) return;
        const run = (state.run += 1);
        const params = new URLSearchParams({ window: state.window, plane: state.plane, severity: state.severity });
        try {
          const res = await fetch(`/api/v1/operations/entra-logs?${params.toString()}`, { credentials: "same-origin" });
          if (!res.ok) throw Object.assign(new Error(`HTTP ${res.status}`), { status: res.status });
          const data = await res.json();
          if (run !== state.run) return;
          state.snapshot = data;
          state.failed = null;
        } catch (err) {
          if (run !== state.run) return;
          state.failed = err;
        }
        renderAll();
      }

      async function triggerLiveRefresh() {
        const btn = document.getElementById("entraLogRefreshBtn");
        if (btn) btn.disabled = true;
        try {
          const res = await fetch("/api/v1/operations/entra-logs/refresh", {
            method: "POST",
            credentials: "same-origin",
            headers: { "content-type": "application/json" },
          });
          if (res.status === 401 || res.status === 403) {
            if (typeof showToast === "function") {
              showToast(
                tr(
                  "실시간 새로고침에는 인증된 운영자 세션 권한이 필요합니다.",
                  "Live refresh requires an authenticated operator session."
                )
              );
            }
            return;
          }
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          if (data.refresh_status === "cooldown_active" && typeof showToast === "function") {
            const rem = Number(data.cooldown_remaining_secs || 30);
            showToast(
              tr(
                `새로고침 재요청 대기 중입니다 (${rem}초 후 가능).`,
                `Refresh cooldown active (${rem}s remaining).`
              )
            );
          }
          await fetchEntraLogs();
        } catch (_err) {
          if (typeof showToast === "function") {
            showToast(tr("실시간 Entra 로그 새로고침에 실패했습니다.", "Live Entra log refresh failed."));
          }
        } finally {
          if (btn) btn.disabled = false;
        }
      }

      function wireFilterControl(elId, stateKey) {
        byId(elId)?.addEventListener("change", (ev) => {
          state[stateKey] = String(ev.currentTarget.value || "all");
          state.page = 1;
          fetchEntraLogs();
        });
      }

      function wireEntraLogControls() {
        const section = document.getElementById("entraLogMonitorSection");
        if (!section || section.dataset.bound === "1") return;
        section.dataset.bound = "1";

        wireFilterControl("entraLogPlaneFilter", "plane");
        wireFilterControl("entraLogSeverityFilter", "severity");
        byId("entraLogGroupBtn")?.addEventListener("click", () => { state.grouped = !state.grouped; state.page = 1; renderAll(); });
        opsArrowRows(byId("entraLogSignalsBody"));

        const refreshBtn = document.getElementById("entraLogRefreshBtn");
        if (refreshBtn && refreshBtn.dataset.bound !== "1") {
          refreshBtn.dataset.bound = "1";
          refreshBtn.addEventListener("click", () => {
            triggerLiveRefresh();
          });
        }
      }

      wireEntraLogControls();
      if (window.FdaiParts) renderAll();
      else document.addEventListener("DOMContentLoaded", renderAll, { once: true });
      window.addEventListener("fdai:i18n-ready", renderAll);
      fetchEntraLogs();
    })();
