# shellcheck shell=bash
# Finds what changed in an installation after FDAI installed or updated it last, and decides what an update
# does with each change. Source it after az-common.sh.
#
# At the end of a successful run fdai_baseline_record stores what FDAI left behind. Container Apps keeps the
# settings of every revision, so a tag on each app names the revision, and tags on Core describe the network
# path. On AKS a ConfigMap holds the same facts. The next update compares the installation with that.
#
# Decisions: keep (the update leaves it), replace (the update writes its own value), restore (the update
# undoes it), stop (the update cannot work, so it ends before the first change), info (could not be compared).
#
# Values of settings never leave this file, only their names: a value can be a credential.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

FDAI_BASELINE_TAG="fdai:baseline"
FDAI_BASELINE_TAG_KEYS="fdai:baseline-tags"
FDAI_BASELINE_GROUP_TAGS_TAG="fdai:baseline-group-tags"
FDAI_BASELINE_ROUTE_TABLE_TAG="fdai:baseline-route-table"
FDAI_BASELINE_ROUTE_TAG="fdai:baseline-route"
FDAI_BASELINE_PEERING_TAG="fdai:baseline-peering"
FDAI_BASELINE_HUB_TAG="fdai:baseline-hub"
FDAI_BASELINE_CONFIGMAP="fdai-baseline"
FDAI_MANUAL_CHANGE_PREFIX="FDAI_MANUAL_CHANGE_JSON="
FDAI_MANUAL_CHANGES=()
FDAI_MC_AKS_RECORD=""

# fdai_mc_add <decision> <code> <name> [subject] [before] [after] [command]
fdai_mc_add() {
  FDAI_MANUAL_CHANGES+=("$(jq -cn --arg d "$1" --arg c "$2" --arg n "$3" --arg s "${4:-}" --arg b "${5:-}" --arg a "${6:-}" --arg cmd "${7:-}" \
    '{decision:$d, code:$c, name:$n, subject:$s, before:$b, after:$a, command:$cmd}')")
}

# One English sentence for a change (JSON on stdin). The Hub shows its own text for the same codes.
fdai_mc_text() {
  jq -r '
    (if .before != "" or .after != "" then " (\(if .before == "" then "none" else .before end) -> \(if .after == "" then "none" else .after end))" else "" end) as $was
    | ({ env_added: "settings were added: \(.subject)", env_removed: "settings were removed: \(.subject)",
         env_changed: "settings have another value: \(.subject)", scale_changed: "the number of replicas was changed\($was)",
         scale_rules_changed: "the scale rules were changed", resources_changed: "CPU or memory was changed\($was)",
         command_changed: "the start command was changed", template_changed: "volumes, probes or containers were changed",
         image_changed: "another image was set\($was)", tags_added: "tags were added: \(.subject)", tags_removed: "tags were removed: \(.subject)",
         config_changed: "ingress, allowed addresses, domains or the revision mode were changed", app_stopped: "the app was stopped",
         revision_stopped: "the running revision was stopped: \(.subject)", traffic_pinned: "traffic is fixed to an older revision: \(.subject)",
         peering_missing: "the peering with the hub network was removed: \(.subject)", peering_disconnected: "the peering \(.subject) is not connected\($was)",
         route_missing: "the default route to the firewall was removed: \(.subject)", route_detached: "the route table was removed from the subnet: \(.subject)",
         route_changed: "the default route has another next hop\($was)", endpoint_disconnected: "the private endpoint is not connected\($was)",
         firewall_stopped: "the firewall \(.subject) that every connection of FDAI goes through does not run\($was)",
         firewall_unknown: "could not find out whether the firewall \(.subject) runs, so this was not checked",
         lock_readonly: "a read-only lock blocks every change: \(.subject)", no_baseline: "no record of the last installation or update exists, so changed settings cannot be found this time",
         not_readable: "could not be read, so it was not compared: \(.subject)" }[.code] // .code) as $what
    | ({ keep: "The update keeps this.", replace: "The update replaces this with the value of the new version.", restore: "The update starts it again.",
         stop: "The update does not start before this is repaired.", info: "" }[.decision] // "") as $next
    | "\(.name): \($what).\(if $next == "" then "" else " " + $next end)"'
}

# A template of a Container App revision or of a Kubernetes Deployment as one comparable document.
_fdai_mc_doc() {
  jq -c '
    # The Hub sets the vulnerability data package itself, also between two updates.
    def env: map(select(.name != "FDAI_VULNERABILITY_DATA_IMAGE")) | map({key: .name, value: (if (.secretRef // "") != "" then "secret:" + .secretRef elif .valueFrom != null then "ref:" + (.valueFrom | tojson) else (.value // "") end)}) | from_entries;
    # Azure adds its defaults to the app but not to the older revision, so empty and derived fields do not count.
    def bare: walk(if type == "object" then with_entries(select(.value != null and .value != "" and .value != [] and (.key | IN("imageType", "ephemeralStorage") | not))) else . end);
    # Kubernetes has a request and a limit, Container Apps one amount.
    def amount($k): if .[$k]? != null then "\(.[$k])" else [.requests[$k]?, .limits[$k]?] | map(. // "none") | if . == ["none", "none"] then "" else join("/") end end;
    (.spec.template.spec // .) as $t
    | { min: (if .spec.replicas != null then .spec.replicas else (.scale.minReplicas // 0) end),
        max: (if .spec.replicas != null then .spec.replicas else (.scale.maxReplicas // 10) end),
        rules: (.scale.rules // [] | bare),
        volumes: ($t.volumes // [] | bare), init: ($t.initContainers // [] | bare),
        containers: ([$t.containers[]? | {key: .name, value: {image: (.image // ""), env: (.env // [] | env),
          cpu: (.resources | amount("cpu")), memory: (.resources | amount("memory")),
          command: ((.command // []) + (.args // [])), probes: ([.probes, .livenessProbe, .readinessProbe, .startupProbe] | map(select(. != null and . != [])) | bare), mounts: ([.volumeMounts // [], .envFrom // []] | bare)}}] | from_entries) }'
}

# fdai_mc_compare <name> <before document> <now document> <1 when this update sets the image> [settings that the update writes itself]
fdai_mc_compare() {
  local row
  while IFS= read -r row; do
    [[ -n "$row" ]] && FDAI_MANUAL_CHANGES+=("$row")
  done < <(jq -cn --arg name "$1" --argjson b "$2" --argjson n "$3" --arg target "$4" --arg managed "${5:-}" '
    def row($d; $c; $s; $x; $y): {decision: $d, code: $c, name: $name, subject: $s, before: $x, after: $y, command: ""};
    def short: split("/") | last;
    ($managed | split(" ")) as $own
    | ([$b.containers | keys[]] | map(select($n.containers[.] != null))) as $both
    | ([$both[] as $c | $n.containers[$c].env | keys[]] - [$both[] as $c | $b.containers[$c].env | keys[]]) as $added
    | ([$both[] as $c | $b.containers[$c].env | keys[]] - [$both[] as $c | $n.containers[$c].env | keys[]]) as $removed
    | [$both[] as $c | $b.containers[$c].env | to_entries[] | select($n.containers[$c].env[.key] != null and $n.containers[$c].env[.key] != .value) | .key] as $changed
    | (if ($added | length) > 0 then row("keep"; "env_added"; ($added | unique | join(", ")); ""; "") else empty end),
      (if ($removed | length) > 0 then row("keep"; "env_removed"; ($removed | unique | join(", ")); ""; "") else empty end),
      (($changed - $own) | if length > 0 then row("keep"; "env_changed"; (unique | join(", ")); ""; "") else empty end),
      (($changed - ($changed - $own)) | if length > 0 then row("replace"; "env_changed"; (unique | join(", ")); ""; "") else empty end),
      (if [$b.min, $b.max] != [$n.min, $n.max] then row("keep"; "scale_changed"; "replicas"; "\($b.min)-\($b.max)"; "\($n.min)-\($n.max)") else empty end),
      (if $b.rules != $n.rules then row("keep"; "scale_rules_changed"; ""; ""; "") else empty end),
      ($both[] as $c | $b.containers[$c] as $x | $n.containers[$c] as $y
        | (if $x.image != $y.image then row((if $target == "1" then "replace" else "keep" end); "image_changed"; $c; ($x.image | short); ($y.image | short)) else empty end),
          (if [$x.cpu, $x.memory] != [$y.cpu, $y.memory] then row("keep"; "resources_changed"; $c; "\($x.cpu) CPU, \($x.memory)"; "\($y.cpu) CPU, \($y.memory)") else empty end),
          (if $x.command != $y.command then row("keep"; "command_changed"; $c; ""; "") else empty end)),
      (if [$b.volumes, $b.init, ($b.containers | keys), [$both[] as $c | $b.containers[$c] | .probes, .mounts]] != [$n.volumes, $n.init, ($n.containers | keys), [$both[] as $c | $n.containers[$c] | .probes, .mounts]]
        then row("keep"; "template_changed"; ""; ""; "") else empty end)')
}

# Settings of a Container App that do not create a revision, as one short text without secrets.
_fdai_mc_aca_config() {
  jq -c '(.properties.configuration // {}) as $c | ($c.ingress // {}) as $i
    | [($c.activeRevisionsMode // "Single"), $i.external, $i.targetPort, $i.transport, $i.allowInsecure, $i.clientCertificateMode, $i.stickySessions.affinity,
       [$i.ipSecurityRestrictions[]? | [.action, .ipAddressRange]], [$i.customDomains[]? | .name]]' | fdai_sha256 | cut -c1-12
}

# The FDAI apps of `az containerapp list` (stdin), one JSON object per line.
_fdai_mc_aca_apps() {
  jq -c '.[] | select(any(.properties.template.containers[]?; (.image // "") | test("(^|/)(fdai-|core-control-plane|operator-service|console-v1)")))'
}

# fdai_mc_inspect_aca <resource group> <JSON of az containerapp list> <names of the apps that get a new image, space separated>
fdai_mc_inspect_aca() {
  local rg="$1" targets=" $3 " app name tag base_rev base config latest revisions active weight_ok compared=0 keys missing extra old doc now
  while IFS= read -r app; do
    [[ -n "$app" ]] || continue
    name="$(jq -r .name <<<"$app")"
    latest="$(jq -r '.properties.latestRevisionName // ""' <<<"$app")"
    tag="$(jq -r --arg t "$FDAI_BASELINE_TAG" '.tags[$t] // ""' <<<"$app")"
    if [[ -n "$tag" ]]; then
      IFS=';' read -r _ base_rev _ _ config <<<"$tag"
      compared=1
      if [[ -n "$base_rev" && "$base_rev" != "$latest" ]]; then
        if base="$(az_read containerapp revision show -g "$rg" -n "$name" --revision "$base_rev" --query properties.template -o json 2>/dev/null)" && [[ -n "$base" ]]; then
          old="$(_fdai_mc_doc <<<"$base")"
          now="$(jq -c '.properties.template' <<<"$app" | _fdai_mc_doc)"
          doc=0; [[ "$targets" != *" ${name} "* ]] || doc=1
          fdai_mc_compare "$name" "$old" "$now" "$doc" "FDAI_CORE_IMAGE"
        else
          fdai_mc_add info not_readable "$name" "revision ${base_rev}"
        fi
      fi
      [[ -z "$config" || "$config" == "$(_fdai_mc_aca_config <<<"$app")" ]] || fdai_mc_add keep config_changed "$name"
      keys="$(jq -r --arg t "$FDAI_BASELINE_TAG_KEYS" '.tags[$t] // ""' <<<"$app")"
      if [[ -n "$keys" ]]; then
        extra="$(jq -r --arg k "$keys" '[.tags | keys[] | select(startswith("fdai:baseline") | not)] - ($k | split(",")) | join(", ")' <<<"$app")"
        missing="$(jq -r --arg k "$keys" '($k | split(",")) - ["-"] - [.tags | keys[]] | join(", ")' <<<"$app")"
        [[ -z "$extra" ]] || fdai_mc_add keep tags_added "$name" "$extra"
        [[ -z "$missing" ]] || fdai_mc_add keep tags_removed "$name" "$missing"
      fi
    fi
    # What runs now matters also without a record.
    if [[ "$(jq -r '.properties.runningStatus // ""' <<<"$app")" == "Stopped" ]]; then
      fdai_mc_add restore app_stopped "$name"
      continue
    fi
    revisions="$(az_read containerapp revision list -g "$rg" -n "$name" --all -o json 2>/dev/null)" || revisions=""
    if ! jq -e 'type == "array"' <<<"${revisions:-null}" >/dev/null 2>&1; then
      fdai_mc_add info not_readable "$name" "revisions"
      continue
    fi
    active="$(jq -r --arg r "$latest" 'if any(.[]; .name == $r) then (any(.[]; .name == $r and .properties.active == true) | tostring) else "unknown" end' <<<"$revisions")"
    [[ "$active" != "false" ]] || fdai_mc_add restore revision_stopped "$name" "$latest"
    weight_ok="$(jq -r --arg r "$latest" '(.properties.configuration.ingress.traffic // []) as $t
      | [$t[] | select((.latestRevision // false) != true and (.weight // 0) > 0 and (.revisionName // "") != "")] | map("\(.revisionName) \(.weight)%") | join(", ")' <<<"$app")"
    [[ -z "$weight_ok" ]] || fdai_mc_add stop traffic_pinned "$name" "$weight_ok" "" "" \
      "az containerapp ingress traffic set --subscription \"${FDAI_AZ_SUBSCRIPTION_ID:-}\" -g \"${rg}\" -n \"${name}\" --revision-weight latest=100"
  done < <(_fdai_mc_aca_apps <<<"$2")
  [[ "$compared" -eq 1 ]] || fdai_mc_add info no_baseline "$rg"
}

# Replaces the parts of the documents (stdin) that can hold a credential by fingerprints, because the record is
# stored in the cluster and must not keep a value that was removed from the Deployment.
_fdai_mc_fingerprints() {
  local docs line
  docs="$(cat)"
  while IFS= read -r line; do
    jq -cn --argjson l "$line" --arg h "$(printf '%s' "$line" | fdai_sha256 | cut -c1-16)" '{p: $l[0], h: $h}'
  done < <(jq -c '. as $d | [path(.[].containers[].env[]), path(.[].containers[] | .command, .probes, .mounts), path(.[] | .volumes, .init, .rules)][] | [., (. as $p | $d | getpath($p))]' <<<"$docs") \
    | jq -cs --argjson d "$docs" 'reduce .[] as $x ($d; setpath($x.p; $x.h))'
}

_fdai_mc_aks_docs() {
  local kinds doc
  kinds="$(kubectl -n "$1" get deployments -o json 2>/dev/null)" || return 1
  while IFS= read -r doc; do
    [[ -n "$doc" ]] || continue
    jq -cn --arg n "$(jq -r .metadata.name <<<"$doc")" --argjson d "$(_fdai_mc_doc <<<"$doc")" '{($n): $d}'
  done < <(jq -c '.items[]? | select(.metadata.name | startswith("fdai-"))' <<<"$kinds") | jq -cs 'add // {}' | _fdai_mc_fingerprints
}

# fdai_mc_inspect_aks <namespace> <names of the deployments that get a new image, space separated>
fdai_mc_inspect_aks() {
  local ns="$1" targets=" $2 " stored now name target
  now="$(_fdai_mc_aks_docs "$ns")" || { fdai_mc_add info not_readable "$ns" "deployments"; return 0; }
  stored="$(kubectl -n "$ns" get configmap "$FDAI_BASELINE_CONFIGMAP" -o json 2>/dev/null | jq -c '.data["baseline.json"] | fromjson' 2>/dev/null || true)"
  [[ -n "$stored" && "$stored" != "null" ]] || fdai_mc_add info no_baseline "$ns"
  FDAI_MC_AKS_RECORD="$stored"
  while IFS= read -r name; do
    [[ -n "$name" ]] || continue
    if [[ "$(jq -r --arg n "$name" '.[$n].min' <<<"$now")" == "0" ]]; then
      fdai_mc_add keep app_stopped "$name"
    fi
    if [[ -n "$stored" && "$stored" != "null" ]] && jq -e --arg n "$name" '.apps[$n] != null' <<<"$stored" >/dev/null; then
      target=0; [[ "$targets" != *" ${name} "* ]] || target=1
      fdai_mc_compare "$name" "$(jq -c --arg n "$name" '.apps[$n]' <<<"$stored")" "$(jq -c --arg n "$name" '.[$n]' <<<"$now")" "$target" "FDAI_CORE_IMAGE"
    fi
  done < <(jq -r 'keys[]' <<<"$now")
}

# fdai_mc_recorded_version <app> [JSON of az containerapp list]: the version that FDAI installed last, for an image
# that is only known by its digest. Empty when the image was changed since then. Call it after the inspection.
fdai_mc_recorded_version() {
  local version
  if [[ "${#FDAI_MANUAL_CHANGES[@]}" -gt 0 ]] && printf '%s\n' "${FDAI_MANUAL_CHANGES[@]}" \
    | jq -se --arg n "$1" 'any(.[]; .name == $n and (.code == "image_changed" or .code == "not_readable"))' >/dev/null; then return 0; fi
  if [[ -n "${2:-}" ]]; then
    version="$(jq -r --arg n "$1" --arg t "$FDAI_BASELINE_TAG" 'first(.[] | select(.name == $n) | .tags[$t] // "" | split(";")[2]) // ""' <<<"$2" 2>/dev/null || true)"
  else
    version="$(jq -r --arg n "$1" '.apps[$n].version // ""' <<<"${FDAI_MC_AKS_RECORD:-null}" 2>/dev/null || true)"
  fi
  [[ ! "$version" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+ ]] || echo "$version"
}

_fdai_mc_in_range() {
  # _fdai_mc_in_range <IPv4 address> <range>
  local a b c d base bits ip net
  IFS=. read -r a b c d <<<"$1"
  base="${2%/*}"; bits="${2#*/}"
  [[ "$1" =~ ^[0-9.]+$ && "$base" =~ ^[0-9.]+$ && "$bits" =~ ^[0-9]+$ ]] || return 1
  ip=$(( (a << 24) + (b << 16) + (c << 8) + d ))
  IFS=. read -r a b c d <<<"$base"
  net=$(( (a << 24) + (b << 16) + (c << 8) + d ))
  (( bits == 0 || (ip >> (32 - bits)) == (net >> (32 - bits)) ))
}

# Reads the route and the peering of a workload subnet into MC_NET_* variables.
_fdai_mc_read_network() {
  local subnet_id="$1" subnet table
  MC_NET_SUBNET="$subnet_id" MC_NET_VNET="${subnet_id%/subnets/*}" MC_NET_TABLE="" MC_NET_HOP="" MC_NET_ROUTE="" MC_NET_PEERINGS="[]"
  subnet="$(az_read network vnet subnet show --ids "$subnet_id" -o json 2>/dev/null)" || return 1
  MC_NET_TABLE="$(jq -r '.routeTable.id // ""' <<<"$subnet")"
  if [[ -n "$MC_NET_TABLE" ]]; then
    table="$(az_read network route-table show --ids "$MC_NET_TABLE" -o json 2>/dev/null)" || return 1
    IFS=$'\t' read -r MC_NET_ROUTE MC_NET_HOP < <(jq -r 'first(.routes[]? | select(.addressPrefix == "0.0.0.0/0" and .nextHopType == "VirtualAppliance") | [.name, .nextHopIpAddress] | @tsv) // "\t"' <<<"$table") || true
  fi
  MC_NET_PEERINGS="$(az_read network vnet peering list --subscription "$(cut -d/ -f3 <<<"$MC_NET_VNET")" -g "$(cut -d/ -f5 <<<"$MC_NET_VNET")" --vnet-name "${MC_NET_VNET##*/}" -o json 2>/dev/null)" || return 1
  [[ -n "${MC_NET_PEERINGS// /}" ]] || MC_NET_PEERINGS="[]"
}

# The commands that connect the FDAI network with the hub again. A side that still exists must go first,
# because Azure cannot connect a peering whose other side was removed.
_fdai_mc_peering_commands() {
  local name="$1" hub="$2" gateway="$3" vnet="$MC_NET_VNET" hub_side hub_name transit
  hub_side="$(az network vnet peering list --subscription "$(cut -d/ -f3 <<<"$hub")" -g "$(cut -d/ -f5 <<<"$hub")" --vnet-name "${hub##*/}" -o json 2>/dev/null \
    | jq -c --arg v "${vnet,,}" 'first(.[] | select((.remoteVirtualNetwork.id // "" | ascii_downcase) == $v) | {name, transit: (.allowGatewayTransit // false)}) // empty' 2>/dev/null || true)"
  hub_name="$(jq -r '.name // ""' <<<"${hub_side:-null}")"
  transit="$(jq -r '.transit // false' <<<"${hub_side:-null}")"
  _fdai_mc_side() { printf -- '--subscription "%s" -g "%s" --vnet-name "%s" -n "%s"' "$(cut -d/ -f3 <<<"$1")" "$(cut -d/ -f5 <<<"$1")" "${1##*/}" "$2"; }
  if jq -e --arg n "$name" 'any(.[]; .name == $n)' <<<"$MC_NET_PEERINGS" >/dev/null; then echo "az network vnet peering delete $(_fdai_mc_side "$vnet" "$name")"; fi
  [[ -z "$hub_name" ]] || echo "az network vnet peering delete $(_fdai_mc_side "$hub" "$hub_name")"
  echo "az network vnet peering create $(_fdai_mc_side "$hub" "${hub_name:-peer-${vnet##*/}}") --remote-vnet \"${vnet}\" --allow-vnet-access true --allow-forwarded-traffic true --allow-gateway-transit ${transit}"
  echo "az network vnet peering create $(_fdai_mc_side "$vnet" "$name") --remote-vnet \"${hub}\" --allow-vnet-access true --allow-forwarded-traffic true --use-remote-gateways ${gateway:-false}"
}

# fdai_mc_inspect_network <subnet ID> <recorded: JSON object {table, route, peering, hub}>
# Traffic that must go through a firewall needs a route and a connected peering. Without them the new version
# cannot start, or its traffic goes around the firewall.
fdai_mc_inspect_network() {
  local subnet="$1" rec="$2" table route hop peering gateway hub state name row
  [[ -n "$subnet" ]] || return 0
  _fdai_mc_read_network "$subnet" || { fdai_mc_add info not_readable "${subnet##*/}" "network"; return 0; }
  name="${MC_NET_VNET##*/}"
  table="$(jq -r '.table // ""' <<<"$rec")"
  IFS='|' read -r hop route <<<"$(jq -r '.route // ""' <<<"$rec")"
  IFS='|' read -r peering gateway <<<"$(jq -r '.peering // ""' <<<"$rec")"
  hub="$(jq -r '.hub // ""' <<<"$rec")"
  if [[ -n "$table" && -z "$MC_NET_TABLE" ]]; then
    fdai_mc_add stop route_detached "$name" "${subnet##*/}" "${table##*/}" "" "az network vnet subnet update --ids \"${subnet}\" --route-table \"${table}\""
  elif [[ -n "$hop" && -z "$MC_NET_HOP" ]]; then
    fdai_mc_add stop route_missing "$name" "${MC_NET_TABLE##*/}" "$hop" "" \
      "az network route-table route create --subscription \"$(cut -d/ -f3 <<<"$MC_NET_TABLE")\" -g \"$(cut -d/ -f5 <<<"$MC_NET_TABLE")\" --route-table-name \"${MC_NET_TABLE##*/}\" -n \"${route:-default-via-hub}\" --address-prefix 0.0.0.0/0 --next-hop-type VirtualAppliance --next-hop-ip-address \"${hop}\""
  elif [[ -n "$hop" && "$hop" != "$MC_NET_HOP" ]]; then
    fdai_mc_add keep route_changed "$name" "${MC_NET_TABLE##*/}" "$hop" "$MC_NET_HOP"
  fi
  [[ -n "$MC_NET_HOP" || -n "$hub" ]] || return 0
  if [[ -n "$hub" ]]; then
    state="$(jq -r --arg h "${hub,,}" 'first(.[] | select((.remoteVirtualNetwork.id // "" | ascii_downcase) == $h) | .peeringState) // ""' <<<"$MC_NET_PEERINGS")"
    if [[ -z "$state" ]]; then
      fdai_mc_add stop peering_missing "$name" "$peering" "${hub##*/}" "" "$(_fdai_mc_peering_commands "$peering" "$hub" "$gateway")"
    elif [[ "$state" != "Connected" ]]; then
      fdai_mc_add stop peering_disconnected "$name" "$peering" "Connected" "$state" "$(_fdai_mc_peering_commands "$peering" "$hub" "$gateway")"
    fi
    return 0
  fi
  # No record: a broken peering still shows, and an appliance outside this network needs one.
  while IFS=$'\t' read -r peering state gateway hub; do
    [[ -n "$peering" ]] || continue
    fdai_mc_add stop peering_disconnected "$name" "$peering" "Connected" "$state" "$(_fdai_mc_peering_commands "$peering" "$hub" "$gateway")"
  done < <(jq -r '.[] | select(.peeringState != "Connected") | [.name, .peeringState, (.useRemoteGateways // false | tostring), (.remoteVirtualNetwork.id // "")] | @tsv' <<<"$MC_NET_PEERINGS")
  if [[ "$(jq length <<<"$MC_NET_PEERINGS")" == "0" ]]; then
    while IFS= read -r row; do
      _fdai_mc_in_range "$MC_NET_HOP" "$row" && return 0
    done < <(az network vnet show --ids "$MC_NET_VNET" --query 'addressSpace.addressPrefixes[]' -o tsv 2>/dev/null)
    fdai_mc_add stop peering_missing "$name" "" "$MC_NET_HOP" "" ""
  fi
}

# The names of the tags of a resource group, separated by commas, or "-" for none. Fails when they cannot be read.
_fdai_mc_group_tags() {
  local tags
  tags="$(az_read group show -n "$1" --query tags -o json 2>/dev/null)" || return 1
  jq -r '(. // {}) | keys | join(",") | if . == "" then "-" else . end' <<<"${tags:-null}" 2>/dev/null
}

# fdai_mc_inspect_group <subscription> <resource group> [recorded tag names of the group]: private endpoints and
# locks that make every change fail, and tags of the group.
fdai_mc_inspect_group() {
  local rows name state lock tags code
  if [[ -n "${3:-}" ]] && tags="$(_fdai_mc_group_tags "$2")"; then
    while IFS=$'\t' read -r code name; do
      [[ -z "$name" ]] || fdai_mc_add keep "$code" "$2" "$name"
    done < <(jq -rn --arg b "$3" --arg n "$tags" '($b | split(",") - ["-"]) as $b | ($n | split(",") - ["-"]) as $n
      | ["tags_added", ($n - $b | join(", "))], ["tags_removed", ($b - $n | join(", "))] | @tsv')
  fi
  rows="$(az_read network private-endpoint list -g "$2" -o json 2>/dev/null)" || rows="[]"
  while IFS=$'\t' read -r name state; do
    [[ -n "$name" ]] || continue
    fdai_mc_add stop endpoint_disconnected "$name" "" "Approved" "$state"
  done < <(jq -r '.[]? | .name as $n | ((.privateLinkServiceConnections // []) + (.manualPrivateLinkServiceConnections // []))[]
    | select((.privateLinkServiceConnectionState.status // "Approved") != "Approved") | [$n, .privateLinkServiceConnectionState.status] | @tsv' <<<"${rows:-[]}")
  # The list also holds locks of the subscription and of single resources. Of those, only a lock on something that
  # an update writes counts.
  lock="$(az lock list --resource-group "$2" -o json 2>/dev/null | jq -r '[.[]? | select(.level == "ReadOnly") | select((.id // "") | (test("/resourceGroups/[^/]+/providers/(?!Microsoft.Authorization/locks/)"; "i") | not)
      or test("/providers/(Microsoft.App|Microsoft.ContainerRegistry|Microsoft.ContainerService)/"; "i")) | .name] | join(", ")' 2>/dev/null || true)"
  [[ -z "$lock" ]] || fdai_mc_add stop lock_readonly "$2" "$lock"
}

# fdai_mc_inspect_firewall: a stopped firewall blocks every image and sign-in although the route and the peering are
# right. Finds the machines behind the next hop in the peered networks. What cannot be read counts as unknown.
fdai_mc_inspect_firewall() {
  local hop="${MC_NET_HOP:-}" subs sub lbs nics fws ids id states="" state stopped=() running=0 unknown=0 found=0 names=""
  [[ -n "$hop" ]] || return 0
  subs="$({ cut -d/ -f3 <<<"$MC_NET_VNET"; jq -r '.[] | .remoteVirtualNetwork.id // empty | split("/")[2]' <<<"$MC_NET_PEERINGS"; } | sort -u)"
  while IFS= read -r sub; do
    [[ -n "$sub" ]] || continue
    lbs="$(az network lb list --subscription "$sub" -o json </dev/null 2>/dev/null)" && nics="$(az network nic list --subscription "$sub" -o json </dev/null 2>/dev/null)" || continue
    # The address belongs to a load balancer in front of the machines, or to one machine.
    ids="$(jq -rn --arg ip "$hop" --slurpfile l <(echo "${lbs:-[]}") --slurpfile n <(echo "${nics:-[]}") '
      ([$l[0][] | select(any(.frontendIPConfigurations[]?; .privateIPAddress == $ip)) | .backendAddressPools[]?
         | (.backendIPConfigurations[]?.id), (.loadBalancerBackendAddresses[]?.networkInterfaceIPConfiguration.id // empty)
         | sub("/ipConfigurations/.*$"; "") | ascii_downcase] | unique) as $behind
      | $n[0][] | select(any(.ipConfigurations[]?; .privateIPAddress == $ip) or ((.id | ascii_downcase) as $n | $behind | index($n) != null))
      | .virtualMachine.id // empty' 2>/dev/null | sort -u)" || ids=""
    while IFS= read -r id; do
      [[ -n "$id" ]] || continue
      found=1
      state="$(az vm get-instance-view --ids "$id" --query "instanceView.statuses[?starts_with(code, 'PowerState/')].code | [0]" -o tsv </dev/null 2>/dev/null || true)"
      case "$state" in
        PowerState/running | PowerState/starting) running=1 ;;
        PowerState/*) stopped+=("$id"); states="${state#PowerState/}"; names+="${names:+, }${id##*/}" ;;
        *) unknown=1 ;;
      esac
    done <<<"$ids"
    if [[ "$found" -eq 0 ]]; then
      # Azure Firewall has no machine to look at. A stopped one gives its address back.
      fws="$(az rest --method GET --uri "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${sub}/providers/Microsoft.Network/azureFirewalls?api-version=2024-05-01" -o json </dev/null 2>/dev/null || true)"
      ! jq -e --arg ip "$hop" 'any(.value[]?; any(.properties.ipConfigurations[]?; .properties.privateIPAddress == $ip) or .properties.hubIPAddresses.privateIPAddress == $ip)' <<<"${fws:-null}" >/dev/null 2>&1 || return 0
    fi
  done <<<"$subs"
  [[ "$running" -eq 0 ]] || return 0
  if [[ "${#stopped[@]}" -gt 0 && "$unknown" -eq 0 ]]; then
    fdai_mc_add stop firewall_stopped "$hop" "$names" "running" "$states" "$(for id in "${stopped[@]}"; do echo "az vm start --ids \"${id}\""; done)"
  else
    fdai_mc_add info firewall_unknown "${MC_NET_VNET##*/}" "$hop"
  fi
}

fdai_mc_count() { # fdai_mc_count <decision>
  [[ "${#FDAI_MANUAL_CHANGES[@]}" -gt 0 ]] || { echo 0; return 0; }
  printf '%s\n' "${FDAI_MANUAL_CHANGES[@]}" | jq -s --arg d "$1" '[.[] | select(.decision == $d)] | length'
}

# Prints every change: a sentence for the log, and a line for the Hub.
fdai_mc_print() {
  local row command
  for row in "${FDAI_MANUAL_CHANGES[@]}"; do
    echo "    - [$(jq -r '.decision | ascii_upcase' <<<"$row")] $(fdai_mc_text <<<"$row")"
    while IFS= read -r command; do
      [[ -z "$command" ]] || echo "        ${command}"
    done < <(jq -r .command <<<"$row")
  done
  for row in "${FDAI_MANUAL_CHANGES[@]}"; do echo "${FDAI_MANUAL_CHANGE_PREFIX}${row}"; done
}

# The recorded network of an installation on Container Apps, from the tags of Core (JSON of the app on stdin).
fdai_mc_recorded_network_aca() {
  jq -c --arg t "$FDAI_BASELINE_ROUTE_TABLE_TAG" --arg r "$FDAI_BASELINE_ROUTE_TAG" --arg p "$FDAI_BASELINE_PEERING_TAG" --arg h "$FDAI_BASELINE_HUB_TAG" \
    'def v: if . == "-" then "" else (. // "") end;
    (.tags // {}) as $x | {table: ($x[$t] | v), route: ($x[$r] | v), peering: ($x[$p] | v), hub: ($x[$h] | v)}'
}

# The network of a subnet as the values that the record stores: {table, route, peering, hub}. Fails when it
# cannot be read, so that the caller keeps the older record.
_fdai_mc_network_record() {
  local name range via=""
  [[ -n "$1" ]] && _fdai_mc_read_network "$1" || return 1
  # The peering that leads to the firewall is the one whose network holds its address.
  while IFS=$'\t' read -r name range; do
    if [[ -n "$MC_NET_HOP" && -z "$via" ]] && _fdai_mc_in_range "$MC_NET_HOP" "$range"; then via="$name"; fi
  done < <(jq -r '.[] | .name as $n | (.remoteVirtualNetworkAddressSpace // .remoteAddressSpace // {}).addressPrefixes[]? | [$n, .] | @tsv' <<<"$MC_NET_PEERINGS")
  jq -cn --arg table "$MC_NET_TABLE" --arg hop "$MC_NET_HOP" --arg route "$MC_NET_ROUTE" --arg via "$via" --argjson p "$MC_NET_PEERINGS" '
    if $hop == "" then {} else
      ([$p[] | select(.peeringState == "Connected")] | if $via != "" then map(select(.name == $via)) elif length > 1 then [] else . end | first) as $c
      | {table: $table, route: "\($hop)|\($route)"} + (if $c == null then {} else {peering: "\($c.name)|\($c.useRemoteGateways // false)", hub: ($c.remoteVirtualNetwork.id // "")} end) end'
}

# fdai_baseline_record <log tag> <subscription> <resource group> <version> [subnet ID] [AKS namespace] [apps]
# Apps: the names that run this version, separated by spaces. The others keep the version of their older record.
# Without the names, every app runs this version.
# Call it as the last step of a successful installation or update. It never fails the caller.
fdai_baseline_record() {
  local tag="$1" rg="$3" version="$4" subnet="${5:-}" ns="${6:-}" at net apps app id key value keys pairs failed=() name doc group_tags stored net_known=1 only="${7:-}"
  [[ -n "${FDAI_AZ_SUBSCRIPTION_ID:-}" ]] || fdai_install_az_subscription_wrapper "$2"
  at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  net="$(_fdai_mc_network_record "$subnet")" || net_known=0 net='{}'
  group_tags="$(_fdai_mc_group_tags "$rg")" || group_tags=""
  if [[ -n "$ns" ]]; then
    stored="$(kubectl -n "$ns" get configmap "$FDAI_BASELINE_CONFIGMAP" -o json 2>/dev/null | jq -c '.data["baseline.json"] | fromjson' 2>/dev/null || true)"
    [[ "$net_known" -eq 1 ]] || net="$(jq -c '.network // {}' <<<"${stored:-"{}"}")"
    if ! doc="$(_fdai_mc_aks_docs "$ns")" || [[ -z "$doc" || "$doc" == "{}" ]]; then
      failed+=("$ns")
    else
      jq -cn --arg v "$version" --arg at "$at" --argjson net "$net" --argjson apps "$doc" --arg n "$FDAI_BASELINE_CONFIGMAP" --arg g "$group_tags" --arg only "$only" --argjson old "${stored:-"{}"}" \
      '{apiVersion: "v1", kind: "ConfigMap", metadata: {name: $n}, data: {"baseline.json": ({version: $v, at: $at, network: $net, group_tags: $g,
        apps: ($apps | with_entries(.key as $k | .value.version = (if $only == "" or ($only | split(" ") | index($k)) != null then $v else ($old.apps[$k].version // "-") end)))} | tojson)}}' \
      | kubectl -n "$ns" apply --server-side --force-conflicts -f - >/dev/null 2>&1 || failed+=("$FDAI_BASELINE_CONFIGMAP")
    fi
  else
    apps="$(az_read containerapp list -g "$rg" -o json 2>/dev/null)" || apps="[]"
    [[ -n "$(_fdai_mc_aca_apps <<<"${apps:-[]}")" ]] || failed+=("$rg")
    while IFS= read -r app; do
      [[ -n "$app" ]] || continue
      name="$(jq -r .name <<<"$app")" id="$(jq -r .id <<<"$app")"
      if [[ -z "$only" || " ${only} " == *" ${name} "* ]]; then stored="$version"; else stored="$(jq -r --arg t "$FDAI_BASELINE_TAG" '.tags[$t] // "" | split(";")[2] // "-"' <<<"$app")"; fi
      value="v1;$(jq -r '.properties.latestRevisionName // ""' <<<"$app");${stored};${at};$(_fdai_mc_aca_config <<<"$app")"
      keys="$(jq -r '[(.tags // {}) | keys[] | select(startswith("fdai:baseline") | not)] | join(",")' <<<"$app")"
      pairs=("${FDAI_BASELINE_TAG}=${value}")
      # Azure allows 256 characters in a tag. A longer list is left out, and tags are then not compared.
      if [[ "${#keys}" -le 256 ]]; then pairs+=("${FDAI_BASELINE_TAG_KEYS}=${keys:--}"); fi
      if [[ "$name" == *core* || "$(jq -r '.properties.template.containers[0].image // ""' <<<"$app")" == *core-control-plane* ]]; then
        [[ -z "$group_tags" || "${#group_tags}" -gt 256 ]] || pairs+=("${FDAI_BASELINE_GROUP_TAGS_TAG}=${group_tags}")
        while IFS=$'\t' read -r key value; do
          [[ -z "$key" || "${#value}" -gt 256 ]] || pairs+=("${key}=${value:--}")
        # A network that no longer uses a firewall clears what an earlier run recorded. One that could not be read does not.
        done < <([[ "$net_known" -eq 0 ]] || jq -r --argjson old "$(jq -c '.tags // {}' <<<"$app")" --arg t "$FDAI_BASELINE_ROUTE_TABLE_TAG" --arg r "$FDAI_BASELINE_ROUTE_TAG" --arg p "$FDAI_BASELINE_PEERING_TAG" --arg h "$FDAI_BASELINE_HUB_TAG" \
          '[[$t, .table], [$r, .route], [$p, .peering], [$h, .hub]][] | select((.[1] // "") != "" or $old[.[0]] != null) | @tsv' <<<"$net")
      fi
      az tag update --resource-id "$id" --operation Merge --tags "${pairs[@]}" -o none </dev/null >/dev/null 2>&1 || failed+=("$name")
    done < <(_fdai_mc_aca_apps <<<"$apps")
  fi
  if [[ "${#failed[@]}" -gt 0 ]]; then
    echo "[${tag}] WARNING: the settings of ${failed[*]} could not be recorded, so the next update cannot find what is changed by hand there." >&2
  else
    echo "[${tag}] Recorded the settings of this version, so the next update can find what is changed by hand."
  fi
}
