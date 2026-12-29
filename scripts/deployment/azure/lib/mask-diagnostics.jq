# Replaces names of the customer in a diagnostic text with aliases. Run it with: jq -Rrs --argjson known '[["sub", "name"]]' -f <this file>
# The same name gets the same alias within one file. A word that only looks like a name is replaced too.

def public_host: IN("login.microsoftonline.com", "management.azure.com", "graph.microsoft.com", "api.loganalytics.io",
  "mcr.microsoft.com", "hub.msfdai.com", "www.cisa.gov", "api.msrc.microsoft.com", "prices.azure.com", "slack.com");

def own_word: IN("fdai-console-v1", "fdai-operator-service", "fdai-core-control-plane", "fdai-aks-observer", "fdai-diagnostics",
  "console-web", "core-control-plane", "operator-service", "control-plane", "azure-inventory-observer", "azure-log-observer",
  "alert-delivery", "container-app", "flexible-server", "read-only", "resource-graph", "resource-group", "retry-after",
  "timed-out", "time-out", "not-ready", "utf-8", "scram-sha-256", "tlsv1", "sha256", "http1", "http2", "ipv4", "ipv6", "k8s", "oauth2", "tls1", "v1", "v2", "v3");

# A number, also with a unit; an error code of Azure or PostgreSQL.
def plain_number: test("^([0-9]+[A-Za-z]{0,3}|AADSTS[0-9]+|[0-9][0-9A-Z]{4})$");

def hide_secrets:
  gsub("(?i)(?<k>(password|passwd|pwd|secret|token|api[_-]?key|account[_-]?key|sharedaccess(key|signature)|authorization|sig|code_verifier|client_secret)[\"']?\\s*[:=]\\s*[\"']?)(bearer\\s+)?[^\\s\"'&;,]+"; "\(.k)***")
  | gsub("(?i)bearer\\s+[A-Za-z0-9._~+/=-]+"; "Bearer ***")
  | gsub("eyJ[A-Za-z0-9_-]{8,}(\\.[A-Za-z0-9_-]*)*"; "***")
  | gsub("://[^/\\s:@]*:[^/\\s@]*@"; "://***@")
  | gsub("[A-Za-z0-9+/_]{48,}={0,2}"; "***");

def token: "(?<uuid>[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12})"
  + "|(?<short>\\b[0-9a-fA-F]{8}…)"
  + "|(?<user>[A-Za-z0-9._%+#-]+@[A-Za-z0-9-]+(\\.[A-Za-z0-9-]+)+)"
  + "|(?<time>[0-9]{4}-[0-9]{2}-[0-9]{2}([T ][0-9:.]+(Z|[+-][0-9:]+)?)?)"
  + "|(?<ip>\\b[0-9]{1,3}(\\.[0-9]{1,3}){3}\\b|(?<![0-9A-Za-z:])([0-9a-fA-F]{1,4}:){1,7}(:?[0-9a-fA-F]{1,4}){0,7}(?<=[0-9a-fA-F:]{7}))"
  + "|(?<host>\\b[A-Za-z0-9_-]+(\\.[A-Za-z0-9_-]+)*\\.(com|net|org|io|gov|edu|dev|app|cloud|local|internal|corp|lan|info|biz|kr|jp|cn|us|uk|eu|de|fr|ms|ai|co|me|tech|site|online)\\b)"
  + "|(?<part>(?<=\\[)[a-z][a-z-]*[a-z](?=\\]))"
  + "|(?<word>[A-Za-z0-9_-]+)"
  + "|(?<other>[^A-Za-z0-9_-]+)";

def alias($kind; $of): ($of | ascii_downcase) as $key
  | (if .seen[$key] then . else .count[$kind] += 1 | .seen[$key] = "\($kind)#\(.count[$kind])" end)
  | .out += [.seen[$key]];

def keep($text): .out += [$text];

hide_secrets as $text
| ([$known[] | select(.[1] | length > 2)] | unique_by(.[1] | ascii_downcase) | sort_by(.[1] | -length)) as $known
| ($known | map({key: (.[1] | ascii_downcase), value: .[0]}) | from_entries) as $names
# A name with a space or another character that no word holds becomes one word first.
| ([$known[] | select(.[1] | test("[^A-Za-z0-9_-]"))] | to_entries | map(.value + ["knownphrase_" + ("x" * (.key + 1))])) as $phrases
| ($phrases | map({key: .[2], value: .}) | from_entries) as $phrase_of
| (reduce $phrases[] as $p ($text; gsub("\\Q" + $p[1] + "\\E"; $p[2]; "i"))) as $text
| reduce ($text | match(token; "g")) as $m ({seen: {}, count: {}, out: []};
    $m.string as $s
    | ([$m.captures[] | select(.name != null and .string != null) | .name] | first) as $kind
    | ($s | ascii_downcase) as $low
    | if $kind == "other" or $kind == "time" then keep($s)
      elif $kind == "uuid" or $kind == "short" then alias("id"; $s[0:8])
      elif $kind == "user" then alias("user"; $s)
      elif $kind == "ip" then (if ($s | test("^(127\\.0\\.0\\.1|0\\.0\\.0\\.0|[0-9]{1,2}:[0-9]{2}:[0-9]{2})$")) then keep($s) else alias("ip"; $s) end)
      elif $kind == "host" then (if ($low | public_host) or ($low | test("^microsoft\\.(app|network|insights)$")) then keep($s) else alias("host"; $s) end)
      elif $phrase_of[$s] then alias($phrase_of[$s][0]; $phrase_of[$s][1])
      elif $names[$low] then alias($names[$low]; $s)
      # A service writes the name of its own part in brackets: [azure-inventory-observer].
      elif $kind == "part" or ($low | own_word) or ($s | plain_number) then keep($s)
      elif ($low | test("^m[ce]_")) or any($low | split("_")[]; $names[.] != null) then alias("name"; $s)
      elif ($s | test("^-+$|^[A-Za-z_]+$|^-{1,2}[A-Za-z]+$")) then keep($s)
      elif ($s | test("[A-Za-z]")) then alias("name"; $s)
      else keep($s) end)
| .out | join("")
