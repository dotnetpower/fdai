  /* English for the rebuilt lab screens. One line is "Korean | English". In a pattern "§" stands for a
   * value of the Korean text and $1, $2 put it into the English text. */
  (function () {
    "use strict";
    const TEXT = `
## Shared by all lab screens
실험 | Experiment
측정값 | Measured
추정값 | Estimated
설정값 | Settings
모형 계산값 | Model result
측정한 값 | Measured
추정한 값 | Estimated
재지 않는 값 | Not measured
예시 값 | Examples
모형이 계산한 값 | Calculated by a model
화면별 구분 | On each screen
실험 안내 | About this experiment
운영에 쓰지 않는 실험 화면입니다. | This screen is an experiment. It is not used to run your services.
운영에 쓰지 않는 실험 화면 모음입니다. | These screens are experiments. They are not used to run your services.
점검 항목에 추가 | Add to checklist
열 고르기 | Choose columns
기록 | Records
내용 | Details
이름 | Name
주소 | Address
신호 | Signal
지표 | Metric
번호 | No.
관계 | Relation
경로 | Path
모름 | Unknown
등급 | Severity
없음 | None
기록 있음 | Recorded
기록 저장소 | Record store
집계 기록 | Totals
기록 ID | Record ID
집계 시각 | Counted at
값의 출처 | Source of the values
원래 이름 | Original name
읽은 곳 | Read from
불러오는 중입니다. | Loading.
실험실 점검 | Lab check
실험실 스냅샷 | Lab snapshot
실험실 알림 | Labs
등록됨 ✓ | Added ✓
추가됨 ✓ | Added ✓
저장됨 ✓ | Saved ✓
초기화됨 ✓ | Reset ✓
체크리스트 등록에 실패했습니다. | The checklist item could not be added.
메모장 스냅샷 추가 | Add a snapshot to the notes
운영자 메모장에 스냅샷을 추가했습니다. | The snapshot was added to the notes.
메모장 스냅샷 저장에 실패했습니다. | The snapshot could not be saved to the notes.
보기 저장에 실패했습니다. | The view could not be saved.
JSON 직렬화에 실패했습니다. | The JSON could not be created.
JSON 복사에 실패했습니다. | The JSON could not be copied.
계산 결과 원문 | Full result
확인 실패 | Check failed
기록 저장소에서 새 기록을 읽었습니다. | New records were read from the record store.
운영 API 미연결 | The API is not connected
운영 API 응답 시간 초과 | The API took too long to answer
아직 모은 기록이 없습니다 | No records yet
아직 모은 기록이 없습니다. | No records yet.
기록을 불러오는 데 8초가 넘게 걸려 멈췄습니다 | Loading stopped because it took longer than 8 seconds
값을 모르는 항목은 미측정으로 표시합니다. [다시 시도]를 누르세요. | Unknown values are shown as Not measured. Select Try again.
기록을 받지 못해 미측정으로 표시합니다. | No records arrived, so the values are shown as Not measured.
기록을 다시 불러왔습니다. | The records were loaded again.
불러왔지만 기록이 없습니다. | The answer arrived, but it has no records.
실시간 관측 상태 | Live status
새 관측 변경 감지 · 동기화 | New change found · updated
실시간 관측 연결됨 · 동기화 | Live connection · updated
측정 기준: 수집되지 않은 값은 0으로 표시하지 않음 · 운영 변경 없음 | Values that are not collected are never shown as 0 · No production change
## Overview
운영에 쓰지 않는 실험 화면 7개를 모은 곳입니다. | Seven experiment screens that are not used to run your services.
실험에 쓰는 기록 | Records used by the experiments
실험 화면으로 걸러 보기 | Filter by experiment
실험별 최근 기록 | Latest records by experiment
실험별 최근 기록 목록 | List of the latest records by experiment
아래 건수는 기록 저장소에서 직접 센 값입니다. | The numbers below are counted in the record store.
실험 카드마다 측정값, 모형 계산값, 설정값을 나누어 적었습니다. | Each card says whether its values are measured, calculated by a model or settings.
구독 전체 리소스 | Resources in the whole subscription
실험에 쓰는 리소스 목록 | The resource list that the experiments use
상태 변경 기록 묶음 | State change groups
Azure가 알린 변경을 모은 묶음 | Changes reported by Azure, in groups
등록된 정책 규칙 | Registered policy rules
규칙 목록의 크기이며 문제 수가 아닙니다 | The size of the rule list, not the number of problems
운영 변경 | Production changes
이 화면에서는 운영 리소스를 바꿀 수 없습니다 | Production resources cannot be changed here
실험 화면 | Experiments
리소스 현황에서 벤치마크·실험실 자원을 모아 봅니다. | Shows the benchmark and lab resources in the resource list.
실험 · 측정값 | Experiment · Measured
실험 · Measured value | Experiment · Measured
실험 · 측정값과 모형 계산값 | Experiment · Measured and model results
실험 · 설정값과 측정값 | Experiment · Settings and measured
실험 · 측정값과 추정값 | Experiment · Measured and estimated
주문 서비스의 단계별 리소스 수와 상태 변경 기록을 봅니다. | Shows the resources at each step of the order service and the state changes.
변경하기 전에 비용과 영향 범위를 모형으로 계산해 봅니다. | Uses a model to estimate the cost and impact before a change.
진단 시험 통과율과 요일·시간대별 관측 건수를 봅니다. | Shows how many diagnosis tests passed and the observations by weekday and hour.
모델 호출 기록을 봅니다. 답의 품질은 아직 평가하지 않습니다. | Shows the model calls. The quality of the answers is not evaluated yet.
두 방식의 호출 수와 토큰 사용량을 나란히 봅니다. | Shows the calls and tokens of two methods side by side.
외부 에이전트에 열어 둔 도구를 켜고 끄고 시험 호출을 합니다. | Turn tools for outside agents on and off, and send test calls.
열린 보안 발견 항목을 리전 지도에서 봅니다. | Shows the open security findings on a map of regions.
보안 발견 항목 · 활성 신호 | Security findings · active signals
진단 시험 | Diagnosis tests
실험 화면이 읽은 기록을 모은 목록입니다. 실험을 실행한 기록이 아닙니다. | The records that these screens read. They are not runs of an experiment.
기록을 불러오는 중입니다. | Loading the records.
고른 실험의 기록이 없습니다 | No records for the chosen experiment
필터를 지우면 모든 기록이 다시 나옵니다. | Clear the filter to see all records again.
기록을 불러오지 못했습니다 | The records could not be loaded
기록 저장소 연결을 확인한 뒤 다시 시도하세요. | Check the connection to the record store and try again.
기록 목록의 필터를 지웠습니다. | The filter of the record list was cleared.
상태 변경 기록과 진단 시험 집계 | Totals of state changes and diagnosis tests
모델 호출 기록 집계 | Totals of model calls
모델 단계별 호출 집계 | Calls by model step
실험 기록 | Experiment records
실험 화면이 읽은 기록입니다. | A record that an experiment screen read.
운영 기록 저장소 (읽기만 함) | Operations record store (read only)
지금까지의 기록을 모은 값이라 한 시각이 없습니다. | This is a total of all records so far, so it has no single time.
집계 식별자 | Total ID
실험실 마크다운 요약 | Lab summary in Markdown
실험실 전체 요약 | Summary of all labs
[실험실 개요] 실험 화면 점검 | [Labs overview] Check the experiments
## 실험실 요약 | ## Lab summary
## AKS
주문 서비스를 이루는 단계별 리소스 수와 최근 변경 기록을 봅니다. | Shows the resources at each step of the order service and the latest changes.
구독 전체의 리소스 수와 상태 변경 기록 수입니다. 데모 앱만 따로 센 값이 아닙니다. | The number of resources and state changes in the whole subscription. The demo app is not counted separately.
서비스 목표(SLO)와 재고 복제 지연입니다. 단계 순서는 구성도이며 실제 호출을 따라간 것이 아닙니다. | The service targets (SLO) and the stock copy delay. The order of the steps is a drawing, not a trace of real calls.
주문 서비스 단계별 리소스 | Resources at each step of the order service
단계를 누르면 상세 내용이 열립니다. | Select a step to see its details.
상태 회복 비율 | Recovery share
변경 기록 완전성 | Completeness of the change records
기록 완전성 | Completeness
재는 수집기가 없습니다. | Nothing collects this value.
수집기 없음 | No collector
관측 신호 | Observed signals
관측 신호 목록 | List of observed signals
구독 전체에서 센 현재 값입니다. | Current values counted in the whole subscription.
신호를 불러오는 중입니다. | Loading the signals.
Azure가 알린 변경 | Changes reported by Azure
조치와 확인 결과 | Action and check
제안한 조치 | Proposed action
제안한 action | Proposed action
조치 뒤 확인한 결과 | Result after the action
아직 모르는 것 | Not known yet
이 화면은 기록을 보여 주기만 합니다. 장애를 일으키는 시험은 하지 않습니다. | This screen only shows records. It does not cause failures.
리소스 관계 보기 | View resource relations
최근 상태 변경 기록 | Latest state changes
최근 상태 변경 기록 목록 | List of the latest state changes
바뀐 항목 | Changed item
바뀐 내용 | Change
변경 기록을 불러오는 중입니다. | Loading the changes.
측정 기록 있음 | Measured
실험 · 구독 전체에서 센 값 | Experiment · Counted in the whole subscription
이 단계의 값이 아직 수집되지 않았습니다. | The value of this step is not collected yet.
아래 상태 변경 기록에서 언제 무엇이 바뀌었는지 먼저 확인하세요. | First check in the state changes below what changed and when.
값이 없습니다. 수집기가 연결되어 있는지 확인하세요. | There is no value. Check whether the collector is connected.
직전 값 | Previous value
신호 이름 | Signal name
이 기록에 남은 항목의 비율이 없습니다. | This record does not say how complete it is.
관측한 신호가 없습니다. | No signals were observed.
상태 변경 기록이 없습니다. | There are no state changes.
단계 이름 | Step name
## Change impact
변경하기 전에 비용과 영향 범위를 모형으로 계산해 보는 실험입니다. 운영 환경은 바꾸지 않습니다. | An experiment that estimates the cost and impact of a change with a model. It does not change production.
변경 계산해 보기 | Try a change
계산 조건 | Inputs
바꿀 리소스 | Resource to change
변경 방법 | Type of change
장애 전파 차단기 | Circuit breaker
정책과 자동 확장 제한 | Policy and autoscale limits
계산한 뒤에 쓸 수 있습니다 | Available after a calculation
안별 계산 결과 | Results by option
점검 항목 검색 | Search checks
점검 결과 검색 | Search check results
결과로 거르기 | Filter by result
저장된 점검 결과 | Saved check results
정책 평가 결과, 점검에서 찾은 항목, 리소스 연결 관계입니다. | Policy results, items found by checks and the links between resources.
변경했을 때의 비용, 응답 시간, 영향 범위입니다. 실제 결과와 맞춰 본 적이 없습니다. | The cost, response time and impact of a change. They were never compared with a real result.
리소스와 변경 방법을 고르면 네 가지 안의 예상 결과를 모형으로 계산합니다. 실제 환경은 바뀌지 않습니다. | Choose a resource and a type of change. A model estimates the result of four options. Nothing real is changed.
운영 환경을 바꾸지 않습니다 | Does not change production
실제 결과로 검증하지 않은 모형 | Model not checked against real results
용량 늘리기 | Add capacity
네트워크 정책 바꾸기 | Change the network policy
다른 리전으로 옮기기 | Move to another region
사양 줄이기 | Use a smaller size
계산하기 | Calculate
기본값으로 | Reset
결과 질문하기 | Ask about the result
계산에 쓴 자료 | Data used
아직 계산하지 않음 | Not calculated yet
모형이 고른 안 | Option chosen by the model
직전 계산과 비교 | Compared with the last result
안 | Option
변경 크기 | Change size
예상 결과와 범위 | Estimate and range
모형 판단 | Model opinion
리소스와 변경 방법을 고르고 계산하기를 누르면 결과가 표시됩니다. | Choose a resource and a type of change, then select Calculate.
함께 영향을 받을 수 있는 리소스 | Resources that may also be affected
계산하면 고른 리소스와 연결된 리소스가 표시됩니다. | After a calculation, the resources linked to the chosen one appear here.
점검 항목 | Check
적용 방식 | Mode
찾은 항목 | Found
평가 시각 | Checked at
조건에 맞는 점검 결과가 없습니다 | No matching check results
검색어나 필터를 지우면 전체 목록이 보입니다. | Clear the search or the filter to see the full list.
그대로 두기 | Keep as it is
조금 늘리기 (+1배) | Add a little (+1x)
중간으로 늘리기 (+2배) | Add a medium amount (+2x)
많이 늘리기 (+3배) | Add a lot (+3x)
지금 정책 유지 | Keep the current policy
사설 주소만 허용 | Allow private addresses only
지정한 외부 주소 허용 | Allow named outside addresses
나가는 연결 모두 허용 (위험) | Allow all outbound connections (risky)
꺼 둔 예비 환경 (현재) | Standby switched off (now)
작게 켜 둔 예비 환경 (+1.5배) | Small running standby (+1.5x)
켜 둔 예비 환경 (+2.5배) | Full running standby (+2.5x)
양쪽 모두 사용 (+4배) | Both sides in use (+4x)
지금 사양 유지 | Keep the current size
한 단계 줄이기 | One size smaller
두 단계 줄이기 | Two sizes smaller
크게 줄이기 (용량 부족 위험) | Much smaller (may run out of capacity)
네트워크 연결 | Network link
신호 전송 | Signal
수집된 리소스가 없어 고를 수 없습니다 | No resources are collected, so there is nothing to choose
계산이 불안정함 | Unstable result
계산함 | Calculated
맞을 확률 | Chance of being right
실제 결과와 맞춰 본 적이 없어 알 수 없습니다. | Unknown, because it was never compared with a real result.
안정적으로 계산됨 | The calculation is stable
계산이 불안정해 믿기 어려움 | The calculation is unstable and hard to trust
모형의 의견일 뿐입니다. 적용 조건을 확인하고 사람이 결정하세요. | This is only the opinion of a model. Check the conditions and let a person decide.
안 식별 값 | Option ID
비교 식별 값 | Comparison ID
직전 계산과 같음 | Same as the last result
직전 계산과 다름 | Different from the last result
수집한 리소스 연결 기록과 모형 | Collected resource links and a model
모형만 사용 (리소스 연결 기록 없음) | Model only (no resource links recorded)
고르지 않음 (확인 필요) | None chosen (needs a check)
계산 결과가 없습니다. | There is no result.
안정 | Stable
불안정 | Unstable
이 리소스에 연결된 다른 리소스가 없습니다. | No other resources are linked to this one.
연결 기록에서 이 리소스를 찾지 못해 모형만으로 계산했습니다. | This resource is not in the link records, so only the model was used.
직접 | Direct
실험 · 리소스 연결 기록 | Experiment · Resource links
원본 관계 이름 | Stored relation name
바꿀 리소스를 고르세요. | Choose the resource to change.
변경 방법을 고르세요. | Choose the type of change.
계산하는 중입니다. | Calculating.
계산하지 못했습니다. 조건을 다시 확인하세요. | The calculation failed. Check the inputs again.
계산하지 못했습니다. 조건을 확인하세요. | The calculation failed. Check the inputs.
변경 계산을 하지 못함 | Change calculation failed
계산을 마쳤습니다. 운영 환경은 바뀌지 않았습니다. | The calculation is finished. Production was not changed.
변경 계산 완료 | Change calculated
서버에 연결하지 못했습니다. 잠시 후 다시 시도하세요. | No connection to the server. Try again soon.
서버에 연결하지 못했습니다. | No connection to the server.
변경 계산 연결 오류 | Change calculation: no connection
계산 조건을 기본값으로 되돌렸습니다. | The inputs were reset.
계산 결과를 복사했습니다. | The result was copied.
[변경 계산] 확인이 필요한 안 점검 | [Change calculation] Check the options that need review
승인 초안을 복사했습니다. | The approval draft was copied.
없음(검토 보류) | None (review on hold)
VM 환경 태그 필수 정책 | Virtual machines must have an environment tag
PostgreSQL 진단 설정 필수 정책 | PostgreSQL must have diagnostic settings
스토리지 공용 접근 차단 정책 | Storage must block public access
Key Vault 영구 삭제 보호 필수 정책 | Key Vault must have purge protection
이 점검 결과는 저장된 목록에 없습니다. 새 점검으로 바뀌었거나 링크가 오래되었을 수 있습니다. | This check result is not in the saved list. A newer check may have replaced it, or the link is old.
이 항목은 아직 평가한 기록이 없습니다. 문제가 없다는 뜻이 아닙니다. | This item was never evaluated. It does not mean that there is no problem.
관찰만 하는 규칙이라 운영 환경은 바꾸지 않았습니다. | The rule only observes, so production was not changed.
실제로 적용하는 규칙이라 이 결과가 배포에 반영됩니다. | The rule is enforced, so this result affects deployments.
목록에서 다른 점검 결과를 고르세요. | Choose another check result from the list.
위반한 규칙에 맞게 고친 뒤 다시 점검하세요. | Fix what breaks the rule, then check again.
이 규칙을 먼저 평가하세요. 그 전에는 통과로 보지 마세요. | Evaluate this rule first. Do not treat it as passed before that.
이 점검에서는 찾은 항목이 없습니다. 지금 할 일은 없습니다. | This check found nothing. Nothing to do now.
찾은 항목을 확인하고 고칠지 결정하세요. | Look at the items found and decide whether to fix them.
저장된 점검 결과가 없습니다. | There are no saved check results.
검색어와 필터를 지웠습니다. | The search and the filter were cleared.
실험 · 저장된 기록 | Experiment · Saved record
항목 ID | Item ID
실시간 모니터링 보기 | View live monitoring
이름 없는 리소스 | Resource without a name
실험 · 저장된 점검 결과 | Experiment · Saved check result
점검 결과 | Check result
이 대상의 연결 관계를 확인한 뒤 고칠지 결정하세요. | Check what this resource is linked to, then decide whether to fix it.
점검 ID | Check ID
기준 자료 번호 | Baseline number
아직 평가한 기록이 없습니다. | It was not evaluated yet.
평가 시각이 저장되지 않았습니다. | The time of the check was not saved.
보류한 판단이 기록되지 않았습니다. | No withheld decision is recorded.
점검 전 기준 | Baseline before the check
저장된 기준 기록이 없습니다. | There is no saved baseline.
저장된 점검 기록이 없습니다. | There are no saved checks.
규칙 또는 자료 이름 | Rule or source name
활동 번호 | Activity number
무결성 값 | Integrity value
규칙으로 리소스를 점검한 기록입니다. | Results of checking resources against rules.
저장된 기록이 없습니다. | There are no saved records.
## Texts of the server
분류되지 않은 작업 | Task without a type
위반 없음 | No violations
평가 기록 없음 | Not evaluated
평가 기록 있음 | Evaluated
MCP · A2A 연동 카탈로그와 운영 이력 집계 | Totals of the MCP and A2A catalog and the history
리전별 보안 발견 항목 집계 | Totals of security findings by region
신호 있음 | Signals found
누적 보안 발견 항목 | Security findings
진단 시험 기록 없음 | No diagnosis tests
수집된 상태 변경 관측 항목과 진단 시험 기록이 없습니다. | No state changes and no diagnosis tests were collected.
수집된 리소스와 상태 변경 기록이 없습니다 (미측정) | No resources and no state changes were collected (Not measured)
재고 복제 지연과 상태 변경의 관측 범위를 아직 수집하지 않습니다 | The stock copy delay and the completeness of the state changes are not collected yet
탐지 전 상태 | State before the detection
온톨로지 기준선 | Resource list baseline
정책 수집 자료 | Collected policy sources
규칙 심각도 | Severity of the rule
평가 정책 규칙 | Policy rules used
기준선 준수 결과 | Result against the baseline
코드 보안 리뷰 대상 | Code security items to review
운영 차단 여부 | Blocks production
기준선 준수 기록 | Records that meet the baseline
코드 보안 이슈 | Code security issues
평가 주체 | Checked by
기준선 준수 리소스 | Resources that meet the baseline
정책 위반 탐지 | Policy violations found
대상 리소스 유형 | Type of the resource
없음 (격리 사전 검증 전용) | No (check before a change only)
- 탐지 전 상태: 기록 없음 | - State before the detection: No record
수집 시점 사이의 변화만 아는 항목 | Known only between two collections
처음 상태만 아는 항목 | Known only by the first state
기준에 못 미친 진단 방식 | Diagnosis methods below the target
두 수집 시점의 상태만 비교 | Only two snapshots compared
비교할 이전 상태 없음 | No earlier state to compare
미측정 (관측 항목 없음) | Not measured (no observations)
미측정 (진단 시험 기록 없음) | Not measured (no diagnosis tests)
품질 평가 전 | Quality not evaluated
판정 확인 필요 | Decision needs a check
응답함 | Answered
권고로 응답 | Answered with advice
질문 분석 | Question analysis
자동으로 고른 모델 | Model chosen automatically
두 모델은 하는 일이 다릅니다. 토큰이 적다고 더 나은 방식이라는 뜻은 아닙니다. | The two models do different work. Fewer tokens do not mean a better method.
서로 다른 질문에 대한 기록의 평균이라, 같은 질문을 두 번 시험한 결과는 아닙니다. | These are averages over different questions, not two tests of the same question.
근거 채택 심사 기록 | Evidence reviews
전체 심사 → 가장 많은 심사 방식 | All reviews -> most frequent review type
전체 심사 | All reviews
가장 많은 심사 방식 | Most frequent review type
심사한 횟수만 셉니다. 채택한 근거가 옳았는지는 재지 않습니다. | Only the number of reviews is counted. It is not measured whether the accepted evidence was right.
어느 단계가 몇 건을 처리했는지만 셉니다. 어느 쪽이 더 정확한지는 재지 않습니다. | It is only counted how many each step handled. It is not measured which is more accurate.
관측 보정 | Calibration
리소스 관계 | Resource relations
저장된 기록의 수입니다. 빠진 관계가 있는지는 재지 않습니다. | The number of saved records. It is not measured whether relations are missing.
준수 판정 | Decided: compliant
판정한 횟수와 보류한 횟수입니다. 보류가 옳았는지는 재지 않습니다. | The number of decisions and of withheld decisions. It is not measured whether withholding was right.
운영 이력의 준수 판정과 판단 보류 | Compliant and withheld decisions in the history
추론 모델 (T2) | Reasoning model (T2)
임베딩 모델 (T1) | Embedding model (T1)
유사도 비교 (T1) | Similarity check (T1)
규칙 (T0) | Rules (T0)
## Comparisons
두 방식의 호출 수, 토큰, 응답 시간을 나란히 봅니다. | Shows the calls, tokens and response time of two methods side by side.
판단 품질로 걸러 보기 | Filter by decision quality
참조 정보 비교 목록 | List of comparisons
기준 방식 (A) 평균 토큰 | Average tokens of the base method (A)
비교 방식 (B) 평균 토큰 | Average tokens of the other method (B)
아직 재지 않는 값 | Values that are not measured yet
모델 호출 수, 평균 토큰, 응답 시간입니다. | The number of model calls, the average tokens and the response time.
어느 방식의 답이 더 정확한지, 빠뜨린 내용이 있는지는 재지 않습니다. | It is not measured which method answers better, or whether something is missing.
비교 목록 | Comparisons
AI 비용 분석 | AI cost
- 운영에 쓰지 않는 실험 화면 모음 · 운영 변경 없음 | - Experiments that are not used to run your services · No production change
값의 종류 | Kind of value
보낼 값을 채웠습니다 | The request was filled in
비교한 방식 | Methods compared
기록 수 | Records
응답 시간 변화 | Change in response time
판단 품질 | Decision quality
판단 품질 미측정 | Quality not measured
비교 목록을 불러오는 중입니다. | Loading the comparisons.
조건에 맞는 비교가 없습니다 | No matching comparisons
검색어나 필터를 지우면 모든 비교가 다시 나옵니다. | Clear the search or the filter to see all comparisons again.
나란히 보기 | Side by side
기준 방식 (A) | Base method (A)
비교 방식 (B) | Other method (B)
평균 토큰 | Average tokens
누락한 관계 | Missing relations
추론 모델과 임베딩 모델의 호출 비교 | Calls of the reasoning model and the embedding model
자동 점검을 처리한 단계 비교 | Steps that handled the automatic checks
관측 보정 기록과 리소스 관계 | Calibration records and resource relations
관측 보정 → 리소스 관계 | Calibration -> resource relations
근거가 부족해 판단을 보류한 기록 | Decisions withheld because evidence was missing
콘솔 채팅 | Console chat
## 참조 정보 비교 (실험) | ## Reference comparison (experiment)
| 지표 | 기준 방식 (A) | 비교 방식 (B) | | | Metric | Base method (A) | Other method (B) |
참조 정보 비교 마크다운 요약 | Comparison summary in Markdown
규칙으로 처리해 모델을 부르지 않았습니다. | A rule handled it, so no model was called.
비교할 기록이 없습니다 | Nothing to compare
비교할 기록이 없습니다. | There is nothing to compare.
실험 · 모델 호출 기록에서 계산한 값 | Experiment · Calculated from the model calls
이 비교에는 모델 토큰 기록이 없습니다. | This comparison has no token records.
이 비교에는 응답 시간 기록이 없습니다. | This comparison has no response time records.
어느 방식이 더 나은지는 이 값만으로 정할 수 없습니다. 사용량이 궁금하면 AI 비용 분석을 확인하세요. | These values alone cannot show which method is better. See AI cost for the usage.
## Conversation quality
AI가 답한 기록과 사용량을 모아 봅니다. 답의 품질은 아직 평가하지 않습니다. | Shows the AI answers and their usage. The quality of the answers is not evaluated yet.
대화 품질 요약 | Conversation quality summary
기록 검색 | Search records
답변 기록 검색 | Search answers
평가 결과로 거르기 | Filter by evaluation
최근 답변 기록 | Latest answers
모델별 호출 | Calls by model
검토 의견 | Review comment
검토 의견 내용 | Text of the review comment
모델 호출 기록과 토큰 사용량입니다. | The model calls and the tokens used.
답이 맞는지, 지어낸 내용이 있는지는 아직 평가하지 않습니다. | It is not evaluated yet whether the answers are right or contain made-up facts.
저장된 모든 기록 | All saved records
아래에 보이는 기록 | Records shown below
가장 최근 기록 | Latest record
품질을 평가한 기록 | Records with a quality check
평가한 기록이 없습니다. | No record was evaluated.
행을 누르면 기록 내용과 사용량을 보고 검토 의견을 적을 수 있습니다. | Select a row to see the record and its usage, and to write a comment.
실패부터 보기 | Failed first
평가 전 또는 판단 보류 | Not evaluated or withheld
사용량 | Usage
품질 평가 | Quality
조건에 맞는 기록이 없습니다 | No matching records
어떤 일에 어떤 모델을 얼마나 썼는지 보여 줍니다. | Shows which model was used for which task, and how much.
한 일 | Task
의견은 이 브라우저 창에만 남습니다. 서버에 저장하지 않고 평가 결과도 바꾸지 않습니다. | The comment stays in this browser window only. It is not saved on the server and does not change an evaluation.
근거가 빠짐 | Evidence is missing
표현을 고쳐야 함 | Wording needs a fix
판단을 너무 많이 보류함 | Too many decisions withheld
두 글자 이상 적으면 남길 수 있습니다. | Write at least two characters to leave a comment.
의견 남기기 | Leave comment
실패한 기록을 먼저 보여 줍니다. | Failed records are shown first.
원래 순서로 되돌렸습니다. | The original order is back.
[대화 품질] 답변 기록 점검 | [Conversation quality] Check the answers
저장된 내용이 없습니다. | Nothing is saved.
남길 수 있습니다. | Ready to leave.
먼저 표에서 기록을 고르세요. | First choose a record in the table.
1,000자까지 적을 수 있습니다. | You can write up to 1,000 characters.
두 글자 이상 적어 주세요. | Write at least two characters.
남겼습니다 ✓ | Left ✓
의견을 이 브라우저 창에만 남겼습니다. 서버에는 저장하지 않았습니다. | The comment stays in this browser window only. It was not saved on the server.
저장된 답변 기록이 없습니다. | There are no saved answers.
저장된 답변 기록입니다. | A saved answer.
이 항목을 평가하는 기능이 아직 없습니다. | Nothing evaluates this yet.
지어낸 내용 | Made-up facts
검토 의견 남기기 | Leave a review comment
대화 이력에서 질문과 답을 확인하고 무엇이 잘못됐는지 의견을 남기세요. | Check the question and the answer in the conversation history, and note what went wrong.
품질이 궁금하면 대화 이력에서 질문과 답을 직접 확인하세요. | To judge the quality, read the question and the answer in the conversation history.
답의 품질을 채점하는 기능이 아직 없습니다. | Nothing grades the answers yet.
질문 뜻 파악 | Understand the question
답변 작성 | Write the answer
답변 다시 쓰기 | Rewrite the answer
비슷한 기록 찾기 | Find similar records
원인 추론 | Find the cause
원인 추론 교차 확인 | Cross-check the cause
저장된 모델 호출이 없습니다. | There are no saved model calls.
## Forecast
진단 방식별 시험 통과율과 요일·시간대별 관측 건수입니다. 예측이 맞았는지는 아직 재지 않습니다. | The test pass rate of each diagnosis method and the observations by weekday and hour. Forecasts are not checked yet.
예측 모델 학습 요약 | Forecast learning summary
진단 방식 거르기 | Filter the diagnosis methods
진단 방식 검색 | Search diagnosis methods
진단 방식 고르기 | Choose a diagnosis method
진단 방식별 시험 결과 | Test results by diagnosis method
관측 기간 | Period
요일과 시간대별 관측 건수 | Observations by weekday and hour
진단 시험 통과율과 요일·시간대별 관측 건수입니다. | The pass rate of the diagnosis tests and the observations by weekday and hour.
예측이 얼마나 맞았는지는 아직 재지 않습니다. | It is not measured yet how often forecasts were right.
진단 시험 통과율 | Diagnosis tests passed
상태 변화 관측 | State changes observed
비교할 이전 상태가 없음 | No earlier state to compare
기한을 확인하는 기능이 없습니다. | Nothing checks the time limit.
진단 방식별 시험 통과율 | Test pass rate by diagnosis method
진단 방식마다 준비된 시험을 몇 번 통과했는지 보여 줍니다. 미래 예측이 맞은 비율이 아닙니다. 시험이 많은 다섯 가지만 표시합니다. | Shows how many prepared tests each diagnosis method passed. It is not how often forecasts were right. Only the five methods with the most tests are shown.
진단 방식 | Diagnosis method
진단 방식 번호 (표의 번호와 같음) | Number of the diagnosis method (as in the table)
시험 수 | Tests
기준 이상 | Meets the target
기준 미달 | Below the target
칸을 누르면 그 시간대에 기록한 관측을 볼 수 있습니다. 진할수록 관측이 많다는 뜻이며 문제가 많다는 뜻이 아닙니다. | Select a cell to see the observations of that hour. A darker cell means more observations, not more problems.
전체 기간 | All time
250건 미만 | Under 250
250~499건 | 250 to 499
예측 자리 (아직 쓰지 않음) | Reserved for forecasts (not used yet)
예측 자리 | Reserved for a forecast
평가와 관측 결과 | Results of checks and observations
근거가 부족한 항목은 추정하지 않고 판단을 보류합니다. | When evidence is missing, the decision is withheld, not guessed.
점이나 표의 행을 누르면 자세한 내용이 열립니다. | Select a point or a row to see the details.
실험 · 준비된 시험의 결과 | Experiment · Results of prepared tests
시험한 기록이 없어 통과율을 계산하지 않았습니다. | There are no tests, so no pass rate was calculated.
시험한 기록이 없습니다. | There are no tests.
시험이 더 쌓인 뒤 다시 확인하세요. | Check again when there are more tests.
통과하지 못한 시험 | Tests not passed
예측이 맞은 비율 | Forecasts that were right
예측과 실제 결과를 비교한 기록이 없습니다. | No forecast was compared with a real result.
통과하지 못한 시험의 원인을 확인하기 전에는 이 방식의 판단을 그대로 믿지 마세요. | Do not rely on this method until you know why the tests failed.
앞으로의 관측을 예측해 보여 줄 자리입니다. 예측하는 기능이 아직 없어 늘 비어 있습니다. | Reserved for a forecast of later observations. Nothing makes this forecast yet, so it is always empty.
예측 값 | Forecast
예측 기능이 아직 없습니다. | There is no forecast function yet.
고른 기간에 이 시간대의 관측 기록이 없습니다. | There are no observations for this hour in the chosen period.
수집기가 이 시간에 기록하지 않았습니다. | The collector recorded nothing at this hour.
수집 시점만 비교 | Only two snapshots compared
모두 빠짐없이 확인 | All fully checked
방향키로 옮길 수 있습니다. | Use the arrow keys to move.
고른 기간에 관측 기록이 없습니다. | There are no observations in the chosen period.
기준에 맞음 | Meets the policy
기준에서 벗어남 | Does not meet the policy
평가한 리소스가 정책 기준과 맞았습니다. | The checked resource met the policy.
평가한 리소스가 정책 기준과 달랐습니다. | The checked resource did not meet the policy.
정책 규칙 화면에서 어떤 규칙과 리소스인지 확인하세요. | See the rule and the resource on the policy rules screen.
근거가 부족해 기준에 맞는지 판단하지 않았습니다. | Evidence was missing, so no decision was made.
진단 시험 통과 | Diagnosis tests passed
진단 시험 미통과 | Diagnosis tests not passed
준비된 시험에서 원인을 바르게 골랐습니다. | The right cause was found in a prepared test.
준비된 시험에서 원인을 바르게 고르지 못했습니다. | The right cause was not found in a prepared test.
위 표에서 통과율이 낮은 진단 방식을 확인하세요. | Look in the table above for methods with a low pass rate.
두 수집 시점의 상태만 비교했습니다. 그 사이에 무엇이 바뀌었는지는 알 수 없습니다. | Only the states at two collection times were compared. It is unknown what changed between them.
처음 기록한 상태라 비교할 이전 상태가 없습니다. | This is the first recorded state, so there is no earlier one to compare.
다음 수집 뒤에 다시 확인하세요. | Check again after the next collection.
실험 · 저장된 평가와 관측 | Experiment · Saved checks and observations
저장된 결과가 없습니다. | There are no saved results.
조건에 맞는 진단 방식이 없습니다. | No diagnosis method matches.
[예측 모델 학습] 진단 시험 점검 | [Forecast learning] Check the diagnosis tests
## Threat map
열린 보안 탐지를 리전 지도에서 봅니다. | Shows the open security detections on a map of regions.
보안 탐지 요약 | Security detection summary
탐지에 쓰는 로그 | Logs used for detection
리전별 보안 탐지 지도 | Security detections by region
지도 모양 | Map shape
탐지 유형 고르기 | Choose detection types
보안 탐지 지도 | Map of security detections
지도 확대와 맞춤 | Zoom and fit the map
최근 보안 탐지 | Latest security detections
최근 보안 탐지 목록 | List of the latest security detections
탐지가 많은 곳 | Where detections are most frequent
판단이 끝난 단계 | Step at which decisions were made
최근 탐지 표 | Table of the latest detections
열린 보안 발견 항목, 알림, 리전별 건수입니다. 대부분 설정 약점이며 실제 공격이라는 뜻이 아닙니다. | Open security findings, alerts and counts by region. Most are weak settings. They do not mean a real attack.
탐지 유형과 담당 에이전트는 이름 규칙으로 나눈 값입니다. | The detection type and the agent are derived from names.
수집한 탐지만 표시합니다. | Only collected detections are shown.
확인이 필요한 탐지 | Detections that need a check
치명·높음 탐지 | Critical and high detections
승인 대기함에 있는 모든 요청 | All requests in the approval queue
규칙만으로 끝난 판단 | Settled by rules alone
탐지 규칙 보기 | View detection rules
탐지된 리소스가 있는 리전을 표시합니다. 밖에서 들어온 공격이 확인되면 온 곳도 그립니다. | Shows the regions that have detections. When an attack from outside is confirmed, its origin is drawn too.
노출과 취약점 | Exposure and weakness
악성코드 | Malware
계정과 권한 | Accounts and access
트래픽 폭주 | Traffic flood
평면 1.0배 | Flat 1.0x
보안 탐지를 읽고 있습니다. | Reading the security detections.
끌어서 움직이고 Ctrl과 휠로 확대합니다. 점을 누르면 자세한 내용이 열립니다. | Drag to move, Ctrl and wheel to zoom. Select a dot to see its details.
누르면 지도에서 위치를 보여 주고 자세한 내용을 엽니다. | Select one to see it on the map with its details.
탐지와 대상 | Detection and target
탐지 종류 | Kind
수집 경로 | Source
FDAI가 신호를 어느 단계에서 판단했는지 보여 줍니다. 위 탐지 건수와는 따로 셉니다. | Shows at which step FDAI decided on a signal. Counted separately from the detections above.
규칙만으로 | Rules only
추가 검토 | Further review
담당자 검토 | Operator review
최근 탐지를 표로 보기 | Latest detections as a table
들어온 곳 | Origin
담당 에이전트 (추정) | Agent (estimated)
## Agent gateway
외부 에이전트가 이 콘솔의 정보를 읽도록 연결하고 시험해 봅니다. | Connect outside agents that read data from this console, and test them.
외부 에이전트 연결 | Outside agent connection
외부 에이전트 연결 요약 | Outside agent connection summary
연결 방식과 제한 | Connection types and limits
MCP 연결 받기 | Accept MCP connections
A2A 연결 받기 | Accept A2A connections
허용한 호출자만 받기 | Allowed callers only
연결 주소 | Addresses
MCP 주소 복사 | Copy the MCP address
Agent Card 주소 복사 | Copy the Agent Card address
A2A 주소 복사 | Copy the A2A address
연결 안내문 | Connection guide
쓰는 개발 도구 선택 | Choose your developer tool
콘솔 주소 | Console address
외부에 여는 기능과 기록 | Open functions and records
A2A 스킬 | A2A skills
받은 요청 | Requests received
도구 목록 확인값 복사 | Copy the tool list check value
MCP 도구 분류 | MCP tool groups
MCP 도구 분류 검색 | Search MCP tool groups
MCP 도구 분류 목록 | List of MCP tool groups
MCP 도구 목록 | List of MCP tools
MCP 자료 목록 | List of MCP resources
MCP 작업 안내문 목록 | List of MCP prompts
A2A 스킬 목록 | List of A2A skills
맡긴 작업 목록 | List of tasks
호출 기록 목록 | List of calls
시험하기 | Try it
시험 예시 | Examples to try
시험할 연결 방식 | Connection type to test
도구나 스킬 선택 | Choose a tool or a skill
요청 종류 선택 | Choose the request type
호출자 이름 | Caller name
몇 번 넘겨진 요청인지 | How often the request was passed on
처리 단계 | Steps
연동 도구 목록과 켜고 끄는 상태입니다. | The list of tools and whether each is on or off.
호출 수입니다. 이 서버가 켜진 뒤부터 센 값입니다. | The number of calls since this server started.
시험 호출에 미리 채워진 입력입니다. | The input that is filled in for test calls.
외부 에이전트는 정보를 읽고 초안의 형식을 확인할 수만 있습니다. 초안은 저장하지 않습니다. | Outside agents can only read data and check the format of drafts. Drafts are not saved.
받은 호출 | Calls received
열어 둔 MCP 도구 | Open MCP tools
열어 둔 A2A 스킬 | Open A2A skills
다른 에이전트로 다시 넘기지 않습니다. | They are not passed on to other agents.
열 수 없는 도구 | Tools that stay closed
승인, 권한, 정책, 실행은 외부에 열지 않습니다. | Approvals, permissions, policies and actions are never open to outside agents.
도구와 자료 읽기 | Read tools and resources
작업 맡기고 결과 받기 | Hand over tasks and get results
목록에 없으면 거부 | Refuse callers that are not on the list
개발 도구에 붙여 넣을 안내문 | Guide to paste into your developer tool
안내문 복사 | Copy the guide
curl 명령 복사 | Copy the curl command
쓰는 개발 도구 | Your developer tool
표준 MCP와 A2A를 쓰는 모든 도구 | Any tool that uses standard MCP and A2A
.vscode/mcp.json 설정 | Settings in .vscode/mcp.json
관리 ID와 비공개 주소 | Managed identity and private address
.mcp.json 설정 | Settings in .mcp.json
둘 다 | Both
MCP만 | MCP only
A2A만 | A2A only
안내문 | Guide
안내문을 만드는 중입니다... | Creating the guide...
개발 도구의 채팅창에 붙여 넣으면 연결 코드를 만들고 시험까지 이어서 진행합니다. | Paste it into the chat of your developer tool. It writes the connection code and tests it.
도구를 켜거나 끄면 위 안내문도 바뀝니다. | The guide above changes when you turn a tool on or off.
도구 목록 확인값 - | Tool list check value -
분류를 고르면 도구와 상태가 나옵니다. | Choose a group to see its tools.
하는 일 | What it does
시험 | Test
도구 목록을 불러오는 중입니다... | Loading the tools...
자료 | Resource
담긴 내용 | Contents
MCP 자료를 불러오는 중입니다... | Loading the MCP resources...
안내문을 불러오는 중입니다... | Loading the prompts...
어떤 도구도 운영 환경을 바꾸지 않습니다. 호출은 모두 기록합니다. | No tool changes production. Every call is recorded.
시험하기로 이동 | Go to the test
외부 에이전트에 맡길 수 있는 일 | Tasks that outside agents can hand over
외부 에이전트는 FDAI의 에이전트를 직접 부르지 못하고 이 목록으로만 요청합니다. | Outside agents cannot call the FDAI agents directly. They can only use this list.
스킬 | Skill
권한 | Access
스킬 목록을 불러오는 중입니다... | Loading the skills...
외부 에이전트가 처음 읽는 파일입니다. 내부 지시문은 들어 있지 않습니다. | The first file that an outside agent reads. It contains no internal instructions.
맡긴 작업 | Tasks
맡긴 일 | Task
서버가 켜진 뒤 맡긴 작업이 없습니다. | No tasks since the server started.
호출 기록 | Calls
부른 기능 | Function called
서버가 켜진 뒤 받은 호출이 없습니다. | No calls since the server started.
예시를 누르거나 도구를 골라 실제 요청을 보내 봅니다. 미리 채워진 입력은 지어낸 예시입니다. | Select an example or a tool and send a real request. The input that is filled in is a made-up example.
아직 실행하지 않음 | Not run yet
변경해도 안전한지 확인 | Check whether a change is safe
외부 도구가 바뀌었는지 확인 | Check whether an outside tool changed
숨은 명령이 든 글 찾기 | Find hidden commands in a text
변경 검토 맡기기 | Hand over a change review
진행 상황 이어서 받기 | Follow the progress
승인을 대신하려는 요청 | Request that tries to approve
다른 에이전트로 다시 넘긴 요청 | Request passed on by another agent
보낼 요청 | Request
도구나 스킬 | Tool or skill
요청 종류 | Request type
입력 형식 복사 | Copy the input format
줄 맞추기 | Format
예시를 누르거나 값을 고친 뒤 실행하세요. | Select an example or change the values, then run it.
받은 응답 | Response
요청 받음 | Received
보안 검사 | Security check
답 만들기 | Answer
이어서 받은 응답 | Streamed responses
예시를 누르거나 실행하면 응답이 여기에 나옵니다. | Select an example or run a request to see the response here.
구독의 운영 상태, 리소스 목록, 변경했을 때의 영향을 읽습니다. | Reads the status, the resources and the impact of a change.
변경 점검 | Change checks
변경하기 전에 안전한지 확인하고 변경 일정을 봅니다. | Checks a change before it is made and shows the change calendar.
열린 인시던트와 원인 분석 기록을 읽습니다. | Reads the open incidents and their causes.
감사 기록과 위변조 점검 결과를 읽습니다. | Reads the audit records and the integrity check.
구독의 보안 상태를 읽고, 외부 도구와 글에 위험한 내용이 있는지 확인합니다. | Reads the security status and checks outside tools and texts for risks.
비용 권고 | Cost advice
비용과 안정성 권고, 곧 종료되는 Azure 서비스를 읽습니다. | Reads the cost and reliability advice and the Azure services that end soon.
문서와 담당자 | Documents and owners
운영 문서를 찾고 에이전트별 담당자를 봅니다. | Finds documents and shows the owner of each agent.
질문과 초안 | Questions and drafts
질문하거나 초안의 형식을 확인합니다. 처음에는 꺼져 있습니다. | Asks questions and checks the format of drafts. It is off at first.
열 수 없는 기능 | Functions that stay closed
승인, 권한, 정책, 실행, 장애 주입은 외부 에이전트에 열지 않습니다. 켤 수 없습니다. | Approvals, permissions, policies, actions and failure tests are never open to outside agents. They cannot be turned on.
읽기 자료 | Reading material
외부 에이전트가 배경 지식으로 읽는 자료입니다. | Background that outside agents can read.
작업 안내문 | Prompts
외부 에이전트가 점검을 순서대로 하도록 돕는 안내문입니다. | Prompts that guide an outside agent through a check.
운영 상태 요약 보기 | Status summary
구독의 서비스 상태, 리소스 수, 열린 인시던트를 요약해 줍니다. | Summarises the services, the resources and the open incidents.
리소스 목록 보기 | Resource list
수집한 Azure 리소스의 종류, 리전, 상태를 보여 줍니다. | Shows the type, region and state of the collected Azure resources.
변경 영향 보기 | Change impact
리소스를 바꾸면 함께 영향을 받을 리소스를 찾습니다. | Finds the resources that a change would also affect.
배포나 설정 변경이 규칙에 맞는지 미리 확인합니다. 실제로 바꾸지 않습니다. | Checks a deployment or a setting against the rules in advance. Nothing is changed.
변경 일정 보기 | Change calendar
변경 요청, 점검 시간, 변경 금지 기간을 보여 줍니다. | Shows change requests, maintenance times and freeze periods.
인시던트 목록 보기 | Incident list
열린 인시던트와 최근 인시던트의 심각도와 상태를 보여 줍니다. | Shows the severity and state of open and recent incidents.
인시던트 원인 보기 | Incident cause
인시던트의 원인 분석과 처리 기록을 보여 줍니다. | Shows the cause and the history of an incident.
감사 기록과 위변조 점검 결과를 보여 줍니다. | Shows the audit records and the integrity check.
구독 보안 상태 보기 | Security status
먼저 막아야 할 보안 약점과 보안 알림을 보여 줍니다. | Shows the weaknesses to fix first and the security alerts.
외부 도구가 안전한지 확인 | Check an outside tool
외부 MCP 도구의 설명이 몰래 바뀌었거나 위험한 지시가 들어 있는지 확인합니다. | Checks whether the description of an outside MCP tool changed or contains risky instructions.
글에 숨은 문자나 AI를 속이는 문구, 정보를 빼내는 주소가 있는지 확인합니다. | Checks a text for hidden characters, wording that tricks an AI, and addresses that leak data.
Azure 권고 보기 | Azure advice
비용과 안정성 권고, 곧 종료되는 서비스를 보여 줍니다. | Shows the cost and reliability advice and the services that end soon.
운영 문서 찾기 | Find documents
작업 절차서와 구성 문서를 찾습니다. | Finds runbooks and architecture documents.
에이전트 담당자 보기 | Agent owners
FDAI 에이전트의 역할과 담당자를 보여 줍니다. | Shows the role and the owner of each FDAI agent.
운영 상태 질문하기 | Ask about the status
운영 상태를 물으면 기록을 근거로 답합니다. 2,000자까지 물을 수 있습니다. | Answers a question about the status from the records. A question can have up to 2,000 characters.
인시던트 초안 형식 확인 | Check an incident draft
인시던트 초안의 형식을 확인해 돌려줍니다. 저장하지 않습니다. | Checks the format of an incident draft and returns it. It is not saved.
승인 요청 초안 형식 확인 | Check an approval request draft
승인 요청 초안의 형식을 확인해 돌려줍니다. 저장하지 않아 승인 대기함에 나오지 않습니다. | Checks the format of an approval request draft and returns it. It is not saved, so it does not appear in the approval queue.
저장된 점검 결과 보기 | Saved check results
변경 전 점검 결과를 읽습니다. 새로 계산하지 않습니다. | Reads the results of checks before a change. Nothing is calculated again.
승인 결정하기 | Decide on an approval
승인은 사람만 할 수 있습니다. | Only a person can approve.
권한 부여하기 | Grant access
권한은 사람만 바꿀 수 있습니다. | Only a person can change access.
정책과 규칙 바꾸기 | Change policies and rules
정책과 규칙은 사람이 검토한 뒤에만 바꿉니다. | Policies and rules change only after a person has reviewed them.
조치 실행하기 | Run an action
승인하는 쪽과 실행하는 쪽을 나누려고 외부에서 실행하지 못하게 합니다. | Outside agents cannot run actions, so that approval and action stay separate.
장애 일으키기 | Cause a failure
장애 주입과 긴급 해제는 외부에 열지 않습니다. | Failure tests and emergency overrides are never open to outside agents.
관리하는 구독 범위 | Managed scope
FDAI가 관리하는 구독과 리소스 그룹입니다. | The subscriptions and resource groups that FDAI manages.
리소스 종류와 관계 | Resource types and relations
리소스 종류와 서로의 관계를 정리한 목록입니다. | A list of resource types and how they relate.
운영 상태 요약 | Status summary
마지막 확인 시각이 붙은 운영 상태 요약입니다. | A status summary with the time of the last check.
변경 일정 | Change calendar
점검 시간과 변경 금지 기간입니다. | Maintenance times and freeze periods.
에이전트 담당자 표 | Agent owner table
에이전트별 역할과 담당자입니다. | The role and the owner of each agent.
도구 목록 확인값 | Tool list check value
열어 둔 도구가 바뀌지 않았는지 확인하는 값입니다. | A value that shows whether the open tools changed.
배포 전 점검 | Check before a deployment
배포 전에 영향, 변경 일정, 안전성을 차례로 확인합니다. | Checks the impact, the calendar and the safety before a deployment.
인시던트 초기 정리 | First look at an incident
열린 인시던트, 원인, 담당자, 작업 절차서를 한 번에 모아 줍니다. | Collects the open incidents, causes, owners and runbooks.
구독 보안 점검 | Security check
보안 약점, Azure 권고, 외부 도구 점검 결과를 함께 봅니다. | Combines weaknesses, Azure advice and the checks of outside tools.
인시던트 조사 맡기기 | Hand over an incident investigation
인시던트의 원인 자료와 담당자를 모아 조사 결과를 만듭니다. | Collects the evidence and the owners of an incident and writes a result.
배포나 변경 전에 영향과 일정, 정책을 확인합니다. | Checks the impact, the calendar and the policies before a change.
구독 보안 점검 맡기기 | Hand over a security check
보안 약점, 보안 알림, 외부 도구 위험을 점검합니다. | Checks weaknesses, security alerts and risks of outside tools.
비용 분석 맡기기 | Hand over a cost analysis
안정성을 먼저 지키면서 비용 권고와 종료 예정 서비스를 분석합니다. | Analyses cost advice and services that end soon, with reliability first.
자료 정리 맡기기 | Hand over a summary of records
운영 기록과 문서를 모아 정리합니다. 근거가 없으면 답을 보류합니다. | Summarises records and documents. Without evidence, the answer is withheld.
조치 초안 받기 | Get an action draft
조치 초안을 담당자가 이어받을 수 있게 돌려줍니다. 승인 대기함에는 저장하지 않습니다. | Returns an action draft that a person can continue. It is not saved in the approval queue.
저장된 점검 결과 받기 | Get saved check results
변경 전 점검 결과를 읽어 돌려줍니다. 새로 계산하지 않습니다. | Returns the results of checks before a change. Nothing is calculated again.
접수 | Accepted
처리 중 | In progress
받음 | Received
막음 | Blocked
거부 | Refused
문제가 없어 답을 보냈습니다. | There was no problem, so an answer was sent.
의심스러운 문구가 있어 표시를 붙여 답했습니다. | The text looked suspicious, so the answer carries a mark.
없는 도구를 불렀습니다. | The tool does not exist.
외부에 열지 않는 기능입니다. | This function is never open to outside agents.
입력이 너무 깁니다. | The input is too long.
입력이 2,000자를 넘었습니다. | The input has more than 2,000 characters.
꺼 둔 도구입니다. | The tool is off.
꺼 둔 스킬입니다. | The skill is off.
의심스러운 문구가 있어 막았습니다. | It was blocked because the text looked suspicious.
MCP 연결을 꺼 두었습니다. | MCP connections are off.
A2A 연결을 꺼 두었습니다. | A2A connections are off.
허용한 호출자가 아닙니다. | The caller is not allowed.
다른 에이전트가 다시 넘긴 요청입니다. | Another agent passed the request on.
승인을 대신하려는 요청입니다. | The request tried to approve something.
작업을 취소했습니다. | The task was cancelled.
이 화면에서 설정을 바꿨습니다. | A setting was changed on this screen.
열 수 없는 도구를 켜려고 했습니다. | Someone tried to turn on a tool that stays closed.
이유 설명이 없습니다. | There is no text for this reason.
이유가 기록되지 않았습니다. | The reason was not recorded.
현재 구독의 운영 상태와 최근 인시던트 요약을 알려줘 | Summarise the status of the subscription and the latest incidents
현재 구독 상태를 분석해줘 | Analyse the status of the subscription
사전 검증 초안 요청 | Draft request for a check
외부 에이전트 샌드박스 초안 제출 테스트 | Test draft from an outside agent
복사했습니다 | Copied
도구를 고르세요 | Choose a tool
스킬을 고르세요 | Choose a skill
마지막 응답 | Last response
중간 응답 | Partial response
점검 중... | Checking...
응답에 오류가 있음 | The response has an error
응답 없음 | No response
도구 목록 확인값 포함 | Includes the tool list check value
안내문을 불러오지 못했습니다. 새로고침 후 다시 시도해 주세요. | The guide could not be loaded. Refresh and try again.
설정을 저장하지 못했습니다. | The setting could not be saved.
막히는지 시험 | Test the block
열 수 없음 | Stays closed
글자 | Text
숫자 | Number
예 또는 아니요 | Yes or no
묶음 | Group
MCP 자료 | MCP resource
MCP 안내문 | MCP prompt
할 수 있는 일 | What it can do
없음 (항상 막음) | Nothing (always blocked)
질문과 초안 확인만 | Questions and draft checks only
읽기만 | Read only
운영 환경 변경 | Changes to production
하지 않음 | Never
참고하는 에이전트 | Agents consulted
사람 승인 | Approval by a person
필요함 | Required
필요 없음 | Not required
지금까지 받은 호출 | Calls so far
호출 수는 도구별로 세지 않습니다. | Calls are not counted per tool.
넣는 값 | Input
변경 종류 | Type of change
연결을 따라갈 단계 수 | How many links to follow
도구 설명 | Tool description
환경 | Environment
되돌리기 계획이 있는지 | Whether there is a rollback plan
인시던트 번호 | Incident number
입력 형식 | Input format
최대 개수 | Maximum number
로그인 주소 | Sign-in address
도구 주소 | Tool address
전에 승인한 확인값 | Check value approved before
검색어 | Search text
질문 | Question
이유 | Reason
리소스 ID | Resource ID
되돌리기 계획 | Rollback plan
범위 | Scope
대상 리소스 | Target resource
확인할 글 | Text to check
제목 | Title
도구 이름 | Tool name
꼭 넣어야 함 | Required
넣지 않아도 됨 | Optional
켤 수 없습니다. 시험하면 요청이 막히는 것을 볼 수 있습니다. | It cannot be turned on. A test shows that the request is blocked.
외부 에이전트가 쓰게 하려면 표에서 켜세요. | Turn it on in the table to let outside agents use it.
아래에서 바로 시험해 볼 수 있습니다. | You can test it below.
입력 형식을 복사했습니다. | The input format was copied.
연결된 API | API behind it
서버가 붙인 이름 | Name on the server
검색한 도구가 없습니다. | No tool matches the search.
표시할 도구가 없습니다. | There are no tools to show.
항상 막음 | Always blocked
모든 분류 | All groups
검색어를 지우면 분류 목록으로 돌아갑니다. | Clear the search to return to the groups.
모두 끄기 | Turn all off
모두 켜기 | Turn all on
표시할 자료가 없습니다. | There are no resources to show.
표시할 안내문이 없습니다. | There are no prompts to show.
표시할 스킬이 없습니다. | There are no skills to show.
초안만 (저장 안 함) | Drafts only (not saved)
호출자 확인 | Caller checked
넘겨진 요청 확인 | Passed-on request checked
입력 길이 확인 | Input length checked
연결 확인 | Connection checked
상태 기록 없음 | No state recorded
실험 · 외부 에이전트가 맡긴 작업 | Experiment · Task from an outside agent
결과 글이 기록되지 않았습니다. | The result text was not recorded.
필요함 (외부에서 승인할 수 없음) | Required (outside agents cannot approve)
담당자가 초안을 확인하고 콘솔에서 직접 이어서 처리하세요. | A person should check the draft and continue in the console.
스킬 이름 | Skill name
결과 기록 없음 | No result recorded
실험 · 받은 호출 | Experiment · Call received
의심스러운 문구 | Suspicious text
모르는 호출자라면 허용한 호출자만 받도록 바꾸세요. | If you do not know the caller, accept allowed callers only.
대상 이름 | Target name
이유 코드 | Reason code
묶음 ID | Group ID
앞 기록 확인값 | Check value of the previous record
서버가 켜진 뒤 맡긴 작업이 없습니다. 아래 시험하기에서 보내 볼 수 있습니다. | No tasks since the server started. You can send one under Try it below.
연결을 받지 않음 | Accepts no connections
MCP와 A2A 연결을 받는 중 | Accepts MCP and A2A connections
MCP 연결만 받는 중 | Accepts MCP connections only
A2A 연결만 받는 중 | Accepts A2A connections only
상태를 읽지 못함 | The status could not be read
결과 자료를 받았습니다. | The result arrived.
외부 에이전트 연결 확인 | Check the outside agent connection
http:// 또는 https://로 시작하는 주소를 넣으세요. | Enter an address that starts with http:// or https://.
먼저 도구나 스킬을 고르세요. | Choose a tool or a skill first.
보낼 값이 올바른 JSON이 아닙니다. | The request is not valid JSON.
보내는 중입니다. | Sending.
보내는 중 | Sending
응답 받음 | Response received
응답을 받았고 호출 기록에 남겼습니다. | The response arrived and the call was recorded.
보안 검사에서 막혔습니다. 정상 동작입니다. | The security check blocked it. This is the expected result.
서버가 응답하지 않아 보내지 못했습니다. | The server did not answer, so nothing was sent.
`;
    const PATTERNS = `
운영 체크리스트에 항목을 추가했습니다: § | Added to the checklist: $1
§ 복사 완료 | $1 copied
현재 보기(§)를 저장했습니다. | The current view ($1) was saved.
컬럼 § | Column $1
고른 범위: §. 실험 화면은 범위를 나누지 않고 전체 기록을 보여 줍니다. | Chosen scope: $1. The lab screens do not split by scope and show all records.
마지막 동기화 후 §초 경과 · 우측 버튼으로 즉시 갱신 | Updated $1 seconds ago · Use the button on the right to update now
§ 컨텍스트 요약: § | $1 summary: $2
§ 실험 패널로 이동했습니다. | Opened the experiment $1.
관측 리소스 §개 (전체 항목 §) | $1 resources ($2 items in total)
전체 항목 § | $1 items in total
동기화 기준 #§ | Baseline #$1
§ 기준으로 실험 화면의 기록이 자동으로 바뀝니다. 운영 리소스는 바꾸지 않습니다. | The records update by themselves from $1. Production resources are not changed.
변경 +§건 반영 · § | $1 changes added · $2
'§' 현재 값은 §, 직전 값은 §입니다. | '$1' is $2 now. It was $3 before.
§에서 § 기록을 찾았습니다. | A record of $2 was found on $1.
리소스 목록 기준 #§ · 목록에 든 항목 §개 | Resource list #$1 · $2 items in the list
리소스 목록 기준 #§ | Resource list #$1
집계 시각 § | Counted at $1
§건 중 §건 | $2 of $1
구독 전체의 리소스 §개와 상태 변경 집계 §건을 데모 앱의 네 단계로 나눠 봅니다. | Splits $1 resources and $2 state change totals of the whole subscription into the four steps of the demo app.
변경했을 때의 비용과 영향을 모형으로 계산합니다. 연결된 리소스는 기준 스냅샷 #§(리소스 §개 · 전체 항목 §건)에서 읽습니다. | Estimates the cost and impact of a change with a model. The linked resources come from baseline snapshot #$1 ($2 resources, $3 items in total).
상태 변경 관측 §건의 시간대 분포와 진단 시험 §건의 통과율을 봅니다. 예측이 얼마나 맞았는지는 아직 재지 않습니다. | Shows $1 state changes by hour and the pass rate of $2 diagnosis tests. It is not measured yet how often forecasts were right.
모델 단계별 호출 수와 토큰을 나란히 봅니다. 자동 점검 측정은 §건, 보정 기록은 §건입니다. 판단 품질은 아직 재지 않습니다. | Shows the calls and tokens of each model step side by side. There are $1 automatic checks and $2 calibration records. Decision quality is not measured yet.
외부 에이전트에게 열어 둔 도구와 기능(카탈로그 §)을 정합니다. 위변조 방지 운영 이력은 §건입니다. | Sets which tools and functions are open to outside agents (catalog: $1). There are $2 tamper-proof history records.
발견 §건 | $1 found
누적 보안 발견 항목 §건과 활성 점검 신호 §건을 리전별 지도로 봅니다. | Shows $1 security findings and $2 active signals on a map of regions.
총 § · 활성 § | $1 total · $2 active
누적 § · 활성 § | $1 total · $2 active
§ · 활성 § | $1 · $2 active
준수 판정 → § | Compliant -> $1
기준 스냅샷 #§ 규칙과 점검 신호 집계 | Totals of rules and signals, baseline snapshot #$1
§ state change totals · § observed items · 진단 시험 통과 §/§ | $1 state change totals · $2 observed items · $3 of $4 diagnosis tests passed
주문 처리 시나리오 · 구독 전체 리소스 §개 · 상태 변경 집계 §건 | Order scenario · $1 resources in the whole subscription · $2 state change totals
컴퓨트 §개 · § | $1 compute resources · $2
변경 §건 · 묶음 §건 | $1 changes · $2 groups
§ changes · 묶음 §건 | $1 changes · $2 groups
재고 복제 지연 미수집 · 변경 기록의 한계: 수집 시점 사이의 변화만 아는 항목 §건, 처음 상태만 아는 항목 §건 | Stock copy delay is not collected · Limits of the change records: $1 items known only between two collections, $2 items known only by their first state
'§' 단계에 해당하는 종류의 리소스를 구독 전체에서 센 값입니다. 이 데모 앱만 따로 센 값이 아닙니다. | Resources of the kinds used at the step '$1', counted in the whole subscription. The demo app is not counted separately.
확인 #§ | Check #$1
전체 §개 표시 중 | Showing all $1
전체 §건 표시 중 | Showing all $1
상위 §개 우선 표시 · 전체 §개 | Showing the first $1 of $2
상위 §건 우선 표시 · 전체 §건 | Showing the first $1 of $2
보낼 값을 채웠습니다 · § | The request was filled in: $1
실험 · 저장된 기록 · § | Experiment · Saved record · $1
'§' 방식과 '§' 방식의 기록을 나란히 놓았습니다. § | The records of '$1' and '$2' side by side. $3
§ · 위변조 방지 운영 이력 §건 | $1 · $2 tamper-proof history records
누적 보안 발견 항목 §건 · 활성 점검 신호 §건 | $1 security findings · $2 active signals
카탈로그 조회 시나리오 · 구독 전체 리소스 §개 · 상태 변경 집계 §건 | Catalog scenario · $1 resources in the whole subscription · $2 state change totals
+ 규칙 심각도: § · 권장 조치: § | + Severity of the rule: $1 · Advice: $2
처음 상태만 아는 항목 §건 별도 | $1 more known only by the first state
§건 (완전 § · 수집 시점 사이 §) | $1 (complete $2 · between collections $3)
규칙 §종 · 활성 점검 신호 §건 · 자동 점검 측정 §건 | $1 rules · $2 active signals · $3 automatic checks
§종 · 정책 수집 자료 §건 | $1 rules · $2 collected policy sources
리비전 § (총 규칙 §종) | Revision $1 ($2 rules in total)
리비전 § (규칙 §종) | Revision $1 ($2 rules)
§ [§] · 상태: § | $1 [$2] · Status: $3
§ · 이력 §건 | $1 · $2 history records
모델 호출 기록 §건의 평균 | Average of $1 model calls
대화 응답 비교 · § · § | Answers compared · $1 · $2
대화 응답 기록 §건의 평균 · 캐시로 읽은 토큰 §% | Average of $1 answers · $2% of the tokens came from the cache
근거 채택 심사 기록 §건 | $1 evidence reviews
자동 점검 측정 §건 · 보정 기록 §건 · 관계 §건 | $1 automatic checks · $2 calibration records · $3 relations
자동 점검 측정 §건 | $1 automatic checks
관측 보정 기록 §건 · 리소스 관계 §건 | $1 calibration records · $2 resource relations
외부 에이전트에게 열어 둔 도구와 기능(§)을 정합니다. 위변조 방지 운영 이력은 §건입니다. | Sets which tools and functions are open to outside agents ($1). There are $2 tamper-proof history records.
§ 화면 열기 | Open $1
- 구독 전체 리소스: § | - Resources in the whole subscription: $1
구독 전체 리소스 § · 상태 변경 기록 묶음 § · 등록된 정책 규칙 § · 운영 변경 없음 | $1 resources in the whole subscription · $2 state change groups · $3 registered policy rules · No production change
§개 모듈 요약 | Summary of $1 modules
실험 화면 §의 기록 확인 | Check the records of $1 experiments
규칙으로 리소스를 점검한 기록입니다. 리소스 §개를 기준으로 했습니다. 최근 7일에 기준에 맞은 평가는 §건입니다. | Results of checking resources against rules, based on $1 resources. In the last 7 days, $2 checks met the policy.
리소스 §개를 기준으로 했습니다. | Based on $1 resources.
최근 7일에 기준에 맞은 평가는 §건입니다. | In the last 7 days, $1 checks met the policy.
저장된 점검 결과는 '§'입니다. § | The saved result is '$1'. $2
점검 '§'에서 확인한 대상입니다. | A resource checked by '$1'.
실험 · 저장된 점검 결과 · § | Experiment · Saved check result · $1
실험 · 모형 계산값 · § | Experiment · Model result · $1
모형이 계산한 예상 결과는 § §입니다. 실제로 재 본 값이 아니며 운영 환경은 바뀌지 않습니다. | The model estimates $1 $2. This was not measured, and production is not changed.
직전: §, § / 이번: §, § | Before: $1, $2 / Now: $3, $4
불확실한 연결 §개 | $1 uncertain links
함께 영향을 받을 수 있는 리소스 §개 중 §개 | $2 of $1 resources that may also be affected
함께 영향을 받을 수 있는 리소스 §개 | $1 resources that may also be affected
대상: § · 직접 연결 §개 | Target: $1 · $2 direct links
대상: § · 연결 기록 없음 | Target: $1 · No links recorded
계산 대상 '§'에 연결된 리소스입니다. 대상을 바꾸면 함께 영향을 받을 수 있습니다. | This resource is linked to '$1'. It may be affected when '$1' changes.
§ · § · 모형이 고른 안: § | $1 · $2 · Option chosen by the model: $3
§ · § · 응답 없음 | $1 · $2 · No response
§ · § · 확인이 필요한 안 §개 | $1 · $2 · $3 options need a check
§ · § · 모형이 고른 안 § 확인 | $1 · $2 · Check the option chosen by the model, $3
§ · 연결 § | $1 · $2 links
§ calibration records · 비교 §건 | $1 calibration records · $2 comparisons
모델 호출 기록 §건의 평균 · 두 모델은 하는 일이 다릅니다. 토큰이 적다고 더 나은 방식이라는 뜻은 아닙니다. | Average of $1 model calls · The two models do different work. Fewer tokens do not mean a better method.
- 비교 항목: § | - Comparison: $1
- 판단 품질: § | - Decision quality: $1
- 근거 겹침률: § · 누락 항목: § | - Evidence overlap: $1 · Missing items: $2
판단 품질: 전체 (§) | Decision quality: all ($1)
[참조 비교] § 개선 과제 | [Reference comparison] Improve $1
'§' 방식과 '§' 방식의 기록을 나란히 놓았습니다. | The records of '$1' and '$2' side by side.
통과 §건, 실패 §건 | $1 passed, $2 failed
평가 전 §건 | $1 not evaluated
실패한 기록 §건 확인 (§) | Check $1 failed records ($2)
평가하지 않은 기록 §건 확인 | Check $1 records without an evaluation
답변 기록 #§ | Answer #$1
질문 뜻 파악 #§ · § | Understand the question #$1 · $2
답변 작성 #§ · § | Write the answer #$1 · $2
답변 다시 쓰기 #§ · § | Rewrite the answer #$1 · $2
원인 추론 #§ · § | Find the cause #$1 · $2
비슷한 기록 찾기 #§ · § | Find similar records #$1 · $2
어떤 일에 어떤 모델을 얼마나 썼는지 보여 줍니다. 대화로 처리한 기록은 §건입니다. | Shows which model was used for which task, and how much. $1 records came from chats.
근거 채택 기록 §건 | $1 records with accepted evidence
비교 §건 | $1 comparisons
시험 §건 중 §건 통과 | $2 of $1 tests passed
§, 빠짐없이 확인 §건 | $1, $2 fully checked
수집 §회 | $1 collections
기준 §% | Target $1%
§: 시험 §건 중 §건 통과 (§%) | $1: $3 of $2 tests passed ($4%)
이 진단 방식은 준비된 시험 §건 중 §건을 통과했습니다. 미래를 예측해 맞힌 비율이 아닙니다. | This method passed $2 of $1 prepared tests. It is not how often a forecast was right.
§% 이상 (이 화면에서 정한 값) | $1% or more (set by this screen)
통과율이 기준보다 낮거나 시험하지 않은 진단 방식 §개 확인 | Check $1 diagnosis methods below the target or without tests
진단 방식 §개 모두 기준 이상 | All $1 diagnosis methods meet the target
§요일 예측 자리 (§) | Reserved for a forecast, $1 ($2)
§: 예측 자리 | $1: reserved for a forecast
관측 §건 중 §건은 두 수집 시점의 상태만 비교했습니다. 그 사이에 무엇이 바뀌었는지는 알 수 없습니다. | For $2 of $1 observations, only two snapshots were compared. It is unknown what changed between them.
이 중 §건은 수집 시점만 비교 | $1 of them compare only two snapshots
전체 § 중 비율 | Share of all $1
§ · 전체 평가의 § | $1 · $2 of all checks
§ · 전체 관측의 § | $1 · $2 of all observations
§건 · 전체 §의 § | $1 · $3 of all $2
서버가 켜진 뒤 막은 호출 §건 | $1 calls blocked since the server started
꺼 둔 도구 §개 | $1 tools are off
도구 §개 · 스킬 §개 포함 | Includes $1 tools and $2 skills
도구 목록 확인값: § | Tool list check value: $1
도구 목록 확인값 § | Tool list check value $1
§개 중 §개 켜짐 | $2 of $1 on
연결을 확인했습니다. 응답 § | The connection works. Response time $1
꺼 둔 MCP 도구 §개 · A2A 스킬 §개 확인 | Check $1 MCP tools and $2 A2A skills that are off
켜 둔 MCP 도구 §개 · A2A 스킬 §개 연결 확인 | Check the connection of $1 MCP tools and $2 A2A skills
§ 시험하기 | Test $1
§ 외부에 열기 | Open $1 to outside agents
응답 § | Response time $1
실험 · § | Experiment · $1
`;
    const each = (block) => block.split("\n").filter((line) => line.includes(" | ") && !/^## [A-Z]/.test(line)).map((line) => {
      const at = line.startsWith("| ") ? line.indexOf(" | | ") + 2 : line.indexOf(" | ");
      return [line.slice(0, at).trim(), line.slice(at + 3).trim()];
    });
    const catalog = Object.fromEntries(each(TEXT));
    // A captured value can be Korean itself. A count keeps its number only.
    const value = (raw) => /^[\d,]+(건|개)$/.test(raw)
      ? raw.slice(0, -1)
      : catalog[raw] || (window.fdaiV1I18n && /[가-힣]/.test(raw) ? window.fdaiV1I18n.translate(raw) : raw);
    const rules = each(PATTERNS).map(([ko, en]) => [
      new RegExp(`^${ko.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/§/g, "(.+?)")}$`),
      (...found) => en.replace(/\$(\d)/g, (_, i) => value(found[Number(i)]))
    ]);
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.registerCatalog === "function") {
      window.fdaiV1I18n.registerCatalog(catalog);
      window.fdaiV1I18n.registerRules(rules, true);
    } else {
      (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
      (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).unshift(rules);
    }
  })();
