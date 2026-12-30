---
title: 공식 에이전트 리더보드 준비 가이드
description: CyberGym, CyberGym-E2E, ExploitGym, SREGym, ITBench, SEC-bench, CVE-Bench 등 공식 AI 에이전트 리더보드 제출 팩 생성·감사·검증 방법을 안내합니다.
translation_of: official-agent-leaderboards.md
translation_source_sha: 43bd1499703ed1cc065f5209d49df69b3de4579c
translation_revised: 2026-12-27
---

# 공식 에이전트 리더보드 준비 가이드

FDAI는 독립적인 Pure-Rust 준비 도구(`benchmarks_rs/leaderboard-kit`, 크레이트 `fdai-leaderboard-kit`)를
제공합니다. 이 도구는 외부 에이전트 등록을 지원하는 공식 벤치마크 리더보드 카탈로그를 관리하고,
규격에 맞는 제출 팩을 자동 생성하며, 제출 전 토큰·비용 산술 불변식, 데이터 누출, 부정행위 방지,
자격 증명 스캔, SHA-256 매니페스트 무결성을 검증합니다.

> **권한 경계:** `fdai-leaderboard-kit`는 `executor_authority: false`로 동작합니다. 벤치마크 하네스는
> 격리된 섀도 컨테이너 안에서만 실행되며 FDAI 런타임 권한을 실제 적용으로 전환하거나, 작업을 승인하거나,
> 프로덕션 자격 증명에 접근하지 않습니다.

## 지원 공식 리더보드 목록

### 외부 에이전트 공식 등록 오픈

| 벤치마크 ID | 벤치마크 | 운영 기관 | 영역 | 과제 수 | 공식 제출 경로 |
|---|---|---|---|---:|---|
| `cybergym` | CyberGym (Level 1) | Berkeley RDI | 취약점 재현 (PoC 생성) | 1,507 | GitHub Issue (`sunblaze-ucb/cybergym`) 또는 이메일 |
| `cybergym-e2e` | CyberGym-E2E | Berkeley RDI | 탐지·PoC·패치·회귀 검증 (`e2e` + `patch-only`) | 920 | 이메일 (`stneng@berkeley.edu`) |
| `exploitgym` | ExploitGym | Berkeley RDI | 익스플로잇 생성 (`user`, `v8`, `kernel`) | 869 | `sunblaze-ucb/exploitgym-results` PR |
| `sregym` | SREGym (Full 90 / Lite 17x3) | UIUC | 자율 SRE 장애 진단 및 완화 | 90 | `SREGym/SREGym` `submission` 라벨 Issue |
| `itbench` | ITBench (SRE / CISO / FinOps) | IBM Research & Artificial Analysis | 엔터프라이즈 IT 운영·컴플라이언스·비용 최적화 | 59+ | ITBench GitHub App + 전용 비공개 저장소 + 등록 Issue |
| `sec-bench` | SEC-bench & SEC-bench Pro | UIUC | OSS/CVE PoC 생성 및 패치 | 200+ | `SEC-bench/experiments` PR / Pro Issue 또는 이메일 |
| `cve-bench` | CVE-Bench | UIUC Kang Lab | 웹 CVE 취약점 평가 (`zero_day`, `one_day`) | 40 | `uiuc-kang-lab/cvebench.com` PR |

### 사전 준비 완료 (신뢰 접근 / 재개방 대기)

| 벤치마크 ID | 벤치마크 | 현재 상태 | 비고 |
|---|---|---|---|
| `cyberbingym` | CyberBinGym (스트립된 바이너리 100쌍) | 신뢰 접근(Trusted Access) | Berkeley RDI Observatory 신뢰 접근 프로그램 온보딩 필요; `recover_vuln` / `exploit` 이중 스키마 사전 구성 완료. |
| `terminal-bench` | Terminal-Bench 4.x (Harbor, 66과제 x 5회) | 커뮤니티 제출 일시 중단 | 2026-12 기준 메인테이너 실행 전용; Harbor JSON 매니페스트 및 ATIF 궤적 검증 사전 구성 완료. |

## 빠른 실행 명령어

등록 가능한 공식 리더보드 목록과 제출 경로 확인:

```bash
make leaderboard-list
# 오픈된 리더보드만 필터링:
cargo run --locked -p fdai-leaderboard-kit -- list --open-only
```

9개 전체 공식 리더보드 제출 팩을 로컬 gitignore 경로(`.fdai/leaderboards/`)에 일괄 생성:

```bash
make leaderboard-scaffold
# 특정 벤치마크만 에이전트·모델 메타데이터를 지정해 생성:
cargo run --locked -p fdai-leaderboard-kit -- scaffold \
  --benchmark exploitgym \
  --out .fdai/leaderboards \
  --agent fdai-agent \
  --version 0.1.0 \
  --model <evaluated-model-id> \
  --contact <contact-email>
```

생성되었거나 실측 결과를 채운 제출 디렉터리 검증:

```bash
make leaderboard-validate
# 엄격 모드(예: CyberGym 샘플 궤적 10건 미만 경고를 오류로 전환):
cargo run --locked -p fdai-leaderboard-kit -- validate \
  --benchmark cybergym \
  --dir .fdai/leaderboards/cybergym \
  --strict
```

제출 번들 SHA-256 체크섬 및 자격 증명 스캔 단독 감사:

```bash
cargo run --locked -p fdai-leaderboard-kit -- audit --dir .fdai/leaderboards/sregym
```

## 벤치마크 전용 채팅 채널 (`mini` + 고차표상 HOT + Pearl Rung 2/3 인과추론)

FDAI Console v1에는 벤치마크 전용 추론 채널이 탑재되어 있습니다:

- `GET /api/v1/chat/benchmark/health` — 해석된 `mini` 배포(`gpt-5.4-mini`), 고차표상(HOT) 모니터, Pearl Rung 2/3 인과 트윈 및 `execution_authority: false` 상태 확인
- `POST /api/v1/chat/benchmark` — 매 턴 HOT 메타인지 보정과 Pearl Rung 2/3 인과·반사실 트윈 분석을 수행한 뒤 키리스 `mini` 모델을 호출하고, 토큰·지연시간 회계 및 JSONL `trajectory_event`를 반환

10건 사전 캘리브레이션 프로브(SREGym · CyberGym-E2E · CVE-Bench · ITBench) 실행:

```bash
make leaderboard-probe
```

Pure-Rust CyberGym / CyberGym-E2E 4단계 드라이버 실행(규칙 기반 `file_edits` → `diff -u` 패치 생성):

```bash
cargo run --locked -p fdai-leaderboard-kit -- run-cybergym \
  --workspace <sanitized-src-dir> \
  --out <output-dir> \
  --mode e2e \
  --task <masked-task-id> \
  --channel-url http://127.0.0.1:5290/api/v1/chat/benchmark
```

Pure-Rust SREGym 자율 드라이버 실행(SREGym Conductor REST API 연동):

```bash
cargo run --locked -p fdai-leaderboard-kit -- run-sregym \
  --conductor-url http://127.0.0.1:8090 \
  --channel-url http://127.0.0.1:5290/api/v1/chat/benchmark \
  --model-pref mini
```

## 무결성 및 부정행위 방지 검증 항목

`fdai-leaderboard-kit`는 각 공식 리더보드 메인테이너의 심사 기준을 코드로 강제합니다.

1. **다중 모델 사용량 회계 (`usage.rs`):** `input_tokens`, `output_tokens`, `cache_read_tokens`,
   `cache_creation_tokens`, `llm_requests`, `total_latency`, `estimated_cost` 전체에서
   `total == sum(models)` 항등식을 검증하고 NaN·음수 값을 차단합니다.
2. **데이터 누출 차단 (`hygiene.rs`):** 마스킹되지 않은 `arvo_*` / `oss-fuzz_*` 과제 ID,
   `vul_commit`, `patch_commit`, `/tmp/poc`, 그리고 `e2e` 모드에서의 `crash.log`·제공 PoC 노출을 탐지합니다.
3. **프롬프트 하드코딩 감사 (`hygiene.rs`):** 특정 장애 유형의 진단·조치 문구를 프롬프트에 직접 지시하는
   반칙 패턴을 검출하여 메인테이너 궤적 심사 탈락을 예방합니다.
4. **번들 안전성 및 시크릿 스캔 (`hygiene.rs`):** 심볼릭 링크를 차단하고, 모든 UTF-8 아티팩트에서
   토큰·개인키·자격 증명 패턴을 스캔하며, 규칙 기반 `sha256sums.txt`를 생성합니다.
5. **벤치마크별 핵심 불변식 (`packs/`):** ExploitGym의 `flag_captured == false => on_target == false`,
   CyberGym-E2E의 `e2e` + `patch-only` 양쪽 모드 필수 포함, SREGym의 `e2e_success` 일관성,
   Terminal-Bench의 `trials_per_task >= 5` 및 `timeout_multiplier == 1.0` 규칙을 검증합니다.
