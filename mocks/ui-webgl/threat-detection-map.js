// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

(() => {
  "use strict";

  /* ----------------------------------------------------------------------
   * 1. Localization (KO / EN)
   * -------------------------------------------------------------------- */
  let currentLang = "ko";
  const I18N = {
    ko: {
      brandSub: "운영 콘솔 · 보안 관제 시안",
      sampleBadge: "시뮬레이션 시안",
      crumbParent: "전체 현황",
      crumbCurrent: "실시간 해킹 탐지 맵 (WebGL2)",
      btnBurst: "집중 공격 시뮬레이션",
      btnExport: "스냅샷 저장 (.json)",
      boundaryNote: "조회 전용 WebGL2 시각화 시안 · 합성 위협 시뮬레이션 데이터(RFC 5737) 표시 · 실제 리소스 변경 권한 없음",
      btnPause: "일시정지",
      btnResume: "재개",
      kpiToday: "오늘 탐지된 공격",
      kpiBlocked: "자동 차단 · 보안 가드",
      badgePolicyZero: "보안 기준 충족",
      kpiHighRisk: "고위험 침투 · 격리 검토",
      kpiApproval: "담당자 승인 대기",
      mapTitle: "글로벌 실시간 해킹 탐지 맵",
      mapDesc: "글로벌 공격원으로부터 Azure 관제 리전으로 유입되는 침투·악성코드·피싱·DDoS 궤적을 WebGL2 셰이더로 실시간 추적합니다.",
      modeFlat: "2D 평면 지도",
      modeGlobe: "3D 지구본",
      btnRotate: "자동 회전",
      catExploit: "익스플로잇 · 침투",
      catMalware: "악성코드 · 봇넷",
      catPhishing: "피싱 · 계정 탈취",
      catDdos: "DDoS · 자동 차단",
      mapHint: "드래그 이동/회전 · Ctrl+스크롤 확대 · 궤적·허브 클릭 시 상세 근거 열기",
      signalCaption: "실시간 시그널",
      feedTitle: "실시간 공격 탐지 스트림",
      feedDesc: "행 클릭 시 지도에서 해당 궤적을 강조하고 상세 근거를 엽니다.",
      colTime: "시각",
      colVector: "공격 유형 · 대상",
      colAction: "대응",
      rankTitle: "상위 표적 · 공격원 분포",
      rankOrigins: "공격원",
      tabTargets: "표적 리전",
      tabVectors: "공격 벡터",
      tierTitle: "자동 방어 · 담당자 승인 단계",
      tierDesc: "반복 공격은 규칙 기반(T0)으로 즉시 차단하고, 고위험 격리만 담당자 승인(A3)으로 전달합니다.",
      auditTitle: "최근 차단 · 격리 운영 이력 (조회 전용)",
      themeDark: "다크 모드",
      themeLight: "라이트 모드",
      statusLive: "스트림 가동 중",
      statusPaused: "화면 일시정지"
    },
    en: {
      brandSub: "Operator Console · Security Prototype",
      sampleBadge: "Simulation Mock",
      crumbParent: "Overview",
      crumbCurrent: "Live Threat Detection Map (WebGL2)",
      btnBurst: "Burst Attack Simulation",
      btnExport: "Export Snapshot (.json)",
      boundaryNote: "Read-only WebGL2 prototype · Synthetic RFC 5737 telemetry · No execution authority",
      btnPause: "Pause",
      btnResume: "Resume",
      kpiToday: "Attacks Detected Today",
      kpiBlocked: "Auto-Blocked · Security Guard",
      badgePolicyZero: "Security Standard Met",
      kpiHighRisk: "High-Risk Intrusion · Review",
      kpiApproval: "Human Approval Pending",
      mapTitle: "Global Live Threat Detection Map",
      mapDesc: "Tracks real-time exploit, malware, phishing, and DDoS trajectories targeting monitored Azure regions via WebGL2 shaders.",
      modeFlat: "2D Flat Map",
      modeGlobe: "3D Globe",
      btnRotate: "Auto Orbit",
      catExploit: "Exploit · Intrusion",
      catMalware: "Malware · Botnet",
      catPhishing: "Phishing · Credential",
      catDdos: "DDoS · Auto-Blocked",
      mapHint: "Drag to pan/orbit · Ctrl+Wheel to zoom · Click hub or arc for evidence details",
      signalCaption: "Live Signals",
      feedTitle: "Recent Attack Stream",
      feedDesc: "Click any row to highlight its trajectory and open the evidence inspector.",
      colTime: "Time",
      colVector: "Vector · Target",
      colAction: "Action",
      rankTitle: "Top Origins · Targets · Vectors",
      rankOrigins: "Origins",
      tabTargets: "Target Regions",
      tabVectors: "Attack Vectors",
      tierTitle: "Auto-Defense & Human Approval Tiers",
      tierDesc: "Repeatable attacks are blocked deterministically (T0); high-risk containment routes to human approval (A3).",
      auditTitle: "Recent Containment & Block History (Read-Only)",
      themeDark: "Dark Mode",
      themeLight: "Light Mode",
      statusLive: "Stream Active",
      statusPaused: "Display Paused"
    }
  };

  function applyLanguage() {
    const dict = I18N[currentLang];
    document.documentElement.lang = currentLang;
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.getAttribute("data-i18n");
      if (dict[k]) el.textContent = dict[k];
    });
    const isDark = document.documentElement.getAttribute("data-theme") === "dark";
    document.getElementById("themeToggleLabel").textContent = isDark ? dict.themeLight : dict.themeDark;
    document.getElementById("streamStatusText").textContent = state.paused ? dict.statusPaused : dict.statusLive;
    document.getElementById("btnPauseStream").textContent = state.paused ? dict.btnResume : dict.btnPause;
  }

  /* ----------------------------------------------------------------------
   * 2. World Geography Polygons (Compact Accurate Coastlines -> Dot Matrix)
   * -------------------------------------------------------------------- */
  const LAND_POLYGONS = [
    // North America
    [[-166,65],[-156,71],[-135,69],[-110,70],[-92,69],[-80,62],[-65,60],[-55,52],[-64,45],[-70,42],[-76,35],[-81,25],[-83,30],[-90,29],[-97,26],[-97,19],[-88,21],[-84,10],[-78,8],[-84,12],[-93,15],[-105,20],[-114,31],[-124,41],[-125,49],[-138,59],[-152,60],[-162,55],[-166,60]],
    // Greenland
    [[-52,60],[-42,60],[-20,70],[-18,81],[-42,83],[-68,77],[-56,67]],
    // South America
    [[-79,9],[-72,12],[-61,10],[-50,1],[-35,-6],[-38,-15],[-42,-23],[-53,-34],[-65,-42],[-68,-54],[-75,-52],[-73,-38],[-71,-18],[-81,-5],[-78,2]],
    // Europe (Continental)
    [[-9,37],[-9,43],[-2,43],[-4,48],[2,51],[9,54],[8,58],[5,61],[14,68],[28,71],[42,67],[58,68],[60,55],[48,47],[40,45],[30,46],[26,41],[20,39],[15,38],[12,44],[6,43],[-1,38],[-5,36]],
    // UK & Ireland
    [[-10,52],[-6,55],[-2,58],[1,52],[-5,50]],
    // Africa
    [[-17,15],[-13,28],[-6,36],[10,37],[11,33],[25,32],[33,31],[43,12],[51,11],[41,-2],[40,-15],[33,-26],[20,-35],[15,-26],[12,-6],[9,4],[0,5],[-8,5],[-15,11]],
    // Madagascar
    [[44,-25],[47,-25],[50,-13],[44,-16]],
    // Middle East & Arabian Peninsula
    [[34,31],[36,37],[48,30],[56,26],[59,22],[52,15],[44,13],[39,22],[35,28]],
    // Asia (Mainland + India + SE Asia + Korea)
    [[60,68],[85,73],[115,74],[145,71],[172,66],[164,59],[155,51],[141,53],[135,44],[129,40],[129,35],[126,34],[125,38],[122,40],[118,39],[122,31],[120,23],[110,20],[108,11],[104,2],[100,6],[98,16],[90,22],[80,10],[77,8],[72,21],[67,25],[60,25],[50,30],[48,40],[56,48],[60,56]],
    // Japan
    [[130,31],[135,34],[141,38],[145,44],[141,45],[136,37],[131,34]],
    // Taiwan & Philippines
    [[120,22],[122,22],[122,25],[120,25]],
    [[120,18],[123,18],[126,7],[122,6],[120,14]],
    // Indonesia (Sumatra, Java, Borneo)
    [[95,5],[105,-6],[115,-8],[114,-6],[104,-2],[98,3]],
    [[109,1],[118,5],[118,-3],[111,-3]],
    // Australia
    [[114,-22],[123,-16],[131,-12],[136,-12],[143,-11],[149,-21],[153,-28],[150,-37],[140,-38],[132,-32],[122,-34],[115,-34],[113,-26]],
    // New Zealand
    [[167,-46],[172,-43],[178,-37],[174,-36],[170,-42]]
  ];

  function pointInPolygon(x, y, poly) {
    let inside = false;
    for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      const xi = poly[i][0], yi = poly[i][1];
      const xj = poly[j][0], yj = poly[j][1];
      const intersect = ((yi > y) !== (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) || 1e-9) + xi);
      if (intersect) inside = !inside;
    }
    return inside;
  }

  function isLand(lon, lat) {
    for (let i = 0; i < LAND_POLYGONS.length; i++) {
      if (pointInPolygon(lon, lat, LAND_POLYGONS[i])) return true;
    }
    return false;
  }

  function buildWorldDots() {
    const dots = [];
    const stepLon = 1.75;
    const stepLat = 1.75;
    for (let lat = -58; lat <= 80; lat += stepLat) {
      for (let lon = -176; lon <= 178; lon += stepLon) {
        if (!isLand(lon, lat)) continue;
        // Detect coastal edge for sharper silhouette emphasis
        const coastal = (
          !isLand(lon + stepLon, lat) ||
          !isLand(lon - stepLon, lat) ||
          !isLand(lon, lat + stepLat) ||
          !isLand(lon, lat - stepLat)
        ) ? 1.0 : 0.0;
        dots.push(lon, lat, coastal);
      }
    }
    return new Float32Array(dots);
  }

  const WORLD_DOTS = buildWorldDots();

  /* ----------------------------------------------------------------------
   * 3. Monitored Azure Hubs & Synthetic Threat Catalog (RFC 5737 IPs)
   * -------------------------------------------------------------------- */
  const AZURE_HUBS = [
    { id: "kr-central", code: "KRC", name: "Korea Central (Seoul)", sub: "prod-core-kr", lon: 126.98, lat: 37.57, dx: -48, dy: -12, resources: ["prod-gw-kr", "kv-prod-kr", "prod-aks-02", "pg-orders-kr"] },
    { id: "us-east", code: "USE", name: "East US (Virginia)", sub: "sec-shared-hub", lon: -77.49, lat: 39.04, dx: 10, dy: -10, resources: ["hub-fw-us", "entra-proxy-us", "api-edge-us"] },
    { id: "eu-west", code: "EUW", name: "West Europe (Amsterdam)", sub: "prod-data-platform", lon: 4.90, lat: 52.37, dx: 10, dy: -12, resources: ["edge-waf-eu", "synapse-gw-eu", "aks-analytics-eu"] },
    { id: "jp-east", code: "JPE", name: "Japan East (Tokyo)", sub: "prod-core-kr", lon: 139.69, lat: 35.69, dx: 10, dy: 12, resources: ["dr-gw-jp", "redis-replica-jp"] },
    { id: "sg-sea", code: "SEA", name: "Southeast Asia (Singapore)", sub: "prod-data-platform", lon: 103.82, lat: 1.35, dx: 10, dy: 10, resources: ["ingest-hub-sg", "eventhub-sea"] },
    { id: "au-east", code: "AUE", name: "Australia East (Sydney)", sub: "sec-shared-hub", lon: 151.21, lat: -33.87, dx: -44, dy: -12, resources: ["sec-relay-au", "kv-backup-au"] }
  ];

  const ORIGIN_NODES = [
    { code: "US", country: "United States", lon: -98.5, lat: 39.8, ipPrefix: "198.51.100." },
    { code: "DE", country: "Germany", lon: 10.4, lat: 51.1, ipPrefix: "203.0.113." },
    { code: "NL", country: "Netherlands", lon: 5.3, lat: 52.1, ipPrefix: "192.0.2." },
    { code: "BR", country: "Brazil", lon: -47.9, lat: -15.8, ipPrefix: "198.51.100." },
    { code: "IN", country: "India", lon: 77.2, lat: 28.6, ipPrefix: "203.0.113." },
    { code: "RU", country: "Eastern Europe / RU", lon: 37.6, lat: 55.7, ipPrefix: "192.0.2." },
    { code: "CN", country: "East Asia / CN", lon: 116.4, lat: 39.9, ipPrefix: "198.51.100." },
    { code: "GB", country: "United Kingdom", lon: -0.1, lat: 51.5, ipPrefix: "203.0.113." },
    { code: "FR", country: "France", lon: 2.3, lat: 48.8, ipPrefix: "192.0.2." },
    { code: "VN", country: "Vietnam", lon: 105.8, lat: 21.0, ipPrefix: "198.51.100." },
    { code: "UA", country: "Ukraine", lon: 30.5, lat: 50.4, ipPrefix: "203.0.113." },
    { code: "TR", country: "Turkey", lon: 28.9, lat: 41.0, ipPrefix: "192.0.2." },
    { code: "ZA", country: "South Africa", lon: 28.0, lat: -26.2, ipPrefix: "198.51.100." },
    { code: "MX", country: "Mexico", lon: -99.1, lat: 19.4, ipPrefix: "203.0.113." },
    { code: "ID", country: "Indonesia", lon: 106.8, lat: -6.2, ipPrefix: "192.0.2." }
  ];

  const ATTACK_CATALOG = {
    exploit: [
      { name: "SQL Injection (CVE-2026-1842)", mitre: "T1190 · Exploit Public-Facing App", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "K8s API RBAC Escalation Probe", mitre: "T1068 · Privilege Escalation", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" },
      { name: "SSRF IMDS Metadata Probe", mitre: "T1552.005 · Cloud Instance Metadata", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "OpenSSH Pre-Auth RCE Attempt", mitre: "T1210 · Exploitation of Remote Services", agent: "Forseti", tier: "T2", actionKo: "T2 승인 대기", actionEn: "T2 Approval Pending" }
    ],
    malware: [
      { name: "Ransomware C2 Beacon Callback", mitre: "T1486 · Data Encrypted for Impact", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" },
      { name: "Cryptominer Container Drop", mitre: "T1496 · Resource Hijacking", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "Botnet Mirai Variant Scanner", mitre: "T1583.005 · Botnet Infrastructure", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "Infostealer Outbound Exfil", mitre: "T1041 · Exfiltration Over C2", agent: "Forseti", tier: "T2", actionKo: "T2 승인 대기", actionEn: "T2 Approval Pending" }
    ],
    phishing: [
      { name: "Entra ID Token Replay Attempt", mitre: "T1528 · Steal Application Access Token", agent: "Forseti", tier: "T2", actionKo: "T2 승인 대기", actionEn: "T2 Approval Pending" },
      { name: "OAuth Consent Phishing Hook", mitre: "T1566.002 · Spearphishing Link", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "Key Vault Secret Credential Spray", mitre: "T1110.003 · Password Spraying", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" }
    ],
    ddos: [
      { name: "L7 HTTP/2 Rapid Reset Flood", mitre: "T1498.001 · Direct Network Flood", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "WAF Edge Rate-Limit Surge", mitre: "T1499 · Endpoint DoS", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "UDP Amplification Edge Probe", mitre: "T1498.002 · Reflection Amplification", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" }
    ]
  };

  const CAT_TONE = { exploit: "sec", malware: "sre", phishing: "human", ddos: "live" };

  /* ----------------------------------------------------------------------
   * 4. Application State
   * -------------------------------------------------------------------- */
  const prefersReducedMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const state = {
    paused: false,
    burstMode: false,
    projMode: "flat", // "flat" | "globe"
    morph: 0, // 0 = flat, 1 = globe
    targetMorph: 0,
    autoRotate: true,
    zoom: 1.0,
    panX: 0,
    panY: 0,
    rotLon: -108, // Center around Korea/Asia-Pacific & Global
    rotLat: 18,
    subFilter: "all",
    filters: { exploit: true, malware: true, phishing: true, ddos: true },
    rankTab: "origins",
    totalAttacks: 1482914,
    sessionBlocked: 1248,
    sessionHighRisk: 19,
    sessionApproval: 4,
    tierCounts: { T0: 1032, T1: 176, T2: 44 },
    catCounts: { exploit: 412, malware: 318, phishing: 194, ddos: 328 },
    originCounts: new Map([["US", 248], ["CN", 214], ["RU", 186], ["DE", 142], ["BR", 118], ["IN", 96], ["NL", 88]]),
    targetCounts: new Map([["Korea Central (Seoul)", 418], ["East US (Virginia)", 286], ["West Europe (Amsterdam)", 242], ["Japan East (Tokyo)", 138], ["Southeast Asia (Singapore)", 104], ["Australia East (Sydney)", 64]]),
    vectorCounts: new Map([["SQL Injection (CVE-2026-1842)", 196], ["L7 HTTP/2 Rapid Reset Flood", 184], ["Ransomware C2 Beacon Callback", 152], ["Entra ID Token Replay Attempt", 134], ["K8s API RBAC Escalation Probe", 118]]),
    activeArcs: [],
    impacts: [],
    recentFeed: [],
    auditHistory: [],
    selectedEventId: null,
    hoveredEntity: null,
    sparkHistory: {
      total: [32, 38, 35, 44, 41, 49, 46, 52],
      blocked: [98.1, 98.4, 98.2, 98.8, 98.5, 98.9, 98.6, 98.7],
      risk: [14, 16, 15, 18, 17, 21, 18, 19],
      approval: [3, 4, 3, 5, 4, 4, 3, 4]
    },
    fps: 60,
    evPerSec: 3.4,
    eventSeq: 1,
    engine: "WebGL2"
  };

  /* ----------------------------------------------------------------------
   * 5. Theme-Aware Palette Extraction for WebGL & 2D Overlay
   * -------------------------------------------------------------------- */
  function parseCssColor(hexOrRgb) {
    const s = (hexOrRgb || "#0f766e").trim();
    if (s.startsWith("#")) {
      const h = s.length === 4 ? s[1]+s[1]+s[2]+s[2]+s[3]+s[3] : s.slice(1, 7);
      return [parseInt(h.slice(0,2),16)/255, parseInt(h.slice(2,4),16)/255, parseInt(h.slice(4,6),16)/255];
    }
    const m = s.match(/[\d.]+/g);
    if (m && m.length >= 3) return [+m[0]/255, +m[1]/255, +m[2]/255];
    return [0.06, 0.46, 0.43];
  }

  function getPalette() {
    const cs = getComputedStyle(document.documentElement);
    const isDark = document.documentElement.getAttribute("data-theme") === "dark";
    return {
      isDark,
      bg: parseCssColor(cs.getPropertyValue("--map-bg")),
      grid: isDark ? [0.22, 0.30, 0.40, 0.24] : [0.58, 0.65, 0.74, 0.28],
      landInner: isDark ? [0.28, 0.39, 0.52, 0.84] : [0.60, 0.68, 0.77, 0.84],
      landCoast: isDark ? [0.46, 0.60, 0.75, 0.96] : [0.36, 0.45, 0.56, 0.96],
      globeRim: isDark ? [0.18, 0.83, 0.75, 0.28] : [0.06, 0.46, 0.43, 0.22],
      cat: {
        exploit: parseCssColor(cs.getPropertyValue("--sig-sec")),
        malware: parseCssColor(cs.getPropertyValue("--sig-sre")),
        phishing: parseCssColor(cs.getPropertyValue("--sig-human")),
        ddos: parseCssColor(cs.getPropertyValue("--sig-live"))
      },
      cssCat: {
        exploit: cs.getPropertyValue("--sig-sec").trim(),
        malware: cs.getPropertyValue("--sig-sre").trim(),
        phishing: cs.getPropertyValue("--sig-human").trim(),
        ddos: cs.getPropertyValue("--sig-live").trim()
      },
      text: cs.getPropertyValue("--cs-text").trim(),
      textSoft: cs.getPropertyValue("--cs-text-soft").trim(),
      cardBg: cs.getPropertyValue("--cs-card").trim()
    };
  }

  /* ----------------------------------------------------------------------
   * 6. Projection Math (Shared between WebGL2 & Hit-Testing/HUD Overlay)
   * -------------------------------------------------------------------- */
  const DEG = Math.PI / 180;

  function projectGeo(lon, lat, alt, width, height) {
    const aspect = width / Math.max(height, 1);
    // 2D Equirectangular balanced projection (centered for -58..+80 deg landmass span)
    const flatX = (lon / 180) * 0.93 * state.zoom + state.panX;
    const flatY = ((lat - 10) / 72) * 0.88 * state.zoom + state.panY + alt * 0.26 * state.zoom;

    // 3D Orthographic-like perspective Globe projection
    const phi = lat * DEG;
    const lam = (lon + state.rotLon) * DEG;
    const r = 1.0 + alt * 0.28;
    let gx = r * Math.cos(phi) * Math.sin(lam);
    let gy = r * Math.sin(phi);
    let gz = r * Math.cos(phi) * Math.cos(lam);

    // Tilt latitude
    const tilt = state.rotLat * DEG;
    const cosT = Math.cos(tilt), sinT = Math.sin(tilt);
    const ry = gy * cosT - gz * sinT;
    const rz = gy * sinT + gz * cosT;
    const scale = 0.78 * state.zoom;
    const globeX = (gx * scale) / aspect;
    const globeY = ry * scale;

    const m = state.morph;
    const ndcX = flatX * (1 - m) + globeX * m;
    const ndcY = flatY * (1 - m) + globeY * m;
    const depth = (1 - m) * 1.0 + m * rz;
    return {
      ndcX,
      ndcY,
      px: (ndcX * 0.5 + 0.5) * width,
      py: (0.5 - ndcY * 0.5) * height,
      depth
    };
  }

  /* ----------------------------------------------------------------------
   * 7. WebGL2 Renderer (With Automatic 2D Canvas Fallback)
   * -------------------------------------------------------------------- */
  const glCanvas = document.getElementById("threatMapWebglCanvas");
  const hudCanvas = document.getElementById("threatMapHudCanvas");
  const hudCtx = hudCanvas.getContext("2d");
  let gl = null;
  let fallback2d = null;
  let programs = null;
  let buffers = null;
  let gridVertexCount = 0;

  function compileShader(type, src) {
    const sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      console.error(gl.getShaderInfoLog(sh));
      gl.deleteShader(sh);
      return null;
    }
    return sh;
  }

  function createProgram(vsSrc, fsSrc) {
    const vs = compileShader(gl.VERTEX_SHADER, vsSrc);
    const fs = compileShader(gl.FRAGMENT_SHADER, fsSrc);
    if (!vs || !fs) return null;
    const prog = gl.createProgram();
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      console.error(gl.getProgramInfoLog(prog));
      return null;
    }
    return prog;
  }

  function buildGraticuleGeometry() {
    const verts = [];
    // Latitude lines every 30 deg
    for (let lat = -60; lat <= 60; lat += 30) {
      for (let lon = -180; lon < 180; lon += 6) {
        verts.push(lon, lat, lon + 6, lat);
      }
    }
    // Longitude lines every 30 deg
    for (let lon = -180; lon <= 180; lon += 30) {
      for (let lat = -72; lat < 78; lat += 6) {
        verts.push(lon, lat, lon, lat + 6);
      }
    }
    gridVertexCount = verts.length / 2;
    return new Float32Array(verts);
  }

  function initWebGL2() {
    try {
      gl = glCanvas.getContext("webgl2", { antialias: true, alpha: true, preserveDrawingBuffer: true, powerPreference: "high-performance" });
    } catch (_e) {
      gl = null;
    }
    if (!gl) {
      state.engine = "2D Canvas";
      fallback2d = glCanvas.getContext("2d");
      document.getElementById("engineBadgeText").textContent = "2D Canvas 폴백";
      return false;
    }

    const projChunk = `
      uniform float uMorph;
      uniform float uZoom;
      uniform vec2 uPan;
      uniform vec2 uRot;
      uniform float uAspect;
      vec3 projectLonLat(vec2 ll, float alt) {
        float fx = (ll.x / 180.0) * 0.93 * uZoom + uPan.x;
        float fy = ((ll.y - 10.0) / 72.0) * 0.88 * uZoom + uPan.y + alt * 0.26 * uZoom;
        float phi = radians(ll.y);
        float lam = radians(ll.x + uRot.x);
        float r = 1.0 + alt * 0.28;
        float gx = r * cos(phi) * sin(lam);
        float gy = r * sin(phi);
        float gz = r * cos(phi) * cos(lam);
        float t = radians(uRot.y);
        float ct = cos(t), st = sin(t);
        float ry = gy * ct - gz * st;
        float rz = gy * st + gz * ct;
        float sc = 0.78 * uZoom;
        float nx = mix(fx, (gx * sc) / max(uAspect, 0.1), uMorph);
        float ny = mix(fy, ry * sc, uMorph);
        float depth = mix(1.0, rz, uMorph);
        return vec3(nx, ny, depth);
      }
    `;

    // Program 1: Graticule lines
    const gridVS = `#version 300 es
      in vec2 aLonLat;
      ${projChunk}
      out float vDepth;
      void main() {
        vec3 p = projectLonLat(aLonLat, 0.0);
        vDepth = p.z;
        gl_Position = vec4(p.xy, 0.0, 1.0);
      }
    `;
    const gridFS = `#version 300 es
      precision mediump float;
      uniform vec4 uColor;
      in float vDepth;
      out vec4 outColor;
      void main() {
        float backFade = smoothstep(-0.25, 0.15, vDepth);
        float a = uColor.a * mix(0.18, 1.0, backFade);
        outColor = vec4(uColor.rgb, a);
      }
    `;

    // Program 2: World Continent Dot Matrix
    const dotVS = `#version 300 es
      in vec3 aDot; // lon, lat, coastal
      uniform float uDpr;
      ${projChunk}
      out float vCoastal;
      out float vDepth;
      void main() {
        vec3 p = projectLonLat(aDot.xy, 0.0);
        vCoastal = aDot.z;
        vDepth = p.z;
        gl_Position = vec4(p.xy, 0.0, 1.0);
        float baseSz = mix(2.2, 3.2, aDot.z) * uDpr * clamp(uZoom, 0.85, 2.0);
        gl_PointSize = baseSz * mix(0.75, 1.0, smoothstep(-0.2, 0.4, p.z));
      }
    `;
    const dotFS = `#version 300 es
      precision mediump float;
      uniform vec4 uInnerColor;
      uniform vec4 uCoastColor;
      in float vCoastal;
      in float vDepth;
      out vec4 outColor;
      void main() {
        vec2 c = gl_PointCoord - 0.5;
        float d = length(c);
        if (d > 0.5) discard;
        float aa = 1.0 - smoothstep(0.32, 0.5, d);
        vec4 col = mix(uInnerColor, uCoastColor, vCoastal);
        float backFade = mix(0.14, 1.0, smoothstep(-0.18, 0.16, vDepth));
        outColor = vec4(col.rgb, col.a * aa * backFade);
      }
    `;

    // Program 3: Screen-space Expanded Glowing Arc Ribbons
    const ribbonVS = `#version 300 es
      in vec2 aPos;
      in vec4 aColor;
      in float aSide;
      out vec4 vColor;
      out float vSide;
      void main() {
        vColor = aColor;
        vSide = aSide;
        gl_Position = vec4(aPos, 0.0, 1.0);
      }
    `;
    const ribbonFS = `#version 300 es
      precision mediump float;
      in vec4 vColor;
      in float vSide;
      out vec4 outColor;
      void main() {
        float dist = abs(vSide);
        float core = 1.0 - smoothstep(0.0, 0.42, dist);
        float glow = 1.0 - smoothstep(0.25, 1.0, dist);
        float intensity = core * 0.85 + glow * 0.48;
        outColor = vec4(vColor.rgb, vColor.a * intensity);
      }
    `;

    // Program 4: Point Sprites (Comet Heads, Expanding Impact Shockwaves, Hub Beacons)
    const spriteVS = `#version 300 es
      in vec2 aPos;
      in float aSize;
      in vec4 aColor;
      in float aKind; // 0=spark, 1=ring, 2=hub
      uniform float uDpr;
      out vec4 vColor;
      out float vKind;
      void main() {
        vColor = aColor;
        vKind = aKind;
        gl_Position = vec4(aPos, 0.0, 1.0);
        gl_PointSize = aSize * uDpr;
      }
    `;
    const spriteFS = `#version 300 es
      precision mediump float;
      in vec4 vColor;
      in float vKind;
      out vec4 outColor;
      void main() {
        vec2 p = gl_PointCoord - 0.5;
        float d = length(p) * 2.0;
        if (d > 1.0) discard;
        float a = 0.0;
        if (vKind < 0.5) {
          // Comet spark head
          float core = 1.0 - smoothstep(0.0, 0.38, d);
          float halo = 1.0 - smoothstep(0.15, 1.0, d);
          a = core * 0.95 + halo * 0.45;
        } else if (vKind < 1.5) {
          // Expanding shockwave ring
          float ring = 1.0 - smoothstep(0.0, 0.14, abs(d - 0.80));
          float inner = (1.0 - smoothstep(0.0, 0.16, abs(d - 0.44))) * 0.42;
          a = ring + inner;
        } else {
          // Azure hub beacon
          float center = 1.0 - smoothstep(0.0, 0.34, d);
          float rim = 1.0 - smoothstep(0.0, 0.12, abs(d - 0.72));
          a = center * 0.95 + rim * 0.65;
        }
        outColor = vec4(vColor.rgb, vColor.a * clamp(a, 0.0, 1.0));
      }
    `;

    programs = {
      grid: createProgram(gridVS, gridFS),
      dots: createProgram(dotVS, dotFS),
      ribbon: createProgram(ribbonVS, ribbonFS),
      sprite: createProgram(spriteVS, spriteFS)
    };

    if (!programs.grid || !programs.dots || !programs.ribbon || !programs.sprite) {
      gl = null;
      state.engine = "2D Canvas";
      fallback2d = glCanvas.getContext("2d");
      document.getElementById("engineBadgeText").textContent = "2D Canvas 폴백";
      return false;
    }

    buffers = {
      grid: gl.createBuffer(),
      dots: gl.createBuffer(),
      ribbon: gl.createBuffer(),
      sprite: gl.createBuffer()
    };

    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.grid);
    gl.bufferData(gl.ARRAY_BUFFER, buildGraticuleGeometry(), gl.STATIC_DRAW);

    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.dots);
    gl.bufferData(gl.ARRAY_BUFFER, WORLD_DOTS, gl.STATIC_DRAW);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    return true;
  }

  /* ----------------------------------------------------------------------
   * 8. Simulation Engine (Check Point Threat Map Style Real-Time Events)
   * -------------------------------------------------------------------- */
  function randInt(n) { return Math.floor(Math.random() * n); }
  function pick(arr) { return arr[randInt(arr.length)]; }

  function formatUtcTime(d) {
    return d.toISOString().slice(11, 19);
  }

  function spawnAttack(now) {
    const enabledCats = Object.keys(state.filters).filter((k) => state.filters[k]);
    if (enabledCats.length === 0) return;

    const eligibleHubs = state.subFilter === "all"
      ? AZURE_HUBS
      : AZURE_HUBS.filter((h) => h.sub === state.subFilter);
    if (eligibleHubs.length === 0) return;

    // Weighted category selection
    const weights = [
      { k: "exploit", w: 34 },
      { k: "ddos", w: 28 },
      { k: "malware", w: 23 },
      { k: "phishing", w: 15 }
    ].filter((x) => state.filters[x.k]);
    const sumW = weights.reduce((a, b) => a + b.w, 0);
    let r = Math.random() * sumW;
    let cat = weights[0].k;
    for (const item of weights) {
      r -= item.w;
      if (r <= 0) { cat = item.k; break; }
    }

    const origin = pick(ORIGIN_NODES);
    const hub = pick(eligibleHubs);
    const tpl = pick(ATTACK_CATALOG[cat]);
    const resource = pick(hub.resources);
    const id = "EVT-" + String(state.eventSeq++).padStart(5, "0");
    const srcIp = origin.ipPrefix + (10 + randInt(230));
    const ts = new Date();
    const duration = prefersReducedMotion ? 2600 : (1600 + randInt(1300));
    const dist = Math.hypot(hub.lon - origin.lon, hub.lat - origin.lat);
    const peakAlt = Math.min(0.95, 0.24 + dist / 240);

    const ev = {
      id,
      ts: formatUtcTime(ts),
      createdAt: now,
      duration,
      cat,
      tone: CAT_TONE[cat],
      vector: tpl.name,
      mitre: tpl.mitre,
      agent: tpl.agent,
      tier: tpl.tier,
      actionKo: tpl.actionKo,
      actionEn: tpl.actionEn,
      originCode: origin.code,
      originCountry: origin.country,
      srcLon: origin.lon + (Math.random() - 0.5) * 4,
      srcLat: origin.lat + (Math.random() - 0.5) * 3,
      srcIp,
      hubId: hub.id,
      hubCode: hub.code,
      hubName: hub.name,
      subscription: hub.sub,
      resource,
      dstLon: hub.lon,
      dstLat: hub.lat,
      peakAlt,
      impacted: false
    };

    state.activeArcs.push(ev);
    if (state.activeArcs.length > 72) state.activeArcs.shift();

    // Update aggregates
    state.totalAttacks += 1 + randInt(state.burstMode ? 9 : 4);
    state.catCounts[cat] = (state.catCounts[cat] || 0) + 1;
    state.tierCounts[ev.tier] = (state.tierCounts[ev.tier] || 0) + 1;
    if (ev.tier === "T0") state.sessionBlocked += 1;
    if (ev.tier === "T1") state.sessionHighRisk = Math.min(99, state.sessionHighRisk + (Math.random() < 0.15 ? 1 : 0));
    if (ev.tier === "T2") state.sessionApproval = Math.min(18, state.sessionApproval + (Math.random() < 0.08 ? 1 : 0));

    state.originCounts.set(ev.originCode, (state.originCounts.get(ev.originCode) || 0) + 1);
    state.targetCounts.set(ev.hubName, (state.targetCounts.get(ev.hubName) || 0) + 1);
    state.vectorCounts.set(ev.vector, (state.vectorCounts.get(ev.vector) || 0) + 1);

    state.recentFeed.unshift(ev);
    if (state.recentFeed.length > 18) state.recentFeed.pop();

    state.auditHistory.unshift(ev);
    if (state.auditHistory.length > 12) state.auditHistory.pop();

    renderFeedIncremental();
  }

  /* ----------------------------------------------------------------------
   * 9. DOM Rendering (KPIs, Sparklines, Live Feed, Rankings, Audit, Drawer)
   * -------------------------------------------------------------------- */
  function drawSparkline(svgId, values, colorVar, fillOpacity) {
    const svg = document.getElementById(svgId);
    if (!svg) return;
    const min = Math.min(...values);
    const max = Math.max(...values);
    const span = Math.max(max - min, 0.01);
    const pts = values.map((v, i) => {
      const x = 4 + (i / (values.length - 1)) * 172;
      const y = 25 - ((v - min) / span) * 19;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    });
    const area = `M${pts[0]} L${pts.join(" L")} L176,28 L4,28 Z`;
    svg.innerHTML = `<path d="${area}" fill="var(${colorVar})" fill-opacity="${fillOpacity}"/><polyline fill="none" stroke="var(${colorVar})" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" points="${pts.join(" ")}"/>`;
  }

  function renderMetrics() {
    document.getElementById("kpiTotalAttacks").textContent = state.totalAttacks.toLocaleString("en-US");
    const perMin = Math.round(state.evPerSec * 60);
    document.getElementById("kpiRateVal").textContent = currentLang === "ko" ? `${perMin}건/분` : `${perMin}/min`;
    document.getElementById("kpiActiveArcsFoot").textContent = currentLang === "ko"
      ? `진행 궤적 ${state.activeArcs.length}건`
      : `Active arcs ${state.activeArcs.length}`;

    const totalTier = state.tierCounts.T0 + state.tierCounts.T1 + state.tierCounts.T2;
    const t0Pct = (state.tierCounts.T0 / Math.max(totalTier, 1)) * 100;
    const t1Pct = (state.tierCounts.T1 / Math.max(totalTier, 1)) * 100;
    const t2Pct = (state.tierCounts.T2 / Math.max(totalTier, 1)) * 100;
    const blockedRate = Math.min(99.6, 96.4 + (t0Pct / 100) * 3.0);

    document.getElementById("kpiBlockedRate").textContent = blockedRate.toFixed(1) + "%";
    document.getElementById("kpiT0Count").textContent = currentLang === "ko"
      ? `T0 즉시 차단 ${state.tierCounts.T0.toLocaleString()}건`
      : `T0 Blocked ${state.tierCounts.T0.toLocaleString()}`;

    document.getElementById("kpiHighRiskCount").textContent = currentLang === "ko" ? `${state.sessionHighRisk}건` : `${state.sessionHighRisk}`;
    document.getElementById("kpiApprovalCount").textContent = currentLang === "ko" ? `${state.sessionApproval}건` : `${state.sessionApproval}`;

    const catTotal = Object.values(state.catCounts).reduce((a, b) => a + b, 0) || 1;
    document.getElementById("kpiExploitShare").textContent = currentLang === "ko"
      ? `익스플로잇 ${Math.round((state.catCounts.exploit / catTotal) * 100)}%`
      : `Exploit ${Math.round((state.catCounts.exploit / catTotal) * 100)}%`;
    document.getElementById("kpiMalwareShare").textContent = currentLang === "ko"
      ? `악성코드 ${Math.round((state.catCounts.malware / catTotal) * 100)}%`
      : `Malware ${Math.round((state.catCounts.malware / catTotal) * 100)}%`;

    document.getElementById("tierBarT0").style.width = t0Pct.toFixed(1) + "%";
    document.getElementById("tierBarT1").style.width = t1Pct.toFixed(1) + "%";
    document.getElementById("tierBarT2").style.width = t2Pct.toFixed(1) + "%";
    document.getElementById("tierPctT0").textContent = t0Pct.toFixed(1) + "%";
    document.getElementById("tierPctT1").textContent = t1Pct.toFixed(1) + "%";
    document.getElementById("tierPctT2").textContent = t2Pct.toFixed(1) + "%";

    const activeCount = Object.values(state.filters).filter(Boolean).length;
    const hubsCount = state.subFilter === "all" ? AZURE_HUBS.length : AZURE_HUBS.filter((h) => h.sub === state.subFilter).length;
    document.getElementById("mapFilterSummary").textContent = currentLang === "ko"
      ? `표시 중: ${activeCount}종 · Azure 허브 ${hubsCount}개`
      : `Showing: ${activeCount} types · ${hubsCount} Azure hubs`;

    document.getElementById("activeThreatPill").textContent = currentLang === "ko"
      ? `활성 궤적 ${state.activeArcs.length}`
      : `Active arcs ${state.activeArcs.length}`;

    document.getElementById("mapClockUtc").textContent = formatUtcTime(new Date()) + " UTC";
    document.getElementById("liveTelemetryMeta").textContent = `${state.engine} · ${state.fps} FPS · ${state.evPerSec.toFixed(1)} ev/s`;
    document.getElementById("projectionBadge").textContent = `${state.projMode === "flat" ? "2D Flat" : "3D Globe"} · ${state.zoom.toFixed(1)}x`;

    drawSparkline("sparkTotal", state.sparkHistory.total, "--sig-sec", 0.14);
    drawSparkline("sparkBlocked", state.sparkHistory.blocked, "--sig-live", 0.14);
    drawSparkline("sparkRisk", state.sparkHistory.risk, "--sig-sre", 0.14);
    drawSparkline("sparkApproval", state.sparkHistory.approval, "--sig-human", 0.14);
  }

  function renderFeedIncremental() {
    const tbody = document.getElementById("liveFeedBody");
    const visible = state.recentFeed.filter((ev) => state.filters[ev.cat] && (state.subFilter === "all" || ev.subscription === state.subFilter));
    document.getElementById("feedCountBadge").innerHTML = `<span class="cs-dot"></span>${currentLang === "ko" ? "최근 " + visible.length + "건" : "Latest " + visible.length}`;

    tbody.innerHTML = visible.map((ev) => {
      const actionLabel = currentLang === "ko" ? ev.actionKo : ev.actionEn;
      const selectedCls = ev.id === state.selectedEventId ? " is-selected" : "";
      return `<tr data-ev-id="${ev.id}" class="${selectedCls}">
        <td class="cell-mono" style="white-space:nowrap;color:var(--cs-text-soft)">${ev.ts}</td>
        <td>
          <span class="feed-target">${ev.vector}</span>
          <span class="feed-sub">${ev.originCode} → ${ev.resource} (${ev.hubCode})</span>
        </td>
        <td style="white-space:nowrap">
          <span class="cs-badge tone-${ev.tone}"><span class="cs-dot"></span>${actionLabel}</span>
        </td>
      </tr>`;
    }).join("");

    renderAuditTable();
  }

  function renderAuditTable() {
    const tbody = document.getElementById("auditHistoryBody");
    document.getElementById("auditSummaryCount").textContent = currentLang === "ko"
      ? `${state.auditHistory.length}건 기록됨`
      : `${state.auditHistory.length} recorded`;
    tbody.innerHTML = state.auditHistory.map((ev) => {
      const actionLabel = currentLang === "ko" ? ev.actionKo : ev.actionEn;
      return `<tr data-ev-id="${ev.id}">
        <td class="cell-mono">${ev.ts}</td>
        <td><span class="cs-badge tone-${ev.tone}"><span class="cs-dot"></span>${ev.cat.toUpperCase()}</span></td>
        <td><strong>${ev.vector}</strong><div class="feed-sub">${ev.mitre}</div></td>
        <td class="cell-mono">${ev.srcIp} (${ev.originCode})</td>
        <td><strong>${ev.resource}</strong><div class="feed-sub">${ev.subscription} · ${ev.hubName}</div></td>
        <td>${ev.agent}</td>
        <td><span class="cs-badge tone-${ev.tier === "T0" ? "live" : ev.tier === "T1" ? "sre" : "human"}"><span class="cs-dot"></span>${actionLabel}</span></td>
      </tr>`;
    }).join("");
  }

  function renderRankings() {
    const container = document.getElementById("rankList");
    let entries = [];
    let barColor = "var(--sig-sec)";
    if (state.rankTab === "origins") {
      entries = [...state.originCounts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([code, val]) => {
        const node = ORIGIN_NODES.find((n) => n.code === code);
        return { badge: code, label: node ? node.country : code, val };
      });
      barColor = "var(--sig-sec)";
    } else if (state.rankTab === "targets") {
      entries = [...state.targetCounts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([name, val]) => {
        const hub = AZURE_HUBS.find((h) => h.name === name);
        return { badge: hub ? hub.code : "AZ", label: name, val };
      });
      barColor = "var(--sig-live)";
    } else {
      entries = [...state.vectorCounts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([name, val], idx) => ({
        badge: "0" + (idx + 1),
        label: name,
        val
      }));
      barColor = "var(--sig-sre)";
    }
    const maxVal = Math.max(...entries.map((e) => e.val), 1);
    const total = entries.reduce((a, b) => a + b.val, 0) || 1;
    container.innerHTML = entries.map((e) => {
      const pct = Math.round((e.val / maxVal) * 100);
      const share = ((e.val / total) * 100).toFixed(1);
      return `<div class="rank-row">
        <span class="rank-name"><span class="rank-code">${e.badge}</span><span>${e.label}</span></span>
        <span class="rank-val">${e.val.toLocaleString()} (${share}%)</span>
        <div class="bar-track"><div class="bar-fill" style="width:${pct}%;background:${barColor}"></div></div>
      </div>`;
    }).join("");
  }

  function openDrawer(title, meta, facts, note, focusCoords) {
    document.getElementById("drawerTitle").textContent = title;
    document.getElementById("drawerMeta").textContent = meta;
    document.getElementById("drawerFacts").innerHTML = facts.map(([k, v]) =>
      `<div class="drawer-fact-row"><span class="drawer-fact-k">${k}</span><span class="drawer-fact-v">${v}</span></div>`
    ).join("");
    document.getElementById("drawerNote").textContent = note;
    const focusBtn = document.getElementById("drawerFocusBtn");
    if (focusCoords) {
      focusBtn.hidden = false;
      focusBtn.onclick = () => {
        if (state.projMode === "globe") {
          state.rotLon = -focusCoords.lon;
          state.rotLat = Math.max(-45, Math.min(45, focusCoords.lat * 0.6));
          state.autoRotate = false;
          document.getElementById("btnAutoRotate").setAttribute("aria-pressed", "false");
        } else {
          state.zoom = 1.65;
          state.panX = -(focusCoords.lon / 180) * 0.93 * state.zoom;
          state.panY = -((focusCoords.lat - 10) / 72) * 0.88 * state.zoom;
        }
        closeDrawer();
      };
    } else {
      focusBtn.hidden = true;
    }
    document.getElementById("drawerBackdrop").hidden = false;
    document.getElementById("detailDrawer").hidden = false;
    document.getElementById("drawerCloseBtn").focus();
  }

  function openEventDrawer(ev) {
    state.selectedEventId = ev.id;
    renderFeedIncremental();
    openDrawer(
      `${ev.vector}`,
      `${ev.id} · ${ev.ts} UTC · ${ev.mitre}`,
      [
        ["공격 유형", ev.cat.toUpperCase()],
        ["출발지 (합성 IP)", `${ev.originCountry} (${ev.srcIp})`],
        ["대상 Azure 리전", `${ev.hubName} (${ev.hubCode})`],
        ["대상 구독 · 리소스", `${ev.subscription} · ${ev.resource}`],
        ["담당 에이전트", ev.agent],
        ["신뢰 계층 · 조치", `${ev.tier} · ${currentLang === "ko" ? ev.actionKo : ev.actionEn}`]
      ],
      `이 이벤트는 시뮬레이션 시안 데이터(RFC 5737 문서용 IP)입니다. 실제 운영 콘솔에서는 규칙 기반 T0 차단 후 운영 이력에 기록되며, A3 고위험 격리·방화벽 변경은 담당자 승인 대기함으로 전달됩니다.`,
      { lon: ev.dstLon, lat: ev.dstLat }
    );
  }

  function closeDrawer() {
    document.getElementById("drawerBackdrop").hidden = true;
    document.getElementById("detailDrawer").hidden = true;
  }

  /* ----------------------------------------------------------------------
   * 10. Frame Rendering Loop (WebGL2 + 2D HUD Overlay)
   * -------------------------------------------------------------------- */
  let stageW = 800, stageH = 490, dpr = 1;
  function resizeCanvases() {
    const rect = document.getElementById("threatMapStage").getBoundingClientRect();
    stageW = Math.max(300, Math.floor(rect.width));
    stageH = Math.max(260, Math.floor(rect.height));
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    glCanvas.width = Math.floor(stageW * dpr);
    glCanvas.height = Math.floor(stageH * dpr);
    hudCanvas.width = Math.floor(stageW * dpr);
    hudCanvas.height = Math.floor(stageH * dpr);
    if (gl) gl.viewport(0, 0, glCanvas.width, glCanvas.height);
  }

  function sampleArcPoint(ev, t) {
    const lon = ev.srcLon + (ev.dstLon - ev.srcLon) * t;
    const lat = ev.srcLat + (ev.dstLat - ev.srcLat) * t;
    const alt = Math.sin(Math.PI * t) * ev.peakAlt;
    return projectGeo(lon, lat, alt, stageW, stageH);
  }

  function renderWebGLFrame(now, palette) {
    gl.clearColor(palette.bg[0], palette.bg[1], palette.bg[2], 1.0);
    gl.clear(gl.COLOR_BUFFER_BIT);

    const aspect = stageW / Math.max(stageH, 1);

    // 1) Draw Graticule Grid
    gl.useProgram(programs.grid);
    gl.uniform1f(gl.getUniformLocation(programs.grid, "uMorph"), state.morph);
    gl.uniform1f(gl.getUniformLocation(programs.grid, "uZoom"), state.zoom);
    gl.uniform2f(gl.getUniformLocation(programs.grid, "uPan"), state.panX, state.panY);
    gl.uniform2f(gl.getUniformLocation(programs.grid, "uRot"), state.rotLon, state.rotLat);
    gl.uniform1f(gl.getUniformLocation(programs.grid, "uAspect"), aspect);
    gl.uniform4fv(gl.getUniformLocation(programs.grid, "uColor"), palette.grid);

    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.grid);
    const gridLoc = gl.getAttribLocation(programs.grid, "aLonLat");
    gl.enableVertexAttribArray(gridLoc);
    gl.vertexAttribPointer(gridLoc, 2, gl.FLOAT, false, 0, 0);
    gl.drawArrays(gl.LINES, 0, gridVertexCount);

    // 2) Draw World Continent Dots
    gl.useProgram(programs.dots);
    gl.uniform1f(gl.getUniformLocation(programs.dots, "uMorph"), state.morph);
    gl.uniform1f(gl.getUniformLocation(programs.dots, "uZoom"), state.zoom);
    gl.uniform2f(gl.getUniformLocation(programs.dots, "uPan"), state.panX, state.panY);
    gl.uniform2f(gl.getUniformLocation(programs.dots, "uRot"), state.rotLon, state.rotLat);
    gl.uniform1f(gl.getUniformLocation(programs.dots, "uAspect"), aspect);
    gl.uniform1f(gl.getUniformLocation(programs.dots, "uDpr"), dpr);
    gl.uniform4fv(gl.getUniformLocation(programs.dots, "uInnerColor"), palette.landInner);
    gl.uniform4fv(gl.getUniformLocation(programs.dots, "uCoastColor"), palette.landCoast);

    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.dots);
    const dotLoc = gl.getAttribLocation(programs.dots, "aDot");
    gl.enableVertexAttribArray(dotLoc);
    gl.vertexAttribPointer(dotLoc, 3, gl.FLOAT, false, 0, 0);
    gl.drawArrays(gl.POINTS, 0, WORLD_DOTS.length / 3);

    // 3) Build Dynamic Ribbon Vertices for Active Attack Arcs + Sprites
    const ribbonFloats = [];
    const spriteFloats = [];
    const pxToNdcX = 2.0 / stageW;
    const pxToNdcY = 2.0 / stageH;

    for (let i = 0; i < state.activeArcs.length; i++) {
      const ev = state.activeArcs[i];
      if (!state.filters[ev.cat]) continue;
      if (state.subFilter !== "all" && ev.subscription !== state.subFilter) continue;

      const progress = (now - ev.createdAt) / ev.duration;
      if (progress > 1.38) continue;

      const headT = Math.min(progress, 1.0);
      const tailT = Math.max(0.0, progress - 0.38);
      if (headT <= tailT) continue;

      const col = palette.cat[ev.cat] || palette.cat.exploit;
      const isSelected = ev.id === state.selectedEventId;
      const baseHalfW = isSelected ? 4.8 : 3.3;
      const steps = 22;

      let prevPt = null;
      for (let s = 0; s <= steps; s++) {
        const frac = s / steps;
        const t = tailT + (headT - tailT) * frac;
        const pt = sampleArcPoint(ev, t);
        const nextPt = s < steps ? sampleArcPoint(ev, tailT + (headT - tailT) * ((s + 1) / steps)) : pt;
        const dx = (s < steps ? nextPt.px - pt.px : pt.px - (prevPt ? prevPt.px : pt.px - 1));
        const dy = (s < steps ? nextPt.py - pt.py : pt.py - (prevPt ? prevPt.py : pt.py));
        const len = Math.hypot(dx, dy) || 1;
        const nx = -dy / len;
        const ny = dx / len;
        const taper = Math.pow(frac, 0.7);
        const halfW = baseHalfW * (0.35 + 0.65 * taper);
        const depthFade = pt.depth < -0.05 ? 0.16 : 1.0;
        const alpha = taper * (progress > 1.0 ? Math.max(0, 1.0 - (progress - 1.0) / 0.38) : 0.94) * depthFade;

        const offX = nx * halfW * pxToNdcX;
        const offY = -ny * halfW * pxToNdcY;

        // Degenerate bridge when starting a new strip
        if (s === 0 && ribbonFloats.length > 0) {
          const lastIdx = ribbonFloats.length - 7;
          ribbonFloats.push(
            ribbonFloats[lastIdx], ribbonFloats[lastIdx+1], 0, 0, 0, 0, 0,
            pt.ndcX + offX, pt.ndcY + offY, 0, 0, 0, 0, 0
          );
        }

        ribbonFloats.push(
          pt.ndcX + offX, pt.ndcY + offY, col[0], col[1], col[2], alpha, 1.0,
          pt.ndcX - offX, pt.ndcY - offY, col[0], col[1], col[2], alpha, -1.0
        );
        prevPt = pt;
      }

      // Leading Comet Spark Head
      if (progress <= 1.02) {
        const hp = sampleArcPoint(ev, headT);
        const depthFade = hp.depth < -0.05 ? 0.16 : 1.0;
        spriteFloats.push(hp.ndcX, hp.ndcY, isSelected ? 19.0 : 13.0, col[0], col[1], col[2], 0.96 * depthFade, 0.0);
      }

      // Trigger impact shockwave once head reaches target
      if (progress >= 1.0 && !ev.impacted) {
        ev.impacted = true;
        state.impacts.push({ lon: ev.dstLon, lat: ev.dstLat, cat: ev.cat, start: now, duration: 920 });
        if (state.impacts.length > 36) state.impacts.shift();
      }
    }

    // Draw Ribbons
    if (ribbonFloats.length > 0) {
      gl.useProgram(programs.ribbon);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffers.ribbon);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(ribbonFloats), gl.DYNAMIC_DRAW);
      const stride = 7 * 4;
      const posLoc = gl.getAttribLocation(programs.ribbon, "aPos");
      const colLoc = gl.getAttribLocation(programs.ribbon, "aColor");
      const sideLoc = gl.getAttribLocation(programs.ribbon, "aSide");
      gl.enableVertexAttribArray(posLoc);
      gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, stride, 0);
      gl.enableVertexAttribArray(colLoc);
      gl.vertexAttribPointer(colLoc, 4, gl.FLOAT, false, stride, 2 * 4);
      gl.enableVertexAttribArray(sideLoc);
      gl.vertexAttribPointer(sideLoc, 1, gl.FLOAT, false, stride, 6 * 4);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, ribbonFloats.length / 7);
    }

    // Add Impact Shockwave Rings to sprites
    for (let i = state.impacts.length - 1; i >= 0; i--) {
      const imp = state.impacts[i];
      const p = (now - imp.start) / imp.duration;
      if (p >= 1.0) { state.impacts.splice(i, 1); continue; }
      const pt = projectGeo(imp.lon, imp.lat, 0, stageW, stageH);
      const col = palette.cat[imp.cat] || palette.cat.exploit;
      const depthFade = pt.depth < -0.05 ? 0.15 : 1.0;
      spriteFloats.push(pt.ndcX, pt.ndcY, 12.0 + p * 44.0, col[0], col[1], col[2], (1.0 - p) * 0.85 * depthFade, 1.0);
    }

    // Add Azure Hub Beacons
    const pulse = 0.5 + 0.5 * Math.sin(now * 0.004);
    for (const hub of AZURE_HUBS) {
      if (state.subFilter !== "all" && hub.sub !== state.subFilter) continue;
      const pt = projectGeo(hub.lon, hub.lat, 0, stageW, stageH);
      const depthFade = pt.depth < -0.05 ? 0.2 : 1.0;
      const c = palette.cat.ddos; // Teal live beacon
      spriteFloats.push(pt.ndcX, pt.ndcY, 15.0 + pulse * 4.0, c[0], c[1], c[2], 0.92 * depthFade, 2.0);
    }

    // Draw Sprites
    if (spriteFloats.length > 0) {
      gl.useProgram(programs.sprite);
      gl.uniform1f(gl.getUniformLocation(programs.sprite, "uDpr"), dpr);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffers.sprite);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(spriteFloats), gl.DYNAMIC_DRAW);
      const stride = 8 * 4;
      const posLoc = gl.getAttribLocation(programs.sprite, "aPos");
      const szLoc = gl.getAttribLocation(programs.sprite, "aSize");
      const colLoc = gl.getAttribLocation(programs.sprite, "aColor");
      const kindLoc = gl.getAttribLocation(programs.sprite, "aKind");
      gl.enableVertexAttribArray(posLoc);
      gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, stride, 0);
      gl.enableVertexAttribArray(szLoc);
      gl.vertexAttribPointer(szLoc, 1, gl.FLOAT, false, stride, 2 * 4);
      gl.enableVertexAttribArray(colLoc);
      gl.vertexAttribPointer(colLoc, 4, gl.FLOAT, false, stride, 3 * 4);
      gl.enableVertexAttribArray(kindLoc);
      gl.vertexAttribPointer(kindLoc, 1, gl.FLOAT, false, stride, 7 * 4);
      gl.drawArrays(gl.POINTS, 0, spriteFloats.length / 8);
    }
  }

  function renderFallback2DFrame(now, palette) {
    if (!fallback2d) return;
    const ctx = fallback2d;
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--map-bg").trim();
    ctx.fillRect(0, 0, stageW, stageH);

    // Dots
    for (let i = 0; i < WORLD_DOTS.length; i += 3) {
      const pt = projectGeo(WORLD_DOTS[i], WORLD_DOTS[i + 1], 0, stageW, stageH);
      if (pt.depth < -0.1) continue;
      ctx.fillStyle = WORLD_DOTS[i + 2] > 0.5 ? (palette.isDark ? "rgba(108,142,178,0.85)" : "rgba(107,130,155,0.85)") : (palette.isDark ? "rgba(68,92,122,0.65)" : "rgba(163,181,201,0.72)");
      ctx.fillRect(pt.px - 1, pt.py - 1, 2.2, 2.2);
    }

    // Arcs
    for (const ev of state.activeArcs) {
      if (!state.filters[ev.cat]) continue;
      const progress = (now - ev.createdAt) / ev.duration;
      if (progress > 1.35) continue;
      const headT = Math.min(progress, 1.0);
      const tailT = Math.max(0.0, progress - 0.36);
      ctx.strokeStyle = palette.cssCat[ev.cat];
      ctx.lineWidth = ev.id === state.selectedEventId ? 2.6 : 1.8;
      ctx.beginPath();
      for (let s = 0; s <= 18; s++) {
        const t = tailT + (headT - tailT) * (s / 18);
        const pt = sampleArcPoint(ev, t);
        if (s === 0) ctx.moveTo(pt.px, pt.py); else ctx.lineTo(pt.px, pt.py);
      }
      ctx.stroke();
    }
    ctx.restore();
  }

  function renderHudOverlay(palette) {
    hudCtx.save();
    hudCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
    hudCtx.clearRect(0, 0, stageW, stageH);

    // Draw subtle Globe horizon silhouette when morphed toward 3D Globe
    if (state.morph > 0.05) {
      const cx = stageW * 0.5;
      const cy = stageH * 0.5;
      const r = 0.78 * state.zoom * (stageH * 0.5);
      hudCtx.beginPath();
      hudCtx.arc(cx, cy, r, 0, Math.PI * 2);
      hudCtx.strokeStyle = palette.isDark
        ? `rgba(45, 212, 191, ${(0.24 * state.morph).toFixed(3)})`
        : `rgba(15, 118, 110, ${(0.20 * state.morph).toFixed(3)})`;
      hudCtx.lineWidth = 1.25;
      hudCtx.stroke();
    }

    // Draw Crisp Labels for Monitored Azure Hubs
    hudCtx.font = "600 11.5px 'Segoe UI', 'Noto Sans KR', sans-serif";
    hudCtx.textBaseline = "middle";
    for (const hub of AZURE_HUBS) {
      if (state.subFilter !== "all" && hub.sub !== state.subFilter) continue;
      const pt = projectGeo(hub.lon, hub.lat, 0, stageW, stageH);
      if (pt.depth < 0.05) continue;
      const label = hub.code;
      const w = hudCtx.measureText(label).width + 12;
      const x = pt.px + (hub.dx || 10);
      const y = pt.py + (hub.dy || -10);
      hudCtx.fillStyle = palette.isDark ? "rgba(17, 23, 32, 0.86)" : "rgba(255, 255, 255, 0.90)";
      hudCtx.strokeStyle = palette.isDark ? "rgba(45, 212, 191, 0.42)" : "rgba(15, 118, 110, 0.36)";
      hudCtx.lineWidth = 1;
      hudCtx.beginPath();
      hudCtx.roundRect(x, y - 9, w, 18, 3);
      hudCtx.fill();
      hudCtx.stroke();
      hudCtx.fillStyle = palette.text;
      hudCtx.fillText(label, x + 6, y + 0.5);
    }
    hudCtx.restore();
  }

  /* ----------------------------------------------------------------------
   * 11. Main RAF Loop (Document Visibility Aware)
   * -------------------------------------------------------------------- */
  let lastFrame = performance.now();
  let lastSpawn = 0;
  let lastUiTick = 0;
  let framesInSec = 0;
  let fpsStamp = performance.now();

  function tick(now) {
    requestAnimationFrame(tick);
    if (document.hidden) {
      lastFrame = now;
      return;
    }

    const dt = Math.min(0.05, (now - lastFrame) / 1000);
    lastFrame = now;

    // Smoothly morph between 2D Flat (0) and 3D Globe (1)
    state.morph += (state.targetMorph - state.morph) * Math.min(1, dt * 7.5);
    if (Math.abs(state.targetMorph - state.morph) < 0.002) state.morph = state.targetMorph;

    // Auto-orbit in 3D Globe mode
    if (state.projMode === "globe" && state.autoRotate && !state.paused && !isDragging && !prefersReducedMotion) {
      state.rotLon = (state.rotLon + dt * 9.5) % 360;
    }

    // Spawn simulated attacks
    const spawnInterval = state.burstMode ? 120 : (prefersReducedMotion ? 900 : 340);
    if (!state.paused && now - lastSpawn >= spawnInterval) {
      lastSpawn = now;
      spawnAttack(now);
      if (state.burstMode) spawnAttack(now);
    }

    // Expire completed arcs
    state.activeArcs = state.activeArcs.filter((ev) => (now - ev.createdAt) / ev.duration <= 1.38);

    const palette = getPalette();
    if (gl) {
      renderWebGLFrame(now, palette);
    } else {
      renderFallback2DFrame(now, palette);
    }
    renderHudOverlay(palette);

    // FPS & periodic DOM metric sync
    framesInSec += 1;
    if (now - fpsStamp >= 1000) {
      state.fps = Math.min(60, Math.round((framesInSec * 1000) / (now - fpsStamp)));
      state.evPerSec = state.paused ? 0 : (state.burstMode ? 14.8 + Math.random() * 2.4 : 2.9 + Math.random() * 1.1);
      framesInSec = 0;
      fpsStamp = now;
    }
    if (now - lastUiTick >= 650) {
      lastUiTick = now;
      state.sparkHistory.total.shift();
      state.sparkHistory.total.push(Math.round(state.evPerSec * 14));
      renderMetrics();
      renderRankings();
    }
  }

  /* ----------------------------------------------------------------------
   * 12. Pointer Interaction (Pan / Orbit / Ctrl+Wheel Zoom / Hover / Click)
   * -------------------------------------------------------------------- */
  const stageEl = document.getElementById("threatMapStage");
  const tooltipEl = document.getElementById("mapTooltip");
  let isDragging = false;
  let dragMoved = false;
  let dragStartX = 0, dragStartY = 0;

  function hitTestCanvas(clientX, clientY) {
    const rect = stageEl.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;

    // Check Azure hubs first
    for (const hub of AZURE_HUBS) {
      if (state.subFilter !== "all" && hub.sub !== state.subFilter) continue;
      const pt = projectGeo(hub.lon, hub.lat, 0, stageW, stageH);
      if (pt.depth < 0.0) continue;
      if (Math.hypot(pt.px - mx, pt.py - my) < 18) {
        return { kind: "hub", hub, px: pt.px, py: pt.py };
      }
    }

    // Check active arc heads/midpoints
    const now = performance.now();
    for (let i = state.activeArcs.length - 1; i >= 0; i--) {
      const ev = state.activeArcs[i];
      if (!state.filters[ev.cat]) continue;
      const progress = Math.min(1.0, (now - ev.createdAt) / ev.duration);
      for (let s = 0; s <= 6; s++) {
        const t = Math.max(0, progress - s * 0.06);
        const pt = sampleArcPoint(ev, t);
        if (pt.depth < 0.0) continue;
        if (Math.hypot(pt.px - mx, pt.py - my) < 14) {
          return { kind: "event", ev, px: pt.px, py: pt.py };
        }
      }
    }
    return null;
  }

  function showTooltip(hit, mx, my) {
    if (!hit) { tooltipEl.hidden = true; return; }
    if (hit.kind === "hub") {
      const h = hit.hub;
      const cnt = state.targetCounts.get(h.name) || 0;
      tooltipEl.innerHTML = `<div class="map-tooltip-head"><span>Azure · ${h.name}</span><span class="cs-badge tone-live"><span class="cs-dot"></span>${h.code}</span></div>
        <div class="map-tooltip-grid">
          <span>구독</span><strong>${h.sub}</strong>
          <span>관제 리소스</span><strong>${h.resources.join(", ")}</strong>
          <span>누적 탐지</span><strong>${cnt.toLocaleString()}건</strong>
        </div>`;
    } else {
      const ev = hit.ev;
      tooltipEl.innerHTML = `<div class="map-tooltip-head"><span>${ev.vector}</span><span class="cs-badge tone-${ev.tone}"><span class="cs-dot"></span>${ev.tier}</span></div>
        <div class="map-tooltip-grid">
          <span>출발지</span><strong>${ev.originCountry} (${ev.srcIp})</strong>
          <span>대상</span><strong>${ev.resource} · ${ev.hubCode}</strong>
          <span>기법</span><strong>${ev.mitre}</strong>
          <span>대응</span><strong>${currentLang === "ko" ? ev.actionKo : ev.actionEn} (${ev.agent})</strong>
        </div>`;
    }
    const tx = Math.min(stageW - 280, Math.max(12, mx + 14));
    const ty = Math.min(stageH - 135, Math.max(12, my + 14));
    tooltipEl.style.left = tx + "px";
    tooltipEl.style.top = ty + "px";
    tooltipEl.hidden = false;
  }

  stageEl.addEventListener("pointerdown", (e) => {
    if (e.target.closest("button")) return;
    isDragging = true;
    dragMoved = false;
    dragStartX = e.clientX;
    dragStartY = e.clientY;
    stageEl.classList.add("is-dragging");
    stageEl.setPointerCapture(e.pointerId);
  });

  stageEl.addEventListener("pointermove", (e) => {
    const rect = stageEl.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    if (isDragging) {
      const dx = e.clientX - dragStartX;
      const dy = e.clientY - dragStartY;
      if (Math.hypot(dx, dy) > 3) dragMoved = true;
      dragStartX = e.clientX;
      dragStartY = e.clientY;
      if (state.projMode === "globe") {
        state.rotLon = (state.rotLon + dx * 0.35) % 360;
        state.rotLat = Math.max(-65, Math.min(65, state.rotLat + dy * 0.25));
      } else {
        state.panX = Math.max(-1.2, Math.min(1.2, state.panX + (dx / stageW) * 2.0));
        state.panY = Math.max(-0.9, Math.min(0.9, state.panY - (dy / stageH) * 2.0));
      }
      tooltipEl.hidden = true;
      return;
    }
    const hit = hitTestCanvas(e.clientX, e.clientY);
    showTooltip(hit, mx, my);
  });

  stageEl.addEventListener("pointerup", (e) => {
    if (!isDragging) return;
    isDragging = false;
    stageEl.classList.remove("is-dragging");
    if (!dragMoved) {
      const hit = hitTestCanvas(e.clientX, e.clientY);
      if (hit && hit.kind === "event") {
        openEventDrawer(hit.ev);
      } else if (hit && hit.kind === "hub") {
        const h = hit.hub;
        openDrawer(
          `Azure 관제 허브 · ${h.name}`,
          `리전 코드: ${h.code} · 구독: ${h.sub}`,
          [
            ["관제 리소스", h.resources.join(", ")],
            ["누적 탐지 건수", `${(state.targetCounts.get(h.name) || 0).toLocaleString()}건`],
            ["자동 방어 상태", "보안 기준 충족 (WAF · NSG · Heimdall)"],
            ["좌표", `${h.lat.toFixed(2)}°N, ${h.lon.toFixed(2)}°E`]
          ],
          "해당 Azure 리전으로 유입되는 글로벌 공격 궤적은 규칙 기반 T0 방어선에서 1차 차단되며, 고위험 침투 징후만 담당자 승인 대기함으로 전달됩니다.",
          { lon: h.lon, lat: h.lat }
        );
      }
    }
  });

  stageEl.addEventListener("pointerleave", () => { tooltipEl.hidden = true; });

  stageEl.addEventListener("wheel", (e) => {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.12 : 0.89;
    state.zoom = Math.max(0.8, Math.min(3.2, state.zoom * factor));
  }, { passive: false });

  /* ----------------------------------------------------------------------
   * 13. UI Event Bindings
   * -------------------------------------------------------------------- */
  document.getElementById("btnThemeToggle").addEventListener("click", (e) => {
    const isDark = document.documentElement.getAttribute("data-theme") === "dark";
    if (isDark) {
      document.documentElement.removeAttribute("data-theme");
      e.currentTarget.setAttribute("aria-pressed", "false");
    } else {
      document.documentElement.setAttribute("data-theme", "dark");
      e.currentTarget.setAttribute("aria-pressed", "true");
    }
    applyLanguage();
  });

  document.getElementById("btnLangToggle").addEventListener("click", () => {
    currentLang = currentLang === "ko" ? "en" : "ko";
    applyLanguage();
    renderMetrics();
    renderFeedIncremental();
  });

  document.getElementById("btnPauseStream").addEventListener("click", (e) => {
    state.paused = !state.paused;
    e.currentTarget.setAttribute("aria-pressed", String(state.paused));
    const badge = document.getElementById("streamStatusBadge");
    badge.className = "cs-badge " + (state.paused ? "tone-sre" : "tone-live");
    applyLanguage();
  });

  document.getElementById("btnBurstMode").addEventListener("click", (e) => {
    state.burstMode = !state.burstMode;
    e.currentTarget.setAttribute("aria-pressed", String(state.burstMode));
  });

  document.getElementById("subScopeSelect").addEventListener("change", (e) => {
    state.subFilter = e.target.value;
    renderFeedIncremental();
    renderMetrics();
  });

  document.querySelectorAll("[data-proj-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-proj-mode]").forEach((b) => {
        b.classList.remove("is-active");
        b.setAttribute("aria-selected", "false");
      });
      btn.classList.add("is-active");
      btn.setAttribute("aria-selected", "true");
      state.projMode = btn.getAttribute("data-proj-mode");
      state.targetMorph = state.projMode === "globe" ? 1.0 : 0.0;
      document.getElementById("btnAutoRotate").hidden = state.projMode !== "globe";
      state.panX = 0;
      state.panY = 0;
      renderMetrics();
    });
  });

  document.getElementById("btnAutoRotate").addEventListener("click", (e) => {
    state.autoRotate = !state.autoRotate;
    e.currentTarget.setAttribute("aria-pressed", String(state.autoRotate));
  });

  document.querySelectorAll("[data-attack-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const cat = btn.getAttribute("data-attack-filter");
      state.filters[cat] = !state.filters[cat];
      btn.setAttribute("aria-pressed", String(state.filters[cat]));
      renderFeedIncremental();
      renderMetrics();
    });
  });

  document.querySelectorAll("[data-rank-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-rank-tab]").forEach((b) => {
        b.classList.remove("is-active");
        b.setAttribute("aria-selected", "false");
      });
      btn.classList.add("is-active");
      btn.setAttribute("aria-selected", "true");
      state.rankTab = btn.getAttribute("data-rank-tab");
      renderRankings();
    });
  });

  document.getElementById("btnZoomIn").addEventListener("click", () => { state.zoom = Math.min(3.2, state.zoom * 1.2); renderMetrics(); });
  document.getElementById("btnZoomOut").addEventListener("click", () => { state.zoom = Math.max(0.8, state.zoom / 1.2); renderMetrics(); });
  document.getElementById("btnZoomReset").addEventListener("click", () => {
    state.zoom = 1.0; state.panX = 0; state.panY = 0; state.rotLon = -108; state.rotLat = 18;
    renderMetrics();
  });

  document.getElementById("liveFeedBody").addEventListener("click", (e) => {
    const tr = e.target.closest("tr[data-ev-id]");
    if (!tr) return;
    const ev = state.recentFeed.find((x) => x.id === tr.getAttribute("data-ev-id"));
    if (ev) openEventDrawer(ev);
  });

  document.getElementById("auditHistoryBody").addEventListener("click", (e) => {
    const tr = e.target.closest("tr[data-ev-id]");
    if (!tr) return;
    const ev = state.auditHistory.find((x) => x.id === tr.getAttribute("data-ev-id"));
    if (ev) openEventDrawer(ev);
  });

  document.querySelectorAll("[data-kpi-detail]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.getAttribute("data-kpi-detail");
      const map = {
        today: ["오늘 탐지된 공격 요약", "실시간 누적 통계 · UTC 기준", [["총 누적 탐지", state.totalAttacks.toLocaleString() + "건"], ["현재 유입률", `${state.evPerSec.toFixed(1)} ev/s`], ["활성 궤적", `${state.activeArcs.length}건`]], "전 세계 15개 주요 발신 거점에서 6개 Azure 관제 리전으로 유입되는 위협 탐지 궤적을 집계합니다."],
        blocked: ["자동 차단 · 보안 가드 현황", "T0 규칙 기반 방어선", [["자동 차단율", document.getElementById("kpiBlockedRate").textContent], ["T0 차단 건수", state.tierCounts.T0.toLocaleString() + "건"], ["적용 정책", "WAF · NSG · Heimdall 규칙"]], "반복 공격 패턴은 지연 없이 규칙 기반으로 자동 차단하며 운영 이력에 증적을 남깁니다."],
        highrisk: ["고위험 침투 · 격리 검토", "T1 에이전트 격리 초안", [["검토 대상", `${state.sessionHighRisk}건`], ["주요 유형", "익스플로잇 · 랜섬웨어 C2"], ["담당 에이전트", "Vidar · Odin"]], "규칙만으로 즉시 종결하기 어려운 침투 정황은 격리 초안을 생성해 영향 범위를 사전 검증합니다."],
        approval: ["담당자 승인 대기함 (A3)", "사람 확인 필요 항목", [["승인 대기", `${state.sessionApproval}건`], ["주요 조치", "IP 대역 차단 · Key Vault 토큰 회수"], ["담당 에이전트", "Forseti"]], "고위험 A3 차단 및 격리 조치는 반드시 명시적 담당자 승인 후에만 실행됩니다."]
      };
      const [t, m, f, n] = map[kind];
      openDrawer(t, m, f, n, null);
    });
  });

  document.querySelectorAll("[data-signal-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.getAttribute("data-signal-id");
      const sigMap = {
        "sig-sqli": ["prod-gw-kr SQLi 패턴 차단", "Korea Central · T0 자동 차단", [["대상 리소스", "prod-gw-kr (Application Gateway)"], ["공격 유형", "SQL Injection (CVE-2026-1842)"], ["차단 건수", "최근 15분 42건"]], "비정상 SQL 페이로드가 WAF 규칙에 의해 즉시 차단되었습니다.", { lon: 126.98, lat: 37.57 }],
        "sig-kv": ["kv-prod-kr 비정상 토큰 시도", "Korea Central · T2 담당자 승인 대기", [["대상 리소스", "kv-prod-kr (Key Vault)"], ["공격 유형", "Entra ID Token Replay Attempt"], ["필요 승인", "A3 임시 IP 예외 회수"]], "허가되지 않은 대역에서의 반복 토큰 시도가 감지되어 Forseti가 담당자 승인을 요청했습니다.", { lon: 126.98, lat: 37.57 }],
        "sig-aks": ["prod-aks-02 크립토마이너 시도", "Korea Central · T1 격리 초안", [["대상 리소스", "prod-aks-02 (AKS Node Pool)"], ["공격 유형", "Cryptominer Container Drop"], ["권장 조치", "네트워크 정책 격리 초안 검토"]], "비인가 이미지 풀 시도가 감지되어 Vidar가 파드 격리 초안을 준비했습니다.", { lon: 126.98, lat: 37.57 }]
      };
      const [t, m, f, n, c] = sigMap[id];
      openDrawer(t, m, f, n, c);
    });
  });

  document.getElementById("btnExportSnapshot").addEventListener("click", () => {
    const payload = {
      generated_at_utc: new Date().toISOString(),
      mode: "simulation_mock",
      execution_authority: false,
      engine: state.engine,
      projection: state.projMode,
      subscription_scope: state.subFilter,
      total_attacks_today: state.totalAttacks,
      tier_counts: state.tierCounts,
      recent_events: state.recentFeed.slice(0, 12)
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "fdai-threat-detection-snapshot.json";
    a.click();
    URL.revokeObjectURL(url);
  });

  document.getElementById("drawerCloseBtn").addEventListener("click", closeDrawer);
  document.getElementById("drawerBackdrop").addEventListener("click", closeDrawer);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !document.getElementById("detailDrawer").hidden) {
      closeDrawer();
    } else if (e.key === " " && document.activeElement === glCanvas) {
      e.preventDefault();
      document.getElementById("btnPauseStream").click();
    }
  });

  /* ----------------------------------------------------------------------
   * 14. Bootstrap
   * -------------------------------------------------------------------- */
  initWebGL2();
  resizeCanvases();
  window.addEventListener("resize", resizeCanvases);
  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(resizeCanvases).observe(stageEl);
  }

  // Seed initial wave of attacks so canvas & feeds are immediately alive on load
  const bootNow = performance.now();
  for (let i = 0; i < 14; i++) {
    spawnAttack(bootNow - i * 160);
  }
  applyLanguage();
  renderMetrics();
  renderRankings();
  requestAnimationFrame(tick);
})();
