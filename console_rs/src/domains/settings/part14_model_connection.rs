// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! AI models that already exist in Azure: which ones this service sees, whether it can call them, and
//! which one chat uses.

use super::part11_environment_settings::save_environment_setting;
use super::*;
use crate::repos::model_provision_executor::{
    collect_t1_probe_candidates, grant_command, MODEL_USER_ROLE,
};
use fdai_contracts::runtime_settings::{self, MENU_MODELS_KEY};
use fdai_http_runtime::model_provisioning::{
    is_permission_error, AzureAuthMode, CognitiveAccountInfo, ExistingDeployment, LatencyProbeSample,
};
use fdai_http_runtime::{AzureOpenAiConfig, KeylessAzureAdapter};

const PANEL: &str = "settings-models";
const RECORD_PREFIX: &str = "settings:models:deployment:";
const ENDPOINT: &str = "AZURE_OPENAI_ENDPOINT";
const DEPLOYMENT: &str = "AZURE_OPENAI_DEPLOYMENT_NAME";
const MAX_ACCOUNTS: usize = 12;
/// A sign-in token goes to no other host.
const AZURE_AI_HOSTS: [&str; 3] =
    [".openai.azure.com", ".cognitiveservices.azure.com", ".services.ai.azure.com"];

/// How this service signs in to Azure, and the token of a person when the caller sent one for Azure.
///
/// The sign-in token of the console is for the console and Azure refuses it, so it is not used. A
/// deployed console has no Azure CLI, so "my Azure sign-in" can only mean the managed identity there.
pub(super) fn azure_access(headers: &HeaderMap, requested: Option<&str>) -> (AzureAuthMode, Option<String>) {
    azure_access_in(headers, requested, runtime_settings::is_deployed_venue())
}

fn azure_access_in(
    headers: &HeaderMap,
    requested: Option<&str>,
    deployed: bool,
) -> (AzureAuthMode, Option<String>) {
    let bearer = headers
        .get("x-fdai-arm-bearer")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let mode = AzureAuthMode::parse(requested.unwrap_or("auto"));
    if deployed && bearer.is_none() && mode == AzureAuthMode::SignedInUser {
        return (AzureAuthMode::FdaiExecutionIdentity, None);
    }
    (mode, bearer)
}

/// Why a model cannot be used, in the words of the screen.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    status: StatusCode,
    code: &'static str,
    ko: String,
    en: String,
    command: Option<String>,
}

impl Refusal {
    fn new(status: StatusCode, code: &'static str, ko: impl Into<String>, en: impl Into<String>) -> Self {
        Self { status, code, ko: ko.into(), en: en.into(), command: None }
    }

    fn with_command(mut self, command: Option<String>) -> Self {
        self.command = command;
        self
    }

    pub(super) fn response(self) -> Response {
        settings_json_response(
            self.status,
            json!({
                "error": self.code,
                "message": self.en,
                "message_ko": self.ko,
                "message_en": self.en,
                "grant_command": self.command,
                "domain": "settings",
                "panel": PANEL,
                "persisted": false
            }),
        )
    }

    /// The same words for a list that stays readable.
    pub(super) fn notice(self) -> Value {
        json!({ "code": self.code, "message_ko": self.ko, "message_en": self.en, "grant_command": self.command })
    }
}

/// No account: the console cannot create one, because its identity has rights on accounts only.
pub(super) fn no_account() -> Refusal {
    Refusal::new(
        StatusCode::CONFLICT,
        "no_ai_account",
        "콘솔이 볼 수 있는 Azure AI 계정이 없습니다. Lifecycle Hub에서 이 설치를 업데이트하면 계정과 채팅 모델을 만듭니다. 이미 만든 계정이 있으면 그 계정에서 콘솔의 관리 ID에 'Cognitive Services OpenAI User' 역할을 주세요.",
        "The console sees no Azure AI account. Update this installation in the Lifecycle Hub to create an account and a chat model. If you already have an account, give the managed identity of the console the role 'Cognitive Services OpenAI User' on it.",
    )
    .with_command(grant_command(MODEL_USER_ROLE, "<AI-ACCOUNT-RESOURCE-ID>"))
}

/// Azure did not answer a list. `account` is known when only its models are unreadable.
pub(super) fn azure_unreadable(error: &str, account: Option<&CognitiveAccountInfo>) -> Refusal {
    if is_permission_error(error) {
        let scope = account.map_or("<AI-ACCOUNT-RESOURCE-ID>", |a| a.id.as_str());
        return Refusal::new(
            StatusCode::CONFLICT,
            "azure_read_denied",
            "콘솔이 Azure AI 계정을 읽을 권한이 없습니다. Azure 관리자가 계정에 'Cognitive Services OpenAI User' 역할을 주면 됩니다.",
            "The console may not read the Azure AI account. An Azure administrator can give it the role 'Cognitive Services OpenAI User' on the account.",
        )
        .with_command(grant_command(MODEL_USER_ROLE, scope));
    }
    let detail: String = error.chars().take(200).collect();
    Refusal::new(
        StatusCode::BAD_GATEWAY,
        "azure_unavailable",
        format!("Azure에서 목록을 읽지 못했습니다. 잠시 뒤 다시 시도하세요. ({detail})"),
        format!("The list could not be read from Azure. Try again in a moment. ({detail})"),
    )
}

#[derive(Clone, Debug)]
struct Located {
    model: ExistingDeployment,
    endpoint: String,
    account: Option<CognitiveAccountInfo>,
}

struct Azure {
    adapter: KeylessAzureAdapter,
    mode: AzureAuthMode,
    bearer: Option<String>,
}

impl Azure {
    fn new(headers: &HeaderMap, requested: Option<&str>) -> Result<Self, Refusal> {
        let (mode, bearer) = azure_access(headers, requested);
        let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| azure_unreadable(e, None))?;
        Ok(Self { adapter, mode, bearer })
    }

    /// Every deployment in the accounts that this service sees, and the accounts it could not read.
    async fn deployments(&self) -> Result<(Vec<Located>, Vec<Refusal>), Refusal> {
        let bearer = self.bearer.as_deref();
        let signed_in = self.adapter.preflight_auth(self.mode, bearer).await;
        if !signed_in.management_token_ok {
            return Err(azure_unreadable(&signed_in.detail, None));
        }
        let Some(subscription) = signed_in.subscription_id else {
            return Err(no_account());
        };
        let accounts = self
            .adapter
            .discover_cognitive_accounts(&subscription, self.mode, bearer)
            .await
            .map_err(|e| azure_unreadable(&e, None))?;
        if accounts.is_empty() {
            return Err(no_account());
        }
        let reads = accounts.into_iter().take(MAX_ACCOUNTS).map(|account| async {
            let models =
                self.adapter.list_existing_deployments(&subscription, &account, self.mode, bearer).await;
            (account, models)
        });
        let (mut found, mut unread) = (Vec::new(), Vec::new());
        for (account, models) in futures_util::future::join_all(reads).await {
            match models {
                Ok(models) => found.extend(models.into_iter().map(|model| Located {
                    model,
                    endpoint: account.endpoint.clone(),
                    account: Some(account.clone()),
                })),
                Err(e) => unread.push(azure_unreadable(&e, Some(&account))),
            }
        }
        Ok((found, unread))
    }

    async fn probe(&self, located: &Located) -> LatencyProbeSample {
        let config = AzureOpenAiConfig {
            endpoint: located.endpoint.clone(),
            deployment: located.model.deployment_name.clone(),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok(),
        };
        self.adapter.probe_deployment_latency(&config, self.mode).await
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct AzureDeploymentsQuery {
    auth_mode: Option<String>,
}

/// The models that can be registered.
pub(super) async fn api_settings_models_azure_deployments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AzureDeploymentsQuery>,
) -> Response {
    let listed = match Azure::new(&headers, query.auth_mode.as_deref()) {
        Ok(azure) => azure.deployments().await,
        Err(refusal) => Err(refusal),
    };
    let (found, notices, measured) = match listed {
        Ok((found, unread)) => (found, unread, true),
        Err(refusal) => (Vec::new(), vec![refusal], false),
    };
    let registered = registered_models(&state).await;
    let rows: Vec<Value> = found
        .iter()
        .map(|item| {
            let known = registered.iter().any(|r| {
                text(r, "deployment_name") == item.model.deployment_name && same_address(text(r, "endpoint"), &item.endpoint)
            });
            json!({
                "deployment": item.model,
                "account": item.account.as_ref().map(|a| &a.name),
                "location": item.account.as_ref().map(|a| &a.location),
                "registered": known,
                "roles": roles_for(&item.model),
            })
        })
        .collect();
    let status = if measured { "measured" } else { "not-measured" };
    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": PANEL,
            "source": "azure-arm-live",
            "measurement_status": status,
            "measurement_state": status,
            "deployments": rows,
            "notices": notices.into_iter().map(Refusal::notice).collect::<Vec<_>>()
        }),
    )
}

/// The uses that fit a model. A model that writes no text cannot answer in chat.
fn roles_for(model: &ExistingDeployment) -> &'static [&'static str] {
    match model.tier.as_str() {
        "T1-embedding" => &["t1.embedding"],
        "T1" => &["t1.narrator", "t1.judge", "t1.vision", "t2.reasoner.primary", "t2.reasoner.verifier"],
        "T2" => &["t2.reasoner.primary", "t2.reasoner.verifier", "t1.narrator", "t1.judge", "t1.vision"],
        _ => &[],
    }
}

/// `https://name.openai.azure.com` for an address of Azure AI, else `None`.
fn azure_ai_address(raw: &str) -> Option<String> {
    let uri: Uri = raw.trim().parse().ok()?;
    let host = uri.host()?.to_ascii_lowercase();
    let safe = uri.scheme_str() == Some("https")
        && uri.port().is_none()
        && !raw.contains('@')
        && AZURE_AI_HOSTS.iter().any(|suffix| host.strip_suffix(suffix).is_some_and(|n| !n.is_empty()));
    safe.then(|| format!("https://{host}"))
}

fn same_address(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/').eq_ignore_ascii_case(b.trim().trim_end_matches('/'))
}

fn text<'a>(record: &'a Value, key: &str) -> &'a str {
    record.get(key).and_then(Value::as_str).map_or("", str::trim)
}

/// Finds the deployment that the request names.
fn choose(found: Vec<Located>, unread: Vec<Refusal>, name: &str, account: &str) -> Result<Located, Refusal> {
    let mut hits: Vec<Located> = found
        .into_iter()
        .filter(|item| item.model.deployment_name.eq_ignore_ascii_case(name))
        .filter(|item| account.is_empty() || item.account.as_ref().is_some_and(|a| a.name.eq_ignore_ascii_case(account)))
        .collect();
    if hits.len() > 1 {
        return Err(Refusal::new(
            StatusCode::CONFLICT,
            "deployment_ambiguous",
            format!("'{name}' 배포가 여러 계정에 있습니다. 목록에서 계정이 맞는 것을 고르세요."),
            format!("Several accounts have a deployment '{name}'. Choose the one in the right account."),
        ));
    }
    match hits.pop() {
        Some(hit) if hit.model.state.eq_ignore_ascii_case("Succeeded") => Ok(hit),
        Some(hit) => Err(Refusal::new(
            StatusCode::CONFLICT,
            "deployment_not_ready",
            format!("'{name}' 배포가 아직 준비되지 않았습니다 (Azure 상태 {}). 준비된 뒤 등록하세요.", hit.model.state),
            format!("The deployment '{name}' is not ready (Azure state {}). Register it when it is.", hit.model.state),
        )),
        // The model can be in an account that nobody could read.
        None => Err(unread.into_iter().next().unwrap_or_else(|| {
            Refusal::new(
                StatusCode::NOT_FOUND,
                "deployment_not_found",
                format!("Azure에서 '{name}' 배포를 찾지 못했습니다. 이름을 확인하거나 Azure에서 먼저 만드세요."),
                format!("Azure has no deployment '{name}'. Check the name, or create it in Azure first."),
            )
        })),
    }
}

/// A model that this service cannot call must not be registered. A busy model can.
fn callable(sample: &LatencyProbeSample, account: Option<&CognitiveAccountInfo>) -> Result<bool, Refusal> {
    if sample.ok {
        return Ok(true);
    }
    match sample.status_code {
        Some(401 | 403) if !runtime_settings::is_deployed_venue() => Err(Refusal::new(
            StatusCode::CONFLICT,
            "model_call_denied",
            "모델은 있지만 지금 로그인한 Azure 계정으로는 호출할 수 없습니다. 구독 소유자에게도 따로 'Cognitive Services OpenAI User' 역할이 필요합니다. 역할은 몇 분 뒤 적용됩니다.",
            "The model exists, but the Azure account that is signed in may not call it. Even an owner of the subscription needs the role 'Cognitive Services OpenAI User'. The role applies after a few minutes.",
        )
        .with_command(grant_command(MODEL_USER_ROLE, account.map_or("<AI-ACCOUNT-RESOURCE-ID>", |a| a.id.as_str())))),
        Some(401 | 403) => Err(Refusal::new(
            StatusCode::CONFLICT,
            "model_call_denied",
            "모델은 있지만 콘솔이 호출할 권한이 없습니다. Azure 관리자가 이 계정에서 콘솔, Operator, Core의 관리 ID에 'Cognitive Services OpenAI User' 역할을 주면 됩니다. 역할은 몇 분 뒤 적용됩니다.",
            "The model exists, but the console may not call it. An Azure administrator can give the managed identities of the console, the Operator and the Core the role 'Cognitive Services OpenAI User' on this account. The role applies after a few minutes.",
        )
        .with_command(grant_command(MODEL_USER_ROLE, account.map_or("<AI-ACCOUNT-RESOURCE-ID>", |a| a.id.as_str())))),
        Some(404) => Err(Refusal::new(
            StatusCode::NOT_FOUND,
            "model_not_answering",
            "이 주소에 그 배포가 없습니다. 방금 만들었으면 몇 분 뒤 다시 시도하세요.",
            "This address has no such deployment. If you just created it, try again in a few minutes.",
        )),
        Some(_) => Ok(false),
        None => {
            let detail: String = sample.error.as_deref().unwrap_or("no answer").chars().take(160).collect();
            Err(Refusal::new(
                StatusCode::BAD_GATEWAY,
                "model_unreachable",
                format!("콘솔에서 이 모델에 연결하지 못했습니다. 계정이 비공개이면 이 설치의 네트워크에 Private Endpoint와 DNS가 필요합니다. ({detail})"),
                format!("The console could not connect to this model. A private account needs a private endpoint and DNS in the network of this installation. ({detail})"),
            ))
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ModelDeploymentCreateRequest {
    pub(super) deployment_name: String,
    pub(super) capability_role: String,
    /// The account that the list showed.
    account: Option<String>,
    /// An address for a model that the list does not show, such as one in another subscription.
    endpoint: Option<String>,
    auth_mode: Option<String>,
    publisher: Option<String>,
    pub(super) family: Option<String>,
    pub(super) tier: Option<String>,
    pub(super) sku: Option<String>,
    pub(super) capacity_tpm: Option<u64>,
}

fn bad_request(code: &'static str, ko: &str, en: &str) -> Refusal {
    Refusal::new(StatusCode::BAD_REQUEST, code, ko, en)
}

/// The facts that the request states. Azure replaces them when the model is in a readable account.
fn stated(req: &ModelDeploymentCreateRequest) -> Result<ExistingDeployment, Refusal> {
    let given = |raw: &Option<String>| raw.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let name = req.deployment_name.trim();
    let family = given(&req.family).unwrap_or_else(|| name.to_string());
    let clean = |raw: &str| {
        !raw.is_empty()
            && raw.len() <= MAX_ID_LEN
            && raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
            && !contains_secret_pattern(raw)
    };
    if !clean(name) {
        return Err(bad_request(
            "invalid_deployment_name",
            "배포 이름에는 영문, 숫자와 . _ : - 만 쓸 수 있습니다.",
            "Deployment name allows only ASCII letters, digits, and ._:- characters.",
        ));
    }
    if !clean(&family) {
        let refusal = bad_request(
            "invalid_model_family",
            "모델 이름이 올바르지 않습니다.",
            "The model name is not valid.",
        );
        return Err(refusal);
    }
    let publisher = given(&req.publisher).unwrap_or_else(|| String::from("OpenAI"));
    let Some(publisher) = ALLOWED_MODEL_PUBLISHERS.iter().find(|p| p.eq_ignore_ascii_case(&publisher)) else {
        return Err(bad_request(
            "invalid_model_publisher",
            "지원하는 공급사가 아닙니다.",
            "Select an allowed AI model provider (OpenAI, Anthropic, Google, xAI, Mistral, Azure-Foundry).",
        ));
    };
    if !ALLOWED_MODEL_ROLES.contains(&req.capability_role.trim()) {
        let refusal = bad_request(
            "invalid_capability_role",
            "쓰는 곳을 고르세요.",
            "Select an allowed model capability_role.",
        );
        return Err(refusal);
    }
    let default_tier = if req.capability_role.trim().starts_with("t2.") { "T2" } else { "T1" };
    let tier = given(&req.tier).unwrap_or_else(|| String::from(default_tier));
    let Some(tier) = ALLOWED_MODEL_TIERS.iter().find(|t| t.eq_ignore_ascii_case(&tier)) else {
        let refusal = bad_request(
            "invalid_model_tier",
            "모델 종류가 올바르지 않습니다.",
            "Model tier must be T1 or T2.",
        );
        return Err(refusal);
    };
    let sku = given(&req.sku).unwrap_or_else(|| String::from("GlobalStandard"));
    if !ALLOWED_MODEL_SKUS.contains(&sku.as_str()) {
        let refusal = bad_request(
            "invalid_model_sku",
            "요금 등급이 올바르지 않습니다.",
            "Select an allowed SKU.",
        );
        return Err(refusal);
    }
    let capacity_tpm = req.capacity_tpm.unwrap_or(100_000);
    if !(1_000..=10_000_000).contains(&capacity_tpm) {
        return Err(bad_request(
            "invalid_capacity_tpm",
            "분당 토큰 한도는 1,000에서 10,000,000 사이여야 합니다.",
            "Tokens-per-minute (TPM) limit must be between 1,000 and 10,000,000.",
        ));
    }
    Ok(ExistingDeployment {
        deployment_name: name.to_string(),
        publisher: (*publisher).to_string(),
        family,
        version: String::new(),
        sku,
        capacity_tpm,
        tier: (*tier).to_string(),
        state: String::from("Succeeded"),
    })
}

/// Finds the model in Azure and calls it once. The second value tells if it replied.
async fn verified(
    headers: &HeaderMap,
    req: &ModelDeploymentCreateRequest,
    stated: &ExistingDeployment,
) -> Result<(Located, Option<bool>), Refusal> {
    let azure = Azure::new(headers, req.auth_mode.as_deref())?;
    let role = req.capability_role.trim();
    let address = req.endpoint.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let located = if let Some(raw) = address {
        let endpoint = azure_ai_address(raw).ok_or_else(|| {
            bad_request(
                "invalid_ai_address",
                "Azure AI 계정의 주소를 입력하세요. 예: https://my-account.openai.azure.com",
                "Enter the address of an Azure AI account, such as https://my-account.openai.azure.com",
            )
        })?;
        Located { model: stated.clone(), endpoint, account: None }
    } else {
        let (found, unread) = azure.deployments().await?;
        let hit = choose(found, unread, &stated.deployment_name, req.account.as_deref().unwrap_or("").trim())?;
        if !roles_for(&hit.model).contains(&role) {
            return Err(Refusal::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "role_does_not_fit",
                format!("'{}' 모델은 고른 곳에 쓸 수 없습니다. 쓰는 곳을 바꾸세요.", hit.model.family),
                format!("The model '{}' does not fit the chosen use. Choose another use.", hit.model.family),
            ));
        }
        hit
    };
    // Only a model that answers this call form can be tried. The others are registered as Azure lists them.
    let can_try = role != "t1.embedding" && answers_chat_form(&located.model.publisher);
    if !can_try {
        return Ok((located, None));
    }
    let answered = callable(&azure.probe(&located).await, located.account.as_ref())?;
    Ok((located, Some(answered)))
}

pub(super) async fn api_settings_models_deployment_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentCreateRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("models", status, code),
    };
    let stated = match stated(&req) {
        Ok(stated) => stated,
        Err(refusal) => return refusal.response(),
    };
    if !state.db.settings_mutations_allowed() {
        let located = Located { model: stated, endpoint: String::new(), account: None };
        let measured = if state.db.is_configured() { "measured" } else { "not-measured" };
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
                "domain": "settings",
                "panel": PANEL,
                "measurement_status": measured,
                "measurement_state": measured,
                "validated": true,
                "persisted": false,
                "execution_authority": false,
                "deployment": record_of(&located, &req, None)
            }),
        );
    }
    let (located, answered) = match verified(&headers, &req, &stated).await {
        Ok(checked) => checked,
        Err(refusal) => return refusal.response(),
    };
    let record = record_of(&located, &req, answered);
    let idem = extract_idempotency_key(&headers, "settings-models-deployment-create");
    let key = format!("{RECORD_PREFIX}{}", text(&record, "deployment_id"));
    let saved = state
        .db
        .execute_audited_kv_mutation(&key, &record.to_string(), &actor, "settings.models.deployment_create", &idem)
        .await;
    let receipt = match saved {
        Ok(receipt) => receipt,
        Err(error) => return settings_persistence_failure(PANEL, &error),
    };
    // Without any model, chat returns a fixed text only. A connected model changes only when a person says so.
    let mut chat_connected = false;
    if req.capability_role.trim() == "t1.narrator" && AzureOpenAiConfig::from_env().is_none() {
        let name = &located.model.deployment_name;
        if let Err(response) = use_for_chat(&state, name, Some(&located.endpoint), &actor, &idem).await {
            return *response;
        }
        // A console outside Azure keeps the model of its own environment.
        chat_connected = AzureOpenAiConfig::from_env().is_some();
    }
    // The model was chosen before it was registered.
    let spec = format!("{}:{}", located.model.publisher, located.model.family);
    for role in [&ANALYSIS, &CHECK] {
        let chosen = runtime_settings::menu_value(MENU_MODELS_KEY, &format!("/{}", role.choice));
        if chosen.as_ref().and_then(Value::as_str).is_some_and(|c| c.eq_ignore_ascii_case(&spec)) {
            if let Err(response) = use_for_deep(&state, role, &spec, &actor, &idem).await {
                return *response;
            }
        }
    }
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "postgres-direct",
            "domain": "settings",
            "panel": PANEL,
            "measurement_status": "measured",
            "measurement_state": "measured",
            "validated": true,
            "persisted": true,
            "execution_authority": false,
            "answered": answered,
            "chat_connected": chat_connected,
            "db_receipt": receipt,
            "deployment": record
        }),
    )
}

/// The saved record. One deployment keeps one record, so a second registration updates it.
fn record_of(located: &Located, req: &ModelDeploymentCreateRequest, answered: Option<bool>) -> Value {
    let model = &located.model;
    let host = located.endpoint.trim_start_matches("https://").split('.').next().unwrap_or_default();
    let account = located.account.as_ref().map_or(host, |a| a.name.as_str());
    let tier = if model.tier == "T2" { "T2" } else { "T1" };
    json!({
        "deployment_id": sanitize_kv_segment(&format!("custom-{}-{account}", model.deployment_name)),
        "publisher": model.publisher,
        "family": model.family,
        "version": model.version,
        "deployment_name": model.deployment_name,
        "tier": tier,
        "capability_role": req.capability_role.trim(),
        "sku": model.sku,
        "capacity_tpm": model.capacity_tpm,
        "endpoint": located.endpoint,
        "account_name": account,
        "resource_group": located.account.as_ref().map(|a| &a.resource_group),
        "answered": answered,
        "auth_mode": "managed_identity",
        "secrets_exposed": false,
        "execution_authority": false,
        "console_direct_activation_blocked": true
    })
}

/// The registered and created models that are still in the list.
async fn registered_models(state: &AppState) -> Vec<Value> {
    if !state.db.is_configured() {
        return Vec::new();
    }
    let rows = repos::settings::fetch_kv_prefix_list(&state.db, RECORD_PREFIX, 50).await.unwrap_or_default();
    rows.into_iter()
        .map(|(_, record, _)| record)
        .filter(|record| record.get("deleted").and_then(Value::as_bool) != Some(true))
        .collect()
}

/// Which address a chosen deployment belongs to.
#[derive(Debug, PartialEq, Eq)]
enum Address {
    Keep,
    Save(String),
    /// The model that the installation connected. Without a saved address, a later update can move it.
    Installed,
}

fn address_of(choice: &str, registered: &[Value], installed: Option<&str>, listed: Option<String>) -> Address {
    let saved = registered
        .iter()
        .find(|r| text(r, "deployment_name").eq_ignore_ascii_case(choice) && !text(r, "endpoint").is_empty());
    match (saved, installed) {
        (Some(record), _) => Address::Save(text(record, "endpoint").to_string()),
        (None, Some(name)) if name.eq_ignore_ascii_case(choice) => Address::Installed,
        _ => listed.map_or(Address::Keep, Address::Save),
    }
}

/// Makes chat, the Operator and the Core use a model. A deployment name means nothing without its
/// address, so both change together, the address first.
pub(super) async fn use_for_chat(
    state: &AppState,
    choice: &str,
    endpoint: Option<&str>,
    actor: &str,
    idempotency_key: &str,
) -> Result<(), Box<Response>> {
    let address = match endpoint {
        Some(endpoint) => Address::Save(endpoint.to_string()),
        None if choice.eq_ignore_ascii_case("auto") => Address::Keep,
        None => {
            let installed = std::env::var(DEPLOYMENT).ok().filter(|n| !n.trim().is_empty());
            let listed = collect_t1_probe_candidates(&state.workspace_root, &state.db)
                .await
                .into_iter()
                .find(|c| c.0.eq_ignore_ascii_case(choice))
                .map(|c| c.3);
            address_of(choice, &registered_models(state).await, installed.as_deref().map(str::trim), listed)
        }
    };
    let current = runtime_settings::var(ENDPOINT).unwrap_or_default();
    let installed = std::env::var(ENDPOINT).unwrap_or_default();
    match address {
        Address::Save(next) if !same_address(&next, &current) => {
            save_environment_setting(state, ENDPOINT, Some(&next), actor, idempotency_key).await?;
        }
        Address::Installed if !same_address(&installed, &current) => {
            save_environment_setting(state, ENDPOINT, None, actor, idempotency_key).await?;
        }
        _ => {}
    }
    for (name, value) in fdai_http_runtime::runtime_settings_store::chat_model_settings(choice) {
        save_environment_setting(state, &name, Some(&value), actor, idempotency_key).await?;
    }
    Ok(())
}

/// A place in the deep analysis: the settings that the Core reads, and the saved choice of the screen.
pub(super) struct DeepRole {
    deployment: &'static str,
    endpoint: &'static str,
    pub(super) choice: &'static str,
}

pub(super) const ANALYSIS: DeepRole = DeepRole {
    deployment: "FDAI_DELIBERATION_FRONTIER_DEPLOYMENT",
    endpoint: "FDAI_DELIBERATION_FRONTIER_ENDPOINT",
    choice: "t2_primary",
};
pub(super) const CHECK: DeepRole = DeepRole {
    deployment: "FDAI_DELIBERATION_CRITIC_DEPLOYMENT",
    endpoint: "FDAI_DELIBERATION_CRITIC_ENDPOINT",
    choice: "t2_secondary",
};

/// The services call a model through the chat completions form only.
fn answers_chat_form(publisher: &str) -> bool {
    !["Anthropic", "Google"].iter().any(|p| p.eq_ignore_ascii_case(publisher))
}

/// The registered model behind a choice. `spec` is `publisher:family`.
fn registered_as<'a>(registered: &'a [Value], spec: &str) -> Option<&'a Value> {
    let (publisher, family) = spec.split_once(':')?;
    registered.iter().find(|r| {
        text(r, "family").eq_ignore_ascii_case(family)
            && text(r, "publisher").eq_ignore_ascii_case(publisher)
            && !text(r, "endpoint").is_empty()
    })
}

/// Lets the Core use a registered model for a part of the deep analysis. Another choice takes the
/// earlier model back, and the Core then follows its own model list.
pub(super) async fn use_for_deep(
    state: &AppState,
    role: &DeepRole,
    spec: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<(), Box<Response>> {
    let registered = registered_models(state).await;
    let model = registered_as(&registered, spec).filter(|r| answers_chat_form(text(r, "publisher")));
    for (name, key) in [(role.endpoint, "endpoint"), (role.deployment, "deployment_name")] {
        let next = model.map(|r| text(r, key));
        let saved = runtime_settings::saved_value(name);
        if saved.as_deref() != next {
            save_environment_setting(state, name, next, actor, idempotency_key).await?;
        }
    }
    Ok(())
}

/// Whether the Core uses the chosen model: `Ok` with its record, else the reason for the screen.
pub(super) fn deep_use<'a>(registered: &'a [Value], role: &DeepRole, spec: &str) -> Result<&'a Value, &'static str> {
    let record = registered_as(registered, spec).ok_or("not_registered")?;
    if !answers_chat_form(text(record, "publisher")) {
        return Err("call_form");
    }
    let used = |name: &str, key: &str| runtime_settings::var(name).is_ok_and(|v| same_address(&v, text(record, key)));
    if used(role.deployment, "deployment_name") && used(role.endpoint, "endpoint") {
        Ok(record)
    } else {
        Err("not_connected")
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelDeploymentDeleteRequest {
    pub(super) deployment_id: String,
    pub(super) confirmed: bool,
}

/// Takes a model out of the list. The model in Azure stays.
pub(super) async fn api_settings_models_deployment_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentDeleteRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("models", status, code),
    };
    let id = req.deployment_id.trim();
    if id.is_empty() || id.len() > MAX_ID_LEN || sanitize_kv_segment(id) != id {
        return bad_request("invalid_deployment_id", "뺄 모델을 찾지 못했습니다.", "The model to remove is not valid.").response();
    }
    if !req.confirmed {
        return bad_request(
            "delete_confirmation_required",
            "목록에서 빼려면 확인이 필요합니다.",
            "Removing a model requires explicit confirmation (confirmed=true).",
        )
        .response();
    }
    let measured = if state.db.is_configured() { "measured" } else { "not-measured" };
    let mut body = json!({
        "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
        "domain": "settings",
        "panel": PANEL,
        "measurement_status": measured,
        "measurement_state": measured,
        "deployment_id": id,
        "deleted": true,
        "persisted": false
    });
    if state.db.settings_mutations_allowed() {
        let registered = registered_models(&state).await;
        let Some(record) = registered.iter().find(|r| text(r, "deployment_id") == id) else {
            return Refusal::new(
                StatusCode::NOT_FOUND,
                "deployment_not_registered",
                "이미 목록에 없는 모델입니다.",
                "This model is not in the list any more.",
            )
            .response();
        };
        let in_use = AzureOpenAiConfig::from_env().is_some_and(|chat| {
            chat.deployment.eq_ignore_ascii_case(text(record, "deployment_name"))
                && same_address(&chat.endpoint, text(record, "endpoint"))
        });
        if in_use {
            return Refusal::new(
                StatusCode::CONFLICT,
                "model_in_use",
                "지금 채팅이 쓰는 모델입니다. 다른 모델에서 '채팅 답변에 사용'을 누른 뒤 빼세요.",
                "Chat uses this model now. Press 'Use for chat' on another model first.",
            )
            .response();
        }
        let tombstone = json!({ "deployment_id": id, "deleted": true, "execution_authority": false });
        let idem = extract_idempotency_key(&headers, "settings-models-deployment-delete");
        let key = format!("{RECORD_PREFIX}{id}");
        match state
            .db
            .execute_audited_kv_mutation(&key, &tombstone.to_string(), &actor, "settings.models.deployment_delete", &idem)
            .await
        {
            Ok(receipt) => {
                // The Core must not keep a model that is no longer in the list.
                for role in [&ANALYSIS, &CHECK] {
                    if runtime_settings::saved_value(role.deployment).as_deref() == Some(text(record, "deployment_name")) {
                        if let Err(response) = use_for_deep(&state, role, "", &actor, &idem).await {
                            return *response;
                        }
                    }
                }
                body["persisted"] = json!(true);
                body["db_receipt"] = json!(receipt);
            }
            Err(error) => return settings_persistence_failure(PANEL, &error),
        }
    }
    settings_json_response(StatusCode::OK, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, tier: &str, state: &str) -> ExistingDeployment {
        ExistingDeployment {
            deployment_name: name.into(),
            publisher: "OpenAI".into(),
            family: name.into(),
            version: "1".into(),
            sku: "GlobalStandard".into(),
            capacity_tpm: 10_000,
            tier: tier.into(),
            state: state.into(),
        }
    }

    fn account(name: &str) -> CognitiveAccountInfo {
        serde_json::from_value(json!({
            "id": format!("/subscriptions/s/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/{name}"),
            "name": name, "resource_group": "rg", "location": "koreacentral", "kind": "OpenAI",
            "endpoint": format!("https://{name}.openai.azure.com"), "supports_partner_models": false,
            "local_auth_enabled": false
        }))
        .expect("account")
    }

    fn located(name: &str, state: &str, owner: &str) -> Located {
        let account = account(owner);
        Located { model: model(name, "T1", state), endpoint: account.endpoint.clone(), account: Some(account) }
    }

    fn sample(ok: bool, status_code: Option<u16>) -> LatencyProbeSample {
        LatencyProbeSample { timestamp_epoch_secs: 0, ok, total_ms: None, ttft_ms: None, status_code, error: None }
    }

    #[test]
    fn a_deployed_console_signs_in_with_its_own_identity() {
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer the-sign-in-token-of-the-console".parse().expect("header"));
        let mine = Some("signed_in_user");
        assert_eq!(azure_access_in(&headers, mine, true), (AzureAuthMode::FdaiExecutionIdentity, None));
        assert_eq!(azure_access_in(&headers, mine, false), (AzureAuthMode::SignedInUser, None));
        headers.insert("x-fdai-arm-bearer", "a-token-for-azure".parse().expect("header"));
        assert_eq!(
            azure_access_in(&headers, mine, true),
            (AzureAuthMode::SignedInUser, Some(String::from("a-token-for-azure")))
        );
    }

    #[test]
    fn only_azure_ai_addresses_get_a_token() {
        assert_eq!(azure_ai_address("https://One.openai.azure.com/").as_deref(), Some("https://one.openai.azure.com"));
        assert!(azure_ai_address("https://one.services.ai.azure.com/openai/v1").is_some());
        for bad in [
            "http://one.openai.azure.com",
            "https://openai.azure.com.example.com",
            "https://.openai.azure.com",
            "https://one.openai.azure.com:8443",
            "https://user@one.openai.azure.com",
            "https://169.254.169.254/metadata",
            "",
        ] {
            assert_eq!(azure_ai_address(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_model_is_registered_only_when_azure_has_it_and_it_is_ready() {
        let found = || vec![located("chat", "Succeeded", "one"), located("chat", "Succeeded", "two"), located("new", "Creating", "one")];
        let code = |name: &str, account: &str| choose(found(), Vec::new(), name, account).map(|l| l.endpoint).map_err(|r| r.code);
        assert_eq!(code("chat", "two"), Ok(String::from("https://two.openai.azure.com")));
        assert_eq!(code("chat", ""), Err("deployment_ambiguous"));
        assert_eq!(code("new", "one"), Err("deployment_not_ready"));
        assert_eq!(code("gone", ""), Err("deployment_not_found"));
        let hidden = vec![azure_unreadable("Azure ARM HTTP 403: no", Some(&account("three")))];
        assert_eq!(choose(found(), hidden, "gone", "").map_err(|r| r.code).err(), Some("azure_read_denied"));
    }

    #[test]
    fn a_model_that_the_console_cannot_call_is_refused_with_the_cause() {
        let code = |ok, status| callable(&sample(ok, status), None).map_err(|r| r.code);
        assert_eq!(code(true, Some(200)), Ok(true));
        assert_eq!(code(false, Some(429)), Ok(false));
        assert_eq!(code(false, Some(403)), Err("model_call_denied"));
        assert_eq!(code(false, Some(404)), Err("model_not_answering"));
        assert_eq!(code(false, None), Err("model_unreachable"));
    }

    #[test]
    fn a_chosen_model_brings_its_own_address() {
        let registered = [json!({"deployment_name": "mine", "endpoint": "https://two.openai.azure.com"}), json!({"deployment_name": "old"})];
        let of = |choice: &str| address_of(choice, &registered, Some("installed"), None);
        assert_eq!(of("mine"), Address::Save(String::from("https://two.openai.azure.com")));
        assert_eq!(of("installed"), Address::Installed);
        // Records of older versions have no address.
        assert_eq!(of("old"), Address::Keep);
    }

    #[test]
    fn deep_analysis_uses_only_a_registered_model_that_the_services_can_call() {
        let models = [
            json!({ "publisher": "xAI", "family": "grok-4", "deployment_name": "checker", "endpoint": "https://two.openai.azure.com" }),
            json!({ "publisher": "Anthropic", "family": "claude", "deployment_name": "c", "endpoint": "https://two.openai.azure.com" }),
        ];
        assert_eq!(registered_as(&models, "xai:grok-4").map(|r| text(r, "deployment_name")), Some("checker"));
        assert_eq!(deep_use(&models, &CHECK, "openai:gpt-5.4").err(), Some("not_registered"));
        assert_eq!(deep_use(&models, &CHECK, "anthropic:claude").err(), Some("call_form"));
        // Nothing connected it, so the screen must not say that it is used.
        assert_eq!(deep_use(&models, &CHECK, "xai:grok-4").err(), Some("not_connected"));
        for role in [&ANALYSIS, &CHECK] {
            for name in [role.deployment, role.endpoint] {
                assert!(runtime_settings::catalog().get(name).is_some_and(|spec| spec.is_editable()), "{name}");
            }
        }
    }

    #[test]
    fn one_deployment_keeps_one_record() {
        let req = ModelDeploymentCreateRequest { capability_role: "t1.narrator".into(), ..Default::default() };
        let record = record_of(&located("chat", "Succeeded", "one"), &req, Some(true));
        assert_eq!(text(&record, "deployment_id"), "custom-chat-one");
        assert_eq!((text(&record, "endpoint"), text(&record, "account_name")), ("https://one.openai.azure.com", "one"));
        assert_eq!(sanitize_kv_segment(text(&record, "deployment_id")), "custom-chat-one");
    }
}
