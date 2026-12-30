#!/usr/bin/env bash
# Asks Azure whether it would accept the planned resources, before the first one is created. Every call
# only reads. Source it after install-readiness.sh and key-vault.sh.
#
# One Azure answer is not enough, so the check asks in three ways:
#   policy    Azure Policy, for each planned resource. The deployment validation lets some denials pass.
#   plan      Deployment validation of all resources together: names, regions, sizes, quota.
#   services  Limits that neither of them reports, such as a region closed for PostgreSQL, or a name that is in
#             use in Azure. The deployment validation accepts the name of a deleted Key Vault, for example.
#
# Each result is one line: FDAI_PLAN_CHECK_JSON={id, status, detail}. Status is pass, warn, fail or
# unverified. The planned names and settings come from the variables of deploy-console-azure.sh.
# deploy-lifecycle-hub-azure.sh sets the same variables for its resources, and three of its own:
#   FDAI_PLAN_APP    the container app. Only this app makes the resource group a running installation.
#   FDAI_PLAN_IMAGE  the image that Container Apps pulls without a sign-in. An empty value is a finding, and
#                    FDAI_PLAN_IMAGE_PROBLEM says why: unreadable, unsigned, built or unknown.
#   FDAI_PLAN_VNET   0 when the installation creates no VNet.
# An empty ACR_NAME plans no container registry.
# The Lifecycle Hub never takes over resources of FDAI, so a planned name that FDAI uses is a finding too.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Node sizes for AKS, in the order of preference. A subscription can lack a whole generation in a region.
FDAI_AKS_VM_SIZES="Standard_D2ds_v5 Standard_D2ads_v5 Standard_D2s_v5 Standard_D2ds_v4 Standard_D2s_v4 Standard_D2ds_v7 Standard_D2s_v7 Standard_D2als_v7 Standard_B2ms"

_fdai_plan_arm() { printf '%s' "${FDAI_ARM_ENDPOINT:-https://management.azure.com}"; }
_fdai_plan_rest() { timeout "${FDAI_PLAN_CHECK_TIMEOUT:-60}" az rest -o json --only-show-errors "$@" </dev/null; }

# Print the first usable node size of region $2 in subscription $1. Returns 1 when no size of the list is
# offered, and 2 when Azure cannot be asked.
fdai_plan_aks_vm_size() {
  local answer offered size
  answer="$(_fdai_plan_rest --method get --url "$(_fdai_plan_arm)/subscriptions/$1/providers/Microsoft.Compute/skus?api-version=2021-07-01&\$filter=location%20eq%20'$2'" 2>/dev/null \
    | jq -r '[.value[] | select(.resourceType == "virtualMachines")] | length, ([.[] | select((.restrictions // []) | all(.type == "Zone"))] | sort_by((.restrictions // []) | length)[] | .name)' 2>/dev/null)" || return 2
  [[ "$answer" =~ ^[1-9] ]] || return 2
  offered="$(tail -n +2 <<<"$answer")"
  for size in $FDAI_AKS_VM_SIZES; do
    if grep -qx "$size" <<<"$offered"; then echo "$size"; return 0; fi
  done
  return 1
}

# Print the planned resources as a JSON array of ARM template resources. $1 is the subscription, $2 the node
# size of AKS. A resource with "optional" does not stop the installation when Azure refuses it.
fdai_plan_resources() {
  local sub="$1" vm_size="${2:-}" private=false file=false vnet=false vault_zone
  [[ "$NETWORK_MODE" == "public" ]] || private=true
  if [[ "$RUNTIME" == "aca" && "$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" ]]; then file=true; fi
  if [[ "$private" == true || "$file" == true || "$RUNTIME" == "aks" || "${VNET_CIDR_EXPLICIT:-0}" == "1" || -n "${VNET_NAME_OVERRIDE:-}" ]]; then vnet=true; fi
  [[ "${FDAI_PLAN_VNET:-1}" == "1" ]] || vnet=false
  vault_zone="$(FDAI_KV_URI="${FDAI_KV_URI:-https://x.vault.azure.net}" fdai_kv_private_dns_zone)"
  jq -cn --arg sub "$sub" --arg rg "$RG" --arg loc "$REGION" --arg runtime "$RUNTIME" --arg db "$DATABASE_MODE" \
    --argjson private "$private" --argjson file "$file" --argjson vnet "$vnet" --argjson internal "$([[ "${NETWORK_INTERNAL:-0}" == "1" ]] && echo true || echo false)" \
    --argjson production "$([[ "$DEPLOYMENT_MODE" == "production" ]] && echo true || echo false)" \
    --argjson newzones "$([[ "$PRIVATE_DNS_MODE" == "existing" ]] && echo false || echo true)" \
    --argjson purge "$([[ "${KEY_VAULT_PURGE_PROTECTION:-0}" == "1" ]] && echo true || echo false)" \
    --argjson ai "$([[ "${AI_MODEL_MODE:-}" == "auto" ]] && echo true || echo false)" \
    --argjson nsg "$([[ "${AUTO_SUBNET_NSG:-1}" == "1" && -z "${SUBNET_NSG_ID:-}" ]] && echo true || echo false)" \
    --argjson lawprivate "$([[ "${PRIVATE_LAW_ACCESS:-0}" == "1" ]] && echo true || echo false)" \
    --argjson noaccounts "$([[ "${AKS_DISABLE_LOCAL_ACCOUNTS:-0}" == "1" ]] && echo true || echo false)" \
    --arg pgaad "$([[ "${PG_ENTRA_AUTH:-0}" == "1" ]] && echo Enabled || echo Disabled)" \
    --argjson tags "$(az_tags_json_object)" --argjson nodes "${AKS_NODE_COUNT:-3}" --argjson retention "${KEY_VAULT_RETENTION_DAYS:-7}" \
    --arg egress "${EGRESS_MODE:-}" --arg cidr "${VNET_CIDR:-10.42.0.0/24}" --arg aca "${VNET_ACA_PREFIX:-}" --arg pe "${VNET_PE_PREFIX:-}" \
    --arg aksnet "${VNET_AKS_PREFIX:-}" --arg akspe "${VNET_AKS_PE_PREFIX:-}" --arg size "$vm_size" --arg tenant "${FDAI_PLAN_TENANT:-00000000-0000-0000-0000-000000000000}" \
    --arg vnetname "${RESOLVED_VNET_NAME:-}" --arg snaca "${SUBNET_ACA:-snet-aca}" --arg snpe "${SUBNET_PE:-snet-pe}" --arg snaks "${AKS_SUBNET_NAME:-snet-aks}" \
    --arg acr "$ACR_NAME" --arg acrsku "${ACR_SKU:-Basic}" --arg kv "$KEY_VAULT_NAME" --arg law "${LAW_NAME:-}" --arg appi "${APPI_NAME:-}" --arg env "${ENV_NAME:-}" \
    --arg uami "${UAMI_CONSOLE:-id-fdai}" --arg st "${STORAGE_ACCOUNT:-}" --arg sttype "${STORAGE_TYPE:-}" --arg pg "${PG_SERVER:-}" --arg extpg "${EXISTING_PG_SERVER:-}" \
    --arg aks "${AKS_CLUSTER:-}" --arg aiacc "${AI_ACCOUNT_NAME:-}" --arg vaultzone "$vault_zone" --arg pgzone "privatelink.${FDAI_PG_DNS_SUFFIX:-postgres.database.azure.com}" \
    --arg peacr "${PE_ACR_NAME:-}" --arg pekv "${PE_KV_NAME:-}" --arg pepg "${PE_PG_NAME:-}" --arg pefile "${PE_FILE_NAME:-}" '
    def id($type; $name): "/subscriptions/\($sub)/resourceGroups/\($rg)/providers/\($type)/\($name)";
    def subnet($name): "\(id("Microsoft.Network/virtualNetworks"; $vnetname))/subnets/\($name)";
    def res($type; $api; $name; $props): {type: $type, apiVersion: $api, name: $name, location: $loc, tags: $tags, properties: $props};
    def on($deps): . + {dependsOn: $deps};
    def access: if $private then "Disabled" else "Enabled" end;
    def endpoint($name; $type; $target; $group): res("Microsoft.Network/privateEndpoints"; "2024-05-01"; $name;
        {subnet: {id: subnet($snpe)}, privateLinkServiceConnections: [{name: $name, properties: {privateLinkServiceId: id($type; $target), groupIds: [$group]}}]})
      | on([id("Microsoft.Network/virtualNetworks"; $vnetname), id($type; $target)]);
    def zone($name): {type: "Microsoft.Network/privateDnsZones", apiVersion: "2020-06-01", name: $name, location: "global", tags: $tags, properties: {}};
    ("nsg-\($vnetname)"[0:80]) as $nsgname
    | (if $nsg then {networkSecurityGroup: {id: id("Microsoft.Network/networkSecurityGroups"; $nsgname)}} else {} end) as $guard
    | (if $egress == "udr" then {routeTable: {id: id("Microsoft.Network/routeTables"; "rt-\($vnetname)")}}
       elif $egress == "nat" then {natGateway: {id: id("Microsoft.Network/natGateways"; "ng-\($vnetname)")}} else {} end) as $out
    | ($vnet and $nsg) as $withnsg | ($db == "managed" and $extpg == "") as $newpg
    | [ (if $acr != "" then (res("Microsoft.ContainerRegistry/registries"; "2023-07-01"; $acr; {adminUserEnabled: false, publicNetworkAccess: access}) + {sku: {name: $acrsku}}) else empty end),
        res("Microsoft.KeyVault/vaults"; "2023-07-01"; $kv; {tenantId: $tenant, sku: {family: "A", name: "standard"}, enableRbacAuthorization: true, softDeleteRetentionInDays: $retention, publicNetworkAccess: access,
            networkAcls: {bypass: "AzureServices", defaultAction: (if $private then "Deny" else "Allow" end)}}
          + (if $purge then {enablePurgeProtection: true} else {} end)),
        (res("Microsoft.ManagedIdentity/userAssignedIdentities"; "2023-01-31"; $uami; null) | del(.properties)),
        (if $withnsg then res("Microsoft.Network/networkSecurityGroups"; "2024-05-01"; $nsgname; {}) else empty end),
        (if $egress == "udr" then res("Microsoft.Network/routeTables"; "2024-05-01"; "rt-\($vnetname)"; {routes: []}) else empty end),
        (if $egress == "nat" then
          (res("Microsoft.Network/publicIPAddresses"; "2024-05-01"; "pip-ng-\($vnetname)"; {publicIPAllocationMethod: "Static"}) + {sku: {name: "Standard"}}),
          (res("Microsoft.Network/natGateways"; "2024-05-01"; "ng-\($vnetname)"; {publicIpAddresses: [{id: id("Microsoft.Network/publicIPAddresses"; "pip-ng-\($vnetname)")}]})
            + {sku: {name: "Standard"}} | on([id("Microsoft.Network/publicIPAddresses"; "pip-ng-\($vnetname)")])) else empty end),
        (if $vnet then res("Microsoft.Network/virtualNetworks"; "2024-05-01"; $vnetname; {addressSpace: {addressPrefixes: [$cidr]}, subnets: (
            [ (if $runtime == "aca" then {name: $snaca, properties: ({addressPrefix: $aca, delegations: [{name: "aca", properties: {serviceName: "Microsoft.App/environments"}}]} + $guard + $out)}
               else {name: $snaks, properties: ({addressPrefix: (if $private then $aksnet else $cidr end)} + $guard + $out)} end),
              (if $private or $file then {name: $snpe, properties: ({addressPrefix: (if $runtime == "aca" then $pe else $akspe end), privateEndpointNetworkPolicies: "Disabled"} + $guard)} else empty end) ])})
          | on([ (if $withnsg then id("Microsoft.Network/networkSecurityGroups"; $nsgname) else empty end),
                 (if $egress == "udr" then id("Microsoft.Network/routeTables"; "rt-\($vnetname)") else empty end),
                 (if $egress == "nat" then id("Microsoft.Network/natGateways"; "ng-\($vnetname)") else empty end) ]) else empty end),
        (if $law != "" then res("Microsoft.OperationalInsights/workspaces"; "2023-09-01"; $law; {sku: {name: "PerGB2018"}, retentionInDays: 30, publicNetworkAccessForIngestion: (if $lawprivate then "Disabled" else "Enabled" end), publicNetworkAccessForQuery: (if $lawprivate then "Disabled" else "Enabled" end)}) else empty end),
        (if $law != "" and $appi != "" then (res("Microsoft.Insights/components"; "2020-02-02"; $appi; {Application_Type: "web", WorkspaceResourceId: id("Microsoft.OperationalInsights/workspaces"; $law)})
          + {kind: "web", optional: true} | on([id("Microsoft.OperationalInsights/workspaces"; $law)])) else empty end),
        (if $runtime == "aca" then (res("Microsoft.App/managedEnvironments"; "2024-03-01"; $env; {workloadProfiles: [{name: "Consumption", workloadProfileType: "Consumption"}]}
          + (if $vnet then {vnetConfiguration: {internal: $internal, infrastructureSubnetId: subnet($snaca)}} else {} end))
          | on([if $vnet then id("Microsoft.Network/virtualNetworks"; $vnetname) else empty end])) else empty end),
        (if $runtime == "aks" and $size != "" then (res("Microsoft.ContainerService/managedClusters"; "2024-09-01"; $aks; {dnsPrefix: ($aks[0:50]),
            apiServerAccessProfile: {enablePrivateCluster: ($private and $internal)}, oidcIssuerProfile: {enabled: true}, networkProfile: {networkPlugin: "azure", networkPluginMode: "overlay"},
            disableLocalAccounts: $noaccounts, aadProfile: (if $noaccounts then {managed: true, enableAzureRBAC: true} else null end),
            addonProfiles: {azurepolicy: {enabled: true}, azureKeyvaultSecretsProvider: {enabled: true}},
            agentPoolProfiles: [{name: "fdai", mode: "System", count: $nodes, vmSize: $size, osType: "Linux", vnetSubnetID: subnet($snaks)}]})
          + {identity: {type: "SystemAssigned"}} | on([id("Microsoft.Network/virtualNetworks"; $vnetname)])) else empty end),
        (if $file then (res("Microsoft.Storage/storageAccounts"; "2023-01-01"; $st; {supportsHttpsTrafficOnly: ($sttype != "NfsAzureFile"), minimumTlsVersion: "TLS1_2", allowBlobPublicAccess: false,
            allowSharedKeyAccess: false, publicNetworkAccess: access} + (if $private then {networkAcls: {defaultAction: "Deny"}} else {} end))
          + (if $sttype == "NfsAzureFile" then {kind: "FileStorage", sku: {name: "Premium_LRS"}} else {kind: "StorageV2", sku: {name: "Standard_LRS"}} end)) else empty end),
        (if $newpg then (res("Microsoft.DBforPostgreSQL/flexibleServers"; "2024-08-01"; $pg; {version: "16", createMode: "Create", administratorLogin: "fdaiadmin", administratorLoginPassword: "Check-only-0-never-used",
            storage: {storageSizeGB: 32}, network: {publicNetworkAccess: access}, backup: {backupRetentionDays: (if $production then 35 else 7 end), geoRedundantBackup: (if $production then "Enabled" else "Disabled" end)},
            highAvailability: {mode: (if $production then "ZoneRedundant" else "Disabled" end)}, authConfig: {activeDirectoryAuth: $pgaad, passwordAuth: "Enabled"}})
          + {sku: (if $production then {name: "Standard_D2ds_v5", tier: "GeneralPurpose"} else {name: "Standard_B1ms", tier: "Burstable"} end)}) else empty end),
        (if $ai then (res("Microsoft.CognitiveServices/accounts"; "2024-10-01"; $aiacc; {customSubDomainName: $aiacc, publicNetworkAccess: access, disableLocalAuth: true})
          + {kind: "OpenAI", sku: {name: "S0"}, optional: true}) else empty end),
        (if $private then (if $acr != "" then endpoint($peacr; "Microsoft.ContainerRegistry/registries"; $acr; "registry") else empty end), endpoint($pekv; "Microsoft.KeyVault/vaults"; $kv; "vault"),
          (if $newpg then endpoint($pepg; "Microsoft.DBforPostgreSQL/flexibleServers"; $pg; "postgresqlServer") else empty end) else empty end),
        (if $file and ($private or $sttype == "NfsAzureFile") then endpoint($pefile; "Microsoft.Storage/storageAccounts"; $st; "file") else empty end),
        (if $newzones then (if $private then (if $acr != "" then zone("privatelink.azurecr.io") else empty end), zone($vaultzone), (if $newpg then zone($pgzone) else empty end) else empty end),
          (if $file and ($private or $sttype == "NfsAzureFile") then zone("privatelink.file.core.windows.net") else empty end) else empty end)
      ]'
}

# Ask Azure Policy about each resource of the JSON array $3. $4 is the state of the resource group.
_fdai_plan_policy() {
  local sub="$1" rg="$2" resources="$3" state="$4" scope dir n i running=0 denied unread
  scope="$(_fdai_plan_arm)/subscriptions/${sub}"
  [[ "$state" == "new" ]] || scope+="/resourceGroups/${rg}"
  dir="$(mktemp -d)"
  n="$(jq 'length' <<<"$resources")"
  for ((i = 0; i < n; i++)); do
    jq -c --argjson i "$i" '.[$i] | {resourceDetails: {apiVersion, resourceContent: del(.apiVersion, .dependsOn, .optional)}}' <<<"$resources" >"$dir/$i.body"
    { _fdai_plan_rest --method post --url "${scope}/providers/Microsoft.PolicyInsights/checkPolicyRestrictions?api-version=2023-03-01" \
        --body "@$dir/$i.body" >"$dir/$i.out" 2>/dev/null || rm -f "$dir/$i.out"; } &
    running=$((running + 1))
    if (( running >= 5 )); then wait -n || true; running=$((running - 1)); fi
  done
  wait
  # One line for each denial: stop or allowed, type, name, kind, assignment. The installation goes on without an
  # optional resource, and it changes to SMB by itself when a policy refuses the NFS share.
  denied="$(for ((i = 0; i < n; i++)); do
    [[ -s "$dir/$i.out" ]] || continue
    jq -r --argjson r "$(jq -c --argjson i "$i" '.[$i]' <<<"$resources")" '
      [.contentEvaluationResult.policyEvaluations[]? | select(.evaluationResult == "NonCompliant" and ((.effectDetails.policyEffect // "deny") | ascii_downcase) == "deny")
        | (.policyInfo.policyAssignmentId // .policyInfo.policyDefinitionId // "")] | unique | .[]
      | [(if $r.optional or $r.kind == "FileStorage" then "allowed" else "stop" end), $r.type, $r.name, ($r.kind // "-"), .] | @tsv' "$dir/$i.out" 2>/dev/null || true
  done)"
  unread=0
  for ((i = 0; i < n; i++)); do [[ -s "$dir/$i.out" ]] || unread=$((unread + 1)); done
  rm -rf "$dir"
  local type name assignment title fails="" notes="" group entry count
  for group in stop allowed; do
    while IFS= read -r assignment; do
      [[ -n "$assignment" ]] || continue
      title="$(_fdai_plan_rest --method get --url "$(_fdai_plan_arm)${assignment}?api-version=2023-04-01" 2>/dev/null | jq -r '.properties.displayName // empty' 2>/dev/null || true)"
      entry="" count=0
      while IFS=$'\t' read -r _ type name _ _; do
        count=$((count + 1))
        [[ "$count" -gt 3 ]] || entry+="${entry:+, }${name} (${type##*/})"
      done < <(awk -F '\t' -v g="$group" -v a="$assignment" '$1 == g && $5 == a' <<<"$denied")
      [[ "$count" -le 3 ]] || entry+=" +$((count - 3))"
      entry="'${title:-${assignment##*/}}' -> ${entry}"
      if [[ "$group" == "stop" ]]; then fails+="${fails:+; }${entry}"; else notes+="${notes:+; }${entry}"; fi
    done < <(awk -F '\t' -v g="$group" '$1 == g {print $5}' <<<"$denied" | sort -u)
  done
  if [[ -n "$fails" ]]; then
    fdai_net_check policy fail "Azure Policy refuses planned resources: ${fails}. Ask the policy owner for an exemption, or change the setting that the policy names."
  elif [[ "$unread" -eq "$n" ]]; then
    fdai_net_check policy unverified "Azure Policy cannot be asked with this account, so a policy can still stop the installation."
  elif [[ -n "$notes" ]]; then
    fdai_net_check policy warn "Azure Policy refuses resources that the installation can do without or replace: ${notes}."
  elif [[ "$unread" -gt 0 ]]; then
    fdai_net_check policy unverified "Azure Policy accepts the planned resources, but gave no answer for ${unread} of ${n}."
  else
    fdai_net_check policy pass "Azure Policy accepts all ${n} planned resources."
  fi
}

# Print the causes in an Azure error answer on stdin, one per line: code<TAB>message. The same message for
# several resources is printed once.
_fdai_plan_errors() {
  jq -r '
    def leaves: if ((.details // []) | length) > 0 then .details[] | leaves else . end;
    [(.error // .) | objects | leaves | select(.code or .message)
      | {code: (.code // "Error"), message: ((.message // .code) | gsub("[\\s]+"; " ") | .[0:300])}]
    | group_by(.message | gsub("\u0027[^\u0027]*\u0027"; "")) | map(.[0] + {more: (length - 1)}) | .[0:4][]
    | [.code, .message + (if .more > 0 then " (+\(.more))" else "" end)] | @tsv' 2>/dev/null
}

# _fdai_plan_validation <URL> <file with the request>: print the answer of Azure. Azure often answers later. The
# Azure CLI then waits 30 seconds for a result that is ready after 5, so this asks more often.
_fdai_plan_validation() {
  local url="$1" token dir code next deadline=$((SECONDS + ${FDAI_PLAN_CHECK_TIMEOUT:-90}))
  local -a request=(--data "@$2" -H 'Content-Type: application/json')
  token="$(az account get-access-token --subscription "$3" --query accessToken -o tsv --only-show-errors 2>/dev/null </dev/null)" && [[ -n "$token" ]] || return 1
  dir="$(mktemp -d)"
  while :; do
    # The token goes through stdin, so no process list shows it.
    code="$(printf 'Authorization: Bearer %s' "$token" | curl -sS --max-time 60 -H @- "${request[@]}" -D "$dir/head" -o "$dir/body" -w '%{http_code}' "$url" 2>/dev/null)" || code=""
    [[ "$code" == "202" && "$SECONDS" -lt "$deadline" ]] || break
    next="$(tr -d '\r' <"$dir/head" | sed -n 's/^[Ll]ocation: *//p' | tail -n 1)"
    [[ "$next" == "$(_fdai_plan_arm)"/* ]] || break
    url="$next" request=()
    sleep "${FDAI_PLAN_CHECK_WAIT:-3}"
  done
  if [[ "$code" =~ ^(200|4[0-9][0-9])$ ]]; then cat "$dir/body"; else code=""; fi
  rm -rf "$dir"
  [[ -n "$code" ]]
}

# Let Azure validate the whole deployment. It creates nothing.
_fdai_plan_validate() {
  local sub="$1" rg="$2" region="$3" resources="$4" state="$5" bad="$6" body errors out rc=0 scope code message auth="" fails="" ignored="" n
  n="$(jq 'length' <<<"$resources")"
  body="$(mktemp)"
  if [[ "$state" == "new" ]]; then
    scope="/subscriptions/${sub}"
    jq -c --arg rg "$rg" --arg loc "$region" --argjson tags "$(az_tags_json_object)" '{location: $loc, properties: {mode: "Incremental", template: {
      "$schema": "https://schema.management.azure.com/schemas/2018-05-01/subscriptionDeploymentTemplate.json#", contentVersion: "1.0.0.0", resources: [
        {type: "Microsoft.Resources/resourceGroups", apiVersion: "2021-04-01", name: $rg, location: $loc, tags: $tags},
        {type: "Microsoft.Resources/deployments", apiVersion: "2022-09-01", name: "fdai-plan-check", resourceGroup: $rg, dependsOn: [$rg], properties: {mode: "Incremental",
          expressionEvaluationOptions: {scope: "inner"}, template: {"$schema": "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#", contentVersion: "1.0.0.0",
            resources: map(del(.optional))}}}]}}}' <<<"$resources" >"$body"
  else
    scope="/subscriptions/${sub}/resourceGroups/${rg}"
    jq -c '{properties: {mode: "Incremental", template: {"$schema": "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#", contentVersion: "1.0.0.0",
      resources: map(del(.optional))}}}' <<<"$resources" >"$body"
  fi
  out="$(_fdai_plan_validation "$(_fdai_plan_arm)${scope}/providers/Microsoft.Resources/deployments/fdai-plan-check/validate?api-version=2024-07-01" "$body" "$sub")" || rc=$?
  rm -f "$body"
  if [[ "$rc" -eq 0 ]] && jq -e '.properties and (.error == null)' >/dev/null 2>&1 <<<"$out"; then
    fdai_net_check plan pass "Azure validated the deployment of all ${n} planned resources: names, region, sizes and quota."
    return 0
  fi
  errors="$(_fdai_plan_errors <<<"$out" || true)"
  while IFS=$'\t' read -r code message; do
    [[ -n "$code" ]] || continue
    case "${code,,}:${message,,}" in
      *authorizationfailed*|*"authorization failed"*|*"does not have authorization"*) auth="${message:-$code}" ;;
      # The installation registers missing providers itself.
      *subscriptionregistration*|*subscriptionnotregistered*) ignored=1 ;;
      *) fails+="${fails:+ | }${message:-$code}" ;;
    esac
  done <<<"$errors"
  if [[ -n "$fails" ]]; then
    fdai_net_check plan "$bad" "Azure would refuse this deployment: ${fails}"
  elif [[ -n "$auth" ]]; then
    fdai_net_check plan warn "This account cannot create all planned resources. The installation stops there and shows the command for an administrator. ${auth}"
  elif [[ -n "$ignored" ]]; then
    fdai_net_check plan unverified "Azure cannot validate the deployment yet, because the subscription has to register resource providers first. The installation does that."
  else
    fdai_net_check plan unverified "Azure did not validate the deployment, so an unknown Azure limit can still stop the installation."
  fi
}

# Can the region create the planned PostgreSQL server? The deployment validation does not say it.
_fdai_plan_database() {
  local sub="$1" region="$2" caps reason
  if ! caps="$(_fdai_plan_rest --method get --url "$(_fdai_plan_arm)/subscriptions/${sub}/providers/Microsoft.DBforPostgreSQL/locations/${region}/capabilities?api-version=2024-08-01" 2>/dev/null)" \
    || ! jq -e '.value[0]' >/dev/null 2>&1 <<<"$caps"; then
    fdai_net_check database unverified "Azure did not say whether ${region} can create an Azure Database for PostgreSQL."
    return 0
  fi
  if [[ "$(jq -r '.value[0].restricted // "Disabled"' <<<"$caps")" == "Enabled" ]]; then
    fdai_net_check database fail "Azure does not let this subscription create an Azure Database for PostgreSQL in ${region}. Choose another region or a setup without this service, or ask Azure support to open the region."
    return 0
  fi
  reason="$(jq -r --argjson production "$([[ "$DEPLOYMENT_MODE" == "production" ]] && echo true || echo false)" --argjson downgrade "$([[ "${ALLOW_PG_DOWNGRADE:-0}" == "1" ]] && echo true || echo false)" '
    .value[0] as $c | [$c.supportedServerEditions[]?.supportedServerSkus[]?] as $skus
    | [$skus[] | select(.name | IN("Standard_D2ds_v5", "Standard_D2ads_v5"))] as $main
    | ($skus | any(.name == "Standard_B1ms")) as $small
    | if $production and ($downgrade | not) then
        if ($main | any((.supportedHaMode // []) | index("ZoneRedundant"))) then "" else "zone redundancy" end
      elif ($main | length) > 0 or $small then "" else "sizes" end' <<<"$caps" 2>/dev/null || true)"
  case "$reason" in
    "zone redundancy") fdai_net_check database fail "${region} offers no zone-redundant PostgreSQL server for this subscription, and the production mode needs one. Choose another region or a setup without this service." ;;
    sizes) fdai_net_check database fail "${region} offers none of the PostgreSQL sizes that the installation uses. Choose another region or a setup without this service." ;;
    *) fdai_net_check database pass "${region} can create the planned Azure Database for PostgreSQL." ;;
  esac
}

# The Lifecycle Hub reuses what it finds under its own names, and it gives a database that it finds a new password.
# It must not do that with resources of FDAI. $1 is the subscription, $2 the planned resources, $3 the resources of
# the group as type<TAB>name<TAB>layer, and $4 is 1 when the container app belongs to FDAI.
_fdai_plan_owner() {
  local sub="$1" resources="$2" found="$3" taken admin
  taken="$(jq -r --arg found "$found" '($found | split("\n") | map(split("\t") | select(.[2] == "control-plane") | .[0:2] | join("\t") | ascii_downcase)) as $fdai
    | .[] | select((.type + "\t" + .name) | ascii_downcase | IN($fdai[])) | .name' <<<"$resources")"
  [[ "$4" != "1" ]] || taken="${FDAI_PLAN_APP}${taken:+$'\n'}${taken}"
  # The administrator name shows the owner of a database without tags.
  if [[ "$DATABASE_MODE" == "managed" ]] && ! grep -Fixq "$PG_SERVER" <<<"$taken" \
    && cut -f1,2 <<<"$found" | grep -Fixq "Microsoft.DBforPostgreSQL/flexibleServers"$'\t'"$PG_SERVER"; then
    admin="$(az postgres flexible-server show --subscription "$sub" -g "$RG" -n "$PG_SERVER" --query administratorLogin -o tsv --only-show-errors 2>/dev/null </dev/null || true)"
    [[ -z "$admin" || "$admin" == "fdaihubadmin" ]] || taken+="${taken:+$'\n'}${PG_SERVER}"
  fi
  if [[ -n "$taken" ]]; then
    taken="$(paste -sd, <<<"$taken" | sed 's/,/, /g')"
    fdai_net_check owner fail "The Lifecycle Hub would use resources of FDAI: ${taken}. Enter other names, or install the Lifecycle Hub in its own resource group."
  elif cut -f3 <<<"$found" | grep -qx control-plane; then
    fdai_net_check owner fail "The resource group ${RG} holds FDAI. Choose another one for the Lifecycle Hub, or a removal of FDAI also removes the Lifecycle Hub."
  else
    fdai_net_check owner pass "The Lifecycle Hub uses no resource of FDAI."
  fi
}

# Is a planned name free that must be unique in all of Azure? The installation would find that out only when it
# creates the resource. $3 holds the types that the resource group already has under the planned names.
_fdai_plan_names() {
  local sub="$1" resources="$2" have="$3" dir type name api file own group deleted fails="" notes="" unread="" n=0
  dir="$(mktemp -d)"
  while IFS=$'\t' read -r type name; do
    grep -Fixq "$type" <<<"$have" && continue
    case "${type##*/}" in
      registries) api=2023-07-01 ;; storageAccounts) api=2023-01-01 ;; vaults) api=2022-07-01 ;; flexibleServers) api=2022-12-01 ;; *) continue ;;
    esac
    n=$((n + 1))
    printf '%s\t%s\n' "$type" "$name" >"$dir/$n.name"
    { _fdai_plan_rest --method post --url "$(_fdai_plan_arm)/subscriptions/${sub}/providers/${type%%/*}/checkNameAvailability?api-version=${api}" \
        --headers Content-Type=application/json --body "$(jq -cn --arg name "$name" --arg type "$type" '{name: $name, type: $type}')" >"$dir/$n.out" 2>/dev/null || true; } &
  done < <(jq -r '.[] | [.type, .name] | @tsv' <<<"$resources")
  wait
  for file in "$dir"/*.name; do
    [[ -e "$file" ]] || continue
    IFS=$'\t' read -r type name <"$file"
    case "$(jq -r '"\(.nameAvailable) \(.reason // "")"' "${file%.name}.out" 2>/dev/null || true)" in
      "true "*) continue ;;
      "false AlreadyExists") ;;
      "false "*) fails+="${fails:+ }${name}: Azure does not allow this name."; continue ;;
      *) unread+="${unread:+, }${name}"; continue ;;
    esac
    if ! own="$(az resource list --subscription "$sub" --name "$name" --resource-type "$type" --query '[0].id' -o tsv --only-show-errors 2>/dev/null </dev/null)"; then
      unread+="${unread:+, }${name}"
      continue
    fi
    if [[ -n "$own" ]]; then
      group="$(sed -E 's|.*/resourceGroups/([^/]+)/.*|\1|I' <<<"$own")"
      if [[ "${group,,}" == "${RG,,}" ]]; then continue
      elif [[ "$type" == */registries && -z "${FDAI_PLAN_APP:-}" ]]; then notes+="${notes:+ }${name}: the installation shares this registry of the resource group ${group}."
      else fails+="${fails:+ }${name}: the resource group ${group} uses this name."; fi
      continue
    fi
    deleted=""
    [[ "$type" != */vaults ]] || deleted="$(fdai_kv_deleted "$sub" "$name" || true)"
    case "$(fdai_kv_deleted_use "$deleted" "$RG" "$REGION")" in
      recover) notes+="${notes:+ }${name}: the installation recovers this deleted Key Vault." ;;
      blocked)
        fails+="${fails:+ }${name}: a deleted Key Vault of the resource group $(cut -f1 <<<"$deleted") in $(cut -f2 <<<"$deleted") keeps this name until $(cut -f3 <<<"$deleted")."
        if [[ -n "${FDAI_PLAN_APP:-}" && "$(cut -f4 <<<"$deleted")" == "control-plane" ]]; then fails+=" It belongs to FDAI, so the Lifecycle Hub does not take it."
        else fails+=" An installation in that resource group and region can recover it."; fi ;;
      *) fails+="${fails:+ }${name}: another installation or another Azure customer uses this name." ;;
    esac
  done
  rm -rf "$dir"
  if [[ -n "$fails" ]]; then
    fdai_net_check names fail "Azure cannot create resources with these names. ${fails} Enter other names, or choose another region."
  elif [[ -n "$unread" ]]; then
    fdai_net_check names unverified "Azure did not say whether these names are free: ${unread}."
  elif [[ -n "$notes" ]]; then
    fdai_net_check names warn "The installation uses names that exist already. ${notes}"
  elif [[ "$n" -gt 0 ]]; then
    fdai_net_check names pass "The names that must be unique in Azure are free."
  fi
}

# A VNet that somebody prepared for this installation must fit it.
_fdai_plan_vnet() {
  local vnet
  vnet="$(az network vnet show --ids "$1" -o json --only-show-errors 2>/dev/null </dev/null)" && [[ -n "$vnet" ]] || return 0
  if [[ "$RUNTIME" == "aks" ]]; then
    fdai_net_existing_vnet_checks "$vnet" aks "$AKS_SUBNET_NAME" "${VNET_AKS_PREFIX:-}" "$SUBNET_PE" "${VNET_AKS_PE_PREFIX:-}" "$2"
  else
    fdai_net_existing_vnet_checks "$vnet" aca "$SUBNET_ACA" "${VNET_ACA_PREFIX:-}" "$SUBNET_PE" "${VNET_PE_PREFIX:-}" "$2"
  fi
}

# A read-only lock stops every change. Azure reports it only when the change is made.
_fdai_plan_locks() {
  local sub="$1" rg="$2" state="$3" scope locks
  scope="/subscriptions/${sub}"
  [[ "$state" == "new" ]] || scope+="/resourceGroups/${rg}"
  locks="$(_fdai_plan_rest --method get --url "$(_fdai_plan_arm)${scope}/providers/Microsoft.Authorization/locks?api-version=2020-05-01&\$filter=atScope()" 2>/dev/null)" || {
    fdai_net_check locks unverified "The locks of the target cannot be read."; return 0; }
  locks="$(jq -r '[.value[]? | select(.properties.level == "ReadOnly") | .name] | join(", ")' <<<"$locks" 2>/dev/null || true)"
  if [[ -n "$locks" ]]; then
    fdai_net_check locks fail "A read-only lock stops every change of the target: ${locks}. Remove the lock for the time of the installation."
  else
    fdai_net_check locks pass "No read-only lock stops the installation."
  fi
}

# Private DNS zones that a central team manages must exist.
_fdai_plan_dns_zones() {
  local sub="$1" rg="$2" resources="$3" have need zone missing=""
  need="$(jq -r --arg vault "$(FDAI_KV_URI="${FDAI_KV_URI:-https://x.vault.azure.net}" fdai_kv_private_dns_zone)" --arg pg "privatelink.${FDAI_PG_DNS_SUFFIX:-postgres.database.azure.com}" '
    .[] | select(.type == "Microsoft.Network/privateEndpoints") | .properties.privateLinkServiceConnections[0].properties.groupIds[0]
    | {registry: "privatelink.azurecr.io", vault: $vault, postgresqlServer: $pg, file: "privatelink.file.core.windows.net"}[.]' <<<"$resources")"
  if ! have="$(az network private-dns zone list --subscription "$sub" -g "$rg" --query '[].name' -o tsv --only-show-errors </dev/null 2>/dev/null)"; then
    fdai_net_check dns-zones fail "The resource group ${rg} of the existing private DNS zones cannot be read with this account."
    return 0
  fi
  for zone in $need; do grep -Fixq "$zone" <<<"$have" || missing+="${missing:+, }${zone}"; done
  if [[ -n "$missing" ]]; then
    fdai_net_check dns-zones fail "The resource group ${rg} lacks these private DNS zones: ${missing}. Create them, or let the installation create its own zones."
  else
    fdai_net_check dns-zones pass "All existing private DNS zones that the installation needs are in ${rg}."
  fi
}

# The Container Apps commands come from an extension that the installation downloads when it is missing.
_fdai_plan_tools() {
  if az extension show --name containerapp >/dev/null 2>&1 </dev/null; then
    fdai_net_check tools pass "The Azure CLI has the containerapp extension."
  elif curl -fsSIL --max-time 15 -o /dev/null "${FDAI_AZ_EXTENSION_INDEX:-https://aka.ms/azure-cli-extension-index-v1}" 2>/dev/null; then
    fdai_net_check tools warn "The Azure CLI extension containerapp is missing. The installation downloads it."
  else
    fdai_net_check tools fail "The Azure CLI extension containerapp is missing, and this computer cannot download it. Run this on a computer with access, or allow aka.ms and azcliprod.blob.core.windows.net: az extension add --name containerapp"
  fi
}

# Is the release there, and are its images signed? $1 is a function that prints the lines of that check.
_fdai_plan_release() {
  local out rc=0
  out="$("$1" 2>&1)" || rc=$?
  if [[ "$rc" -ne 0 ]]; then
    out="$(sed 's/^\[[a-z-]*\] ERROR: /ERROR: /' <<<"$out")"
    out="$(grep -m 1 '^ERROR: ' <<<"$out" || tail -n 1 <<<"$out")"
    fdai_net_check release fail "The release cannot be installed: ${out#ERROR: }"
  elif [[ "$out" == *"WARNING: continuing without checked image signatures"* ]]; then
    fdai_net_check release warn "This computer cannot read the image signatures of the release. The installation goes on without that check."
  else
    fdai_net_check release pass "The release and its images are ready."
  fi
}

# Can Container Apps pull image $1 without a sign-in? Asks the registry for the image, and downloads nothing.
_fdai_plan_image() {
  local image="$1" host name ref dir code challenge realm service token=""
  if [[ -z "$image" ]]; then
    case "${FDAI_PLAN_IMAGE_PROBLEM:-}" in
      unknown) fdai_net_check image fail "Azure did not say whether a Lifecycle Hub runs already, so its image could be replaced. Check the Azure sign-in and start again, or enter an image with its digest." ;;
      unsigned) fdai_net_check image fail "None of the newest Lifecycle Hub images in ${FDAI_HUB_IMAGE_REGISTRY} has an accepted signature. Enter an image with its digest, or try again later." ;;
      built) fdai_net_check image fail "The running Hub uses an image that was built from source. Enter an image with its digest, or build it from source again." ;;
      *) fdai_net_check image fail "This computer cannot read the newest Lifecycle Hub image from ${FDAI_HUB_IMAGE_REGISTRY}. Allow HTTPS to this address, or enter an image with its digest." ;;
    esac
    return 0
  fi
  host="${image%%/*}" name="${image#*/}" ref=latest
  if [[ "$name" == *@* ]]; then ref="${name##*@}" name="${name%@*}"; fi
  if [[ "${name##*/}" == *:* ]]; then [[ "$ref" == sha256:* ]] || ref="${name##*:}"; name="${name%:*}"; fi
  if [[ "$image" != */* || "$host" != *.* ]]; then
    fdai_net_check image unverified "The image ${image} was not checked, because its name has no registry address."
    return 0
  fi
  dir="$(mktemp -d)"
  _fdai_plan_manifest() {
    printf '%s' "${token:+Authorization: Bearer ${token}}" | curl -sS -I --max-time 20 -H @- -D "$dir/head" -o /dev/null -w '%{http_code}' \
      -H 'Accept: application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json' \
      "https://${host}/v2/${name}/manifests/${ref}" 2>/dev/null || true
  }
  code="$(_fdai_plan_manifest)"
  if [[ "$code" == "401" ]]; then
    challenge="$(tr -d '\r' <"$dir/head" | grep -i -m 1 '^www-authenticate: *bearer' || true)"
    realm="$(sed -n 's/.*realm="\(https:[^"]*\)".*/\1/p' <<<"$challenge")" service="$(sed -n 's/.*service="\([^"]*\)".*/\1/p' <<<"$challenge")"
    if [[ -n "$realm" ]]; then
      token="$(curl -sS --max-time 20 -G --data-urlencode "service=${service}" --data-urlencode "scope=repository:${name}:pull" "$realm" 2>/dev/null \
        | jq -r '.access_token // .token // empty' 2>/dev/null || true)"
      [[ -z "$token" ]] || code="$(_fdai_plan_manifest)"
    fi
  fi
  rm -rf "$dir"
  case "$code" in
    200) fdai_net_check image pass "The registry offers the image ${image} without a sign-in." ;;
    404) fdai_net_check image fail "The registry has no image ${image}. Check the name and the digest." ;;
    401) fdai_net_check image fail "The registry gives the image ${image} only after a sign-in, and Container Apps pulls it without one. Use an image that is public." ;;
    *) fdai_net_check image unverified "This computer cannot read the image ${image} from its registry, so the installation can still stop there." ;;
  esac
}

# Print the results on stdin, the worst first. Returns 1 when one failed.
_fdai_plan_print() {
  local line rc=0
  while IFS= read -r line; do
    echo "FDAI_PLAN_CHECK_JSON=${line}"
    jq -r '"[plan-check] " + ({pass: "OK", warn: "WARN", fail: "ERROR", unverified: "WARN"}[.status] // "WARN") + ": " + .detail' <<<"$line"
    [[ "$(jq -r '.status' <<<"$line")" != "fail" ]] || rc=1
  done < <(jq -cs 'sort_by({fail: 0, warn: 1, unverified: 2}[.status] // 3) | .[]')
  return "$rc"
}

# fdai_plan_check <dry-run|install> <subscription> [release check function]
# Runs all checks at the same time, and prints every problem at once. Returns 1 when the installation would
# fail. An installation also stops there, but only for findings that are certain.
fdai_plan_check() {
  local mode="$1" sub="$2" release="${3:-}" state bad=fail size="" resources dir rc=0 vnet_id have="" found app fdai_app=0 ips vnets envs
  [[ "${FDAI_SKIP_PLAN_CHECK:-0}" != "1" && -n "$sub" && -n "$REGION" ]] || return 0
  vnet_id="/subscriptions/${sub}/resourceGroups/${RG}/providers/Microsoft.Network/virtualNetworks/${RESOLVED_VNET_NAME:-none}"
  if [[ -n "${FDAI_PLAN_APP:-}" ]]; then
    state=new
    if app="$(az resource show --ids "/subscriptions/${sub}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${FDAI_PLAN_APP}" --query '[id, tags."fdai:layer"]' -o tsv --only-show-errors 2>/dev/null </dev/null)"; then
      if grep -qw control-plane <<<"$app"; then fdai_app=1; else state=installed; fi
    fi
  else
    state="$(fdai_ready_state "$sub" "$RG" "$vnet_id")"
  fi
  # The resources of a running installation exist already, so their creation says nothing. What counts is
  # what somebody changed since.
  if [[ "$state" == "installed" ]]; then
    [[ -z "${FDAI_PLAN_APP:-}" ]] && declare -F fdai_drift_check >/dev/null || return 0
    echo "[plan-check] Comparing the running installation with its plan (nothing is changed)..."
    { fdai_drift_check "$sub"; _fdai_plan_locks "$sub" "$RG" "$state"; } | _fdai_plan_print || rc=1
    [[ "$rc" -eq 0 ]] || echo "ERROR: this run cannot correct the changes above by itself (plan check). Nothing was changed. Correct the items above, and start again." >&2
    return "$rc"
  fi
  # An installation that stopped part of the way left resources. Limits do not matter for those.
  if found="$(az resource list --subscription "$sub" -g "$RG" --query '[].[type,name,tags."fdai:layer"]' -o tsv --only-show-errors 2>/dev/null </dev/null)"; then state=group; else state=new; fi
  [[ "$mode" != "install" ]] || bad=warn
  echo "[plan-check] Asking Azure whether it accepts the planned resources (nothing is created)..."
  dir="$(mktemp -d)"
  if [[ "$RUNTIME" == "aks" ]]; then
    size="${AKS_VM_SIZE:-}"
    if [[ -z "$size" ]]; then
      size="$(fdai_plan_aks_vm_size "$sub" "$REGION")" || rc=$?
      if [[ "$rc" -eq 1 ]]; then
        fdai_net_check node-size fail "${REGION} offers this subscription none of the node sizes that the installation tries: ${FDAI_AKS_VM_SIZES// /, }. Choose another region, request the quota, or enter a size with --aks-vm-size." >"$dir/4"
      elif [[ "$rc" -eq 0 ]]; then
        fdai_net_check node-size pass "${REGION} offers the node size ${size}." >"$dir/4"
      fi
    fi
  fi
  FDAI_PLAN_TENANT="$(az account show --subscription "$sub" --query tenantId -o tsv --only-show-errors 2>/dev/null </dev/null || true)"
  resources="$(fdai_plan_resources "$sub" "$size")" || { rm -rf "$dir"; echo "[plan-check] WARNING: the planned resources could not be listed." >&2; return 0; }
  # Another installation in the same resource group does not count: keep the types of the planned names.
  have="$(jq -r --arg have "$(cut -f1,2 <<<"$found")" '($have | ascii_downcase | split("\n")) as $names
    | .[] | select((.type + "\t" + .name) | ascii_downcase | IN($names[])) | .type' <<<"$resources")"
  _fdai_plan_policy "$sub" "$RG" "$resources" "$state" >"$dir/1" &
  _fdai_plan_validate "$sub" "$RG" "$REGION" "$resources" "$state" "$bad" >"$dir/2" &
  _fdai_plan_locks "$sub" "$RG" "$state" >"$dir/7" &
  if [[ "$DATABASE_MODE" == "managed" && -z "${EXISTING_PG_SERVER:-}" && "$have" != *DBforPostgreSQL* ]]; then _fdai_plan_database "$sub" "$REGION" >"$dir/3" & fi
  if [[ "$PRIVATE_DNS_MODE" == "existing" && -n "$PRIVATE_DNS_RG" ]]; then _fdai_plan_dns_zones "$sub" "$PRIVATE_DNS_RG" "$resources" >"$dir/5" & fi
  if [[ "$RUNTIME" == "aca" ]]; then _fdai_plan_tools >"$dir/8" & fi
  if [[ -n "$release" ]]; then _fdai_plan_release "$release" >"$dir/6" & fi
  if [[ -n "${FDAI_PLAN_APP:-}" ]]; then _fdai_plan_owner "$sub" "$resources" "$found" "$fdai_app" >"$dir/11" & fi
  if [[ -n "${FDAI_PLAN_IMAGE+x}" ]]; then _fdai_plan_image "$FDAI_PLAN_IMAGE" >"$dir/10" & fi
  _fdai_plan_names "$sub" "$resources" "$have" >"$dir/12" &
  if [[ -n "${EGRESS_MODE:-}" && "$state" == "group" ]]; then
    _fdai_plan_vnet "$vnet_id" "$([[ "$have" != *managedEnvironments* && "$have" != *managedClusters* ]] || echo 1)" >"$dir/13" &
  fi
  # Only new resources count toward a limit.
  read -r ips vnets envs < <(jq -r --arg have "$have" '($have | split("\n")) as $have | [.[].type | select(IN($have[]) | not)]
    | [("publicIPAddresses", "virtualNetworks", "managedEnvironments") as $t | map(select(endswith("/" + $t))) | length] | @tsv' <<<"$resources")
  if (( ips + vnets + envs > 0 )); then fdai_ready_limits "$sub" "$REGION" "$ips" "$vnets" "$envs" >"$dir/9" & fi
  wait
  rc=0
  cat "$dir"/* 2>/dev/null | _fdai_plan_print || rc=1
  rm -rf "$dir"
  if [[ "$rc" -ne 0 ]]; then
    echo "ERROR: Azure would stop this installation (plan check). Nothing was changed. Correct the items above, and start again." >&2
  fi
  return "$rc"
}
