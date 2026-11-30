---
translation_of: database-storage-efficiency.md
translation_source_sha: 800ccb3fa49a43762570cf6dfd3b8d2a730195d3
translation_revised: 2026-11-30
---
# 데이터베이스 저장 공간 증가 진단

> **Pure-Rust 워크스페이스 안내:** [ADR-0005](../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover-ko.md)에 따라 활성 FDAI 서비스와 검증은 Pure-Rust Cargo 워크스페이스(`make check`, `cargo test --workspace`, `cargo run -p fdai-xtask -- verify`)에서 실행합니다. 아래의 기존 `uv run` / `pytest` 보조 명령은 `_archive/python/`에 보관된 전환 이전 스크립트를 참조합니다.

PostgreSQL 집계 지표를 사용해 보존해야 할 근거와 불필요한 저장·조회 비용을 구분합니다.
테이블 개수만으로 저장 공간 낭비를 판단하지 않습니다.

> 범위: 이 문서의 명령은 포트 5432의 루프백 개발 데이터베이스만 허용합니다.
> 데이터베이스 테스트는 포트 5433의 별도 검증 클러스터를 사용합니다.
> 이 문서는 운영 데이터 삭제, 원격 데이터베이스 접근, 감사 기록과 인벤토리 근거 삭제를 승인하지 않습니다.

## 이 문서에서 다루는 내용

저장 공간을 점검하고 승인된 임시 상태 보존 정책을 적용한 뒤 변경을 검증합니다.
논리적 삭제와 실제 디스크 공간 회수를 구분하고 관측 시각, principal 격리,
롤백 데이터, 배포별 보존 정책을 유지합니다.

## 저장 구조를 변경하기 전에 측정

기존 로컬 환경이 구성된 상태에서 다음 명령을 실행합니다.

```bash
uv run python scripts/deployment/local/report-database-growth.py --json --details --no-sample
```

보고서는 힙, 인덱스, PostgreSQL의 큰 값 외부 저장 방식인 TOAST를 구분합니다.
유효 행과 삭제된 행의 수는 추정치입니다. 인덱스 조회 횟수는 보고된 통계 초기화 시점
이후의 값입니다. 조회 횟수가 0이라는 이유만으로 고유 인덱스, 기본 키 인덱스,
그 밖의 필수 인덱스를 삭제하면 안 됩니다.

`--no-sample`을 생략하면 다음 증가량 비교에 사용할 관계별 용량 집계가 저장됩니다.
데이터베이스나 관계의 식별자가 바뀌면 새 기준으로 측정을 시작합니다.
표본에는 메타데이터만 저장하며 행의 본문이나 연결 값은 저장하지 않습니다.
관계별 증가량은 시간당 바이트로 표시합니다.

`--details`는 바이너리 본문, 만료된 캐시 행, 분리된 레거시 캐시 행, 기록된 보존 정책을
제한 시간 안에 집계합니다. 파티션 부모의 자체 용량은 전체 파티션 용량의 합이 아닙니다.
실제 용량은 말단 관계별 내역으로 확인하세요.
없는 테이블은 `not_installed`로 보고합니다. 읽기 권한이 부족하면 이를 명시하고
`details_complete`를 false로 설정하며 종료 코드 2를 반환합니다.
측정하지 못한 값을 0으로 표시하거나 보고서가 스스로 데이터베이스 권한을 추가하지 않습니다.

상세 보고서는 상태도 저장소가 소유한 고정 계열로 분류합니다. Heimdall의 사건·준비성·게시,
Saga 복구, 기본 평가 결과·완료 기록, 컨트롤 루프 계측, 인벤토리, 온톨로지, Operator 변환
결과를 구분합니다. 알려지지 않은 키는 `other`로만 표시합니다. 저장된 값의 바이트와
가장 큰 값만 보고하며 키·식별자·본문은 노출하지 않습니다. 이 값은 힙·인덱스·TOAST
부가 공간을 제외하며 회수 가능한 디스크 용량의 추정치도 아닙니다.

데이터베이스의 입력·갱신·삭제 횟수는 통계 초기화 이후 누적값이며 계열별 WAL 귀속량이
아닙니다. `track_io_timing`이 비활성화돼 있으면 I/O 시간이 0일 수 있으므로 이를 무료
I/O로 해석하지 않고 전제 조건을 표시합니다. 비교마다 런타임 준비성과 DB 식별자를
기록하세요. 프로세스 중지나 DB 재생성은 정상 부하의 추세 비교를 무효화합니다.

## 행 수와 바이트로 임시 상태 제한

기존 접두사별 최신 N개 구간은 최소 보존 세대를 유지합니다.
값의 저장 용량과 제안할 바이트 예산을 미리 확인합니다.

```bash
uv run python scripts/deployment/local/compact-local-database.py --max-prefix-bytes 67108864
```

예시 예산은 지원되는 접두사마다 64 MiB이며 제품 기본값이 아닙니다.
값의 저장 바이트는 저장된 JSONB 값만 측정합니다. 힙, 인덱스, TOAST 페이지 부가 공간,
빈 공간은 포함하지 않습니다. 총 디스크 용량은 물리적 용량 보고서로 확인하세요.

필수 최신 N개 구간이 예산을 초과하면 명령은 `blocked`를 보고하고 종료 코드 2를 반환하며
삭제하지 않습니다. 예산에 맞추려고 필수 보존 구간을 줄이지 않습니다.
로컬 유지관리를 명시적으로 승인한 후 `--apply`를 추가하면 지원되는 임시 상태 접두사만
정리합니다. 정리는 범위가 제한된 트랜잭션으로 나누어 실행하며 동시 쓰기 이후의
남은 행과 바이트 예산을 다시 확인합니다. 바이트 예산을 선택하지 않아도 남은 정리 대상
행을 명시적으로 보고합니다. 나중 배치가 실패해도 앞선 안전한 배치는 커밋된 상태일 수
있습니다. 실패 원인을 검토한 뒤에만 다시 실행하세요.

## 암묵적인 테이블 재작성 없이 vacuum 실행

`--apply --vacuum`은 일반 `VACUUM (ANALYZE)`을 실행합니다.
삭제된 공간을 재사용할 수 있게 하지만 파일 시스템의 할당 용량 감소를 보장하지는 않습니다.
스키마 마이그레이션에서 변경이 잦은 `state_kv`의 autovacuum과 TOAST 기준을 설정하므로
튜닝을 위해 수동 재작성을 실행할 필요가 없습니다.

`--apply --vacuum-full`은 테이블 재작성을 명시적으로 요청합니다.
유지관리 시간, 추가 임시 디스크 공간, 배타적 테이블 잠금이 필요합니다.
두 방식 모두 연결, 문장 실행, 잠금 대기 제한 시간을 유지합니다.

## 체크포인트 쓰기 증폭 진단

고정 상태 계열 `heimdall_buckets`, `saga_audit_checkpoint`,
`saga_verdict_aggregate`는 복구 비용을 원장 이력과 구분합니다. 최신 값이 작아도
큰 체크포인트의 반복 재쓰기나 누적된 미회수 행이 없다고 단정하지 않습니다.
Heimdall은 고정 참조 버킷 64개를 사용하고 큰 리프는 16진 분기 하위 페이지로 나눕니다
(`bucket_node_format=radix16-v1`). 리프, 분기, 큰 값의 조각 쓰기를 JSON 5,000바이트
미만으로 제한하며, 쓰기 크기가 줄어도 행 수와 쓰기 횟수는 늘 수 있습니다.
페이지 노드로 전환하기 전에 이전 쓰기 프로세스를 중지하세요. 새 판독기는 페이지 없는
v2 버킷을 읽지만 이전 판독기는 페이지 노드를 지원하지 않습니다. 코드만 되돌리지 말고
검토된 호환 체크포인트 복원을 사용하세요. PostgreSQL의 Saga는 작은 버전 3 헤드와
인덱스를 사용하는 원장 조상 복구를 사용합니다. 원장 기록은 그대로 유지하며
재시작은 마지막 항목 하나가 아닌 기존과 같은 최대 512개 항목의 조회 범위를 복원합니다.
자동 생성된 감사 헤더 열은 기록별 메타데이터 공간을 추가로 사용합니다. 전체 감사
용량을 비교할 때 이 열과 인덱스를 포함하세요. 작은 체크포인트만으로 전체 비용을
측정하지 않습니다. 헤더/인덱스가 준비되지 않은 스키마는 버전 2를 계속 씁니다.
헤더를 사용하면 복구 시 과거 원문을 읽지 않으며 기존 512 KiB 메타데이터 구간 예산을
유지합니다.

작은 헤드로 전환하기 전에 이전 쓰기 프로세스를 모두 중지하세요. 이전 판독기는
버전 3 체크포인트를 읽을 수 없습니다. 코드만 되돌려서는 충분하지 않습니다.
쓰기 프로세스를 중지한 상태에서 별도로 검토된 호환 체크포인트 복원을 사용하세요.
복구나 용량 검사를 통과하려고 원장 기록을 삭제하지 않습니다.

실제 Core 역할을 쓰는 체크포인트 PostgreSQL 테스트는 5433 포트의 분리된 검증 DB에
서비스 마이그레이션 다섯 개가 모두 적용돼야 합니다. 준비 후에만
`FDAI_SERVICE_MIGRATIONS_READY=1`을 지정하세요. 이 플래그가 마이그레이션을
실행하지는 않습니다. CI는 레거시 스키마 단계가 아닌 서비스 소유 DB 단계에서
두 테스트 파일을 명시적으로 실행합니다.

## 대체된 Heimdall 체크포인트 행 회수

Heimdall 감지 체크포인트는 쓰기 시 복사 방식입니다. 변경된 노드, manifest, episode마다
새 `state_kv` 행이 만들어지고 루트는 최신 행만 가리킵니다. 상세 보고서의 고정 계열
`heimdall_versions`, `heimdall_manifests`, `heimdall_episodes`는 대체된 복구 상태가 얼마나
쌓였는지 보여 줍니다. 보고서는 행 수와 항목 바이트 기준으로 가장 큰 `audit_families`도 함께
나열하므로 반복 이벤트를 체크포인트 상태와 나란히 볼 수 있습니다.

실행 중인 Heimdall은 유지관리 틱에서 범위가 제한된 배치로 이 행을 회수합니다. 인정된 버전
체크포인트가 도달할 수 없고, 한 시간 동안 쓰이지 않았으며, 저장소의 루트가 메모리의 루트와
같고, 체크포인트 기록기가 유휴 상태일 때만 행을 삭제합니다. 레거시 레이아웃, 검증할 수 없는
루트, 나이 기준 키 읽기를 지원하지 않는 저장소는 회수하지 않습니다.

유지관리 틱을 기다리지 않고 기존 적체를 정리하려면 서비스 밖에서 같은 규칙을 미리 보고
적용하세요. 미리 보기는 접두사별 회수 가능한 행 수와 값 바이트를 보고합니다.

```bash
uv run python scripts/deployment/local/compact-local-database.py
uv run python scripts/deployment/local/compact-local-database.py --apply --vacuum
```

명령은 복구와 똑같이 저장된 루트에서 출발해 도달 가능한 행을 확인합니다. 루트, manifest,
참조된 노드 중 하나라도 읽을 수 없으면 `unverifiable`을 보고하고 아무것도 삭제하지 않습니다.
일반 vacuum은 공간을 재사용할 수 있게 하며, `--vacuum-full`은 위에서 설명한 유지관리 시간에만
사용하세요. 이 정리는 원장 감사 행을 건드리지 않습니다.

## 반복되는 인벤토리 관측 제한

승격된 인벤토리 generation은 모두 완전한 관측이며, 이전에는 Resource에 아무 변화가 없어도
Resource마다 새 `inventory.resource_observed` 이벤트가 만들어졌습니다. 이벤트마다 감사 행과
Heimdall 체크포인트 행이 여러 개 쌓였습니다. 이제 Inventory Job은 유형, 공급자 참조,
속성 digest, 속성 신선도 메타데이터가 직전 완전 전달 generation과 같은 Resource를 보내지
않습니다. 수집 시각만 바뀐 경우는 변경으로 보지 않습니다.

직전 generation이 완전히 전달되지 않았거나, 기록된 전체 전달이 없거나, 간격이 지나면
모든 Resource를 다시 보내는 전체 전달을 여전히 수행합니다.
`FDAI_INVENTORY_CONFIGURATION_FULL_REDELIVERY_SECONDS`를 0 이상 604800 이하의 정수(초)로
설정하세요. 기본값은 21600(6시간)이며 `0`이면 생략하지 않고 모든 generation이 모든
Resource를 보냅니다. 이벤트 식별자, 형태, 관찰 모드(`shadow-mode`) 권한은 바뀌지 않고, 변경된 Resource의
규칙 평가도 그대로이며, Forseti 기준선 평가는 여전히 완전한 generation을 다룹니다.

또한 Huginn이 자신의 generation 범위 키로만 상관시킨 전체 정합성 관측은 Heimdall이 더 이상
추적하지 않습니다. 이런 episode는 두 번째 이벤트를 모을 수 없기 때문입니다. 명시적으로
공유하는 상관 식별자가 있는 관측은 계속 추적합니다.

## 인벤토리 공유 저장소의 런타임 전환 조율

기존 런타임 스키마에 서비스 마이그레이션 코디네이터(`migrations/services/migrate.py`)로 세 가지 저장 효율
마이그레이션(`migrations/services/branches/core-control-plane/versions/20261030_core_cache_storage_efficiency.py`,
`20261030_core_inventory_storage_efficiency.py`, `20261030_core_state_storage_efficiency.py`)을
적용하기 전에 모든 `fdai-core-service` 및 `fdai-inventory-job` 판독기·기록기를 중지해 전환 중 활성
스냅샷이나 관측 기록기가 테이블 잠금을 보유하지 않게 합니다. 대상 스키마에 현재 세션 외의 잠금이
없는지 확인한 뒤 코디네이터를 통해 마이그레이션을 적용하고, 정확한 서비스 헤드와 가역적인
`downgrade`/`upgrade` 호환성을 검증한 뒤 기록기를 재개합니다.

기존 행 변환(`inventory_snapshot_resource_row` 대비 중복 제거된
`inventory_snapshot_properties` 본문과 보존된 추가 전용
`inventory_observation_snapshot_member_legacy` 행)은 전환 이후 변경 없는 세대 간 중복 제거
(`inventory_observation_snapshot_set`, `inventory_observation_snapshot_page`,
`inventory_observation_snapshot_binding`)와 분리해 측정합니다. `SET LOCAL ROLE fdai_core`
아래에서 최소 권한 고아 본문 정리(`has_table_privilege(..., 'inventory_snapshot_properties',
'UPDATE') = false`)를 검증하고, 바이너리 본문 및 레거시 캐시 테이블(`conversation_image`,
`trusted_artifact`, `t2_cache`, `t2_cache_legacy_default`)을 측정하며, 보관된 행을 정리하기 전에
해시 체인 `audit_log` 보관, 활성 인시던트 보존 홀드 제외, 복원 검증을 확인합니다. 포트 5433의 분리된
검증 클러스터에서 이 불변식을 리허설하려면 다음을 실행하세요(검증 전용이며 런타임 배포를 승인하지 않음).

```bash
.venv/bin/python scripts/automation/with-local-test-database.py \
  .venv/bin/python scripts/deployment/local/rehearse_inventory_shared_storage_cutover.py
```

## 수신 dedup을 작게 유지하고 오래된 감사 행을 보관

Huginn 수신 dedup shard는 완료된 키를 모두 보관해서 수신 이벤트마다 약 225 KB의 shard 행을
여러 번 다시 썼습니다. 이제 shard에는 처리 중인 claim만 남기고, terminal receipt가 완료 키의
차단 표식이 되며 완료 수백 건마다 정리합니다. 이전 레이아웃으로 쓰인 shard는 처음 접근할 때
한 번 정리합니다. 완료된 항목이 shard를 떠나기 전에 terminal receipt를 먼저 받으므로 중복
차단 범위는 좁아지지 않습니다. receipt 구간은 dedup 구간의 4배라 대체되는 shard 구간보다 넓습니다.

완료 처리는 먼저 요청 식별자, 처리 소유권, 필수 게시 경로를 검증한 뒤 리비전이 일치할 때만
compare-and-swap으로 shard의 완료 항목을 저장합니다. 이 저장이 확인된 후에만 완료 증적을
생성합니다. 증적 쓰기가 중단되면 완료 항목에서 복구하며, 검증 실패나 경합으로 완료하지
못한 요청에는 성공 차단 표식을 만들지 않습니다.

로컬 실행기는 reconciliation 서비스에 `FDAI_INVENTORY_CHANGE_MIN_INTERVAL_SECONDS`를
`1800`으로 설정합니다. 전체 스캔마다 generation을 쓰고 변경된 Resource를 다시 평가하기
때문입니다. 환경변수로 재정의할 수 있으며 배포 기본값은 `120`입니다. 로컬 Postgres
컨테이너는 `wal_compression=zstd`, `max_wal_size=512MB`, 256 MB `/dev/shm`을 사용하므로 병렬
`VACUUM`도 실행할 수 있습니다.

`compact-local-database.py`는 해결된 `hil_park:` 행 중 최신 500개와 `measurement:control-loop:` 행
중 최신 1,000개도 유지합니다. 브로커가 이미 가진 기록을 다시 게시할 수 있으므로
`analyzer-publication:` 같은 게시 차단 행은 절대 목록에 넣지 않습니다.

오래된 감사 행을 검증된 zstd segment로 내보내고 선택적으로 고정된 앞부분을 `audit_log`에서 정리하려면
저장소 루트에서 다음을 실행하세요.

```bash
uv run python scripts/deployment/local/archive-audit-segments.py --older-than-days 2
uv run python scripts/deployment/local/archive-audit-segments.py --older-than-days 2 --prune
```

각 segment는 `audit_log` 행의 연속 구간을 Zstandard로 압축한 JSON 줄이며 저장된 JSON보다 약 7배
작습니다. 스크립트는 쓰기 전후에 해시 체인을 다시 계산하고, 각 segment를
`.fdai/audit-archive/<generation>/manifest.jsonl`의 이전 segment에 연결하며, 최신 512행과 기준
시각보다 최근 행은 유지합니다. `--prune`을 주면 최신 512행 핫 구간, 512행 Saga compact 체크포인트
구간, 정식 incident 행보다 앞에 있는 검증된 segment를 감사 추가 잠금 아래에서 `state_kv`
(`audit-archive:anchor`)에 원자적으로 기록하고 `audit_log`에서 삭제합니다.
`PostgresStateStore.verify_chain`은 이 앵커를 검증하고 남은 뒷부분을 이어서 확인하므로 데이터베이스를
재생성하지 않아도 됩니다.

데이터베이스마다 감사 체인과 순번이 따로 있으므로 보관본은 `.fdai/audit-archive/` 아래에 체인별
디렉터리를 하나씩 둡니다. 디렉터리 이름은 체인의 첫 행을 해시한 값입니다. 이 구조 이전의 보관본은
다음 실행 때 자신의 디렉터리로 옮겨집니다. 데이터베이스 없이 보관본이 온전한지 확인하려면
`archive-audit-segments.py --verify`를 실행하세요. 모든 segment의 digest, 행 범위, 해시 체인을
manifest와 다시 대조하고 손상이 있으면 0이 아닌 코드로 종료합니다.

`prepare-console-state.sh --recreate`는 데이터베이스를 삭제하기 전에
`archive-audit-segments.py --final`과 `--verify`를 실행합니다. `--final`은 최신 512행을 포함한 모든
행을 보관하고 테이블 끝까지 닿지 않으면 실패합니다. 둘 중 하나라도 실패하면 재생성을 거부하고
아무것도 삭제하지 않습니다.

## 수명주기 기반 감사 보존과 기록 집계 기준

데이터베이스 보존은 임의의 바이트 크기 상한이 아니라 세대 수, 도달성, 완료 상태, 검증된 보관 앵커로
관리합니다. 루프백 데이터베이스에서 감사 행은 시간당 약 2,000~4,000건(인덱스 포함 행당 약 1.8 KB)
들어옵니다. 로컬 analyzer는 60초 대신 300초마다 실행해(`FDAI_ANALYZER_INTERVAL_SECONDS`) 시간당
감사 약 840행을 줄이고, `archive-audit-segments.py --prune`이 핫 구간, Saga 복구 구간, incident
행을 보존하면서 검증된 오래된 segment를 `audit_log` 밖으로 순환시킵니다.

- **앵커 검증 기반 앞부분 정리(`--prune`).** `verify_chain`과 이를 호출하는 준비 상태, 카오스,
  카탈로그 검토, 의미 갱신 검사는 `state_kv`의 검증된 `audit-archive:anchor` 영수증을 받아들이고
  그 앵커 해시에서 남은 뒷부분을 순회합니다.
- **`abstain`, `risk_gate`, RCA, Saga 수신 기록은 집계하지 않음.** 각각이 개별 판단 기록이므로
  개수로 바꾸면 재생 가능성이 약해집니다. 전체 기록은 zstd 보관본에 유지하고 검증된 오래된
  segment만 정리합니다.

`report-database-growth.py`는 바이트 크기가 아니라 수명주기 누수(활성 행을 넘는 dead tuple 적체,
50,000행을 넘는 미정리 `audit_log` 행, 만료된 `t2_cache` 행, 도달 불가 `heimdall_versions` 적체)를
기준으로 경고합니다. `audit_log_entry_correlation_idx`와 `idx_audit_log_correlation_id`는 첫 번째를
서명된 서비스 마이그레이션이 소유하고 복구 쿼리가 둘 중 하나를 쓸 수 있으므로 유지합니다.

## 삭제 가능한 개발 데이터베이스의 명시적 재생성

일반 준비 작업과 `--check`는 바이트 크기와 관계없이 기존 데이터베이스를 보존합니다.
백업과 이력 보존 요건을 검토하고 로컬 쓰기 프로세스를 모두 중지한 뒤 데이터 손실을
명시적으로 승인했다면 다음 명령을 사용합니다.

```bash
bash scripts/deployment/local/prepare-console-state.sh --recreate
```

이 모드는 모든 감사 행을 보관·검증한 뒤 선택된 루프백 `fdai` 런타임 DB를 재생성합니다.
활성 연결 차단, 짝을 이루는 브로커 초기화 표시, 범위가 제한된 비공개 등록 정보 보존,
다섯 서비스 마이그레이션 경로를 유지합니다. 크기나 연결 수를 확인할 수 없으면
재생성을 차단합니다. 연결을 강제로 종료하거나 다른 DB를 선택하거나 ID를 변경하거나
관련 없는 Docker 데이터를 삭제하지 않습니다. 테스트는 이 DB가 아닌 포트 5433의
분리된 검증 클러스터를 사용합니다.

재구성 직후 용량은 효율 개선 벤치마크가 아닙니다. 최초 스키마, 최초의 완전한
인벤토리, 동일한 정상 부하를 구분해 측정합니다. 빈 세대에서 일반 관리 스택을
시작하기 전에 권위 있는 최초 인벤토리 준비를 완료합니다.

## 조회 최적화에서 기존 계약 유지

- 상태 페이지는 키를 먼저 선택하고 정렬한 뒤 JSON 본문을 읽습니다. 총건수와 페이지 행은
  하나의 SQL 스냅샷에서 얻습니다. 기존 오프셋 API와 정확한 총건수를 유지합니다.
- 대화 목록은 작은 키·시각 기록만 집계한 뒤 선택된 행에서 첫 질문과 마지막 턴을 읽습니다.
  같은 시각에는 키 순서로 일관되게 선택합니다. principal 범위, 기존 대화 기록의 우선순위,
  커서 동작은 바뀌지 않습니다.
- 같은 상태 값을 다시 써도 기존 TOAST 값을 재사용하면서 최근 갱신 시각을 바꿉니다.
  이 시각 갱신을 없애면 보존 의미가 바뀝니다. 회귀 테스트는 `1`과 `1.0` 같은
  숫자 표현의 차이도 유지합니다.

## 배포 환경의 근거가 필요한 결정

저장 구조 비평의 항목별 처리 방향은 다음과 같습니다.
로컬 구현은 운영 데이터 이행 완료나 실행 중인 데이터베이스의 용량 감소를 뜻하지 않습니다.

| # | 점검 항목 | 처리 방향 |
|---|-----------|-----------|
| 1 | 세대별 멤버십 반복 저장 | 불변 멤버·최신성 페이지를 공유하고 재생 참조 체인 없이 세대별 바인딩을 정확히 보존합니다. |
| 2 | 스냅샷 속성 반복 저장 | 준비 단계의 불변 본문을 공유하고 행별 관측 메타데이터를 보존하며 참조가 없는 준비 단계 본문만 정리합니다. |
| 3 | 무기한 기본 보존 | 배포별 승인 정책과 기존 아카이브·복구 인증이 제공될 때까지 `retain`을 유지합니다. |
| 4 | 보호된 캐시 카탈로그의 만료 행 | 활성·롤백 카탈로그 바인딩과 불변 증적을 유지하면서 범위가 제한된 만료 정리를 수행합니다. |
| 5 | 유효 캐시 키의 중복 행 | 정확한 키의 유일성을 보장하고 기존 조회의 만료·생성 시각 우선순위를 유지합니다. |
| 6 | 같은 상태 값의 재쓰기 | 무조건 쓰기를 생략하자는 제안은 철회합니다. 기존 TOAST 재사용, 갱신 시각, 숫자 표현 계약을 유지해야 합니다. |
| 7 | 행 수만 사용하는 용량 제한 | 필수 최신 N개 구간을 줄이지 않고 바이트 예산을 미리 확인하거나 초과 시 작업을 차단합니다. |
| 8 | 범용 JSON 검색 | 자주 사용하는 대화 조회에 principal·세션 선택 인덱스를 추가합니다. 임의 JSON 필드는 실측에 따른 조회별 설계가 여전히 필요합니다. |
| 9 | 정확한 총건수를 제공하는 오프셋 페이지 | 본문을 읽기 전에 키를 정렬하고 한 스냅샷에서 총건수와 페이지를 얻습니다. 기존 오프셋 API를 암묵적으로 커서로 바꾸지 않습니다. |
| 10 | 전체 발화 집계 | 발화 배열을 만들지 않고 작은 키·시각 기록에서 첫 행과 마지막 행을 선택합니다. |
| 11 | 한도가 없는 보존 삭제 | 전체 제한 시간 안에서 트랜잭션당 1,000개씩 정리하고 동시에 다시 쓴 행 버전을 보호합니다. |
| 12 | 분리된 레거시 캐시 | 보존된 데이터를 측정합니다. 폐기에는 승인된 명시적 롤백 보존 기간과 복구 근거가 여전히 필요합니다. |
| 13 | PostgreSQL 안의 바이너리 본문 | 본문 바이트를 측정합니다. 외부 이전에는 저장소 선택, 실측한 이점, 무결성·권한의 동등성, 롤백이 여전히 필요합니다. |
| 14 | 수동 작업에 의존하는 vacuum 튜닝 | 마이그레이션에서 상태·TOAST vacuum을 설정하고 일반 vacuum과 명시적 전체 재작성을 구분합니다. |
| 15 | 원인을 구분하지 않는 증가량 보고 | 힙·인덱스·TOAST, 삭제된 행의 추정 수, 관계별 증가량, 인덱스 사용량과 측정할 수 없는 상세 항목을 명시적으로 보고합니다. |

| 결정 | 적용 전에 필요한 근거 |
|------|------------------------|
| 유한한 인벤토리 보존 기간 | 정확한 데이터 종류, 목적, hot/warm/archive 기간, 보존 의무, 검증된 복구 범위, 기존 non-shadow 인증이 필요합니다. 저장소의 `retain` 기본값은 유지합니다. |
| 분리된 레거시 캐시 폐기 | 남아 있는 데이터의 실측, 승인된 롤백 보존 기간, 정확한 유지관리 범위, 복구 테스트가 필요합니다. 업그레이드를 삭제 승인으로 해석하지 않습니다. |
| 바이너리 본문을 PostgreSQL 외부로 이동 | 본문·백업·복제 비용의 실측, 독립적으로 선택한 저장 백엔드, 권한·만료 처리의 동등성, 본문·서명 검증, 원자적 조회, 롤백 테스트가 필요합니다. |

이 항목들은 데이터 이행이 완료된 상태가 아닙니다.
비용을 보고하는 것은 안전하지만 보존 기간을 임의로 정하거나, 불변성 보호를 해제하거나,
Blob 계정을 대신 선택하는 방식은 지원하지 않습니다.

## 분리된 데이터베이스에서 검증

```bash
python3 scripts/automation/with-local-test-database.py \
  uv run pytest -q --no-cov tests/integration/services/test_database_storage_efficiency.py
```

집중 검증은 여러 배치의 삭제 한도, 필터와 특수 문자가 있는 접두사, 빈 페이지와 오프셋
페이지의 정확한 총건수, principal 격리, 첫 턴과 마지막 턴의 동일 시각 처리,
대화 커서를 확인합니다. 로컬 검사 통과는 운영 비용 절감이나 배포 완료를 증명하지 않습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 인벤토리 근거와 보존 | [지속적 운영 인스턴스 그래프](../roadmap/architecture/continuous-operational-instance-graph-ko.md) |
| 캐시 저장 책임 | [규칙 조회 온톨로지 저장소](../roadmap/architecture/rule-lookup-ontology-storage-ko.md) |
