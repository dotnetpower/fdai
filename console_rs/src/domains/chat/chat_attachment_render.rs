// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The answer about a table or a log of sign-ins, written from its counts without a model.

use super::chat_attachment_analyzer::ChatAttachmentAnalysis;
use super::chat_attachment_cli_summary::render_cli_log_summary_markdown;
use super::chat_attachment_easm::render_easm_attachment_markdown;
use super::chat_attachment_m365::render_m365_audit_markdown;

#[must_use]
pub(super) fn render_attachment_analysis_markdown(
    analysis: &ChatAttachmentAnalysis,
    user_prompt: &str,
    english: bool,
) -> String {
    let mut md = String::new();
    if let Some(ref s) = analysis.entra_summary {
        let critical_total =
            s.high_risk_compromises + s.spray_ips_compromised + s.post_denial_breakout_users;
        if english {
            md.push_str(&format!(
                "### In-Memory Azure Entra ID Sign-in Log Analysis (`{}`)\n\n",
                analysis.filename
            ));
            md.push_str(&format!(
                "- **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most, without raw customer identifiers\n- **Dataset**: `{}` rows (`{}` format, analyzed in `{} ms`)\n- **Overall verdict**: {} ({} prioritized security signals emitted, max score `{}`)\n\n",
                s.records_evaluated,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                if critical_total > 0 {
                    "**CRITICAL compromise indicators detected — immediate triage recommended**"
                } else if analysis.entra_signals_emitted > 0 {
                    "**Suspicious identity activity detected — review recommended**"
                } else {
                    "**No high-confidence attack pattern detected in this batch**"
                },
                analysis.entra_signals_emitted,
                analysis.entra_max_score_x100
            ));
            md.push_str(
                "| Detection Dimension | Observed Count | Interpretation |\n|---|---:|---|\n",
            );
            md.push_str(&format!(
                "| Successful sign-ins (`0`) | {} | Baseline authenticated traffic |\n",
                s.success_count
            ));
            md.push_str(&format!("| Benign device/session/MFA-prompt noise suppressed (`50155`/`70044`/`50074`) | {} | Filtered out to prevent false-positive floods |\n", s.benign_noise_suppressed));
            md.push_str(&format!("| Credential / lockout failures (`50126`/`50053`/`50034`) | {} | Active brute-force / spray failure volume |\n", s.credential_failure_count));
            md.push_str(&format!("| High-risk Identity Protection events (compromised successes) | {} ({}) | `atRisk`/`high`, `maliciousIPAddress`, `anonymizedIPAddress`, `unlikelyTravel` |\n", s.high_risk_events, s.high_risk_compromises));
            md.push_str(&format!("| IP-fanout Password Spray IPs (with success / NAT dampened) | {} ({} / {}) | Distinct failed accounts per IP with corporate NAT confounder control |\n", s.spray_ips_detected, s.spray_ips_compromised, s.nat_proxy_dampened_ips));
            md.push_str(&format!("| Distributed IP-Rotated Password Spray Waves | {} | Cross-IP low-and-slow credential spray across >= 4 IPs and >= 6 accounts within 60m |\n", s.distributed_spray_waves));
            md.push_str(&format!("| Impossible Travel users (pairs) | {} ({}) | Haversine >= 500km, >= 800km/h or simultaneous distant sessions |\n", s.impossible_travel_users, s.impossible_travel_pairs));
            md.push_str(&format!("| MFA Fatigue users (`500121` >= 3 in 30m) | {} | Repeated strong-auth denials |\n", s.mfa_fatigue_users));
            md.push_str(&format!("| Post-Denial Breakout users (`>= 5` cred fails -> success in 15m) | {} | Direct `INV-12` compromise transition indicator |\n", s.post_denial_breakout_users));
            md.push_str(&format!("| Account-targeted brute-force actors (`>= 15` cred fails) | {} | High-volume single-account targeting |\n\n", s.user_bruteforce_actors));
            md.push_str(
                "**Recommended next actions (Read-Only Advisory · HIL required for mutations):**\n",
            );
            md.push_str("1. Revoke refresh tokens and require MFA re-registration for accounts involved in **High-risk Compromises**, **Spray-with-Success**, and **Post-Denial Breakout**.\n");
            md.push_str("2. Block non-NAT Password Spray source IPs via Conditional Access Named Locations and verify Smart Lockout thresholds.\n");
            md.push_str("3. Enable Entra ID Risk-Based Conditional Access (`High` sign-in risk -> Block or Require MFA) and Number Matching to neutralize MFA Fatigue.\n");
        } else {
            md.push_str(&format!(
                "### 첨부 Azure Entra ID Sign-in 로그 인메모리 분석 결과 (`{}`)\n\n",
                analysis.filename
            ));
            md.push_str(&format!(
                "- **보안·프라이버시 경계**: **원본 파일은 저장하지 않습니다.** 분석 결과만 암호화해 최대 2분 보관하며, 원시 고객 식별자는 넣지 않습니다\n- **분석 규모**: 총 **{}행** (`{}` 포맷 · 소요 **{} ms**)\n- **종합 판정**: {} (우선순위 보안 시그널 **{}건** 도출 · 최고 위험 점수 `{}`)\n\n",
                s.records_evaluated,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                if critical_total > 0 {
                    "**긴급(Critical) 계정 침해 징후 탐지 — 즉시 대응 필요**"
                } else if analysis.entra_signals_emitted > 0 {
                    "**의심 신원 접근 패턴 탐지 — 우선 검토 권장**"
                } else {
                    "**고신뢰 공격 패턴 미탐지 (정상 범위)**"
                },
                analysis.entra_signals_emitted,
                analysis.entra_max_score_x100
            ));
            md.push_str("| 탐지 항목 | 실측 건수 | 해석 |\n|---|---:|---|\n");
            md.push_str(&format!(
                "| 정상 로그인 성공 (`0`) | {} | 기준 인증 트래픽 |\n",
                s.success_count
            ));
            md.push_str(&format!("| 정상 기기·세션·MFA 프롬프트 노이즈 억제 (`50155`/`70044`/`50074`) | {} | 오탐 폭주 방지를 위해 자동 분리 |\n", s.benign_noise_suppressed));
            md.push_str(&format!("| 자격증명·계정잠금 오류 (`50126`/`50053`/`50034`) | {} | 브루트포스·스프레이 핵심 실패 모수 |\n", s.credential_failure_count));
            md.push_str(&format!("| 고위험 Identity Protection 이벤트 (성공 동반 침해) | {} (**{}**) | `atRisk`/`high`, `maliciousIPAddress`, `anonymizedIPAddress`, `unlikelyTravel` |\n", s.high_risk_events, s.high_risk_compromises));
            md.push_str(&format!("| IP 팬아웃 Password Spray IP (성공 동반 / 사내 NAT 완화) | {} (**{}** / {}) | IP당 다수 고유 계정 실패 집계 + 사내 공용 NAT 오탐 제어 |\n", s.spray_ips_detected, s.spray_ips_compromised, s.nat_proxy_dampened_ips));
            md.push_str(&format!("| 분산 IP 회전 Password Spray 파동 | {} | 60분 내 4개 이상 IP에서 6개 이상 계정으로 분산 시도된 저빈도 스프레이 |\n", s.distributed_spray_waves));
            md.push_str(&format!("| Impossible Travel 사용자 (이동 쌍) | {} ({}) | Haversine ≥ 500km, ≥ 800km/h 또는 동시 원거리 세션 |\n", s.impossible_travel_users, s.impossible_travel_pairs));
            md.push_str(&format!("| MFA 피로 공격 의심 사용자 (`500121` 30분 내 ≥ 3회) | {} | 반복적 다단계 인증 거부 버스트 |\n", s.mfa_fatigue_users));
            md.push_str(&format!("| 실패 후 단시간 성공 돌파 (`Post-Denial Breakout`) | **{}** | 15분 내 자격증명 오류 ≥ 5회 직후 성공 (`INV-12` 직결) |\n", s.post_denial_breakout_users));
            md.push_str(&format!("| 계정 집중 브루트포스 대상 (`≥ 15`회 자격증명 실패) | {} | 단일 계정 집중 시도 |\n\n", s.user_bruteforce_actors));
            md.push_str("**권장 후속 조치 (조회 전용 권장 사항 · 실제 변경은 HIL 승인 필요):**\n");
            md.push_str("1. **고위험 로그인 성공**, **Spray 성공 동반**, **Post-Denial Breakout** 계정에 대해 우선적으로 리프레시 토큰 폐기 및 MFA 재등록 여부를 확인하세요.\n");
            md.push_str("2. 사내 NAT로 분류되지 않은 Password Spray 출발지 IP는 Conditional Access Named Locations 차단 목록 반영을 검토하세요.\n");
            md.push_str("3. 위험 기반 조건부 액세스(High 위험 차단/MFA 강제) 및 숫자 일치(Number Matching) 정책이 전 사용자에 적용되었는지 점검하세요.\n");
        }
    } else if let Some(ref m365) = analysis.m365_summary {
        md.push_str(&render_m365_audit_markdown(analysis, m365, english));
    } else if let Some(ref cli) = analysis.cli_summary {
        md.push_str(&render_cli_log_summary_markdown(analysis, cli, english));
    } else if let Some(ref easm) = analysis.easm_summary {
        md.push_str(&render_easm_attachment_markdown(analysis, easm, english));
    } else if let Some(ref arm) = analysis.arm_summary {
        if english {
            md.push_str(&format!(
                "### In-Memory Azure ARM Activity Log & Ontology Distillation Analysis (`{}`)\n\n\
                 - **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most, without raw PII\n\
                 - **Dataset**: `{}` events across `{}` subscriptions (`{}`, `{} ms`)\n\
                 - **AI Control-Plane Summary**: accounts_created=`{}`, model_deployments=`{}`, listKeys=`{}`, cross_sub_sprawl_actors=`{}`, dataplane_blindspots=`{}`, bitemporal_edges_distilled=`{}`, AP-16=`{}`\n",
                analysis.filename,
                arm.records_evaluated,
                arm.distinct_subscriptions,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                arm.ai_accounts_created,
                arm.ai_deployments_created,
                arm.ai_listkeys_calls,
                arm.cross_sub_ai_sprawl_actors,
                arm.ai_dataplane_blindspots,
                arm.distilled_bitemporal_edges,
                arm.ap16_killchain_detected
            ));
        } else {
            md.push_str(&format!(
                "### 메모리 전용 Azure ARM 활동 로그 · 온톨로지 증류 분석 (`{}`)\n\n\
                 - **개인정보 격리**: 원본 파일은 저장하지 않고, 분석 결과만 암호화해 최대 2분 보관 (원본 PII 미포함)\n\
                 - **분석 범위**: `{}`건 이벤트 · `{}`개 구독 (`{}`, `{} ms`)\n\
                 - **AI 제어면·온톨로지 요약**: AI 계정 생성=`{}`건, 모델 배포=`{}`건, `listKeys`=`{}`건, 크로스-구독 AI Sprawl 행위자=`{}`명, 데이터플레인 진단 공백=`{}`건, 양시점 증류 엣지=`{}`건, AP-16 킬체인=`{}`\n",
                analysis.filename,
                arm.records_evaluated,
                arm.distinct_subscriptions,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                arm.ai_accounts_created,
                arm.ai_deployments_created,
                arm.ai_listkeys_calls,
                arm.cross_sub_ai_sprawl_actors,
                arm.ai_dataplane_blindspots,
                arm.distilled_bitemporal_edges,
                arm.ap16_killchain_detected
            ));
        }
    } else if let Some(ref g) = analysis.general_summary {
        if english {
            md.push_str(&format!(
                "### In-Memory Tabular File Analysis (`{}`)\n\n- **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most\n- **Format**: `{}` · **Rows**: `{}` · **Columns**: `{}` · **Elapsed**: `{} ms`\n- **Error-like rows**: `{}` · **Warning-like rows**: `{}`\n\n",
                analysis.filename,
                analysis.format.to_ascii_uppercase(),
                g.row_count,
                g.column_count,
                analysis.elapsed_ms,
                g.error_row_count,
                g.warning_row_count
            ));
            md.push_str("| Column | Non-Empty | Numeric (Min..Max) | Error-Like Cells |\n|---|---:|---|---:|\n");
            for c in g.column_stats.iter().take(20) {
                let num_range = match (c.numeric_min, c.numeric_max) {
                    (Some(lo), Some(hi)) if c.numeric_count > 0 => {
                        format!("{} ({:.2}..{:.2})", c.numeric_count, lo, hi)
                    }
                    _ => String::from("-"),
                };
                md.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    c.name, c.non_empty, num_range, c.error_like_count
                ));
            }
            if g.threat_matched_rows > 0 {
                md.push_str(&format!(
                    "\n#### Authoritative Threat Signature Scan ({} matched rows, {} rules active)\n\n| Rule ID & Signature | Matched Rows |\n|---|---:|\n",
                    g.threat_matched_rows,
                    fdai_domain_core::subscription_security_shield::total_threat_rule_count()
                ));
                for (rule_label, cnt) in g.threat_rule_hits.iter().take(15) {
                    md.push_str(&format!("| `{rule_label}` | {cnt} |\n"));
                }
            }
        } else {
            md.push_str(&format!(
                "### 첨부 표 파일 인메모리 분석 결과 (`{}`)\n\n- **보안·프라이버시 경계**: **원본 파일은 저장하지 않습니다.** 분석 결과만 암호화해 최대 2분 보관합니다\n- **포맷**: `{}` · **행 수**: **{}행** · **컬럼 수**: **{}개** · **소요 시간**: `{} ms`\n- **오류/실패 키워드 포함 행**: **{}건** · **경고/높음 키워드 포함 행**: **{}건**\n\n",
                analysis.filename,
                analysis.format.to_ascii_uppercase(),
                g.row_count,
                g.column_count,
                analysis.elapsed_ms,
                g.error_row_count,
                g.warning_row_count
            ));
            md.push_str("| 컬럼명 | 유효 셀 수 | 숫자 분포 (최소..최대) | 오류·실패성 셀 |\n|---|---:|---|---:|\n");
            for c in g.column_stats.iter().take(20) {
                let num_range = match (c.numeric_min, c.numeric_max) {
                    (Some(lo), Some(hi)) if c.numeric_count > 0 => {
                        format!("{} ({:.2}..{:.2})", c.numeric_count, lo, hi)
                    }
                    _ => String::from("-"),
                };
                md.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    c.name, c.non_empty, num_range, c.error_like_count
                ));
            }
            if g.threat_matched_rows > 0 {
                md.push_str(&format!(
                    "\n#### 권위 보안 위협 시그니처 스캔 결과 (탐지 **{}행** · 내장 규칙 **{}종** 적용)\n\n| 규칙 ID · 위협 시그니처 | 탐지 행 수 |\n|---|---:|\n",
                    g.threat_matched_rows,
                    fdai_domain_core::subscription_security_shield::total_threat_rule_count()
                ));
                for (rule_label, cnt) in g.threat_rule_hits.iter().take(15) {
                    md.push_str(&format!("| `{rule_label}` | {cnt} |\n"));
                }
            }
        }
    }
    if !user_prompt.trim().is_empty() {
        let q_preview: String = user_prompt.trim().chars().take(120).collect();
        if english {
            md.push_str(&format!(
                "\n> Analyzed strictly against your prompt: *{}*\n",
                q_preview
            ));
        } else {
            md.push_str(&format!(
                "\n> 요청 질문(*{}*) 기준으로 첨부 파일의 실측 통계와 위협 패턴을 분석했습니다.\n",
                q_preview
            ));
        }
    }
    if analysis.general_summary.is_some() {
        md.push_str(if english {
            "\n> This is a summary of the whole table. Questions about single rows need the setting \"Send rows of attached tables to the AI model\", which an administrator turns on in the environment settings.\n"
        } else {
            "\n> 표 전체의 요약입니다. 특정 행에 대한 질문은 관리자가 설정의 '실행 환경 · 수집기' 화면에서 \"첨부한 표의 행을 AI 모델에 보내기\"를 켜야 답할 수 있습니다.\n"
        });
    }
    md
}

