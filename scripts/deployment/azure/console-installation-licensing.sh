#!/usr/bin/env bash
# Shared by the direct Console installer and Lifecycle Hub's approved bootstrap.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

fdai_stat_mode_uid() {
  local path="$1"
  stat -c '%a:%u' "$path" 2>/dev/null || stat -f '%Lp:%u' "$path" 2>/dev/null
}

# Prints false when the resource group has nothing that runs FDAI or keeps its records. It prints true when that
# is there or when Azure does not say.
fdai_group_had_an_installation() {
  local found
  found="$(az resource list -g "$RG" --query "[].type" -o json | jq '[.[] | ascii_downcase | select(IN("microsoft.app/containerapps",
    "microsoft.app/managedenvironments", "microsoft.containerservice/managedclusters", "microsoft.dbforpostgresql/flexibleservers"))] | length')" || found=""
  if [[ "$found" == "0" ]]; then echo "false"; else echo "true"; fi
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
    # No receipt can be reconstructed from today's clock when FDAI ran here before. A group that only holds
    # the network, or what an earlier step of this installation created, is as new as no group.
    new_group="$(az group exists --name "$RG" -o tsv)" || return 1
    if [[ "$new_group" == "true" && "$(fdai_group_had_an_installation)" == "false" ]]; then new_group="false"; fi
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

# Resource Graph reader identities attached to Core next to its own identity (may be empty).
core_extra_uami_json() {
  printf '%s\n' "${CORE_EXTRA_UAMI_IDS[@]:-}" | jq -Rsc 'split("\n") | map(select(length > 0) | {(.): {}}) | add // {}'
}

# Puts the two licensing values into the loaded vault (from the files, so no value becomes an argument).
store_licensing_in_key_vault() {
  fdai_kv_put_secret installation-credential <"$LICENSING_CREDENTIAL" || return 1
  fdai_kv_put_secret entitlement-recipient <"$LICENSING_RECIPIENT_KEY" || return 1
}

create_profiled_core_aca() {
  local environment env_data image body_file secret_refs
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
  store_licensing_in_key_vault || return 1
  secret_refs="$(fdai_kv_ref_json "$UAMI_CORE_ID" fdai-database-url operator-control-token "$FDAI_KV_SETTINGS_SECRET" "$FDAI_KV_OBSERVER_KEY_SECRET" installation-credential entitlement-recipient)" || return 1
  if jq -e 'any(.[]; .secretRef == "executor-dispatch-token")' <<<"$env_data" >/dev/null; then
    secret_refs="$(fdai_aca_keep_executor_token \
      "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME:-ca-fdai-core}" \
      <<<"$secret_refs")" || return 1
  fi
  # The request holds Key Vault references, and the executor token when the installed Core has one.
  body_file="$(mktemp /tmp/.fdai-core-profile-XXXXXX.json)" || return 1
  TEMP_FILES+=("$body_file")
  jq -cn --arg location "$REGION" --arg identity "$UAMI_CORE_ID" --arg environment "$environment" \
    --arg image "$image" --arg registry "$ACR_LOGIN" --arg coreName "${CA_CORE_NAME:-ca-fdai-core}" --argjson vars "$env_data" \
    --argjson tags "$tags_json" --argjson extraUami "$(core_extra_uami_json)" \
    --slurpfile secretList <(printf '%s' "$secret_refs") '
      ({location: $location, identity: {type:"UserAssigned",userAssignedIdentities:({($identity):{}} + $extraUami)},
       properties: {environmentId:$environment, configuration:{
         activeRevisionsMode:"Single", ingress:{external:false,targetPort:8014,allowInsecure:false},
         registries:[{server:$registry,identity:$identity}],
         secrets:$secretList[0]},
         template:{scale:{minReplicas:1,maxReplicas:2},containers:[{name:$coreName,
           image:$image,resources:{cpu:0.5,memory:"1Gi"},
           env:($vars + [{name:"FDAI_RUNTIME_INSTALLATION_CREDENTIAL",secretRef:"installation-credential"},
                         {name:"FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY",secretRef:"entitlement-recipient"}])}]}}}
       + (if ($tags | length) > 0 then {tags: $tags} else {} end))
    ' | fdai_pg_tls_aca_mount "${PG_CA_PEM:-}" | fdai_kv_aca_mount_settings >"$body_file" || return 1
  put_aca_resource_with_acr_retry \
    "${ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME:-ca-fdai-core}?api-version=2025-01-01" \
    "$body_file" "${CA_CORE_NAME:-ca-fdai-core}" || {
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

# Uses Key Vault when it is loaded (FDAI_KV_NAME). An edition upgrade of an installation that has no vault
# keeps the Kubernetes Secret.
mount_aks_licensing() {
  [[ -n "$LICENSING_CREDENTIAL" ]] || return 0
  if [[ -n "${FDAI_KV_NAME:-}" ]]; then
    local -a values
    store_licensing_in_key_vault || return 1
    fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-core-licensing "$UAMI_CORE_CLIENT_ID" "$TENANT_ID" \
      installation-credential=FDAI_RUNTIME_INSTALLATION_CREDENTIAL entitlement-recipient=FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY || return 1
    aks_licensing_values
    fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" fdai-kv-core-licensing "${values[@]}"
    return
  fi
  kubectl -n "$K8S_NAMESPACE" create secret generic fdai-native-licensing \
    --from-file="FDAI_RUNTIME_INSTALLATION_CREDENTIAL=${LICENSING_CREDENTIAL}" \
    --from-file="FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY=${LICENSING_RECIPIENT_KEY}" \
    --dry-run=client -o yaml | kubectl -n "$K8S_NAMESPACE" apply --server-side --field-manager fdai-licensing -f - >/dev/null
}

# Fills the caller's `values` array with the environment keys and their current values.
aks_licensing_values() {
  values=(
    FDAI_RUNTIME_INSTALLATION_CREDENTIAL "$(<"$LICENSING_CREDENTIAL")"
    FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY "$(<"$LICENSING_RECIPIENT_KEY")"
  )
}

converge_aks_licensing() {
  [[ -n "$LICENSING_CREDENTIAL" && -n "${FDAI_KV_NAME:-}" ]] || return 0
  local -a values
  aks_licensing_values
  fdai_kv_aks_converge "$K8S_NAMESPACE" deployment/fdai-core-control-plane fdai-kv-core-licensing "${values[@]}" || return 1
  fdai_kv_aks_retire_secret "$K8S_NAMESPACE" fdai-native-licensing "${values[@]}"
}

# Loads the vault that the installed Core already reads (FDAI_KV_*), and lets the Core identity read the
# two licensing secrets. rc 3: this installation keeps its secrets outside Key Vault.
#   ACA: <Core app JSON>   AKS: <SecretProviderClass list JSON>
prepare_upgrade_key_vault() {
  local refs="$1" identity principal rc=0
  fdai_kv_load_from_refs "$refs" || rc=$?
  [[ "$rc" -eq 0 ]] || return "$rc"
  if [[ "$RUNTIME" == "aca" ]]; then
    identity="$(jq -r '[.properties.configuration.secrets[]? | select(.keyVaultUrl) | .identity][0] // empty' <<<"$refs")"
    UAMI_CORE_ID="$identity"
    principal="$(az identity show --ids "$identity" --query principalId -o tsv)" || return 1
  else
    UAMI_CORE_CLIENT_ID="$(jq -r '[.items[]? | select(.metadata.name == "fdai-kv-core") | .spec.parameters.clientID][0] // empty' <<<"$refs")"
    TENANT_ID="$(jq -r '[.items[]? | select(.metadata.name == "fdai-kv-core") | .spec.parameters.tenantId][0] // empty' <<<"$refs")"
    principal="$(az identity list -g "$RG" -o json | jq -r --arg c "$UAMI_CORE_CLIENT_ID" '[.[] | select(.clientId == $c) | .principalId][0] // empty')" || return 1
  fi
  if [[ -z "$principal" ]]; then
    echo "ERROR: could not find the managed identity that Core uses to read Key Vault '${FDAI_KV_NAME}'." >&2
    return 1
  fi
  fdai_kv_ensure_grants "${principal}|installation-credential" "${principal}|entitlement-recipient" || rc=$?
  if [[ "$rc" -ne 0 ]]; then
    echo "ERROR: Core cannot read its licensing secrets in Key Vault '${FDAI_KV_NAME}' yet. An administrator can run:" >&2
    fdai_kv_print_grant_commands "${principal}|installation-credential" "${principal}|entitlement-recipient" >&2
    return 1
  fi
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
      local core_id="/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${ca_core}"
      local core_url="https://management.azure.com${core_id}?api-version=2025-01-01"
      local kv_rc=0 core_json
      local core_list_secrets_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${ca_core}/listSecrets?api-version=2025-01-01"
      local existing_secrets
      if ! existing_secrets="$(az rest --method post --uri "$core_list_secrets_url" --query 'value' -o json 2>/dev/null)" || ! jq -e 'type == "array"' <<<"$existing_secrets" >/dev/null 2>&1; then
        echo "ERROR: could not read existing Core Container App secrets via listSecrets (refusing to overwrite secrets with an empty array)." >&2
        return 1
      fi
      core_json="$(jq -c '{properties:{configuration:{secrets:.}}}' <<<"$existing_secrets")"
      prepare_upgrade_key_vault "$core_json" || kv_rc=$?
      if [[ "$kv_rc" -eq 0 ]]; then
        store_licensing_in_key_vault || return 1
        if ! fdai_aca_patch_secrets "$core_id" "$(fdai_kv_strip_ref_values <<<"$existing_secrets" \
          | jq -c --argjson add "$(fdai_kv_ref_json "$UAMI_CORE_ID" installation-credential entitlement-recipient)" \
            '[.[] | select(.name != "installation-credential" and .name != "entitlement-recipient")] + $add')"; then
          return 1
        fi
      elif [[ "$kv_rc" -ne 3 ]]; then
        return 1
      else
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
      fi
      az_retry containerapp update -g "$RG" -n "$ca_core" \
        --set-env-vars "${CORE_LICENSING_ENV[@]}" \
          "FDAI_RUNTIME_INSTALLATION_CREDENTIAL=secretref:installation-credential" \
          "FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY=secretref:entitlement-recipient" -o none
    fi
    local ca_operator="${CA_OPERATOR_NAME:-ca-fdai-operator-api}"
    local -a remove_panel_args=()
    if [[ -z "${STENCIL_PROFILE:-}" ]]; then
      remove_panel_args=(--remove-env-vars FDAI_STENCIL_ENABLED_PANELS)
    fi
    az_retry containerapp update -g "$RG" -n "$ca_console" \
      "${remove_panel_args[@]}" --set-env-vars "${env_list[@]}" -o none
    az_retry containerapp update -g "$RG" -n "$ca_operator" \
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
      local aks_kv_rc=0 classes
      classes="$(fdai_kv_aks_classes "$K8S_NAMESPACE")" || return 1
      prepare_upgrade_key_vault "$classes" || aks_kv_rc=$?
      [[ "$aks_kv_rc" -eq 0 || "$aks_kv_rc" -eq 3 ]] || return 1
      mount_aks_licensing || return 1
      if [[ "$aks_kv_rc" -eq 0 ]]; then
        kubectl -n "$K8S_NAMESPACE" get deployment fdai-core-control-plane -o json \
          | fdai_kv_aks_attach fdai-kv-core-licensing FDAI_RUNTIME_INSTALLATION_CREDENTIAL FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY \
          | kubectl set env --local -f - "${CORE_LICENSING_ENV[@]}" -o json \
          | kubectl -n "$K8S_NAMESPACE" replace -f - >/dev/null || return 1
        converge_aks_licensing || return 1
      else
        kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane \
          --from=secret/fdai-native-licensing "${CORE_LICENSING_ENV[@]}" >/dev/null
        kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
      fi
    fi
    local -a k8s_remove_panel_args=()
    if [[ -z "${STENCIL_PROFILE:-}" ]]; then
      k8s_remove_panel_args=("FDAI_STENCIL_ENABLED_PANELS-")
    fi
    local -a vault_reads=()
    mapfile -t vault_reads < <(fdai_kv_aks_reads_env "$K8S_NAMESPACE")
    kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-console-v1 \
      "${k8s_remove_panel_args[@]}" "${env_list[@]}" "${vault_reads[@]}" >/dev/null
    kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-operator-service \
      "${k8s_remove_panel_args[@]}" "${env_list[@]}" >/dev/null
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-console-v1 --timeout=240s
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
  fi
  echo "[deploy-console-azure] In-place edition upgrade converged to '${target_ed}' (DB and Entra preserved)."
}

# Resolve the Lifecycle Agent image: explicit override > signed release digest
# (`lifecycle-agent` component of fdai.application-release.v1) > legacy tag fallback.
lifecycle_agent_image() {
  local digest=""
  if [[ -n "${LIFECYCLE_AGENT_IMAGE:-}" ]]; then
    printf '%s' "$LIFECYCLE_AGENT_IMAGE"
    return 0
  fi
  if [[ -n "${VERIFIED_INSTALL_RELEASE:-}" ]]; then
    digest="$(jq -er '.images["lifecycle-agent"] | strings | select(test("^sha256:[0-9a-f]{64}$"))' <<<"$VERIFIED_INSTALL_RELEASE" 2>/dev/null || true)"
    if [[ -n "$digest" ]]; then
      printf '%s/fdai-lifecycle-agent@%s' "$ACR_LOGIN" "$digest"
      return 0
    fi
  fi
  echo "[deploy-console-azure] WARN: no signed lifecycle-agent digest available; falling back to ${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG}." >&2
  printf '%s/fdai-lifecycle-agent:%s' "$ACR_LOGIN" "$IMAGE_TAG"
}

# Durable /state for the ACA Lifecycle Agent: a dedicated Azure Files (SMB) share holding the
# agent Ed25519 key, journal and heartbeat. Without it every restart regenerates the agent key
# (Hub then rejects state/reports) and journal replay protection is lost.
ensure_lifecycle_agent_aca_state_storage() {
  local agent_uami_id="$1" location="$2" sa share="fdai-agent-state" sa_id principal allow_keys
  sa="${LIFECYCLE_AGENT_STORAGE_ACCOUNT:-stfdaiagt$(printf '%s/%s' "${SUB_ID,,}" "${RG,,}" | sha256sum | cut -c1-12)}"
  if ! az storage account show -g "$RG" -n "$sa" >/dev/null 2>&1; then
    local -a sa_args=(--allow-shared-key-access false)
    if [[ "${NETWORK_MODE:-public}" != "public" ]]; then
      sa_args+=(--public-network-access Disabled --default-action Deny)
    fi
    local -a sa_tags=()
    if declare -F az_tag_args_for_component >/dev/null 2>&1; then
      az_tag_args_for_component "lifecycle-agent"
      sa_tags=("${AZ_COMP_TAG_CLI_ARGS[@]}")
    fi
    az storage account create -g "$RG" -n "$sa" -l "$location" \
      --sku Standard_LRS --kind StorageV2 --https-only true --min-tls-version TLS1_2 \
      --allow-blob-public-access false "${sa_args[@]}" ${sa_tags[@]+"${sa_tags[@]}"} -o none
  fi
  if ! az storage share-rm show -g "$RG" --storage-account "$sa" -n "$share" >/dev/null 2>&1; then
    az storage share-rm create -g "$RG" --storage-account "$sa" -n "$share" --quota 1 -o none
  fi
  az storage account file-service-properties update -g "$RG" --account-name "$sa" \
    --enable-delete-retention true --delete-retention-days 14 -o none 2>/dev/null \
    || echo "[deploy-console-azure] WARN: could not enable share soft delete on '${sa}'." >&2
  sa_id="$(az storage account show -g "$RG" -n "$sa" --query id -o tsv)"
  if [[ "${NETWORK_MODE:-public}" != "public" ]] && declare -F ensure_private_endpoint_and_dns >/dev/null 2>&1; then
    ensure_private_endpoint_and_dns "privatelink.file.core.windows.net" "file" "$sa_id" \
      "pep-${sa}-file" "psc-${sa}-file" "${PRIVATE_DNS_LINK_NAME:-link-${VNET_NAME:-fdai}-file}" \
      "${RESOLVED_VNET_NAME:-${VNET_NAME:-}}" "${SUBNET_PE:-}"
    az storage account update -g "$RG" -n "$sa" --public-network-access Disabled --default-action Deny -o none 2>/dev/null || true
  fi
  allow_keys="$(az storage account show -g "$RG" -n "$sa" --query allowSharedKeyAccess -o tsv 2>/dev/null || echo false)"
  if [[ -z "$allow_keys" || "${allow_keys,,}" == "false" ]]; then
    principal="$(az identity show --ids "$agent_uami_id" --query principalId -o tsv)"
    az storage account update -g "$RG" -n "$sa" --enable-smb-oauth true -o none
    az containerapp env identity assign -g "$RG" -n "$ENV_NAME" --user-assigned "$agent_uami_id" -o none
    if declare -F ensure_role_assignment_with_readback >/dev/null 2>&1; then
      ensure_role_assignment_with_readback "$principal" "Storage File Data SMB MI Admin" "$sa_id" "lifecycle-agent" "a235d3ee-5935-4cfb-8cc5-a3303ad5995e"
    else
      az role assignment create --assignee-object-id "$principal" --assignee-principal-type ServicePrincipal \
        --role "a235d3ee-5935-4cfb-8cc5-a3303ad5995e" --scope "$sa_id" -o none 2>/dev/null || true
    fi
    az containerapp env storage set -g "$RG" -n "$ENV_NAME" --storage-name agentstate \
      --azure-file-account-name "$sa" --azure-file-share-name "$share" \
      --azure-file-identity "$agent_uami_id" --access-mode ReadWrite -o none
  else
    local sa_key
    sa_key="$(az storage account keys list -g "$RG" -n "$sa" --query '[0].value' -o tsv)"
    az containerapp env storage set -g "$RG" -n "$ENV_NAME" --storage-name agentstate \
      --azure-file-account-name "$sa" --azure-file-account-key "$sa_key" \
      --azure-file-share-name "$share" --access-mode ReadWrite -o none
    unset sa_key
  fi
}

# Health endpoint served by fdai-agent when FDAI_AGENT_HEALTH_ADDR is set (GET /healthz).
# Distroless images cannot run exec probes, so liveness uses httpGet. Set
# LIFECYCLE_AGENT_HEALTH_PROBES=0 only for agent images that predate the health server.
LIFECYCLE_AGENT_HEALTH_PORT=8086

# Optional Lifecycle Agent deployment (`--with-lifecycle-agent`) so Lite and Enterprise
# installations auto-report edition/topology state and reconcile signed Hub Plans.
deploy_lifecycle_agent() {
  [[ "${WITH_LIFECYCLE_AGENT:-0}" -eq 1 ]] || return 0
  local inst_id="${LIFECYCLE_INSTALLATION_ID:-site-${INSTALLATION_BINDING:0:16}}"
  local agent_image
  agent_image="$(lifecycle_agent_image)"
  local agent_uami_id="${UAMI_AGENT_ID:-$UAMI_CORE_ID}"
  local agent_uami_client_id="${UAMI_AGENT_CLIENT_ID:-$UAMI_CORE_CLIENT_ID}"
  local agent_sa="fdai-lifecycle-agent-sa"
  local health_probes="${LIFECYCLE_AGENT_HEALTH_PROBES:-1}"
  local health_addr=""
  [[ "$health_probes" == "1" ]] && health_addr="0.0.0.0:${LIFECYCLE_AGENT_HEALTH_PORT}"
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
      "FDAI_AGENT_KEY_FILE=/state/agent-ed25519.pkcs8"
      "FDAI_AGENT_JOURNAL_FILE=/state/agent-journal.json"
      "FDAI_AGENT_HEARTBEAT_FILE=/state/agent-heartbeat"
      "AZURE_CLIENT_ID=${agent_uami_client_id}"
    )
    [[ -n "$health_addr" ]] && agent_env+=("FDAI_AGENT_HEALTH_ADDR=${health_addr}")
    local env_json env_id env_loc tags_json='{}' probes_json='[]' body_file
    env_json="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query '{id:id,location:location}' -o json)"
    env_id="$(jq -r '.id' <<<"$env_json")"
    env_loc="$(jq -r '.location' <<<"$env_json")"
    ensure_lifecycle_agent_aca_state_storage "$agent_uami_id" "${REGION:-$env_loc}"
    if declare -F az_tags_json_for_component >/dev/null 2>&1; then
      tags_json="$(az_tags_json_for_component "lifecycle-agent")"
    fi
    if [[ -n "$health_addr" ]]; then
      probes_json="$(jq -cn --argjson port "$LIFECYCLE_AGENT_HEALTH_PORT" '[
        {type:"Startup", httpGet:{path:"/healthz", port:$port, scheme:"HTTP"}, initialDelaySeconds:5, periodSeconds:10, timeoutSeconds:5, failureThreshold:10},
        {type:"Readiness", httpGet:{path:"/healthz", port:$port, scheme:"HTTP"}, periodSeconds:15, timeoutSeconds:5, failureThreshold:3},
        {type:"Liveness", httpGet:{path:"/healthz", port:$port, scheme:"HTTP"}, periodSeconds:30, timeoutSeconds:5, failureThreshold:3}
      ]')"
    fi
    body_file="$(mktemp /tmp/.fdai-agent-app-put-XXXXXX.json)"
    printf '%s\n' "${agent_env[@]}" | jq -Rsc \
      --arg loc "$env_loc" --arg envId "$env_id" --arg uami "$agent_uami_id" --arg acr "$ACR_LOGIN" \
      --arg img "$agent_image" --argjson tags "$tags_json" --argjson probes "$probes_json" '
      [split("\n")[] | select(length > 0) | (index("=")) as $i | {name: .[:$i], value: .[$i+1:]}] as $env |
      ({
        location: $loc,
        identity: { type: "UserAssigned", userAssignedIdentities: { ($uami): {} } },
        properties: {
          environmentId: $envId,
          configuration: {
            activeRevisionsMode: "Single",
            registries: [{ server: $acr, identity: $uami }]
          },
          template: {
            scale: { minReplicas: 1, maxReplicas: 1 },
            volumes: [
              { name: "agentstate", storageType: "AzureFile", storageName: "agentstate",
                mountOptions: "uid=65532,gid=65532,dir_mode=0700,file_mode=0600,nobrl" }
            ],
            containers: [{
              name: "lifecycle-agent",
              image: $img,
              resources: { cpu: 0.25, memory: "0.5Gi" },
              env: $env,
              probes: $probes,
              volumeMounts: [{ volumeName: "agentstate", mountPath: "/state" }]
            }]
          }
        }
      } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' >"$body_file"
    local put_rc=0
    put_aca_resource_with_acr_retry \
      "https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${ca_agent}?api-version=2025-01-01" \
      "$body_file" "$ca_agent" || put_rc=$?
    rm -f "$body_file"
    [[ "$put_rc" -eq 0 ]] || { echo "ERROR: Lifecycle Agent ACA PUT failed for '${ca_agent}'." >&2; return 1; }
    echo "[deploy-console-azure] Lifecycle Agent '${ca_agent}' configured for Hub '${LIFECYCLE_HUB_URL}' (installation=${inst_id}, image=${agent_image}, /state=Azure Files)."
  else
    if [[ -n "${AKS_OIDC_ISSUER:-}" && -n "${UAMI_AGENT:-}" ]]; then
      az identity federated-credential create -g "$RG" --identity-name "$UAMI_AGENT" \
        --name "aks-${K8S_NAMESPACE}-lifecycle-agent" \
        --issuer "$AKS_OIDC_ISSUER" \
        --subject "system:serviceaccount:${K8S_NAMESPACE}:${agent_sa}" \
        --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true
    fi
    local health_env="" probes_yaml=""
    if [[ -n "$health_addr" ]]; then
      health_env="            - { name: FDAI_AGENT_HEALTH_ADDR, value: \"${health_addr}\" }"
      probes_yaml="          ports:
            - { name: health, containerPort: ${LIFECYCLE_AGENT_HEALTH_PORT}, protocol: TCP }
          startupProbe:
            httpGet: { path: /healthz, port: health }
            periodSeconds: 10
            failureThreshold: 18
          readinessProbe:
            httpGet: { path: /healthz, port: health }
            periodSeconds: 15
          livenessProbe:
            httpGet: { path: /healthz, port: health }
            periodSeconds: 30
            failureThreshold: 3"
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
# fdai-ignore: fdai-ql/k8s-default-serviceaccount-automount reason=the agent changes its namespace through the Kubernetes API
automountServiceAccountToken: true # fdai-ignore: fdai-ql/k8s-automount-sa-token reason=the agent changes its namespace through the Kubernetes API
---
# Pre-create the empty staged-entitlement Secret without data/stringData so re-applies preserve
# any carrier already staged by fdai-lifecycle-agent. Because the Secret exists before the agent
# starts, the Role below needs no unnamed secrets create verb (C-6).
apiVersion: v1
kind: Secret
metadata:
  name: fdai-staged-entitlement
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
type: Opaque
---
# Least privilege for the in-cluster Kubernetes API client: rollouts of the FDAI
# deployments (get/list/watch/patch/update + replicaset/pod status) and only the pre-created
# staged entitlement Secret (get/update/patch scoped by resourceNames, no unnamed create).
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
    resources: ["deployments"]
    verbs: ["get", "list", "watch", "patch", "update"]
  - apiGroups: ["apps"]
    resources: ["replicasets"]
    verbs: ["get", "list", "watch"]
  - apiGroups: [""]
    resources: ["pods"]
    verbs: ["get", "list", "watch"]
  - apiGroups: [""]
    resources: ["secrets"]
    resourceNames: ["fdai-staged-entitlement"]
    verbs: ["get", "update", "patch"]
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
# Durable agent key, journal and heartbeat (default StorageClass, single writer).
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: fdai-lifecycle-agent-state
  labels:
    app.kubernetes.io/name: fdai-lifecycle-agent
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: lifecycle-agent
    fdai.io/managed: "true"
spec:
  accessModes: ["ReadWriteOnce"]
  resources:
    requests:
      storage: 1Gi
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
  strategy:
    type: Recreate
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
      # fdai-ignore: fdai-ql/k8s-default-serviceaccount-automount reason=the agent changes its namespace through the Kubernetes API
      automountServiceAccountToken: true # fdai-ignore: fdai-ql/k8s-automount-sa-token reason=the agent changes its namespace through the Kubernetes API
      securityContext:
        runAsNonRoot: true
        runAsUser: 65532
        runAsGroup: 65532
        fsGroup: 65532
        fsGroupChangePolicy: OnRootMismatch
        seccompProfile:
          type: RuntimeDefault
      volumes:
        - name: agent-state
          persistentVolumeClaim:
            claimName: fdai-lifecycle-agent-state
        - name: agent-tmp
          emptyDir:
            sizeLimit: 64Mi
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
          volumeMounts:
            - { name: agent-state, mountPath: /state }
            - { name: agent-tmp, mountPath: /tmp }
${probes_yaml}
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
            - { name: FDAI_AGENT_KEY_FILE, value: "/state/agent-ed25519.pkcs8" }
            - { name: FDAI_AGENT_JOURNAL_FILE, value: "/state/agent-journal.json" }
            - { name: FDAI_AGENT_HEARTBEAT_FILE, value: "/state/agent-heartbeat" }
${health_env}
EOF
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-lifecycle-agent --timeout=240s
    echo "[deploy-console-azure] Lifecycle Agent deployment/fdai-lifecycle-agent ready (installation=${inst_id}, image=${agent_image}, /state=PVC)."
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
