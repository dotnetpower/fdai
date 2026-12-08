/* FDAI Console: Reusable WebGL2 Global Real-Time Threat Detection Map Engine
 * Shared by Component Catalog (/components, /components-v2) and Operations (/operations/threat-map).
 * Enforces: WebGL2 + 2D Canvas automatic fallback, Light/Dark palette sync, document.hidden pause,
 * prefers-reduced-motion compliance, and strict Live vs Sample data boundary (no fake data in Live). */
(function () {
  "use strict";

  function tUi(ko, en) {
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
      return window.fdaiV4I18n.t(ko, en);
    }
    var lang = (document.documentElement && document.documentElement.lang) || "ko";
    return String(lang).toLowerCase().startsWith("en") ? en : ko;
  }

  function escHtml(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
    });
  }

  /* Compact world continent polygons -> dot matrix with coastal highlight */
  var LAND_POLYGONS = [
    [[-166,65],[-156,71],[-135,69],[-110,70],[-92,69],[-80,62],[-65,60],[-55,52],[-64,45],[-70,42],[-76,35],[-81,25],[-83,30],[-90,29],[-97,26],[-97,19],[-88,21],[-84,10],[-78,8],[-84,12],[-93,15],[-105,20],[-114,31],[-124,41],[-125,49],[-138,59],[-152,60],[-162,55],[-166,60]],
    [[-52,60],[-42,60],[-20,70],[-18,81],[-42,83],[-68,77],[-56,67]],
    [[-79,9],[-72,12],[-61,10],[-50,1],[-35,-6],[-38,-15],[-42,-23],[-53,-34],[-65,-42],[-68,-54],[-75,-52],[-73,-38],[-71,-18],[-81,-5],[-78,2]],
    [[-9,37],[-9,43],[-2,43],[-4,48],[2,51],[9,54],[8,58],[5,61],[14,68],[28,71],[42,67],[58,68],[60,55],[48,47],[40,45],[30,46],[26,41],[20,39],[15,38],[12,44],[6,43],[-1,38],[-5,36]],
    [[-10,52],[-6,55],[-2,58],[1,52],[-5,50]],
    [[-17,15],[-13,28],[-6,36],[10,37],[11,33],[25,32],[33,31],[43,12],[51,11],[41,-2],[40,-15],[33,-26],[20,-35],[15,-26],[12,-6],[9,4],[0,5],[-8,5],[-15,11]],
    [[44,-25],[47,-25],[50,-13],[44,-16]],
    [[34,31],[36,37],[48,30],[56,26],[59,22],[52,15],[44,13],[39,22],[35,28]],
    [[60,68],[85,73],[115,74],[145,71],[172,66],[164,59],[155,51],[141,53],[135,44],[129,40],[129,35],[126,34],[125,38],[122,40],[118,39],[122,31],[120,23],[110,20],[108,11],[104,2],[100,6],[98,16],[90,22],[80,10],[77,8],[72,21],[67,25],[60,25],[50,30],[48,40],[56,48],[60,56]],
    [[130,31],[135,34],[141,38],[145,44],[141,45],[136,37],[131,34]],
    [[120,22],[122,22],[122,25],[120,25]],
    [[120,18],[123,18],[126,7],[122,6],[120,14]],
    [[95,5],[105,-6],[115,-8],[114,-6],[104,-2],[98,3]],
    [[109,1],[118,5],[118,-3],[111,-3]],
    [[114,-22],[123,-16],[131,-12],[136,-12],[143,-11],[149,-21],[153,-28],[150,-37],[140,-38],[132,-32],[122,-34],[115,-34],[113,-26]],
    [[167,-46],[172,-43],[178,-37],[174,-36],[170,-42]]
  ];

  function pointInPolygon(x, y, poly) {
    var inside = false;
    for (var i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      var xi = poly[i][0], yi = poly[i][1];
      var xj = poly[j][0], yj = poly[j][1];
      var intersect = ((yi > y) !== (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) || 1e-9) + xi);
      if (intersect) inside = !inside;
    }
    return inside;
  }

  function isLand(lon, lat) {
    for (var i = 0; i < LAND_POLYGONS.length; i++) {
      if (pointInPolygon(lon, lat, LAND_POLYGONS[i])) return true;
    }
    return false;
  }

  var WORLD_DOTS = (function () {
    var dots = [];
    var step = 1.8;
    for (var lat = -58; lat <= 80; lat += step) {
      for (var lon = -176; lon <= 178; lon += step) {
        if (!isLand(lon, lat)) continue;
        var coastal = (
          !isLand(lon + step, lat) || !isLand(lon - step, lat) ||
          !isLand(lon, lat + step) || !isLand(lon, lat - step)
        ) ? 1.0 : 0.0;
        dots.push(lon, lat, coastal);
      }
    }
    return new Float32Array(dots);
  })();

  var GRATICULE_VERTS = (function () {
    var verts = [];
    for (var lat = -60; lat <= 60; lat += 30) {
      for (var lon = -180; lon < 180; lon += 6) verts.push(lon, lat, lon + 6, lat);
    }
    for (var lon2 = -180; lon2 <= 180; lon2 += 30) {
      for (var lat2 = -72; lat2 < 78; lat2 += 6) verts.push(lon2, lat2, lon2, lat2 + 6);
    }
    return new Float32Array(verts);
  })();

  var AZURE_HUBS = [
    { id: "kr-central", code: "KRC", provider: "Azure", countryCode: "KR", name: "Korea Central (Seoul)", sub: "prod-core-kr", lon: 126.98, lat: 37.57, dx: -48, dy: -12, resources: ["prod-gw-kr", "kv-prod-kr", "prod-aks-02", "pg-orders-kr"] },
    { id: "aws-use1", code: "AWS-USE1", provider: "AWS", countryCode: "US", name: "AWS US East (N. Virginia)", sub: "sec-shared-hub", lon: -77.49, lat: 39.04, dx: 10, dy: -10, resources: ["alb-edge-us", "eks-core-us", "rds-sec-us"] },
    { id: "eu-west", code: "EUW", provider: "Azure", countryCode: "NL", name: "West Europe (Amsterdam)", sub: "prod-data-platform", lon: 4.90, lat: 52.37, dx: 10, dy: -12, resources: ["edge-waf-eu", "synapse-gw-eu", "aks-analytics-eu"] },
    { id: "gcp-nrt", code: "GCP-NRT", provider: "GCP", countryCode: "JP", name: "GCP Tokyo (asia-northeast1)", sub: "prod-core-kr", lon: 139.69, lat: 35.69, dx: 10, dy: 12, resources: ["gke-dr-jp", "cloud-armor-jp"] },
    { id: "sg-sea", code: "SEA", provider: "OCI", countryCode: "SG", name: "OCI Singapore (ap-singapore-1)", sub: "prod-data-platform", lon: 103.82, lat: 1.35, dx: 10, dy: 10, resources: ["ingest-hub-sg", "oke-sea"] },
    { id: "au-east", code: "AUE", provider: "Azure", countryCode: "AU", name: "Australia East (Sydney)", sub: "sec-shared-hub", lon: 151.21, lat: -33.87, dx: -44, dy: -12, resources: ["sec-relay-au", "kv-backup-au"] }
  ];

  var ORIGIN_NODES = [
    { code: "CN", country: "China", labelKo: "중국", lon: 116.40, lat: 39.90, ipPrefix: "198.51.100.", ref: true },
    { code: "RU", country: "Russia", labelKo: "러시아", lon: 37.62, lat: 55.75, ipPrefix: "192.0.2.", ref: true },
    { code: "KP", country: "North Korea", labelKo: "북한", lon: 125.76, lat: 39.03, ipPrefix: "203.0.113.", ref: true },
    { code: "IR", country: "Iran", labelKo: "이란", lon: 51.39, lat: 35.69, ipPrefix: "198.51.100.", ref: true },
    { code: "US", country: "United States", labelKo: "미국", lon: -98.58, lat: 39.83, ipPrefix: "198.51.100.", ref: true },
    { code: "DE", country: "Germany", labelKo: "독일", lon: 10.45, lat: 51.16, ipPrefix: "203.0.113.", ref: true },
    { code: "NL", country: "Netherlands", labelKo: "네덜란드", lon: 4.90, lat: 52.37, ipPrefix: "192.0.2." },
    { code: "BR", country: "Brazil", labelKo: "브라질", lon: -46.63, lat: -23.55, ipPrefix: "198.51.100.", ref: true },
    { code: "IN", country: "India", labelKo: "인도", lon: 72.88, lat: 19.08, ipPrefix: "203.0.113.", ref: true },
    { code: "GB", country: "United Kingdom", labelKo: "영국", lon: -0.13, lat: 51.51, ipPrefix: "203.0.113." },
    { code: "FR", country: "France", labelKo: "프랑스", lon: 2.35, lat: 48.86, ipPrefix: "192.0.2." },
    { code: "VN", country: "Vietnam", labelKo: "베트남", lon: 105.85, lat: 21.03, ipPrefix: "198.51.100." },
    { code: "UA", country: "Ukraine", labelKo: "우크라이나", lon: 30.52, lat: 50.45, ipPrefix: "203.0.113." },
    { code: "TR", country: "Turkey", labelKo: "튀르키예", lon: 28.98, lat: 41.01, ipPrefix: "192.0.2." },
    { code: "ZA", country: "South Africa", labelKo: "남아공", lon: 28.05, lat: -26.20, ipPrefix: "198.51.100." },
    { code: "MX", country: "Mexico", labelKo: "멕시코", lon: -99.13, lat: 19.43, ipPrefix: "203.0.113." },
    { code: "ID", country: "Indonesia", labelKo: "인도네시아", lon: 106.85, lat: -6.21, ipPrefix: "192.0.2." },
    { code: "SG", country: "Singapore", labelKo: "싱가포르", lon: 103.82, lat: 1.35, ipPrefix: "198.51.100.", ref: true },
    { code: "JP", country: "Japan", labelKo: "일본", lon: 139.69, lat: 35.69, ipPrefix: "203.0.113.", ref: true },
    { code: "KR", country: "South Korea", labelKo: "한국", lon: 126.98, lat: 37.57, ipPrefix: "192.0.2." }
  ];

  var COUNTRY_KO_LABELS = ORIGIN_NODES.reduce(function (acc, n) { acc[n.code] = n.labelKo; return acc; }, { BY: "벨라루스", TW: "대만", HK: "홍콩", AU: "호주", CA: "캐나다", IL: "이스라엘", AE: "UAE" });
  var GLOBAL_REF_COUNTRIES = ORIGIN_NODES.filter(function (n) { return n.ref; }).map(function (n) { return { code: n.code, country: n.country, lon: n.lon, lat: n.lat, count: 0, isRef: true }; });

  var SYNTHETIC_CATALOG = {
    exploit: [
      { name: "SQL Injection (CVE-2026-1842)", mitre: "T1190 · Exploit Public-Facing App", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "K8s API RBAC Escalation Probe", mitre: "T1068 · Privilege Escalation", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" },
      { name: "SSRF IMDS Metadata Probe", mitre: "T1552.005 · Cloud Instance Metadata", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "OpenSSH Pre-Auth RCE Attempt", mitre: "T1210 · Exploitation of Remote Services", agent: "Forseti", tier: "T2", actionKo: "T2 승인 대기", actionEn: "T2 Approval Pending" }
    ],
    malware: [
      { name: "Ransomware C2 Beacon Callback", mitre: "T1486 · Data Encrypted for Impact", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" },
      { name: "Cryptominer Container Drop", mitre: "T1496 · Resource Hijacking", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "Botnet Mirai Variant Scanner", mitre: "T1583.005 · Botnet Infrastructure", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" }
    ],
    phishing: [
      { name: "Entra ID Token Replay Attempt", mitre: "T1528 · Steal Application Access Token", agent: "Forseti", tier: "T2", actionKo: "T2 승인 대기", actionEn: "T2 Approval Pending" },
      { name: "OAuth Consent Phishing Hook", mitre: "T1566.002 · Spearphishing Link", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "Key Vault Secret Credential Spray", mitre: "T1110.003 · Password Spraying", agent: "Vidar", tier: "T1", actionKo: "T1 격리 초안", actionEn: "T1 Isolation Draft" }
    ],
    ddos: [
      { name: "L7 HTTP/2 Rapid Reset Flood", mitre: "T1498.001 · Direct Network Flood", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" },
      { name: "WAF Edge Rate-Limit Surge", mitre: "T1499 · Endpoint DoS", agent: "Heimdall", tier: "T0", actionKo: "T0 자동 차단", actionEn: "T0 Auto-Block" }
    ]
  };

  var CAT_TONE = { exploit: "sec", malware: "sre", phishing: "human", ddos: "live" };
  var DEG = Math.PI / 180;

  function parseCssColor(raw) {
    var s = String(raw || "#0f766e").trim();
    if (s[0] === "#") {
      var h = s.length === 4 ? s[1]+s[1]+s[2]+s[2]+s[3]+s[3] : s.slice(1, 7);
      return [parseInt(h.slice(0,2),16)/255, parseInt(h.slice(2,4),16)/255, parseInt(h.slice(4,6),16)/255];
    }
    var m = s.match(/[\d.]+/g);
    if (m && m.length >= 3) return [+m[0]/255, +m[1]/255, +m[2]/255];
    return [0.06, 0.46, 0.43];
  }

  function readThemePalette() {
    var cs = getComputedStyle(document.documentElement);
    var isDark = document.documentElement.getAttribute("data-theme") === "dark";
    return {
      isDark: isDark,
      bg: isDark ? [0.043, 0.067, 0.098] : [0.965, 0.973, 0.984],
      bgCss: isDark ? "#0b1119" : "#f6f8fb",
      grid: isDark ? [0.22, 0.30, 0.40, 0.24] : [0.58, 0.65, 0.74, 0.28],
      landInner: isDark ? [0.28, 0.39, 0.52, 0.84] : [0.60, 0.68, 0.77, 0.84],
      landCoast: isDark ? [0.46, 0.60, 0.75, 0.96] : [0.36, 0.45, 0.56, 0.96],
      cat: {
        exploit: parseCssColor(cs.getPropertyValue("--sig-sec")),
        malware: parseCssColor(cs.getPropertyValue("--sig-sre")),
        phishing: parseCssColor(cs.getPropertyValue("--sig-human")),
        ddos: parseCssColor(cs.getPropertyValue("--sig-live"))
      },
      cssCat: {
        exploit: cs.getPropertyValue("--sig-sec").trim() || "#a63446",
        malware: cs.getPropertyValue("--sig-sre").trim() || "#a35208",
        phishing: cs.getPropertyValue("--sig-human").trim() || "#4a2574",
        ddos: cs.getPropertyValue("--sig-live").trim() || "#0f766e"
      },
      text: cs.getPropertyValue("--cs-text").trim() || (isDark ? "#f1f3f5" : "#111827")
    };
  }

  function isConsoleLiveMode() {
    if (window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function") {
      return Boolean(window.fdaiV4Live.isLiveMode());
    }
    var sp = new URLSearchParams(location.search || "");
    return sp.get("mode") !== "sample";
  }

  function formatUtcTime(d) {
    return d.toISOString().slice(11, 19);
  }

  function createWebGLRenderer(glCanvas) {
    var gl = null;
    try {
      gl = glCanvas.getContext("webgl2", { antialias: true, alpha: true, preserveDrawingBuffer: true, powerPreference: "high-performance" });
    } catch (_e) {
      gl = null;
    }
    if (!gl) return null;

    function compile(type, src) {
      var sh = gl.createShader(type);
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
        gl.deleteShader(sh);
        return null;
      }
      return sh;
    }
    function link(vsSrc, fsSrc) {
      var vs = compile(gl.VERTEX_SHADER, vsSrc);
      var fs = compile(gl.FRAGMENT_SHADER, fsSrc);
      if (!vs || !fs) return null;
      var p = gl.createProgram();
      gl.attachShader(p, vs);
      gl.attachShader(p, fs);
      gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return null;
      return p;
    }

    var projChunk = [
      "uniform float uMorph;",
      "uniform float uZoom;",
      "uniform vec2 uPan;",
      "uniform vec2 uRot;",
      "uniform float uAspect;",
      "vec3 projectLonLat(vec2 ll, float alt) {",
      "  float fx = (ll.x / 180.0) * 0.93 * uZoom + uPan.x;",
      "  float fy = ((ll.y - 10.0) / 72.0) * 0.88 * uZoom + uPan.y + alt * 0.26 * uZoom;",
      "  float phi = radians(ll.y);",
      "  float lam = radians(ll.x + uRot.x);",
      "  float r = 1.0 + alt * 0.28;",
      "  float gx = r * cos(phi) * sin(lam);",
      "  float gy = r * sin(phi);",
      "  float gz = r * cos(phi) * cos(lam);",
      "  float t = radians(uRot.y);",
      "  float ct = cos(t), st = sin(t);",
      "  float ry = gy * ct - gz * st;",
      "  float rz = gy * st + gz * ct;",
      "  float sc = 0.78 * uZoom;",
      "  float nx = mix(fx, (gx * sc) / max(uAspect, 0.1), uMorph);",
      "  float ny = mix(fy, ry * sc, uMorph);",
      "  float depth = mix(1.0, rz, uMorph);",
      "  return vec3(nx, ny, depth);",
      "}"
    ].join("\n");

    var gridProg = link(
      "#version 300 es\nin vec2 aLonLat;\n" + projChunk + "\nout float vDepth;\nvoid main(){ vec3 p=projectLonLat(aLonLat,0.0); vDepth=p.z; gl_Position=vec4(p.xy,0.0,1.0); }",
      "#version 300 es\nprecision mediump float;\nuniform vec4 uColor;\nin float vDepth;\nout vec4 outColor;\nvoid main(){ float b=smoothstep(-0.25,0.15,vDepth); outColor=vec4(uColor.rgb,uColor.a*mix(0.18,1.0,b)); }"
    );
    var dotProg = link(
      "#version 300 es\nin vec3 aDot;\nuniform float uDpr;\n" + projChunk + "\nout float vCoastal;\nout float vDepth;\nvoid main(){ vec3 p=projectLonLat(aDot.xy,0.0); vCoastal=aDot.z; vDepth=p.z; gl_Position=vec4(p.xy,0.0,1.0); gl_PointSize=mix(2.2,3.2,aDot.z)*uDpr*clamp(uZoom,0.85,2.0)*mix(0.75,1.0,smoothstep(-0.2,0.4,p.z)); }",
      "#version 300 es\nprecision mediump float;\nuniform vec4 uInnerColor;\nuniform vec4 uCoastColor;\nin float vCoastal;\nin float vDepth;\nout vec4 outColor;\nvoid main(){ vec2 c=gl_PointCoord-0.5; float d=length(c); if(d>0.5) discard; float aa=1.0-smoothstep(0.32,0.5,d); vec4 col=mix(uInnerColor,uCoastColor,vCoastal); float b=mix(0.14,1.0,smoothstep(-0.18,0.16,vDepth)); outColor=vec4(col.rgb,col.a*aa*b); }"
    );
    var ribbonProg = link(
      "#version 300 es\nin vec2 aPos;\nin vec4 aColor;\nin float aSide;\nout vec4 vColor;\nout float vSide;\nvoid main(){ vColor=aColor; vSide=aSide; gl_Position=vec4(aPos,0.0,1.0); }",
      "#version 300 es\nprecision mediump float;\nin vec4 vColor;\nin float vSide;\nout vec4 outColor;\nvoid main(){ float dist=abs(vSide); float core=1.0-smoothstep(0.0,0.42,dist); float glow=1.0-smoothstep(0.25,1.0,dist); outColor=vec4(vColor.rgb,vColor.a*(core*0.85+glow*0.48)); }"
    );
    var spriteProg = link(
      "#version 300 es\nin vec2 aPos;\nin float aSize;\nin vec4 aColor;\nin float aKind;\nuniform float uDpr;\nout vec4 vColor;\nout float vKind;\nvoid main(){ vColor=aColor; vKind=aKind; gl_Position=vec4(aPos,0.0,1.0); gl_PointSize=aSize*uDpr; }",
      "#version 300 es\nprecision mediump float;\nin vec4 vColor;\nin float vKind;\nout vec4 outColor;\nvoid main(){ vec2 p=gl_PointCoord-0.5; float d=length(p)*2.0; if(d>1.0) discard; float a=0.0; if(vKind<0.5){ a=(1.0-smoothstep(0.0,0.38,d))*0.95+(1.0-smoothstep(0.15,1.0,d))*0.45; } else if(vKind<1.5){ a=(1.0-smoothstep(0.0,0.14,abs(d-0.80)))+(1.0-smoothstep(0.0,0.16,abs(d-0.44)))*0.42; } else { a=(1.0-smoothstep(0.0,0.34,d))*0.95+(1.0-smoothstep(0.0,0.12,abs(d-0.72)))*0.65; } outColor=vec4(vColor.rgb,vColor.a*clamp(a,0.0,1.0)); }"
    );

    if (!gridProg || !dotProg || !ribbonProg || !spriteProg) return null;

    var gridBuf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, gridBuf);
    gl.bufferData(gl.ARRAY_BUFFER, GRATICULE_VERTS, gl.STATIC_DRAW);

    var dotBuf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, dotBuf);
    gl.bufferData(gl.ARRAY_BUFFER, WORLD_DOTS, gl.STATIC_DRAW);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

    return {
      gl: gl,
      programs: { grid: gridProg, dots: dotProg, ribbon: ribbonProg, sprite: spriteProg },
      buffers: { grid: gridBuf, dots: dotBuf, ribbon: gl.createBuffer(), sprite: gl.createBuffer() }
    };
  }

