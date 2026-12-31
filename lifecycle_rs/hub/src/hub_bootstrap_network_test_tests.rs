// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_http_runtime::axum::body::to_bytes;

const HUB_ID: &str = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";

struct Setup {
    ctx: Arc<BootstrapContext>,
    dir: std::path::PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Setup {
    /// The fake deploy script logs its arguments, then runs `body` for a network test only. An
    /// installation fails with the text of the file `fail-install` when that file exists.
    fn new(body: &str, live: bool) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-net-test").unwrap();
        let script = dir.join("deploy.sh");
        let log = dir.join("argv.log");
        std::fs::write(
            &script,
            format!("#!/usr/bin/env bash\necho \"$*\" >> '{}'\nif [[ \" $* \" == *' --prepare-network '* ]]; then\n:\n{body}\nelif [[ -e '{}' ]]; then\ncat '{}' >&2\nexit 1\nfi\ncat '{}' 2>/dev/null\nexit 0\n", log.display(), dir.join("fail-install").display(), dir.join("fail-install").display(), dir.join("run-output").display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ctx = Arc::new(BootstrapContext {
            hub: LifecycleHubState::open_ephemeral("http://127.0.0.1:8022"),
            session: RwLock::new(new_bootstrap_session(BootstrapDefaults::from_env())),
            active_task_seq: std::sync::atomic::AtomicU64::new(0),
            active_task: std::sync::Mutex::new(None),
            checkpoint_path: None,
            checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
            test_script_override: Some((script, live)),
        });
        Self { ctx, dir }
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let csrf = self.ctx.session.read().unwrap().csrf_token.clone();
        let req = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", "127.0.0.1:8021")
            .header("origin", "http://127.0.0.1:8021")
            .header("content-type", "application/json")
            .header("x-fdai-csrf", csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let state = State(Arc::clone(&self.ctx));
        let resp = if path.ends_with("decisions") {
            handle_setup_api_decisions(state, req).await
        } else {
            handle_setup_api_actions(state, req).await
        };
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn action(&self, action: &str, payload: Value) -> (StatusCode, Value) {
        self.post("/setup/api/actions", json!({"action": action, "payload": payload})).await
    }

    /// Declines a pending plan first, as the setup UI does when the operator goes back to edit it.
    async fn plan(&self, extra: Value) -> Value {
        if self.ctx.session.read().unwrap().review.is_some() {
            let s = {
                let g = self.ctx.session.read().unwrap();
                render_status_payload(&g, &self.ctx.hub)
            };
            let (code, declined) = self
                .post(
                    "/setup/api/decisions",
                    json!({"approved": false, "request_id": s["request_id"], "review_id": s["review"]["id"], "digest": s["review"]["digest"]}),
                )
                .await;
            assert_eq!(code, StatusCode::OK, "{declined}");
        }
        let (code, plan) = self.action("install", install_payload(extra)).await;
        assert_eq!(code, StatusCode::OK, "{plan}");
        plan
    }

    async fn test_network(&self, plan: &Value) -> Value {
        let (code, started) = self.action("prepare_network", confirmed(plan)).await;
        assert_eq!(code, StatusCode::OK, "{started}");
        assert_eq!(started["phase"], "review");
        self.tested().await
    }

    /// Starts an installation that fails with `error`, and returns the status of the failed run.
    async fn failed_install(&self, extra: Value, error: &str) -> Value {
        let plan = self.plan(extra).await;
        std::fs::write(self.dir.join("fail-install"), error).unwrap();
        let (code, started) = self.decide(&plan, true, true).await;
        assert_eq!(code, StatusCode::OK, "{started}");
        let failed = self.finished().await;
        assert_eq!(failed["execution"]["status"], "failed", "{failed}");
        assert!(failed["review"].is_null());
        failed
    }

    async fn tested(&self) -> Value {
        for _ in 0..200 {
            {
                let s = self.ctx.session.read().unwrap();
                if !s.network_test.is_running() {
                    return render_status_payload(&s, &self.ctx.hub);
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("network test did not finish");
    }

    async fn dry_run(&self, plan: &Value) -> (StatusCode, Value) {
        self.decide(plan, false, false).await
    }

    /// Waits for the approved run and returns the status that the page shows then.
    async fn finished(&self) -> Value {
        for _ in 0..400 {
            {
                let s = self.ctx.session.read().unwrap();
                if !s.is_busy() {
                    return render_status_payload(&s, &self.ctx.hub);
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("the run did not finish");
    }

    async fn decide(&self, plan: &Value, live: bool, acknowledged: bool) -> (StatusCode, Value) {
        self.post(
            "/setup/api/decisions",
            json!({
                "approved": true,
                "request_id": plan["request_id"],
                "review_id": plan["review"]["id"],
                "digest": plan["review"]["digest"],
                "confirmation": plan["review"]["confirmation_required"],
                "execute_live": live,
                "acknowledge_unverified_network": acknowledged,
            }),
        )
        .await
    }

    fn logged(&self, text: &str) -> bool {
        self.ctx.session.read().unwrap().logs.iter().any(|e| e.message.contains(text))
    }

    fn argv(&self) -> String {
        std::fs::read_to_string(self.dir.join("argv.log")).unwrap_or_default()
    }
}

fn install_payload(extra: Value) -> Value {
    let mut payload = json!({
        "runtime_platform": "container-apps",
        "database_placement": "postgres-aca",
        "region": "koreacentral",
        "resource_group": "rg-spoke",
        "network_access_mode": "private-backends",
        "egress_mode": "udr",
        "hub_vnet_id": HUB_ID,
        "egress_next_hop_ip": "10.9.0.4",
    });
    for (k, v) in extra.as_object().unwrap() {
        payload[k] = v.clone();
    }
    payload
}

fn confirmed(plan: &Value) -> Value {
    json!({"review_id": plan["review"]["id"], "confirm_create_resources": true})
}

fn line(id: &str, status: &str) -> String {
    format!("echo 'FDAI_NETWORK_CHECK_JSON={{\"id\":\"{id}\",\"status\":\"{status}\",\"detail\":\"d\"}}'\n")
}

#[tokio::test]
async fn udr_deployment_needs_a_passing_test_or_the_word_of_the_operator() {
    let setup = Setup::new(&(line("hub-vnet", "pass") + &line("channel:mcr.microsoft.com", "pass")), true);
    let plan = setup.plan(json!({"console_allowed_cidrs": "203.0.113.0/24"})).await;
    assert_eq!(plan["review"]["target"]["hub_vnet_id"], HUB_ID);
    assert!(plan["review"]["target"]["console_allowed_cidrs"].is_null());
    assert!(plan["network_test"]["recommended"].as_bool().unwrap());

    let (code, refused) = setup.decide(&plan, true, false).await;
    assert_eq!((code, &refused["error"]), (StatusCode::CONFLICT, &json!("network_unverified_ack_required")));

    // It creates resources, so it needs the exact review and an explicit confirmation.
    let (code, refused) = setup.action("prepare_network", json!({"review_id": plan["review"]["id"]})).await;
    assert_eq!((code, &refused["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("network_confirmation_required")));
    let (_, refused) = setup.action("prepare_network", json!({"confirm_create_resources": true})).await;
    assert_eq!(refused["error"], "review_id_mismatch");
    assert_eq!(setup.argv(), "");

    setup.ctx.session.write().unwrap().review_expires_at_unix = Some(now_unix_secs() + 30);
    let tested = setup.test_network(&plan).await;
    let expires = setup.ctx.session.read().unwrap().review_expires_at_unix.unwrap();
    assert!(expires > now_unix_secs() + 60, "a finished test restarts the review window");
    assert_eq!(tested["review"]["expires_at"], format_unix_rfc3339(expires));
    assert_eq!(tested["network_test"]["result"]["status"], "pass");
    assert_eq!(tested["network_test"]["result"]["matches_plan"], true);
    assert!(tested["execution"].is_null());
    let argv = setup.argv();
    assert!(argv.contains(&format!("--egress-mode udr --hub-vnet-id {HUB_ID} --egress-next-hop-ip 10.9.0.4")), "{argv}");
    assert!(argv.trim_end().ends_with("--prepare-network") && !argv.contains("--dry-run"), "{argv}");

    assert!(argv.contains("--also-test-hosts api.loganalytics.io,login.microsoft.com,sts.windows.net "), "{argv}");

    // The addresses of the chosen features are tested too, and an unknown feature is refused.
    let with = |features: Value| {
        let mut payload = confirmed(&plan);
        payload["firewall_features"] = features;
        payload
    };
    let (_, refused) = setup.action("prepare_network", with(json!(["telegram", "nonsense"]))).await;
    assert_eq!(refused["error"], "unknown_firewall_feature");
    let (code, _) = setup.action("prepare_network", with(json!(["telegram", "azure-alerts"]))).await;
    assert_eq!(code, StatusCode::OK);
    setup.tested().await;
    assert!(setup.argv().contains("--also-test-hosts api.loganalytics.io,api.telegram.org,login.microsoft.com,sts.windows.net "));

    // A new plan with another region does not inherit the result; the first inputs still match it.
    let moved = setup.plan(json!({"region": "westus3"})).await;
    assert_eq!(moved["network_test"]["result"]["matches_plan"], false);
    let (_, refused) = setup.decide(&moved, true, false).await;
    assert_eq!(refused["error"], "network_unverified_ack_required");
    let again = setup.plan(json!({})).await;
    let (code, started) = setup.decide(&again, true, false).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_eq!(started["last_decision"]["egress_mode"], "udr");
    assert!(!setup.logged("without a passed network test"));
}

#[tokio::test]
async fn an_untested_network_can_be_deployed_and_the_log_says_so() {
    let setup = Setup::new("", true);
    let plan = setup.plan(json!({})).await;
    let (code, started) = setup.decide(&plan, true, true).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_eq!(started["execution"]["dry_run"], false);
    assert!(setup.logged("without a passed network test"));
    assert!(!setup.argv().contains("--prepare-network"));
}

#[tokio::test]
async fn a_dry_run_needs_no_test_and_stays_valid_for_the_same_values() {
    let setup = Setup::new(&line("channel:mcr.microsoft.com", "pass"), true);
    let plan = setup.plan(json!({"observe_scope": "rg", "resource_tags": "team=ops", "vnet_cidr": "10.20.0.0/24"})).await;
    assert_eq!(plan["review"]["target"]["observe_scope"], "rg");
    assert!(plan["dry_run"].is_null());
    let (code, started) = setup.dry_run(&plan).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    let done = setup.finished().await;
    assert_eq!((&done["phase"], &done["dry_run"]["matches_plan"]), (&json!("unverified"), &json!(true)));
    // The result page still knows that this plan has a network to test.
    assert_eq!((&done["network_test"]["applies"], &done["network_test"]["recommended"]), (&json!(true), &json!(true)));

    // An empty request plans the saved values again.
    let (code, again) = setup.action("install", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{again}");
    assert_eq!(again["review"]["target"], plan["review"]["target"]);
    assert!(again["execution"].is_null());
    assert_eq!(again["dry_run"]["matches_plan"], true);
    let tested = setup.test_network(&again).await;
    assert_eq!(tested["dry_run"]["matches_plan"], true);

    let moved = setup.plan(json!({"region": "westus3"})).await;
    assert_eq!(moved["dry_run"]["matches_plan"], false);
    let (code, reset) = setup.action("reset", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{reset}");
    assert!(reset["dry_run"].is_null());
}

#[tokio::test]
async fn the_plan_check_is_shown_after_a_dry_run_and_after_a_refusal() {
    let row = |id: &str, status: &str, detail: &str| format!("FDAI_PLAN_CHECK_JSON={}\n", json!({"id": id, "status": status, "detail": detail}));
    let setup = Setup::new("", true);
    let noext = "The Azure CLI extension containerapp is missing. The installation downloads it.";
    std::fs::write(setup.dir.join("run-output"), row("policy", "pass", "Azure Policy accepts all 9 planned resources.") + &row("tools", "warn", noext)).unwrap();
    let plan = setup.plan(json!({})).await;
    setup.dry_run(&plan).await;
    let done = setup.finished().await;
    let checks = done["dry_run"]["checks"].as_array().unwrap();
    assert_eq!((checks.len(), &checks[0]["detail_ko"]), (2, &json!("만들 리소스 9개를 Azure Policy가 모두 허용합니다.")));
    assert_eq!((&checks[1]["status"], &checks[1]["label"]), (&json!("warn"), &json!("Tools on this computer")));
    assert_eq!(done["plan_findings"], json!([]));

    // The words of a finding, such as quota or AuthorizationFailed, do not select another cause.
    let log = row("plan", "fail", "Azure would refuse this deployment: Quota exceeded, AuthorizationFailed.") + &row("locks", "pass", "No read-only lock stops the installation.")
        + &row("database", "unverified", "d") + "[plan-check] ERROR: Azure would refuse this deployment: Quota exceeded, AuthorizationFailed.\n"
        + "ERROR: Azure would stop this installation (plan check). Nothing was changed. Correct the items above, and start again.\n";
    let failed = setup.failed_install(json!({}), &log).await;
    assert_eq!(failed["last_failure_diagnosis"]["category"], "plan_check_failed");
    let findings = failed["plan_findings"].as_array().unwrap();
    assert_eq!(findings.iter().map(|f| f["id"].as_str().unwrap()).collect::<Vec<_>>(), ["network:plan", "network:database"]);
    assert!(findings[0]["detail_ko"].as_str().unwrap().starts_with("이대로 배포하면 Azure가 거부합니다: Quota"));
    assert!(failed["network_test"]["after_failure"] != true, "a refused plan is not a network problem");

    // A later failure is about something else.
    let later = setup.failed_install(json!({}), &(row("tools", "warn", noext) + IMAGE_ERROR)).await;
    assert_eq!(later["plan_findings"], json!([]));
}

#[tokio::test]
async fn an_expired_plan_can_be_made_again_with_the_saved_values() {
    let setup = Setup::new(&line("channel:mcr.microsoft.com", "pass"), true);
    let plan = setup.plan(json!({"vnet_cidr": "10.20.0.0/24"})).await;
    setup.test_network(&plan).await;
    let (_, busy) = setup.action("install", json!({})).await;
    assert_eq!(busy["error"], "review_already_pending");
    let (_, busy) = setup.action("install", json!({"replaces_review_id": "review-other"})).await;
    assert_eq!(busy["error"], "review_already_pending");
    let (code, plan) = setup.action("install", json!({"replaces_review_id": plan["review"]["id"]})).await;
    assert_eq!(code, StatusCode::OK, "{plan}");
    setup.ctx.session.write().unwrap().review_expires_at_unix = Some(now_unix_secs() - 1);
    let (code, again) = setup.action("install", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{again}");
    assert_eq!(again["review"]["target"], plan["review"]["target"]);
    assert_eq!(again["network_test"]["result"]["matches_plan"], true);
    assert_ne!(again["review"]["id"], plan["review"]["id"]);

    // An expired plan can also be declined to edit the values. The test result stays.
    setup.ctx.session.write().unwrap().review_expires_at_unix = Some(now_unix_secs() - 1);
    let edited = setup.plan(json!({"vnet_cidr": "10.20.0.0/24"})).await;
    assert_eq!(edited["network_test"]["result"]["matches_plan"], true);
}

#[tokio::test]
async fn read_scope_is_validated_reviewed_and_part_of_the_digest() {
    let setup = Setup::new("", true);
    let nat = json!({"egress_mode": "nat", "hub_vnet_id": null, "egress_next_hop_ip": null});
    let with = |extra: Value| {
        let mut payload = nat.clone();
        for (k, v) in extra.as_object().unwrap() {
            payload[k] = v.clone();
        }
        payload
    };
    let (status, refused) = setup
        .action("install", install_payload(with(json!({"observe_scope": "management-group", "observe_management_group": "mg;id"}))))
        .await;
    assert_eq!((status, &refused["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid_observe_management_group")));

    let root = setup.plan(nat.clone()).await;
    assert_eq!(root["review"]["target"]["observe_scope"], "management-group");
    assert_eq!(root["review"]["network_whitelist"]["read_access"]["observe_scope"], "management-group");
    assert!(root["review"]["details"].to_string().contains("Read access: root management group"));

    let narrow = setup.plan(with(json!({"observe_scope": "rg", "observe_resource_groups": "rg-app, rg-data"}))).await;
    assert_eq!(narrow["review"]["target"]["observe_resource_groups"], json!(["rg-app", "rg-data"]));
    let cli = narrow["review"]["details"].as_array().unwrap().last().unwrap().as_str().unwrap();
    assert!(cli.starts_with("Equivalent CLI:") && cli.contains(" --observe-scope rg --observe-rgs rg-app,rg-data"), "{cli}");

    let id = "00000000-0000-0000-0000-00000000000a";
    let picked = setup.plan(with(json!({"observe_scope": "selected", "observe_targets": format!("{id}/rg-app")}))).await;
    assert_eq!(picked["review"]["target"]["observe_targets"], json!([format!("{id}/rg-app")]));
    let cli = picked["review"]["details"].as_array().unwrap().last().unwrap().as_str().unwrap();
    assert!(cli.contains(&format!(" --observe-scope selected --observe-targets {id}/rg-app")), "{cli}");

    let (code, started) = setup.dry_run(&picked).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_eq!(started["last_decision"]["observe_scope"], "selected");
}

#[tokio::test]
async fn incomplete_launcher_values_cannot_be_planned() {
    let setup = Setup::new("", true);
    for (hub, hop, code) in [
        (None, None, "hub_vnet_id_required"),
        (Some(HUB_ID), None, "egress_next_hop_ip_required"),
        (None, Some("10.9.0.4"), "hub_vnet_id_required"),
    ] {
        {
            let mut s = setup.ctx.session.write().unwrap();
            s.network_access_mode = String::from("private-backends");
            s.egress = EgressProfile::parse_launcher(Some("udr"), hub, hop).unwrap();
            let (rows, ok) = preflight_rows(&s);
            assert!(!ok && preflight_args(&s).is_none());
            assert_eq!((&rows[0]["id"], &rows[0]["status"]), (&json!("network:egress"), &json!("fail")));
        }
        // Neither the saved profile nor the same values in the request make a plan.
        let mut saved = install_payload(json!({}));
        for key in ["egress_mode", "hub_vnet_id", "egress_next_hop_ip"] {
            saved.as_object_mut().unwrap().remove(key);
        }
        let sent = install_payload(json!({"hub_vnet_id": hub, "egress_next_hop_ip": hop}));
        for payload in [saved, sent] {
            let (status, refused) = setup.action("install", payload).await;
            assert_eq!((status, &refused["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!(code)));
        }
        assert!(setup.ctx.session.read().unwrap().review.is_none());
    }
    // The values that the operator picks in Step 2 complete the same session.
    let plan = setup.plan(json!({})).await;
    assert_eq!(plan["review"]["target"]["hub_vnet_id"], HUB_ID);
}

#[tokio::test]
async fn failed_and_unproven_tests_are_not_a_pass() {
    let setup = Setup::new(&(line("channel:mcr.microsoft.com", "fail") + "exit 1"), true);
    let plan = setup.plan(json!({})).await;
    let tested = setup.test_network(&plan).await;
    assert_eq!(tested["network_test"]["result"]["status"], "fail");
    assert_eq!(tested["phase"], "review");
    let (_, refused) = setup.decide(&plan, true, false).await;
    assert_eq!(refused["error"], "network_test_failed");
    let (code, _) = setup.decide(&plan, true, true).await;
    assert_eq!(code, StatusCode::OK);

    let setup = Setup::new(&(line("channel-probe", "unverified") + "exit 1"), true);
    let plan = setup.plan(json!({})).await;
    setup.test_network(&plan).await;
    let (_, refused) = setup.decide(&plan, true, false).await;
    assert_eq!(refused["error"], "network_unverified_ack_required");
    let (code, _) = setup.decide(&plan, true, true).await;
    assert_eq!(code, StatusCode::OK);
}

#[tokio::test]
async fn a_blocked_address_is_named_in_the_log_and_is_not_azure_throttling() {
    let blocked = r#"echo 'FDAI_NETWORK_CHECK_JSON={"id":"channel:mcr.microsoft.com","status":"fail","detail":"mcr.microsoft.com: TCP 443 is blocked or timed out from the spoke."}'"#;
    let setup = Setup::new(&format!("{}{blocked}\nexit 1", line("hub-vnet", "pass")), true);
    let plan = setup.plan(json!({})).await;
    let tested = setup.test_network(&plan).await;
    let diag = &tested["network_test"]["diagnosis"];
    assert_eq!(diag["category"], "network_channel_blocked");
    for key in ["remediation", "remediation_ko"] {
        let text = diag[key].as_str().unwrap();
        assert!(text.contains("mcr.microsoft.com") && text.contains("TCP 443"), "{text}");
    }
    {
        let s = setup.ctx.session.read().unwrap();
        let warnings: Vec<&str> = s.logs.iter().filter(|e| e.level == "warn").map(|e| e.message.as_str()).collect();
        let [address, summary] = warnings.as_slice() else { panic!("{warnings:?}") };
        assert!(address.contains("mcr.microsoft.com: TCP 443 is blocked"), "{address}");
        assert!(summary.starts_with("The network test failed"), "{summary}");
    }

    // Facts for the network team stay with the result and in the log. Their "timed out" is not throttling.
    let fact = r#"echo 'FDAI_NETWORK_EVIDENCE_JSON={"kind":"channel","host":"mcr.microsoft.com","stage":"tcp","attempts":21,"error":"Connection timed out password=hunter2secret"}'"#;
    let setup = Setup::new(&format!("{blocked}\n{fact}\nexit 1"), true);
    let plan = setup.plan(json!({})).await;
    let tested = setup.test_network(&plan).await;
    let test = &tested["network_test"];
    assert_eq!((&test["diagnosis"]["category"], test["result"]["checks"].as_array().map(Vec::len)), (&json!("network_channel_blocked"), Some(1)));
    assert_eq!((&test["result"]["evidence"][0]["host"], &test["result"]["evidence"][0]["attempts"]), (&json!("mcr.microsoft.com"), &json!(21)));
    assert!(!tested.to_string().contains("hunter2secret"), "{}", test["result"]);
    {
        let s = setup.ctx.session.read().unwrap();
        let line = s.logs.iter().find(|e| e.message.starts_with("Network detail channel: ")).expect("fact in the log");
        assert!(line.level == "info" && line.message.contains("attempts=21") && !line.message.contains("hunter2secret"), "{}", line.message);
    }

    // A name that cannot be looked up is not a firewall rule, and a mixed result explains both.
    let channel = |host: &str, detail: &str| NetworkCheck::new(&format!("channel:{host}"), "fail", format!("{host}: {detail}"));
    let slow_dns = channel("a.example", "DNS lookup timed out from the spoke.");
    let no_name = channel("b.example", "DNS name does not resolve from the spoke.");
    let port = channel("c.example", "TCP 443 is blocked or timed out from the spoke.");
    let dns = diagnose("", &[slow_dns.clone(), no_name]);
    assert_eq!(dns.category, "network_dns_problem");
    for text in [&dns.remediation, &dns.remediation_ko] {
        assert!(text.contains("a.example, b.example") && text.contains("53") && !text.contains("443"), "{text}");
    }
    // The port is open here, so the advice is about filters and inspection, not about a port rule.
    let silent = channel("d.example", "The TCP connection opens, but no TLS answer comes back.");
    let inspected = channel("e.example", "TLS failed. The firewall closed the connection, because it blocks this name or inspects the traffic. Allow the host, without TLS inspection.");
    let filtered = diagnose("", &[silent.clone(), inspected]);
    assert_eq!(filtered.category, "network_tls_incomplete");
    assert!(filtered.remediation.contains("d.example, e.example") && filtered.remediation.contains("URL or application filter"));
    assert!(filtered.remediation_ko.contains("d.example, e.example") && filtered.remediation_ko.contains("URL 필터"));
    assert!(!filtered.remediation.contains("Allow outbound TCP 443") && !filtered.remediation_ko.contains("TCP 443을 허용"));
    assert_eq!(diagnose("", &[silent, port.clone()]).category, "network_channel_blocked");
    let mixed = diagnose("", &[slow_dns, port]);
    assert_eq!(mixed.category, "network_channel_blocked");
    for text in [&mixed.remediation, &mixed.remediation_ko] {
        assert!(text.contains(": a.example. ") && text.contains(": c.example. ") && text.contains("443"), "{text}");
    }

    // The request to the firewall owner names the domain and not only the address of one region.
    let region = ["eastus2.login.microsoft.com", "control-eastus2.identity.azure.net", "login.microsoftonline.com"];
    let sign_in = diagnose("", &region.map(|host| channel(host, "TCP 443 is blocked or timed out from the spoke.")));
    for text in [&sign_in.remediation, &sign_in.remediation_ko] {
        assert!(text.contains(": *.login.microsoft.com, *.identity.azure.net, login.microsoftonline.com. "), "{text}");
    }

    // A failed check without a channel, and a real Azure error, keep an explanation of their own.
    let checks = |id: &str| vec![NetworkCheck::new(id, "fail", "d")];
    assert_eq!(diagnose("", &checks("next-hop")).category, "network_check_problem");
    let throttled = diagnose("ERROR: HTTP 429 Too Many Requests", &checks("channel:mcr.microsoft.com"));
    assert_eq!(throttled.category, "transient_network_or_throttling");
}

#[tokio::test]
async fn hub_peering_handoff_is_shown_with_the_failed_test() {
    let body = format!(
        "echo '--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_network_admin) ---' >&2\necho 'az network vnet peering create --subscription \"22222222-2222-2222-2222-222222222222\" -g \"rg-hub\" --vnet-name \"vnet-hub\" -n \"p\" --remote-vnet \"{HUB_ID}\"' >&2\necho '--- FDAI_PRIVILEGED_HANDOFF_END ---' >&2\nexit 1"
    );
    let setup = Setup::new(&body, true);
    let plan = setup.plan(json!({})).await;
    let tested = setup.test_network(&plan).await;
    let diag = &tested["network_test"]["diagnosis"];
    assert_eq!(diag["category"], "azure_network_handoff_required");
    assert!(diag["handoff_commands"].as_str().unwrap().contains("vnet peering create"));
    assert_eq!(tested["network_test"]["result"]["status"], "fail");
    assert!(tested["last_failure_diagnosis"].is_null());
}

#[tokio::test]
async fn without_live_execution_only_the_dry_run_is_left() {
    let setup = Setup::new("", false);
    let plan = setup.plan(json!({})).await;
    let (code, refused) = setup.action("prepare_network", confirmed(&plan)).await;
    assert_eq!((code, &refused["error"]), (StatusCode::CONFLICT, &json!("network_test_needs_live_execution")));
    let (code, _) = setup.dry_run(&plan).await;
    assert_eq!(code, StatusCode::OK);
}

#[tokio::test]
async fn cancel_stops_the_test_and_keeps_the_review() {
    let setup = Setup::new("exec sleep 30", true);
    let plan = setup.plan(json!({})).await;
    let (code, _) = setup.action("prepare_network", confirmed(&plan)).await;
    assert_eq!(code, StatusCode::OK);
    let (_, busy) = setup.dry_run(&plan).await;
    assert_eq!(busy["error"], "execution_already_running");
    let (code, stopped) = setup.action("cancel", json!({})).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(stopped["phase"], "review");
    assert_eq!(stopped["network_test"]["job"]["status"], "cancelled");
    assert!(stopped["network_test"]["result"].is_null());
    assert_eq!(stopped["review"]["id"], plan["review"]["id"]);
}

const IMAGE_ERROR: &str = "ERROR: Failed to pull image mcr.microsoft.com/fdai: i/o timeout\n";

fn confirmed_run(status: &Value) -> Value {
    json!({"review_id": status["execution"]["review_id"], "confirm_create_resources": true})
}

/// Everything that the failed run says about itself and that Resume needs.
fn failed_record(status: &Value) -> Vec<Value> {
    ["phase", "action", "message", "error_code", "request_id", "execution", "last_failure_diagnosis", "dry_run", "subscription_locked"]
        .iter()
        .map(|key| status[*key].clone())
        .collect()
}

#[tokio::test]
async fn a_failed_installation_can_test_its_network_and_keeps_its_record() {
    let setup = Setup::new(&(line("channel:mcr.microsoft.com", "fail") + "exit 1"), true);
    // The earlier test passed or failed for the plan, not for the installation that failed later.
    let plan = setup.plan(json!({})).await;
    setup.test_network(&plan).await;
    let failed = setup.failed_install(json!({}), IMAGE_ERROR).await;
    assert_eq!(failed["last_failure_diagnosis"]["category"], "acr_pull_rbac_propagation");
    let net = &failed["network_test"];
    assert_eq!((&net["applies"], &net["after_failure"]), (&json!(true), &json!(true)));
    assert!(net["result"].is_null() && net["job"].is_null() && net["diagnosis"].is_null(), "{net}");

    let (_, refused) = setup.action("prepare_network", json!({"review_id": "review-other", "confirm_create_resources": true})).await;
    assert_eq!(refused["error"], "review_id_mismatch");
    let (_, refused) = setup.action("prepare_network", json!({"review_id": failed["execution"]["review_id"]})).await;
    assert_eq!(refused["error"], "network_confirmation_required");
    assert_eq!(setup.argv().lines().count(), 2, "a refused request starts nothing: {}", setup.argv());

    let (code, started) = setup.action("prepare_network", confirmed_run(&failed)).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_eq!(started["network_test"]["job"]["status"], "running");
    assert_eq!(failed_record(&started), failed_record(&failed));
    let (_, busy) = setup.action("resume", json!({})).await;
    assert_eq!(busy["error"], "execution_already_running");

    let tested = setup.tested().await;
    assert_eq!(failed_record(&tested), failed_record(&failed));
    let net = &tested["network_test"];
    assert_eq!((&net["result"]["status"], &net["result"]["matches_plan"]), (&json!("fail"), &json!(true)));
    assert_eq!(net["diagnosis"]["category"], "network_channel_blocked");
    let argv = setup.argv();
    let (install, test) = (argv.lines().nth(1).unwrap(), argv.lines().nth(2).unwrap());
    assert!(test.ends_with("--prepare-network") && test.contains("--resource-group rg-spoke"), "{argv}");
    assert!(!install.contains("--prepare-network"), "{argv}");

    // Resume still works. A new failure asks for a new test.
    let (code, resumed) = setup.action("resume", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{resumed}");
    let again = setup.finished().await;
    assert_ne!(again["execution"]["job_id"], failed["execution"]["job_id"]);
    assert_eq!(again["network_test"]["after_failure"], true);
    assert!(again["network_test"]["result"].is_null(), "{again}");
}

#[tokio::test]
async fn stopping_the_test_of_a_failed_installation_keeps_the_failure() {
    let setup = Setup::new("exec sleep 30", true);
    let failed = setup.failed_install(json!({}), IMAGE_ERROR).await;
    let (code, started) = setup.action("prepare_network", confirmed_run(&failed)).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    let (code, stopped) = setup.action("cancel", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{stopped}");
    assert_eq!(stopped["network_test"]["job"]["status"], "cancelled");
    assert_eq!(failed_record(&stopped), failed_record(&failed));
    // The second click of a double click finds nothing to stop, and the failed run stays failed.
    let (code, refused) = setup.action("cancel", json!({})).await;
    assert_eq!((code, &refused["error"]), (StatusCode::CONFLICT, &json!("no_active_execution")));
    assert_eq!(setup.ctx.session.read().unwrap().phase, "failed");
}

#[tokio::test]
async fn only_a_live_private_installation_with_a_possible_network_cause_offers_the_test() {
    let nat = json!({"egress_mode": "nat", "hub_vnet_id": null, "egress_next_hop_ip": null});
    let existing = json!({"egress_mode": "existing", "hub_vnet_id": null, "egress_next_hop_ip": null});
    for (name, extra, error, offered) in [
        ("unknown cause", json!({}), "ERROR: something else\n", true),
        ("NAT gateway", nat, IMAGE_ERROR, true),
        ("quota", json!({}), "ERROR: QuotaExceeded: 4 cores\n", false),
        ("policy", json!({}), "ERROR: RequestDisallowedByPolicy\n", false),
        ("permission", json!({}), "ERROR: AuthorizationFailed\n", false),
        ("public network", json!({"network_access_mode": "public"}), IMAGE_ERROR, false),
        ("existing network", existing, IMAGE_ERROR, false),
    ] {
        let setup = Setup::new("", true);
        let failed = setup.failed_install(extra, error).await;
        assert_eq!(failed["network_test"]["after_failure"], offered, "{name}: {} {}", failed["last_failure_diagnosis"], failed["execution"]["log_tail"]);
        assert_eq!(failed["network_test"]["applies"], offered, "{name}");
        let (code, answer) = setup.action("prepare_network", confirmed_run(&failed)).await;
        if offered {
            assert_eq!(code, StatusCode::OK, "{name}: {answer}");
        } else {
            assert_eq!((code, &answer["error"]), (StatusCode::CONFLICT, &json!("no_pending_review")), "{name}");
        }
        setup.tested().await;
    }

    // A Dry Run changes nothing, and a run that the operator stopped has no failure to explain.
    let setup = Setup::new("", true);
    setup.failed_install(json!({}), IMAGE_ERROR).await;
    let offered = |setup: &Setup| failed_run(&setup.ctx.session.read().unwrap()).is_some();
    assert!(offered(&setup));
    setup.ctx.session.write().unwrap().phase = String::from("interrupted");
    assert!(!offered(&setup));
    setup.ctx.session.write().unwrap().phase = String::from("failed");
    setup.ctx.session.write().unwrap().execution.as_mut().unwrap().dry_run = true;
    assert!(!offered(&setup));
}

#[tokio::test]
async fn the_hub_plan_takes_no_name_of_the_fdai_plan() {
    let setup = Setup::new("", true);
    let rules = json!({"mode": "custom", "org_code": "acme"});
    let fdai = setup.plan(json!({"naming": rules, "vnet_name": "vnet-acme-fdai"})).await;
    let hub = setup.plan(json!({"install_target": "lifecycle-hub", "resource_group": null, "vnet_name": null})).await;
    let names = |plan: &Value| -> Vec<String> {
        plan["review"]["planned_resources"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    };
    assert!(names(&hub).iter().all(|n| !names(&fdai).contains(n)), "{:?}", names(&hub));
    let profile = &hub["guided_profile"];
    assert!(profile["resource_group"].as_str().unwrap().starts_with("rg-fdai-hub-krc-"), "{profile}");
    assert!(names(&hub).contains(&String::from("vnet-fdai-hub-krc")));
    // The page still knows the names of FDAI, and they come back with the target.
    assert_eq!(profile["other_target_names"]["naming"]["org_code"], "acme");
    assert_eq!(profile["other_target_names"]["resource_group"], "rg-spoke");
    let again = setup.plan(json!({"install_target": "console", "vnet_name": "vnet-acme-fdai"})).await;
    assert_eq!(names(&again), names(&fdai));
}

#[tokio::test]
async fn install_rules_for_public_existing_and_nat() {
    let setup = Setup::new("", true);
    let (code, refused) = setup
        .action("install", install_payload(json!({"egress_mode": null, "hub_vnet_id": null, "egress_next_hop_ip": null})))
        .await;
    assert_eq!((code, &refused["error"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("egress_mode_required")));

    let public = setup.plan(json!({"network_access_mode": "public"})).await;
    assert!(public["review"]["target"]["egress_mode"].is_null());
    let (_, refused) = setup.action("prepare_network", confirmed(&public)).await;
    assert_eq!(refused["error"], "network_test_not_applicable");

    let existing = setup
        .plan(json!({"egress_mode": "existing", "hub_vnet_id": null, "egress_next_hop_ip": null, "console_allowed_cidrs": "203.0.113.0/24"}))
        .await;
    assert_eq!(existing["review"]["target"]["console_allowed_cidrs"], "203.0.113.0/24");
    let cli = existing["review"]["details"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
    assert!(cli.contains("--console-allowed-cidrs 203.0.113.0/24") && !cli.contains("--egress-mode"), "{cli}");

    let nat = setup
        .plan(json!({"install_target": "lifecycle-hub", "egress_mode": "nat", "hub_vnet_id": null, "egress_next_hop_ip": null}))
        .await;
    let details = nat["review"]["details"].to_string();
    assert!(details.contains("--network-mode private-backends --egress-mode nat"), "{details}");
    assert!(details.contains("(internal HTTPS") && details.contains("one egress public IP"), "{details}");
    let (code, _) = setup.dry_run(&nat).await;
    assert_eq!(code, StatusCode::OK);
}

#[test]
fn preflight_blocks_only_on_failed_checks() {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    s.network_access_mode = String::from("public");
    assert_eq!(preflight_rows(&s), (Vec::new(), true));

    s.network_access_mode = String::from("full-private");
    let (rows, ok) = preflight_rows(&s);
    assert!(!ok);
    assert_eq!(rows[0]["status"], "fail");

    s.egress = EgressProfile::parse(Some("existing"), None, None).unwrap();
    let (rows, ok) = preflight_rows(&s);
    assert!(ok);
    assert_eq!(rows[0]["status"], "unverified");

    s.egress = EgressProfile::parse(Some("udr"), Some(HUB_ID), Some("10.9.0.4")).unwrap();
    assert_eq!(preflight_rows(&s).0[0]["status"], "unverified");
    s.requested_subscription_id = Some(String::from("11111111-1111-1111-1111-111111111111"));
    s.vnet_cidr = Some(String::from("10.20.0.0/24"));
    let args = preflight_args(&s).unwrap();
    let vnet = hub_discovery::target_vnet_id(&s).unwrap();
    let group = vnet.split('/').nth(4).unwrap();
    assert_eq!(args.join(" "), format!("--subscription 11111111-1111-1111-1111-111111111111 --network-mode full-private --egress-mode udr --hub-vnet-id {HUB_ID} --egress-next-hop-ip 10.9.0.4 --vnet-cidr 10.20.0.0/24 --vnet-id {vnet} --resource-group {group} --region {}", s.region));
    s.console_entra_app_id = Some(String::from("44444444-4444-4444-4444-444444444444"));
    let args = preflight_args(&s).unwrap();
    assert!(args.join(" ").ends_with("--entra-app-id 44444444-4444-4444-4444-444444444444"));
    s.network_test.preflight = Some((
        args.join(" "),
        vec![NetworkCheck::new("hub-vnet", "pass", "d"), NetworkCheck::new("next-hop", "fail", "d")],
    ));
    let (rows, ok) = preflight_rows(&s);
    assert!(!ok);
    assert_eq!(rows.len(), 2);
    // Cached results belong to their inputs only.
    s.vnet_cidr = Some(String::from("10.21.0.0/24"));
    let (rows, ok) = preflight_rows(&s);
    assert!(ok);
    assert_eq!(rows[0]["status"], "unverified");
}

#[tokio::test]
async fn selected_subscription_reaches_every_plan_value_and_voids_the_previous_checks() {
    const ACTIVE: &str = "22222222-2222-2222-2222-222222222222";
    const TARGET: &str = "11111111-1111-1111-1111-111111111111";
    const TENANT: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    let setup = Setup::new(&(line("hub-vnet", "pass") + &line("channel:mcr.microsoft.com", "pass")), true);
    let row = |id: &str, name: &str| json!({"id": id, "name": name, "tenant_id": TENANT, "user": "ops@example.com"});
    accounts::apply_accounts(
        &mut setup.ctx.session.write().unwrap(),
        vec![row(ACTIVE, "Hub subscription")],
        vec![row(ACTIVE, "Hub subscription"), row(TARGET, "Spoke subscription")],
    );
    let first = setup.plan(json!({"subscription_id": ACTIVE, "resource_group": ""})).await;
    assert_eq!(first["target_subscription_id"], ACTIVE);
    assert_eq!(first["subscription_locked"], false);
    assert_eq!(first["subscriptions"].as_array().unwrap().len(), 2);
    let tested = setup.test_network(&first).await;
    assert_eq!(tested["network_test"]["result"]["status"], "pass");
    {
        let mut s = setup.ctx.session.write().unwrap();
        let key = preflight_args(&s).unwrap().join(" ");
        s.network_test.preflight = Some((key, vec![NetworkCheck::new("hub-vnet", "pass", "d")]));
    }

    // The setup UI sends only the subscription when the operator selects another one.
    let (code, refused) = setup.action("configure", json!({"subscription_id": "33333333-3333-3333-3333-333333333333"})).await;
    assert_eq!((code, refused["error"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("subscription_not_available")));
    assert!(setup.ctx.session.read().unwrap().review.is_some());
    let (code, changed) = setup.action("configure", json!({"subscription_id": TARGET})).await;
    assert_eq!(code, StatusCode::OK, "{changed}");
    assert_eq!(changed["phase"], "idle");
    assert!(changed["review"].is_null() && changed["network_test"]["result"].is_null(), "{changed}");
    assert_eq!(changed["target_subscription_id"], TARGET);
    let old_group = first["guided_profile"]["default_resource_group"].as_str().unwrap();
    let new_group = changed["guided_profile"]["default_resource_group"].as_str().unwrap().to_string();
    assert_ne!(new_group, old_group);
    {
        let s = setup.ctx.session.read().unwrap();
        assert!(s.network_test.preflight.is_none());
        assert_eq!(preflight_args(&s).unwrap()[..2], [String::from("--subscription"), String::from(TARGET)]);
        let probe = accounts::probe_target_for(&s, None);
        assert_eq!((probe.subscription_id.as_deref(), probe.resource_group.as_str()), (Some(TARGET), new_group.as_str()));
        let rollback = network::build_rollback_plan_json(&s).to_string();
        assert!(rollback.contains(&new_group) && rollback.contains(&format!("-o table --subscription {TARGET}")), "{rollback}");
    }

    let second = setup.plan(json!({"subscription_id": TARGET, "resource_group": ""})).await;
    let target = &second["review"]["target"];
    assert_eq!((target["subscription_id"].as_str(), target["subscription_name"].as_str()), (Some(TARGET), Some("Spoke subscription")));
    assert_eq!(target["tenant_id"], TENANT);
    assert_eq!(target["resource_group"], new_group.as_str());
    let cli = second["review"]["details"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
    assert!(cli.starts_with("Equivalent CLI:") && cli.contains(&format!("--subscription {TARGET}")), "{cli}");
    assert_ne!(first["review"]["planned_resources"], second["review"]["planned_resources"]);

    setup.test_network(&second).await;
    assert!(setup.argv().lines().last().unwrap().contains(&format!("--subscription {TARGET}")), "{}", setup.argv());
    let (code, started) = setup.dry_run(&second).await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_eq!(started["subscription_locked"], true);
    for _ in 0..200 {
        if !setup.ctx.session.read().unwrap().is_busy() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    // The finished plan keeps its subscription until the operator starts over.
    let phase = setup.ctx.session.read().unwrap().phase.clone();
    if phase != "ready" {
        let (code, locked) = setup.action("configure", json!({"subscription_id": ACTIVE})).await;
        assert_eq!((code, locked["error"].as_str()), (StatusCode::CONFLICT, Some("subscription_locked_by_plan")), "{phase}");
    }
    assert_eq!(setup.ctx.session.read().unwrap().target_subscription().0.as_deref(), Some(TARGET));
}

#[test]
fn progress_follows_the_steps_and_keeps_the_newest_check() {
    let mut p = NetworkTestProgress::default();
    assert!(p.observe("FDAI_NETWORK_STEP=peering"));
    assert!(!p.observe("FDAI_NETWORK_STEP=<script>"));
    assert_eq!(p.step.as_deref(), Some("peering"));
    assert!(!p.observe("[network-egress] Creating VNet"));
    assert!(p.observe("FDAI_NETWORK_VNET_CIDR=172.27.0.0/24"));
    assert_eq!(p.vnet_cidr.as_deref(), Some("172.27.0.0/24"));
    assert!(!p.observe("FDAI_NETWORK_VNET_CIDR=<script>"));
    assert_eq!(p.vnet_cidr, None);
    for status in ["unverified", "pass"] {
        assert!(p.observe(&format!("FDAI_NETWORK_CHECK_JSON={{\"id\":\"next-hop\",\"status\":\"{status}\",\"detail\":\"d\"}}")));
    }
    assert_eq!(p.checks.len(), 1);
    assert_eq!(p.checks[0].status, "pass");
}

#[tokio::test]
async fn a_running_test_reports_its_step_and_checks_until_it_ends() {
    let setup = Setup::new(
        "echo FDAI_NETWORK_VNET_CIDR=172.27.0.0/24\necho FDAI_NETWORK_STEP=channels\necho 'FDAI_NETWORK_CHECK_JSON={\"id\":\"channel:mcr.microsoft.com\",\"status\":\"pass\",\"detail\":\"ok\"}'\nfor _ in $(seq 1 200); do [[ -e \"$(dirname \"$0\")/go\" ]] && break; sleep 0.05; done",
        true,
    );
    let plan = setup.plan(json!({})).await;
    let (code, _) = setup.action("prepare_network", confirmed(&plan)).await;
    assert_eq!(code, StatusCode::OK);
    let status = |s: &Setup| render_status_payload(&s.ctx.session.read().unwrap(), &s.ctx.hub)["network_test"].clone();
    let mut seen = Value::Null;
    for _ in 0..200 {
        seen = status(&setup);
        if seen["progress"]["checks"].as_array().is_some_and(|c| !c.is_empty()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(seen["progress"]["step"], "channels", "{seen}");
    assert_eq!(seen["progress"]["checks"][0]["id"], "network:channel:mcr.microsoft.com");
    assert!(seen["result"].is_null(), "progress is not a result: {seen}");
    std::fs::write(setup.dir.join("go"), "").unwrap();
    for _ in 0..200 {
        if !setup.ctx.session.read().unwrap().network_test.is_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let done = status(&setup);
    assert!(done["progress"].is_null());
    assert_eq!(done["result"]["vnet_cidr"], "172.27.0.0/24");
}
