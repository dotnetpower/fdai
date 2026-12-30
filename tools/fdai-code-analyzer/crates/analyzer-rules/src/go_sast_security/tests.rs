// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn go_pkg_summary_detects_cross_file_sink_and_respects_safe_twin() {
        let svc_src = r#"package app
import "fmt"
func QueryUserUnsafe(id string) error {
    q := fmt.Sprintf("SELECT * FROM users WHERE id = %s", id)
    _, err := DB.Query(q)
    return err
}
func QueryUserSafe(id string) error {
    _, err := DB.Query("SELECT * FROM users WHERE id = ?", id)
    return err
}
"#;
        let bad_src = r#"package app
import "net/http"
func BadHandler(w http.ResponseWriter, r *http.Request) {
    id := r.URL.Query().Get("id")
    _ = QueryUserUnsafe(id)
}
"#;
        let good_src = r#"package app
import "net/http"
func GoodHandler(w http.ResponseWriter, r *http.Request) {
    id := r.URL.Query().Get("id")
    _ = QueryUserSafe(id)
}
"#;
        let units = vec![
            SourceUnit { path: "svc.go".to_owned(), content: svc_src.to_owned(), language: Language::Go },
            SourceUnit { path: "bad.go".to_owned(), content: bad_src.to_owned(), language: Language::Go },
            SourceUnit { path: "good.go".to_owned(), content: good_src.to_owned(), language: Language::Go },
        ];
        let edb = extract_units_to_edb(&units);

        let summaries = build_go_pkg_fn_summaries(&edb);
        assert!(summaries.get("queryuserunsafe").is_some_and(|s| s.sql_sink), "summaries={summaries:?}");
        assert!(!summaries.get("queryusersafe").is_some_and(|s| s.sql_sink), "summaries={summaries:?}");

        let hits = evaluate_go_sast_security(&edb, &mut Vec::new());
        let bad_sqli = hits.iter().any(|(nid, _, cwe, _, _)| {
            *cwe == "CWE-89" && edb.sym(edb.nodes[*nid as usize].span.file_id) == "bad.go"
        });
        let good_sqli = hits.iter().any(|(nid, _, cwe, _, _)| {
            *cwe == "CWE-89" && edb.sym(edb.nodes[*nid as usize].span.file_id) == "good.go"
        });
        assert!(bad_sqli, "expected CWE-89 on bad.go, hits={hits:?}");
        assert!(!good_sqli, "expected 0-FP on good.go, hits={hits:?}");
    }

    #[test]
    fn go_wave67_dead_cmd_field_strong_update_join_authz_and_role_escalation() {
        let dead_cmd = r#"package app
import ("net/http"; "os/exec")
func DeadCmd(w http.ResponseWriter, r *http.Request) {
    input := r.URL.Query().Get("input")
    _ = exec.Command("sh", "-c", "echo "+input)
}
"#;
        let strong_upd = r#"package app
import ("net/http"; "os")
type Req struct { Path string }
func StrongUpdate(w http.ResponseWriter, r *http.Request) {
    param := r.URL.Query().Get("file")
    req := Req{Path: param}
    req.Path = "default.txt"
    _, _ = os.ReadFile("/data/" + req.Path)
}
"#;
        let join_authz = r#"package app
import ("net/http"; "strconv")
func JoinAuthz(w http.ResponseWriter, r *http.Request) {
    c, _ := r.Cookie("session")
    var userID int
    DB.QueryRow("SELECT user_id FROM sessions WHERE token = ?", c.Value).Scan(&userID)
    oid, _ := strconv.Atoi(r.URL.Query().Get("order_id"))
    var id int
    DB.QueryRow("SELECT o.id FROM orders o INNER JOIN users u ON o.user_id = u.id WHERE o.id = ? AND u.id = ?", oid, userID).Scan(&id)
}
"#;
        let role_esc = r#"package app
import ("net/http"; "strings")
func RoleEsc(w http.ResponseWriter, r *http.Request) {
    uid := strings.TrimPrefix(r.URL.Path, "/profile/")
    var body map[string]interface{}
    ParseJSONBody(r, &body)
    if role, ok := body["role"].(string); ok {
        DB.Exec("UPDATE users SET role = ? WHERE id = ?", role, uid)
    }
}
"#;
        let units = vec![
            SourceUnit { path: "dead.go".to_owned(), content: dead_cmd.to_owned(), language: Language::Go },
            SourceUnit { path: "strong.go".to_owned(), content: strong_upd.to_owned(), language: Language::Go },
            SourceUnit { path: "join.go".to_owned(), content: join_authz.to_owned(), language: Language::Go },
            SourceUnit { path: "role.go".to_owned(), content: role_esc.to_owned(), language: Language::Go },
        ];
        let edb = extract_units_to_edb(&units);
        let hits = evaluate_go_sast_security(&edb, &mut Vec::new());
        let has = |file: &str, cwe: &str| {
            hits.iter().any(|(nid, _, c, _, _)| {
                *c == cwe && edb.sym(edb.nodes[*nid as usize].span.file_id) == file
            })
        };
        assert!(!has("dead.go", "CWE-78"), "dead exec.Command must not trigger CWE-78");
        assert!(!has("strong.go", "CWE-22"), "constant-overwritten struct field must not trigger CWE-22");
        assert!(!has("join.go", "CWE-862"), "INNER JOIN users u AND u.id = ? ownership check must not trigger CWE-862");
        assert!(has("role.go", "CWE-862"), "self role mass-assignment must trigger CWE-862");
    }
}
