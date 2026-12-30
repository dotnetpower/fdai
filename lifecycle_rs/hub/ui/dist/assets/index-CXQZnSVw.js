const e=`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="referrer" content="no-referrer">
  <title>FDAI Setup Wizard · Lifecycle Hub</title>
  <link rel="icon" type="image/svg+xml" href="/brand/fdai-favicon.svg">
  <link rel="stylesheet" href="/setup/setup.css">
  <script src="/setup/network-diagram.js" defer><\/script>
  <script src="/setup/install-document.js" defer><\/script>
  <script src="/setup/setup.js" defer><\/script>
</head>
<body class="setup-wizard-root" data-setup-standalone="true">
  <a class="skip-link" href="#main" data-i18n="skip">Skip to setup</a>
  <header class="masthead">
    <div class="brand-wrap">
      <a href="/deploy" class="back-deploy-link" data-i18n="backToDeploy">← Deploy &amp; Connect</a>
      <a href="/installations" class="back-hub-link" data-i18n="backToHub">Installations</a>
      <img class="brand-logo" src="/brand/fdai-logo.png" alt="FDAI" width="24" height="24">
      <div class="brand-stack">
        <span class="brand-row">
          <strong class="brand">FDAI</strong>
          <span class="brand-sep" aria-hidden="true">/</span>
          <span>Lifecycle Hub</span>
        </span>
        <span class="local-label" data-i18n="local">Local setup</span>
      </div>
      <span id="header-arch-tag" class="meta-tag">ACA · Self-hosted PG (ACA)</span>
      <span id="header-hub-version" class="meta-tag mono-id" hidden></span>
    </div>
    <div class="masthead-controls">
      <div id="operator-pill" class="account-pill" hidden>
        <span id="operator-user"></span>
        <span id="operator-avatar" class="account-avatar" aria-hidden="true">AZ</span>
      </div>
      <button id="theme-toggle" type="button" class="quiet" aria-label="Switch color theme">Dark</button>
      <label class="locale-label" for="locale"><span class="locale-text" data-i18n="language">Language</span>
        <select id="locale"><option value="en">English</option><option value="ko">한국어</option></select>
      </label>
    </div>
  </header>
  <main id="main" class="wizard">
    <div class="wizard-header">
      <div class="page-heading">
        <p class="eyebrow" data-i18n="eyebrow">INSTALLATION</p>
        <h1 data-i18n="title">FDAI Setup Wizard</h1>
        <p class="lead" data-i18n="intro">Connect Azure, choose ACA or AKS, and deploy FDAI Console with reviewed launcher defaults.</p>
        <p class="muted" data-i18n="standalone">This local Hub starts without an FDAI Runtime or PostgreSQL.</p>
      </div>
      <div class="wizard-header-actions">
        <button id="open-support-log" type="button" class="quiet" data-i18n="viewLogs">View logs</button>
        <button id="refresh" type="button" class="quiet" data-i18n="refresh">Refresh status</button>
      </div>
    </div>
    <p id="notice" role="alert" hidden></p>
    <div class="wizard-layout" id="wizard-layout" data-active-step="1" data-step-dir="forward">
      <aside class="step-rail" aria-label="Setup steps" data-i18n-aria-label="setupStepsAria">
        <div class="step-rail-inner">
        <ol id="stepper" class="stepper" aria-label="Setup steps" data-i18n-aria-label="setupStepsAria">
          <li id="step-1" class="step-item" data-state="active" data-step="1">
            <button type="button" class="step-trigger" data-target-step="1">
              <span class="step-badge">1</span>
              <span class="step-label" data-i18n="stepConnect">Connect Azure</span>
            </button>
          </li>
          <li id="step-2" class="step-item" data-state="pending" data-step="2">
            <button type="button" class="step-trigger" data-target-step="2">
              <span class="step-badge">2</span>
              <span class="step-label" data-i18n="stepTarget">Choose target</span>
            </button>
          </li>
          <li id="step-3" class="step-item" data-state="pending" data-step="3">
            <button type="button" class="step-trigger" data-target-step="3">
              <span class="step-badge">3</span>
              <span class="step-label" data-i18n="stepReview">Review &amp; apply</span>
            </button>
          </li>
          <li id="step-4" class="step-item" data-state="pending" data-step="4">
            <button type="button" class="step-trigger" data-target-step="4">
              <span class="step-badge">4</span>
              <span class="step-label" data-i18n="stepReady">Ready</span>
            </button>
          </li>
        </ol>
        </div>
      </aside>
      <div class="step-pane">
        <div class="rail-summary-strip">
          <button id="rail-summary-toggle" type="button" class="link-btn rail-summary-toggle" aria-expanded="false" aria-controls="rail-summary" aria-label="Show summary details" data-i18n-aria-label="showRailSummary"></button>
          <dl id="rail-summary" class="rail-summary">
            <div><dt data-i18n="railRuntime">Runtime</dt><dd id="rail-runtime-val">ACA</dd></div>
            <div><dt data-i18n="railSubscription">Subscription</dt><dd id="rail-subscription-val">Not connected</dd></div>
            <div><dt data-i18n="railResourceGroup">Resource group</dt><dd id="rail-rg-val" class="mono-id">rg-fdai-aca-koreacentral</dd></div>
            <div><dt data-i18n="railRegion">Region</dt><dd id="rail-region-val" class="mono-id">koreacentral</dd></div>
            <div><dt data-i18n="railEdition">Edition</dt><dd id="rail-edition-val" class="mono-id">lite-observe-alert</dd></div>
            <div><dt data-i18n="railArtifacts">Artifacts</dt><dd id="rail-artifact-val">Release images</dd></div>
          </dl>
        </div>
        <section id="status-section" class="status-section" aria-labelledby="status-heading">
          <div class="section-heading">
            <div class="status-heading-left">
              <h2 id="status-heading" data-i18n="status">Installation status</h2>
              <span id="phase" class="badge" data-i18n="connecting">Connecting</span>
            </div>
            <span id="observed" class="muted"></span>
          </div>
          <div id="status-live" role="status" aria-live="polite" aria-atomic="true" aria-busy="true">
            <p id="message" data-i18n="initializing">Opening your authenticated setup session...</p>
            <p id="review-preapply-note" class="preapply-note" hidden data-i18n="reviewPreapplyNote">No Azure resources have been created or modified yet. Deployment starts only after you approve the plan below.</p>
            <div id="skeleton" class="skeleton" aria-hidden="true"><span></span><span></span></div>
          </div>
          <div id="request-meta-home" class="slot">
            <dl id="request-meta" class="metadata" hidden>
              <div><dt data-i18n="request">Request</dt><dd id="request-id" class="mono-id"></dd></div>
              <div><dt data-i18n="action">Action</dt><dd id="action-name" class="mono-id"></dd></div>
              <div id="error-row" hidden><dt data-i18n="errorCode">Error code</dt><dd id="error-code" class="mono-id"></dd></div>
              <div id="target-sub-row" hidden><dt data-i18n="targetSubscription">Target subscription</dt><dd id="target-sub-id" class="mono-id"></dd></div>
            </dl>
          </div>
          <p id="error-code-message" class="warning" role="note" hidden></p>
          <div id="bind-exec-box" class="resume-checkpoint-box bind-exec-box" hidden>
            <strong><span data-i18n="bindExecTitle">Phase-2 Entra bind (separate job)</span> <span id="bind-exec-badge" class="badge"></span></strong>
            <p id="bind-exec-meta" class="mono-id"></p>
            <p id="bind-exec-detail" hidden></p>
          </div>
        </section>
        <section id="perm-strip" class="perm-strip" aria-labelledby="perm-heading">
          <div class="perm-strip-bar">
            <div class="perm-strip-summary">
              <span id="perm-status-dot" class="perm-status-dot" aria-hidden="true"></span>
              <strong id="perm-heading" class="check-badge" data-i18n="permRequired">Required Azure permissions</strong>
              <span id="perm-summary-text" class="muted" data-i18n="permSummaryDefault">Subscription provisioning (Contributor/Owner), UAMI RBAC delegation, and required Azure Resource Providers are checked before deployment.</span>
            </div>
            <div class="perm-strip-actions">
              <button id="perm-switch-account" type="button" class="link-btn" data-i18n="switchAccount" hidden>Switch account</button>
              <button id="toggle-perm-btn" type="button" class="link-btn disclosure-btn" aria-expanded="false" aria-controls="perm-drawer" data-i18n="showPermDetails">Permission details</button>
            </div>
          </div>
          <div id="rights-guide" class="rights-guide" hidden>
            <div id="rights-before" class="rights-group" data-kind="stop"><h3 data-i18n="rightsBefore">Needed before the installation</h3><ul></ul></div>
            <div id="rights-later" class="rights-group" data-kind="later"><h3 data-i18n="rightsLater">Installs, but an administrator has to help</h3><ul></ul></div>
            <div id="rights-now" class="rights-group" data-kind="ok"><h3 data-i18n="rightsNow">Works with your account</h3><ul></ul></div>
            <details id="rights-request">
              <summary data-i18n="rightsRequest">Request text for the administrator</summary>
              <pre id="rights-request-text" class="run-code"></pre>
              <button id="rights-request-copy" type="button" class="secondary" data-i18n="rightsRequestCopy">Copy the request</button>
            </details>
          </div>
          <div id="perm-drawer" class="perm-drawer" hidden>
            <div class="perm-row">
              <span class="perm-row-title" data-i18n="permSubTitle">Subscription provisioning</span>
              <span class="perm-row-desc" data-i18n="permSubDesc">Create/use target resource group, VNet, ACR, ACA/AKS, PostgreSQL, Storage, and Managed Identities (Subscription or RG-scoped Contributor/Owner)</span>
              <span id="perm-sub-state" class="perm-row-status" data-i18n="permStateReady">Checked on preflight</span>
            </div>
            <div class="perm-row">
              <span class="perm-row-title" data-i18n="permUamiTitle">Managed Identity RBAC delegation</span>
              <span class="perm-row-desc" data-i18n="permUamiDesc">Assign AcrPull, Reader, and optional observability/OpenAI roles (Owner or User Access Admin; 1-time CLI handoff supported for Contributor)</span>
              <span id="perm-uami-state" class="perm-row-status" data-i18n="permStateReady">Checked on preflight</span>
            </div>
            <div class="perm-row">
              <span class="perm-row-title" data-i18n="permEntraTitle">For reference: Entra app for Console sign-in</span>
              <span class="perm-row-desc" data-i18n="permEntraDesc">You can start without this permission. If your account cannot register the app, everything else is installed and the last page shows the command for an Entra administrator.</span>
              <span id="perm-entra-state" class="perm-row-status" data-i18n="permStateReady">Checked on preflight</span>
            </div>
            <div class="perm-row">
              <span class="perm-row-title" data-i18n="permRpTitle">Azure Policy &amp; Resource Providers</span>
              <span class="perm-row-desc" data-i18n="permRpDesc">No blocking Deny assignments; target-matrix Azure Resource Providers registered (auto-register button or 1-time Subscription Admin CLI supported)</span>
              <span id="perm-rp-state" class="perm-row-status" data-i18n="permStateReady">Checked on preflight</span>
            </div>
          </div>
        </section>
        <div id="working-readonly-banner" class="working-readonly-banner" hidden>
          <span class="live-heartbeat-dot" aria-hidden="true"></span>
          <span id="working-readonly-text" data-i18n="workingReadonlyNotice">Deployment is actively running. You are viewing this step in read-only mode.</span>
          <button id="working-return-btn" type="button" class="link-btn" data-i18n="workingReturnProgress">Return to live progress →</button>
        </div>
        <div class="workspace" id="wizard-workspace" data-step-view="1">
          <div id="step-panel-1" class="step-panel" data-panel-step="1">
            <section id="account-section" aria-labelledby="account-heading">
              <div class="step-heading">
                <span class="step-number" aria-hidden="true">1</span>
                <h2 id="account-heading" data-i18n="account">Connect Azure</h2>
                <span id="account-connected-badge" class="account-connected-badge" hidden data-i18n="accountConnectedBadge">Connected</span>
              </div>
              <div id="account-connected-banner" class="account-connected-banner" hidden>
                <span class="account-connected-dot" aria-hidden="true"></span>
                <span id="account-connected-detail" class="account-connected-detail"></span>
              </div>
              <div class="field auth-mode-field" id="auth-mode-field">
                <span class="field-label" data-i18n="authModeLabel">Azure sign-in method (Deployment identity)</span>
                <div class="segmented-cards auth-mode-cards" role="radiogroup" aria-label="Azure sign-in method" data-i18n-aria-label="authModeAria">
                  <label class="seg-card is-selected" id="card-auth-user">
                    <input type="radio" name="auth-mode" value="user" checked>
                    <span class="seg-card-head">
                      <strong data-i18n="authModeUserTitle">User Entra ID sign-in</strong>
                      <span class="seg-card-tag" data-i18n="authModeUserTag">Recommended · Workstation</span>
                    </span>
                    <span class="seg-card-desc" data-i18n="authModeUserDesc">Sign in via browser or SSH device code. Your user account is automatically assigned as the initial FDAI Console Owner. The app for Console sign-in is created with your permission.</span>
                  </label>
                  <label class="seg-card" id="card-auth-uami">
                    <input type="radio" name="auth-mode" value="uami">
                    <span class="seg-card-head">
                      <strong data-i18n="authModeUamiTitle">VM Managed Identity (UAMI)</strong>
                      <span class="seg-card-tag seg-card-tag--muted" data-i18n="authModeUamiTag">Azure VM</span>
                    </span>
                    <span class="seg-card-desc" data-i18n="authModeUamiDesc">For Azure VMs where interactive az login is blocked. Machine identity handles Azure provisioning; specify a human Console Owner in Step 2. It needs no Entra role: a person who may register apps creates the sign-in app once.</span>
                  </label>
                </div>
              </div>
              <div id="uami-guidance-box" class="uami-guidance-box" hidden>
                <strong data-i18n="uamiGuidanceTitle">UAMI vs. User Entra ID checklist</strong>
                <p class="hint" data-i18n="uamiGuidanceBody">VM Managed Identity is a machine identity for Azure resource deployment, not a human Entra ID login. In Step 2, enter an Initial Console Owner (Entra email or Object ID), and prepare either a pre-provisioned Entra App ID or a 1-time Entra admin CLI handoff.</p>
                <div id="managed-identity-id-field" class="field compact-field" hidden>
                  <label for="managed-identity-id" data-i18n="managedIdentityId">User-Assigned Managed Identity Client ID or Resource ID (optional)</label>
                  <input id="managed-identity-id" name="managed_identity_id" maxlength="256" autocomplete="off" spellcheck="false" disabled aria-describedby="managed-identity-id-help">
                  <p id="managed-identity-id-help" class="hint" data-i18n="managedIdentityIdHelp">Leave blank to use the VM's default Managed Identity, or paste the User-Assigned Managed Identity Client ID / Resource ID when multiple identities are attached.</p>
                </div>
              </div>
              <p id="account-help" class="compact-help" data-i18n="loginHelp">Microsoft browser sign-in opens on this machine. You can choose the target subscription in Step 2.</p>
              <div id="workstation-accounts" class="workstation-accounts" role="group" aria-labelledby="workstation-accounts-title" hidden>
                <span id="workstation-accounts-title" class="field-label" data-i18n="workstationAccounts">Accounts already signed in on this workstation</span>
                <ul id="workstation-accounts-list" class="workstation-account-list"></ul>
              </div>
              <div class="connect-grid">
                <div class="button-row connect-actions">
                  <button id="login" type="button" disabled data-i18n="login">Sign in to Azure</button>
                  <button id="accounts" type="button" class="secondary" disabled data-i18n="accounts">Refresh active subscription</button>
                </div>
              </div>
              <details id="signin-blocked" class="signin-options">
                <summary data-i18n="blockedTitle">When a company policy blocks the sign-in</summary>
                <p id="signin-blocked-lead" class="hint" data-i18n="blockedLead">FDAI does not go around a policy. These ways stay inside it. Choose one before the installation.</p>
                <ol class="blocked-ways">
                  <li><strong data-i18n="blockedMi">Managed identity of this VM</strong><p class="hint" data-i18n="blockedMiHelp">Works on an Azure VM without a personal sign-in. An administrator gives the identity Azure roles on the target. It needs no Entra role. Ask first whether your organization permits this.</p><button id="signin-blocked-mi" type="button" class="secondary" data-i18n="blockedMiUse">Use the managed identity</button></li>
                  <li><strong data-i18n="blockedPc">Another computer</strong><p class="hint" data-i18n="blockedPcHelp">Run the Lifecycle Hub on a computer where your organization permits the Azure CLI sign-in. For a private network, that computer has to reach the target network.</p></li>
                  <li><strong data-i18n="blockedAsk">Exception from the administrator</strong><p class="hint" data-i18n="blockedAskHelp">The administrator sees in the Entra sign-in logs which policy refused the sign-in, and decides about an exception for the time of the installation.</p><button id="signin-blocked-copy" type="button" class="secondary" data-i18n="rightsRequestCopy">Copy the request</button></li>
                </ol>
              </details>
              <details class="signin-options">
                <summary data-i18n="signInOptions">Sign-in options</summary>
                <div class="field compact-field">
                  <label for="tenant" data-i18n="tenant">Azure tenant ID or domain (optional)</label>
                  <input id="tenant" name="tenant" pattern="[A-Za-z0-9._-]{1,128}" maxlength="128" autocomplete="off" spellcheck="false" disabled aria-describedby="tenant-help">
                  <p id="tenant-help" class="hint" data-i18n="tenantHelp">Leave blank to use your active Azure CLI tenant.</p>
                </div>
                <label class="checkbox-option"><input id="device-code" type="checkbox" disabled><span data-i18n="deviceCode">Use device code sign-in for SSH or headless terminals.</span></label>
                <label class="checkbox-option"><input id="managed-identity" type="checkbox" disabled><span data-i18n="managedIdentity">Sign in with VM Managed Identity (for VMs where interactive az login is blocked by policy).</span></label>
              </details>
            </section>
            <p id="license-note" class="license-note"><span data-i18n="licenseNote">FDAI is provided under the Business Source License 1.1. Production use requires a commercial license from the FDAI contributors.</span> <a href="https://github.com/dotnetpower/fdai/blob/main/LICENSE" target="_blank" rel="noopener noreferrer" data-i18n="licenseLink">License text</a></p>
          </div>
          <div id="step-panel-2" class="step-panel" data-panel-step="2" hidden>
            <form id="install-form">
              <fieldset id="configuration-fields" disabled>
                <legend class="step-heading"><span data-i18n="configure">Choose deployment target</span></legend>
                <section class="form-group" aria-labelledby="group-target">
                  <div class="form-group-head">
                    <h3 id="group-target" data-i18n="groupTarget">What to deploy</h3>
                    <p class="hint" data-i18n="groupTargetHelp">The subscription, runtime and database.</p>
                  </div>
                  <div class="form-group-body">
                <div class="field" id="target-subscription-field">
                  <label class="field-label" for="target-subscription" data-i18n="targetSubscription">Target subscription</label>
                  <select id="target-subscription" aria-describedby="target-subscription-help" disabled></select>
                  <p id="target-subscription-help" class="hint" data-i18n="targetSubscriptionHelp">FDAI is installed in this subscription. Changing it clears the pending plan and its checks.</p>
                </div>
                <div class="field" id="install-target-field">
                  <span class="field-label" data-i18n="installTargetLabel">What to deploy</span>
                  <div class="segmented-cards" role="radiogroup" aria-label="Deployment target" data-i18n-aria-label="installTargetAria">
                    <label class="seg-card is-selected" id="card-target-console">
                      <input type="radio" name="install-target" value="console" checked>
                      <span class="seg-card-head">
                        <strong data-i18n="targetConsoleTitle">FDAI Management Console</strong>
                        <span class="seg-card-tag" data-i18n="recommendedTag">Recommended</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="targetConsoleDesc">Deploy the 3-service FDAI Console stack (ACA or AKS) with same-region PostgreSQL.</span>
                    </label>
                    <label class="seg-card" id="card-target-hub">
                      <input type="radio" name="install-target" value="lifecycle-hub">
                      <span class="seg-card-head">
                        <strong data-i18n="targetHubTitle">Always-on Lifecycle Hub (ACA)</strong>
                        <span class="seg-card-tag seg-card-tag--muted" data-i18n="targetHubTag">24/7 Fleet Hub</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="targetHubDesc">Deploy fdai-hub as a managed Container App. Supports 2-phase Contributor + Entra Admin handoff.</span>
                    </label>
                  </div>
                </div>
                <div class="field" id="console-runtime-field">
                  <span class="field-label" data-i18n="runtimePlatformLabel">Deployment runtime platform</span>
                  <div class="segmented-cards" role="radiogroup" aria-label="Deployment runtime platform" data-i18n-aria-label="runtimePlatformAria">
                    <label class="seg-card is-selected" id="card-runtime-aca">
                      <input type="radio" name="runtime-platform" value="container-apps" checked>
                      <span class="seg-card-head">
                        <strong data-i18n="runtimeAcaTitle">ACA (Azure Container Apps)</strong>
                        <span class="seg-card-tag" data-i18n="recommendedTag">Recommended</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="runtimeAcaDesc">Managed Container Apps runtime without Kubernetes cluster operations. Keyless ACA remains observation-only.</span>
                    </label>
                    <label class="seg-card" id="card-runtime-aks">
                      <input type="radio" name="runtime-platform" value="aks">
                      <span class="seg-card-head">
                        <strong data-i18n="runtimeAksTitle">AKS (Azure Kubernetes Service)</strong>
                        <span class="seg-card-tag seg-card-tag--muted" data-i18n="managedTag">Kubernetes</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="runtimeAksDesc">Kubernetes runtime with the full production baseline.</span>
                    </label>
                  </div>
                </div>
                <div class="field">
                  <span class="field-label" data-i18n="databaseModeLabel">Same-region PostgreSQL hosting</span>
                  <div class="segmented-cards" role="radiogroup" aria-label="Same-region PostgreSQL hosting" data-i18n-aria-label="databaseModeAria">
                    <label class="seg-card" id="card-db-managed">
                      <input type="radio" name="database-mode" value="managed">
                      <span class="seg-card-head">
                        <strong data-i18n="dbManagedTitle">Managed PostgreSQL Flexible Server</strong>
                        <span class="seg-card-tag seg-card-tag--muted" data-i18n="dbManagedTag">AKS default</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="dbManagedDesc">Azure PostgreSQL Flexible Server co-located in the same region (SSL, automated backups, PITR).</span>
                    </label>
                    <label class="seg-card is-selected" id="card-db-self-hosted">
                      <input type="radio" name="database-mode" value="self-hosted" checked>
                      <span class="seg-card-head">
                        <strong data-i18n="dbSelfHostedTitle">Self-hosted PostgreSQL 16 (pgvector)</strong>
                        <span class="seg-card-tag" data-i18n="selfHostedTag">ACA default</span>
                      </span>
                      <span class="seg-card-desc" data-i18n="dbSelfHostedDesc">AKS StatefulSet with Managed Disk PVC or ACA internal TCP container when Managed PG SKUs are restricted.</span>
                    </label>
                  </div>
                </div>
                  </div>
                </section>
                <section class="form-group" aria-labelledby="group-naming">
                  <div class="form-group-head">
                    <h3 id="group-naming" data-i18n="groupNaming">Names and region</h3>
                    <p class="hint" data-i18n="groupNamingHelp">Where the resources go and how they are named.</p>
                  </div>
                  <div class="form-group-body">
                <div id="names-restored" class="names-restored" hidden>
                  <span data-i18n="namesRestored">These are the names and region of your last plan.</span>
                  <button id="names-forget" type="button" class="link-btn" data-i18n="namesForget">Use the defaults</button>
                </div>
                <div id="org-prefix-card" class="org-prefix-card">
                  <div class="org-prefix-head">
                    <div class="org-prefix-title-wrap">
                      <strong class="org-prefix-title" data-i18n="orgPrefixCardTitle">Organization (Prefix) &amp; Resource Naming</strong>
                      <span id="org-prefix-mode-badge" class="rg-mode-badge" data-mode="auto" data-i18n="namingBadgeCaf">CAF Default</span>
                    </div>
                    <div class="naming-preset-group" role="group" aria-label="Naming presets" data-i18n-aria-label="namingPresetsAria">
                      <button type="button" id="preset-caf" class="naming-preset-pill is-active" data-naming-preset="caf" data-i18n="namingPresetCaf">CAF Default</button>
                      <button type="button" id="preset-org" class="naming-preset-pill" data-naming-preset="org" data-i18n="namingPresetOrg">Org Standard</button>
                      <button type="button" id="preset-template" class="naming-preset-pill" data-naming-preset="template" data-i18n="namingPresetTemplate">Custom Template</button>
                    </div>
                  </div>
                  <div class="org-prefix-inputs">
                    <div class="field compact-field">
                      <label class="field-label" for="naming-org" data-i18n="namingOrgLabel">Organization / Prefix</label>
                      <input id="naming-org" type="text" maxlength="12" placeholder="acme" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="naming-system" data-i18n="namingSystemLabel">System code</label>
                      <input id="naming-system" type="text" maxlength="12" value="fdai" placeholder="fdai" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="naming-env" data-i18n="namingEnvLabel">Environment (optional)</label>
                      <input id="naming-env" type="text" maxlength="8" aria-describedby="naming-token-error" placeholder="prd / stg / dev" autocomplete="off" spellcheck="false">
                    </div>
                  </div>
                  <p id="naming-token-error" class="field-error" role="alert" hidden></p>
                  <div id="naming-abbr" class="naming-abbr" role="group" aria-labelledby="naming-abbr-title" aria-describedby="naming-abbr-help" hidden>
                    <div class="naming-abbr-head">
                      <strong id="naming-abbr-title" data-i18n="namingAbbrTitle">Resource abbreviations</strong>
                      <button id="open-naming-abbr-btn" type="button" class="link-btn" data-i18n="namingAbbrAll">All abbreviations ▾</button>
                    </div>
                    <p id="naming-abbr-help" class="hint" data-i18n="namingAbbrHelp">The short word for the resource type in every name. A change here updates all names of that type.</p>
                    <div class="naming-abbr-grid">
                      <div class="field compact-field" data-abbr-field="subnet"><label class="field-label" for="tc-subnet" data-i18n="namingAbbrSubnet">Subnet</label><input id="tc-subnet" data-tc="subnet" type="text" maxlength="10" value="snet" autocomplete="off" spellcheck="false"></div>
                      <div class="field compact-field" data-abbr-field="pe"><label class="field-label" for="tc-pe">Private Endpoint</label><input id="tc-pe" data-tc="pe" type="text" maxlength="10" value="pep" autocomplete="off" spellcheck="false"></div>
                      <div class="field compact-field" data-abbr-field="psc"><label class="field-label" for="tc-psc" data-i18n="namingAbbrPsc">Private Service connection</label><input id="tc-psc" data-tc="psc" type="text" maxlength="10" value="psc" autocomplete="off" spellcheck="false"></div>
                      <div class="field compact-field" data-abbr-field="storage"><label class="field-label" for="tc-storage" data-i18n="namingAbbrStorage">Storage account</label><input id="tc-storage" data-tc="storage" type="text" maxlength="10" value="st" autocomplete="off" spellcheck="false"></div>
                    </div>
                  </div>
                  <div class="org-prefix-summary">
                    <span id="org-prefix-live-summary" class="org-prefix-live-text mono-id"></span>
                    <button id="open-naming-details-btn" type="button" class="link-btn" data-i18n="openNamingDetails">Templates &amp; all resource names ▾</button>
                  </div>
                  <div id="global-names" class="global-names" hidden>
                    <p id="global-names-text" role="status"></p>
                    <ul id="global-names-list" hidden></ul>
                    <button id="global-names-edit" type="button" class="link-btn" hidden data-i18n="globalNamesEdit">Change the name</button>
                  </div>
                  <p class="hint" data-i18n="namesSavedHint">The Hub saves the names and region when you create the plan, and fills them in again after you reinstall the Hub.</p>
                </div>
                <div class="field-grid">
                  <div class="field" id="region-field">
                    <label class="field-label" for="region" data-i18n="region">Azure region</label>
                    <select id="region" name="region" aria-describedby="region-help">
                      <option value="koreacentral" selected>koreacentral — Korea Central</option>
                      <option value="koreasouth">koreasouth — Korea South</option>
                      <option value="japaneast">japaneast — Japan East</option>
                      <option value="japanwest">japanwest — Japan West</option>
                      <option value="eastasia">eastasia — East Asia</option>
                      <option value="southeastasia">southeastasia — Southeast Asia</option>
                      <option value="eastus">eastus — East US</option>
                      <option value="eastus2">eastus2 — East US 2</option>
                      <option value="westus2">westus2 — West US 2</option>
                      <option value="westus3">westus3 — West US 3</option>
                      <option value="centralus">centralus — Central US</option>
                      <option value="westeurope">westeurope — West Europe</option>
                      <option value="northeurope">northeurope — North Europe</option>
                      <option value="swedencentral">swedencentral — Sweden Central</option>
                      <option value="uksouth">uksouth — UK South</option>
                      <option value="australiaeast">australiaeast — Australia East</option>
                    </select>
                    <p id="region-help" class="hint" data-i18n="regionSelectHelp">Azure region where compute, VNet, ACR, and PostgreSQL are co-located. Change regions if your subscription lacks SKU or networking quota.</p>
                  </div>
                  <div class="field rg-field">
                    <div class="rg-field-head">
                      <label class="field-label" for="resource-group" data-i18n="resourceGroupLabel">Target resource group</label>
                      <span id="rg-mode-badge" class="rg-mode-badge" data-mode="auto" data-i18n="rgModeAuto">Auto-created if absent</span>
                      <button id="rg-reset-btn" type="button" class="link-btn rg-reset-btn" hidden data-i18n="rgResetAuto">Reset default</button>
                    </div>
                    <input id="resource-group" name="resource_group" type="text" maxlength="90" autocomplete="off" spellcheck="false" aria-describedby="rg-help">
                    <p id="rg-help" class="hint" data-i18n="resourceGroupHelp">Auto-generated by default and created automatically if absent. Edit anytime to use a custom or existing resource group name.</p>
                    <p id="rg-error" class="field-error" role="alert" hidden></p>
                  </div>
                </div>
                  </div>
                </section>
                <section class="form-group" aria-labelledby="group-network">
                  <div class="form-group-head">
                    <h3 id="group-network" data-i18n="groupNetwork">Network</h3>
                    <p class="hint" data-i18n="groupNetworkHelp">The FDAI VNet, who can reach the Console and how outbound traffic leaves.</p>
                  </div>
                  <div class="form-group-body">
                <div class="field-grid">
                  <div class="field field--full" id="network-access-field">
                    <label class="field-label" data-i18n="networkAccessLabel">Network isolation &amp; Private Endpoints</label>
                    <div class="net-mode-grid" role="radiogroup" aria-label="Network isolation mode" data-i18n-aria-label="networkAccessAria">
                      <label class="seg-card net-card">
                        <input type="radio" name="network-access-mode" value="public">
                        <span class="seg-card-head"><strong data-i18n="netModePublicTitle">Public</strong></span>
                        <span class="seg-card-desc" data-i18n="netModePublicDesc">Standard quick setup. Only ACA self-hosted NFS storage uses a Private Endpoint.</span>
                      </label>
                      <label class="seg-card net-card is-selected">
                        <input type="radio" name="network-access-mode" value="private-backends" checked>
                        <span class="seg-card-head"><strong data-i18n="netModePrivateBackendsTitle">Private Backends (PE, recommended)</strong></span>
                        <span class="seg-card-desc" data-i18n="netModePrivateBackendsDesc">Private Endpoints for ACR, PostgreSQL and Storage, and an internal-only Console. An AKS API server stays public.</span>
                      </label>
                      <label class="seg-card net-card">
                        <input type="radio" name="network-access-mode" value="full-private">
                        <span class="seg-card-head"><strong data-i18n="netModeFullPrivateTitle">Full Private (Closed Network)</strong></span>
                        <span class="seg-card-desc" data-i18n="netModeFullPrivateDesc">Private Backends plus a private AKS API server. Requires VPN, Bastion or a peered VNet.</span>
                      </label>
                    </div>
                    <details id="vnet-disclosure" class="setup-disclosure setup-disclosure--card">
                      <summary>
                        <span data-i18n="vnetSectionTitle">FDAI VNet</span>
                        <span id="vnet-summary-value" class="disclosure-pill"></span>
                      </summary>
                      <div class="field-grid">
                      <div class="field rg-field" id="vnet-name-field">
                        <div class="rg-field-head">
                          <label class="field-label" for="vnet-name" data-i18n="vnetNameLabel">FDAI VNet name</label>
                          <span id="vnet-mode-badge" class="rg-mode-badge" data-mode="auto" data-i18n="vnetModeAuto">Auto-created</span>
                          <button id="vnet-reset-btn" type="button" class="link-btn rg-reset-btn" hidden data-i18n="rgResetAuto">Reset default</button>
                        </div>
                        <input id="vnet-name" name="vnet_name" type="text" maxlength="64" autocomplete="off" spellcheck="false" aria-describedby="vnet-help">
                        <p id="vnet-help" class="hint" data-i18n="vnetHelp">Auto-named from your organization prefix or Microsoft CAF. Edit to override.</p>
                      </div>
                      <div class="field" id="vnet-cidr-field">
                        <div class="rg-field-head">
                          <label class="field-label" for="vnet-cidr" data-i18n="vnetCidrLabel">FDAI VNet range (CIDR, optional)</label>
                        </div>
                        <input id="vnet-cidr" name="vnet_cidr" type="text" maxlength="18" placeholder="10.42.0.0/24" autocomplete="off" spellcheck="false" aria-describedby="vnet-cidr-help">
                        <p id="vnet-cidr-help" class="hint" data-i18n="vnetCidrHelp">Leave empty to auto-select a free /24, or enter a private IPv4 CIDR (/16 to /25). It is hard to change after the installation.</p>
                        <p id="vnet-error" class="field-error" role="alert" hidden></p>
                      </div>
                      </div>
                    </details>
                    <div id="private-network-options" class="private-net-panel" hidden>
                      <p id="private-network-notice" class="hint private-net-notice" data-i18n="privateNetBackendsNotice">Enables ACR Premium SKU + Private Endpoints (ACR, PostgreSQL/Storage) and runs DB migrations inside the VNet.</p>
                      <div class="private-net-grid">
                        <div class="field">
                          <label class="field-label" for="egress-mode" data-i18n="egressModeLabel">Outbound path</label>
                          <select id="egress-mode" name="egress_mode" aria-describedby="egress-mode-help">
                            <option value="" data-i18n="egressChoose">Choose an outbound path</option>
                            <option value="udr" data-i18n="egressUdr">Hub route (UDR), no public IP</option>
                            <option value="nat" data-i18n="egressNat">NAT gateway, one egress public IP</option>
                            <option value="existing" data-i18n="egressExisting">Keep an existing installation unchanged</option>
                          </select>
                          <p id="egress-mode-help" class="hint"></p>
                        </div>
                        <div class="field">
                          <label class="field-label" for="private-dns-mode" data-i18n="privateDnsModeLabel">Private DNS Zones</label>
                          <select id="private-dns-mode" name="private_dns_mode">
                            <option value="auto" data-i18n="privateDnsAuto">Auto-create in target resource group</option>
                            <option value="existing" data-i18n="privateDnsExisting">Reuse existing central Private DNS RG</option>
                          </select>
                        </div>
                        <div class="field" id="private-dns-rg-field" hidden>
                          <label class="field-label" for="private-dns-rg" data-i18n="privateDnsRgLabel">Existing Private DNS resource group</label>
                          <input id="private-dns-rg" name="private_dns_resource_group" type="text" maxlength="90" placeholder="rg-hub-dns-prod" autocomplete="off" spellcheck="false">
                        </div>
                        <div class="field field--full" id="hub-vnet-id-field" hidden>
                          <label class="field-label" for="hub-vnet-picker" id="hub-vnet-picker-label" data-i18n="hubVnetLabel">Hub VNet</label>
                          <div class="hub-picker-row">
                            <select id="hub-vnet-picker" aria-describedby="hub-search-status hub-vnet-id-help"></select>
                            <button id="hub-search-again" type="button" class="link-btn" data-i18n="hubSearchAgain">Search again</button>
                          </div>
                          <p id="hub-search-status" class="hint" role="status"></p>
                          <div id="hub-vnet-manual" class="hub-manual-entry" hidden>
                            <label class="field-label" for="hub-vnet-id" id="hub-vnet-id-label" data-i18n="hubVnetIdLabel">Hub VNet resource ID</label>
                            <input id="hub-vnet-id" name="hub_vnet_id" type="text" maxlength="300" placeholder="/subscriptions/.../resourceGroups/.../providers/Microsoft.Network/virtualNetworks/..." autocomplete="off" spellcheck="false" aria-describedby="hub-vnet-id-help">
                          </div>
                          <p id="hub-vnet-id-help" class="hint" data-i18n="hubVnetIdHelp">The hub can be in another subscription. Setup creates the peering on both sides if your account may; otherwise it shows the command for the hub administrator.</p>
                        </div>
                        <div class="field field--full" id="peering-picker-field" hidden>
                          <label class="field-label" for="peering-picker" data-i18n="peeringPickerLabel">Peering</label>
                          <select id="peering-picker" aria-describedby="peering-picker-help"></select>
                          <p id="peering-picker-help" class="hint" role="status"></p>
                        </div>
                        <div class="field" id="app-subnet-field" hidden>
                          <label class="field-label" for="app-subnet-picker" data-i18n="appSubnetLabel">Subnet for the applications</label>
                          <select id="app-subnet-picker" aria-describedby="subnet-picker-help"></select>
                        </div>
                        <div class="field" id="endpoint-subnet-field" hidden>
                          <label class="field-label" for="endpoint-subnet-picker" data-i18n="endpointSubnetLabel">Subnet for the private endpoints</label>
                          <select id="endpoint-subnet-picker" aria-describedby="subnet-picker-help"></select>
                        </div>
                        <p id="subnet-picker-help" class="hint field--full" role="status" hidden></p>
                        <div class="field" id="fdai-peering-name-field" hidden>
                          <label class="field-label" for="fdai-peering-name" data-i18n="fdaiPeeringNameLabel">Peering name on the FDAI VNet</label>
                          <input id="fdai-peering-name" name="fdai_peering_name" type="text" maxlength="80" autocomplete="off" spellcheck="false" aria-describedby="fdai-peering-name-help">
                          <p id="fdai-peering-name-help" class="hint" data-i18n="peeringNameHelp">Both names are filled in from the VNet names. Change them if your organization uses another rule. Azure cannot rename a peering after it is created.</p>
                        </div>
                        <div class="field" id="hub-peering-name-field" hidden>
                          <label class="field-label" for="hub-peering-name" data-i18n="hubPeeringNameLabel">Peering name on the hub VNet</label>
                          <input id="hub-peering-name" name="hub_peering_name" type="text" maxlength="80" autocomplete="off" spellcheck="false" aria-describedby="fdai-peering-name-help">
                        </div>
                        <div class="field field--full" id="egress-next-hop-field" hidden>
                          <label class="field-label" for="next-hop-picker" data-i18n="nextHopLabel">Next hop</label>
                          <select id="next-hop-picker" aria-describedby="next-hop-status egress-next-hop-help"></select>
                          <p id="next-hop-status" class="hint" role="status"></p>
                          <div id="next-hop-manual" class="hub-manual-entry" hidden>
                            <label class="field-label" for="egress-next-hop-ip" data-i18n="egressNextHopLabel">Hub load balancer or firewall IP</label>
                            <input id="egress-next-hop-ip" name="egress_next_hop_ip" type="text" maxlength="15" placeholder="10.0.0.4" autocomplete="off" spellcheck="false" aria-describedby="egress-next-hop-help">
                          </div>
                          <p id="egress-next-hop-help" class="hint" data-i18n="egressNextHopHelp">Private IPv4 address of the internal load balancer (ILB) or firewall that forwards outbound traffic.</p>
                        </div>
                        <div class="field" id="console-allowed-cidrs-field">
                          <label class="field-label" for="console-allowed-cidrs" data-i18n="consoleAllowedCidrsLabel">Console HTTPS allowlist CIDRs (optional)</label>
                          <input id="console-allowed-cidrs" name="console_allowed_cidrs" type="text" maxlength="256" placeholder="203.0.113.0/24, 198.51.100.10/32" autocomplete="off" spellcheck="false" aria-describedby="console-allowed-cidrs-help">
                          <p id="console-allowed-cidrs-help" class="hint" data-i18n="consoleAllowedCidrsHelp">Leave empty unless strict IP allowlisting is required (Console is already protected by Entra ID). If set, enter your browser/office public egress IP — never a Jumpbox VM IP or private VNet CIDR, or outside browsers will see HTTP 403 RBAC: access denied.</p>
                        </div>
                      </div>
                      <p id="private-net-error" class="field-error" role="alert" hidden></p>
                      <div id="network-check-box" hidden>
                        <div class="pf-action-row">
                          <button id="check-network" type="button" class="pf-action-btn" data-i18n="checkNetwork">Check hub connection</button>
                        </div>
                        <p class="hint" data-i18n="checkNetworkHelp">Reads the hub, peering, address ranges and next hop. It creates nothing. Step 3 tests the live channels.</p>
                        <div id="network-check-live" class="net-check-live" hidden>
                          <p id="network-check-now"></p>
                          <div class="launch-bar net-check-bar" aria-hidden="true"><b></b></div>
                        </div>
                        <ul id="network-check-list" class="preflight-list" aria-live="polite"></ul>
                        <details id="network-check-commands" class="net-check-commands" hidden>
                          <summary id="network-check-commands-title"></summary>
                          <pre id="network-check-commands-text" tabindex="0" aria-labelledby="network-check-commands-title"></pre>
                        </details>
                      </div>
                    </div>
                  </div>
                </div>
                  </div>
                </section>
                <section class="form-group" aria-labelledby="group-access">
                  <div class="form-group-head">
                    <h3 id="group-access" data-i18n="groupAccess">Edition and access</h3>
                    <p class="hint" data-i18n="groupAccessHelp">What the Console offers, what it can read, and who owns it.</p>
                  </div>
                  <div class="form-group-body">
                <div class="field-grid">
                  <div class="field field--full" id="console-edition-field">
                    <label class="field-label" for="edition-select" data-i18n="editionLabel">Console Edition</label>
                    <select id="edition-select" name="edition">
                      <option value="lite-observe-alert" data-i18n="editionLite">Lite · Observe &amp; Alert (Free, watermark-free)</option>
                      <option value="standard-sre" data-i18n="editionStandard">Standard SRE (Signed entitlement or Trial watermark)</option>
                      <option value="full-enterprise" data-i18n="editionEnterprise">Full Enterprise (All 8 domains, signed entitlement)</option>
                      <option value="role-sre-agent" data-i18n="editionRoleSre">Role: SRE Agent</option>
                      <option value="role-change-management" data-i18n="editionRoleChange">Role: Change Management</option>
                      <option value="role-security-watch" data-i18n="editionRoleSecurity">Role: Security Watch</option>
                      <option value="role-finops-cost" data-i18n="editionRoleFinops">Role: FinOps &amp; Cost</option>
                    </select>
                    <p id="edition-entitlement-note" class="hint" data-i18n="editionLiteHint">Lite runs freely without a trial or watermark when all enabled panels stay inside the Lite allowlist.</p>
                    <div class="stencil-upload-row" hidden>
                      <label for="stencil-profile-file" class="muted" data-i18n="stencilFileLabel">Optional Stencil profile JSON (&lt;= 256 KiB):</label>
                      <input id="stencil-profile-file" type="file" accept="application/json,.json">
                      <span id="stencil-file-status" class="muted"></span>
                    </div>
                  </div>
                  <div class="field field--full" id="observe-scope-field">
                    <label class="field-label" for="observe-scope" data-i18n="observeScopeLabel">Scope to grant read access</label>
                    <select id="observe-scope" name="observe_scope" aria-describedby="observe-scope-help">
                      <option value="management-group" data-i18n="observeScopeMg">Management group (default: root)</option>
                      <option value="selected" data-i18n="observeScopeSelected">Subscriptions and resource groups that I select</option>
                      <option value="subscription" data-i18n="observeScopeSub">Installation subscription only</option>
                      <option value="rg" data-i18n="observeScopeRg">Resource groups by name</option>
                    </select>
                    <div id="observe-management-group-field" class="observe-scope-detail">
                      <label class="field-label" for="observe-management-group" data-i18n="observeMgLabel">Management group ID (optional)</label>
                      <input id="observe-management-group" name="observe_management_group" type="text" maxlength="90" placeholder="mg-platform" autocomplete="off" spellcheck="false" aria-describedby="observe-management-group-help observe-scope-error">
                      <p id="observe-management-group-help" class="hint" data-i18n="observeMgHelp">Leave empty for the root management group, which covers every subscription in the tenant.</p>
                      <label class="field-label" for="observe-reader-group" data-i18n="readerGroupLabel">Read role of the reader identities (up to 20)</label>
                      <select id="observe-reader-group" name="observe_reader_group" aria-describedby="observe-reader-group-help">
                        <option value="" data-i18n="readerGroupDefault">One assignment for each identity (default)</option>
                        <option value="create" data-i18n="readerGroupCreate">New Entra group, one assignment for all</option>
                        <option value="existing" data-i18n="readerGroupExisting">Existing Entra group</option>
                      </select>
                      <input id="observe-reader-group-id" type="text" maxlength="36" placeholder="00000000-0000-0000-0000-000000000000" autocomplete="off" spellcheck="false" data-i18n-aria-label="readerGroupIdLabel" aria-label="Object ID of the group" aria-describedby="observe-reader-group-help observe-scope-error" hidden>
                      <p id="observe-reader-group-help" class="hint" data-i18n="readerGroupHelp">Using a group needs the right to create Entra groups or to add members. Without the right to create one, the installation goes on with one assignment for each identity. Azure can take several hours to apply a group; regular collection works in the meantime. Use a group that is made only for this.</p>
                    </div>
                    <div id="observe-targets-field" class="observe-scope-detail" hidden>
                      <label for="observe-target-filter" data-i18n="observeFilterLabel">Find a subscription or resource group</label>
                      <div class="hub-picker-row">
                        <input id="observe-target-filter" type="search" maxlength="90" autocomplete="off" spellcheck="false" aria-describedby="observe-target-status observe-scope-error">
                        <button id="observe-search-again" type="button" class="link-btn" data-i18n="hubSearchAgain">Search again</button>
                      </div>
                      <div id="observe-target-list" class="observe-target-list" role="group" data-i18n-aria-label="observeListLabel" aria-label="Subscriptions and resource groups"></div>
                      <p id="observe-target-count" class="observe-target-count" role="status"></p>
                      <p id="observe-target-status" class="hint"></p>
                    </div>
                    <div id="observe-resource-groups-field" class="observe-scope-detail" hidden>
                      <label class="field-label" for="observe-resource-groups" data-i18n="observeRgsLabel">Resource groups (optional)</label>
                      <input id="observe-resource-groups" name="observe_resource_groups" type="text" maxlength="4600" placeholder="rg-app, rg-data" autocomplete="off" spellcheck="false" aria-describedby="observe-resource-groups-help observe-scope-error">
                      <p id="observe-resource-groups-help" class="hint" data-i18n="observeRgsHelp">Names in the installation subscription, separated by commas. Leave empty for the FDAI resource group only.</p>
                    </div>
                    <p id="observe-installed-note" class="hint observe-installed-note" role="status" hidden></p>
                    <p id="observe-scope-help" class="hint" data-i18n="observeScopeHelp">This is the most that FDAI can read. What it monitors is chosen after setup in Console Settings &gt; Monitoring Scope. Only read roles are granted, never permission to change resources. If your account cannot grant a role, setup continues and prints the commands for your administrator.</p>
                    <p id="observe-scope-error" class="field-error" role="alert" hidden></p>
                  </div>
                  <div class="field field--full" id="ai-model-field">
                    <label class="field-label" for="ai-model" data-i18n="aiModelLabel">AI model for chat</label>
                    <select id="ai-model" name="ai_model" aria-describedby="ai-model-help">
                      <option value="auto" data-i18n="aiModelAuto">Use an existing model, or create one (default)</option>
                      <option value="existing" data-i18n="aiModelExisting">Use an existing model only</option>
                    </select>
                    <p id="ai-model-help" class="hint" data-i18n="aiModelHelp">If the subscription has no Azure OpenAI account with a chat model, the installation creates both. You pay only for the tokens you use, plus the Private Endpoint in private modes. Azure can process requests outside the installation region. If a model can't be created, the installation continues without AI chat.</p>
                  </div>
                  <div class="field field--full" id="console-owner-id-field">
                    <label class="field-label" for="console-owner-id" data-i18n="consoleOwnerIdLabel">Initial Console Owner</label>
                    <input id="console-owner-id" name="console_owner_id" type="text" maxlength="128" placeholder="admin@contoso.com or 00000000-0000-0000-0000-000000000000" autocomplete="off" spellcheck="false" aria-describedby="console-owner-id-help console-owner-id-status console-owner-id-error">
                    <p id="console-owner-id-help" class="hint" data-i18n="consoleOwnerIdHelp">Your signed-in account is assigned automatically. To assign someone else, enter their email or Entra Object ID.</p>
                    <p id="console-owner-id-status" class="hint" role="status"></p>
                    <p id="console-owner-id-error" class="field-error" role="alert" hidden></p>
                  </div>
                </div>
                  </div>
                </section>
                <section class="form-group" aria-labelledby="group-details">
                  <div class="form-group-head">
                    <h3 id="group-details" data-i18n="groupDetails">Details</h3>
                    <p class="hint" data-i18n="groupDetailsHelp">Defaults work as they are. Open a row only when you need it.</p>
                  </div>
                  <div class="form-group-body">
                <details id="optional-fields-disclosure" class="setup-disclosure setup-disclosure--card">
                  <summary>
                    <span data-i18n="optionalFieldsTitle">Optional settings</span>
                    <span id="optional-fields-pill" class="disclosure-pill"></span>
                  </summary>
                  <p class="hint" data-i18n="optionalFieldsHelp">Tags, release version and Entra app. Every value has a default, so you can leave this section closed.</p>
                  <div class="field-grid">
                  <div class="field" id="resource-tags-field">
                    <label class="field-label" for="resource-tags" data-i18n="resourceTagsLabel">Azure resource tags (optional)</label>
                    <input id="resource-tags" name="resource_tags" type="text" maxlength="1024" value="env=prd, service=fdai" placeholder="env=prd, service=fdai" autocomplete="off" spellcheck="false" aria-describedby="resource-tags-help">
                    <p id="resource-tags-help" class="hint" data-i18n="resourceTagsHelp">Comma-separated key=value tags applied to the resource group and created Azure resources (required when Azure Policy enforces tags).</p>
                    <div id="resource-tags-policy-hint" class="pf-action-row" hidden>
                      <span id="resource-tags-policy-text" class="hint"></span>
                      <button id="apply-policy-tags-btn" type="button" class="quiet pf-action-btn" data-i18n="applyDetectedTags">Prefill detected tags</button>
                    </div>
                    <p id="resource-tags-error" class="field-error" role="alert" hidden></p>
                  </div>
                  <div class="field" id="release-version-field">
                    <label class="field-label" for="release-version-select" data-i18n="releaseVersionLabel">Release version</label>
                    <select id="release-version-select" name="release_version">
                      <option value="" data-i18n="releaseVersionLatest">Latest published (auto)</option>
                    </select>
                    <p id="release-version-help" class="hint" data-i18n="releaseVersionHelp">Defaults to the highest SemVer release on Release Hub. Select another version if needed.</p>
                  </div>
                  <div class="field field--full" id="console-entra-app-id-field">
                    <label class="field-label" for="console-entra-app-id" data-i18n="consoleEntraAppIdLabel">Pre-provisioned Entra App ID (optional · for split-privilege customers)</label>
                    <input id="console-entra-app-id" name="console_entra_app_id" type="text" maxlength="36" placeholder="00000000-0000-0000-0000-000000000000" autocomplete="off" spellcheck="false" aria-describedby="console-entra-app-id-help">
                    <p id="console-entra-app-id-help" class="hint" data-i18n="consoleEntraAppIdHelp">Leave empty to create/reuse the Entra Easy Auth app automatically. If your Entra administrator pre-created an app and added you as owner, paste its Application (client) ID here to avoid an Entra handoff pause.</p>
                    <p id="console-entra-app-id-error" class="field-error" role="alert" hidden></p>
                  </div>
                  </div>
                </details>
                <details id="naming-disclosure" class="setup-disclosure setup-disclosure--card">
                  <summary>
                    <span data-i18n="namingSectionTitle">Resource naming convention &amp; pre-creation name preview</span>
                    <span id="naming-preview-count" class="disclosure-pill"></span>
                  </summary>
                  <div class="naming-builder">
                    <div class="naming-mode-row">
                      <label class="naming-mode-opt"><input type="radio" name="naming-mode" value="caf" checked> <span data-i18n="namingModeCaf">Standard CAF (default)</span></label>
                      <label class="naming-mode-opt"><input type="radio" name="naming-mode" value="custom"> <span data-i18n="namingModeCustom">Custom organization pattern</span></label>
                      <div class="naming-toolbar">
                        <button id="naming-export-btn" type="button" class="quiet naming-tool-btn" data-i18n="namingExportBtn">Export JSON</button>
                        <button id="naming-import-btn" type="button" class="quiet naming-tool-btn" data-i18n="namingImportBtn">Import JSON</button>
                        <input id="naming-import-file" type="file" accept="application/json,.json" hidden>
                        <button id="naming-reset-overrides" type="button" class="link-btn" hidden data-i18n="namingResetOverrides">Reset manual edits</button>
                      </div>
                    </div>
                    <p class="hint" data-i18n="namingPatternHint">Default enterprise pattern: [org]-[system]-[type]-[role]-[env]-[workload]-[mgmt]-[zone] (empty tokens omitted; hyphens stripped automatically for ACR, Storage Account, and AKS Node Pool).</p>
                    <div id="naming-custom-fields" class="naming-grid" hidden>
                      <div class="field"><label class="field-label" for="naming-system-short" data-i18n="namingSystemShortLabel">System short (optional)</label><input id="naming-system-short" type="text" maxlength="6" placeholder="f" autocomplete="off" spellcheck="false"></div>
                      <div class="field"><label class="field-label" for="naming-workload" data-i18n="namingWorkloadLabel">Workload code</label><input id="naming-workload" type="text" maxlength="12" placeholder="web / core" autocomplete="off" spellcheck="false"></div>
                      <div class="field"><label class="field-label" for="naming-mgmt" data-i18n="namingMgmtLabel">Management code</label><input id="naming-mgmt" type="text" maxlength="12" placeholder="01" autocomplete="off" spellcheck="false"></div>
                      <div class="field"><label class="field-label" for="naming-zone" data-i18n="namingZoneLabel">Network zone (optional)</label><input id="naming-zone" type="text" maxlength="8" placeholder="pri / pub" autocomplete="off" spellcheck="false"></div>
                      <div class="field"><label class="field-label" for="naming-prefix" data-i18n="namingPrefixLabel">Extra prefix (optional)</label><input id="naming-prefix" type="text" maxlength="16" autocomplete="off" spellcheck="false"></div>
                      <div class="field"><label class="field-label" for="naming-postfix" data-i18n="namingPostfixLabel">Postfix (optional)</label><input id="naming-postfix" type="text" maxlength="16" autocomplete="off" spellcheck="false"></div>
                      <div class="field">
                        <label class="field-label" for="naming-delimiter" data-i18n="namingDelimiterLabel">Delimiter</label>
                        <select id="naming-delimiter">
                          <option value="-" data-i18n="delimHyphen">Hyphen (-)</option>
                          <option value="_" data-i18n="delimUnderscore">Underscore (_)</option>
                          <option value="" data-i18n="delimNone">None</option>
                        </select>
                      </div>
                    </div>
                    <details id="naming-templates-disclosure" class="setup-disclosure" hidden>
                      <summary data-i18n="namingTemplatesTitle">Custom pattern templates (token order per resource category)</summary>
                      <div class="naming-templates-box">
                        <div class="naming-token-chips" aria-label="Insert naming token">
                          <span class="naming-chips-label" data-i18n="namingTokensLabel">Insert token:</span>
                          <button type="button" class="naming-token-chip" data-insert-token="{org}">{org}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{system}">{system}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{system_short}">{system_short}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{env}">{env}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{region}">{region}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{type}">{type}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{role}">{role}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{workload}">{workload}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{mgmt}">{mgmt}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{zone}">{zone}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{index}">{index}</button>
                          <button type="button" class="naming-token-chip" data-insert-token="{uniq}">{uniq}</button>
                        </div>
                        <div class="naming-templates-grid">
                          <div class="field compact-field">
                            <label class="field-label" for="tpl-default" data-i18n="tplDefaultLabel">Default resources (RG, VNet, DB, AKS, UAMI, LAW)</label>
                            <input id="tpl-default" data-tpl="default" type="text" maxlength="96" placeholder="{org}-{system}-{type}-{role}-{env}-{mgmt}-{zone}" autocomplete="off" spellcheck="false">
                          </div>
                          <div class="field compact-field">
                            <label class="field-label" for="tpl-subnet" data-i18n="tplSubnetLabel">Subnets (ACA, PE, AKS)</label>
                            <input id="tpl-subnet" data-tpl="subnet" type="text" maxlength="96" placeholder="{org}-{system}-{type}-{role}-{zone}" autocomplete="off" spellcheck="false">
                          </div>
                          <div class="field compact-field">
                            <label class="field-label" for="tpl-container-app" data-i18n="tplContainerAppLabel">Container Apps &amp; Jobs (max 32 chars)</label>
                            <input id="tpl-container-app" data-tpl="container_app" type="text" maxlength="96" placeholder="{org}-{system}-{type}-{role}" autocomplete="off" spellcheck="false">
                          </div>
                          <div class="field compact-field">
                            <label class="field-label" for="tpl-alphanumeric" data-i18n="tplAlphanumericLabel">Alphanumeric only (ACR, Storage)</label>
                            <input id="tpl-alphanumeric" data-tpl="alphanumeric" type="text" maxlength="96" placeholder="{org}{system}{type}" autocomplete="off" spellcheck="false">
                          </div>
                        </div>
                      </div>
                    </details>
                    <details id="naming-typecodes-disclosure" class="setup-disclosure" hidden>
                      <summary data-i18n="namingTypeCodesTitle">All other resource abbreviations (rg, vnet, cr, psql, cae, ca, caj, log, ...)</summary>
                      <div class="naming-tc-grid">
                        <label><span>RG</span><input id="tc-rg" data-tc="rg" type="text" maxlength="10" value="rg" spellcheck="false"></label>
                        <label><span>VNet</span><input id="tc-vnet" data-tc="vnet" type="text" maxlength="10" value="vnet" spellcheck="false"></label>
                        <label><span>ACR</span><input id="tc-acr" data-tc="acr" type="text" maxlength="10" value="cr" spellcheck="false"></label>
                        <label><span>PostgreSQL</span><input id="tc-postgres" data-tc="postgres" type="text" maxlength="10" value="psql" spellcheck="false"></label>
                        <label><span>File Share</span><input id="tc-share" data-tc="share" type="text" maxlength="10" value="share" spellcheck="false"></label>
                        <label><span>AKS</span><input id="tc-aks" data-tc="aks" type="text" maxlength="10" value="aks" spellcheck="false"></label>
                        <label><span>AKS Node RG</span><input id="tc-aksnode" data-tc="aksnode" type="text" maxlength="10" value="rg" spellcheck="false"></label>
                        <label><span>ACA Env</span><input id="tc-cae" data-tc="cae" type="text" maxlength="10" value="cae" spellcheck="false"></label>
                        <label><span>Container App</span><input id="tc-ca" data-tc="ca" type="text" maxlength="10" value="ca" spellcheck="false"></label>
                        <label><span>ACA Job</span><input id="tc-caj" data-tc="caj" type="text" maxlength="10" value="caj" spellcheck="false"></label>
                        <label><span>Log Analytics</span><input id="tc-law" data-tc="law" type="text" maxlength="10" value="log" spellcheck="false"></label>
                        <label><span>Identity</span><input id="tc-uami" data-tc="uami" type="text" maxlength="10" value="id" spellcheck="false"></label>
                        <label><span>Entra App</span><input id="tc-entra" data-tc="entra" type="text" maxlength="10" value="app" spellcheck="false"></label>
                        <label><span>DNS Link</span><input id="tc-dnslink" data-tc="dnslink" type="text" maxlength="10" value="link" spellcheck="false"></label>
                        <label><span>Key Vault</span><input id="tc-kv" data-tc="kv" type="text" maxlength="10" value="kv" spellcheck="false"></label>
                        <label><span>Azure OpenAI</span><input id="tc-oai" data-tc="oai" type="text" maxlength="10" value="oai" spellcheck="false"></label>
                      </div>
                    </details>
                    <p id="naming-error" class="field-error" role="alert" hidden></p>
                    <div class="naming-preview-wrap">
                      <div class="naming-preview-head">
                        <strong data-i18n="namingPreviewHeading">Planned Azure resource names (editable before creation)</strong>
                        <span id="naming-preview-sync-note" class="muted"></span>
                      </div>
                      <table class="naming-table" aria-label="Planned Azure resource names">
                        <thead>
                          <tr>
                            <th data-i18n="namingColResource">Resource</th>
                            <th data-i18n="namingColName">Planned name</th>
                            <th data-i18n="namingColLen">Len</th>
                            <th data-i18n="namingColStatus">Check</th>
                          </tr>
                        </thead>
                        <tbody id="naming-preview-body"></tbody>
                      </table>
                    </div>
                    <p id="naming-fixed-note" class="naming-fixed-note" hidden></p>
                  </div>
                </details>
                <details id="step2-whitelist-disclosure" class="setup-disclosure setup-disclosure--card wl-disclosure">
                  <summary class="wl-disclosure-summary">
                    <span class="wl-disclosure-title" data-i18n="wlDisclosureTitle">Network, Private Endpoint &amp; Firewall Whitelist Preview</span>
                    <span id="step2-wl-summary-pills" class="wl-summary-pills"></span>
                  </summary>
                  <div id="step2-whitelist-card" class="wl-host"></div>
                </details>
                <details class="setup-disclosure">
                  <summary data-i18n="guidedSummaryToggle">View fixed target defaults &amp; limits</summary>
                  <dl id="guided-summary" class="guided-defaults" aria-label="Read-only deployment target" data-i18n-aria-label="readOnlyTargetAria">
                    <div><dt data-i18n="targetSubscription">Target subscription</dt><dd id="guided-subscription">Sign in first</dd></div>
                    <div><dt data-i18n="resourceGroupLabel">Target resource group</dt><dd id="guided-rg" class="mono-id">rg-fdai-aca-koreacentral</dd></div>
                    <div><dt data-i18n="reviewTargetVnet">Virtual Network (VNet)</dt><dd id="guided-vnet" class="mono-id">Auto · /24</dd></div>
                    <div><dt data-i18n="region">Azure region</dt><dd id="guided-region" class="mono-id">koreacentral</dd></div>
                    <div><dt data-i18n="databasePlacement">Database</dt><dd id="guided-database" data-i18n="dbPostgresFlex">PostgreSQL Flexible Server</dd></div>
                    <div><dt data-i18n="artifacts">Artifacts</dt><dd id="guided-artifacts" data-i18n="hubMode">Signed prebuilt images</dd></div>
                    <div><dt>Release Hub</dt><dd id="guided-release-hub" class="mono-id">https://hub.msfdai.com</dd></div>
                    <div><dt>Catalog release</dt><dd id="guided-catalog-release">Latest accepted</dd></div>
                    <div><dt data-i18n="cost">Monthly planning ceiling</dt><dd id="guided-cost">1500 USD</dd></div>
                    <div><dt data-i18n="approvalMode">Approval</dt><dd data-i18n="approvalContinuous">Continuous non-destructive</dd></div>
                  </dl>
                </details>
                <details id="hub-entra-config-card" class="setup-disclosure setup-disclosure--card" hidden>
                  <summary data-i18n="hubOptionsSummary">Always-on Hub options &amp; optional Entra Operator Auth (Phase 2)</summary>
                  <p class="hint" data-i18n="hubEntraDeferHint">Leave Entra fields blank if your Azure Contributor account cannot register Entra apps. Phase 1 deploys safely in fail-closed standby, and Step 4 generates the exact Redirect URI &amp; CLI handoff for your Entra admin.</p>
                  <div class="field-grid">
                    <div class="field compact-field">
                      <label class="field-label" for="hub-app-name" data-i18n="hubAppNameLabel">Container App name (optional)</label>
                      <input id="hub-app-name" type="text" maxlength="32" placeholder="ca-fdai-hub-krc-..." autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="hub-image" data-i18n="hubImageLabel">Hub container image (empty: newest published image)</label>
                      <input id="hub-image" type="text" maxlength="256" placeholder="registry/fdai-lifecycle-hub@sha256:..." autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="hub-entra-tenant-id" data-i18n="hubEntraTenantLabel">Entra Tenant ID (optional)</label>
                      <input id="hub-entra-tenant-id" type="text" maxlength="36" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="hub-entra-client-id" data-i18n="hubEntraClientLabel">Entra App Client ID (optional)</label>
                      <input id="hub-entra-client-id" type="text" maxlength="36" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field field--full">
                      <label class="field-label" for="hub-entra-operator-ids" data-i18n="hubEntraOperatorIdsLabel">Operator Entra Object IDs (optional, comma-separated)</label>
                      <input id="hub-entra-operator-ids" type="text" maxlength="400" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                  </div>
                </details>
                <p id="prepare-help" data-i18n="prepareHelp">The launcher fixes these defaults outside the browser. Review the target subscription and runtime, then deploy. Destructive changes still pause for exact confirmation.</p>
                  </div>
                </section>
              </fieldset>
            </form>
          </div>
          <div id="step-panel-3" class="step-panel decision-column" data-panel-step="3" hidden>
            <section id="review-section" aria-labelledby="review-heading" hidden>
              <div class="launch-head">
                <h2 id="review-heading" tabindex="-1" data-i18n="planReady">The installation plan is ready</h2>
                <div>
                  <span id="plan-time"></span>
                  <button id="decline" type="button" class="link-btn" disabled data-i18n="decline">Cancel plan</button>
                  <button id="launch-edit" type="button" class="link-btn" hidden data-i18n="dryRunEditTarget">Edit deployment target</button>
                </div>
              </div>
              <p id="review-version-mismatch" class="warning" hidden></p>
              <div id="expired" class="launch-note launch-note--expired" role="status" hidden>
                <p><strong data-i18n="planExpiredLead">Create the plan again to continue right away.</strong> <span id="expired-keep"></span></p>
                <div class="launch-buttons">
                  <button id="replan" type="button" data-i18n="replan">Create the same plan again</button>
                  <button id="expired-edit" type="button" class="secondary" data-i18n="dryRunEditTarget">Edit deployment target</button>
                </div>
              </div>
              <div id="review-summary-slot" class="slot">
                <dl id="launch-summary" class="launch-summary">
                  <div><dt data-i18n="sumPlace">Location</dt><dd id="launch-place">-</dd></div>
                  <div><dt data-i18n="sumNetwork">Network</dt><dd id="launch-network">-</dd></div>
                  <div><dt data-i18n="sumVersion">Version</dt><dd id="launch-version">-</dd></div>
                  <div><dt data-i18n="sumSubscription">Subscription</dt><dd id="launch-subscription">-</dd></div>
                </dl>
              </div>
              <div id="document-card" class="launch-card launch-deploy" role="region" aria-labelledby="document-heading" hidden>
                <div class="launch-deploy-top">
                  <div>
                    <div class="launch-row-title"><h3 id="document-heading" data-i18n="documentHeading">Network document</h3><span class="launch-tag" data-kind="recommended" data-i18n="documentTag">Recommended before the installation</span></div>
                    <p data-i18n="documentHelp">Give it to the network team first. It holds the architecture diagram, every address to open for the installation, the operation and the updates, the DNS settings and the permissions, so one firewall request is enough. You can also install without it.</p>
                  </div>
                  <div class="launch-buttons">
                    <button id="document-copy-request" type="button" class="secondary" data-i18n="documentCopy">Copy the firewall request</button>
                    <button id="document-download" type="button" data-i18n="documentDownload">Download the document</button>
                  </div>
                </div>
                <p id="document-range" class="launch-note" hidden data-i18n="documentRange">The IP range of the VNet is not set yet, so it is missing in the request. Enter it in step 2 first.</p>
                <details id="document-features" class="launch-more" hidden>
                  <summary><span data-i18n="documentFeatures">Choose what you will connect</span>&nbsp;<span id="document-features-count" class="launch-ref-note"></span></summary>
                  <p data-i18n="documentFeaturesHelp">Only the addresses of the chosen features go into the request. Choose what you plan to use later too, because each further opening takes its own request.</p>
                  <div id="document-feature-list" class="feature-groups"></div>
                </details>
              </div>
              <div id="checks-card" class="launch-card" role="region" aria-labelledby="checks-heading">
                <div class="launch-card-head">
                  <h3 id="checks-heading" data-i18n="checksHeading">Before you deploy</h3>
                  <span id="checks-note"></span>
                </div>
                <div id="prereq-row" class="launch-row" hidden>
                  <span class="launch-mark" aria-hidden="true"></span>
                  <div class="launch-row-main">
                    <div class="launch-row-title"><strong data-i18n="prereqHeading">Prerequisites</strong><span id="prereq-stat" class="launch-stat"></span></div>
                    <p id="prereq-help"></p>
                  </div>
                  <div class="launch-buttons"><button id="prereq-edit" type="button" class="secondary" data-i18n="dryRunEditTarget">Edit deployment target</button></div>
                  <details id="prereq-details" class="launch-row-sub launch-more">
                    <summary data-i18n="prereqMore">Show the items</summary>
                    <ul id="prereq-list" class="preflight-list"></ul>
                  </details>
                </div>
                <div id="checks-network-slot" class="slot">
                <div id="network-test-card" class="launch-row" role="group" aria-labelledby="network-test-heading" hidden>
                  <span class="launch-mark" aria-hidden="true"></span>
                  <div class="launch-row-main">
                    <div class="launch-row-title">
                      <strong id="network-test-heading" data-i18n="networkTestHeading">Network test</strong>
                      <span id="network-test-tag" class="launch-tag"></span>
                      <span id="network-test-badge" class="launch-stat" role="status"></span>
                      <span id="network-test-when" class="launch-when"></span>
                    </div>
                    <p id="network-test-help"></p>
                    <p id="network-test-now" class="launch-now" hidden></p>
                  </div>
                  <div class="launch-buttons">
                    <button id="network-copy-firewall" type="button" class="secondary" hidden data-i18n="copyFirewall">Copy firewall addresses</button>
                    <button id="network-copy-blocked" type="button" class="secondary" hidden data-i18n="copyBlocked">Copy blocked addresses</button>
                    <button id="network-test-edit" type="button" class="secondary" hidden data-i18n="dryRunEditTarget">Edit deployment target</button>
                    <button id="network-test-run" type="button" disabled data-i18n="networkTestRun">Start the test</button>
                    <button id="network-test-stop" type="button" class="secondary" hidden data-i18n="networkTestStop">Stop the test</button>
                  </div>
                  <div id="network-test-bar" class="launch-row-sub launch-bar" aria-hidden="true" hidden><b></b></div>
                  <ul id="network-test-blocked" class="launch-row-sub launch-blocked" hidden></ul>
                  <div id="network-test-evidence" class="launch-row-sub" role="group" aria-labelledby="network-test-evidence-title" hidden>
                    <div class="failure-handoff-head">
                      <strong id="network-test-evidence-title" data-i18n="networkDetailTitle">Details for the network team</strong>
                      <button id="network-copy-evidence" type="button" class="secondary" data-i18n="copyNetworkDetail">Copy the details</button>
                    </div>
                    <pre id="network-test-evidence-text" class="failure-handoff-pre" tabindex="0" aria-labelledby="network-test-evidence-title"></pre>
                  </div>
                  <div id="network-test-diagnosis" class="launch-row-sub" hidden>
                  <div id="network-test-handoff" hidden>
                    <div class="failure-handoff-head">
                      <strong id="network-test-handoff-role"></strong>
                      <button id="copy-network-handoff" type="button" class="secondary" data-i18n="copyFailureHandoff">Copy privileged CLI commands</button>
                    </div>
                    <pre id="network-test-handoff-code" class="failure-handoff-pre"></pre>
                  </div>
                  <div id="network-test-error" class="failure-error-detail-box" hidden>
                    <strong data-i18n="failureErrorDetailTitle">Azure error detail (redacted)</strong>
                    <pre id="network-test-error-code" class="failure-error-detail-pre"></pre>
                  </div>
                  </div>
                  <div id="network-test-ask" class="launch-row-sub launch-ask" role="group" aria-labelledby="network-test-confirm-text" hidden>
                    <p id="network-test-confirm-text" tabindex="-1"></p>
                    <div class="launch-buttons">
                      <button id="network-test-approve" type="button" data-i18n="networkTestApprove">Confirm and start the test</button>
                      <button id="network-test-dismiss" type="button" class="link-btn" data-i18n="abortCancelBtn">Cancel</button>
                    </div>
                  </div>
                  <details id="network-test-live" class="launch-row-sub launch-more" hidden>
                    <summary data-i18n="networkTestLive">Steps and log</summary>
                    <div class="net-live">
                      <ol id="network-test-steps" class="net-steps"></ol>
                      <div id="network-log-slot" class="net-log-slot"></div>
                    </div>
                  </details>
                  <details id="network-test-results" class="launch-row-sub launch-more" hidden>
                    <summary id="network-test-results-summary"></summary>
                    <ul id="network-test-list" class="preflight-list"></ul>
                  </details>
                </div>
                </div>
                <div id="dryrun-row" class="launch-row" role="group" aria-labelledby="dryrun-heading">
                  <span class="launch-mark" aria-hidden="true"></span>
                  <div class="launch-row-main">
                    <div class="launch-row-title">
                      <strong id="dryrun-heading" data-i18n="dryRunHeading">Dry run</strong>
                      <span id="dryrun-tag" class="launch-tag" data-i18n="tagOptional">Optional</span>
                      <span id="dryrun-stat" class="launch-stat" role="status"></span>
                      <span id="dryrun-when" class="launch-when"></span>
                    </div>
                    <p id="dryrun-help"></p>
                  </div>
                  <div class="launch-buttons">
                    <button id="dryrun-view-logs" type="button" class="link-btn" hidden data-i18n="dryRunViewLogs">Show the log</button>
                    <button id="dryrun-start" type="button" class="secondary" disabled data-i18n="dryRunStart">Start the dry run</button>
                  </div>
                  <details id="dryrun-results" class="launch-row-sub launch-more" hidden>
                    <summary id="dryrun-results-summary"></summary>
                    <ul id="dryrun-check-list" class="preflight-list"></ul>
                  </details>
                </div>
              </div>
              <div id="deploy-card" class="launch-card launch-deploy" role="region" aria-labelledby="deploy-heading">
                <div class="launch-deploy-top">
                  <div>
                    <h3 id="deploy-heading" data-i18n="deployHeading">Deployment</h3>
                    <p id="deploy-desc"></p>
                  </div>
                  <div class="launch-buttons"><button id="deploy-open" type="button" disabled aria-describedby="deploy-note" data-i18n="deployOpen">Deploy</button></div>
                </div>
                <p id="deploy-note" class="launch-note" hidden></p>
                <div id="dryrun-live-hint" class="launch-note" hidden>
                  <p data-i18n="dryRunEnableLiveHint">To deploy live Azure resources from this Hub, restart the server with live execution enabled:</p>
                  <div class="cmd-copy-row">
                    <code id="dryrun-live-cmd" class="mono-id">FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start</code>
                    <button id="copy-live-cmd" type="button" class="quiet" data-i18n="copyCmd">Copy</button>
                  </div>
                </div>
                <form id="decision-form" class="launch-ask" aria-labelledby="deploy-ask-title" hidden>
                  <strong id="deploy-ask-title" tabindex="-1"></strong>
                  <p id="deploy-ask-risk" hidden></p>
                  <p id="deploy-ask-text"></p>
                  <div id="installation-report-field" hidden>
                    <label class="checkbox-option"><input id="installation-report" type="checkbox" checked aria-describedby="installation-report-note"><span data-i18n="installationReport">Report this installation to the Release Hub</span></label>
                    <p id="installation-report-note" class="hint"></p>
                  </div>
                  <details class="launch-more">
                    <summary data-i18n="installationSerialOpen">Enter a customer installation serial (optional)</summary>
                    <div id="installation-serial-field" class="field">
                      <label class="field-label" for="installation-serial" data-i18n="installationSerial">Customer installation serial (optional)</label>
                      <input id="installation-serial" type="password" maxlength="19" autocomplete="off" aria-describedby="installation-serial-note">
                      <p id="installation-serial-note" class="hint" data-i18n="installationSerialNote">Sends the approved tenant and subscription to the Release Hub for enrollment, not license activation.</p>
                    </div>
                  </details>
                  <div class="launch-buttons">
                    <button id="deploy-test-first" type="button" hidden data-i18n="deployTestFirst">Test first</button>
                    <button id="approve" type="submit" disabled data-i18n="approveLive">Confirm and deploy</button>
                    <button id="deploy-dismiss" type="button" class="link-btn" data-i18n="abortCancelBtn">Cancel</button>
                  </div>
                </form>
              </div>
              <div id="review-refs-slot" class="slot">
              <div id="launch-refs" class="launch-refs">
              <details id="recovery-section" class="launch-ref" hidden>
                <summary><span data-i18n="recovery">Other ways</span><span class="launch-ref-note" data-i18n="recoveryNote">Inspect the saved state, reset the setup</span></summary>
                <div class="launch-ref-body">
                  <p data-i18n="recoveryHelp">Inspect the saved state or reset the setup.</p>
                  <div class="launch-buttons">
                    <button id="inspect" type="button" class="secondary" disabled data-i18n="inspect">Inspect the saved state</button>
                    <button id="reset" type="button" class="secondary" disabled data-i18n="reset">Reset setup</button>
                  </div>
                  <div id="recovery-request-slot" class="slot"></div>
                  <div id="recovery-diag-slot" class="slot"></div>
                </div>
              </details>
              <details id="review-target-details" class="launch-ref">
                <summary><span data-i18n="refSettings">All settings</span><span class="launch-ref-note" data-i18n="refSettingsNote">Subscription, region, tags, read access, AI model</span></summary>
                <div class="launch-ref-body">
                <dl id="review-target-grid" class="review-target-grid" aria-label="Deployment target blueprint" data-i18n-aria-label="reviewTargetBlueprintAria">
                  <div class="rt-sub"><dt data-i18n="reviewTargetSubscription">Azure subscription</dt><dd id="review-target-sub">-</dd></div>
                  <div id="review-tenant-row" hidden><dt data-i18n="reviewTargetTenant">Azure tenant</dt><dd id="review-target-tenant">-</dd></div>
                  <div class="rt-rg"><dt data-i18n="reviewTargetRg">Target resource group</dt><dd class="review-rg-cell"><span id="review-target-rg" class="mono-strong">-</span><span id="review-target-rg-badge" class="rg-mode-badge" data-mode="auto"></span></dd></div>
                  <div id="review-tags-row" hidden><dt data-i18n="reviewTargetTags">Azure resource tags</dt><dd id="review-target-tags" class="mono-id">-</dd></div>
                  <div class="rt-vnet"><dt data-i18n="reviewTargetVnet">Virtual Network (VNet)</dt><dd id="review-target-vnet" class="mono-id">-</dd></div>
                  <div class="rt-net"><dt data-i18n="reviewTargetNetwork">Network isolation</dt><dd id="review-target-network">-</dd></div>
                  <div class="rt-region"><dt data-i18n="reviewTargetRegion">Azure region</dt><dd id="review-target-region" class="mono-id">-</dd></div>
                  <div class="rt-runtime"><dt data-i18n="reviewTargetRuntime">Runtime &amp; database</dt><dd id="review-target-runtime">-</dd></div>
                  <div class="rt-edition"><dt data-i18n="reviewTargetEdition">Edition &amp; artifacts</dt><dd id="review-target-edition">-</dd></div>
                  <div class="rt-time"><dt data-i18n="reviewTargetTime">Estimated time</dt><dd><span id="review-target-time">-</span><span id="review-target-time-note" class="hint"></span></dd></div>
                  <div id="review-observe-row" class="rt-observe" hidden><dt data-i18n="reviewTargetObserve">Read access</dt><dd id="review-target-observe">-</dd></div>
                  <div id="review-ai-row" class="rt-observe" hidden><dt data-i18n="reviewTargetAi">AI model for chat</dt><dd id="review-target-ai">-</dd></div>
                  <div class="rt-resources"><dt data-i18n="reviewTargetResources">Azure resources</dt><dd id="review-target-resources" class="resource-chip-list">-</dd></div>
                  <div id="review-policy-overrides-row" hidden><dt data-i18n="reviewPolicyOverrides">Azure Policy-derived deploy options</dt><dd><code id="review-policy-overrides" class="mono-id"></code><span class="hint" data-i18n="reviewPolicyOverridesHelp">These options are appended to the deploy command because of your Azure Policy assignments. Approving the plan approves them.</span></dd></div>
                </dl>
                </div>
              </details>
              <details id="review-planned-card" class="launch-ref" hidden>
                <summary><span id="review-planned-heading">Names of the resources to create</span><span id="review-planned-count" class="launch-ref-note"></span></summary>
                <div class="launch-ref-body">
                  <p id="review-planned-help" class="hint" data-i18n="reviewPlannedHelp">Verify every exact Azure resource name below before approving creation. These names are locked into the plan digest.</p>
                  <table class="naming-table naming-table--readonly" aria-label="Confirmed Azure resource names">
                    <thead>
                      <tr>
                        <th data-i18n="namingColResource">Resource</th>
                        <th data-i18n="namingColName">Exact name to create</th>
                        <th data-i18n="namingColSource">Source</th>
                      </tr>
                    </thead>
                    <tbody id="review-planned-body"></tbody>
                  </table>
                  <p id="review-fixed-note" class="naming-fixed-note" hidden></p>
                </div>
              </details>
              <div id="review-whitelist-row" class="launch-ref-row" hidden>
                <details id="review-whitelist-details" class="launch-ref">
                  <summary><span data-i18n="refNetwork">Network diagram and firewall list</span><span id="review-whitelist-count" class="launch-ref-note"></span></summary>
                  <section id="review-whitelist-card" class="wl-host wl-host--review" hidden aria-label="Network & firewall whitelist"></section>
                </details>
                <div class="launch-buttons">
                  <button id="network-download-xlsx" type="button" class="secondary" data-i18n="downloadExcel">Download Excel</button>
                </div>
              </div>
              <details id="review-tech-details" class="launch-ref">
                <summary data-i18n="reviewTechSummary">Technical details &amp; verification digest</summary>
                <div class="launch-ref-body">
                  <p id="review-title" class="review-subtitle"></p>
                  <dl class="metadata review-metadata">
                    <div><dt data-i18n="reviewId">Review</dt><dd id="review-id" class="mono-id"></dd></div>
                    <div><dt data-i18n="digest">Plan digest</dt><dd id="review-digest" class="mono-id"></dd></div>
                    <div><dt data-i18n="expires">Expires</dt><dd id="review-expires" class="mono-id"></dd></div>
                  </dl>
                  <ul id="review-details" class="review-details"></ul>
                </div>
              </details>
              <details id="console-ip-allowlist-notice-section" class="launch-ref" hidden>
                <summary><span data-i18n="consoleIpAllowlistTitle">Addresses that can open Console</span><span id="console-ip-allowlist-count" class="launch-ref-note"></span></summary>
                <div class="launch-ref-body">
                  <p id="console-ip-allowlist-desc" data-i18n="consoleIpAllowlistDesc">Only browsers from the allowed public addresses can open Console.</p>
                  <pre id="console-ip-allowlist-cli" class="run-code"></pre>
                  <button id="copy-console-ip-allowlist-cli" type="button" class="secondary" data-i18n="copyConsoleIpAllowlistCli">Copy IP allowlist CLI</button>
                </div>
              </details>
              <details id="ready-record" class="launch-ref" hidden>
                <summary><span data-i18n="readyRecord">Installation record</span><span id="ready-record-note" class="launch-ref-note"></span></summary>
                <div class="launch-ref-body"><div id="ready-board-slot" class="slot"></div></div>
              </details>
              </div>
              </div>
            </section>
            <div id="run-head" class="launch-head" hidden>
              <div role="status" class="run-title"><h2 id="run-heading"></h2></div>
              <div><span id="run-meta"></span></div>
            </div>
            <div id="run-summary-slot" class="slot"></div>
            <div id="run-now" class="launch-card run-card" role="region" aria-labelledby="stage-progress-label" hidden>
              <div class="run-row">
                <div><span id="stage-progress-step"></span><h3 id="stage-progress-label"></h3></div>
                <div class="run-time-left"><strong id="fact-remaining"></strong><span id="fact-elapsed"></span></div>
              </div>
              <div id="provision-meter" class="run-bar" role="progressbar" aria-labelledby="stage-progress-label" aria-valuemin="0" aria-valuemax="8" aria-valuenow="0"></div>
              <div class="run-row run-row--middle">
                <p id="run-line"><strong data-i18n="runNow">Now:</strong> <span id="run-line-text"></span> <span id="live-heartbeat"></span></p>
                <div class="launch-buttons"><button id="abort-bootstrap" type="button" class="secondary"></button></div>
              </div>
              <div id="run-wait" class="launch-note" role="status" hidden>
                <strong id="run-wait-title"></strong>
                <p id="run-wait-text"></p>
              </div>
              <div id="abort-confirm-panel" class="launch-ask" role="group" aria-labelledby="abort-ask-title" hidden>
                <strong id="abort-ask-title" tabindex="-1"></strong>
                <p id="abort-ask-text"></p>
                <div class="launch-buttons">
                  <button id="abort-confirm-submit" type="button" class="secondary"></button>
                  <button id="abort-confirm-cancel" type="button" class="link-btn"></button>
                </div>
              </div>
            </div>
              <div id="orphan-running-banner" class="launch-card run-card orphan-running-banner" data-kind="note" role="alert" hidden>
                <strong data-i18n="orphanRunningTitle">A previous deployment is still running</strong>
                <p id="orphan-running-detail" data-i18n="orphanRunningHelp">A deploy script started before this Lifecycle Hub restarted is still running. Resume is disabled until it finishes or you stop it.</p>
                <div class="button-row">
                  <button id="kill-orphan" type="button" class="quiet danger-quiet" hidden data-i18n="killOrphanBtn">Stop orphaned deployment</button>
                </div>
                <div id="kill-orphan-confirm-panel" class="abort-confirm-panel" hidden>
                  <label for="kill-orphan-confirm-input" data-i18n="killOrphanPrompt">Type STOP to terminate the orphaned deploy script (SIGTERM, then SIGKILL after a grace period):</label>
                  <div class="abort-confirm-row">
                    <input id="kill-orphan-confirm-input" type="text" autocomplete="off" spellcheck="false" placeholder="STOP">
                    <button id="kill-orphan-confirm-submit" type="button" class="secondary" disabled data-i18n="killOrphanConfirmBtn">Confirm stop</button>
                    <button id="kill-orphan-confirm-cancel" type="button" class="quiet" data-i18n="abortCancelBtn">Cancel</button>
                  </div>
                </div>
              </div>
            <div id="failure-diagnosis-card" class="launch-card run-card" role="region" aria-labelledby="failure-diag-heading" hidden>
              <h3 id="failure-diag-heading"></h3>
              <p id="failure-diag-category-hint" hidden></p>
              <p id="failure-diag-text"></p>
              <ul id="failure-plan-list" class="preflight-list" hidden></ul>
              <p id="resume-checkpoint-detail" hidden></p>
              <p id="failure-wrong-role-note" class="failure-wrong-role-note" hidden></p>
              <div id="failure-tag-recovery-box" class="failure-tag-recovery-box" hidden>
                <label class="field-label" for="recovery-resource-tags" data-i18n="recoveryTagsLabel">Required Azure tags (key=value, comma-separated)</label>
                <input id="recovery-resource-tags" type="text" maxlength="1024" placeholder="env=prd, service=fdai" autocomplete="off" spellcheck="false">
                <div id="recovery-tags-allowed" class="recovery-tags-allowed" hidden></div>
                <p id="recovery-tags-help" class="hint" data-i18n="recoveryTagsHelp">Enter values for each required tag and click Apply changes &amp; continue to retry without resetting.</p>
                <p id="recovery-tags-error" class="field-error" role="alert" hidden></p>
              </div>
              <div id="failure-region-recovery-box" class="failure-tag-recovery-box" hidden>
                <label class="field-label" for="recovery-region" data-i18n="recoveryRegionLabel">Allowed Azure region</label>
                <select id="recovery-region"></select>
                <p id="recovery-region-help" class="hint" data-i18n="recoveryRegionHelp">Choose an Azure region permitted by policy, then continue without resetting your setup.</p>
              </div>
              <div id="failure-network-recovery-box" class="failure-tag-recovery-box" hidden>
                <label class="field-label" for="recovery-network-mode" data-i18n="recoveryNetworkLabel">Network isolation mode</label>
                <select id="recovery-network-mode">
                  <option value="private-backends">private-backends (Private Endpoints)</option>
                  <option value="full-private">full-private (Internal only + Private Endpoints)</option>
                  <option value="public">public</option>
                </select>
                <p id="recovery-network-help" class="hint" data-i18n="recoveryNetworkHelp">A private network needs an outbound path, so choosing one opens the setup form for a new plan.</p>
              </div>
              <div id="failure-handoff-box" class="run-step" hidden>
                <span class="run-step-num" aria-hidden="true">1</span>
                <div>
                  <strong data-i18n="handoffStepCommand">Give this command to an administrator</strong>
                  <p id="failure-handoff-role-title" class="run-sub"></p>
                  <pre id="failure-handoff-code" class="run-code"></pre>
                  <button id="copy-failure-handoff" type="button" class="secondary" data-i18n="copyCommand">Copy the command</button>
                </div>
              </div>
              <div id="failure-entra-recovery-box" class="run-step" hidden>
                <span class="run-step-num" aria-hidden="true">2</span>
                <div>
                  <label class="field-label" for="recovery-entra-app-id" data-i18n="recoveryEntraAppIdLabel">Enter the app ID that the command prints</label>
                  <input id="recovery-entra-app-id" type="text" maxlength="64" placeholder="00000000-0000-0000-0000-000000000000" autocomplete="off" spellcheck="false" aria-describedby="recovery-entra-app-id-error">
                  <p id="recovery-entra-app-id-error" class="field-error" role="alert" hidden></p>
                </div>
              </div>
              <div id="handoff-verify-panel" class="handoff-verify-panel" role="status" hidden>
                <p id="handoff-verify-summary" class="handoff-verify-summary"></p>
                <ul id="handoff-verify-list" class="handoff-verify-list"></ul>
              </div>
              <div class="launch-buttons run-buttons">
                <button id="verify-handoff-btn" type="button" hidden data-i18n="verifyHandoff">Check and continue</button>
                <button id="apply-recovery-continue" type="button" hidden data-i18n="applyContinueResume">Apply changes &amp; continue</button>
                <button id="resume" type="button" disabled data-i18n="resume">Resume</button>
                <button id="recovery-edit" type="button" class="secondary" disabled data-i18n="dryRunEditTarget">Edit deployment target</button>
              </div>
              <details id="stop-summary-box" class="launch-more" hidden>
                <summary data-i18n="stopSummaryResources">Resources in progress when it stopped</summary>
                <p id="stop-summary-stage"></p>
                <ul id="stop-summary-resources" class="review-details" hidden></ul>
                <p id="stop-summary-guidance"></p>
              </details>
              <details id="failure-more" class="launch-more" hidden>
                <summary id="failure-more-title"></summary>
                <p id="failure-more-text" hidden></p>
                <pre id="failure-error-detail-code" class="run-code" hidden></pre>
              </details>
            </div>
            <div id="run-network-card" class="launch-card" hidden></div>
            <div id="run-board-slot" class="slot">
            <div id="run-board" class="run-board">
            <section id="stages-section" class="launch-card" aria-labelledby="stages-heading" hidden>
              <h3 id="stages-heading" class="sr-only" data-i18n="stagesTitle">Setup progress</h3>
              <p id="stages-summary" class="sr-only"></p>
              <ol id="provision-stages" class="provision-stages"></ol>
            </section>
            <section id="live-console" class="live-console" data-live="false" aria-labelledby="live-console-heading" hidden>
              <div class="live-console-head">
                <span class="live-console-light" aria-hidden="true"></span>
                <h2 id="live-console-heading" data-i18n="liveLogTitle">Live log</h2>
                <span id="live-console-state" class="live-console-state"></span>
                <span id="live-console-age" class="live-console-age"></span>
                <select id="log-level-filter" aria-label="Log level filter" data-i18n-aria-label="logLevelFilterAria">
                  <option value="all" data-i18n="logAll">All</option>
                  <option value="warn" data-i18n="logWarn">Warn</option>
                  <option value="error" data-i18n="logError">Error</option>
                </select>
              </div>
              <div id="live-console-body" class="live-console-body" role="region" tabindex="0" aria-labelledby="live-console-heading">
                <div id="bootstrap-log-stream" class="log-stream" role="log" aria-live="polite" aria-labelledby="live-console-heading"></div>
                <p id="live-console-empty" class="live-console-empty" data-i18n="noDiagnosticLogs">(no diagnostic logs yet)</p>
                <div id="live-console-tail" class="live-console-tail" aria-hidden="true" hidden>
                  <span class="dots6" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i><i></i></span>
                  <span id="live-console-now"></span>
                </div>
              </div>
              <button id="live-console-follow" type="button" class="live-console-follow" hidden data-i18n="liveLogFollow">Jump to the newest line</button>
            </section>
            </div>
            </div>
            <div id="run-refs-slot" class="slot"></div>
            <details id="advanced-diag-details" class="setup-disclosure setup-disclosure--card">
              <summary>
                <span data-i18n="advancedDiagToggle">Preflight checks, diagnostics &amp; scope</span>
                <span id="preflight-summary-pill" class="disclosure-pill"></span>
              </summary>
              <div class="advanced-diag-stack">
                <section id="next-section" aria-labelledby="next-heading">
                  <h2 id="next-heading" data-i18n="next">Review, apply, verify</h2>
                  <ol class="next-steps">
                    <li data-i18n="nextReview">Review the actual plan, immutable digest, scope, and confirmation.</li>
                    <li data-i18n="nextApply">Approve each stage separately and follow its reported progress.</li>
                    <li data-i18n="nextVerify">Open Console only after authoritative readiness verification.</li>
                  </ol>
                  <p class="muted" data-i18n="disconnect">You can reconnect to observe the same job. Closing this page does not cancel it or submit another installation.</p>
                </section>
                <section id="preflight-section" class="preflight-card" aria-labelledby="preflight-heading">
                  <div class="section-heading">
                    <h2 id="preflight-heading" data-i18n="preflightTitle">Preflight checklist</h2>
                    <button id="refresh-preflight" type="button" class="quiet" data-i18n="preflightRefresh">Re-check</button>
                  </div>
                  <div id="toolchain-chips" class="toolchain-chips" aria-label="Local CLI toolchain" data-i18n-aria-label="toolchainAria"></div>
                  <ul id="preflight-list" class="preflight-list" aria-live="polite"></ul>
                </section>
                <div id="diagnostics-home" class="slot">
                <section id="diagnostics-section" class="diagnostics-card" aria-labelledby="diagnostics-heading">
                  <div class="section-heading">
                    <h2 id="diagnostics-heading" data-i18n="diagnosticsTitle">Live diagnostics &amp; rollback guard</h2>
                    <div class="diag-toolbar">
                      <button id="copy-diagnostics" type="button" class="quiet" data-i18n="copyDiagnostics">Copy diagnostic JSON</button>
                      <button id="show-rollback-plan" type="button" class="quiet" data-i18n="rollbackGuide">Rollback checklist</button>
                    </div>
                  </div>
                  <div id="rollback-plan-drawer" class="rollback-drawer" hidden>
                    <strong data-i18n="rollbackPlanTitle">Non-destructive rollback checklist</strong>
                    <ol id="rollback-steps" class="rollback-steps"></ol>
                  </div>
                </section>
                </div>
                <section class="scope-notes" aria-labelledby="scope-heading">
                  <h3 id="scope-heading" data-i18n="scope">Installation scope</h3>
                  <p data-i18n="enrollment">Installation does not enroll this target in managed lifecycle or prove managed-lifecycle readiness.</p>
                  <p data-i18n="offline">Offline installation is not supported in this screen. The existing signed offline CLI workflow remains unchanged.</p>
                </section>
              </div>
            </details>
          </div>
          <div id="step-panel-4" class="step-panel" data-panel-step="4" hidden>
            <section id="ready-section" aria-labelledby="ready-heading" hidden>
              <div class="launch-head">
                <h2 id="ready-heading" data-i18n="readyTitle">The installation is complete</h2>
                <div><span id="ready-meta"></span></div>
              </div>
              <div id="ready-summary-slot" class="slot"></div>
              <p id="console-unavailable" class="warning" hidden data-i18n="consoleUnavailable">A safe HTTPS Console destination is unavailable. Inspect the deployment before continuing.</p>
              <div id="execution-notes-box" class="resume-checkpoint-box" role="note" hidden>
                <strong data-i18n="executionNotesTitle">Completion notes</strong>
                <ul id="execution-notes-list" class="review-details"></ul>
              </div>
              <div id="ready-card" class="launch-card run-card" data-kind="ok" role="region" aria-labelledby="ready-title">
                <h3 id="ready-title"></h3>
                <div id="console-owner-handoff-section" class="run-step" hidden>
                  <span class="run-step-num" aria-hidden="true">1</span>
                  <div>
                    <strong id="console-owner-handoff-heading"></strong>
                    <p id="console-owner-handoff-desc" class="run-sub"></p>
                    <pre id="console-owner-handoff-cli" class="run-code"></pre>
                    <button id="copy-console-owner-cli" type="button" class="secondary" data-i18n="copyCommand">Copy the command</button>
                    <div id="console-sign-in-finish" class="run-sign-in" hidden>
                      <div id="console-sign-in-app">
                        <label class="field-label" for="console-sign-in-app-id" data-i18n="recoveryEntraAppIdLabel">Enter the app ID that the command prints</label>
                        <input id="console-sign-in-app-id" type="text" maxlength="64" placeholder="00000000-0000-0000-0000-000000000000" autocomplete="off" spellcheck="false" aria-describedby="console-sign-in-app-error">
                        <p id="console-sign-in-app-error" class="field-error" role="alert" hidden></p>
                      </div>
                      <div class="launch-buttons run-buttons">
                        <button id="console-sign-in-apply" type="button" data-i18n="consoleSignInApply">Add the sign-in</button>
                      </div>
                    </div>
                  </div>
                </div>
                <div id="console-dns-link" class="run-step" hidden>
                  <span class="run-step-num" aria-hidden="true">2</span>
                  <div>
                    <strong data-i18n="consoleDnsLinkTitle">Connect the private address to the hub network</strong>
                    <p class="run-sub" data-i18n="consoleDnsLinkHelp">An administrator of the hub VNet runs this command once.</p>
                    <pre id="console-dns-link-cli" class="run-code"></pre>
                    <button id="copy-console-dns-link" type="button" class="secondary" data-i18n="copyCommand">Copy the command</button>
                  </div>
                </div>
                <div id="console-pending-access" class="run-step" hidden>
                  <span class="run-step-num" aria-hidden="true">3</span>
                  <div>
                    <strong data-i18n="consolePendingAccessTitle">Give FDAI the missing permissions</strong>
                    <p class="run-sub" data-i18n="consolePendingAccessHelp">An administrator runs these commands once.</p>
                    <pre id="console-pending-access-cli" class="run-code"></pre>
                    <button id="copy-console-pending-access" type="button" class="secondary" data-i18n="copyCommand">Copy the command</button>
                  </div>
                </div>
                <div id="ready-open" class="run-step">
                  <span class="run-step-num" aria-hidden="true">3</span>
                  <div>
                    <strong id="ready-open-title" data-i18n="readyOpenTitle">Open Console</strong>
                    <p id="console-origin-text" class="run-address" hidden></p>
                    <p id="ready-help" class="run-sub"></p>
                    <div class="launch-buttons run-buttons">
                      <a id="console-link" class="button-link" target="_blank" rel="noopener noreferrer" hidden data-i18n="openConsole">Open FDAI Console</a>
                      <button id="copy-console-url" type="button" class="secondary" hidden data-i18n="copyConsoleUrl">Copy the address</button>
                    </div>
                    <p id="console-secret-expiry" class="run-sub" hidden data-i18n="consoleSecretExpiry">The client secret for Console sign-in expires one year after it was created.</p>
                    <div id="console-access" class="access-check" hidden>
                      <div class="access-head">
                        <span id="console-access-mark" class="launch-mark" aria-hidden="true"></span>
                        <strong id="console-access-title" role="status"></strong>
                        <button id="console-access-again" type="button" class="secondary" data-i18n="accessAgain">Check again</button>
                      </div>
                      <p id="console-access-sub" class="run-sub"></p>
                      <ul id="console-access-steps" class="access-steps" hidden></ul>
                      <div id="console-access-needed" class="access-guides"></div>
                      <button id="copy-console-access-request" type="button" class="secondary" data-i18n="accessCopyRequest" hidden>Copy the request for the network team</button>
                      <details id="console-access-more" class="launch-more" hidden>
                        <summary id="console-access-more-title"></summary>
                        <div id="console-access-rest" class="access-guides"></div>
                      </details>
                    </div>
                  </div>
                </div>
              </div>
              <section id="hub-entra-handoff-section" class="hub-handoff-card" hidden aria-labelledby="hub-handoff-heading">
                <div class="hub-handoff-head">
                  <h3 id="hub-handoff-heading" data-i18n="hubHandoffTitle">Phase 2: Entra Operator Auth Handoff</h3>
                  <span id="hub-handoff-status-badge" class="badge" data-phase="review" data-i18n="hubHandoffPending">Pending Entra binding</span>
                </div>
                <p class="muted" id="hub-handoff-desc" data-i18n="hubHandoffDesc">Your Always-on Lifecycle Hub is running safely in fail-closed standby. Share the Redirect URI or CLI snippet below with your Entra admin, then paste the returned Client ID to enable operator sign-in.</p>
                <dl class="metadata">
                  <div><dt data-i18n="hubHandoffRedirectLabel">SPA Redirect URI</dt><dd><code id="hub-handoff-redirect-uri">-</code></dd></div>
                  <div><dt data-i18n="hubHandoffScopeLabel">Required scope</dt><dd><code id="hub-handoff-scope">-</code></dd></div>
                </dl>
                <div class="button-row">
                  <button id="copy-hub-redirect-uri" type="button" class="secondary" data-i18n="copyHubRedirectUri">Copy Redirect URI</button>
                  <button id="copy-hub-entra-admin-cli" type="button" class="secondary" data-i18n="copyHubEntraAdminCli">Copy Entra Admin CLI</button>
                </div>
                <form id="hub-bind-entra-form" class="hub-bind-form">
                  <div class="field-grid">
                    <div class="field compact-field">
                      <label class="field-label" for="hub-bind-tenant-id" data-i18n="hubEntraTenantLabel">Entra Tenant ID</label>
                      <input id="hub-bind-tenant-id" type="text" maxlength="36" required placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field">
                      <label class="field-label" for="hub-bind-client-id" data-i18n="hubEntraClientLabel">Entra App Client ID</label>
                      <input id="hub-bind-client-id" type="text" maxlength="36" required placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                    <div class="field compact-field field--full">
                      <label class="field-label" for="hub-bind-operator-ids" data-i18n="hubEntraOperatorIdsLabel">Operator Entra Object IDs (optional, comma-separated)</label>
                      <input id="hub-bind-operator-ids" type="text" maxlength="400" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false">
                    </div>
                  </div>
                  <div class="button-row">
                    <button id="hub-bind-entra-btn" type="submit" data-i18n="hubBindEntraBtn">Bind Entra Operator Auth</button>
                  </div>
                </form>
              </section>
              <div id="ready-refs-slot" class="slot"></div>
              <div class="run-links">
                <a href="/installations" target="_top" data-i18n="nextInstallations">View installations</a>
                <span id="console-ready-handoff" class="slot">
                  <a id="next-direct-update" href="/deploy?mode=upgrade" target="_top" data-i18n="nextDirectUpdate">Update the version</a>
                  <a id="next-enroll-agent" href="/deploy?mode=enroll" target="_top" data-i18n="nextEnrollAgent">Connect the AKS agent</a>
                </span>
                <button id="ready-new-install" type="button" class="link-btn" data-i18n="readyNewInstall">Install another environment</button>
              </div>
            </section>
          </div>
        </div>
      </div>
      <div id="wizard-nav-bar" class="wizard-nav-bar" role="navigation" aria-label="Wizard step navigation" data-i18n-aria-label="wizardNavAria">
        <div class="wizard-nav-left">
          <button id="wizard-prev-btn" type="button" class="secondary wizard-nav-btn" hidden>
            <span aria-hidden="true">←</span>
            <span id="wizard-prev-label" data-i18n="navPrev">Previous</span>
          </button>
        </div>
        <div class="wizard-nav-center">
          <span id="wizard-step-indicator" class="wizard-step-indicator"></span>
          <span class="wizard-modal-safe-note" data-i18n="modalSafeCloseNote">Closing this window never cancels an active Azure deployment.</span>
        </div>
        <div class="wizard-nav-right">
          <button id="wizard-next-btn" type="button" class="wizard-nav-btn" hidden>
            <span id="wizard-next-label" data-i18n="navNext">Next</span>
            <span aria-hidden="true">→</span>
          </button>
          <button id="install-reason" type="button" class="link-btn" hidden></button>
          <button id="install" type="submit" form="install-form" aria-describedby="prepare-help" data-i18n="prepare" hidden>Next: Review plan →</button>
        </div>
      </div>
    </div>
    <div id="support-log-drawer" class="support-log-overlay" role="dialog" aria-modal="true" aria-labelledby="support-log-title" hidden>
      <div class="support-log-panel">
        <header class="support-log-header">
          <div class="support-log-title-group">
            <h2 id="support-log-title" data-i18n="supportLogTitle">Install diagnostic logs</h2>
            <span id="support-log-mask-pill" class="support-log-mask-pill" data-i18n="supportLogMaskDefault">Auto-masked</span>
          </div>
          <button id="support-log-close" type="button" class="quiet" data-i18n="supportLogClose">Close</button>
        </header>
        <div class="support-log-toolbar">
          <div class="support-log-controls">
            <select id="support-log-level" aria-label="Log level filter" data-i18n-aria-label="logLevelFilterAria">
              <option value="all" data-i18n="logAll">All</option>
              <option value="warn" data-i18n="logWarn">Warn</option>
              <option value="error" data-i18n="logError">Error</option>
            </select>
            <select id="support-log-format" aria-label="Log format" data-i18n-aria-label="supportLogFormatAria">
              <option value="text" data-i18n="supportLogFormatText">Summary (Text)</option>
              <option value="json" data-i18n="supportLogFormatJson">Structured JSON</option>
            </select>
            <button id="support-log-refresh" type="button" class="quiet" data-i18n="supportLogRefresh">Refresh</button>
          </div>
          <button id="support-log-copy" type="button" class="support-log-copy-btn" data-i18n="supportLogCopy">Copy masked log</button>
        </div>
        <pre id="support-log-preview" class="support-log-pre" role="log" aria-live="polite" tabindex="0"></pre>
        <footer class="support-log-footer">
          <div class="support-log-files">
            <strong data-i18n="installLogTitle">Stored log of the newest run</strong>
            <button id="install-log-report" type="button" class="quiet" data-i18n="installLogReport">Download report</button>
            <button id="install-log-full" type="button" class="quiet" data-i18n="installLogFull">Download complete log</button>
            <p class="muted" data-i18n="installLogNote">These files have no secrets, but they contain the real names and addresses. Give them only to people who may see your environment.</p>
            <p id="install-log-missing" role="status" hidden data-i18n="installLogMissing">No installation has run on this Hub yet.</p>
          </div>
          <p class="muted" data-i18n="supportLogMaskNote">Secrets are redacted and customer identifiers (subscription/tenant IDs, emails, IPs, resource names) are pseudonymized per session (e.g. sub#a1b2) so you can safely review and copy this log for troubleshooting.</p>
        </footer>
      </div>
    </div>
  </main>
  <footer><span>FDAI Lifecycle Hub</span><span data-i18n="footer">Local session. Explicit approvals. Verified outcomes.</span></footer>
</body>
</html>
`;export{e as default};
