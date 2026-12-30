// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented Entra ID attack and normal-work scenarios, shared by the tests of the domain core, the
//! Core service and the Console (each includes this file with `#[path]`).
//!
//! Every name, address and identifier here is made up. Addresses come from the documentation ranges
//! (RFC 5737), domains from `.example`. Rows have the shape Microsoft Graph returns; `to_log_analytics`
//! turns the same event into the row a Log Analytics query returns, including the empty cells of
//! columns that belong to another table.

use super::serde_json::{json, Map, Value};

/// 2026-03-10T09:00:00Z, the invented "now" of every scenario.
pub const NOW_MS: i64 = 1_773_133_200_000;
pub const HOME: &str = "11111111-1111-4111-8111-111111111111";
pub const PARTNER: &str = "22222222-2222-4222-8222-222222222222";
/// Public client of the Azure CLI (a public Microsoft identifier).
const CLI: &str = "04b07795-8ddb-461a-bbee-02f9e1bf7b46";
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const OFFICE_IP: &str = "192.0.2.10";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    SignIn,
    ServicePrincipal,
    Audit,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub table: Table,
    pub at_ms: i64,
    pub row: Value,
}

#[derive(Clone, Debug)]
pub struct Scenario {
    pub id: &'static str,
    /// Signal prefixes, at least one of which has to appear. Empty for a scenario that must stay quiet.
    pub expect: &'static [&'static str],
    pub events: Vec<Event>,
}

pub fn iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let secs = ms.rem_euclid(86_400_000) / 1_000;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

fn at(minutes_ago: f64) -> i64 {
    NOW_MS - (minutes_ago * 60_000.0) as i64
}

fn merge(base: &mut Value, extra: Value) {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            b.insert(k, v);
        }
    }
}

/// A normal interactive browser sign-in on a managed device; `extra` changes what matters.
fn signin(minutes_ago: f64, user: &str, ip: &str, code: i64, extra: Value) -> Event {
    let ts = at(minutes_ago);
    let mut row = json!({
        "id": format!("si-{user}-{ip}-{code}-{ts}"),
        "createdDateTime": iso(ts),
        "userPrincipalName": user,
        "ipAddress": ip,
        "status": {"errorCode": code},
        "appId": "33333333-3333-4333-8333-333333333333",
        "appDisplayName": "Contoso Intranet",
        "resourceDisplayName": "Office 365 SharePoint Online",
        "clientAppUsed": "Browser",
        "userAgent": BROWSER,
        "conditionalAccessStatus": "success",
        "authenticationRequirement": "multiFactorAuthentication",
        "authenticationProtocol": "none",
        "riskState": "none",
        "riskLevelDuringSignIn": "none",
        "riskEventTypes_v2": [],
        "homeTenantId": HOME,
        "resourceTenantId": HOME,
        "crossTenantAccessType": "none",
        "location": {"countryOrRegion": "KR", "geoCoordinates": {"latitude": 37.5, "longitude": 127.0}},
        "deviceDetail": {"deviceId": "dev-1", "isManaged": true, "isCompliant": true}
    });
    merge(&mut row, extra);
    Event { table: Table::SignIn, at_ms: ts, row }
}

fn country(cc: &str, lat: f64, lon: f64) -> Value {
    json!({"countryOrRegion": cc, "geoCoordinates": {"latitude": lat, "longitude": lon}})
}

/// Fields of a password-grant sign-in by a script, with Conditional Access not applied.
fn ropc(ua: &str, resource: &str) -> Value {
    json!({
        "userAgent": ua,
        "authenticationProtocol": "ropc",
        "authenticationRequirement": "singleFactorAuthentication",
        "conditionalAccessStatus": "notApplied",
        "clientAppUsed": "Mobile Apps and Desktop clients",
        "appId": CLI,
        "appDisplayName": "Microsoft Azure CLI",
        "resourceDisplayName": resource,
        "location": country("BR", -23.5, -46.6),
        "deviceDetail": {"deviceId": "", "isManaged": false, "isCompliant": false}
    })
}

fn with(mut a: Value, b: Value) -> Value {
    merge(&mut a, b);
    a
}

fn sp(minutes_ago: f64, app: &str, ip: &str, code: i64, key: &str, ua: &str) -> Event {
    let ts = at(minutes_ago);
    Event {
        table: Table::ServicePrincipal,
        at_ms: ts,
        row: json!({
            "id": format!("sp-{app}-{ip}-{code}-{ts}"),
            "createdDateTime": iso(ts),
            "servicePrincipalName": app,
            "servicePrincipalId": format!("spid-{app}"),
            "appId": format!("appid-{app}"),
            "servicePrincipalCredentialKeyId": key,
            "ipAddress": ip,
            "status": {"errorCode": code},
            "userAgent": ua,
            "resourceDisplayName": "Azure Resource Manager",
            "conditionalAccessStatus": "notApplied",
            "homeTenantId": HOME,
            "resourceTenantId": HOME
        }),
    }
}

fn audit_by(minutes_ago: f64, by: Value, op: &str, target: &str, extra: Value) -> Event {
    let ts = at(minutes_ago);
    let mut row = json!({
        "id": format!("au-{op}-{target}-{ts}"),
        "activityDateTime": iso(ts),
        "activityDisplayName": op,
        "loggedByService": "Core Directory",
        "result": "success",
        "initiatedBy": by,
        "targetResources": [{
            "id": format!("oid-{target}"),
            "displayName": target,
            "userPrincipalName": if target.contains('@') { target } else { "" },
            "type": if target.contains('@') { "User" } else { "Application" },
            "modifiedProperties": []
        }],
        "additionalDetails": []
    });
    merge(&mut row, extra);
    Event { table: Table::Audit, at_ms: ts, row }
}

fn admin(user: &str, ip: &str) -> Value {
    json!({"user": {"userPrincipalName": user, "id": format!("oid-{user}"), "ipAddress": ip}, "app": null})
}

fn app(name: &str) -> Value {
    json!({"user": null, "app": {"displayName": name, "servicePrincipalId": format!("spid-{name}"), "appId": null}})
}

fn audit(minutes_ago: f64, user: &str, ip: &str, op: &str, target: &str) -> Event {
    audit_by(minutes_ago, admin(user, ip), op, target, json!({}))
}

fn role_target(user: &str, role: &str) -> Value {
    json!({"targetResources": [
        {"id": format!("oid-{user}"), "displayName": user, "userPrincipalName": user, "type": "User",
         "modifiedProperties": [{"displayName": "Role.DisplayName", "oldValue": null, "newValue": format!("\"{role}\"")}]},
        {"id": "role-1", "displayName": role, "type": "Role", "modifiedProperties": []}
    ]})
}

/// Rows of the four sign-in tables carry no audit columns and the other way round, but a query over all
/// of them returns every column, empty where the table has none.
pub fn to_log_analytics(ev: &Event) -> Value {
    let get = |k: &str| ev.row.get(k).cloned().unwrap_or(Value::Null);
    let text = |k: &str| ev.row.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let is_audit = ev.table == Table::Audit;
    let table = match ev.table {
        Table::SignIn => "SigninLogs",
        Table::ServicePrincipal => "AADServicePrincipalSignInLogs",
        Table::Audit => "AuditLogs",
    };
    let code = ev.row.pointer("/status/errorCode").and_then(Value::as_i64);
    let dynamic = |v: Value| if v.is_null() { Value::Null } else { Value::String(v.to_string()) };
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| {
        m.insert(k.to_string(), v);
    };
    put("TimeGenerated", json!(iso(ev.at_ms)));
    put("SourceTable", json!(table));
    put("Type", json!(table));
    put("id", get("id"));
    put("Id", get("id"));
    let who = if ev.table == Table::ServicePrincipal { text("servicePrincipalName") } else { text("userPrincipalName") };
    for k in ["userPrincipalName", "UserPrincipalName"] {
        put(k, json!(who));
    }
    let activity = if is_audit { text("activityDisplayName") } else { "Sign-in activity".to_string() };
    for k in ["activityDisplayName", "OperationName"] {
        put(k, json!(activity));
    }
    put("initiatedBy", if is_audit { dynamic(get("initiatedBy")) } else { Value::Null });
    put("InitiatedBy", if is_audit { dynamic(get("initiatedBy")) } else { Value::Null });
    put("TargetResources", if is_audit { dynamic(get("targetResources")) } else { Value::Null });
    put("targetRole", json!(if is_audit { get("targetResources").to_string() } else { String::new() }));
    put("AdditionalDetails", if is_audit { dynamic(get("additionalDetails")) } else { Value::Null });
    put("result", json!(if is_audit { text("result") } else { String::new() }));
    put("Result", json!(if is_audit { text("result") } else { String::new() }));
    put("ResultType", if is_audit { json!("") } else { json!(code.unwrap_or(0).to_string()) });
    put("LocationDetails", if ev.table == Table::SignIn { dynamic(get("location")) } else { Value::Null });
    put("DeviceDetail", if ev.table == Table::SignIn { dynamic(get("deviceDetail")) } else { Value::Null });
    let risk = ev.row.get("riskEventTypes_v2").map(Value::to_string).unwrap_or_default();
    put("riskEventTypes_v2", json!(risk));
    put("RiskEventTypes_V2", json!(risk));
    for (k, la) in [
        ("ipAddress", "IPAddress"),
        ("userAgent", "UserAgent"),
        ("riskState", "RiskState"),
        ("riskLevelDuringSignIn", "RiskLevelDuringSignIn"),
        ("authenticationProtocol", "AuthenticationProtocol"),
        ("authenticationRequirement", "AuthenticationRequirement"),
        ("conditionalAccessStatus", "ConditionalAccessStatus"),
        ("clientAppUsed", "ClientAppUsed"),
        ("appDisplayName", "AppDisplayName"),
        ("appId", "AppId"),
        ("servicePrincipalId", "ServicePrincipalId"),
        ("servicePrincipalName", "ServicePrincipalName"),
        ("servicePrincipalCredentialKeyId", "ServicePrincipalCredentialKeyId"),
        ("resourceDisplayName", "ResourceDisplayName"),
        ("resourceTenantId", "ResourceTenantId"),
        ("homeTenantId", "HomeTenantId"),
        ("crossTenantAccessType", "CrossTenantAccessType"),
        ("loggedByService", "LoggedByService"),
        ("requestUri", "RequestUri"),
    ] {
        let v = json!(text(k));
        put(k, v.clone());
        put(la, v);
    }
    Value::Object(m)
}

/// The answer of a Log Analytics query that returned these events, newest first as the queries ask for.
#[allow(dead_code)] // Not every test that includes this file asks for a whole answer.
pub fn log_analytics_answer(events: &[&Event]) -> Value {
    let mut sorted: Vec<&&Event> = events.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.at_ms));
    let rows: Vec<Value> = sorted.iter().map(|e| to_log_analytics(e)).collect();
    let columns: Vec<String> = rows
        .first()
        .and_then(Value::as_object)
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    json!({"tables": [{
        "name": "PrimaryResult",
        "columns": columns.iter().map(|c| json!({"name": c, "type": "string"})).collect::<Vec<_>>(),
        "rows": rows.iter().map(|r| Value::Array(columns.iter().map(|c| r[c].clone()).collect())).collect::<Vec<_>>()
    }]})
}

const GO: &str = "Go-http-client/1.1";
const PY: &str = "python-requests/2.32.3";
const CURL: &str = "curl/8.5.0";
const ARM: &str = "Azure Resource Manager";
const DAY: f64 = 1440.0;

/// Every kind of attack step, one scenario each.
pub fn attacks() -> Vec<Scenario> {
    let ada = "ada@contoso.example";
    let svc = |n: usize| format!("svc-app{n}@contoso.example");
    let mut out = Vec::new();
    let mut add = |id, expect, events| out.push(Scenario { id, expect, events });

    add("01 password-grant sign-in by a script, no policy applied", &["entra-ropc-bypass-"],
        vec![signin(20.0, ada, "203.0.113.5", 0, ropc(GO, ARM))]);
    add("02 other tenant by password after the home tenant asked for MFA", &["entra-xtenant-ropc-bypass-"], vec![
        signin(30.0, ada, "203.0.113.5", 50076, with(ropc(GO, ARM), json!({}))),
        signin(20.0, ada, "203.0.113.6", 0, with(ropc(GO, ARM), json!({"resourceTenantId": PARTNER, "crossTenantAccessType": "b2bCollaboration"}))),
    ]);
    add("03 several service accounts used by one tool within an hour", &["entra-account-cluster-"],
        (1..=4).map(|n| signin(44.0 - 10.0 * n as f64, &svc(n), &format!("203.0.113.{}", 20 + n), 0, ropc(GO, ARM))).collect());
    add("04 one account from many proxy addresses", &["entra-proxy-pool-takeover-"],
        (1..=5).map(|n| signin(180.0 - 30.0 * n as f64, ada, &format!("198.51.100.{n}"), 0,
            with(ropc(PY, ARM), json!({"location": country(["BR", "VN", "ZA", "MX", "TR"][n - 1], 10.0 * n as f64, 20.0 * n as f64)})))).collect());
    add("05 token for a sensitive service by a script", &["entra-sensitive-token-"], vec![
        signin(25.0, ada, "203.0.113.5", 0, ropc(GO, "Azure Key Vault")),
        signin(24.0, ada, "203.0.113.5", 0, ropc(GO, "Microsoft Graph")),
    ]);
    add("06 stolen application secrets tried across applications", &["entra-sp-cross-sweep-"], vec![
        sp(20.0, "billing", "203.0.113.7", 7000215, "", CURL),
        sp(19.9, "hr-sync", "203.0.113.7", 7000222, "", CURL),
        sp(19.8, "reports", "203.0.113.8", 7000112, "", CURL),
        sp(19.7, "archive", "203.0.113.8", 7000229, "", CURL),
    ]);
    let baseline = |app: &str, key: &str| -> Vec<Event> {
        (1..=5).map(|d| sp(d as f64 * DAY, app, "192.0.2.40", 0, key, "azsdk-net-Identity/1.13")).collect()
    };
    add("07 application signs in from a new address", &["entra-sp-new-source-", "entra-sp-script-access-", "entra-sp-key-reuse-"], {
        let mut v = baseline("billing", "key-old");
        v.push(sp(20.0, "billing", "203.0.113.7", 0, "key-new", CURL));
        v
    });
    add("08 known key used from a new address as well", &["entra-sp-key-reuse-"], {
        let mut v = baseline("billing", "key-a");
        v.push(sp(21.0, "billing", "192.0.2.40", 0, "key-a", "azsdk-net-Identity/1.13"));
        v.push(sp(20.0, "billing", "203.0.113.7", 0, "key-a", "azsdk-net-Identity/1.13"));
        v
    });
    add("09 password spray spread over many addresses", &["entra-distributed-spray-wave-"],
        (1..=30).map(|n| signin(44.0 - n as f64, &format!("user{n}@contoso.example"), &format!("198.51.100.{n}"), 50126,
            with(ropc(["", GO, CURL, PY][n % 4], ARM), json!({})))).collect());
    add("10 mass lockout", &["entra-lockout-dos-"],
        (1..=36).map(|n| signin(44.0 - n as f64, &format!("user{}@contoso.example", n % 12), &format!("198.51.100.{n}"), 50053, ropc(GO, ARM))).collect());
    add("11 right password stopped by MFA", &["entra-distributed-spray-valid-pwd-"], vec![
        signin(30.0, ada, "198.51.100.1", 50076, ropc(GO, ARM)),
        signin(22.0, ada, "198.51.100.2", 53003, ropc(GO, ARM)),
    ]);
    add("12 address of an earlier attack comes back", &["entra-attacker-ip-return-"], {
        let mut v: Vec<Event> = (1..=6).map(|n| signin(2.0 * DAY - n as f64, &format!("user{n}@contoso.example"), "203.0.113.9", 50126, ropc(GO, ARM))).collect();
        v.push(signin(20.0, "erin@contoso.example", "203.0.113.9", 0, json!({"deviceDetail": {"isManaged": false}, "location": country("BR", -23.5, -46.6)})));
        v
    });
    add("13 success from a blocked address", &["entra-blocked-address-success-"],
        vec![signin(20.0, ada, "203.0.113.66", 0, json!({"deviceDetail": {"isManaged": false}}))]);
    add("14 standing Global Administrator", &["entra-pim-permanent-role-"],
        vec![audit_by(20.0, admin("ops@contoso.example", OFFICE_IP), "Add member to role in PIM completed (permanent)", ada, role_target(ada, "Global Administrator"))]);
    add("15 mass deletion of users", &["entra-mass-user-delete-"],
        (0..30).map(|n| audit(40.0 - 0.2 * n as f64, "ops@contoso.example", "203.0.113.5", "Delete user", &format!("user{n}@contoso.example"))).collect());
    add("16 administration from outside the company network", &["entra-admin-off-network-"],
        vec![audit(20.0, "ops@contoso.example", "203.0.113.5", "Update conditional access policy", "Require MFA")]);
    add("17 application changes many applications", &["entra-mass-app-mutation-"],
        (0..15).map(|n| audit_by(40.0 - n as f64, app("deploy-helper"), "Update application", &format!("target-app-{n}"), json!({}))).collect());
    add("17b application enables many accounts", &["entra-mass-account-enable-"],
        (0..12).map(|n| audit_by(40.0 - n as f64, app("deploy-helper"), "Enable account", &format!("user{n}@contoso.example"), json!({}))).collect());
    add("17c application removes MFA of many users", &["entra-mfa-removal-burst-"],
        (0..8).map(|n| audit_by(40.0 - n as f64, app("deploy-helper"), "Admin deleted security info", &format!("user{n}@contoso.example"), json!({}))).collect());
    add("18 mass dismissal of user risk", &["entra-risk-dismissal-burst-"],
        (0..15).map(|n| audit_by(40.0 - n as f64, app("deploy-helper"), "DismissUser", &format!("user{n}@contoso.example"), json!({}))).collect());
    add("18b confirmed account dismissed without a password reset", &["entra-compromised-dismissed-"], vec![
        audit(0.5 * DAY, "sec@contoso.example", OFFICE_IP, "ConfirmAccountCompromised", ada),
        audit(20.0, "helpdesk@contoso.example", OFFICE_IP, "DismissUser", ada),
    ]);
    add("19 contained account switched on again", &["entra-contained-account-enabled-"], vec![
        audit(300.0, "sec@contoso.example", OFFICE_IP, "ConfirmAccountCompromised", ada),
        audit(290.0, "sec@contoso.example", OFFICE_IP, "Disable account", ada),
        audit_by(20.0, app("Microsoft.Azure.SyncFabric"), "Enable account", ada, json!({})),
    ]);
    add("20 attacker back after the response", &["entra-return-after-response-"], vec![
        signin(2.0 * DAY, ada, "203.0.113.5", 0, ropc(GO, ARM)),
        audit(1.9 * DAY, "sec@contoso.example", OFFICE_IP, "ConfirmAccountCompromised", ada),
        audit(1.8 * DAY, "sec@contoso.example", OFFICE_IP, "Reset user password", ada),
        signin(20.0, ada, "198.51.100.77", 0, ropc(GO, ARM)),
    ]);
    add("21 cross-tenant access settings changed", &["entra-cross-tenant-policy-"],
        vec![audit(20.0, "ops@contoso.example", OFFICE_IP, "Update a cross-tenant access setting partner configuration", "Fabrikam")]);
    add("22 shared administrator with password only", &["entra-ropc-bypass-"],
        vec![signin(20.0, "shared-admin@contoso.example", "192.0.2.77", 0,
            with(ropc("", ARM), json!({"location": country("KR", 37.5, 127.0)})))]);
    add("23 impossible travel", &["entra-impossible-travel-"], vec![
        signin(40.0, ada, OFFICE_IP, 0, json!({})),
        signin(20.0, ada, "203.0.113.5", 0, json!({"location": country("BR", -23.5, -46.6), "deviceDetail": {"deviceId": "", "isManaged": false}})),
    ]);
    add("24 MFA asked here, success there", &["entra-mfa-xcountry-jump-"], vec![
        signin(40.0, ada, "198.51.100.3", 50074, json!({"deviceDetail": {"isManaged": false}})),
        signin(20.0, ada, "203.0.113.5", 0, json!({"location": country("BR", -23.5, -46.6), "deviceDetail": {"isManaged": false}})),
    ]);
    add("25 device code sign-in", &["entra-device-code-"],
        vec![signin(20.0, ada, "203.0.113.5", 0, json!({"authenticationProtocol": "deviceCode", "deviceDetail": {"isManaged": false}}))]);
    add("26 risky sign-in from an anonymous address", &["entra-risk-"],
        vec![signin(20.0, ada, "203.0.113.5", 0, json!({"riskState": "atRisk", "riskLevelDuringSignIn": "high", "riskEventTypes_v2": ["anonymizedIPAddress"]}))]);
    add("27 legacy mail protocol with password only", &["entra-legacy-auth-success-"],
        vec![signin(20.0, ada, "203.0.113.5", 0, json!({
            "clientAppUsed": "IMAP4", "userAgent": "", "authenticationRequirement": "singleFactorAuthentication",
            "conditionalAccessStatus": "notApplied", "deviceDetail": {"isManaged": false}}))]);
    add("28 secret added to an application", &["ual-entra-cred-"],
        vec![audit(20.0, "dev@contoso.example", OFFICE_IP, "Update application – Certificates and secrets management", "billing")]);
    add("28b secret added and removed within minutes", &["ual-ephemeral-secret-"], vec![
        audit(30.0, "dev@contoso.example", OFFICE_IP, "Add service principal credentials", "billing"),
        audit(26.0, "dev@contoso.example", OFFICE_IP, "Remove service principal credentials", "billing"),
    ]);
    add("29 consent to an application", &["ual-oauth-"],
        vec![audit(20.0, ada, "203.0.113.5", "Consent to application", "Mail Helper")]);
    add("30 new owner adds a secret", &["entra-owner-then-secret-"], vec![
        audit(120.0, "dev@contoso.example", "203.0.113.5", "Add owner to application", "billing"),
        audit(20.0, "dev@contoso.example", "203.0.113.5", "Update application – Certificates and secrets management", "billing"),
    ]);
    add("31 Conditional Access policy deleted", &["entra-ca-policy-"],
        vec![audit(20.0, "ops@contoso.example", OFFICE_IP, "Delete conditional access policy", "Require MFA")]);
    add("32 new sign-in method after a suspicious sign-in", &["entra-persistence-after-signin-"], vec![
        signin(200.0, ada, "203.0.113.5", 0, ropc(GO, "Microsoft Graph")),
        audit(20.0, ada, "203.0.113.5", "User registered security info", ada),
    ]);
    add("33 account confirmed as compromised", &["entra-account-compromised-confirmed-"],
        vec![audit(20.0, "sec@contoso.example", OFFICE_IP, "ConfirmAccountCompromised", ada)]);
    out
}

/// Steps an attacker takes around the ones above.
pub fn neighbouring_steps() -> Vec<Scenario> {
    let ada = "ada@contoso.example";
    let first = || signin(200.0, ada, "203.0.113.5", 0, ropc(GO, "Microsoft Graph"));
    let after = |op: &str, target: &str| vec![first(), audit(20.0, ada, "203.0.113.5", op, target)];
    let hit: &'static [&'static str] = &["entra-persistence-after-signin-"];
    vec![
        Scenario { id: "N1 device registered after a suspicious sign-in", expect: hit, events: after("Register device", "DESKTOP-1") },
        Scenario { id: "N2 application consent after a suspicious sign-in", expect: hit, events: after("Consent to application", "Mail Helper") },
        Scenario { id: "N3 temporary access pass after a suspicious sign-in", expect: hit, events: after("Create Temporary Access Pass method for user", "erin@contoso.example") },
        Scenario { id: "N4 guest invited after a suspicious sign-in", expect: hit, events: after("Invite external user", "guest@fabrikam.example") },
        Scenario { id: "N5 user created after a suspicious sign-in", expect: hit, events: after("Add user", "helper@contoso.example") },
        Scenario { id: "N6 domain federation changed", expect: &["entra-domain-federation-", "ual-role-esc-"],
            events: vec![audit(20.0, "ops@contoso.example", OFFICE_IP, "Set domain authentication", "contoso.example")] },
        Scenario { id: "N7 authentication method policy weakened", expect: &["entra-auth-policy-"],
            events: vec![audit(20.0, "ops@contoso.example", OFFICE_IP, "Authentication Methods Policy Update", "Policy")] },
        Scenario { id: "N8 owner added to an application by an outsider account", expect: hit, events: after("Add owner to service principal", "billing") },
        Scenario { id: "N9 session kept alive after the password reset", expect: &["entra-return-after-response-"], events: vec![
            signin(300.0, ada, "203.0.113.5", 0, ropc(GO, ARM)),
            audit(200.0, "sec@contoso.example", OFFICE_IP, "Reset user password", ada),
            signin(20.0, ada, "203.0.113.5", 0, json!({"authenticationRequirement": "singleFactorAuthentication", "deviceDetail": {"isManaged": false}})),
        ] },
    ]
}

/// Normal work that looks similar, and near misses. None may raise an alert.
pub fn normal_work() -> Vec<Scenario> {
    let ada = "ada@contoso.example";
    let q = |id, events| Scenario { id, expect: &[], events };
    let mut out = vec![
        q("Q01 working day of one user", vec![
            signin(500.0, ada, OFFICE_IP, 50074, json!({})),
            signin(499.0, ada, OFFICE_IP, 0, json!({})),
            signin(300.0, ada, OFFICE_IP, 0, json!({"authenticationRequirement": "singleFactorAuthentication", "appDisplayName": "Office 365 Exchange Online"})),
            signin(20.0, ada, OFFICE_IP, 0, json!({"authenticationRequirement": "singleFactorAuthentication", "appDisplayName": "Microsoft Teams"})),
        ]),
        q("Q02 two apps open in the same second", vec![
            signin(20.0, ada, OFFICE_IP, 0, json!({"appDisplayName": "Microsoft Teams", "id": "a1"})),
            signin(20.0, ada, OFFICE_IP, 0, json!({"appDisplayName": "Office 365 SharePoint Online", "id": "a2"})),
        ]),
        q("Q03 guest opens a partner site in the browser", vec![
            signin(20.0, ada, OFFICE_IP, 0, json!({"resourceTenantId": PARTNER, "crossTenantAccessType": "b2bCollaboration",
                "authenticationRequirement": "singleFactorAuthentication", "conditionalAccessStatus": "notApplied"})),
        ]),
        q("Q04 a morning of mistyped passwords", {
            let mut v: Vec<Event> = Vec::new();
            for n in 1..=9 {
                let u = format!("user{n}@contoso.example");
                let ip = format!("192.0.2.{}", 100 + n);
                v.push(signin(44.0 - n as f64, &u, &ip, 50126, json!({})));
                v.push(signin(43.5 - n as f64, &u, &ip, 0, json!({})));
            }
            v
        }),
        q("Q05 role activated for some hours", vec![
            audit_by(21.0, admin("ops@contoso.example", OFFICE_IP), "Add member to role requested (PIM activation)", "ops@contoso.example", role_target("ops@contoso.example", "User Administrator")),
            audit_by(20.0, admin("ops@contoso.example", OFFICE_IP), "Add member to role completed (PIM activation)", "ops@contoso.example", role_target("ops@contoso.example", "Global Administrator")),
            audit_by(20.0, app("MS-PIM"), "Add member to role", "ops@contoso.example", role_target("ops@contoso.example", "Global Administrator")),
        ]),
        q("Q06 user changes own MFA method", vec![
            audit(21.0, ada, OFFICE_IP, "User registered security info", ada),
            audit(20.0, ada, OFFICE_IP, "User deleted security info", ada),
        ]),
        q("Q07 failed change", vec![
            audit_by(20.0, admin("ops@contoso.example", OFFICE_IP), "Delete conditional access policy", "Require MFA", json!({"result": "failure"})),
            audit_by(19.0, admin("ops@contoso.example", OFFICE_IP), "Add service principal credentials", "billing", json!({"result": "failure"})),
        ]),
        q("Q08 directory synchronisation signs in", (0..20).map(|n| signin(3.0 * DAY - n as f64 * 200.0,
            "sync_srv1_0a1b2c@contoso.example", OFFICE_IP, 0, json!({"authenticationProtocol": "ropc", "userAgent": "",
            "authenticationRequirement": "singleFactorAuthentication", "conditionalAccessStatus": "notApplied",
            "appDisplayName": "Microsoft Azure Active Directory Connect", "resourceDisplayName": "Windows Azure Active Directory"}))).collect()),
        q("Q09 same automation every day from the same address", {
            let mut v = Vec::new();
            for d in 0..6 {
                for n in 1..=4 {
                    v.push(signin(d as f64 * DAY + 20.0 + n as f64, &format!("svc-app{n}@contoso.example"), "192.0.2.50", 0,
                        with(ropc(PY, "Office 365 SharePoint Online"), json!({"location": country("KR", 37.5, 127.0)}))));
                }
            }
            v
        }),
        q("Q10 application signs in as every day", (0..6).map(|d| sp(d as f64 * DAY + 20.0, "billing", "192.0.2.40", 0, "key-a", "azsdk-net-Identity/1.13")).collect()),
        q("Q11 help desk resets three users", (0..3).flat_map(|n| {
            let u = format!("user{n}@contoso.example");
            vec![audit(40.0 - n as f64, "helpdesk@contoso.example", OFFICE_IP, "Reset user password", &u),
                 audit(39.5 - n as f64, "helpdesk@contoso.example", OFFICE_IP, "Admin deleted security info", &u)]
        }).collect()),
        q("Q12 leaver process", (0..5).map(|n| audit(40.0 - n as f64, "hr-admin@contoso.example", OFFICE_IP, "Delete user", &format!("user{n}@contoso.example"))).collect()),
        q("Q13 disabled by mistake and enabled again", vec![
            audit(60.0, "helpdesk@contoso.example", OFFICE_IP, "Disable account", ada),
            audit(20.0, "helpdesk@contoso.example", OFFICE_IP, "Enable account", ada),
        ]),
        q("Q14 risk dismissed after the password was reset", vec![
            audit(0.5 * DAY, "sec@contoso.example", OFFICE_IP, "DismissUser", "erin@contoso.example"),
            audit(300.0, "helpdesk@contoso.example", OFFICE_IP, "Reset user password", ada),
            audit(20.0, "sec@contoso.example", OFFICE_IP, "DismissUser", ada),
        ]),
        q("Q15 user signs in after own password reset", vec![
            audit(60.0, "helpdesk@contoso.example", OFFICE_IP, "Reset user password", ada),
            signin(20.0, ada, OFFICE_IP, 0, json!({})),
        ]),
        q("Q16 joiner registers MFA and a laptop", vec![
            signin(200.0, "new@contoso.example", OFFICE_IP, 0, json!({})),
            audit(100.0, "new@contoso.example", OFFICE_IP, "User registered security info", "new@contoso.example"),
            audit(20.0, "new@contoso.example", OFFICE_IP, "Register device", "LAPTOP-9"),
        ]),
        q("Q17 old secret removed", vec![audit(20.0, "dev@contoso.example", OFFICE_IP, "Remove service principal credentials", "billing")]),
        q("Q18 office behind one address asks for MFA", (0..12).map(|n| signin(44.0 - n as f64,
            &format!("user{n}@contoso.example"), OFFICE_IP, if n % 2 == 0 { 50074 } else { 0 }, json!({}))).collect()),
        q("Q19 business trip", vec![
            signin(26.0 * 60.0, ada, OFFICE_IP, 0, json!({})),
            signin(20.0, ada, "198.51.100.44", 0, json!({"location": country("SG", 1.35, 103.8)})),
        ]),
        q("Q20 deployment tool updates a few applications", (0..5).map(|n| audit_by(40.0 - n as f64, app("deploy-helper"), "Update application", &format!("app-{n}"), json!({}))).collect()),
    ];
    out.push(q("Q22 small office where six people mistype their password", (0..6).flat_map(|n| {
        let u = format!("user{n}@contoso.example");
        vec![signin(44.0 - n as f64, &u, "192.0.2.90", 50126, json!({})), signin(43.5 - n as f64, &u, "192.0.2.90", 0, json!({}))]
    }).collect()));
    out.push(q("Q23 new application gets its first secret", vec![
        audit(30.0, "dev@contoso.example", OFFICE_IP, "Add application", "newapp"),
        audit(29.0, "dev@contoso.example", OFFICE_IP, "Add owner to application", "newapp"),
        audit(28.0, "dev@contoso.example", OFFICE_IP, "Update application – Certificates and secrets management", "newapp"),
    ]));
    // The help desk tool of a normal company network, only a near miss for rule 16.
    out.push(q("Q21 administration inside the company network", vec![
        audit(20.0, "ops@contoso.example", OFFICE_IP, "Update user", ada),
    ]));
    out
}

/// One whole attack in order, with noise of the same steps repeated.
#[allow(dead_code)]
pub fn whole_attack() -> Vec<Event> {
    let ada = "ada@contoso.example";
    let mut v: Vec<Event> = (1..=30)
        .map(|n| signin(2.0 * DAY - n as f64, &format!("user{n}@contoso.example"), &format!("198.51.100.{n}"), 50126, ropc(GO, ARM)))
        .collect();
    v.push(signin(1.9 * DAY, ada, "198.51.100.3", 50076, ropc(GO, ARM)));
    v.push(signin(1.8 * DAY, ada, "203.0.113.5", 0, ropc(GO, "Microsoft Graph")));
    v.push(audit(1.7 * DAY, ada, "203.0.113.5", "Update application – Certificates and secrets management", "billing"));
    v.push(sp(1.6 * DAY, "billing", "203.0.113.7", 0, "key-new", CURL));
    v.push(audit_by(1.5 * DAY, admin(ada, "203.0.113.5"), "Add member to role in PIM completed (permanent)", "helper@contoso.example", role_target("helper@contoso.example", "Global Administrator")));
    for n in 0..15 {
        v.push(audit(1.4 * DAY - n as f64, ada, "203.0.113.5", "DismissUser", &format!("user{n}@contoso.example")));
    }
    for n in 0..25 {
        v.push(audit(20.0 - 0.2 * n as f64, "helper@contoso.example", "203.0.113.5", "Delete user", &format!("user{n}@contoso.example")));
    }
    v
}
