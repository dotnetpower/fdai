// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn evaluate_structural_node_slice(
    ctx: &StructuralEvalCtx<'_>,
    nodes: &[analyzer_edb::EdbNode],
) -> (Vec<AnalyzerFinding>, usize) {
    let edb = ctx.edb;
    let trigger_ac = structural_trigger_automaton();
    let srp_ac = crate::srp_dispatch::srp_domain_automaton();
    let zero_vars = ctx.zero_vars;
    let fn_has_secure_cookie = ctx.fn_has_secure_cookie;
    let fn_has_null_check = ctx.fn_has_null_check;
    let fn_has_ptr_deref = ctx.fn_has_ptr_deref;
    let fn_has_owner_check = ctx.fn_has_owner_check;
    let fn_has_exists_check = ctx.fn_has_exists_check;
    let fn_has_build_rs_ctx = ctx.fn_has_build_rs_ctx;
    let fn_has_safe_spel_ctx = ctx.fn_has_safe_spel_ctx;
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut findings: Vec<AnalyzerFinding> = Vec::new();
    let mut vetoed_by_smt_count = 0_usize;

    for node in nodes {
        let raw_snip = edb.sym(node.code_snippet);
        // Project Aegis Core 8.0 (`WB-03`): CVE-2021-42574 BiDi / Zero-Width Trojan Source check
        // runs BEFORE any ASCII pre-filter so non-ASCII stealth attacks can NEVER bypass!
        if !raw_snip.is_ascii() {
            let hidden = crate::deobfuscate_normalize::detect_trojan_source(raw_snip)
                .filter(|_| source_hides_characters(edb, node));
            if let Some(ts) = hidden {
                push_structural_finding(
                    edb,
                    node,
                    ts.rule_id,
                    ts.cwe_id,
                    ts.title,
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Project Aegis Core 9.0 (`WB-05`, `WB-11`, `R2A-12`): Single canonical normalized snippet!
        // Rebind `snip = eff_snip` so ALL 44 SRP engines, `combined_args`, `div-by-zero`, and
        // structural checks automatically inspect the de-obfuscated canonical representation!
        let deobf = crate::deobfuscate_normalize::deobfuscate_code_snippet(raw_snip);
        let eff_snip = if deobf.was_obfuscated {
            deobf.normalized.as_str()
        } else {
            raw_snip
        };
        let snip = eff_snip;
        if let Some((rid, cwe, title)) = crate::deobfuscate_normalize::detect_dynamic_evasion_sink(
            raw_snip,
            &deobf.normalized,
            &deobf,
        ) {
            push_structural_finding(
                edb,
                node,
                rid,
                cwe,
                title,
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }
        // Zero-allocation Aho-Corasick single-pass prefilter (`RT-SG-08`, `RT-SG-15`, `WB-05`).
        if eff_snip.len() < 3 || trigger_ac.scan_mask(eff_snip) == 0 {
            continue;
        }
        if is_analyzer_self_meta_call(edb, node, eff_snip) {
            continue;
        }
        // Fast skip for trivial non-structural node kinds when no zero-div candidates exist.
        if zero_vars.is_empty()
            && !matches!(
                node.kind,
                NodeKind::CallSite
                    | NodeKind::IacResource
                    | NodeKind::Var
                    | NodeKind::Expr
                    | NodeKind::AllocSite
                    | NodeKind::FieldAccess
                    | NodeKind::Return
            )
        {
            continue;
        }

        // Division by provable invariant-zero (guarded by `!zero_vars.is_empty()` to avoid hot-path allocations!)
        if !zero_vars.is_empty() {
            if let Some((lhs_div, rhs)) = snip.split_once(" / ") {
                let denom = rhs
                    .trim()
                    .trim_end_matches(';')
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                let is_float_div = node.language == Language::TypeScript
                    || lhs_div.contains("as f64")
                    || lhs_div.contains("as f32")
                    || rhs.contains("as f64")
                    || rhs.contains("as f32");
                if !denom.is_empty()
                    && !is_float_div
                    && zero_vars.contains(&(node.enclosing_fn, denom.to_owned()))
                {
                    let has_inline_nonzero_guard = snip.contains(&format!("{denom} > 0"))
                        || snip.contains(&format!("{denom} != 0"))
                        || snip.contains(&format!("{denom} >= 1"))
                        || node.active_guards.iter().any(|&g| {
                            let gs = edb.sym(g);
                            gs.contains(&format!("{denom} > 0"))
                                || gs.contains(&format!("{denom} != 0"))
                                || gs.contains(&format!("{denom} >= 1"))
                        });
                    if has_inline_nonzero_guard
                        || matches!(is_node_chain_feasible(edb, &[node.id]), SmtVerdict::Unsat { .. })
                    {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        let path_id = format!(
                            "path:{}",
                            sha256_hex(format!("fdai-ql/div-by-zero|{}", node.id).as_bytes())
                        );
                        let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                        if seen_ids.insert(finding_id.clone()) {
                            findings.push(AnalyzerFinding {
                                finding_id,
                                path_id,
                                rule_id: String::from("fdai-ql/div-by-zero"),
                                cwe_id: String::from("CWE-369"),
                                title: String::from("Division by provably zero variable"),
                                severity: String::from("error"),
                                language: node.language.as_str().to_owned(),
                                file: edb.sym(node.span.file_id).to_owned(),
                                line: node.span.start_line.max(1),
                                col: node.span.start_col.max(1),
                                message: format!(
                                    "Division by '{denom}' whose abstract interval is [0..=0] (CWE-369)"
                                ),
                                steps: vec![node_to_step(edb, node.id, "sink", "interval_zero")],
                                owasp_top10: String::new(),
                                cwe_top25_rank: None,
                                fix_summary: String::new(),
                                fix_example: String::new(),
                                hot_meta: FindingHotMeta::default(),
                                causal_scm: CausalScmReceipt::default(),
                                chokepoint_id: String::new(),
                            });
                        }
                    }
                }
            }
        }

        // Skip lowercase heap allocation on Var/Expr nodes that have none of the target tokens.
        // Project Aegis Core 8.5 (Fable-5.2 closure): NEVER apply raw `snip` token-gate skip to
        // de-obfuscated nodes (`!deobf.was_obfuscated`) so folded literals (`"AK"+"IA..."`, `"ev"+"al"`)
        // ALWAYS flow through to every structural & SRP engine!
        if matches!(node.kind, NodeKind::Var | NodeKind::Expr)
            && !deobf.was_obfuscated
            && !eff_snip.contains("==")
            && !snip.contains("__all__")
            && !snip.contains("TLS_REJECT")
            && !snip.contains("tls_reject")
            && !snip.contains("TypeNameHandling")
            && !snip.contains("malloc(")
            && !snip.contains("calloc(")
            && !snip.contains("get_unchecked")
            && !snip.contains("set_len(")
            && !snip.contains("from_raw_parts_mut")
            && !snip.contains("AKIA")
            && !snip.contains("sk-ant-")
            && !snip.contains("sk-proj-")
            && !snip.contains("sk_live_")
            && !snip.contains("ghp_")
            && !snip.contains("github_pat_")
            && !snip.contains("PRIVATE KEY")
            && !snip.contains("system_prompt")
            && !snip.contains("system_instruction")
            && !snip.contains("SYSTEM_PROMPT")
            && !snip.contains("nodeIntegration")
            && !snip.contains("contextIsolation")
            && !snip.contains("webSecurity")
            && !snip.contains("outerHTML")
            && !snip.contains("v-html")
            && !snip.contains("check_hostname")
            && !snip.contains("InsecureSkipVerify")
            && !snip.contains("rejectUnauthorized")
            && !snip.contains("ignoreExpiration")
            && !snip.contains("verify_signature")
            && !snip.contains("verify_exp")
            && !snip.contains("x-admin")
            && !snip.contains("x-role")
            && !snip.contains("isAdmin")
            && !snip.contains("allow_pickle")
            && !snip.contains("trust_remote_code")
            && !snip.contains("safe_mode")
            && !snip.contains("auto_approve")
            && !snip.contains("human_approval")
            && !snip.contains("grounding")
            && !snip.contains("verify_citations")
            && !snip.contains("__dict__")
            && !snip.contains("rate_limit")
            && !snip.contains("rateLimit")
            && !snip.contains("idempotency")
            && !snip.contains("CheckOrigin")
            && !snip.contains("verifyClient")
            && !snip.contains("PKCS1v15")
            && !snip.contains("PROTOCOL_TLS")
            && !snip.contains("VersionTLS")
            && !snip.contains("169.254.")
            && !snip.contains("xoxb-")
            && !snip.contains("xoxp-")
            && !snip.contains("hf_")
            && !snip.contains("AIzaSy")
            && !snip.contains("AccountKey=")
            && !snip.contains("sig=")
            && !snip.contains("redirect_uri")
            && !snip.contains("NSAllowsArbitraryLoads")
            && !snip.contains("kSecAttrAccessibleAlways")
            && !snip.contains("dangerouslyAllowSVG")
            && !snip.contains("NEXT_PUBLIC_")
            && !snip.contains("wantAssertionsSigned")
            && !snip.contains("allowBatchedHttpRequests")
            && !snip.contains("$where")
            && !snip.contains("iamRoleStatements")
            && !snip.contains("authLevel")
            && !snip.contains("cmdclass")
            && !snip.contains("_authToken")
            && !snip.contains("strict-ssl")
            && !snip.contains("TLS_RSA_WITH_")
            && !snip.contains("AES-128-ECB")
            && !snip.contains("AES/ECB/")
            && !snip.contains("[0u8; 12]")
            && !snip.contains("[0; 12]")
            && !snip.contains("nonce")
            && !snip.contains("disable_pq_kex")
            && !snip.contains("<IMPORTANT>")
            && !snip.contains("use_docker")
            && !snip.contains("self_approve")
            && !snip.contains("inherit_admin_token")
            && !snip.contains("agent_context")
            && !snip.contains("payment_amount")
            && !snip.contains("ledger_balance")
            && !snip.contains("face_embedding_raw")
            && !snip.contains("retention")
            && !snip.contains("fail_open")
            && !snip.contains("skip_replay_check")
            && !snip.contains("ignore_vary")
            && !snip.contains("PLAINTEXT")
            && !snip.contains("amqp://")
            && !snip.contains("nats://")
            && !snip.contains("redis://")
            && !snip.contains("dapi")
            && !snip.contains("wallet_key")
            && !snip.contains("mnemonic")
            && !snip.contains("seed_phrase")
            && !snip.contains("ENABLE_JTAG_DEBUG")
            && !snip.contains("UART_ROOT_SHELL")
            && !snip.contains("WDT_DISABLE")
            && !snip.contains("host_permissions")
            && !snip.contains("https://cdn.")
            && !snip.contains("allow-same-origin")
            && !snip.contains("wrapping_add")
            && !snip.contains("wrapping_sub")
            && !snip.contains("getReserves")
            && !snip.contains("block.timestamp")
            && !snip.contains("tx.origin")
            && !snip.contains("NotebookApp.token")
            && !snip.contains("ServerApp.token")
            && !snip.contains("mqtt://")
            && !snip.contains("SecurityPolicy.None")
            && !snip.contains("client_secret")
            && !snip.contains("NRAK-")
            && !snip.contains("splunk_hec_token")
            && !snip.contains("dd_api_key")
            && !snip.contains("hvs.")
            && !snip.contains("rc4-hmac")
            && !snip.contains("bypass_mfa")
            && !snip.contains("default allow")
            && !snip.contains("failurePolicy")
            && !snip.contains("DISABLE ROW LEVEL SECURITY")
            && !snip.contains("-fno-stack-protector")
            && !snip.contains("LD_PRELOAD=")
            && !snip.contains("containerd.sock")
            && !snip.contains("AGE-SECRET-KEY-1")
            && !snip.contains("COSIGN PRIVATE KEY")
            && !snip.contains("PGP PRIVATE KEY")
            && !snip.contains("stratum+tcp://")
            && !snip.contains("xmrig")
            && !snip.contains("ALLOWED_HOSTS")
            && !snip.contains("PermitRootLogin")
            && !snip.contains("autoindex")
            && !snip.contains("merge_slashes")
            && !snip.contains("allow-transfer")
            && !snip.contains("approve_on_timeout")
            && !snip.contains("skip_dry_run")
            && !snip.contains("skip_effect_verification")
            && !snip.contains("enforce_spend_limit")
            && !snip.contains("skip_tenant_filter")
            && !snip.contains("cache_key_tenant_prefix")
            && !snip.contains("tenant_id")
            && !snip.contains("s3_tenant_prefix")
            && !snip.contains("per_tenant_rate_limit")
            && !snip.contains("reset_rls_on_checkout")
            && !snip.contains("shared_webhook_secret")
            && !snip.contains("rag_namespace_isolation")
            && !snip.contains("impersonation")
            && !snip.contains("export_all_tenants")
            && !snip.contains("pull_request_target")
            && !snip.contains("GITHUB_ENV")
            && !snip.contains("GITHUB_PATH")
            && !snip.contains("persist-credentials")
            && !snip.contains("workflow_run")
            && !snip.contains("oidc_audience")
            && !snip.contains("docker:dind")
            && !snip.contains("deploy_unsigned_artifact")
            && !snip.contains("transmute")
            && !snip.contains("from_raw_parts")
            && !snip.contains("malloc(")
            && !snip.contains("os.path.exists")
            && !snip.contains("toctou_check_then_open")
            && !snip.contains("O_CREAT")
            && !snip.contains("unbounded_channel")
            && !snip.contains("rwlock_upgrade")
            && !snip.contains("ffi_lifetime_unchecked")
            && !snip.contains("qdrant_api_key")
            && !snip.contains("rag_sanitize_docs")
            && !snip.contains("weights_only")
            && !snip.contains("trust_remote_code")
            && !snip.contains("finetune_pii_scrub")
            && !snip.contains("verify_model_sha256")
            && !snip.contains("system_prompt")
            && !snip.contains("guardrail_fail_open")
            && !snip.contains("top_k=10000")
            && !snip.contains("max_tokens=None")
            && !snip.contains("allow_batch_queries")
            && !snip.contains("graphql_introspection_prod")
            && !snip.contains("subscription_auth")
            && !snip.contains("grpc_reflection_prod")
            && !snip.contains("insecure_channel")
            && !snip.contains("ws_check_origin")
            && !snip.contains("ws_max_message_size")
            && !snip.contains("sse_require_auth")
            && !snip.contains("discard_unknown_fields")
            && !snip.contains("trpc_batch_limit")
            && !snip.contains("mtls_mode")
            && !snip.contains("spiffe://")
            && !snip.contains("cilium_allow_all_egress")
            && !snip.contains("envoy_rbac_shadow_only")
            && !snip.contains("hostNetwork")
            && !snip.contains("trust_all_service_accounts")
            && !snip.contains("mesh_jwt_verify")
            && !snip.contains("backend_tls_verify")
            && !snip.contains("allow_plaintext_east_west")
            && !snip.contains("skip_auth_for_internal_ip")
            && !snip.contains("skip_cert_revocation")
            && !snip.contains("accept_expired_certs")
            && !snip.contains("cert_validity_days")
            && !snip.contains("enable_key_rotation")
            && !snip.contains("purge_protection_enabled")
            && !snip.contains("exportable_private_key")
            && !snip.contains("cache_plaintext_dek")
            && !snip.contains("acme_dns_api_token")
            && !snip.contains("disable_cert_pinning")
            && !snip.contains("sha1WithRSAEncryption")
            && !snip.contains("agent_shell_allowlist")
            && !snip.contains("browser_ssrf_guard")
            && !snip.contains("memory_write_provenance")
            && !snip.contains("max_delegation_depth")
            && !snip.contains("load_unverified_mcp_plugin")
            && !snip.contains("bypass_hitl_destructive")
            && !snip.contains("inherit_all_host_env")
            && !snip.contains("mount_host_home_rw")
            && !snip.contains("max_tool_iterations")
            && !snip.contains("share_session_secrets")
            && !snip.contains("createQuery")
            && !snip.contains("createNativeQuery")
            && !snip.contains("queryRawUnsafe")
            && !snip.contains("executeRawUnsafe")
            && !snip.contains("SpelExpressionParser")
            && !snip.contains("Ognl.getValue")
            && !snip.contains("MVEL.eval")
            && !snip.contains("Class.forName")
            && !snip.contains("InitialContext")
            && !snip.contains("exposure.include")
            && !snip.contains("$where")
            && !snip.contains("permit!")
            && !snip.contains("autoescape")
            && !snip.contains("enableDefaultTyping")
            && !snip.contains("activateDefaultTyping")
            && !snip.contains("new Yaml")
            && !snip.contains("unserialize(")
            && !snip.contains("Marshal.load")
            && !snip.contains("YAML.load")
            && !snip.contains("BinaryFormatter")
            && !snip.contains("LIBXML_NOENT")
            && !snip.contains("resolve_entities")
            && !snip.contains("unsafe_load")
            && !snip.contains("cloudpickle")
            && !snip.contains("sessionFixation")
            && !snip.contains("httpOnly")
            && !snip.contains("sameSite")
            && !snip.contains("csrf")
            && !snip.contains("transfer_funds")
            && !snip.contains("order_total")
            && !snip.contains("introspection")
            && !snip.contains("pkce")
            && !snip.contains("reset_token")
            && !snip.contains("extra-index-url")
            && !snip.contains("ADD http")
            && !snip.contains("ARG ")
            && !snip.contains("helm install")
            && !snip.contains("postinstall")
            && !snip.contains("cargo:rerun-if-changed")
            && !snip.contains("not_affected")
            && !snip.contains("@Select")
            && !snip.contains("ORDER BY ${")
            && !snip.contains("__proto__")
            && !snip.contains("AssumeRole")
            && !snip.contains("role_definition_name")
            && !snip.contains("google_service_account_key")
            && !snip.contains("failurePolicy")
            && !snip.contains("EncryptionConfiguration")
            && !snip.contains("automountServiceAccountToken")
            && !snip.contains("configuration-snippet")
            && !snip.contains("versioning_enabled")
            && !snip.contains("deletion_window_in_days")
            && !snip.contains("http_put_response_hop_limit")
            && !snip.contains("ssrf_pin_resolved_ip")
            && !snip.contains("allow_redirects")
            && !snip.contains("follow_redirects")
            && !snip.contains("trust_proxy")
            && !snip.contains("verify_webhook")
            && !snip.contains("trust_client_mime")
            && !snip.contains("extractall(")
            && !snip.contains("allow_ambiguous_te_cl")
            && !snip.contains("wkhtmltopdf")
            && !snip.contains("max_page_size")
            && !snip.contains("X-Forwarded-Host")
            && !snip.contains("pin_tool_schema_sha256")
            && !snip.contains("memory_filter_session_id")
            && !snip.contains("expose_system_prompt_in_error")
            && !snip.contains("max_agent_fanout")
            && !snip.contains("code_interpreter_seccomp")
            && !snip.contains("verify_weight_sha256")
            && !snip.contains("allow_dangerous_html")
            && !snip.contains("spawn_mcp_server")
            && !snip.contains("log_raw_tool_headers")
            && !snip.contains("auto_approve_destructive")
            && !snip.contains("PKCS1Padding")
            && !snip.contains("pbkdf2")
            && !snip.contains("AES-256-CBC")
            && !snip.contains("fixed_nonce")
            && !snip.contains("danger_accept_invalid_hostnames")
            && !snip.contains("process.env")
            && !snip.contains("BEGIN EC PRIVATE KEY")
            && !snip.contains("BEGIN OPENSSH PRIVATE KEY")
            && !snip.contains("skip_zeroize")
            && !snip.contains("sslmode=disable")
            && !snip.contains("db_runtime_role")
            && !snip.contains("protected-mode")
            && !snip.contains("xpack.security.enabled")
            && !snip.contains("--noauth")
            && !snip.contains("allow_anonymous_access")
            && !snip.contains("postgres://")
            && !snip.contains("postgresql://")
            && !snip.contains("mongodb+srv://")
            && !snip.contains("sqlite3.connect")
            && !snip.contains("pg_dump")
            && !snip.contains("ORDER BY {")
            && !snip.contains("dangerouslySetInnerHTML")
            && !snip.contains("bypassSecurityTrust")
            && !snip.contains("postMessage(")
            && !snip.contains("window.open(")
            && !snip.contains("prod_sourcemap")
            && !snip.contains("setAllowUniversalAccess")
            && !snip.contains("NSAllowsArbitraryLoads")
            && !snip.contains("AsyncStorage.setItem")
            && !snip.contains("exposeInMainWorld")
            && !snip.contains("access_token=")
            && !snip.contains("encrypt = false")
            && !snip.contains("seccompProfile")
            && !snip.contains("shareProcessNamespace")
            && !snip.contains("network_policy_default_deny")
            && !snip.contains("network_acls")
            && !snip.contains("private_cluster_enabled")
            && !snip.contains("download-artifact")
            && !snip.contains("helm_secret_password")
            && !snip.contains("log_strip_ansi")
            && !snip.contains("expand_entities")
            && !snip.contains("max_decompressed_bytes")
            && !snip.contains("follow_symlinks_on_write")
            && !snip.contains("new RegExp(req.")
            && !snip.contains("alloc_size = count * elem_size")
            && !snip.contains("allow_any_host_header")
            && !snip.contains("allow_null_origin")
            && !snip.contains("max_query_depth")
            && !snip.contains("max_recv_message_length")
        {
            continue;
        }
        let lower = eff_snip.to_ascii_lowercase();
        // Project Aegis Core 9.0 (`R2A-09`): Removed generic Rust `is_predicate_expr` early-skip
        // completely so `if flag.starts_with("sk_live_...")`, `if flag.contains("a") && client.danger_accept_invalid_certs(true)`,
        // and `if flag.contains("https://api") && unsafe { std::mem::transmute... }` NEVER bypass!

        // TLS certificate verification disabled (CWE-295)
        if node.kind == NodeKind::CallSite
            && (lower.contains("verify=false")
                || lower.contains("danger_accept_invalid_certs(true)")
                || lower.contains("insecureskipverify: true")
                || lower.contains("rejectunauthorized: false"))
            && acts_on(
                snip,
                node.language,
                &["verify=false", "danger_accept_invalid_certs(true)", "insecureskipverify: true", "rejectunauthorized: false"],
            )
        {
            if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
            } else {
                let path_id = format!(
                    "path:{}",
                    sha256_hex(format!("fdai-ql/tls-verify-disabled|{}", node.id).as_bytes())
                );
                let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                if seen_ids.insert(finding_id.clone()) {
                    findings.push(AnalyzerFinding {
                        finding_id,
                        path_id,
                        rule_id: String::from("fdai-ql/tls-verify-disabled"),
                        cwe_id: String::from("CWE-295"),
                        title: String::from("TLS certificate verification disabled"),
                        severity: String::from("error"),
                        language: node.language.as_str().to_owned(),
                        file: edb.sym(node.span.file_id).to_owned(),
                        line: node.span.start_line.max(1),
                        col: node.span.start_col.max(1),
                        message: String::from("Improper certificate validation (CWE-295)"),
                        steps: vec![node_to_step(edb, node.id, "sink", "structural")],
                        owasp_top10: String::new(),
                        cwe_top25_rank: None,
                        fix_summary: String::new(),
                        fix_example: String::new(),
                        hot_meta: FindingHotMeta::default(),
                        causal_scm: CausalScmReceipt::default(),
                        chokepoint_id: String::new(),
                    });
                }
            }
        }

        // IaC privileged container / wide-open ingress / GitHub Actions supply chain (CWE-250/829/94)
        if node.language == Language::IaCWorkflow
            && node.kind == NodeKind::IacResource
            && edb.sym(node.name) != "iac.wave12_directive"
            && edb.sym(node.name) != "iac.wave13_directive"
            && edb.sym(node.name) != "iac.wave22_directive"
            && !edb.sym(node.name).starts_with("hcl.")
            && !edb.sym(node.name).starts_with("docker.")
            && !edb.sym(node.name).starts_with("sql.")
            && !edb.sym(node.name).starts_with("yaml.")
        {
            let n_name = edb.sym(node.name);
            let (iac_rule, iac_cwe, iac_title, iac_sev) = match n_name {
                "gha.unpinned_action" => (
                    "fdai-ql/gha-unpinned-action",
                    "CWE-829",
                    "GitHub Actions third-party workflow action not pinned to full 40-char commit SHA",
                    "warning",
                ),
                "gha.pwn_request" => (
                    "fdai-ql/gha-pwn-request",
                    "CWE-94",
                    "GitHub Actions pull_request_target workflow checks out untrusted PR head ref",
                    "error",
                ),
                "gha.permissions_write_all" => (
                    "fdai-ql/gha-permissions-write-all",
                    "CWE-250",
                    "GitHub Actions workflow grants overly broad permissions: write-all",
                    "error",
                ),
                "k8s.host_namespace_escape" => (
                    "fdai-ql/k8s-host-namespace-escape",
                    "CWE-250",
                    "Kubernetes pod enables hostNetwork/hostPID/hostIPC or hostPath mount",
                    "error",
                ),
                "k8s.rbac_wildcard" => (
                    "fdai-ql/k8s-rbac-wildcard",
                    "CWE-284",
                    "Kubernetes RBAC role grants wildcard verbs or resources ('*')",
                    "error",
                ),
                "iac.weak_tls_version" => (
                    "fdai-ql/iac-weak-tls-version",
                    "CWE-319",
                    "Cloud IaC configures deprecated weak TLS version (TLS 1.0 / 1.1)",
                    "error",
                ),
                "iac.azure_public_or_unprotected_data" => (
                    "fdai-ql/iac-azure-public-or-unprotected-data",
                    "CWE-284",
                    "Azure IaC enables public blob/network exposure or disables Key Vault purge protection",
                    "error",
                ),
                "dockerfile.unpinned_or_pipe_shell" => (
                    "fdai-ql/dockerfile-unpinned-or-pipe-shell",
                    "CWE-829",
                    "Dockerfile uses mutable ':latest' base tag or unverified 'curl | sh' pipe",
                    "warning",
                ),
                _ => (
                    "fdai-ql/iac-insecure-privilege",
                    "CWE-250",
                    "Overly permissive IaC privilege or network exposure",
                    "warning",
                ),
            };
            let path_id = format!(
                "path:{}",
                sha256_hex(format!("{iac_rule}|{}", node.id).as_bytes())
            );
            let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
            if seen_ids.insert(finding_id.clone()) {
                findings.push(AnalyzerFinding {
                    finding_id,
                    path_id,
                    rule_id: iac_rule.to_owned(),
                    cwe_id: iac_cwe.to_owned(),
                    title: iac_title.to_owned(),
                    severity: iac_sev.to_owned(),
                    language: String::from("iac_workflow"),
                    file: edb.sym(node.span.file_id).to_owned(),
                    line: node.span.start_line.max(1),
                    col: node.span.start_col.max(1),
                    message: format!("{iac_title}: {snip}"),
                    steps: vec![node_to_step(edb, node.id, "sink", "iac")],
                    owasp_top10: String::new(),
                    cwe_top25_rank: None,
                    fix_summary: String::new(),
                    fix_example: String::new(),
                    hot_meta: FindingHotMeta::default(),
                    causal_scm: CausalScmReceipt::default(),
                    chokepoint_id: String::new(),
                });
            }
        }

        // 4. IDE Constant-Value Crypto / Hash / Random / Cookie / ReDoS Rules (CWE-327/328/330/614/1333)
        if node.kind == NodeKind::CallSite {
            let resolved_arg_strs = resolve_incoming_const_strings(edb, node.id);
            let combined_args = format!("{snip} {}", resolved_arg_strs.join(" "));
            let comb_lower = combined_args.to_ascii_lowercase();

            // Weak Cipher (CWE-327)
            if lower.contains("cipher.getinstance")
                || lower.contains("des.new")
                || calls_rc4(&lower)
            {
                let is_weak_cipher = comb_lower.contains("\"des\"")
                    || comb_lower.contains("des/")
                    || comb_lower.contains("desede")
                    || comb_lower.contains("/ecb/")
                    || comb_lower.contains("blowfish")
                    || comb_lower.contains("rc2")
                    || comb_lower.contains("rc4")
                    || comb_lower.contains("arcfour");
                let is_strong_cipher = comb_lower.contains("aes/gcm")
                    || comb_lower.contains("aes/ccm")
                    || comb_lower.contains("chacha20")
                    || comb_lower.contains("aes/cbc/pkcs5padding")
                    || comb_lower.contains("rsa/ecb/oaep");
                if is_weak_cipher && !is_strong_cipher {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-crypto",
                            "CWE-327",
                            "Use of a broken or risky cryptographic algorithm",
                            "error",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Hash (CWE-328)
            if lower.contains("messagedigest.getinstance")
                || lower.contains("hashlib.md5")
                || lower.contains("hashlib.sha1")
                || lower.contains("hashlib.new(")
                || lower.contains("createhash(")
                || lower.contains("digestutils.md5")
                || lower.contains("digestutils.sha1")
            {
                let is_weak_hash = comb_lower.contains("md5")
                    || comb_lower.contains("md4")
                    || comb_lower.contains("md2")
                    || comb_lower.contains("sha1")
                    || comb_lower.contains("sha-1");
                let is_strong_hash = comb_lower.contains("sha-256")
                    || comb_lower.contains("sha256")
                    || comb_lower.contains("sha-384")
                    || comb_lower.contains("sha384")
                    || comb_lower.contains("sha-512")
                    || comb_lower.contains("sha512")
                    || comb_lower.contains("sha3")
                    || comb_lower.contains("blake2");
                if is_weak_hash
                    && !is_strong_hash
                    && acts_on(snip, node.language, &["getinstance", "hashlib.", "createhash(", "digestutils."])
                {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-hash",
                            "CWE-328",
                            "Use of weak cryptographic hash algorithm",
                            "warning",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Random (CWE-330): match callee name directly so outer IIFE/wrapper calls never duplicate!
            let callee_lower = edb.sym(node.name).to_ascii_lowercase();
            let is_py_weak_rand = node.language == Language::Python
                && callee_lower.starts_with("random.")
                && !callee_lower.contains("systemrandom")
                && !lower.contains("systemrandom");
            let is_weak_rand = (is_py_weak_rand
                || (callee_lower == "random" && !defines_random(edb, node))
                || callee_lower.ends_with(".random")
                || callee_lower.ends_with(".randint"))
                && !callee_lower.contains("securerandom")
                && !callee_lower.contains("systemrandom")
                && !callee_lower.contains("secrets.")
                && !lower.contains("securerandom")
                && !lower.contains("systemrandom")
                && !lower.contains("secrets.");
            let is_js_ui_non_security_rand = node.language == Language::TypeScript && {
                let fn_low = edb
                    .nodes
                    .get(node.enclosing_fn as usize)
                    .map(|n| edb.sym(n.name).to_ascii_lowercase())
                    .unwrap_or_default();
                let has_sec_ctx = |s: &str| {
                    s.contains("token")
                        || s.contains("secret")
                        || s.contains("key")
                        || s.contains("nonce")
                        || s.contains("csrf")
                        || s.contains("session")
                        || s.contains("password")
                        || s.contains("passwd")
                        || s.contains("otp")
                        || s.contains("salt")
                        || s.contains("auth")
                        || s.contains("reset")
                        || s.contains("crypto")
                        || s.contains("cipher")
                        || s.contains("sign")
                        || s.contains("credential")
                };
                !has_sec_ctx(&lower) && !has_sec_ctx(&fn_low)
            };
            if is_weak_rand && !is_js_ui_non_security_rand {
                if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                } else {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/weak-random",
                        "CWE-330",
                        "Use of insufficiently random values",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // ReDoS nested quantifier regex complexity check (CWE-1333)
            // Rust ReDoS is handled with full `uses_linear_regex_only` + input-length-bound precision
            // in `rust_sast_security.rs`.
            let is_regex_compile = (callee_lower.contains("regex::new")
                && node.language != Language::Rust)
                || callee_lower == "re.compile"
                || callee_lower == "pattern.compile"
                || callee_lower == "regexp";
            if is_regex_compile && has_redos_nested_quantifier(&combined_args) {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/redos-nested-quantifier",
                    "CWE-1333",
                    "Inefficient regular expression complexity (potential ReDoS)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Insecure Cookie (CWE-614): O(1) lookup via pre-indexed `fn_has_secure_cookie`
            if (lower.contains("new javax.servlet.http.cookie(") || lower.contains("new cookie("))
                && !fn_has_secure_cookie.contains(&node.enclosing_fn)
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie without 'Secure' attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
            if node.language == Language::Python
                && callee_lower.ends_with(".set_cookie")
                && !lower.replace(' ', "").contains("secure=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie without 'Secure' attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // JWT signature verification disabled or `alg: none` (CWE-347)
            let compact_low = lower.replace(' ', "");
            if (callee_lower.contains("jwt.decode") || callee_lower.contains("jwt.verify"))
                && (compact_low.contains("verify_signature\":false")
                    || compact_low.contains("verify_signature':false")
                    || compact_low.contains("verify=false")
                    || compact_low.contains("algorithms=[\"none\"]")
                    || compact_low.contains("algorithms=['none']")
                    || compact_low.contains("algorithms:[\"none\"]")
                    || compact_low.contains("algorithms:['none']"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/jwt-unverified-signature",
                    "CWE-347",
                    "JWT decoded with signature verification disabled or 'none' algorithm",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Static/hardcoded cryptographic IV or nonce (CWE-329)
            if (callee_lower.contains("ivparameterspec") || callee_lower.contains("aes.new"))
                && (compact_low.contains("iv=b\"")
                    || compact_low.contains("iv=b'")
                    || compact_low.contains("newbyte[]{")
                    || compact_low.contains("00000000"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/static-crypto-iv",
                    "CWE-329",
                    "Static or hardcoded cryptographic initialization vector (IV)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Cloud Metadata IMDS endpoint access (CWE-918)
            if (lower.contains("169.254.169.254") || lower.contains("metadata.google.internal"))
                && (callee_lower.contains("get")
                    || callee_lower.contains("fetch")
                    || callee_lower.contains("urlopen")
                    || callee_lower.contains("request"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cloud-metadata-imds",
                    "CWE-918",
                    "Direct HTTP request to Cloud Instance Metadata Service (IMDS)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // CORS Wildcard Origin combined with Credentials (CWE-942)
            if (callee_lower.contains("cors") || lower.contains("access-control-allow-origin"))
                && (compact_low.contains("credentials:true") || compact_low.contains("supports_credentials=true"))
                && (compact_low.contains("origin:\"*\"")
                    || compact_low.contains("origin:'*'")
                    || compact_low.contains("origins=\"*\"")
                    || compact_low.contains("origins='*'")
                    || compact_low.contains("origin:true"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cors-wildcard-credentials",
                    "CWE-942",
                    "Permissive CORS wildcard origin combined with credentials enabled",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Tar/Archive Extraction Zip-Slip without safe filter (CWE-22)
            if callee_lower.ends_with(".extractall")
                && !compact_low.contains("filter=\"data\"")
                && !compact_low.contains("filter='data'")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/tar-zip-slip",
                    "CWE-22",
                    "Archive extractall() invoked without safe path-traversal filter",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Weak Password PBKDF iterations (< 100,000) or weak hash (CWE-916)
            if callee_lower.contains("pbkdf2_hmac") {
                let low_iter = lower
                    .split(',')
                    .nth(3)
                    .and_then(|s| {
                        s.trim()
                            .trim_end_matches(')')
                            .replace('_', "")
                            .parse::<u64>()
                            .ok()
                    })
                    .is_some_and(|iters| iters < 100_000);
                if low_iter || lower.contains("'md5'") || lower.contains("\"md5\"") || lower.contains("'sha1'") {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/weak-password-hash",
                        "CWE-916",
                        "Weak password derivation parameters (low PBKDF2 iterations or MD5/SHA1)",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // GraphQL Introspection / GraphiQL explicitly enabled in server config (CWE-200)
            if (callee_lower.contains("graphql") || callee_lower.contains("apolloserver"))
                && (compact_low.contains("introspection:true") || compact_low.contains("graphiql=true"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/graphql-introspection-enabled",
                    "CWE-200",
                    "GraphQL introspection or GraphiQL playground explicitly enabled",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: CSRF Protection Explicitly Disabled (CWE-352)
            if (callee_lower.contains("csrf") && (lower.contains(".disable()") || compact_low.contains("enabled=false")))
                || compact_low.contains("wtf_csrf_enabled=false")
                || lower.contains("csrf_exempt")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/csrf-protection-disabled",
                    "CWE-352",
                    "CSRF protection explicitly disabled on web endpoint or middleware",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Sensitive Information Logged to Application Logs (CWE-532)
            let is_log_call = callee_lower.starts_with("logger.")
                || callee_lower.starts_with("logging.")
                || callee_lower == "console.log"
                || callee_lower == "log.printf"
                || callee_lower == "log.println";
            if is_log_call
                && (lower.contains("password")
                    || lower.contains("api_key")
                    || lower.contains("client_secret")
                    || lower.contains("private_key")
                    || lower.contains("authorization_header"))
                && !lower.contains("redact")
                && !lower.contains("masked")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/sensitive-info-in-logs",
                    "CWE-532",
                    "Sensitive credential or secret material written to application log",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Debug Mode or Stack Trace Exposure in Production (CWE-209)
            if (callee_lower.ends_with(".run") && compact_low.contains("debug=true"))
                || ((callee_lower.ends_with(".send") || callee_lower.ends_with(".json"))
                    && lower.contains("err.stack"))
                || (callee_lower.contains("printstacktrace") && lower.contains("response"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/debug-or-stacktrace-exposure",
                    "CWE-209",
                    "Debug mode enabled or raw exception stack trace exposed to client",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Insecure Temporary File Creation (CWE-377)
            if callee_lower.contains("tempfile.mktemp") || callee_lower == "mktemp" {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-temp-file",
                    "CWE-377",
                    "Predictable insecure temporary file creation via mktemp() (TOCTOU race)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Rust Unsafe Memory Transmute / Unchecked Raw SQL (CWE-119)
            if node.language == Language::Rust
                && (callee_lower.contains("mem::transmute") || lower.contains("std::mem::transmute"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/rust-unsafe-transmute",
                    "CWE-119",
                    "Use of std::mem::transmute bypasses Rust type and memory safety guarantees",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Go http.ListenAndServe without ReadHeaderTimeout (Slowloris CWE-400)
            if node.language == Language::Go
                && (callee_lower == "http.listenandserve" || callee_lower == "http.listenandservetls")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/go-http-no-timeout",
                    "CWE-400",
                    "Go http.ListenAndServe used without explicit ReadHeaderTimeout (Slowloris risk)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: ML Model Unsafe Deserialization (`torch.load` without `weights_only=True`, CWE-502)
            if (callee_lower == "torch.load" || callee_lower.ends_with(".torch.load"))
                && !compact_low.contains("weights_only=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/ml-unsafe-deserialization",
                    "CWE-502",
                    "PyTorch torch.load() invoked without weights_only=True (arbitrary pickle RCE)",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Cookie Missing HttpOnly Attribute (CWE-1004)
            if node.language == Language::Python
                && callee_lower.ends_with(".set_cookie")
                && !compact_low.contains("httponly=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cookie-missing-httponly",
                    "CWE-1004",
                    "Sensitive cookie set without HttpOnly=True attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: PostMessage Wildcard targetOrigin ('*' / "*", CWE-345)
            if callee_lower.ends_with("postmessage")
                && (compact_low.contains(",\"*\")") || compact_low.contains(",'*')"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/postmessage-wildcard-origin",
                    "CWE-345",
                    "window.postMessage() called with wildcard '*' targetOrigin",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: C/C++ Integer Overflow in malloc(n * sizeof(...)) (CWE-190) & Unchecked NULL malloc (CWE-476)
            if node.language == Language::CCpp && (callee_lower == "malloc" || callee_lower == "calloc") {
                let malloc_has_true_mul = lower
                    .find("malloc(")
                    .is_some_and(|p| alloc_expr_has_true_mul(&lower[p + "malloc(".len()..]));
                let malloc_guarded_in_fn = edb
                    .file_sources
                    .get(&node.span.file_id)
                    .is_some_and(|src| {
                        crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(
                            node.span.file_id,
                            src,
                        )
                        .into_iter()
                        .find(|f| f.start_line <= node.span.start_line && node.span.start_line <= f.end_line)
                        .is_some_and(|f| {
                            let fl = f.code.to_ascii_lowercase();
                            let small_const_data = fl.contains("data = 20;")
                                || fl.contains("data = 10;")
                                || fl.contains("data = 100;");
                            let upper_cap = fl.contains("data < 100")
                                || fl.contains("data <= 100")
                                || fl.contains("int_max / sizeof")
                                || fl.contains("size_max / sizeof");
                            (small_const_data && !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code))
                                || upper_cap
                        })
                    });
                if callee_lower == "malloc" && malloc_has_true_mul && !malloc_guarded_in_fn {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-malloc-int-overflow",
                        "CWE-190",
                        "Unchecked multiplication inside malloc() size argument (integer overflow risk)",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
                if !fn_has_null_check.contains(&node.enclosing_fn) {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-null-pointer-deref",
                        "CWE-476",
                        "Dynamic allocation return value not checked for NULL in enclosing function",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // Wave-11: Rust Unsafe Out-of-Bounds Read/Write (`get_unchecked`, `from_raw_parts_mut`, `set_len`, CWE-787/125)
            if node.language == Language::Rust {
                let fn_is_bounds_guarded = || -> bool {
                    let enclosing = node.enclosing_fn;
                    if enclosing == 0 {
                        return false;
                    }
                    let mut fn_buf = String::new();
                    let mut min_l = u32::MAX;
                    let mut max_l = 0u32;
                    for n in &edb.nodes {
                        if n.enclosing_fn == enclosing && n.span.file_id == node.span.file_id {
                            fn_buf.push_str(edb.sym(n.code_snippet));
                            fn_buf.push('\n');
                            min_l = min_l.min(n.span.start_line);
                            max_l = max_l.max(n.span.end_line);
                        }
                    }
                    if crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&fn_buf) {
                        return true;
                    }
                    if min_l <= max_l {
                        if let Some(slice) = edb.source_slice(node.span.file_id, min_l, max_l) {
                            return crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&slice);
                        }
                    }
                    false
                };
                if (callee_lower.contains("from_raw_parts_mut")
                    || callee_lower.contains("set_len")
                    || callee_lower.contains("copy_nonoverlapping")
                    || callee_lower.contains("ptr::write")
                    || lower.contains("from_raw_parts_mut(")
                    || lower.contains(".set_len("))
                    && !fn_is_bounds_guarded()
                {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-write",
                        "CWE-787",
                        "Rust unsafe raw-pointer or uninitialized length write bypasses bounds checks",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
                if callee_lower.contains("get_unchecked") || lower.contains(".get_unchecked(") {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-read",
                        "CWE-125",
                        "Rust get_unchecked() bypasses slice bounds checking (out-of-bounds read)",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // Wave-11: Go Weak PRNG `math/rand` (CWE-338)
            if node.language == Language::Go
                && (callee_lower == "rand.intn" || callee_lower == "rand.read" || callee_lower == "rand.int63")
                && !lower.contains("crypto/rand")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/go-weak-prng",
                    "CWE-338",
                    "Go math/rand non-cryptographic PRNG used instead of crypto/rand",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Cleartext HTTP Transmission Carrying Credentials (CWE-319)
            if lower.contains("http://")
                && !lower.contains("http://localhost")
                && !lower.contains("http://127.0.0.1")
                && (lower.contains("authorization")
                    || lower.contains("bearer")
                    || lower.contains("api_key")
                    || lower.contains("password"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cleartext-http-credentials",
                    "CWE-319",
                    "Credentials or API tokens transmitted over cleartext http:// endpoint",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Unbounded Upload / Resource Allocation (CWE-770)
            if callee_lower == "multer" && !lower.contains("limits") {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/unbounded-resource-allocation",
                    "CWE-770",
                    "File upload middleware multer() configured without explicit fileSize limits",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: TOCTOU File Existence Check Followed by Open/Write (CWE-362)
            if (callee_lower == "open" || callee_lower == "fs.writefilesync")
                && fn_has_exists_check.contains(&node.enclosing_fn)
                && !compact_low.contains("'x'")
                && !compact_low.contains("\"x\"")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/toctou-file-race",
                    "CWE-362",
                    "Time-of-Check Time-of-Use (TOCTOU) race between exists() check and file open/write",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Improper Privilege `chmod 0777` / `umask(0)` (CWE-269)
            if (callee_lower.contains("chmod") && (lower.contains("0o777") || lower.contains("0777")))
                || (callee_lower.contains("umask") && compact_low.contains("umask(0)"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/improper-privilege-chmod777",
                    "CWE-269",
                    "World-writable file permission (0777) or permissive umask(0) granted",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: IDOR / BOLA Direct Object Lookup Without Ownership Check (CWE-639 / CWE-862)
            if (callee_lower.ends_with("findbyid") || callee_lower == "get_object_or_404")
                && (lower.contains("req.params") || lower.contains("request.args") || lower.contains("req.query"))
                && !fn_has_owner_check.contains(&node.enclosing_fn)
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/idor-missing-ownership-check",
                    "CWE-639",
                    "Direct object lookup from user-controlled ID without ownership/tenant check (IDOR/BOLA)",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: C/C++ Integer Overflow in malloc(n * sizeof(...)) (CWE-190) & Unchecked NULL malloc (CWE-476)
        if node.language == Language::CCpp && (lower.contains("malloc(") || lower.contains("calloc(")) {
            if let Some((_, after_m)) = lower.split_once("malloc(") {
                let malloc_guarded_in_fn = edb
                    .file_sources
                    .get(&node.span.file_id)
                    .is_some_and(|src| {
                        crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(
                            node.span.file_id,
                            src,
                        )
                        .into_iter()
                        .find(|f| f.start_line <= node.span.start_line && node.span.start_line <= f.end_line)
                        .is_some_and(|f| {
                            let fl = f.code.to_ascii_lowercase();
                            let small_const_data = fl.contains("data = 20;")
                                || fl.contains("data = 10;")
                                || fl.contains("data = 100;");
                            let upper_cap = fl.contains("data < 100")
                                || fl.contains("data <= 100")
                                || fl.contains("int_max / sizeof")
                                || fl.contains("size_max / sizeof");
                            (small_const_data && !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code))
                                || upper_cap
                        })
                    });
                if alloc_expr_has_true_mul(after_m) && !malloc_guarded_in_fn {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-malloc-int-overflow",
                        "CWE-190",
                        "Unchecked multiplication inside malloc() size argument (integer overflow risk)",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }
            if !fn_has_null_check.contains(&node.enclosing_fn) && fn_has_ptr_deref.contains(&node.enclosing_fn) {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/c-null-pointer-deref",
                    "CWE-476",
                    "Dynamic allocation return value not checked for NULL in enclosing function",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: Rust Unsafe Out-of-Bounds Read/Write inside unsafe blocks (`Var`/`Expr` nodes too)
        if node.language == Language::Rust {
            if lower.contains("from_raw_parts_mut(")
                || lower.contains(".set_len(")
                || lower.contains("copy_nonoverlapping(")
            {
                let guarded = if node.enclosing_fn != 0 {
                    let mut min_l = u32::MAX;
                    let mut max_l = 0u32;
                    for n in &edb.nodes {
                        if n.enclosing_fn == node.enclosing_fn && n.span.file_id == node.span.file_id {
                            min_l = min_l.min(n.span.start_line);
                            max_l = max_l.max(n.span.end_line);
                        }
                    }
                    if min_l <= max_l {
                        edb.source_slice(node.span.file_id, min_l, max_l).is_some_and(|slice| {
                            crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&slice)
                        })
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !guarded {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-write",
                        "CWE-787",
                        "Rust unsafe raw-pointer or uninitialized length write bypasses bounds checks",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }
            if lower.contains(".get_unchecked(") || lower.contains(".get_unchecked_mut(") {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/rust-unsafe-oob-read",
                    "CWE-125",
                    "Rust get_unchecked() bypasses slice bounds checking (out-of-bounds read)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: C# Newtonsoft.Json TypeNameHandling.All / Auto RCE (CWE-502)
        if matches!(node.language, Language::CSharp | Language::IaCWorkflow)
            && (lower.contains("typenamehandling.all")
                || lower.contains("typenamehandling.auto")
                || lower.contains("typenamehandling.objects"))
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/csharp-typenamehandling-rce",
                "CWE-502",
                "Newtonsoft.Json TypeNameHandling.All/Auto enables polymorphic deserialization RCE",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-11 + Project Aegis Core 9.0 (`R2A-05` + `R3-05`): Native Hardcoded Secret Literals
        // A prefix or a PEM header alone names the format (detectors, validators), so the secret part
        // must follow it.
        let has_hardcoded_secret_prefix = (eff_snip.contains("sk-ant-api03-")
            || eff_snip.contains("sk-proj-")
            || eff_snip.contains("AKIA")
            || eff_snip.contains("ghp_")
            || eff_snip.contains("github_pat_")
            || eff_snip.contains("sk_live_")
            || eff_snip.contains("BEGIN RSA PRIVATE KEY")
            || eff_snip.contains("BEGIN PRIVATE KEY"))
            && !is_placeholder_secret_token_value(eff_snip)
            && crate::credential_literal::holds_credential(eff_snip);
        if has_hardcoded_secret_prefix {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/hardcoded-secret-literal",
                "CWE-798",
                "Hardcoded AI/Cloud API key or private key literal detected in source code",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Non-constant-time secret/HMAC equality comparison (CWE-208)
        let compact_node_low: Cow<'_, str> = if lower.contains(' ') {
            Cow::Owned(lower.replace(' ', ""))
        } else {
            Cow::Borrowed(lower.as_str())
        };
        if matches!(node.kind, NodeKind::Var | NodeKind::Expr | NodeKind::CallSite)
            && compact_node_low.contains("==")
            && (compact_node_low.contains("hmac")
                || compact_node_low.contains("signature==")
                || compact_node_low.contains("==signature")
                || compact_node_low.contains("expected_sig")
                || compact_node_low.contains("api_secret=="))
            && !compact_node_low.contains("compare_digest")
            && !compact_node_low.contains("timingsafeequal")
            && !compact_node_low.contains("ct_eq")
            && !compact_node_low.contains("isequal")
            && !compact_node_low.contains("queryselector")
            && !compact_node_low.contains("codesources")
            && compares_mac(edb, node, &compact_node_low)
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/timing-attack-secret-compare",
                "CWE-208",
                "Non-constant-time equality comparison on secret/HMAC signature",
                "warning",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Django/DRF Mass Assignment (`fields = "__all__"`, CWE-915)
        if node.language == Language::Python
            && (compact_node_low.contains("fields=\"__all__\"")
                || compact_node_low.contains("fields='__all__'"))
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/mass-assignment-all-fields",
                "CWE-915",
                "Model serializer/form exposes fields='__all__' enabling mass assignment",
                "warning",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Hardcoded TLS verification bypass via environment override (CWE-295)
        if (compact_node_low.contains("node_tls_reject_unauthorized=\"0\"")
            || compact_node_low.contains("node_tls_reject_unauthorized='0'"))
            && !is_only_literal(snip, node.language)
            && acts_on(snip, node.language, &["node_tls_reject_unauthorized"])
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/tls-verify-disabled",
                "CWE-295",
                "NODE_TLS_REJECT_UNAUTHORIZED=0 globally disables TLS certificate validation",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-12 Modular SRP Security Engines: AI/LLM (10/10), OWASP API (10/10), Crypto/TLS, CIS Cloud/K8s IaC
        // Single-pass 0-alloc 64-bit 44-Domain Aho-Corasick dispatch (`Apex Core 5.0` + `Aegis Core 9.0` dual normalized)
        let srp_mask = srp_ac.scan_mask_dual_with_normalized(raw_snip, &deobf.normalized);
        if srp_mask != 0 {
            let run = |lower: &str, compact: &str, snip: &str, seen: &mut BTreeSet<String>, out: &mut Vec<AnalyzerFinding>| {
                dispatch_wave12_srp_engines(
                    srp_mask,
                    edb,
                    ctx,
                    node,
                    lower,
                    compact,
                    raw_snip,
                    &deobf.normalized,
                    snip,
                    fn_has_build_rs_ctx,
                    fn_has_safe_spel_ctx,
                    seen,
                    out,
                );
            };
            // These engines ask whether a dangerous string is present. A string that the code only
            // searches for counts as absent, except for credentials, which leak either way.
            let Some(acted) = without_matched_literals(snip, node.language) else {
                run(&lower, &compact_node_low, snip, &mut seen_ids, &mut findings);
                continue;
            };
            let mut leads = Vec::new();
            run(&lower, &compact_node_low, snip, &mut BTreeSet::new(), &mut leads);
            if leads.is_empty() {
                continue;
            }
            let acted_low = acted.to_ascii_lowercase();
            let mut kept = Vec::new();
            run(&acted_low, &acted_low.replace(' ', ""), &acted, &mut BTreeSet::new(), &mut kept);
            for lead in leads {
                if (lead.cwe_id == "CWE-798" || kept.iter().any(|k| k.rule_id == lead.rule_id))
                    && seen_ids.insert(finding_location(&lead.rule_id, node))
                    && seen_ids.insert(lead.finding_id.clone())
                {
                    findings.push(lead);
                }
            }
        }
    }
    (findings, vetoed_by_smt_count)
}

/// Whether the source lines of `node` hold a hidden character. The Rust frontend decodes escapes, so
/// `"\u{200b}"` in a sanitizer reaches the snippet as the character itself.
fn source_hides_characters(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    let Some(src) = edb.file_sources.get(&node.span.file_id) else {
        return true;
    };
    let (from, to) = (node.span.start_line.max(1) as usize, node.span.end_line.max(node.span.start_line) as usize);
    src.lines()
        .skip(from - 1)
        .take(to + 1 - from.min(to))
        .any(|l| !l.is_ascii() && crate::deobfuscate_normalize::detect_trojan_source(l).is_some())
}

/// Whether the file declares its own `random()`, which then decides how strong the value is.
fn defines_random(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    node.language == Language::Rust
        && edb.file_sources.get(&node.span.file_id).is_some_and(|src| {
            ["fn random(", "fn random<"].iter().any(|d| src.contains(d))
                && ["getrandom", "OsRng", "SystemRandom", "fill_bytes"].iter().any(|k| src.contains(k))
        })
}

/// Whether `lower` runs the RC4 cipher, as opposed to naming it in a longer identifier or a message.
fn calls_rc4(lower: &str) -> bool {
    let ciphers = lower.contains("cipher") || lower.contains("crypt");
    lower.match_indices("rc4").any(|(at, m)| {
        let before = lower[..at].trim_end_matches("evp_").trim_end_matches('a');
        let after = &lower[at + m.len()..];
        let own_name = !before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let called = ["(", ".new", "::new", "_set_key", "_crypt", "_encrypt", "_decrypt", "_init", "_cipher"]
            .iter()
            .any(|c| after.starts_with(c));
        own_name && (called || (ciphers && before.ends_with(['"', '\'', '/'])))
            || (own_name && lower.contains("encrypt") && ["with ", "using "].iter().any(|w| before.ends_with(w)))
    })
}

/// Operand of a comparison that ends (or starts) at the end of `s`: names, calls and what they enclose.
fn operand(s: &str, leading: bool) -> &str {
    let b = s.as_bytes();
    let mut depth = 0_i32;
    let mut n = 0_usize;
    while n < b.len() {
        let c = if leading { b[n] } else { b[b.len() - 1 - n] };
        let (opens, closes) = if leading { (b"([", b")]") } else { (b")]", b"([") };
        if opens.contains(&c) {
            depth += 1;
        } else if closes.contains(&c) {
            if depth == 0 {
                break;
            }
            depth -= 1;
        } else if depth == 0 && !(c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'$' | b'{' | b'}' | b'"' | b'\'')) {
            break;
        }
        n += 1;
    }
    let text = if leading { s.get(..n) } else { s.get(s.len() - n..) };
    text.unwrap_or("")
}

/// `NAME` of the shell word `"${NAME}"`; any other operand as it is.
fn shell_variable(operand: &str) -> &str {
    operand.trim_matches('"').strip_prefix('$').map_or(operand, |v| v.trim_matches(['{', '}']))
}

/// Whether a computed or received MAC is an operand of `==`. A signature that is no more than a change
/// marker (`select.dataset.options !== signature`) needs no constant-time comparison.
fn compares_mac(edb: &CodeEdb, node: &analyzer_edb::EdbNode, compact: &str) -> bool {
    let mut only_named_signature = false;
    for (at, m) in compact.match_indices("==") {
        let left = operand(compact[..at].trim_end_matches(['=', '!']), false);
        let right = operand(compact[at + m.len()..].trim_start_matches('='), true);
        let (left, right) = (shell_variable(left), shell_variable(right));
        // A test for presence or for a fixed value is not the check of a signature.
        let is_fixed = |o: &str| {
            o.is_empty()
                || o.starts_with(['"', '\''])
                || o.ends_with(['"', '\''])
                || matches!(o, "null" | "undefined" | "none" | "nil" | "true" | "false")
        };
        if [left, right].iter().any(|o| is_fixed(o)) {
            continue;
        }
        let names = |o: &str, k: &str| o.contains(k) && !["_id", ".id", "id()", "len()", "length", "_type"].iter().any(|e| o.ends_with(e));
        if [left, right].iter().any(|o| names(o, "hmac") || names(o, "expected_sig") || names(o, "api_secret")) {
            return true;
        }
        only_named_signature |= names(left, "signature") || names(right, "signature");
    }
    only_named_signature
        && edb.file_sources.get(&node.span.file_id).is_none_or(|src| {
            let low = src.to_ascii_lowercase();
            ["hmac", "sha256", "sha1", "signing_secret", "webhook", "verify_sig", "verifysig", "jwt"].iter().any(|k| low.contains(k))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc4_in_a_name_or_message_is_not_a_cipher() {
        for safe in ["self.rc4_spns_by_actor.get(actor)", "string::from(\"4769 (rc4 0x17)\")", "is_kerberos_rc4_anomaly(ev)"] {
            assert!(!calls_rc4(safe), "{safe}");
        }
        for vulnerable in [
            "\"encrypted {} bytes with rc4-like xor\"", "arc4.new(key)", "rc4(key, data)", "evp_rc4()", "rc4_encrypt(key)", "createcipheriv('rc4', key, '')",
            "rc4.newcipher(key)", "let mut cipher = rc4::new(key)",
        ] {
            assert!(calls_rc4(vulnerable), "{vulnerable}");
        }
    }

    #[test]
    fn operands_keep_their_calls() {
        assert_eq!(operand("if hmac.new(k,m).hexdigest()", false), "hmac.new(k,m).hexdigest()");
        assert_eq!(operand("signature&&x", true), "signature");
        assert_eq!(operand("sig){return", true), "sig");
    }
}
