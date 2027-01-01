// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- RESOURCES: what needs a look, the map, the list, the detail panel ---------------- */
      const ovResTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovResCount = (n) => ovResTx(`${fmtNum(n)}개`, fmtNum(n));

      // <ov-res-state>
      /* Names of the types that the shared name table leaves out or reads as another type. */
      const OV_RES_TYPES = {
        "authorization.role-definition": ["역할 정의", "Role definition"],
        "network.private-dns-zone-link": ["프라이빗 DNS 연결", "Private DNS link"], "network.private-dns-zone": ["프라이빗 DNS 영역", "Private DNS zone"],
        "network.virtual-network-gateway": ["가상 네트워크 게이트웨이", "Virtual network gateway"], "network.application-gateway": ["애플리케이션 게이트웨이", "Application gateway"],
        "network.cdn-profile": ["CDN 프로필", "CDN profile"], "microsoft.cdn/profiles/afdendpoints": ["CDN 엔드포인트", "CDN endpoint"],
        "network.subnet": ["서브넷", "Subnet"], "network.registered-domain": ["등록한 도메인", "Registered domain"], "observability.network-monitor": ["네트워크 감시기", "Network Watcher"],
        "workflow.logic-app": ["Logic App", "Logic app"], "workflow.api-connection": ["API 연결", "API connection"],
        "event-grid-topic": ["Event Grid 토픽", "Event Grid topic"], "anomaly-alert-rule": ["이상 탐지 규칙", "Anomaly alert rule"],
        "compute.vm-run-command": ["VM 실행 명령", "VM run command"], "compute.vm-shutdown-schedule": ["VM 종료 예약", "VM shutdown schedule"],
        "compute.restore-point-collection": ["VM 복원 지점", "VM restore points"], "backup-vault": ["백업 자격 증명 모음", "Backup vault"],
        "managed-certificate": ["관리 인증서", "Managed certificate"], "code-signing-account": ["코드 서명 계정", "Code signing account"],
        "managed-sre-agent": ["Azure SRE Agent", "Azure SRE Agent"], "ai-project": ["AI Foundry 프로젝트", "AI Foundry project"],
        "microsoft.containerregistry/registries/tasks": ["레지스트리 작업", "Registry task"], "microsoft.containerregistry/registries/replications": ["레지스트리 복제본", "Registry replica"],
      };
      /* A deployment that is still moving is neither healthy nor broken, so it gets its own words. */
      const OV_RES_MOVING = {
        starting: ["시작 중", "Starting"], restarting: ["다시 시작하는 중", "Restarting"], resuming: ["다시 켜는 중", "Resuming"], scaling: ["크기 조정 중", "Scaling"], inprogress: ["변경 중", "Changing"], dropping: ["삭제 중", "Deleting"],
        creating: ["생성 중", "Creating"], updating: ["변경 중", "Updating"], deleting: ["삭제 중", "Deleting"], scheduledfordelete: ["삭제 예정", "Scheduled for deletion"],
        accepted: ["배포 요청됨", "Deployment requested"], provisioning: ["배포 중", "Deploying"], migrating: ["이전 중", "Moving"], canceled: ["작업 취소됨", "Operation canceled"],
      };
      const OV_RES_STATES = {
        live: { text: ["정상", "Healthy"], tone: "live" },
        sre: { text: ["상태 저하", "Degraded"], tone: "sre" },
        /* Azure reports "failed" after any operation, a deletion too, and FDAI does not record which one it was. */
        failed: { text: ["마지막 작업 실패", "Last operation failed"], tone: "sre" },
        sec: { text: ["보안 이상", "Security problem"], tone: "sec" },
        stopped: { text: ["중지됨", "Stopped"], tone: "neutral" },
        delayed: { text: ["수집 지연", "Late"], tone: "human" },
        stateless: { text: ["상태 미제공", "No state"], tone: "neutral" },
        uncollected: { text: ["상태 미수집", "State not collected"], tone: "neutral" },
        moving: { text: ["변경 중", "Changing"], tone: "human" },
        other: { text: ["기타 상태", "Other state"], tone: "neutral" },
      };
      const OV_RES_DEPLOY_DONE = ["", "정상 완료", "실행 중", "상태 미제공 유형", "미수집"];

      /** What the last collected record says about a resource: { key, text: [ko, en], tone, problem }. */
      function ovResState(r) {
        const status = String((r && r.status) || "").toLowerCase();
        const deploy = String((r && r.axes && r.axes.provisioning) || "").trim();
        const as = (key, text) => ({ key, text: text || OV_RES_STATES[key].text, tone: OV_RES_STATES[key].tone, problem: ["sre", "failed", "sec"].includes(key) });
        if (status === "sre") return as(deploy === "마지막 작업 실패" ? "failed" : "sre");
        if (["sec", "stateless", "delayed"].includes(status)) return as(status);
        const word = deploy.toLowerCase().replace(/[^a-z]/g, "");
        if (status === "stopped") return as("stopped", word === "stopping" || word === "deallocating" ? ["중지하는 중", "Stopping"] : undefined);
        const moving = OV_RES_MOVING[word];
        if (status === "moving" || (status === "live" && moving)) return as("moving", moving);
        if (status !== "live") return as("uncollected");
        return as(OV_RES_DEPLOY_DONE.includes(deploy) ? "live" : "other");
      }

      /** The state that was read last, for a resource whose reading is late: [ko, en]. */
      function ovResLastRead(r) {
        const deploy = String((r && r.axes && r.axes.provisioning) || "").trim();
        if (deploy === "실행 중") return ["실행 중", "Running"];
        if (deploy === "정상 완료") return ["배포 완료", "Deployed"];
        if (["", "상태 미제공 유형", "미수집"].includes(deploy)) return null;
        const word = deploy.toLowerCase().replace(/[^a-z]/g, "");
        const status = deploy === "중지됨" || word === "stopping" || word === "deallocating" ? "stopped" : deploy === "마지막 작업 실패" ? "sre" : "live";
        const st = ovResState({ ...r, status });
        return st.key === "other" ? [deploy, deploy] : st.text;
      }

      /** Address of the resource in the Azure portal, or "" when the record does not name its subscription. */
      function ovResPortalUrl(r) {
        const sub = String((r && r.subscription_id) || "");
        const path = String((r && r.id) || "").match(/^scope-[^/]+\/resource-group\/([^/]+)(\/providers\/.+)?$/i);
        if (!/^[0-9a-f-]{36}$/i.test(sub) || !path) return "";
        return `https://portal.azure.com/#@/resource/subscriptions/${sub}/resourceGroups/${path[1]}${path[2] || ""}/overview`;
      }

      /** Rules that this resource breaks, from the results by rule. */
      function ovResBrokenRules(rules, id) {
        const norm = (v) => String(v || "").replace(/^resource:/i, "").replace(/^\/+/, "").toLowerCase();
        const want = norm(id);
        return (Array.isArray(rules) ? rules : []).filter((o) => want && Array.isArray(o.violated_resources) && o.violated_resources.some((v) => norm(v) === want));
      }
      // </ov-res-state>

      // <ov-agent-profile>
      const OV_AGENT_CONFIDENCE = {
        confirmed: ["확정", "Confirmed"], high: ["높음", "High"],
        suspected: ["의심", "Suspected"], abstain: ["판정 보류", "Undecided"],
      };
      const OV_AGENT_ROLLOUT = {
        shadow: ["관찰 단계", "Observe only"], promoted: ["운영 적용", "Applied"],
        overridden_false_positive: ["오탐으로 제외", "Excluded as false positive"],
        approved_internal_endpoint: ["승인된 내부 엔드포인트", "Approved internal endpoint"],
      };
      function ovAgentConfidenceLabel(raw, isEn) {
        const hit = OV_AGENT_CONFIDENCE[String(raw || "abstain").toLowerCase()];
        return hit ? hit[isEn ? 1 : 0] : String(raw);
      }
      function ovAgentRolloutLabel(raw, isEn) {
        const hit = OV_AGENT_ROLLOUT[String(raw || "shadow").toLowerCase()];
        return hit ? hit[isEn ? 1 : 0] : String(raw);
      }
      /* Calls and loops come from Log Analytics. Without that telemetry the profile stores 0, which
         means nobody measured it, not that the agent was idle. */
      function ovAgentBehaviorMeasured(ap) {
        const calls = ap && ap.behavior && typeof ap.behavior === "object" ? ap.behavior.call_count : undefined;
        if (typeof calls !== "number") return false;
        if (calls > 0) return true;
        const gaps = Array.isArray(ap.blind_spots) ? ap.blind_spots.map(String) : [];
        return !gaps.some((g) => g === "inventory_only_awaiting_log_analytics_delta"
          || g === "stale_telemetry_delta_expired" || g === "unobserved_surface:app_dependencies");
      }
      function ovAgentBehaviorText(ap, isEn) {
        if (!ovAgentBehaviorMeasured(ap)) return isEn ? "Not measured (no call telemetry)" : "미측정 (호출 기록 미수집)";
        const beh = ap.behavior;
        const calls = beh.call_count.toLocaleString();
        const loop = typeof beh.max_loop_depth === "number" ? beh.max_loop_depth : null;
        const saw = beh.sawtooth_detected ? (isEn ? " · sawtooth detected" : " · 톱니파 감지") : "";
        return isEn
          ? `${calls} calls · max loop ${loop === null ? "not measured" : loop}${saw}`
          : `${calls}호출 · 최대 루프 ${loop === null ? "미측정" : `${loop}회`}${saw}`;
      }
      function ovAgentNoFindingText(ap, isEn) {
        const undecided = String((ap && ap.confidence) || "abstain").toLowerCase() === "abstain";
        if (undecided || !ovAgentBehaviorMeasured(ap)) return isEn ? "Not assessed" : "미판정";
        return isEn ? "No active findings (observed)" : "이상 없음 (관측 유지)";
      }
      // </ov-agent-profile>

      const ovResStateText = (r) => ovResTx(...ovResState(r).text);
      const ovResBadge = (r) => window.FdaiParts.badge(ovResStateText(r), ovResState(r).tone);

      function ovResTypeText(r) {
        const raw = String((r && (r.resource_type || r.type)) || "").trim();
        const known = OV_RES_TYPES[raw.toLowerCase()];
        if (known) return ovResTx(...known);
        const ko = ovHumanize.resourceType(raw).replace(/\s*\([^)]*\)$/, "");
        const kind = ovResTx(ko, window.fdaiV1I18n?.translate?.(ko) || ko);
        return window.fdaiProducts?.withProduct(kind, r?.id) ?? kind;
      }

      /** Text of the chosen reading of the state. "" when this reading was not collected. */
      function ovResLensText(r, lens = resState.lens) {
        const axes = (r && r.axes) || {};
        if (lens === "resource") return ovResTypeText(r);
        if (lens === "observation") return r.updated_at ? ovHumanize.timestamp(r.updated_at) : "";
        if (lens === "serving") return "";
        if (lens === "availability") return axes.availability === "중지됨" ? ovResTx("중지됨", "Stopped") : "";
        if (lens === "provisioning" && axes.provisioning === "정상 완료") return ovResTx("배포 완료", "Deployed");
        if (axes.provisioning === "실행 중") return ovResTx("실행 중", "Running");
        return ovResStateText(r);
      }
      const ovResLensCell = (r) => ovResLensText(r) || ovResTx("미측정", "Not measured");

      function ovResTags(r) {
        const rank = (k) => (/^(workload|benchmark|env|fdai:workload|fdai:env|fdai:purpose|fdai:layer|purpose|owner)$/i.test(k) ? 0 : /^fdai:/i.test(k) ? 1 : 2);
        return Object.entries(r && r.tags && typeof r.tags === "object" ? r.tags : {})
          .filter(([k, v]) => !/^aks-managed-/i.test(k) && v !== "[REDACTED]")
          .sort(([a], [b]) => rank(a) - rank(b))
          // A whole JSON text that Azure stored as the name of one tag: say so, and do not cut it into pieces.
          .map(([k, v]) => (/^\s*[{[]/.test(k) ? ovResTx(`잘못 입력된 태그 ${k}`, `Wrongly entered tag ${k}`) : `${k}=${v}`));
      }
      const ovResSub = (r) => (r.subscription_id ? window.FdaiParts?.where.nameOf(r.subscription_id) || ovHumanize.shortSub(`sub-${String(r.subscription_id).slice(0, 8)}`) : "");
      const ovResGroup = (r) => {
        const m = String(r.id || "").match(/\/resource-?groups?\/([^/]+)/i);
        return m || !/^(구독 최상위|기본 그룹)$/.test(r.rg || "") ? r.rg || (m && m[1]) || "" : "";
      };
      const ovResDay = (iso) => ovHumanize.timestamp(iso).replace(/,?\s+\d{1,2}:\d{2}(:\d{2})?$/, "");
      const ovResPlace = (r) => (!r.location || /^(global|전역)$/i.test(r.location) ? ovResTx("전역", "Global") : window.FdaiParts.region(r.location));

      /* ---- Detail panel ---- */
      let resRulesRead = { at: 0, sub: "", answer: null };
      /** Results by rule for the last 30 days. Read once and kept for five minutes. */
      function ovResReadRules() {
        if (!resRulesRead.answer || Date.now() - resRulesRead.at > 300000) {
          const answer = window.FdaiParts.fetchJson("/api/v1/overview/outcomes?period=30d&metric=auto-resolution").then((v) => (v.data || v).rule_outcomes || []);
          resRulesRead = { at: Date.now(), answer };
          answer.catch(() => { resRulesRead = { at: 0, answer: null }; });
        }
        return resRulesRead.answer;
      }

      const OV_RES_SAY = {
        live: ["마지막으로 읽은 배포 상태는 정상입니다.", "The last deployment state read is normal."],
        running: ["지금 실행 중입니다.", "It is running now."],
        sre: ["Azure가 이 리소스의 상태가 나빠졌다고 알렸습니다.", "Azure reported that this resource is degraded."],
        failed: ["Azure가 이 리소스에 마지막으로 한 작업이 실패했습니다. 생성, 변경, 삭제 중 무엇이었는지는 기록되지 않았습니다.", "The last operation of Azure on this resource failed. It was not recorded whether this was a creation, a change or a deletion."],
        sec: ["보안 점검이 필요한 상태로 기록되었습니다.", "It is recorded as needing a security check."],
        stopped: ["중지된 상태입니다. 이 리소스를 쓰는 서비스는 응답하지 않습니다.", "It is stopped. Services that use it do not answer."],
        delayed: ["Azure에서 상태를 한동안 읽지 못했습니다. 지금 상태는 마지막으로 읽은 것과 다를 수 있습니다.", "The state could not be read from Azure for a while. It may have changed since the last read."],
        stateless: ["이 유형은 Azure가 상태를 알려 주지 않아, 있는지만 확인합니다.", "Azure gives no state for this type. FDAI only checks that it exists."],
        uncollected: ["실행 상태를 불러오지 못했습니다. 정상으로 판단하지 않습니다.", "Its running state was not read. FDAI does not call it normal."],
        moving: ["Azure가 이 리소스를 바꾸고 있거나, 하던 작업이 취소되었습니다.", "Azure is changing this resource, or its last operation was canceled."],
        other: ["Azure가 알린 상태를 정상인지 판단하지 못했습니다.", "FDAI cannot tell whether the state Azure reported is normal."],
      };
      const OV_RES_TODO = {
        sre: ["Azure Portal에서 상태가 나빠진 원인을 확인하세요.", "Find the cause in the Azure portal."],
        failed: ["Azure Portal의 활동 로그에서 어떤 작업이 왜 실패했는지 확인하세요.", "Check in the activity log of the Azure portal which operation failed and why."],
        sec: ["Azure Portal에서 보안 설정을 확인하고, 관련 장애가 있는지 보세요.", "Check its security settings in the Azure portal and look for related incidents."],
        stopped: ["의도한 중지인지 확인하세요. 아니라면 Azure Portal에서 다시 시작하세요.", "Check that it was stopped on purpose. If not, start it in the Azure portal."],
        delayed: ["수집 설정에서 이 구독을 읽지 못하는 이유를 확인하세요.", "Check in the collection settings why this subscription cannot be read."],
        uncollected: ["수집기가 이 구독을 읽을 권한이 있는지 확인하세요.", "Check that the collector may read this subscription."],
        moving: ["작업이 끝나면 이 화면의 상태가 저절로 바뀝니다.", "The state on this screen changes by itself when the operation ends."],
        other: ["Azure Portal에서 상태를 확인하세요.", "Check the state in the Azure portal."],
      };

      /** Facts about an AI agent or a GPU model server found on this resource. */
      function ovResAgentSection(r, refs) {
        const isEn = ovLlmIsEn();
        const [ap, gp] = [r.agent_profile, r.self_hosted_llm_profile].map((v) => (v && typeof v === "object" ? v : null));
        if (!ap && !gp) return null;
        const facts = [];
        const found = [...(ap?.findings || []), ...(gp?.findings || [])];
        if (ap) {
          const undecided = String(ap.confidence || "abstain").toLowerCase() === "abstain";
          facts.push([ovResTx("AI 에이전트 여부", "Is an AI agent"), undecided
            ? ovResTx("판단하지 못함", "Undecided")
            : `${ovAgentConfidenceLabel(ap.confidence, isEn)}${typeof ap.score === "number" ? ` (${ap.score})` : ""} · ${ovAgentRolloutLabel(ap.rollout_mode, isEn)}`]);
          const hosts = (Array.isArray(ap.target_endpoints) ? ap.target_endpoints : []).map((e) => `${e.host_or_resource_ref || ""}${e.port ? `:${e.port}` : ""}`).filter(Boolean);
          facts.push([ovResTx("호출하는 AI 모델", "AI models it calls"), hosts.join(", ") || null, ovResTx("호출 대상을 찾지 못했습니다", "no target was found")]);
          facts.push([ovResTx("최근 24시간 호출", "Calls in 24 hours"), ovAgentBehaviorText(ap, isEn)]);
        }
        if (gp) {
          facts.push([ovResTx("GPU 모델 서버", "GPU model server"), [gp.serving_engine, gp.provider_sku].filter((v) => v && v !== "unknown").join(" · ") || null, ovResTx("종류를 알 수 없습니다", "its kind is unknown")]);
          facts.push([ovResTx("모델", "Models"), (gp.model_hints || []).join(", ") || null, ovResTx("모델 이름이 드러나지 않습니다", "the model name is not visible")]);
          facts.push([ovResTx("사용 승인", "Approved for use"), gp.approved ? ovResTx("승인됨", "Yes") : ovResTx("승인 안 됨", "No")]);
          facts.push([ovResTx("연결된 에이전트", "Agents that use it"), typeof gp.dependent_agent_count === "number" ? ovResCount(gp.dependent_agent_count) : null]);
          if (gp.is_spof) facts.push([ovResTx("단일 장애 지점", "Single point of failure"), ovResTx("맞음", "Yes")]);
          if (gp.is_idle_gpu) facts.push([ovResTx("쓰지 않는 GPU", "Unused GPU"), ovResTx("맞음", "Yes")]);
          if ((gp.exposed_ports || []).length) refs.push([ovResTx("열린 포트", "Open ports"), gp.exposed_ports.join(", ")]);
        }
        facts.push([ovResTx("발견한 문제", "Problems found"), found.length ? ovResCount(found.length) : ap ? ovAgentNoFindingText(ap, isEn) : ovResTx("없음", "None")]);
        if (found.length) refs.push([ovResTx("AI 점검 코드", "AI check codes"), found.map((f) => f && f.code).filter(Boolean).join(", ")]);
        return { title: ovResTx("AI 에이전트 점검", "AI agent check"), facts };
      }

      /** What the detail panel says about a record. The same fields are drawn again when the record changed. */
      function ovResView(r) {
        const st = ovResState(r);
        const lastRead = ovResLastRead(r);
        const id = String(r.id || "");
        const name = String(r.name || id);
        const [type, group] = [ovResTypeText(r), ovResGroup(r)];
        const isGroup = /^resource-group$/i.test(r.resource_type || "");
        const isIdentity = /^managed-identity$/i.test(r.resource_type || "");
        const refs = [[ovResTx("리소스 ID", "Resource ID"), id], [ovResTx("Azure 유형", "Azure type"), r.type || r.resource_type]];
        const portal = ovResPortalUrl(r);
        const link = ovBuildItemUrl("resources", id);
        const links = [
          ...(portal ? [{ label: ovResTx("Azure Portal에서 열기", "Open in the Azure portal"), href: portal }] : []),
          ...(st.key === "uncollected" ? [{ label: ovResTx("수집기 복구", "Repair the collector"), href: "/settings/integrations" }] : []),
          // The incident list is searched by resource name; a resource id is not an incident id.
          { label: ovResTx("관련 장애 찾기", "Find related incidents"), href: ovBuildItemUrl("incidents", "", { q: name }) },
          ...(ovPanelOff("ontology") ? [] : [{ label: ovResTx("연관 리소스 관계도", "Map of related resources"), href: ovBuildItemUrl("ontology", id) }]),
          { label: ovResTx("감사 기록에서 이력 보기", "History in the audit record"), href: ovBuildItemUrl("audit", id) },
          { label: ovResTx("고유 링크 복사", "Copy the link"), onClick: () => window.fdaiCopyText?.(new URL(link, location.origin).toString(), ovResTx("리소스 링크", "Resource link")) },
          { label: ovResTx("체크리스트에 추가", "Add to the checklist"), onClick: () => ovAddChecklistItem(ovResTx(`[리소스] ${name} 확인 (${ovResStateText(r)})`, `[Resource] Check ${name} (${ovResStateText(r)})`), link) },
        ];
        const next = (text) => ({ text, links });
        const agent = ovResAgentSection(r, refs);
        const checked = r.checked_at || "";
        return {
          id,
          title: name,
          badge: { text: ovResStateText(r), tone: st.tone },
          summary: [ovResTx(...OV_RES_SAY[st.key === "live" && r.axes?.provisioning === "실행 중" ? "running" : st.key])],
          targets: [{ name, icon: r.icon, sub: [type, isGroup ? "" : group].filter(Boolean).join(" · ") }],
          facts: [
            [ovResTx("유형", "Type"), type],
            [ovResTx("상태", "State"), st.key === "delayed" ? (lastRead ? ovResTx(`${lastRead[0]} (마지막으로 읽은 값)`, `${lastRead[1]} (last read)`) : null) : ovResLensText(r, "provisioning"), ovResTx("이 유형은 상태를 알려 주지 않거나 아직 읽지 못했습니다", "this type reports no state, or it was not read yet")],
            [OV_RES_CHECKED(), checked ? ovHumanize.timestamp(checked) : null, ovResTx("확인한 시각이 기록되지 않았습니다", "the time was not recorded")],
            [ovResTx("리소스 그룹", "Resource group"), isGroup ? null : group, ovResTx("리소스 그룹에 속하지 않습니다", "it belongs to no group")],
            [ovResTx("구독", "Subscription"), ovResSub(r), ovResTx("구독이 기록되지 않았습니다", "the subscription was not recorded")],
            [ovResTx("위치", "Location"), ovResPlace(r)],
            [ovResTx("마지막 변경 감지", "Last change seen"), r.updated_at ? `${ovHumanize.timestamp(r.updated_at)}${r.revision ? ovResTx(` (모두 ${fmtNum(r.revision)}회)`, ` (${fmtNum(r.revision)} in total)`) : ""}` : null, ovResTx("변경 시각이 기록되지 않았습니다", "the time was not recorded")],
            [ovResTx("태그", "Tags"), ovResTags(r).join(" · ") || null, ovResTx("태그가 없습니다", "it has no tags")],
            [ovResTx("가용성", "Availability"), ovResLensText(r, "availability") || null, ovResTx("아직 수집하지 않는 값입니다", "FDAI does not collect it yet")],
            [ovResTx("서비스 응답", "Service response"), null, ovResTx("아직 수집하지 않는 값입니다", "FDAI does not collect it yet")],
          ].filter(([, v], i) => !(isGroup && i === 3 && !v)),
          checked: { label: OV_RES_CHECKED(), at: checked },
          sections: agent ? [agent] : [],
          next: OV_RES_TODO[st.key] ? next(ovResTx(...OV_RES_TODO[st.key])) : next(ovResTx("할 일은 없습니다.", "Nothing needs to be done.")),
          refs,
          context: { entity_kind: "azure_resource", resource_id: id, resource_type: r.resource_type || "", status: r.status || "" },
        };
      }
      const OV_RES_CHECKED = () => ovResTx("마지막 상태 확인", "State last read");

      /** The record as it is stored now. null when it is gone. */
      async function ovResReadOne(id) {
        const got = await window.FdaiParts.fetchJson(ovLinkedResourceSearchUrl(id));
        return ovFindLinkedResource((got.data || got).items, id);
      }

      function ovResOpen(r, trigger) {
        const view = ovResView(r);
        const { id } = view;
        const isIdentity = /^managed-identity$/i.test(r.resource_type || "");
        let [record, loaded] = [r, null];
        // What was read later stays below the state, also when the state changes.
        const withLoaded = (now) => (loaded ? {
          ...now,
          sections: now.sections.concat(loaded.sections),
          next: loaded.broken && !OV_RES_TODO[ovResState(record).key] ? { ...now.next, text: ovResTx("아래 규칙을 열어 어떤 설정을 고쳐야 하는지 확인하세요.", "Open the rules below to see which settings to correct.") } : now.next,
        } : now);
        const opened = window.FdaiParts.drawer.open({
          ...view,
          pending: [...window.FdaiRights.pending(isIdentity), ovResTx("지키지 않는 규칙", "Rules it breaks")],
          load: async () => {
            const [rights, rules] = await Promise.all([window.FdaiRights.sections(id, { identity: isIdentity }), ovResReadRules()]);
            const broken = ovResBrokenRules(rules, id);
            loaded = {
              broken: broken.length,
              sections: [...rights, {
                title: ovResTx("지키지 않는 규칙", "Rules it breaks"),
                count: broken.length ? ovResCount(broken.length) : "",
                list: broken.map((o) => ({ name: ovOutRuleName(o), sub: ovOutTx(ovOutDomain(o).ko, ovOutDomain(o).en), href: ovBuildItemUrl("operating-outcomes", o.id) })),
                empty: ovResTx("최근 30일 점검에서 어긴 규칙이 없습니다.", "It broke no rule in the checks of the last 30 days."),
              }],
            };
            return { sections: loaded.sections, next: withLoaded(ovResView(record)).next };
          },
          again: async () => {
            const now = await ovResReadOne(id);
            if (!now) return { badge: { text: ovResTx("찾을 수 없음", "Not found"), tone: "neutral" }, summary: [ovResTx("이 리소스는 지금 목록에 없습니다. 지워졌거나 관측 범위에서 빠졌습니다.", "This resource is no longer in the list. It was deleted or left the observed scope.")], next: null };
            const same = JSON.stringify({ ...now, checked_at: "" }) === JSON.stringify({ ...record, checked_at: "" });
            if (same && now.status !== "delayed") return null;
            record = now;
            const { id: _id, title: _title, refs: _refs, ...rest } = withLoaded(ovResView(now));
            return rest;
          },
        }, trigger);
        resMap.picking += 1; // a slower answer must not replace this resource
        ovResMarkPicked(id);
        return opened;
      }

      /* ---- Data of the screen: the page of the list, the groups of the map, the problems ---- */
      const RES_BANDS_PAGE = 20;
      const RES_BAND_ITEMS = 24;
      const resBands = new Map();
      const resBandOpen = new Map();
      let resBandsShown = RES_BANDS_PAGE;
      let resEpoch = 0;
      let resProblems = { sig: "", items: null, failed: false };

      function ovResUrl(changes) {
        const url = new URL(endpointForPanel("resources"), location.origin);
        ["sort", "dir"].forEach((k) => url.searchParams.delete(k));
        Object.entries(changes).forEach(([k, v]) => (v === null ? url.searchParams.delete(k) : url.searchParams.set(k, String(v))));
        return url.pathname + url.search;
      }
      const ovResRead = (changes) => window.FdaiParts.fetchJson(ovResUrl(changes)).then((v) => v.data || v);

      function ovResFind(id) {
        const pools = [liveResState.items, resProblems.items, ...[...resBands.values()].map((b) => b.items)];
        for (const pool of pools) {
          const hit = Array.isArray(pool) && pool.find((r) => r && r.id === id);
          if (hit) return hit;
        }
        return null;
      }

      /* At most four groups are read at the same time, also when all of them are opened. */
      const resQueue = [];
      let resReading = 0;
      function ovResQueue(job) {
        resQueue.push(job);
        const step = () => {
          if (resReading >= 4 || !resQueue.length) return;
          resReading += 1;
          resQueue.shift()().finally(() => { resReading -= 1; step(); });
        };
        step();
      }

      const ovResBandKey = (name) => String(name || "").toLowerCase();
      const ovResBandParam = (name) => name || "none.";

      function ovResLoadBand(name, want) {
        const key = ovResBandKey(name);
        const sig = ovResUrl({ rg: ovResBandParam(name), limit: null, offset: null });
        const st = resBands.get(key);
        const limit = Math.max(want || RES_BAND_ITEMS, st && st.sig === sig ? st.items.length : 0);
        if (st && st.sig === sig && st.epoch === resEpoch && (st.busy || st.failed || st.limit >= limit)) return;
        const next = { sig, epoch: resEpoch, limit, busy: true, failed: false, items: st && st.sig === sig ? st.items : [], total: st && st.sig === sig ? st.total : null };
        resBands.set(key, next);
        ovResQueue(async () => {
          try {
            const items = [];
            let total = 0;
            do {
              const page = await ovResRead({ rg: ovResBandParam(name), limit: Math.min(200, limit - items.length), offset: items.length });
              total = Number(page.filtered_count) || 0;
              if (!page.items || !page.items.length) break;
              items.push(...page.items);
            } while (items.length < Math.min(limit, total));
            Object.assign(next, { items, total, busy: false });
          } catch (_e) {
            Object.assign(next, { busy: false, failed: true });
          }
          if (resBands.get(key) !== next) return;
          const node = [...document.querySelectorAll("#ovResClusterPane details[data-res-band]")].find((d) => d.dataset.resBand === key);
          if (node && node.open) ovResKeepFocus(() => ovResFillBand(node, name));
        });
      }

      /** Redraws a part of the screen without taking the keyboard focus from the resource it is on. */
      function ovResKeepFocus(draw) {
        const held = document.activeElement?.closest?.("#ovResourceWorkbench [data-res-select], #ovResourceWorkbench summary");
        const id = held?.getAttribute("data-res-select");
        const band = held?.closest("details[data-res-band]")?.dataset.resBand;
        draw();
        if (!held || held.isConnected) return;
        const again = id ? [...document.querySelectorAll("#ovResourceWorkbench [data-res-select]")].find((n) => n.getAttribute("data-res-select") === id)
          : [...document.querySelectorAll("#ovResClusterPane details[data-res-band]")].find((d) => d.dataset.resBand === band)?.querySelector("summary");
        again?.focus({ preventScroll: true });
      }

      function ovResTile(r) {
        const st = ovResState(r);
        const chip = createEl("button", "ov-res-chip");
        chip.type = "button";
        chip.setAttribute("data-action-surface", "none");
        chip.setAttribute("aria-haspopup", "dialog");
        chip.setAttribute("data-res-select", r.id);
        const ico = createEl("img", "ov-az-ico");
        ico.src = safeRouteHref(r.icon, "/azure-icons/resource-graph.svg");
        ico.alt = "";
        const copy = createEl("span", "ov-res-chip-copy");
        const name = createEl("span", "ov-res-chip-name", r.name || r.id);
        name.setAttribute("data-ut-trunc", r.name || r.id);
        copy.append(name, createEl("span", "ov-res-chip-meta", ovResLensCell(r)));
        const row = createEl("span", "ov-icon-row");
        row.append(ico, copy);
        chip.append(row, st.problem || st.key === "moving" ? ovResBadge(r) : ovResDot(r));
        return chip;
      }
      function ovResDot(r) {
        const st = ovResState(r);
        const wrap = createEl("span", `ov-res-status-dot is-${st.tone}`);
        wrap.append(createEl("i"), document.createTextNode(ovResStateText(r)));
        return wrap;
      }

      function ovResFillBand(node, name) {
        ovResLoadBand(name);
        const st = resBands.get(ovResBandKey(name));
        const parts = window.FdaiParts;
        const body = createEl("div", "ov-res-band-body");
        if (st.failed) body.append(parts.state("error", { onRetry: () => { resBands.delete(ovResBandKey(name)); ovResFillBand(node, name); } }));
        else if (!st.items.length) body.append(st.busy ? parts.loading(2) : parts.state("empty", { title: ovResTx("이 그룹에는 조건에 맞는 리소스가 없습니다.", "No resource of this group matches.") }));
        else {
          const grid = createEl("div", "ov-res-chip-grid");
          grid.append(...st.items.map(ovResTile));
          body.append(grid);
          const left = st.total - st.items.length;
          if (left > 0) {
            const step = Math.min(left, 100);
            const more = createEl("button", "fp-more", ovResTx(`${fmtNum(step)}개 더 보기 (남은 ${fmtNum(left)}개)`, `Show ${fmtNum(step)} more (${fmtNum(left)} left)`));
            more.type = "button";
            more.disabled = st.busy;
            more.addEventListener("click", () => {
              more.disabled = true;
              more.textContent = ovResTx("불러오는 중", "Loading");
              ovResLoadBand(name, st.items.length + step);
            });
            body.append(more);
          }
        }
        node.querySelector(".ov-res-band-body")?.remove();
        node.append(body);
      }

      function ovResBandNode(band, isOpen) {
        const node = createEl("details", "ov-res-band");
        node.dataset.resBand = ovResBandKey(band.name);
        const head = createEl("summary", "ov-res-band-head");
        const ico = createEl("img", "ov-az-ico");
        ico.src = band.name ? "/azure-icons/resource-groups.svg" : "/azure-icons/subscriptions.svg";
        ico.alt = "";
        const title = createEl("span", "ov-res-band-name", band.name || ovResTx("리소스 그룹에 속하지 않은 리소스", "Resources outside a group"));
        title.setAttribute("data-ut-trunc", title.textContent);
        const left = createEl("span", "ov-icon-row");
        const chev = createEl("i", "fp-chev");
        chev.setAttribute("aria-hidden", "true");
        left.append(chev, ico, title);
        const subs = (band.scopes || []).map((s) => window.FdaiParts.where.subscription(s)).filter(Boolean);
        if (subs.length) left.append(createEl("span", "fp-count", subs.length > 2 ? ovResTx(`${subs[0]} 외 ${fmtNum(subs.length - 1)}개 구독`, `${subs[0]} and ${fmtNum(subs.length - 1)} more subscriptions`) : subs.join(", ")));
        const right = createEl("span", "ov-res-band-end");
        if (band.problems) right.append(window.FdaiParts.badge(ovResTx(`문제 ${fmtNum(band.problems)}개`, `${fmtNum(band.problems)} ${band.problems === 1 ? "problem" : "problems"}`), "sre"));
        right.append(createEl("span", "fp-count", ovResCount(band.count)));
        head.append(left, right);
        node.append(head);
        node.open = isOpen;
        if (isOpen) ovResFillBand(node, band.name);
        node.addEventListener("toggle", () => {
          const was = resBandOpen.get(node.dataset.resBand);
          if (was === node.open || (was === undefined && node.open === isOpen)) return;
          resBandOpen.set(node.dataset.resBand, node.open);
          if (node.open) ovResFillBand(node, band.name);
          else node.querySelector(".ov-res-band-body")?.remove();
        });
        return node;
      }

      const ovResAllBands = () => (Array.isArray(liveResState.facets?.bands) ? liveResState.facets.bands : []);

      function ovResDrawBands(host) {
        const all = ovResAllBands();
        if (!all.length) return host.replaceChildren(window.FdaiParts.state("unavailable", { onRetry: () => hydrateActivePanel("resources", { force: true }) }));
        const nodes = all.slice(0, resBandsShown).map((band, i) => ovResBandNode(band, resBandOpen.get(ovResBandKey(band.name)) ?? i === 0));
        const left = all.length - nodes.length;
        if (left > 0) {
          const step = Math.min(left, RES_BANDS_PAGE);
          const more = createEl("button", "fp-more", ovResTx(`리소스 그룹 ${fmtNum(step)}개 더 보기 (남은 ${fmtNum(left)}개)`, `Show ${fmtNum(step)} more groups (${fmtNum(left)} left)`));
          more.type = "button";
          more.addEventListener("click", () => {
            const at = resBandsShown;
            resBandsShown += RES_BANDS_PAGE;
            ovResDrawBands(host);
            host.querySelectorAll("details[data-res-band] > summary")[at]?.focus();
          });
          nodes.push(more);
        }
        return host.replaceChildren(...nodes);
      }

      function ovResDrawHex(hexPane, items) {
        const wall = createEl("div", "ov-hex-wall");
        wall.setAttribute("role", "group");
        wall.setAttribute("aria-label", ovResTx("육각 타일 리소스 상태 맵", "Resource states as tiles"));
        const rank = { sec: 0, failed: 1, sre: 1, delayed: 2, moving: 2, stopped: 3, uncollected: 4, other: 4, live: 5, stateless: 6 };
        const orderedHex = [...items].sort((a, b) => rank[ovResState(a).key] - rank[ovResState(b).key]);
        const isCompact = window.innerWidth <= 640;
        const hexW = isCompact ? 86 : 104;
        const hexH = isCompact ? 100 : 120;
        const gap = isCompact ? 3 : 4;
        const dx = hexW + gap;
        const dy = hexH * 0.75 + gap * 0.866;
        const vpBoundW = Math.max(hexW * 2 + gap, window.innerWidth - (isCompact ? 48 : 120));
        const measuredW = hexPane.clientWidth || hexPane.parentElement?.clientWidth || vpBoundW;
        const availW = Math.max(hexW * 2 + gap, Math.min(measuredW, vpBoundW) - 24);
        const maxColsAcross = Math.max(2, Math.floor((availW + gap) / dx));
        const maxHalfSpan = Math.max(0.6, (maxColsAcross - 1) / 2);
        hexLastCols = maxColsAcross;

        // Generate pointy-top axial spiral coordinates (q, r) packed outward from center (0,0)
        // constrained to container horizontal span so clusters form true honeycombs instead of single rows.
        const dirs = [[1, 0], [0, 1], [-1, 1], [-1, 0], [0, -1], [1, -1]];
        const coords = [];
        const visited = new Set();
        const tryPush = (q, r) => {
          const key = `${q},${r}`;
          if (visited.has(key)) return;
          const xUnits = q + r * 0.5;
          if (Math.abs(xUnits) > maxHalfSpan + 0.05) return;
          visited.add(key);
          const hexRing = Math.max(Math.abs(q), Math.abs(r), Math.abs(q + r));
          coords.push({ q, r, ring: hexRing, x: xUnits * dx, y: r * dy });
        };
        tryPush(0, 0);
        for (let ring = 1; coords.length < orderedHex.length && ring <= 40; ring += 1) {
          let q = 0;
          let r = -ring;
          for (let d = 0; d < 6 && coords.length < orderedHex.length; d += 1) {
            for (let s = 0; s < ring && coords.length < orderedHex.length; s += 1) {
              tryPush(q, r);
              q += dirs[d][0];
              r += dirs[d][1];
            }
          }
        }

        let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
        coords.forEach((c) => {
          if (c.x < minX) minX = c.x;
          if (c.x > maxX) maxX = c.x;
          if (c.y < minY) minY = c.y;
          if (c.y > maxY) maxY = c.y;
        });
        const stageW = Math.max(hexW, Math.ceil(maxX - minX + hexW));
        const stageH = Math.max(hexH, Math.ceil(maxY - minY + hexH));
        const stage = createEl("div", "ov-hex-stage");
        stage.style.width = `${stageW}px`;
        stage.style.height = `${stageH}px`;

        orderedHex.forEach((r, i) => {
          const pt = coords[i];
          if (!pt) return;
          const st = ovResState(r);
          const tile = createEl("button", `ov-hex-tile${["uncollected", "stateless", "stopped", "other"].includes(st.key) ? " is-uncollected" : ""}`);
          tile.type = "button";
          tile.style.left = `${Math.round(pt.x - minX)}px`;
          tile.style.top = `${Math.round(pt.y - minY)}px`;
          tile.setAttribute("data-action-surface", "none");
          tile.setAttribute("aria-haspopup", "dialog");
          tile.setAttribute("data-res-select", r.id);
          tile.setAttribute("data-hex-q", String(pt.q));
          tile.setAttribute("data-hex-r", String(pt.r));
          tile.setAttribute("data-hex-ring", String(pt.ring || 0));
          tile.setAttribute("data-hex-tone", st.tone === "neutral" ? "auto" : st.tone);
          tile.setAttribute("tabindex", i === 0 ? "0" : "-1");
          tile.setAttribute("aria-label", [r.name || r.id, ovResTypeText(r), ovResStateText(r)].join(", "));
          tile.setAttribute("data-ut-title", r.name || r.id);
          tile.setAttribute("data-ut-val", ovResStateText(r));
          tile.setAttribute("data-ut-body", [ovResTypeText(r), resState.lens === "resource" ? "" : ovResLensCell(r)].filter(Boolean).join(" · "));
          tile.setAttribute("data-ut-meta", ovResGroup(r));
          const ico = createEl("img", "ov-az-ico-lg");
          ico.src = safeRouteHref(r.icon, "/azure-icons/resource-graph.svg");
          ico.alt = "";
          tile.append(ico, createEl("span", "ov-hex-tile-name", r.name || r.id), ovResDot(r));
          stage.append(tile);
        });
        wall.append(stage);
        hexPane.replaceChildren(wall);
      }

      const OV_RES_LENS = {
        resource: ["유형", "Type"], operation: ["운영 상태", "Running state"], provisioning: ["배포 상태", "Deployment"],
        serving: ["서비스 응답", "Service response"], availability: ["가용성", "Availability"], observation: ["마지막 변경 감지", "Last change seen"],
      };
      function ovResDrawList(host, items) {
        const lens = OV_RES_LENS[resState.lens] || OV_RES_LENS.resource;
        const tbl = createEl("table", "cs-table");
        tbl.id = "tbl-ov-resources";
        tbl.setAttribute("data-sortable", "");
        const htr = document.createElement("tr");
        [
          ["name", ovResTx("리소스", "Resource")],
          [{ resource: "type", observation: "changed" }[resState.lens] || "axis", ovResTx(...lens)],
          ["scope", ovResTx("구독", "Subscription")],
          ["rg", ovResTx("리소스 그룹", "Resource group")],
          ["tags", ovResTx("위치 · 태그", "Location and tags")],
          ["status", ovResTx("상태", "State")],
        ].forEach(([key, label]) => {
          const th = createEl("th", "", label);
          th.setAttribute("scope", "col");
          th.setAttribute("data-sort-key", key);
          if (liveResState.sort?.key === key) th.setAttribute("aria-sort", liveResState.sort.dir);
          htr.append(th);
        });
        const thead = document.createElement("thead");
        thead.append(htr);
        // The table shows one page, so the server orders the whole list and returns the first page.
        tbl.addEventListener("fdai:sort", (ev) => {
          ev.preventDefault();
          liveResState.sort = { key: ev.detail.key, dir: ev.detail.dir };
          // The address keeps the page number, and it would bring the old page back.
          liveResState.offset = 0;
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        });
        const tbody = document.createElement("tbody");
        items.forEach((r) => {
          const tr = document.createElement("tr");
          tr.setAttribute("data-res-select", r.id);
          window.FdaiParts.drawer.bindRow(tr, () => ovResOpen(r, tr));
          const place = createEl("td", "", ovResPlace(r));
          const tags = ovResTags(r).slice(0, 2);
          if (tags.length) place.append(createEl("small", "ov-res-tags", tags.map((t) => t.replace(/^(잘못 입력된 태그|Wrongly entered tag) .*$/s, "$1")).join(" · ")));
          const name = createEl("td", "cell-strong");
          name.append(window.FdaiParts.resource({ name: r.name || r.id, icon: r.icon }));
          const state = document.createElement("td");
          state.append(ovResBadge(r));
          tr.append(name, createEl("td", "", ovResLensCell(r)), createEl("td", "ov-num-cell", ovResSub(r) || ovResTx("기록 없음", "No record")), createEl("td", "", ovResGroup(r) || ovResTx("그룹 없음", "No group")), place, state);
          tbody.append(tr);
        });
        tbl.append(thead, tbody);
        host.replaceChildren(tbl);
        document.querySelectorAll("#ovResourceWorkbench .fdai-col-picker-wrap").forEach((n) => n.remove());
        window.fdaiV1Table?.initSortable(tbl);
        window.fdaiAttachColumnPicker?.(tbl, "overview:resources", document.getElementById("ovResTableTools"));
        if (resState.query) window.fdaiHighlightText?.(tbody, resState.query);
      }

      function ovResEmpty() {
        const parts = window.FdaiParts;
        const nothing = !liveResState.totalCount;
        const box = parts.state("empty", nothing
          ? { title: ovResTx("아직 수집한 리소스가 없습니다.", "No resources have been collected yet."), text: ovResTx("관측 범위에 구독이 연결되어 있는지 확인하세요.", "Check that a subscription is connected.") }
          : { title: ovResTx("조건에 맞는 리소스가 없습니다.", "No resource matches."), text: ovResTx(`수집한 리소스는 모두 ${fmtNum(liveResState.totalCount)}개입니다.`, `${fmtNum(liveResState.totalCount)} resources were collected in total.`) });
        const acts = createEl("div", "fp-toolbar");
        if (!nothing) acts.append(parts.button({ label: ovResTx("필터 초기화", "Reset the filters"), kind: "main", onClick: () => resetResourceFiltersWithUndo() }));
        acts.append(parts.button({ label: ovResTx("관측 범위 확인", "Check the scope"), href: "/settings/scope" }));
        box.append(acts);
        ovResRightsOf(resState.query, box);
        return box;
      }

      /** An ID that is no resource may belong to someone with rights: `box` then says who and which. */
      function ovResRightsOf(query, box) {
        const rights = window.FdaiRights;
        if (!/^[0-9a-f-]{36}$/i.test(String(query || "").trim())) return;
        rights.load().then(() => {
          const found = rights.byId(query);
          if (!found.length || !box.isConnected) return;
          const parts = window.FdaiParts;
          const list = parts.list(found.map((r) => {
            const mark = rights.badgeOf(r);
            return {
              badge: mark ? parts.badge(mark.text, mark.tone) : null,
              title: parts.resource({ name: rights.titleOf(r), icon: rights.iconOf(r) }),
              sub: rights.scopeOf(r),
              onOpen: (node) => rights.open(r, node),
            };
          }), { page: 10 });
          const head = createEl("div", "ov-res-side-head");
          head.append(createEl("h4", "", ovResTx("이 ID의 접근 권한", "Access rights of this ID")), createEl("span", "fp-count", rights.count(found.length)));
          box.replaceWith(head, list);
        }).catch(() => { /* The empty state stays. */ });
      }

      /** The button for parts such as subnets and DNS links. Without any, there is no button. */
      function ovResDrawParts() {
        const btn = document.getElementById("ovResParts");
        const n = liveResState.facets?.parts;
        btn.hidden = !resState.parts && !(n > 0);
        btn.setAttribute("aria-pressed", String(resState.parts));
        btn.textContent = resState.parts ? ovResTx("딸린 항목 접기", "Hide the parts") : ovResTx(`딸린 항목 보기 ${fmtNum(n)}`, `Show ${fmtNum(n)} parts`);
      }

      function ovResDrawProblems() {
        const host = document.getElementById("ovResProblems");
        const parts = window.FdaiParts;
        const counts = liveResState.statusCounts || {};
        const total = (Number(counts.sre) || 0) + (Number(counts.sec) || 0);
        document.getElementById("ovResProblemCount").textContent = liveResState.active && total ? ovResCount(total) : "";
        if (!liveResState.active) return;
        if (typeof counts.sre !== "number" && typeof counts.sec !== "number") {
          host.replaceChildren(parts.state("unavailable", {}));
          return;
        }
        if (!total) {
          resProblems = { sig: "", items: null, failed: false };
          host.replaceChildren(createEl("p", "ov-res-calm", ovResTx("작업이 실패했거나 상태가 나빠진 리소스가 없습니다.", "No resource has failed or is degraded.")));
          return;
        }
        const sig = `${resState.sub}|${resEpoch}|${document.documentElement.lang}`;
        if (resProblems.sig === sig) return;
        if (!resProblems.items) host.replaceChildren(parts.loading(4));
        resProblems = { ...resProblems, sig };
        const url = `/api/v1/overview/resources?subscription=${encodeURIComponent(resState.sub || "all")}&resource_type=all&status=problem&lens=resource&limit=200&offset=0`;
        parts.fetchJson(url).then((v) => {
          if (resProblems.sig !== sig) return;
          resProblems = { sig, items: (v.data || v).items || [], failed: false };
          const rows = [...resProblems.items].sort((a, b) => Number(ovResState(b).key === "sec") - Number(ovResState(a).key === "sec"));
          host.replaceChildren(parts.list(rows.map((r) => ({
            badge: ovResBadge(r),
            title: parts.resource({ name: r.name || r.id, icon: r.icon }),
            sub: [ovResTypeText(r), ovResGroup(r)].filter(Boolean).join(" · "),
            end: r.updated_at ? ovResTx(`${ovResDay(r.updated_at)} 이후 변화 없음`, `No change since ${ovResDay(r.updated_at)}`) : "",
            onOpen: (node) => ovResOpen(r, node),
          })), { page: 5 }));
        }).catch((err) => {
          if (resProblems.sig !== sig) return;
          resProblems = { sig: "", items: null, failed: true };
          host.replaceChildren(parts.failure(err, () => ovResDrawProblems()));
        });
      }

      /** What was collected and what was not. */
      function ovResDrawCollection() {
        const host = document.getElementById("ovResCollection");
        const counts = liveResState.statusCounts || {};
        const none = ovResTx("미측정", "Not measured");
        const missing = counts.uncollected;
        const cov = liveResState.agentDiscoveryCoverage?.coverage;
        const rows = [
          ovKvRow(ovResTx("상태를 읽은 비율", "States read"), typeof liveResState.coveragePct === "number" ? fmtPct(liveResState.coveragePct) : none),
          ovKvRow(ovResTx("상태를 읽지 못한 리소스", "States not read"), typeof missing === "number" ? ovResCount(missing) : none),
          ovKvRow(ovResTx("상태 수집 지연", "States that are late"), typeof counts.delayed === "number" ? ovResCount(counts.delayed) : none),
          ovKvRow(OV_RES_CHECKED(), liveResState.lastCheckedAt ? ovHumanize.timestamp(liveResState.lastCheckedAt) : none),
          ovKvRow(ovResTx("마지막 변경 감지", "Last change seen"), liveResState.lastObservedAt ? ovHumanize.timestamp(liveResState.lastObservedAt) : none),
        ];
        if (liveResState.lastCheckedAt) rows[3].lastElementChild.dataset.stateChecked = liveResState.lastCheckedAt;
        const has = cov && typeof cov === "object";
        const n = (k) => Number((has && cov[k]) || 0);
        rows.push(ovKvRow(ovResTx("컨테이너 앱 중 AI 에이전트", "AI agents among container apps"), has ? ovResTx(`확정 ${n("agents_confirmed")} · 높음 ${n("agents_high")} · 의심 ${n("agents_suspected")}`, `Confirmed ${n("agents_confirmed")} · High ${n("agents_high")} · Suspected ${n("agents_suspected")}`) : none));
        rows.push(ovKvRow(ovResTx("GPU 모델 서버", "GPU model servers"), has ? ovResCount(n("self_hosted_gpu_endpoints_found") || Number(liveResState.agentDiscoveryCoverage.self_hosted_gpu_endpoints_count || 0)) : none));
        const gaps = has && Array.isArray(cov.blind_spots) ? cov.blind_spots.map(String) : [];
        const why = {
          inventory_only_awaiting_log_analytics_delta: ["호출 기록을 아직 읽지 못했습니다", "their call records were not read yet"],
          no_log_analytics_workspace: ["Log Analytics 작업 영역이 연결되지 않았습니다", "no Log Analytics workspace is connected"],
          telemetry_stale: ["호출 기록 수집이 늦어지고 있습니다", "their call records are late"],
        };
        const reason = gaps.map((g) => why[g.toLowerCase()]).find(Boolean) || ["확인할 기록이 부족합니다", "there are too few records"];
        if (n("agents_abstained")) rows.push(createEl("p", "ov-res-calm", ovResTx(`컨테이너 앱 ${fmtNum(n("agents_abstained"))}개는 AI 에이전트인지 판단하지 못했습니다. ${reason[0]}.`, `FDAI could not tell whether ${fmtNum(n("agents_abstained"))} container apps are AI agents: ${reason[1]}.`)));
        if (n("l3_privacy_excluded_count")) rows.push(createEl("p", "ov-res-calm", ovResTx(`개인 정보 보호를 위해 ${fmtNum(n("l3_privacy_excluded_count"))}개를 제외했습니다.`, `${fmtNum(n("l3_privacy_excluded_count"))} were left out for privacy.`)));
        host.replaceChildren(...rows);
      }

      /** The numbers to look at first. A number that was not read says so. */
      function ovResDrawFigures(waiting) {
        const host = document.getElementById("ovResFigures");
        if (host.hidden) return;
        if (!liveResState.active) return void host.replaceChildren(...(waiting ? [window.FdaiParts.loading(3)] : []));
        const c = liveResState.statusCounts || {};
        const [failed, security] = [Number(c.sre) || 0, Number(c.sec) || 0];
        const known = typeof c.sre === "number" || typeof c.sec === "number";
        const only = (status) => () => {
          resState.status = status;
          syncQuickStatusButtons();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
          document.getElementById("ovResourceWorkbench").scrollIntoView({ block: "start", behavior: "smooth" });
        };
        const unit = ovResTx("개", "");
        host.replaceChildren(window.FdaiParts.figures([
          {
            label: ovResTx("문제", "Problems"), value: known ? failed + security : null, unit, alert: failed + security > 0,
            note: ovResTx(`작업 실패, 저하 ${fmtNum(failed)} · 보안 이상 ${fmtNum(security)}`, `Failed or degraded ${fmtNum(failed)} · security ${fmtNum(security)}`),
            onOpen: failed && !security ? only("sre") : security && !failed ? only("sec") : undefined,
          },
          { label: ovResTx("중지됨", "Stopped"), value: c.stopped, unit, note: c.stopped ? ovResTx("의도한 중지인지 확인하세요", "Check that it was on purpose") : "", onOpen: c.stopped ? only("stopped") : undefined },
          ...(c.delayed ? [{ label: ovResTx("수집 지연", "Late"), value: c.delayed, unit, alert: true, note: ovResTx("지금 상태와 다를 수 있습니다", "The state may have changed"), onOpen: only("delayed") }] : []),
          { label: ovResTx("상태 미수집", "State not collected"), value: c.uncollected, unit, note: ovResTx("정상으로 세지 않습니다", "Not counted as normal"), onOpen: c.uncollected ? only("uncollected") : undefined },
          { label: ovResTx("전체", "All"), value: c.all, unit, note: liveResState.lastObservedAt ? ovResTx(`마지막 변경 ${ovHumanize.timestamp(liveResState.lastObservedAt)}`, `Last change ${ovHumanize.timestamp(liveResState.lastObservedAt)}`) : "", onOpen: only("all") },
        ]));
      }

      /** Page numbers: the first, the last, and the neighbours of the current one. */
      function ovResDrawPages(page, pages) {
        const near = [1, page - 1, page, page + 1, pages].filter((n, i, all) => n >= 1 && n <= pages && all.indexOf(n) === i);
        const nodes = [];
        near.forEach((n, i) => {
          if (i && n - near[i - 1] > 1) nodes.push(createEl("span", "", "…"));
          const b = createEl("button", "cs-btn", fmtNum(n));
          b.type = "button";
          b.setAttribute("aria-label", ovResTx(`${fmtNum(n)}쪽`, `Page ${fmtNum(n)}`));
          if (n === page) b.setAttribute("aria-current", "page");
          b.addEventListener("click", () => {
            if (n === page) return;
            liveResState.offset = (n - 1) * liveResState.limit;
            syncResFiltersToUrl();
            hydrateActivePanel("resources", { force: true });
          });
          nodes.push(b);
        });
        document.getElementById("ovResPages").replaceChildren(...nodes);
      }

      let resAnswered = false;

      function renderResourceViews(liveReason, isWaiting) {
        // Before the first answer the list is still on its way, which is not the same as "not measured".
        if (liveResState.active || (liveReason && !isWaiting)) resAnswered = true;
        const waiting = isWaiting || !resAnswered;
        ovWithParts(() => ovResKeepFocus(() => {
          const parts = window.FdaiParts;
          const measured = liveResState.active;
          const items = activeResourceList();
          const view = ["hex", "cluster"].includes(resState.view) ? resState.view : "list";
          const total = liveResState.filteredCount;
          const bands = ovResAllBands();
          document.getElementById("ovResResultSummary").textContent = !measured ? "" : view === "cluster"
            ? ovResTx(`${fmtNum(total)}개 · 리소스 그룹 ${fmtNum(bands.filter((b) => b.name).length)}개`, `${fmtNum(total)} in ${fmtNum(bands.filter((b) => b.name).length)} resource groups`)
            : ovResTx(`${fmtNum(total)}개`, fmtNum(total));

          const onMap = ovResDrawMode();
          // Without an answer the list alone says what went wrong.
          if (!measured && !waiting) ["ovResFigures", "ovResProblemCard"].forEach((id) => { document.getElementById(id).hidden = true; });
          ovResDrawFigures(waiting);
          ovResDrawParts();
          const pager = document.getElementById("ovResPager");
          const pages = Math.max(1, Math.ceil(total / liveResState.limit));
          pager.hidden = !measured || onMap || view === "cluster" || pages < 2;
          const [from, to] = [liveResState.offset + 1, Math.min(total, liveResState.offset + liveResState.limit)];
          document.getElementById("ovResPageMeta").textContent = ovResTx(`표시 ${fmtNum(from)}–${fmtNum(to)} / 전체 ${fmtNum(total)}개`, `${fmtNum(from)}–${fmtNum(to)} of ${fmtNum(total)}`);
          ovResDrawPages(Math.floor(liveResState.offset / liveResState.limit) + 1, pages);
          document.getElementById("ovResPrevBtn").disabled = !measured || liveResState.offset <= 0;
          document.getElementById("ovResNextBtn").disabled = !measured || liveResState.offset + liveResState.limit >= total;

          const lens = document.getElementById("ovResLens");
          if (lens.value !== resState.lens) lens.value = resState.lens;
          const note = document.getElementById("ovResLensNote");
          note.textContent = !measured || onMap || !["serving", "availability"].includes(resState.lens) ? "" : resState.lens === "serving"
            ? ovResTx("서비스 응답은 아직 수집하지 않습니다.", "FDAI does not collect service responses yet.")
            : ovResTx("가용성은 중지된 리소스만 알 수 있습니다.", "Availability is known for stopped resources only.");
          note.hidden = !note.textContent;

          const panes = { cluster: "ovResClusterPane", hex: "ovResHexPane", list: "ovResListPane" };
          Object.entries(panes).forEach(([key, id]) => {
            const pane = document.getElementById(id);
            pane.hidden = onMap || key !== view;
            if (pane.hidden) pane.replaceChildren();
          });
          document.getElementById("ovResTableTools").hidden = onMap || view !== "list";
          const pane = document.getElementById(onMap ? "ovResStage" : panes[view]);
          if (onMap && (!measured || !liveResState.totalCount)) { ovResMapStop(); resMap.sig = ""; document.getElementById("ovResSide").hidden = true; }
          const isUnknown = measured && !resState.mode; // the last view of this person is still on its way
          if (isUnknown) pane.replaceChildren(parts.loading(12));
          else if (!measured) {
            const wait = () => (waiting ? parts.loading(12) : parts.state("unavailable", { text: liveReason, onRetry: () => hydrateActivePanel("resources", { force: true }) }));
            pane.replaceChildren(wait());
            document.getElementById("ovResProblems").replaceChildren(waiting ? parts.loading(4) : parts.state("unavailable", {}));
            document.getElementById("ovResCollection").replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured")));
          } else if (onMap && liveResState.totalCount) ovResDrawMap();
          else if (!total) pane.replaceChildren(ovResEmpty());
          else if (view === "cluster") ovResDrawBands(pane);
          else if (view === "hex") ovResDrawHex(pane, items);
          else ovResDrawList(pane, items);
          if (!onMap) ovResDrawProblems();
          if (measured) ovResDrawCollection();
          if (!onMap) ovResMarkPicked("");
        }));
      }

      document.getElementById("ovResourceWorkbench")?.addEventListener("click", (ev) => {
        const btn = ev.target?.closest?.("button[data-res-select]");
        const found = btn && ovResFind(btn.getAttribute("data-res-select"));
        if (found) ovResOpen(found, btn);
      });

      document.getElementById("ovResHexPane")?.addEventListener("keydown", (ev) => {
        const btn = ev.target?.closest?.(".ov-hex-tile");
        if (!btn) return;
        const tiles = Array.from(document.querySelectorAll("#ovResHexPane .ov-hex-tile"));
        const idx = tiles.indexOf(btn);
        if (idx < 0) return;
        let next = idx;
        if (ev.key === "Home") next = 0;
        else if (ev.key === "End") next = tiles.length - 1;
        else if (ev.key === "ArrowRight" || ev.key === "ArrowLeft" || ev.key === "ArrowDown" || ev.key === "ArrowUp") {
          const curRect = btn.getBoundingClientRect();
          const cx = curRect.left + curRect.width / 2;
          const cy = curRect.top + curRect.height / 2;
          let bestIdx = idx;
          let bestScore = Infinity;
          tiles.forEach((t, i) => {
            if (i === idx) return;
            const tr = t.getBoundingClientRect();
            const tx = tr.left + tr.width / 2;
            const ty = tr.top + tr.height / 2;
            const dxp = tx - cx;
            const dyp = ty - cy;
            const valid = (ev.key === "ArrowRight" && dxp > 12 && Math.abs(dyp) < 55)
              || (ev.key === "ArrowLeft" && dxp < -12 && Math.abs(dyp) < 55)
              || (ev.key === "ArrowDown" && dyp > 20)
              || (ev.key === "ArrowUp" && dyp < -20);
            if (!valid) return;
            const score = (ev.key === "ArrowUp" || ev.key === "ArrowDown")
              ? Math.abs(dyp) + Math.abs(dxp) * 1.4
              : Math.abs(dxp) + Math.abs(dyp) * 2.2;
            if (score < bestScore) {
              bestScore = score;
              bestIdx = i;
            }
          });
          next = bestIdx;
        } else {
          return;
        }
        ev.preventDefault();
        tiles.forEach((t, i) => t.setAttribute("tabindex", i === next ? "0" : "-1"));
        tiles[next]?.focus();
      });

      let hexLastCols = 0;
      const hexPaneResizeHost = document.getElementById("ovResHexPane");
      if (hexPaneResizeHost && typeof ResizeObserver === "function") {
        const hexRo = new ResizeObserver(() => {
          if (resState.view !== "hex" || hexPaneResizeHost.hidden) return;
          const isCompact = window.innerWidth <= 640;
          const dx = (isCompact ? 86 : 104) + (isCompact ? 3 : 4);
          const avail = Math.max(180, (hexPaneResizeHost.clientWidth || 720) - 24);
          const nextCols = Math.max(2, Math.floor((avail + (isCompact ? 3 : 4)) / dx));
          if (nextCols !== hexLastCols) {
            hexLastCols = nextCols;
            renderResourceViews();
          }
        });
        hexRo.observe(hexPaneResizeHost);
      }

      document.querySelectorAll("[data-res-view]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextView = btn.getAttribute("data-res-view") || "list";
          const sameView = resState.view === nextView;
          resState.view = nextView;
          saveOvViewPrefs({ resView: nextView });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ view: nextView !== "list" ? nextView : null }, { push: !sameView });
          }
          document.querySelectorAll("[data-res-view]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });
          renderResourceViews();
          if (sameView && resolveActivePanelId() === "resources") {
            hydrateActivePanel("resources", { force: true });
          }
        });
      });

      function triggerLiveResourceRefresh(resetOffset) {
        updateResActiveFilterChip();
        if (resetOffset) liveResState.offset = 0;
        if (resolveActivePanelId() === "resources") {
          hydrateActivePanel("resources", { force: true });
        } else {
          renderResourceViews();
        }
      }

      document.getElementById("ovResLens")?.addEventListener("change", (ev) => {
        resState.lens = LENS_NAMES[ev.target.value] ? ev.target.value : "resource";
        saveOvViewPrefs({ resLens: resState.lens });
        window.FdaiUrlState?.set?.({ lens: resState.lens !== "resource" ? resState.lens : null }, { push: true });
        renderResourceViews();
      });

      function ovResSetAllBands(open) {
        ovResAllBands().forEach((b) => resBandOpen.set(ovResBandKey(b.name), open));
        if (ovResOnMap()) ovResSetMode("classic");
        if (resState.view !== "cluster") document.querySelector('[data-res-view="cluster"]')?.click();
        else renderResourceViews();
        window.fdaiAnnounce?.(open ? ovResTx("리소스 그룹을 모두 펼쳤습니다.", "All groups are open.") : ovResTx("리소스 그룹을 모두 접었습니다.", "All groups are closed."));
      }
      document.getElementById("ovResExpandAllBtn")?.addEventListener("click", () => ovResSetAllBands(true));
      document.getElementById("ovResCollapseAllBtn")?.addEventListener("click", () => ovResSetAllBands(false));

      // The word list can load after the first drawing.
      window.addEventListener("fdai:i18n-ready", () => { if (liveResState.active) renderResourceViews(); });

      /** Every resource that fits the filters, not just the page on the screen. */
      async function ovResReadAll() {
        const all = [];
        for (let page = 0; page < 100; page += 1) {
          const data = await ovResRead({ limit: 200, offset: all.length });
          all.push(...(data.items || []));
          if (!(data.items || []).length || all.length >= data.filtered_count) break;
        }
        return all;
      }
      async function ovResExport(save) {
        window.fdaiShowToast?.(ovResTx("조건에 맞는 리소스를 모두 읽는 중입니다.", "Reading every matching resource."));
        try {
          const all = await ovResReadAll();
          save(all);
          window.fdaiShowToast?.(ovResTx(`리소스 ${fmtNum(all.length)}개를 저장했습니다.`, `Saved ${fmtNum(all.length)} resources.`));
        } catch (_e) {
          window.fdaiShowToast?.(ovResTx("리소스를 읽지 못해 저장하지 않았습니다. 다시 시도해 주세요.", "Nothing was saved because the resources could not be read. Please try again."));
        }
      }
      document.getElementById("ovResCsvQuickBtn")?.addEventListener("click", () => ovResExport((all) => ovSaveCsv([
        [["리소스", "Resource"], ["유형", "Type"], ["상태", "State"], ["배포 상태", "Deployment"], ["구독", "Subscription"], ["리소스 그룹", "Resource group"], ["위치", "Location"], ["마지막 변경 감지", "Last change seen"], ["태그", "Tags"], ["리소스 ID", "Resource ID"]].map((h) => ovResTx(...h)),
        ...all.map((r) => [r.name || r.id, ovResTypeText(r), ovResStateText(r), ovResLensText(r, "provisioning"), r.subscription_id || "", ovResGroup(r), r.location || "", r.updated_at || "", ovResTags(r).join("; "), r.id]),
      ], "fdai-resources.csv")));
      document.getElementById("ovResJsonlBtn")?.addEventListener("click", () => ovResExport((all) => ovExportJsonlSafe(all.map((r) => ({
        id: r.id, name: r.name || r.id, type: r.resource_type || r.type || "", category: r.category || "other", subscription: r.subscription_id || "", resource_group: ovResGroup(r),
        location: r.location || "", tags: r.tags && typeof r.tags === "object" ? r.tags : {}, status: r.status || "", deployment: r.axes?.provisioning || "", last_change_at: r.updated_at || null,
      })), "fdai-resources.jsonl")));
      document.getElementById("ovResCopyJsonBtn")?.addEventListener("click", () => {
        ovCopyJsonSafe({
          panel: "resources",
          mode: "live",
          measured: liveResState.active,
          filters: { sub: resState.sub, rg: resState.rg, type: resState.type, status: resState.status, env: resState.env, query: resState.query || "" },
          matching: liveResState.active ? liveResState.filteredCount : null,
          total: liveResState.active ? liveResState.totalCount : null,
          by_status: liveResState.statusCounts || null,
          sample: activeResourceList().slice(0, 10).map((r) => ({ name: r.name || r.id, type: r.resource_type || r.type, resource_group: ovResGroup(r), status: r.status })),
        }, ovResTx("리소스 현황 요약", "Resource summary"));
      });
      document.getElementById("ovResChecklistBtn")?.addEventListener("click", () => {
        const counts = liveResState.statusCounts || {};
        const n = (Number(counts.sre) || 0) + (Number(counts.sec) || 0);
        ovAddChecklistItem(n ? ovResTx(`[리소스] 문제가 있는 리소스 ${fmtNum(n)}개 확인`, `[Resources] Check ${fmtNum(n)} resources with a problem`) : ovResTx("[리소스] 리소스 상태 점검", "[Resources] Check the resource states"), "/overview/resources");
      });

