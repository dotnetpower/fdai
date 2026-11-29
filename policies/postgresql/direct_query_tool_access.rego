# METADATA
# title: Alert on direct query-tool connections to postgresql-server
# description: |
#   Detects direct human or interactive query-tool connections (psql, DBeaver,
#   DataGrip, pgAdmin, Azure Data Studio, TablePlus, VS Code SQL extensions)
#   to a postgresql-server using three orthogonal signals: non-allowlisted
#   principal/role, non-allowlisted client network, and query-tool client
#   signatures. Emits a critical alert unless matched by an active approved
#   break-glass window (downgraded to high while still audited).
# custom:
#   rule_id: postgresql-server.direct-query-tool-access
#   severity: critical
#   category: security
package fdai.postgresql.direct_query_tool_access

import rego.v1

default deny := false
default not_measured := false
default effective_severity := "critical"

known_query_tool_tokens := [
  "psql",
  "dbeaver",
  "datagrip",
  "pgadmin",
  "azuredatastudio",
  "azure data studio",
  "tableplus",
  "heidisql",
  "navicat",
  "sqltools",
  "vscode",
  "postico",
  "pgcli",
  "sqlectron",
  "jetbrains",
]

# Fail-honest: if connection auditing/logging is not enabled, do not report 0 findings.
not_measured if {
  input.resource.type == "postgresql-server"
  input.observation.log_connections_enabled == false
}

not_measured if {
  input.resource.type == "postgresql-server"
  input.observation.diagnostic_settings_enabled == false
  input.observation.pg_stat_activity_enabled == false
}

principal_allowlisted if {
  principal := lower(trim_space(object.get(input.session, "principal", "")))
  some allowed in object.get(input.policy, "allowed_principals", [])
  lower(trim_space(allowed)) == principal
}

client_ip_allowlisted if {
  ip := trim_space(object.get(input.session, "client_ip", ""))
  ip != ""
  some cidr in object.get(input.policy, "allowed_cidrs", [])
  net.cidr_contains(cidr, ip)
}

query_tool_signature_matched if {
  app := lower(trim_space(object.get(input.session, "application_name", "")))
  app != ""
  some token in known_query_tool_tokens
  contains(app, token)
}

query_tool_signature_matched if {
  object.get(input.session, "catalog_scan_detected", false) == true
}

unallowlisted_principal if {
  principal := trim_space(object.get(input.session, "principal", ""))
  principal != ""
  not principal_allowlisted
}

unallowlisted_client_ip if {
  ip := trim_space(object.get(input.session, "client_ip", ""))
  ip != ""
  count(object.get(input.policy, "allowed_cidrs", [])) > 0
  not client_ip_allowlisted
}

break_glass_active if {
  bg := object.get(input, "break_glass", {})
  bg.approved == true
  bg.active == true
  lower(trim_space(object.get(bg, "principal", ""))) == lower(trim_space(object.get(input.session, "principal", "")))
  lower(trim_space(object.get(bg, "database", ""))) == lower(trim_space(object.get(input.session, "database", "")))
}

suspicious_direct_access if {
  query_tool_signature_matched
}

suspicious_direct_access if {
  unallowlisted_principal
}

suspicious_direct_access if {
  unallowlisted_client_ip
}

deny if {
  input.resource.type == "postgresql-server"
  not not_measured
  suspicious_direct_access
}

effective_severity := "high" if {
  deny
  break_glass_active
}

deny_reasons contains "query_tool_signature" if {
  deny
  query_tool_signature_matched
}

deny_reasons contains "unallowlisted_principal" if {
  deny
  unallowlisted_principal
}

deny_reasons contains "unallowlisted_client_ip" if {
  deny
  unallowlisted_client_ip
}

deny_reason := "direct_query_tool_access_approved_break_glass" if {
  deny
  break_glass_active
} else := "direct_query_tool_access_detected" if {
  deny
}
