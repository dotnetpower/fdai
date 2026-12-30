// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Connect an existing FDAI: the Hub finds it in Azure, so nothing has to be named or run. The agent,
// which only a centrally managed installation needs, stays below as an option.
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { AzureDirectInstallation, AzureDirectInstallationsResponse, BootstrapStatus } from "../api";
import { installationsOf, runAzureSearch, searchedRecently, type AzureSearchState } from "../azure-search";
import { buildAgentConnectCommand } from "../fleet-metrics";
import { tr, type HubLocale } from "../locale";
import { azureReleaseStanding } from "../release-order";
import { enrollmentsPath, installationsPath } from "../router";
import { mergeBootstrapDirectInstallations, runtimeLabel } from "./azure-direct-update-panel";
import { AzureInstallationList } from "./azure-installation-list";
import {
  AzureSearchBar,
  describeAzureSearch,
  FILTER_FROM,
  installationKey,
  matchesFilter,
  noFdaiInGroup,
} from "./azure-installation-picker";
import { Link } from "./link";

/** Choices of the agent section for an installation that the search did not find. */
const OTHER_AKS = "other-aks";
const OTHER_ACA = "other-aca";

export function isLoopbackOrigin(origin: string): boolean {
  try {
    const host = new URL(origin).hostname;
    return host === "localhost" || host === "[::1]" || /^127\./.test(host);
  } catch {
    return false;
  }
}

export function AzureConnectPanel({
  locale,
  agentFor,
  agentAsked,
  hubOrigin,
  channels,
  channelLabel,
  latestForChannel,
  bootstrapStatus,
  recorded,
  pending,
  recordedFailed,
  onFound,
}: {
  locale: HubLocale;
  /** Resource group whose agent a link asked to connect; empty for the plain page. */
  agentFor: string;
  /** A link asked for the agent, without naming an installation. */
  agentAsked: boolean;
  hubOrigin: string;
  channels: readonly string[];
  channelLabel: (channel: string) => string;
  latestForChannel: (channel: string) => string;
  bootstrapStatus: BootstrapStatus | null;
  recorded: AzureDirectInstallationsResponse | null;
  /** The host is still loading `recorded` or `bootstrapStatus`. */
  pending: boolean;
  recordedFailed: boolean;
  onFound: (installations: readonly AzureDirectInstallation[]) => void;
}) {
  const [search, setSearch] = useState<AzureSearchState>({ phase: "idle" });
  const [chosenSubscription, setChosenSubscription] = useState("");
  const [filter, setFilter] = useState("");
  const [typed, setTyped] = useState("");
  const [typing, setTyping] = useState(false);
  const [notice, setNotice] = useState("");
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const remote = recorded?.remote_mode === true;
  const searching = search.phase === "searching";
  const subscriptions = bootstrapStatus?.subscriptions ?? [];
  const subscription = chosenSubscription || bootstrapStatus?.target_subscription_id || "";
  const all = useMemo(
    () => mergeBootstrapDirectInstallations(recorded?.installations ?? [], bootstrapStatus),
    [recorded, bootstrapStatus],
  );
  const listed = useMemo(
    () =>
      [...installationsOf(all, subscriptions.length, subscription)].sort((a, b) =>
        a.resource_group.localeCompare(b.resource_group),
      ),
    [all, subscriptions.length, subscription],
  );
  const filterShown = listed.length >= FILTER_FROM;
  const shown = filterShown ? listed.filter((item) => matchesFilter(item, filter)) : listed;
  const updatable = listed.filter(
    (item) => azureReleaseStanding(item.current_release, latestForChannel(item.channel || "RELEASE")) === "update",
  ).length;

  async function searchAzure(id: string, resourceGroup = "") {
    if (searching) return;
    const rg = resourceGroup.trim();
    setNotice("");
    setSearch({ phase: "searching" });
    const { state, installations } = await runAzureSearch(id, rg, locale);
    if (!mounted.current) return;
    setSearch(state);
    if (!installations) return;
    onFound(installations);
    if (!rg || state.phase !== "done") return;
    if (installations.some((item) => item.resource_group.toLowerCase() === rg.toLowerCase())) {
      setTyping(false);
      setTyped("");
      setFilter("");
    } else {
      setNotice(noFdaiInGroup(rg, locale));
    }
  }

  const autoSearched = useRef(false);
  useEffect(() => {
    if (autoSearched.current || pending || recordedFailed || remote) return;
    autoSearched.current = true;
    if (searchedRecently(subscription) && listed.length > 0) {
      setSearch({ phase: "done", found: listed.length, partial: false });
      return;
    }
    void searchAzure(subscription);
  }, [pending, recordedFailed, remote]);

  const status = pending
    ? tr(locale, "Loading recorded installations...", "기록된 설치 환경을 불러오는 중...")
    : describeAzureSearch(search, listed.length, updatable, locale);
  const typingShown =
    typing || (listed.length === 0 && (search.phase === "done" || (search.phase === "failed" && !search.signedOut)));

  return (
    <div class="lc-connect">
      {remote ? (
        <p class="banner" role="status">
          {tr(
            locale,
            "This Hub runs on a server and does not search Azure. Use the agent below, or open a Hub on a PC that is signed in to Azure.",
            "이 Hub는 서버에서 실행 중이어서 Azure를 검색하지 않습니다. 아래의 에이전트를 쓰거나, Azure에 로그인한 PC에서 Hub를 여세요.",
          )}
        </p>
      ) : (
        <>
          <AzureSearchBar
            locale={locale}
            status={status}
            search={search}
            loading={pending}
            disabled={false}
            subscriptions={subscriptions}
            subscriptionId={subscription}
            onSubscription={(id) => {
              setChosenSubscription(id);
              setFilter("");
              void searchAzure(id);
            }}
            filter={filterShown ? filter : null}
            onFilter={setFilter}
            onSearch={() => void searchAzure(subscription)}
          />
          {shown.length > 0 && (
            <AzureInstallationList items={shown} latestForChannel={latestForChannel} locale={locale} />
          )}
          {filterShown && shown.length === 0 && (
            <p class="note">{tr(locale, "Nothing in the list matches.", "목록에 맞는 항목이 없습니다.")}</p>
          )}
          {notice && <p class="banner warn" role="status">{notice}</p>}
          {typingShown ? (
            <form
              class="lc-connect-manual"
              onSubmit={(e) => {
                e.preventDefault();
                if (typed.trim()) void searchAzure(subscription, typed);
              }}
            >
              <label class="lc-field">
                <span>{tr(locale, "Resource group", "리소스 그룹")}</span>
                <input
                  class="input mono"
                  value={typed}
                  placeholder={tr(locale, "Resource group that holds FDAI", "FDAI가 설치된 리소스 그룹")}
                  onInput={(e) => setTyped(e.currentTarget.value)}
                />
              </label>
              <button type="submit" class="btn" disabled={searching || pending || !typed.trim()}>
                {tr(locale, "Connect this one", "이 FDAI 연결")}
              </button>
            </form>
          ) : (
            !pending && !(search.phase === "failed" && search.signedOut) && (
              <p class="lc-pick-other">
                <button type="button" class="lc-text-btn" onClick={() => setTyping(true)}>
                  {tr(locale, "Not in the list? Type the resource group", "목록에 없나요? 리소스 그룹 직접 입력")}
                </button>
              </p>
            )
          )}
          {listed.length > 0 && (
            <p class="note">
              {tr(locale, "Everything in this list is connected. It also stays on ", "이 목록의 FDAI는 모두 연결되어 있고, ")}
              <Link href={installationsPath()}>{tr(locale, "Installations", "설치 현황")}</Link>
              {tr(locale, ", where you see its version and open its Console.", "에도 계속 표시됩니다. 거기서 버전을 확인하고 Console을 열 수 있습니다.")}
            </p>
          )}
        </>
      )}
      <AgentSection
        locale={locale}
        installations={listed}
        agentFor={agentFor}
        agentAsked={agentAsked}
        openAtFirst={remote || agentAsked || agentFor !== ""}
        hubOrigin={hubOrigin}
        channels={channels}
        channelLabel={channelLabel}
      />
    </div>
  );
}

function AgentSection({
  locale,
  installations,
  agentFor,
  agentAsked,
  openAtFirst,
  hubOrigin,
  channels,
  channelLabel,
}: {
  locale: HubLocale;
  installations: readonly AzureDirectInstallation[];
  agentFor: string;
  agentAsked: boolean;
  openAtFirst: boolean;
  hubOrigin: string;
  channels: readonly string[];
  channelLabel: (channel: string) => string;
}) {
  const [choice, setChoice] = useState("");
  const [channelChoice, setChannelChoice] = useState("");
  const [copied, setCopied] = useState(false);
  const [open, setOpen] = useState(openAtFirst);
  const section = useRef<HTMLDetailsElement>(null);

  useEffect(() => {
    if (!openAtFirst) return;
    setOpen(true);
    setChoice("");
  }, [openAtFirst, agentFor]);

  // A link from a row lands on this section; the list above it may still be growing.
  useEffect(() => {
    if ((agentFor || agentAsked) && open) section.current?.scrollIntoView({ block: "start" });
  }, [agentFor, agentAsked, installations.length]);

  const byName = (name: string) => installations.find((item) => item.resource_group.toLowerCase() === name.toLowerCase());
  const target =
    installations.find((item) => installationKey(item) === choice) ??
    (choice
      ? undefined
      : agentFor
        ? byName(agentFor)
        : installations.find((item) => item.lifecycle_agent_detected));
  const selected = target ? installationKey(target) : choice || OTHER_AKS;
  const runtime = target ? (target.runtime === "aks" ? "aks" : "aca") : selected === OTHER_ACA ? "aca" : "aks";
  // Container Apps lists the agent with the other apps; on AKS the search does not see into the cluster.
  const withoutAgent = target !== undefined && runtime === "aca" && !target.lifecycle_agent_detected;
  const channel = channelChoice || (target && channels.includes(target.channel) ? target.channel : channels.includes("RELEASE") ? "RELEASE" : channels[0] ?? "RELEASE");
  const command = buildAgentConnectCommand({
    runtime,
    resourceGroup: target?.resource_group ?? "",
    subscriptionId: target?.subscription_id ?? "",
    region: target?.region ?? "",
    channel,
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  return (
    <details
      class="lc-disclosure"
      ref={section}
      open={open}
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>{tr(locale, "Manage with an agent (optional)", "에이전트로 중앙 관리 (선택)")}</summary>
      <div class="lc-disclosure-body">
        <p class="note">
          {tr(
            locale,
            "The Lifecycle Agent runs inside an installation, reports its health to this Hub, and applies the upgrades you approve here. Seeing versions and updating from this PC need no agent.",
            "라이프사이클 에이전트는 설치된 FDAI 안에서 실행되며, 상태를 이 Hub에 보고하고 여기서 승인한 업그레이드를 적용합니다. 버전 확인과 이 PC에서 하는 업데이트에는 필요 없습니다.",
          )}
        </p>
        {isLoopbackOrigin(hubOrigin) && (
          <p class="banner warn">
            {tr(
              locale,
              `This Hub is open at ${hubOrigin}, which only this PC can reach. An agent in Azure needs a Hub with an HTTPS address that it can reach.`,
              `지금 이 Hub의 주소(${hubOrigin})는 이 PC에서만 열립니다. Azure에 있는 에이전트를 연결하려면 에이전트가 접속할 수 있는 HTTPS 주소의 Hub가 필요합니다.`,
            )}
          </p>
        )}
        <ol class="lc-simple-steps">
          <li>
            <strong>{tr(locale, "1. Choose the FDAI", "1. FDAI 선택")}</strong>
            <div class="lc-form-grid lc-form-grid--2">
              <label class="lc-field">
                <span>{tr(locale, "Installation", "설치 환경")}</span>
                <select class="input" value={selected} onChange={(e) => setChoice(e.currentTarget.value)}>
                  {installations.map((item) => (
                    <option key={installationKey(item)} value={installationKey(item)}>
                      {[
                        item.resource_group,
                        runtimeLabel(item.runtime),
                        ...(item.lifecycle_agent_detected ? [tr(locale, "has an agent", "에이전트 있음")] : []),
                      ].join(" · ")}
                    </option>
                  ))}
                  <option value={OTHER_AKS}>{tr(locale, "Another one on AKS", "목록에 없는 FDAI (AKS)")}</option>
                  <option value={OTHER_ACA}>{tr(locale, "Another one on Container Apps", "목록에 없는 FDAI (ACA)")}</option>
                </select>
              </label>
              <label class="lc-field">
                <span>{tr(locale, "Update channel", "업데이트 채널")}</span>
                <select class="input" value={channel} onChange={(e) => setChannelChoice(e.currentTarget.value)}>
                  {channels.map((ch) => (
                    <option key={ch} value={ch}>{channelLabel(ch)}</option>
                  ))}
                </select>
              </label>
            </div>
          </li>
          {withoutAgent ? (
            <li>
              <strong>{tr(locale, "This FDAI has no agent", "이 FDAI에는 에이전트가 없습니다")}</strong>
              <p class="note">
                {tr(locale, "The installer adds one with ", "설치 스크립트의 ")}
                <code>--with-lifecycle-agent</code>
                {tr(
                  locale,
                  ". Without it, this FDAI is still listed above and can be updated from this PC.",
                  " 옵션으로 추가합니다. 추가하지 않아도 위 목록에서 버전을 보고 이 PC에서 업데이트할 수 있습니다.",
                )}
              </p>
            </li>
          ) : (
            <>
              <li>
                <strong>{tr(locale, "2. Send the connection request", "2. 연결 요청 보내기")}</strong>
                <p class="note">
                  {runtime === "aks"
                    ? tr(
                        locale,
                        "Run this where kubectl is connected to the cluster. It takes the Hub address, the ID, and the key from the installed agent.",
                        "kubectl이 이 클러스터에 연결된 곳에서 실행하세요. Hub 주소, ID, 키는 설치된 에이전트의 값을 그대로 씁니다.",
                      )
                    : tr(
                        locale,
                        "Run this where the Azure CLI is signed in. It takes the Hub address, the ID, and the key from the installed agent.",
                        "Azure CLI에 로그인한 곳에서 실행하세요. Hub 주소, ID, 키는 설치된 에이전트의 값을 그대로 씁니다.",
                      )}
                </p>
                <div class="lc-cli-panel">
                  <div class="lc-cli-head">
                    <span class="soft">Bash</span>
                    <button type="button" class="btn" onClick={() => void copy()}>
                      {copied ? tr(locale, "Copied ✓", "복사됨 ✓") : tr(locale, "Copy command", "명령 복사")}
                    </button>
                  </div>
                  <pre class="lc-code-block">{command}</pre>
                </div>
              </li>
              <li>
                <strong>{tr(locale, "3. Approve the request", "3. 요청 승인")}</strong>
                <p class="note">
                  {tr(
                    locale,
                    "Check that the key ID on the approval page is the one that the command printed, then approve.",
                    "승인 화면의 키 ID가 명령이 출력한 키 ID와 같은지 확인한 뒤 승인하세요.",
                  )}
                </p>
                <div class="acts">
                  <Link href={enrollmentsPath()} class="btn">
                    {tr(locale, "Open Cluster Approvals", "클러스터 연결 승인 열기")}
                  </Link>
                </div>
              </li>
            </>
          )}
        </ol>
      </div>
    </details>
  );
}
