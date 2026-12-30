---
title: 규칙 조회 온톨로지 저장소
translation_of: rule-lookup-ontology-storage.md
translation_source_sha: f38a9f2abcbf9b366d6a5b7ebdfaef0ead06f7a4
translation_revised: 2026-10-30
---

# 규칙 조회 온톨로지 저장소

이 문서는 규칙-결정 조회 온톨로지의 저장소, 관계형 스키마, 부트/리로드 설계를 관리합니다.
계층 조회 파이프라인은
[llm-strategy-ko.md](llm-strategy-ko.md#rule-to-decision-조회-파이프라인)에서 계속 관리합니다.

## 구현 상태

| 영역 | Rust 상태(2026-12-27) |
|------|-----------------------|
| 규칙과 온톨로지의 원본인 카탈로그 파일 | 구현했습니다. Core는 시작할 때 카탈로그를 읽어 저장된 다이제스트와 비교하고 투영 결과를 PostgreSQL에 씁니다([`catalog_sync.rs`](../../../services_rs/core-control-plane/src/catalog_sync.rs)). |
| PostgreSQL의 타입 지정 인스턴스 | 구현했습니다. 관측기가 `ontology_resource`, `ontology_link`, `ontology_finding`을 씁니다. |
| 규칙 평가 | 이 설계의 전달 인덱스 없이 구현했습니다. Core는 활성 규칙의 정책을 OPA로 인벤토리에 묶음 평가합니다. |
| 학습된 액션(L2), 임베딩(L3), T2 결과 캐시(L4) | 테이블만 있습니다. 마이그레이션이 `learned_action`, `ontology_embedding`, `t2_cache`를 만들지만 이를 읽거나 쓰는 Rust 코드는 없습니다. |
| 이전 인덱스를 재생용으로 보존하는 원자적 리로드 | 구현하지 않았습니다. 새 카탈로그는 새 릴리스와 재시작으로 적용됩니다. |

날짜별 이력은
[구현 원장](../../roadmap-implementation/architecture/rule-lookup-ontology-storage.md)에 있습니다.
## 온톨로지 저장 레이아웃

온톨로지는 **새 datastore 추가 안 함**. 모든 아티팩트가 최소 인벤토리가 이미 프로비저닝한 세
기존 표면([deploy-and-onboard-ko.md](../deployment/deploy-and-onboard-ko.md#azure-리소스-인벤토리-최소-세트))
중 하나에 랜딩: **Git** (catalog-as-code), **PostgreSQL + pgvector**, **Key Vault**.

| 아티팩트 | 성격 | 저장 | 경로 / 테이블 |
|---------|------|------|-------------|
| `ObjectType` / `LinkType` / `ActionType` 정의 | 정적, 버전됨, 리뷰됨 | **Git** | `shared/contracts/ontology/*.json`, `rule-catalog/schema/*.json` |
| 온톨로지 전달 필드 있는 `Rule` 인스턴스 | 정적, 버전됨 | **Git** | `rule-catalog/rules/*.yaml` |
| 배정 / Exemption / 재정의 | 정적, 버전됨 | **Git** | `rule-catalog/{assignments,exemptions,overrides}/` |
| 컴파일된 전달 인덱스 (`applies_to`, `triggered_by`) | 부트에서 파생 | **In-memory** | `trust-router`, `t0-deterministic` 사이드카 |
| `Resource` 인스턴스(관찰된 인벤토리) | 런타임에 발견 | **PostgreSQL** | `ontology_resource` |
| `Signal` 인스턴스(원시 이벤트) | 일시 | in-flight는 **Event Hubs Kafka 토픽**; 상관관계 윈도우 상태만 지속 | 큐 + `signal_correlation` |
| `Finding` 인스턴스(규칙 매칭) | 감사, 지속 | **PostgreSQL** | `ontology_finding` + `audit_log` |
| `Link` 인스턴스(신호→Resource, 발견 사항→발견 사항, Resource→Resource `contains` / `attached_to` / `depends_on`, ...) | 런타임 + 감사 | **PostgreSQL** | `ontology_link` |
| 학습된 액션 (L2) | 지속, 카탈로그-버전 범위 | **PostgreSQL** | `learned_action` |
| 임베딩 (L3) | 지속, HNSW-인덱스 | **PostgreSQL + pgvector** | `ontology_embedding` |
| T2 결과 캐시 (L4) | TTL-bounded | **PostgreSQL** | `t2_cache` (파티션 by `catalog_version`) |
| 감사 체인 | 추가 전용, hash-chained | **PostgreSQL** | `audit_log` |
| `resolved-models.json` | 런타임 구성 | **Key Vault** | ([모델 프로비저닝 and 수명 주기](llm-strategy-ko.md#모델-프로비저닝과-라이프사이클) 참조) |

**단일-저장소 기본 (MUST)**

PostgreSQL Flexible + pgvector는 하나의 저장소, 하나의 백업 경로, 하나의 운영 표면. 전용 그래프
데이터베이스(Neo4j / AGE) 는 **프로비저닝 안 됨** - 우리가 필요한 런타임 탐색
(`Signal → Rule` via `triggered_by ∩ applies_to`) 은 B-tree + GIN 인덱스로 커버되는 두 인덱스
교집합. 측정이 같은 시나리오 세트에서 multi-hop causal 쿼리가 관계형 지연 예산 초과함을 보일 때만
단계 4에서 재평가.

**스키마 스케치** (설명용): 권위 있는 현재 형태는 [`migrations/`](../../../migrations) 아래의 SQL 파일
순서입니다. 이 스케치는 소유권과 조회 모델을 설명하며, 운영자는
정확한 열, 제약 및 타입을 migration에서 확인하는 것이 좋습니다.

```sql
CREATE TABLE ontology_object_type (
  name               text PRIMARY KEY,
  version            text NOT NULL,
  key_field          text NOT NULL,
  properties         jsonb NOT NULL,
  description        text,
  created_at         timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ontology_link_type (
  name               text PRIMARY KEY,
  version            text NOT NULL,
  from_type          text NOT NULL REFERENCES ontology_object_type(name),
  to_type            text NOT NULL REFERENCES ontology_object_type(name),
  cardinality        text NOT NULL,
  description        text,
  created_at         timestamptz NOT NULL DEFAULT now(),
  is_transitive      boolean NOT NULL DEFAULT false,
  is_causal          boolean NOT NULL DEFAULT false,
  temporal_order     boolean NOT NULL DEFAULT false,
  order_by_property  text
);

CREATE TABLE ontology_resource (
  id                 text PRIMARY KEY,
  object_type        text NOT NULL REFERENCES ontology_object_type(name),
  properties         jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now(),
  revision           bigint NOT NULL DEFAULT 1,
  type_version       text,
  catalog_digest     text
);
CREATE INDEX idx_ontology_resource_object_type ON ontology_resource(object_type);

CREATE TABLE ontology_finding (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  rule_id            text NOT NULL,
  resource_ref       text NOT NULL REFERENCES ontology_resource(id),
  severity           text NOT NULL,
  state              text NOT NULL,
  details            jsonb NOT NULL DEFAULT '{}'::jsonb,
  detected_at        timestamptz NOT NULL,
  resolved_at        timestamptz
);
CREATE INDEX idx_ontology_finding_rule_id ON ontology_finding(rule_id);
CREATE INDEX idx_ontology_finding_resource_ref ON ontology_finding(resource_ref);
CREATE INDEX idx_ontology_finding_state ON ontology_finding(state);

CREATE TABLE ontology_link (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  link_type          text NOT NULL REFERENCES ontology_link_type(name),
  from_id            text NOT NULL,
  to_id              text NOT NULL,
  properties         jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at         timestamptz NOT NULL DEFAULT now(),
  type_version       text,
  catalog_digest     text
);
CREATE INDEX idx_ontology_link_from ON ontology_link(from_id);
CREATE INDEX idx_ontology_link_to ON ontology_link(to_id);

CREATE TABLE learned_action (             -- L2
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  rule_id            text NOT NULL,
  action_signature   text NOT NULL UNIQUE,
  action_payload     jsonb NOT NULL,
  success_count      integer NOT NULL DEFAULT 0,
  rollback_count     integer NOT NULL DEFAULT 0,
  last_used_at       timestamptz,
  created_at         timestamptz NOT NULL DEFAULT now(),
  catalog_version    text NOT NULL DEFAULT 'legacy',
  UNIQUE (catalog_version, action_signature)
);
CREATE INDEX idx_learned_action_rule_id ON learned_action(rule_id);
CREATE INDEX idx_learned_action_rule_catalog ON learned_action(rule_id, catalog_version);

CREATE TABLE ontology_embedding (         -- L3
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  resource_ref      text NOT NULL REFERENCES ontology_resource(id) ON DELETE CASCADE,
  model             text NOT NULL,
  embedding         vector(1536) NOT NULL,
  created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX idx_ontology_embedding_resource_ref ON ontology_embedding(resource_ref);
CREATE INDEX idx_ontology_embedding_hnsw
  ON ontology_embedding USING hnsw (embedding vector_cosine_ops);

CREATE TABLE t2_cache (                   -- L4
  id                uuid NOT NULL DEFAULT gen_random_uuid(),
  catalog_version   text NOT NULL,
  input_hash        text NOT NULL,
  output            jsonb NOT NULL,
  model             text NOT NULL,
  created_at        timestamptz NOT NULL DEFAULT now(),
  expires_at        timestamptz NOT NULL,
  PRIMARY KEY (catalog_version, id),
  UNIQUE (catalog_version, input_hash)
) PARTITION BY LIST (catalog_version);
CREATE INDEX idx_t2_cache_lookup
  ON t2_cache(catalog_version, input_hash, expires_at DESC, created_at DESC);
CREATE INDEX idx_t2_cache_expiry_cleanup
  ON t2_cache(expires_at, catalog_version, id);
```

### 캐시 용량과 유지관리

수명주기 관리 경로가 카탈로그별 파티션을 관리합니다.
분리된 `t2_cache_legacy_default`는 쓰기용 기본 파티션이 아니라 롤백 자료로 유지합니다.
각 `(catalog_version, input_hash)`에는 결과를 최대 하나만 저장합니다.
동시 쓰기에서도 중복 결과를 누적하지 않고 만료 시각과 생성 시각에 따른 기존 조회
우선순위를 유지합니다.

회전 작업은 활성 카탈로그와 등록된 롤백 카탈로그를 포함해 만료 행을 최대 1,000개 정리합니다.
카탈로그 연결과 불변 전환 증적은 삭제하지 않습니다.
전체 제한 시간 15초 안에서 이전 파티션을 최대 32개 검토합니다.
행 정리의 기준 시점은 데이터베이스의 현재 시각을 넘지 않으며 잠긴 행은 건너뜁니다.
일반적인 DELETE 권한 대신 Core 전용 유지관리 함수를 사용합니다.
정리 건수와 기준 시점을 회전 증적에 함께 기록하므로 같은 증적을 재생해도 정리를
다시 실행하지 않습니다.

첫 카탈로그의 권위 있는 연결이 `None`일 때만 CLI의 `--rollback`을 생략합니다.
롤백 카탈로그가 있으면 연결을 임의로 만들거나 무시하지 않고 생략을 차단합니다.

마이그레이션은 중복 행을 최대 10,000개까지 원자적으로 정리합니다.
누적량이 더 많으면 유지관리가 필요하다는 오류와 함께 실패합니다.
분리된 레거시 데이터를 폐기하거나 롤백 보존 기간을 임의로 정하지 않습니다.
배포별 보존 정책이나 레거시 폐기를 결정하기 전에
[데이터베이스 저장 공간 진단](../../runbooks/database-storage-efficiency-ko.md)을 확인하세요.

스키마 노트:

- `ontology_resource.properties` 는 **민감정보가 제거된** 저장; 원시 페이로드는
  [security-and-identity-ko.md § 데이터 Protection](security-and-identity-ko.md#데이터-보호) 과
  같은 아이덴티티와 프라이버시 규칙 하 `audit_log` 에 포인터로 존재.
- `t2_cache` 는 `catalog_version` 으로 파티션되고 `expires_at` 은 TTL 읽기 가드입니다.
  카탈로그 실제 적용 전환은 리더가 사용하는 버전을 변경하므로 이전 항목을 재사용하지 않습니다.
  `learned_action` 행은 보존되며 replay 및 감사 이력을 위해 카탈로그 버전과 함께 선택됩니다.
- UUID 기본 키는 PostgreSQL이 생성합니다. `action_signature`은 `catalog_version` 내에서
  유일하며 `input_hash` 및 카탈로그 digest가 idempotent 쓰기와 replay에 사용하는 안정적인
  상관관계 키를 제공합니다.
- bounded digest tombstone 집합은 용량이 소진되면 승인된 identity를 잊는 대신 새 버전을
  거부합니다.
- 서비스 migration downgrade는 카탈로그 버전에 걸쳐 중복된 `action_signature` 값이 있을 때
  버전 인식 유일성 제거를 거부합니다. 유효한 학습된 액션을 조용히 삭제하지 않도록 먼저
  충돌을 해결해야 합니다.

## 부트와 리로드

![부트와 리로드. 주요 단계는 Git: catalog-as-code, process start, load ObjectType/LinkType/ActionType + Rule YAMLs, compile OPA/Rego, build in-memory dispatch indexes / applies_to, triggered_by inverted lookup, ready, PostgreSQL: instance state, Key Vault: resolved-models.json입니다.](../../diagrams/generated/fdai-roadmap-architecture-rule-lookup-ontology-storage-01.ko.svg)

- **정적 아티팩트 진실 원본은 Git; 인스턴스 상태 진실 원본은 PostgreSQL.** 두 레이어는 절대
  겹치지 않음.
- 카탈로그 PR 머지 -> `catalog_version` bump -> 후보 전달 인덱스를 게시 전에 컴파일합니다.
  현재 및 N-1 인덱스는 replay에 사용할 수 있고 컴파일 실패 시 이전 현재 인덱스를 그대로 둡니다.
  새 L2 리더는 `catalog_version`으로 범위를 지정하고 L4 리더는 `expires_at > now()`도 요구하므로
  실제 적용 전환 후 오래된 항목을 재사용하지 않습니다.
