// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust PostgreSQL v3 Wire Protocol + TLS + SCRAM-SHA-256 (RFC 5802) + pgvector Adapter.
pub mod effect_observation_pg;
mod connection_limit;
mod host_lookup;
pub mod impact_graph_pg;
pub mod ontology_catalog_pg;
pub mod retention_pg;
pub mod temporal_causal_pg;
use base64::Engine as _;
use fdai_ports::TransactionalOutboxPort;
use ring::{digest, hmac, pbkdf2, rand::SecureRandom as _};
use rustls::pki_types::ServerName;
use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Mutex as TokioMutex;
use tokio_rustls::TlsConnector;

const PG_IO_TIMEOUT: Duration = Duration::from_secs(15);
const PG_POOL_MAX_IDLE_PER_DSN: usize = 10;
const PG_POOL_MAX_DSN_KEYS: usize = 32;
const PG_POOL_IDLE_TTL: Duration = Duration::from_secs(60);
const PG_POOL_PING_AFTER: Duration = Duration::from_secs(15);
const PG_READ_BUF_CAPACITY: usize = 16 * 1024;
const PG_MAX_FRAME_BYTES: i32 = 16 * 1024 * 1024;
const MAX_QUERY_ROWS: usize = 250_000;
const MAX_QUERY_COLUMNS: usize = 4_096;
const MAX_ERROR_DRAIN_FRAMES: usize = 64;

// Keep the deployed lock key: every writer checks the open pair after acquiring it.
pub const BEGIN_FINDING_WRITE_SQL: &str =
    "BEGIN ISOLATION LEVEL READ COMMITTED; SET LOCAL lock_timeout = '5s'; \
     SELECT pg_advisory_xact_lock(hashtext('fdai:forseti:finding-reconcile')::bigint);";

struct PooledPgConn {
    client: PgWireClient,
    returned_at: Instant,
}

fn pg_idle_pool() -> &'static TokioMutex<HashMap<String, Vec<PooledPgConn>>> {
    static POOL: OnceLock<TokioMutex<HashMap<String, Vec<PooledPgConn>>>> = OnceLock::new();
    POOL.get_or_init(|| TokioMutex::new(HashMap::new()))
}

fn pg_pool_key(cfg: &PgConnectionConfig) -> String {
    format!(
        "{}:{}:{}:{}:{:?}:{}:{}",
        cfg.host,
        cfg.port,
        cfg.user,
        cfg.database,
        cfg.ssl_mode,
        cfg.ssl_root_cert.as_deref().unwrap_or(""),
        cfg.options.as_deref().unwrap_or("")
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PgSslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl PgSslMode {
    fn requires_tls(&self) -> bool {
        matches!(self, Self::Require | Self::VerifyCa | Self::VerifyFull)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PgConnectionConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
    pub ssl_mode: PgSslMode,
    pub ssl_root_cert: Option<String>,
    pub options: Option<String>,
}

impl std::fmt::Debug for PgConnectionConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgConnectionConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("password", &"[REDACTED]")
            .field("database", &self.database)
            .field("ssl_mode", &self.ssl_mode)
            .field("ssl_root_cert", &self.ssl_root_cert)
            .field("options", &self.options)
            .finish()
    }
}

fn decode_percent_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn pg_quote_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\0' {
            continue;
        }
        if ch == '\'' {
            out.push('\'');
        }
        out.push(ch);
    }
    out.push('\'');
    out
}

impl PgConnectionConfig {
    pub fn from_dsn(dsn: &str) -> Result<Self, String> {
        let trimmed = dsn.trim();
        let stripped = if let Some((scheme, rest)) = trimmed.split_once("://") {
            let base = scheme.split('+').next().unwrap_or("");
            if base == "postgresql" || base == "postgres" {
                rest
            } else {
                return Err(String::from(
                    "DSN must start with postgres:// or postgresql://",
                ));
            }
        } else {
            return Err(String::from(
                "DSN must start with postgres:// or postgresql://",
            ));
        };
        let (main_part, query_part) = stripped.split_once('?').unwrap_or((stripped, ""));
        let (auth_part, host_db) = main_part
            .rsplit_once('@')
            .unwrap_or(("postgres", main_part));
        let (user_raw, password_raw) = auth_part.split_once(':').unwrap_or((auth_part, ""));
        let (host_port, db) = host_db.split_once('/').unwrap_or((host_db, "postgres"));
        let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
            let (h, after) = rest
                .split_once(']')
                .ok_or_else(|| String::from("unclosed IPv6 bracket in postgres DSN"))?;
            let p = match after.strip_prefix(':') {
                Some(ps) => ps
                    .parse::<u16>()
                    .map_err(|_| String::from("invalid postgres port"))?,
                None => 5432,
            };
            (h.to_string(), p)
        } else if let Some((h, p)) = host_port.rsplit_once(':') {
            (
                h.to_string(),
                p.parse::<u16>()
                    .map_err(|_| String::from("invalid postgres port"))?,
            )
        } else {
            (host_port.to_string(), 5432)
        };
        if host.is_empty() {
            return Err(String::from("postgres DSN host must not be empty"));
        }
        let mut ssl_mode = PgSslMode::Prefer;
        let mut ssl_root_cert: Option<String> = None;
        let mut options: Option<String> = None;
        for kv in query_part.split('&') {
            if let Some(v) = kv.strip_prefix("sslmode=") {
                ssl_mode = match v.trim().to_ascii_lowercase().as_str() {
                    "disable" => PgSslMode::Disable,
                    "require" => PgSslMode::Require,
                    "verify-ca" => PgSslMode::VerifyCa,
                    "verify-full" => PgSslMode::VerifyFull,
                    "" | "allow" | "prefer" => PgSslMode::Prefer,
                    // A misspelled mode must not quietly drop to an unverified connection.
                    other => return Err(format!("unsupported postgres sslmode '{other}'")),
                };
            } else if let Some(v) = kv.strip_prefix("sslrootcert=") {
                let decoded = decode_percent_component(v).trim().to_string();
                if !decoded.is_empty() {
                    ssl_root_cert = Some(decoded);
                }
            } else if let Some(v) = kv.strip_prefix("options=") {
                let decoded = decode_percent_component(&v.replace('+', " "))
                    .trim()
                    .to_string();
                if !decoded.is_empty() {
                    options = Some(decoded);
                }
            }
        }
        if ssl_root_cert.is_none() {
            if let Ok(env_cert) = std::env::var("FDAI_PG_SSLROOTCERT") {
                let trimmed = env_cert.trim().to_string();
                if !trimmed.is_empty() {
                    ssl_root_cert = Some(trimmed);
                }
            }
        }
        Ok(Self {
            host,
            port,
            user: decode_percent_component(user_raw),
            password: decode_percent_component(password_raw),
            database: decode_percent_component(db),
            ssl_mode,
            ssl_root_cert,
            options,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PgQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub command_tag: String,
}

enum PgStream {
    Plain(BufReader<TcpStream>),
    Tls(Box<BufReader<tokio_rustls::client::TlsStream<TcpStream>>>),
}

/// Sends the whole message. A TLS stream keeps the end of a large message in its own buffer until it
/// is flushed, and the server then waits for the rest while the client waits for the answer.
async fn send_all<W: AsyncWrite + Unpin>(writer: &mut W, buf: &[u8]) -> Result<(), String> {
    writer.write_all(buf).await.map_err(|e| e.to_string())?;
    writer.flush().await.map_err(|e| e.to_string())
}

impl PgStream {
    fn plain(tcp: TcpStream) -> Self {
        let _ = tcp.set_nodelay(true);
        Self::Plain(BufReader::with_capacity(PG_READ_BUF_CAPACITY, tcp))
    }
    fn tls(tls: tokio_rustls::client::TlsStream<TcpStream>) -> Self {
        Self::Tls(Box::new(BufReader::with_capacity(
            PG_READ_BUF_CAPACITY,
            tls,
        )))
    }
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), String> {
        tokio::time::timeout(PG_IO_TIMEOUT, async {
            match self {
                Self::Plain(s) => send_all(s.get_mut(), buf).await,
                Self::Tls(s) => send_all(s.get_mut(), buf).await,
            }
        })
        .await
        .map_err(|_| String::from("postgres write timeout"))?
    }
    async fn read_exact_unbounded(&mut self, buf: &mut [u8]) -> Result<(), String> {
        match self {
            Self::Plain(s) => s
                .read_exact(buf)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Self::Tls(s) => s
                .read_exact(buf)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
        }
    }
}

pub struct PgWireClient {
    stream: PgStream,
    tx_status: u8,
    /// Place among the connections that this process may open. Dropping the client frees it.
    _place: connection_limit::Place,
}

fn parse_pem_certificates_from_bytes(
    pem: &[u8],
) -> Result<Vec<rustls::pki_types::CertificateDer<'static>>, String> {
    let text = std::str::from_utf8(pem)
        .map_err(|_| String::from("FDAI_PG_SSLROOTCERT / sslrootcert file is not valid UTF-8 PEM"))?;
    let mut certs = Vec::new();
    let mut in_cert = false;
    let mut b64_buf = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "-----BEGIN CERTIFICATE-----" {
            in_cert = true;
            b64_buf.clear();
            continue;
        }
        if trimmed == "-----END CERTIFICATE-----" && in_cert {
            in_cert = false;
            let der = base64::engine::general_purpose::STANDARD
                .decode(&b64_buf)
                .map_err(|e| format!("invalid base64 in PEM root certificate: {e}"))?;
            certs.push(rustls::pki_types::CertificateDer::from(der));
            b64_buf.clear();
            continue;
        }
        if in_cert {
            b64_buf.push_str(trimmed);
        }
    }
    if certs.is_empty() {
        return Err(String::from(
            "no PEM CERTIFICATE blocks found",
        ));
    }
    Ok(certs)
}

/// Client TLS settings that trust the certificates in `ca_pem`, and the public roots when asked to.
pub fn tls_client_config(
    ca_pem: Option<&[u8]>,
    trust_public_roots: bool,
) -> Result<rustls::ClientConfig, String> {
    let mut roots = rustls::RootCertStore::empty();
    if trust_public_roots {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    if let Some(pem) = ca_pem {
        let (added, _) = roots.add_parsable_certificates(parse_pem_certificates_from_bytes(pem)?);
        if added == 0 {
            return Err(String::from("no valid X.509 CA certificate"));
        }
    }
    Ok(rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

fn build_tls_connector_for(ssl_root_cert: Option<&str>) -> Result<TlsConnector, String> {
    let Some(cert_path) = ssl_root_cert.map(str::trim).filter(|s| !s.is_empty()) else {
        static DEFAULT_CONNECTOR: OnceLock<TlsConnector> = OnceLock::new();
        return Ok(DEFAULT_CONNECTOR
            .get_or_init(|| {
                let mut roots = rustls::RootCertStore::empty();
                roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
                let cfg = rustls::ClientConfig::builder()
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                TlsConnector::from(Arc::new(cfg))
            })
            .clone());
    };
    let pem_bytes = std::fs::read(cert_path)
        .map_err(|e| format!("failed to read postgres sslrootcert '{cert_path}': {e}"))?;
    let cfg = tls_client_config(Some(&pem_bytes), true)
        .map_err(|e| format!("postgres sslrootcert '{cert_path}': {e}"))?;
    Ok(TlsConnector::from(Arc::new(cfg)))
}

/// Error fields arrive separated by NUL characters, which PostgreSQL itself refuses to store as text
/// or JSON. Every field keeps its letter, so `C23505` still names the error code.
fn readable_error(body: &[u8]) -> String {
    String::from_utf8_lossy(body)
        .split('\0')
        .filter(|field| !field.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn merge_startup_options(extra_options: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let extra = extra_options.map(str::trim).unwrap_or("");
    if !extra.contains("statement_timeout") {
        parts.push(String::from("-c statement_timeout=8000"));
    }
    if !extra.contains("lock_timeout") {
        parts.push(String::from("-c lock_timeout=3000"));
    }
    if !extra.is_empty() {
        parts.push(extra.to_string());
    }
    parts.join(" ")
}

fn encode_startup_message(user: &str, database: &str, extra_options: Option<&str>) -> Vec<u8> {
    let merged_options = merge_startup_options(extra_options);
    let mut body = Vec::new();
    body.extend_from_slice(&196_608_i32.to_be_bytes());
    for (k, v) in [
        ("user", user),
        ("database", database),
        ("application_name", "fdai-rust"),
        ("options", merged_options.as_str()),
    ] {
        body.extend_from_slice(k.as_bytes());
        body.push(0);
        body.extend_from_slice(v.as_bytes());
        body.push(0);
    }
    body.push(0);
    let total_len = (body.len() + 4) as i32;
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.extend_from_slice(&total_len.to_be_bytes());
    frame.extend_from_slice(&body);
    frame
}

fn encode_typed_msg(tag: u8, payload: &[u8]) -> Vec<u8> {
    let total_len = (payload.len() + 4) as i32;
    let mut out = Vec::with_capacity(payload.len() + 5);
    out.push(tag);
    out.extend_from_slice(&total_len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn scram_sha256_client_final(
    password: &str,
    client_nonce: &str,
    client_first_bare: &str,
    server_first: &str,
) -> Result<(String, Vec<u8>), String> {
    let mut r_nonce = "";
    let mut salt_b64 = "";
    let mut iters: u32 = 0;
    for part in server_first.split(',') {
        if let Some(v) = part.strip_prefix("r=") {
            r_nonce = v;
        } else if let Some(v) = part.strip_prefix("s=") {
            salt_b64 = v;
        } else if let Some(v) = part.strip_prefix("i=") {
            iters = v
                .parse::<u32>()
                .map_err(|_| String::from("invalid scram iterations"))?;
        }
    }
    if client_nonce.is_empty()
        || !r_nonce.starts_with(client_nonce)
        || r_nonce.len() <= client_nonce.len()
    {
        return Err(String::from(
            "SCRAM server nonce does not extend client_nonce (RFC 5802 §5.1)",
        ));
    }
    if !(4_096..=600_000).contains(&iters) {
        return Err(format!(
            "SCRAM PBKDF2 iterations {iters} outside safe 4096..=600000 range"
        ));
    }
    let Some(nz_iters) = NonZeroU32::new(iters) else {
        return Err(String::from("scram iterations must be > 0"));
    };
    let salt = base64::engine::general_purpose::STANDARD
        .decode(salt_b64)
        .map_err(|e| format!("invalid scram salt: {e}"))?;
    let mut salted_pw = [0_u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        nz_iters,
        &salt,
        password.as_bytes(),
        &mut salted_pw,
    );
    let client_key = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &salted_pw),
        b"Client Key",
    );
    let stored_key = digest::digest(&digest::SHA256, client_key.as_ref());
    let server_key = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &salted_pw),
        b"Server Key",
    );
    let client_final_without_proof = format!("c=biws,r={r_nonce}");
    let auth_msg = format!("{client_first_bare},{server_first},{client_final_without_proof}");
    let client_sig = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, stored_key.as_ref()),
        auth_msg.as_bytes(),
    );
    let server_sig = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, server_key.as_ref()),
        auth_msg.as_bytes(),
    );
    let mut proof = [0_u8; 32];
    for (i, slot) in proof.iter_mut().enumerate() {
        *slot = client_key.as_ref()[i] ^ client_sig.as_ref()[i];
    }
    Ok((
        format!(
            "{client_final_without_proof},p={}",
            base64::engine::general_purpose::STANDARD.encode(proof)
        ),
        server_sig.as_ref().to_vec(),
    ))
}

impl PgWireClient {
    pub async fn connect(cfg: &PgConnectionConfig) -> Result<Self, String> {
        let addr = if cfg.host.contains(':') {
            format!("[{}]:{}", cfg.host, cfg.port)
        } else {
            format!("{}:{}", cfg.host, cfg.port)
        };
        let place = connection_limit::take(cfg).await?;
        let started = Instant::now();
        let resolved = tokio::time::timeout(PG_IO_TIMEOUT, host_lookup::lookup(&cfg.host, cfg.port))
            .await
            .map_err(|_| format!("postgres name lookup timeout ({addr})"))?
            .map_err(|e| format!("postgres tcp connect failed ({addr}): {e}"))?;
        let lookup_took = started.elapsed();
        let mut tcp = tokio::time::timeout(PG_IO_TIMEOUT, TcpStream::connect(resolved.as_slice()))
            .await
            .map_err(|_| format!("postgres tcp connect timeout ({addr})"))?
            .map_err(|e| format!("postgres tcp connect failed ({addr}): {e}"))?;
        let tcp_took = started.elapsed().saturating_sub(lookup_took);
        let _ = tcp.set_nodelay(true);
        let mut stream = if cfg.ssl_mode != PgSslMode::Disable {
            let ssl_req: [u8; 8] = [0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f];
            tokio::time::timeout(PG_IO_TIMEOUT, tcp.write_all(&ssl_req))
                .await
                .map_err(|_| String::from("postgres ssl request timeout"))?
                .map_err(|e| e.to_string())?;
            let mut reply = [0_u8; 1];
            tokio::time::timeout(PG_IO_TIMEOUT, tcp.read_exact(&mut reply))
                .await
                .map_err(|_| String::from("postgres ssl reply timeout"))?
                .map_err(|e| e.to_string())?;
            if reply[0] == b'S' {
                let server_name = ServerName::try_from(cfg.host.clone())
                    .map_err(|_| String::from("invalid postgres TLS SNI host"))?;
                let connector = build_tls_connector_for(cfg.ssl_root_cert.as_deref())?;
                let tls = tokio::time::timeout(
                    PG_IO_TIMEOUT,
                    connector.connect(server_name, tcp),
                )
                .await
                .map_err(|_| String::from("postgres TLS handshake timeout"))?
                .map_err(|e| format!("postgres TLS handshake failed: {e}"))?;
                PgStream::tls(tls)
            } else if cfg.ssl_mode.requires_tls() {
                return Err(String::from("postgres server refused required SSL/TLS"));
            } else {
                PgStream::plain(tcp)
            }
        } else {
            PgStream::plain(tcp)
        };
        stream
            .write_all(&encode_startup_message(
                &cfg.user,
                &cfg.database,
                cfg.options.as_deref(),
            ))
            .await?;
        let mut client = Self {
            stream,
            tx_status: b'I',
            _place: place,
        };
        client.complete_handshake(cfg).await?;
        host_lookup::log_if_slow(started, lookup_took, tcp_took);
        Ok(client)
    }

    pub async fn terminate(mut self) -> Result<(), String> {
        self.stream.write_all(&encode_typed_msg(b'X', &[])).await
    }

    async fn read_frame(&mut self) -> Result<(u8, Vec<u8>), String> {
        let mut hdr = [0_u8; 5];
        self.stream.read_exact_unbounded(&mut hdr).await?;
        let tag = hdr[0];
        let len = i32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]);
        if !(4..=PG_MAX_FRAME_BYTES).contains(&len) {
            return Err(format!("invalid PGv3 frame length: {len}"));
        }
        let mut body = vec![0_u8; (len - 4) as usize];
        if !body.is_empty() {
            self.stream.read_exact_unbounded(&mut body).await?;
        }
        Ok((tag, body))
    }

    async fn read_frame_timed(&mut self) -> Result<(u8, Vec<u8>), String> {
        tokio::time::timeout(PG_IO_TIMEOUT, self.read_frame())
            .await
            .map_err(|_| String::from("postgres read timeout"))?
    }

    async fn complete_handshake(&mut self, cfg: &PgConnectionConfig) -> Result<(), String> {
        let mut client_nonce = String::new();
        let mut scram_client_first_bare = String::new();
        let mut expected_server_sig: Option<Vec<u8>> = None;
        loop {
            let (tag, body) = self.read_frame_timed().await?;
            match tag {
                b'R' => {
                    if body.len() < 4 {
                        return Err(String::from("truncated PGv3 auth frame"));
                    }
                    let code = i32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                    match code {
                        0 => {}
                        3 => {
                            let mut pw = cfg.password.as_bytes().to_vec();
                            pw.push(0);
                            self.stream.write_all(&encode_typed_msg(b'p', &pw)).await?;
                        }
                        10 => {
                            let mut nonce_raw = [0_u8; 18];
                            ring::rand::SystemRandom::new()
                                .fill(&mut nonce_raw)
                                .map_err(|_| String::from("CSPRNG failed for SCRAM nonce"))?;
                            client_nonce =
                                base64::engine::general_purpose::STANDARD.encode(nonce_raw);
                            scram_client_first_bare = format!("n=,r={client_nonce}");
                            let init_msg = format!("n,,{scram_client_first_bare}");
                            let mut p = Vec::new();
                            p.extend_from_slice(b"SCRAM-SHA-256\0");
                            p.extend_from_slice(&(init_msg.len() as i32).to_be_bytes());
                            p.extend_from_slice(init_msg.as_bytes());
                            self.stream.write_all(&encode_typed_msg(b'p', &p)).await?;
                        }
                        11 => {
                            let srv = String::from_utf8_lossy(&body[4..]).to_string();
                            let (final_msg, srv_sig) = scram_sha256_client_final(
                                &cfg.password,
                                &client_nonce,
                                &scram_client_first_bare,
                                &srv,
                            )?;
                            expected_server_sig = Some(srv_sig);
                            self.stream
                                .write_all(&encode_typed_msg(b'p', final_msg.as_bytes()))
                                .await?;
                        }
                        12 => {
                            let srv_final = String::from_utf8_lossy(&body[4..]);
                            let v_b64 = srv_final
                                .split(',')
                                .find_map(|p| p.strip_prefix("v="))
                                .ok_or_else(|| {
                                    String::from("SCRAM server final missing v= signature")
                                })?;
                            let got_sig = base64::engine::general_purpose::STANDARD
                                .decode(v_b64.trim())
                                .map_err(|_| {
                                    String::from("invalid SCRAM server signature base64")
                                })?;
                            let Some(ref exp_sig) = expected_server_sig else {
                                return Err(String::from(
                                    "unexpected SCRAM final before server-first",
                                ));
                            };
                            if !bool::from(subtle::ConstantTimeEq::ct_eq(
                                exp_sig.as_slice(),
                                got_sig.as_slice(),
                            )) {
                                return Err(String::from(
                                    "SCRAM server signature mismatch (possible MITM)",
                                ));
                            }
                        }
                        other => return Err(format!("unsupported PGv3 auth code: {other}")),
                    }
                }
                b'S' | b'K' | b'N' => {}
                b'Z' => return Ok(()),
                b'E' => {
                    return Err(format!(
                        "postgres auth error: {}",
                        String::from_utf8_lossy(&body)
                    ))
                }
                _ => {}
            }
        }
    }

    pub async fn simple_query(&mut self, sql: &str) -> Result<PgQueryResult, String> {
        self.simple_query_within(sql, PG_IO_TIMEOUT).await
    }

    /// Like `simple_query`, for maintenance work that may take longer than a normal request. Raise the
    /// `statement_timeout` of the session as well, or the server still ends the statement.
    pub async fn simple_query_within(
        &mut self,
        sql: &str,
        limit: Duration,
    ) -> Result<PgQueryResult, String> {
        let mut payload = sql.as_bytes().to_vec();
        payload.push(0);
        self.stream
            .write_all(&encode_typed_msg(b'Q', &payload))
            .await?;
        tokio::time::timeout(limit, self.read_simple_query_response())
            .await
            .map_err(|_| String::from("postgres read timeout"))?
    }

    async fn read_simple_query_response(&mut self) -> Result<PgQueryResult, String> {
        let mut res = PgQueryResult::default();
        loop {
            let (tag, body) = self.read_frame().await?;
            match tag {
                b'T' if body.len() >= 2 => {
                    let ncols_i16 = i16::from_be_bytes([body[0], body[1]]);
                    let Ok(ncols) = usize::try_from(ncols_i16) else {
                        self.tx_status = b'E';
                        return Err(format!("invalid negative PGv3 column count: {ncols_i16}"));
                    };
                    if ncols > MAX_QUERY_COLUMNS {
                        self.tx_status = b'E';
                        return Err(format!(
                            "postgres column count exceeded limit: {ncols} > {MAX_QUERY_COLUMNS}"
                        ));
                    }
                    let mut pos = 2_usize;
                    for _ in 0..ncols {
                        if let Some(nul) = body[pos..].iter().position(|&b| b == 0) {
                            res.columns
                                .push(String::from_utf8_lossy(&body[pos..pos + nul]).to_string());
                            pos = (pos + nul + 1 + 18).min(body.len());
                        }
                    }
                }
                b'D' if body.len() >= 2 => {
                    if res.rows.len() >= MAX_QUERY_ROWS {
                        self.tx_status = b'E';
                        return Err(format!(
                            "postgres query row limit exceeded (>{MAX_QUERY_ROWS})"
                        ));
                    }
                    let ncols_i16 = i16::from_be_bytes([body[0], body[1]]);
                    let Ok(ncols) = usize::try_from(ncols_i16) else {
                        self.tx_status = b'E';
                        return Err(format!("invalid negative PGv3 data column count: {ncols_i16}"));
                    };
                    if ncols > MAX_QUERY_COLUMNS {
                        self.tx_status = b'E';
                        return Err(format!(
                            "postgres data column count exceeded limit: {ncols} > {MAX_QUERY_COLUMNS}"
                        ));
                    }
                    let mut pos = 2_usize;
                    let mut row = Vec::with_capacity(ncols);
                    for _ in 0..ncols {
                        if pos + 4 > body.len() {
                            break;
                        }
                        let flen = i32::from_be_bytes([
                            body[pos],
                            body[pos + 1],
                            body[pos + 2],
                            body[pos + 3],
                        ]);
                        pos += 4;
                        if flen < 0 {
                            row.push(None);
                        } else {
                            let end = (pos + flen as usize).min(body.len());
                            row.push(Some(String::from_utf8_lossy(&body[pos..end]).to_string()));
                            pos = end;
                        }
                    }
                    res.rows.push(row);
                }
                b'C' => {
                    res.command_tag = String::from_utf8_lossy(&body)
                        .trim_end_matches('\0')
                        .to_string()
                }
                b'Z' => {
                    self.tx_status = body.first().copied().unwrap_or(b'E');
                    return Ok(res);
                }
                b'E' => {
                    // Drain up to MAX_ERROR_DRAIN_FRAMES until ReadyForQuery so connection state is known.
                    let err_msg = format!("postgres query error: {}", readable_error(&body));
                    self.tx_status = b'E';
                    let mut drained = 0_usize;
                    while drained < MAX_ERROR_DRAIN_FRAMES {
                        drained += 1;
                        match self.read_frame().await {
                            Ok((b'Z', b2)) => {
                                self.tx_status = b2.first().copied().unwrap_or(b'E');
                                break;
                            }
                            Ok(_) => {}
                            Err(_) => break,
                        }
                    }
                    return Err(err_msg);
                }
                _ => {}
            }
        }
    }

    async fn pop_pooled_with_age(key: &str) -> Option<(Self, Duration)> {
        let mut guard = pg_idle_pool().lock().await;
        let found = if let Some(list) = guard.get_mut(key) {
            let mut hit = None;
            while let Some(entry) = list.pop() {
                let age = entry.returned_at.elapsed();
                if age < PG_POOL_IDLE_TTL {
                    hit = Some((entry.client, age));
                    break;
                }
            }
            hit
        } else {
            None
        };
        if guard.get(key).is_some_and(Vec::is_empty) {
            guard.remove(key);
        }
        found
    }

    async fn pop_pooled(key: &str) -> Option<Self> {
        Self::pop_pooled_with_age(key).await.map(|(c, _)| c)
    }

    /// Checks out a warm idle connection from the process-wide pool, validating older
    /// sockets with a lightweight `SELECT 1` before returning, or opens a fresh connection.
    pub async fn checkout_pooled(cfg: &PgConnectionConfig) -> Result<Self, String> {
        let key = pg_pool_key(cfg);
        while let Some((mut pooled, age)) = Self::pop_pooled_with_age(&key).await {
            if age < PG_POOL_PING_AFTER {
                return Ok(pooled);
            }
            if pooled.simple_query("SELECT 1").await.is_ok() && pooled.tx_status == b'I' {
                return Ok(pooled);
            }
            let _ = pooled.terminate().await;
        }
        Self::connect(cfg).await
    }

    /// Returns a clean idle connection to the process-wide pool for reuse instead of
    /// tearing down the TCP+SCRAM session.
    pub async fn checkin_pooled(cfg: &PgConnectionConfig, client: Self) {
        Self::return_pooled(pg_pool_key(cfg), client).await;
    }

    /// Closes the idle connections of one database, for example before it is dropped.
    pub async fn close_pooled(cfg: &PgConnectionConfig) {
        let idle = pg_idle_pool().lock().await.remove(&pg_pool_key(cfg));
        for entry in idle.into_iter().flatten() {
            let _ = entry.client.terminate().await;
        }
    }

    /// Closes the longest idle connection to the same database, so that its place becomes free.
    async fn close_one_idle(cfg: &PgConnectionConfig) -> bool {
        let same_database = connection_limit::key(cfg);
        let entry = {
            let mut guard = pg_idle_pool().lock().await;
            let oldest = guard
                .iter()
                .filter(|(_, list)| list.first().is_some_and(|e| e.client._place.key() == same_database))
                .min_by_key(|(_, list)| list[0].returned_at)
                .map(|(key, _)| key.clone());
            oldest.and_then(|key| guard.get_mut(&key).map(|list| list.remove(0)))
        };
        let Some(entry) = entry else { return false };
        let _ = entry.client.terminate().await;
        true
    }

    async fn return_pooled(key: String, client: Self) {
        if client.tx_status != b'I' {
            let _ = client.terminate().await;
            return;
        }
        let mut guard = pg_idle_pool().lock().await;
        if !guard.contains_key(&key) && guard.len() >= PG_POOL_MAX_DSN_KEYS {
            for list in guard.values_mut() {
                list.retain(|e| e.returned_at.elapsed() < PG_POOL_IDLE_TTL);
            }
            guard.retain(|_, list| !list.is_empty());
            if guard.len() >= PG_POOL_MAX_DSN_KEYS {
                drop(guard);
                let _ = client.terminate().await;
                return;
            }
        }
        let list = guard.entry(key).or_default();
        list.retain(|e| e.returned_at.elapsed() < PG_POOL_IDLE_TTL);
        if list.len() < PG_POOL_MAX_IDLE_PER_DSN {
            list.push(PooledPgConn {
                client,
                returned_at: Instant::now(),
            });
        } else {
            drop(guard);
            let _ = client.terminate().await;
        }
    }

    fn is_non_retryable_limit_or_protocol_error(err: &str) -> bool {
        err.starts_with("postgres query row limit exceeded")
            || err.starts_with("postgres column count exceeded")
            || err.starts_with("postgres data column count exceeded")
            || err.starts_with("invalid negative PGv3")
            || err.starts_with("invalid PGv3 frame length")
    }

    pub async fn query_once(cfg: &PgConnectionConfig, sql: &str) -> Result<PgQueryResult, String> {
        let key = pg_pool_key(cfg);
        if let Some(mut pooled) = Self::pop_pooled(&key).await {
            match pooled.simple_query(sql).await {
                Ok(res) => {
                    Self::return_pooled(key, pooled).await;
                    return Ok(res);
                }
                Err(err) if err.starts_with("postgres query error:") => {
                    // SQL-level error (not transport error): return clean idle conn if still idle and propagate error.
                    Self::return_pooled(key, pooled).await;
                    return Err(err);
                }
                Err(err) if Self::is_non_retryable_limit_or_protocol_error(&err) => {
                    // Row/column cap or protocol violation desynchronizes the stream: drop conn and do NOT retry.
                    let _ = pooled.terminate().await;
                    return Err(err);
                }
                Err(err) if err == "postgres read timeout" => {
                    // The server received the statement and is still busy: a second one adds to its load.
                    return Err(err);
                }
                Err(_) => {
                    // Stale pooled TCP/TLS socket: fall through to fresh connect below.
                }
            }
        }
        let mut client = Self::connect(cfg).await?;
        match client.simple_query(sql).await {
            Ok(res) => {
                Self::return_pooled(key, client).await;
                Ok(res)
            }
            Err(err) => {
                if err.starts_with("postgres query error:") {
                    Self::return_pooled(key, client).await;
                }
                Err(err)
            }
        }
    }

    /// Executes a batch of read-only queries inside one `BEGIN TRANSACTION READ ONLY` block
    /// using the process-wide idle connection pool instead of opening a fresh TCP+SCRAM connection.
    pub async fn query_many_readonly_pooled(
        cfg: &PgConnectionConfig,
        sqls: &[&str],
    ) -> Result<Vec<PgQueryResult>, String> {
        if sqls.is_empty() {
            return Ok(Vec::new());
        }
        let key = pg_pool_key(cfg);
        if let Some(mut pooled) = Self::pop_pooled(&key).await {
            if pooled.simple_query("BEGIN TRANSACTION READ ONLY").await.is_ok() {
                let mut results = Vec::with_capacity(sqls.len());
                let mut failed: Option<String> = None;
                for sql in sqls {
                    match pooled.simple_query(sql).await {
                        Ok(r) => results.push(r),
                        Err(e) => {
                            failed = Some(e);
                            break;
                        }
                    }
                }
                if let Some(err) = failed {
                    let _ = pooled.simple_query("ROLLBACK").await;
                    if err.starts_with("postgres query error:") && pooled.tx_status == b'I' {
                        Self::return_pooled(key, pooled).await;
                    } else {
                        let _ = pooled.terminate().await;
                    }
                    return Err(err);
                }
                if pooled.simple_query("COMMIT").await.is_ok() {
                    Self::return_pooled(key, pooled).await;
                    return Ok(results);
                }
                let _ = pooled.terminate().await;
                return Ok(results);
            }
            let _ = pooled.terminate().await;
        }
        let mut client = Self::connect(cfg).await?;
        client.simple_query("BEGIN TRANSACTION READ ONLY").await?;
        let mut results = Vec::with_capacity(sqls.len());
        for sql in sqls {
            match client.simple_query(sql).await {
                Ok(r) => results.push(r),
                Err(e) => {
                    let _ = client.simple_query("ROLLBACK").await;
                    if e.starts_with("postgres query error:") && client.tx_status == b'I' {
                        Self::return_pooled(key, client).await;
                    } else {
                        let _ = client.terminate().await;
                    }
                    return Err(e);
                }
            }
        }
        if client.simple_query("COMMIT").await.is_ok() {
            Self::return_pooled(key, client).await;
        } else {
            let _ = client.terminate().await;
        }
        Ok(results)
    }
}

pub fn build_pgvector_cosine_query(
    table: &str,
    embedding: &[f32],
    limit: usize,
) -> Result<String, &'static str> {
    let safe_table: String = table
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if safe_table.is_empty() || safe_table != table || safe_table.len() > 63 {
        return Err("invalid pgvector table identifier");
    }
    if embedding.is_empty() || embedding.len() > 4096 || embedding.iter().any(|v| !v.is_finite()) {
        return Err("embedding vector must be non-empty, <= 4096 dims, and finite");
    }
    let vec_lit = embedding
        .iter()
        .map(|v| format!("{v:.6}"))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        "SELECT id, 1 - (embedding <=> '[{vec_lit}]'::vector) AS cosine_sim FROM {safe_table} ORDER BY embedding <=> '[{vec_lit}]'::vector LIMIT {}",
        limit.clamp(1, 500)
    ))
}

#[derive(Default)]
pub struct CasOutboxAdapter {
    seen_keys: BTreeSet<String>,
    pub fencing_token: u64,
    pub staged_count: usize,
}

impl CasOutboxAdapter {
    pub fn advance_fence(&mut self, next: u64) -> Result<u64, &'static str> {
        if next <= self.fencing_token {
            return Err("stale fencing token");
        }
        self.fencing_token = next;
        Ok(next)
    }
}

impl TransactionalOutboxPort for CasOutboxAdapter {
    fn stage_outbox_event(&mut self, k: &str, _t: &str, _p: &[u8]) -> Result<bool, &'static str> {
        if !self.seen_keys.insert(k.to_string()) {
            return Ok(false);
        }
        self.staged_count += 1;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn scram_and_pgvector_reject_invalid_inputs() {
        assert!(
            scram_sha256_client_final("pw", "cnonce", "n=,r=cnonce", "r=wrong,s=AAAA,i=4096")
                .is_err()
        );
        assert!(scram_sha256_client_final(
            "pw",
            "cnonce",
            "n=,r=cnonce",
            "r=cnoncesrv,s=AAAA,i=10"
        )
        .is_err());
        assert!(build_pgvector_cosine_query("bad;drop", &[0.1], 5).is_err());
        assert!(build_pgvector_cosine_query("docs", &[], 5).is_err());
        assert!(build_pgvector_cosine_query("docs", &[0.1, 0.2], 5).is_ok());
        assert!(
            PgConnectionConfig::from_dsn("postgres://u:p@[::1]:5432/db?sslmode=disable").is_ok()
        );
        let psy =
            PgConnectionConfig::from_dsn("postgresql+psycopg://u:s%40cret@127.0.0.1:5432/fdai");
        assert!(psy.is_ok());
        if let Ok(cfg) = psy {
            assert_eq!(cfg.password, "s@cret");
            assert!(!format!("{cfg:?}").contains("s@cret"));
            assert!(format!("{cfg:?}").contains("[REDACTED]"));
        }
        assert_eq!(pg_quote_literal("a'b\0c"), "'a''bc'");
        assert!(PgConnectionConfig::from_dsn("postgres://u:p@/db").is_err());
    }

    /// A writer that keeps what it gets until it is flushed, like a TLS stream with a large message.
    #[tokio::test]
    async fn a_message_is_sent_to_its_last_byte() -> Result<(), String> {
        let (client, mut server) = tokio::io::duplex(1024 * 1024);
        let mut writer = tokio::io::BufWriter::with_capacity(512 * 1024, client);
        let message = vec![7_u8; 200_000];
        send_all(&mut writer, &message).await?;
        let mut got = vec![0_u8; message.len()];
        tokio::time::timeout(std::time::Duration::from_secs(2), server.read_exact(&mut got))
            .await
            .map_err(|_| String::from("the end of the message was never sent"))?
            .map_err(|e| e.to_string())?;
        assert_eq!(got, message);
        Ok(())
    }

    #[tokio::test]
    async fn pg_wire_client_roundtrips_real_tcp_simple_query() -> Result<(), String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let srv = tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut hdr = [0_u8; 4];
                if s.read_exact(&mut hdr).await.is_err() {
                    return;
                }
                let len = i32::from_be_bytes(hdr) as usize;
                let mut body = vec![0_u8; len.saturating_sub(4)];
                let _ = s.read_exact(&mut body).await;
                let _ = s
                    .write_all(&encode_typed_msg(b'R', &0_i32.to_be_bytes()))
                    .await;
                let _ = s.write_all(&encode_typed_msg(b'Z', b"I")).await;
                let mut qtag = [0_u8; 5];
                if s.read_exact(&mut qtag).await.is_ok() && qtag[0] == b'Q' {
                    let qlen = i32::from_be_bytes([qtag[1], qtag[2], qtag[3], qtag[4]]) as usize;
                    let mut qbody = vec![0_u8; qlen.saturating_sub(4)];
                    let _ = s.read_exact(&mut qbody).await;
                    let mut row_desc = vec![0_u8, 1];
                    row_desc.extend_from_slice(b"ok\0");
                    row_desc.extend_from_slice(&[0_u8; 18]);
                    let _ = s.write_all(&encode_typed_msg(b'T', &row_desc)).await;
                    let mut data = vec![0_u8, 1];
                    data.extend_from_slice(&1_i32.to_be_bytes());
                    data.push(b'1');
                    let _ = s.write_all(&encode_typed_msg(b'D', &data)).await;
                    let _ = s.write_all(&encode_typed_msg(b'C', b"SELECT 1\0")).await;
                    let _ = s.write_all(&encode_typed_msg(b'Z', b"I")).await;
                }
            }
        });
        let cfg = PgConnectionConfig::from_dsn(&format!(
            "postgres://app:secret@127.0.0.1:{port}/fdai?sslmode=disable"
        ))?;
        let mut client = PgWireClient::connect(&cfg).await?;
        let res = client.simple_query("SELECT 1 AS ok").await?;
        assert_eq!(res.columns, vec![String::from("ok")]);
        assert_eq!(res.rows, vec![vec![Some(String::from("1"))]]);
        client.terminate().await?;
        let _ = srv.await;
        Ok(())
    }
}

#[cfg(test)]
mod startup_timeout_tests {
    use super::*;

    #[test]
    fn startup_message_includes_statement_and_lock_timeouts() {
        let msg = String::from_utf8_lossy(&encode_startup_message("fdai", "fdai", None)).into_owned();
        assert!(msg.contains("statement_timeout=8000"));
        assert!(msg.contains("lock_timeout=3000"));

        let merged = String::from_utf8_lossy(&encode_startup_message(
            "fdai",
            "fdai",
            Some("-c search_path=tenant_a,public"),
        ))
        .into_owned();
        assert!(merged.contains("statement_timeout=8000"));
        assert!(merged.contains("search_path=tenant_a,public"));
    }

    #[test]
    fn dsn_parses_verify_modes_sslrootcert_and_options() -> Result<(), String> {
        let cfg = PgConnectionConfig::from_dsn(
            "postgresql://u:p@pg.privatelink.postgres.database.azure.com:5432/fdai?sslmode=verify-full&sslrootcert=%2Fetc%2Fssl%2Fcorp-ca.pem&options=-c%20search_path%3Dfdai",
        )?;
        assert_eq!(cfg.ssl_mode, PgSslMode::VerifyFull);
        assert_eq!(cfg.ssl_root_cert.as_deref(), Some("/etc/ssl/corp-ca.pem"));
        assert_eq!(cfg.options.as_deref(), Some("-c search_path=fdai"));

        let cfg_ca = PgConnectionConfig::from_dsn(
            "postgres://u:p@10.0.1.5:5432/fdai?sslmode=verify-ca",
        )?;
        assert_eq!(cfg_ca.ssl_mode, PgSslMode::VerifyCa);
        assert!(cfg_ca.ssl_mode.requires_tls());

        // A misspelled mode is an error, not a silent downgrade.
        for dsn in ["verify_full", "required"] {
            assert!(PgConnectionConfig::from_dsn(&format!(
                "postgres://u:p@10.0.1.5:5432/fdai?sslmode={dsn}"
            ))
            .is_err());
        }
        let prefer = PgConnectionConfig::from_dsn("postgres://u:p@h:5432/fdai?sslmode=prefer")?;
        assert_eq!(prefer.ssl_mode, PgSslMode::Prefer);
        Ok(())
    }

    #[tokio::test]
    async fn checkout_and_checkin_pooled_reuses_single_tcp_connection() -> Result<(), String> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts_srv = Arc::clone(&accepts);
        let srv = tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                accepts_srv.fetch_add(1, Ordering::SeqCst);
                let mut hdr = [0_u8; 4];
                if s.read_exact(&mut hdr).await.is_err() {
                    return;
                }
                let len = i32::from_be_bytes(hdr) as usize;
                let mut body = vec![0_u8; len.saturating_sub(4)];
                let _ = s.read_exact(&mut body).await;
                let _ = s
                    .write_all(&encode_typed_msg(b'R', &0_i32.to_be_bytes()))
                    .await;
                let _ = s.write_all(&encode_typed_msg(b'Z', b"I")).await;
                for _ in 0..2 {
                    let mut qtag = [0_u8; 5];
                    if s.read_exact(&mut qtag).await.is_err() || qtag[0] != b'Q' {
                        break;
                    }
                    let qlen = i32::from_be_bytes([qtag[1], qtag[2], qtag[3], qtag[4]]) as usize;
                    let mut qbody = vec![0_u8; qlen.saturating_sub(4)];
                    let _ = s.read_exact(&mut qbody).await;
                    let mut row_desc = vec![0_u8, 1];
                    row_desc.extend_from_slice(b"ok\0");
                    row_desc.extend_from_slice(&[0_u8; 18]);
                    let _ = s.write_all(&encode_typed_msg(b'T', &row_desc)).await;
                    let mut data = vec![0_u8, 1];
                    data.extend_from_slice(&1_i32.to_be_bytes());
                    data.push(b'1');
                    let _ = s.write_all(&encode_typed_msg(b'D', &data)).await;
                    let _ = s.write_all(&encode_typed_msg(b'C', b"SELECT 1\0")).await;
                    let _ = s.write_all(&encode_typed_msg(b'Z', b"I")).await;
                }
            }
        });
        let cfg = PgConnectionConfig::from_dsn(&format!(
            "postgres://app:secret@127.0.0.1:{port}/fdai?sslmode=disable"
        ))?;
        let mut c1 = PgWireClient::checkout_pooled(&cfg).await?;
        let r1 = c1.simple_query("SELECT 1 AS ok").await?;
        assert_eq!(r1.rows, vec![vec![Some(String::from("1"))]]);
        PgWireClient::checkin_pooled(&cfg, c1).await;

        let mut c2 = PgWireClient::checkout_pooled(&cfg).await?;
        let r2 = c2.simple_query("SELECT 1 AS ok").await?;
        assert_eq!(r2.rows, vec![vec![Some(String::from("1"))]]);
        let _ = c2.terminate().await;
        let _ = srv.await;
        assert_eq!(
            accepts.load(Ordering::SeqCst),
            1,
            "second checkout must reuse the pooled TCP connection without a new handshake"
        );
        Ok(())
    }
}
