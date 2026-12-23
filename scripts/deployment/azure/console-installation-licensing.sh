#!/usr/bin/env bash
# Shared by the direct Console installer and Lifecycle Hub's approved bootstrap.

fdai_stat_mode_uid() {
  local path="$1"
  stat -c '%a:%u' "$path" 2>/dev/null || stat -f '%Lp:%u' "$path" 2>/dev/null
}

prepare_installation_licensing() {
  CORE_LICENSING_ENV=()
  LICENSING_PROFILE_DIR=""
  LICENSING_CREDENTIAL=""
  LICENSING_RECIPIENT_KEY=""
  local binding anchor receipt profile_root new_group=unknown
  binding="$(printf 'fdai-native-deployment-v1:%s:%s:%s:%s' \
    "${TENANT_ID,,}" "${SUB_ID,,}" "${RG,,}" "$RUNTIME" | sha256sum | cut -d' ' -f1)"
  INSTALLATION_BINDING="$(printf 'fdai-native-installation-v1:%s' "$binding" | sha256sum | cut -d' ' -f1)"
  DEPLOYMENT_BINDING="$binding"
  local trial_eligible=1
  if [[ "$EDITION" == "lite-observe-alert" ]]; then trial_eligible=0; fi
  CORE_LICENSING_ENV+=("FDAI_INSTALLATION_TRIAL_ELIGIBLE=$trial_eligible")
  profile_root="${FDAI_INSTALLATION_PROFILES_DIR:-$HOME/.fdai/native-installations}"
  LICENSING_PROFILE_DIR="$profile_root/$binding"
  if [[ "$ACTIVATE_EXISTING" -eq 1 && ! -d "$LICENSING_PROFILE_DIR" ]]; then
    echo "ERROR: the existing installation's original private profile isn't available." >&2
    return 1
  fi
  if [[ -L "$profile_root" || -L "$LICENSING_PROFILE_DIR" ]]; then
    echo "ERROR: the installation profile directory must be private and owner-controlled." >&2
    return 1
  fi
  mkdir -m 700 -p "$profile_root" "$LICENSING_PROFILE_DIR" || return 1
  if [[ "$(fdai_stat_mode_uid "$profile_root")" != "700:$(id -u)" ||
        "$(fdai_stat_mode_uid "$LICENSING_PROFILE_DIR")" != "700:$(id -u)" ]]; then
    echo "ERROR: the installation profile directory must be private and owner-controlled." >&2
    return 1
  fi

  receipt="$LICENSING_PROFILE_DIR/trial-receipt.json"
  if [[ "$trial_eligible" -eq 1 && -z "$ENROLLMENT_TENANT" && ! -e "$receipt" ]]; then
    # No receipt can be reconstructed from today's clock when any prior group exists.
    new_group="$(az group exists --name "$RG" -o tsv)" || return 1
    if [[ "$new_group" == "false" && -z "$EXISTING_PG_SERVER" ]]; then
      anchor="$(date -u +%Y-%m-%dT%H:%M:%SZ)" || return 1
      (set -o noclobber; jq -cn --arg iid "$INSTALLATION_BINDING" --arg did "$binding" \
        --arg anchor "$anchor" '{"schema_version":"fdai.trial-commissioning.v1","installation_binding":$iid,"deployment_binding":$did,"original_activated_at":$anchor}' >"$receipt") ||
        [[ -s "$receipt" ]] || return 1
    elif [[ "$new_group" == "true" || -n "$EXISTING_PG_SERVER" ]]; then
      echo "[deploy-console-azure] No original Trial receipt for this existing target; leaving it uncommissioned." >&2
    else
      echo "ERROR: Azure did not establish the creation state of the approved installation." >&2
      return 1
    fi
  fi
  if [[ -e "$receipt" && "$trial_eligible" -eq 1 ]]; then
    local original
    if [[ -L "$receipt" || "$(fdai_stat_mode_uid "$receipt")" != "600:$(id -u)" ]]; then
      echo "ERROR: the original Trial receipt must be owner-only." >&2
      return 1
    fi
    original="$(jq -cer --arg iid "$INSTALLATION_BINDING" --arg did "$binding" \
      'select(.schema_version=="fdai.trial-commissioning.v1" and .installation_binding==$iid and .deployment_binding==$did)
       | select(.original_activated_at | test("^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"))' "$receipt")" || return 1
    CORE_LICENSING_ENV+=("FDAI_TRIAL_COMMISSIONING_RECEIPT_JSON=$original")
  fi

  local origin="${FDAI_CUSTOMER_RELEASE_HUB_ORIGIN:-}"
  if [[ -z "$origin" && "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 && -n "${RELEASE_HUB_URL:-}" ]]; then
    origin="$RELEASE_HUB_URL"
  fi
  if [[ -z "$origin" || "${origin%/}" != "${RELEASE_HUB_URL%/}" ]]; then
    if [[ -n "$ENROLLMENT_TENANT" || "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 ]]; then
      echo "ERROR: serial enrollment and upgrade-profile attachment require a separately approved HTTPS Release Hub origin." >&2
      return 1
    fi
    return 0
  fi
  LICENSING_CREDENTIAL="$LICENSING_PROFILE_DIR/installation-credential"
  LICENSING_RECIPIENT_KEY="$LICENSING_PROFILE_DIR/recipient.pem"
  if [[ "$ACTIVATE_EXISTING" -eq 1 && ( ! -s "$LICENSING_CREDENTIAL" || ! -s "$LICENSING_RECIPIENT_KEY" ) ]]; then
    echo "ERROR: the existing installation's original credential or recipient key is unavailable. Run --attach-upgrade-profile first to prepare an upgrade profile for an existing Lite installation." >&2
    return 1
  fi
  if [[ "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 && ( -e "$LICENSING_CREDENTIAL" || -e "$LICENSING_RECIPIENT_KEY" ) ]]; then
    echo "ERROR: refusing to overwrite an existing installation credential or recipient key; retaining the original profile." >&2
    return 1
  fi
  if [[ -n "${FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE:-}" && "$FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE" != "$LICENSING_CREDENTIAL" ]]; then
    if [[ ! -e "$LICENSING_CREDENTIAL" ]]; then
      (set -o noclobber; cat "$FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE" >"$LICENSING_CREDENTIAL") || return 1
    elif ! cmp -s "$FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE" "$LICENSING_CREDENTIAL"; then
      echo "ERROR: retaining the original installation credential; replacement requires a separately approved procedure." >&2
      return 1
    fi
  fi
  if [[ ! -e "$LICENSING_CREDENTIAL" ]]; then
    (set -o noclobber; openssl rand -hex 32 >"$LICENSING_CREDENTIAL") || return 1
  fi
  if [[ ! -e "$LICENSING_RECIPIENT_KEY" ]]; then
    if [[ -n "${FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE:-}" && "$FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE" != "$LICENSING_RECIPIENT_KEY" ]]; then
      (set -o noclobber; cat "$FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE" >"$LICENSING_RECIPIENT_KEY") || return 1
    else
      (set -o noclobber; openssl genpkey -algorithm X25519 >"$LICENSING_RECIPIENT_KEY") || return 1
    fi
  fi
  local secret
  for secret in "$LICENSING_CREDENTIAL" "$LICENSING_RECIPIENT_KEY"; do
    if [[ ! -s "$secret" || -L "$secret" || "$(fdai_stat_mode_uid "$secret")" != "600:$(id -u)" ]]; then
      echo "ERROR: installation credentials must be nonempty and owner-only." >&2
      return 1
    fi
  done
  export FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE="$LICENSING_CREDENTIAL"
  export FDAI_CUSTOMER_LIFECYCLE_INSTALLATION_ID="${FDAI_CUSTOMER_LIFECYCLE_INSTALLATION_ID:-site-${INSTALLATION_BINDING:0:16}}"
  export FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE="$LICENSING_PROFILE_DIR/reporting-scope.json"
  CORE_LICENSING_ENV+=(
    "FDAI_INSTALLATION_BINDING=$INSTALLATION_BINDING" "FDAI_LICENSE_DEPLOYMENT_BINDING=$binding"
    "FDAI_CUSTOMER_RELEASE_HUB_ORIGIN=$origin" "FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE=carrier"
    "FDAI_CUSTOMER_INSTALLATION_SCOPE_JSON=$(jq -cn --arg tenant "$TENANT_ID" --arg sub "$SUB_ID" \
      --arg hub "$FDAI_CUSTOMER_LIFECYCLE_INSTALLATION_ID" '{tenant_id:$tenant,subscription_id:$sub,lifecycle_installation_id:$hub}')"
  )
}

enroll_approved_installation() {
  local enrollment
  if ! enrollment="$("$ENROLLMENT_HELPER" enroll-serial "$TENANT_ID" "$SUB_ID" "$RELEASE_HUB_URL")" ||
     ! REGISTERED_INSTALLATION="$(jq -er 'select(.enrolled == true) | .installation_id | strings | select(test("^ins-[0-9a-f]{32}$"))' <<<"$enrollment")"; then
    echo "ERROR: installation enrollment was not confirmed. No Azure resources were changed by this invocation." >&2
    return 1
  fi
  echo "[deploy-console-azure] Customer installation enrolled. Only a verified issuer grant can activate its license."
}

create_profiled_core_aca() {
  local environment env_data image
  environment="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)" || return 1
  image="$(application_image core-control-plane)" || return 1
  env_data="$(printf '%s\n' "$@" | jq -Rsc '
    [split("\n")[] | select(length > 0) | (index("=")) as $i |
      {name: .[:$i], value: .[$i+1:]} |
      if (.value | startswith("secretref:"))
      then {name, secretRef: (.value | ltrimstr("secretref:"))} else . end]')" || return 1
  local tags_json='{}'
  if declare -F az_tags_json_for_component >/dev/null 2>&1; then
    tags_json="$(az_tags_json_for_component "core")"
  elif declare -F az_tags_json_object >/dev/null 2>&1; then
    tags_json="$(az_tags_json_object)"
  fi
  # ARM receives secret values on standard input, not in CLI arguments, files, or logs.
  jq -cn --arg location "$REGION" --arg identity "$UAMI_CORE_ID" --arg environment "$environment" \
    --arg image "$image" --arg registry "$ACR_LOGIN" --arg coreName "${CA_CORE_NAME:-ca-fdai-core}" --argjson vars "$env_data" \
    --argjson tags "$tags_json" \
    --rawfile database /dev/fd/3 --rawfile control /dev/fd/4 \
    --rawfile credential "$LICENSING_CREDENTIAL" --rawfile recipient "$LICENSING_RECIPIENT_KEY" '
      ({location: $location, identity: {type:"UserAssigned",userAssignedIdentities:{($identity):{}}},
       properties: {environmentId:$environment, configuration:{
         activeRevisionsMode:"Single", ingress:{external:false,targetPort:8014,allowInsecure:false},
         registries:[{server:$registry,identity:$identity}],
         secrets:[{name:"fdai-database-url",value:$database},{name:"operator-control-token",value:$control},
                  {name:"installation-credential",value:$credential},{name:"entitlement-recipient",value:$recipient}]},
         template:{scale:{minReplicas:1,maxReplicas:2},containers:[{name:$coreName,
           image:$image,resources:{cpu:0.5,memory:"1Gi"},
           env:($vars + [{name:"FDAI_RUNTIME_INSTALLATION_CREDENTIAL",secretRef:"installation-credential"},
                         {name:"FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY",secretRef:"entitlement-recipient"}])}]}}}
       + (if ($tags | length) > 0 then {tags: $tags} else {} end))
    ' 3< <(printf '%s' "$FDAI_DB_DSN") 4< <(printf '%s' "$OPERATOR_CONTROL_TOKEN") |
    az rest --method put --uri "https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME:-ca-fdai-core}?api-version=2025-01-01" \
      --body @/dev/stdin --headers Content-Type=application/json --output none 2>/dev/null || {
    echo "ERROR: could not configure the private Core installation profile on Container Apps." >&2
    return 1
  }
  local provisioning
  for _ in {1..24}; do
    provisioning="$(az containerapp show -g "$RG" -n "${CA_CORE_NAME:-ca-fdai-core}" --query properties.provisioningState -o tsv)" || return 1
    case "$provisioning" in
      Succeeded) return 0 ;;
      Failed|Canceled) break ;;
    esac
    sleep 5
  done
  echo "ERROR: Container Apps did not verify provisioning of the private Core profile." >&2
  return 1
}

mount_aks_licensing() {
  [[ -n "$LICENSING_CREDENTIAL" ]] || return 0
  kubectl -n "$K8S_NAMESPACE" create secret generic fdai-native-licensing \
    --from-file="FDAI_RUNTIME_INSTALLATION_CREDENTIAL=${LICENSING_CREDENTIAL}" \
    --from-file="FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY=${LICENSING_RECIPIENT_KEY}" \
    --dry-run=client -o yaml | kubectl -n "$K8S_NAMESPACE" apply --server-side --field-manager fdai-licensing -f - >/dev/null
}

# In-place idempotent upgrade helper: updates ONLY console-v1 FDAI_STENCIL_* env vars
# (and optionally attaches Core licensing carrier secrets when --attach-upgrade-profile is used)
# without recreating PostgreSQL, resetting Entra credentials, or touching Trial anchors.
apply_in_place_edition_upgrade() {
  local target_ed="$EDITION"
  local ca_console="${CA_CONSOLE_NAME:-ca-fdai-console-v1}"
  local ca_core="${CA_CORE_NAME:-ca-fdai-core}"
  local env_list=(
    "FDAI_STENCIL_EDITION=${target_ed}"
    "FDAI_STENCIL_ID=${target_ed}"
    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1"
  )
  if [[ -n "${STENCIL_PROFILE:-}" ]]; then
    env_list=(
      "FDAI_STENCIL_ID=${STENCIL_ID_PARSED}"
      "FDAI_STENCIL_ENABLED_PANELS=${STENCIL_PANELS_CSV}"
      "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1"
    )
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[deploy-console-azure] DRY RUN: in-place edition upgrade (no Azure resources mutated)"
    echo "  runtime          : ${RUNTIME}"
    echo "  resource_group   : ${RG}"
    echo "  target_edition   : ${target_ed}"
    echo "  attach_profile   : ${ATTACH_UPGRADE_PROFILE:-0}"
    echo "  stencil_envs     : ${env_list[*]}"
    return 0
  fi
  if [[ "$(az group exists --name "$RG" -o tsv)" != "true" ]]; then
    echo "ERROR: in-place edition upgrade requires existing resource group '${RG}'." >&2
    return 1
  fi
  if [[ "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 ]]; then
    prepare_installation_licensing
  fi
  if [[ "$RUNTIME" == "aca" ]]; then
    if [[ "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 && -n "$LICENSING_CREDENTIAL" ]]; then
      # Merge existing secret values via POST listSecrets in memory pipe (GET omits non-KV values).
      local core_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${ca_core}?api-version=2025-01-01"
      local core_list_secrets_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${ca_core}/listSecrets?api-version=2025-01-01"
      local existing_secrets
      if ! existing_secrets="$(az rest --method post --uri "$core_list_secrets_url" --query 'value' -o json 2>/dev/null)" || ! jq -e 'type == "array"' <<<"$existing_secrets" >/dev/null 2>&1; then
        echo "ERROR: could not read existing Core Container App secrets via listSecrets (refusing to overwrite secrets with an empty array)." >&2
        return 1
      fi
      jq -cn --argjson existing "$existing_secrets" \
        --rawfile credential "$LICENSING_CREDENTIAL" --rawfile recipient "$LICENSING_RECIPIENT_KEY" '
        {properties: {configuration: {secrets: (
          [$existing[] | select(.name != "installation-credential" and .name != "entitlement-recipient")]
          + [{name:"installation-credential", value:$credential},
             {name:"entitlement-recipient", value:$recipient}]
        )}}}' |
        az rest --method patch --uri "$core_url" --body @/dev/stdin --headers Content-Type=application/json --output none 2>/dev/null || {
          echo "ERROR: could not attach licensing profile secrets to Core Container App." >&2
          return 1
        }
      az containerapp update -g "$RG" -n "$ca_core" \
        --set-env-vars "${CORE_LICENSING_ENV[@]}" \
          "FDAI_RUNTIME_INSTALLATION_CREDENTIAL=secretref:installation-credential" \
          "FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY=secretref:entitlement-recipient" -o none
    fi
    local ca_operator="${CA_OPERATOR_NAME:-ca-fdai-operator-api}"
    local -a remove_panel_args=()
    if [[ -z "${STENCIL_PROFILE:-}" ]]; then
      remove_panel_args=(--remove-env-vars FDAI_STENCIL_ENABLED_PANELS)
    fi
    az containerapp update -g "$RG" -n "$ca_console" \
      "${remove_panel_args[@]}" --set-env-vars "${env_list[@]}" -o none
    az containerapp update -g "$RG" -n "$ca_operator" \
      "${remove_panel_args[@]}" --set-env-vars "${env_list[@]}" -o none

    # Independent ACA convergence & live /readyz stencil readback verification
    local -a converge_apps=("$ca_console" "$ca_operator")
    if [[ "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 && -n "${LICENSING_CREDENTIAL:-}" ]]; then
      converge_apps=("$ca_core" "${converge_apps[@]}")
    fi
    local app prov latest ready
    for app in "${converge_apps[@]}"; do
      local converged=0
      for _ in $(seq 1 24); do
        prov="$(az containerapp show -g "$RG" -n "$app" --query properties.provisioningState -o tsv 2>/dev/null || echo '')"
        latest="$(az containerapp show -g "$RG" -n "$app" --query properties.latestRevisionName -o tsv 2>/dev/null || echo '')"
        ready="$(az containerapp show -g "$RG" -n "$app" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || echo '')"
        if [[ "$prov" == "Failed" || "$prov" == "Canceled" ]]; then
          echo "ERROR: ACA app '${app}' failed convergence (provisioningState=${prov})." >&2
          return 1
        fi
        if [[ "$prov" == "Succeeded" && -n "$ready" && "$ready" == "$latest" ]]; then
          converged=1
          break
        fi
        sleep 5
      done
      if [[ "$converged" -ne 1 ]]; then
        echo "ERROR: ACA app '${app}' timed out waiting for stencil revision convergence." >&2
        return 1
      fi
    done
    local console_fqdn ready_json observed_stencil
    console_fqdn="$(az containerapp show -g "$RG" -n "$ca_console" --query properties.configuration.ingress.fqdn -o tsv 2>/dev/null || true)"
    if [[ -n "$console_fqdn" && "${VERIFY_LIVE:-1}" -eq 1 ]]; then
      ready_json="$(curl --proto '=https' --tlsv1.2 -fsS -m 10 "https://${console_fqdn}/readyz" 2>/dev/null || true)"
      if [[ -n "$ready_json" ]]; then
        observed_stencil="$(jq -r '.stencil.stencilId // .stencil.stencil_id // .stencil.edition // empty' <<<"$ready_json" 2>/dev/null || true)"
        if [[ -n "$observed_stencil" && "$observed_stencil" != "${STENCIL_ID_PARSED:-$target_ed}" ]]; then
          echo "ERROR: Console /readyz reported active stencil '${observed_stencil}', expected '${STENCIL_ID_PARSED:-$target_ed}'." >&2
          return 1
        fi
      fi
    fi
  else
    az aks get-credentials -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --overwrite-existing >/dev/null
    if [[ "${ATTACH_UPGRADE_PROFILE:-0}" -eq 1 && -n "$LICENSING_CREDENTIAL" ]]; then
      mount_aks_licensing
      kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane \
        --from=secret/fdai-native-licensing "${CORE_LICENSING_ENV[@]}" >/dev/null
      kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
    fi
    local -a k8s_remove_panel_args=()
    if [[ -z "${STENCIL_PROFILE:-}" ]]; then
      k8s_remove_panel_args=("FDAI_STENCIL_ENABLED_PANELS-")
    fi
    kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-console-v1 \
      "${k8s_remove_panel_args[@]}" "${env_list[@]}" >/dev/null
    kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-operator-service \
      "${k8s_remove_panel_args[@]}" "${env_list[@]}" >/dev/null
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-console-v1 --timeout=240s
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
  fi
  echo "[deploy-console-azure] In-place edition upgrade converged to '${target_ed}' (DB and Entra preserved)."
}

# Optional Lifecycle Agent deployment (`--with-lifecycle-agent`) so Lite and Enterprise
# installations auto-report edition/topology state and reconcile signed Hub Plans.
deploy_lifecycle_agent() {
  [[ "${WITH_LIFECYCLE_AGENT:-0}" -eq 1 ]] || return 0
  local inst_id="${LIFECYCLE_INSTALLATION_ID:-site-${INSTALLATION_BINDING:0:16}}"
  local agent_image="${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG}"
  local agent_uami_id="${UAMI_AGENT_ID:-$UAMI_CORE_ID}"
  local agent_uami_client_id="${UAMI_AGENT_CLIENT_ID:-$UAMI_CORE_CLIENT_ID}"
  local agent_sa="fdai-lifecycle-agent-sa"
  if [[ "$RUNTIME" == "aca" ]]; then
    local ca_agent="${CA_AGENT_NAME:-ca-fdai-lifecycle-agent}"
    local ca_console="${CA_CONSOLE_NAME:-ca-fdai-console-v1}"
    local ca_operator="${CA_OPERATOR_NAME:-ca-fdai-operator-api}"
    local ca_core="${CA_CORE_NAME:-ca-fdai-core}"
    local console_url="https://${CONSOLE_FQDN:-}"
    if [[ "${NETWORK_MODE:-public}" != "public" || -n "${CONSOLE_ALLOWED_CIDRS:-}" ]]; then
      # External ACA apps do not receive a `.internal.<defaultDomain>` DNS record; use
      # in-environment ACA service discovery (`http://<app-name>`) to bypass external IP restrictions.
      console_url="http://${ca_console}"
    fi
    local agent_aca_apps="console-v1=${ca_console},operator-service=${ca_operator},core-control-plane=${ca_core}"
    local agent_env=(
      "FDAI_EXECUTION_VENUE=deployed"
      "FDAI_AGENT_RUNTIME=aca"
      "FDAI_AGENT_HUB_URL=${LIFECYCLE_HUB_URL}"
      "FDAI_AGENT_INSTALLATION_ID=${inst_id}"
      "FDAI_AGENT_HUB_KEY_ID=${LIFECYCLE_HUB_KEY_ID}"
      "FDAI_AGENT_HUB_PUBLIC_KEY_B64=${LIFECYCLE_HUB_PUBLIC_KEY_B64}"
      "FDAI_AGENT_REGISTRY=${ACR_LOGIN}"
      "FDAI_AGENT_ACA_SUBSCRIPTION_ID=${SUB_ID}"
      "FDAI_AGENT_ACA_RESOURCE_GROUP=${RG}"
      "FDAI_AGENT_ACA_CONSOLE_URL=${console_url}"
      "FDAI_AGENT_ACA_APPS=${agent_aca_apps}"
      "FDAI_AGENT_ALLOWED_ENTITIES=${inst_id}-core"
      "AZURE_CLIENT_ID=${agent_uami_client_id}"
    )
    local -a agent_tag_args=()
    if declare -F az_tag_args_for_component >/dev/null 2>&1; then
      az_tag_args_for_component "lifecycle-agent"
      agent_tag_args=("${AZ_COMP_TAG_CLI_ARGS[@]}")
    elif (( ${#AZ_TAG_CLI_ARGS[@]} > 0 )); then
      agent_tag_args=("${AZ_TAG_CLI_ARGS[@]}")
    fi
    if az containerapp show -g "$RG" -n "$ca_agent" >/dev/null 2>&1; then
      az containerapp update -g "$RG" -n "$ca_agent" --image "$agent_image" \
        --set-env-vars "${agent_env[@]}" -o none
      if declare -F reconcile_resource_tags_best_effort >/dev/null 2>&1; then
        local agent_res_id
        agent_res_id="$(az containerapp show -g "$RG" -n "$ca_agent" --query id -o tsv 2>/dev/null || true)"
        reconcile_resource_tags_best_effort "$agent_res_id" "lifecycle-agent"
      fi
    else
      az containerapp create -g "$RG" -n "$ca_agent" --environment "$ENV_NAME" \
        --image "$agent_image" --user-assigned "$agent_uami_id" \
        --registry-server "$ACR_LOGIN" --registry-identity "$agent_uami_id" \
        --min-replicas 1 --max-replicas 1 --cpu 0.25 --memory 0.5Gi \
        --env-vars "${agent_env[@]}" \
        ${agent_tag_args[@]+"${agent_tag_args[@]}"} \
        -o none
    fi
    echo "[deploy-console-azure] Lifecycle Agent '${ca_agent}' configured for Hub '${LIFECYCLE_HUB_URL}' (installation=${inst_id})."
  else
    if [[ -n "${AKS_OIDC_ISSUER:-}" && -n "${UAMI_AGENT:-}" ]]; then
      az identity federated-credential create -g "$RG" --identity-name "$UAMI_AGENT" \
        --name "aks-${K8S_NAMESPACE}-lifecycle-agent" \
        --issuer "$AKS_OIDC_ISSUER" \
        --subject "system:serviceaccount:${K8S_NAMESPACE}:${agent_sa}" \
        --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true
    fi
    kubectl -n "$K8S_NAMESPACE" apply -f - <<EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: ${agent_sa}
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
  annotations:
    azure.workload.identity/client-id: "${agent_uami_client_id}"
---
apiVersion: rbac.authorization.k8s.io/v1
kind: Role
metadata:
  name: fdai-lifecycle-agent-role
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
rules:
  - apiGroups: ["apps"]
    resources: ["deployments", "replicasets"]
    verbs: ["get", "list", "watch", "patch", "update"]
  - apiGroups: ["batch"]
    resources: ["jobs"]
    verbs: ["get", "list", "watch", "create", "delete"]
  - apiGroups: [""]
    resources: ["pods", "pods/log"]
    verbs: ["get", "list", "watch"]
  - apiGroups: [""]
    resources: ["secrets", "configmaps"]
    verbs: ["get", "list", "watch", "create", "update", "patch"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata:
  name: fdai-lifecycle-agent-rb
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
subjects:
  - kind: ServiceAccount
    name: ${agent_sa}
    namespace: ${K8S_NAMESPACE}
roleRef:
  apiGroup: rbac.authorization.k8s.io
  kind: Role
  name: fdai-lifecycle-agent-role
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-lifecycle-agent
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-lifecycle-agent }
  template:
    metadata:
      labels:
        app: fdai-lifecycle-agent
        app.kubernetes.io/name: fdai-lifecycle-agent
        app.kubernetes.io/part-of: fdai
        app.kubernetes.io/component: lifecycle-agent
        fdai.io/managed: "true"
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: ${agent_sa}
      securityContext:
        runAsNonRoot: true
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: lifecycle-agent
          image: "${agent_image}"
          args: ["daemon"]
          resources:
            requests:
              cpu: "100m"
              memory: "128Mi"
            limits:
              cpu: "500m"
              memory: "512Mi"
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: ["ALL"]
          env:
            - { name: FDAI_EXECUTION_VENUE, value: "deployed" }
            - { name: FDAI_AGENT_RUNTIME, value: "k8s" }
            - { name: FDAI_AGENT_NAMESPACE, value: "${K8S_NAMESPACE}" }
            - { name: FDAI_AGENT_HUB_URL, value: "${LIFECYCLE_HUB_URL}" }
            - { name: FDAI_AGENT_INSTALLATION_ID, value: "${inst_id}" }
            - { name: FDAI_AGENT_HUB_KEY_ID, value: "${LIFECYCLE_HUB_KEY_ID}" }
            - { name: FDAI_AGENT_HUB_PUBLIC_KEY_B64, value: "${LIFECYCLE_HUB_PUBLIC_KEY_B64}" }
            - { name: FDAI_AGENT_REGISTRY, value: "${ACR_LOGIN}" }
            - { name: FDAI_AGENT_ALLOWED_ENTITIES, value: "${inst_id}-core" }
EOF
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-lifecycle-agent --timeout=180s
    echo "[deploy-console-azure] Lifecycle Agent deployment/fdai-lifecycle-agent ready (installation=${inst_id})."
  fi
}

application_image() {
  local component="$1" digest
  if [[ -n "$VERIFIED_INSTALL_RELEASE" ]]; then
    digest="$(jq -er --arg name "$component" '.images[$name] | strings | select(test("^sha256:[0-9a-f]{64}$"))' <<<"$VERIFIED_INSTALL_RELEASE")" || return 1
    printf '%s/fdai-%s@%s' "$ACR_LOGIN" "$component" "$digest"
  else
    printf '%s/fdai-%s:%s' "$ACR_LOGIN" "$component" "$IMAGE_TAG"
  fi
}

report_install_readback() {
  [[ -n "$REGISTERED_INSTALLATION" ]] || return 0
  local component observed image name
  for component in console-v1 operator-service core-control-plane; do
    image="$(application_image "$component")" || return 1
    case "$RUNTIME/$component" in
      aca/console-v1) name="${CA_CONSOLE_NAME:-ca-fdai-console-v1}" ;;
      aca/operator-service) name="${CA_OPERATOR_NAME:-ca-fdai-operator-api}" ;;
      aca/core-control-plane) name="${CA_CORE_NAME:-ca-fdai-core}" ;;
      aks/*) name="fdai-$component" ;;
    esac
    if [[ "$RUNTIME" == "aca" ]]; then
      observed="$(timeout 20s az containerapp show -g "$RG" -n "$name" --subscription "$SUB_ID" --query properties -o json)" || return 1
      jq -e --arg image "$image" '.provisioningState == "Succeeded" and .configuration.activeRevisionsMode == "Single" and
        (.latestReadyRevisionName | type == "string" and length > 0) and
        .latestRevisionName == .latestReadyRevisionName and any(.template.containers[]; .image == $image)' <<<"$observed" >/dev/null || return 1
    else
      observed="$(kubectl -n "$K8S_NAMESPACE" --request-timeout=12s get "deployment/$name" -o json)" || return 1
      jq -e --arg image "$image" '.status.observedGeneration == .metadata.generation and
        .status.replicas == .spec.replicas and .status.availableReplicas > 0 and .status.availableReplicas == .spec.replicas and
        .status.updatedReplicas == .spec.replicas and any(.spec.template.spec.containers[]; .image == $image)' <<<"$observed" >/dev/null || return 1
    fi
  done
  image="$(application_image console-v1)" || return 1
  "$ENROLLMENT_HELPER" report-installation-readback "$RELEASE_HUB_URL" "$REGISTERED_INSTALLATION" \
    "$TENANT_ID" "$SUB_ID" "$IMAGE_TAG" "${image##*@}"
}
