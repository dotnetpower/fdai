// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SASL/OAUTHBEARER sessions with negotiated API versions (Azure Event Hubs Kafka endpoint).
//!
//! The bearer token is only written to a TLS stream, never logged, and never part of an error.
//! API versions are negotiated: an unsupported version is an explicit error, not a guess.
use super::{
    parse_fetch_v4_response, push_kbytes, push_kstr, read_be_i16, read_be_i32, read_be_i64,
    read_kstr, KafkaBrokerConfig, KafkaFetchBatch, KafkaStream, KafkaWireClient,
};
use std::collections::BTreeMap;

const API_FETCH: i16 = 1;
const API_LIST_OFFSETS: i16 = 2;
const API_METADATA: i16 = 3;
const API_SASL_HANDSHAKE: i16 = 17;
const API_VERSIONS: i16 = 18;
const API_SASL_AUTHENTICATE: i16 = 36;
const MAX_ARRAY_ITEMS: i32 = 4_096;
const MAX_ERROR_TEXT: usize = 200;

/// `ListOffsets` sentinel: oldest retained offset.
pub const OFFSET_EARLIEST: i64 = -2;
/// `ListOffsets` sentinel: next offset to be written.
pub const OFFSET_LATEST: i64 = -1;
/// Fetch error raised when the requested offset is no longer retained.
pub const ERR_OFFSET_OUT_OF_RANGE: &str = "error_code=1";

type VersionRanges = BTreeMap<i16, (i16, i16)>;

/// An authenticated Kafka session.
pub struct KafkaOauthSession {
    client: KafkaWireClient,
    versions: VersionRanges,
}

fn array_len(resp: &[u8], pos: &mut usize) -> Result<i32, String> {
    let n = read_be_i32(resp, pos)?;
    if n > MAX_ARRAY_ITEMS {
        return Err(String::from("kafka array length exceeds bound"));
    }
    Ok(n.max(0))
}

fn parse_api_versions(resp: &[u8]) -> Result<VersionRanges, String> {
    let mut pos = 0;
    let err = read_be_i16(resp, &mut pos)?;
    if err != 0 {
        return Err(format!("kafka ApiVersions error_code={err}"));
    }
    let mut out = BTreeMap::new();
    for _ in 0..array_len(resp, &mut pos)? {
        let key = read_be_i16(resp, &mut pos)?;
        let min = read_be_i16(resp, &mut pos)?;
        let max = read_be_i16(resp, &mut pos)?;
        out.insert(key, (min, max));
    }
    Ok(out)
}

/// Newest version both sides implement; `ours` is ordered from preferred to least preferred.
fn negotiate(ranges: &VersionRanges, key: i16, ours: &[i16]) -> Result<i16, String> {
    let (min, max) = ranges
        .get(&key)
        .copied()
        .ok_or_else(|| format!("kafka broker does not support api_key={key}"))?;
    ours.iter().copied().find(|v| (min..=max).contains(v)).ok_or_else(|| {
        format!("kafka broker api_key={key} supports versions {min}..={max}, client needs {ours:?}")
    })
}

fn parse_sasl_authenticate(resp: &[u8]) -> Result<(), String> {
    let mut pos = 0;
    let err = read_be_i16(resp, &mut pos)?;
    if err != 0 {
        let text: String = read_kstr(resp, &mut pos)
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_ERROR_TEXT)
            .collect();
        return Err(format!("kafka SASL authentication rejected error_code={err}: {text}"));
    }
    Ok(())
}

fn parse_metadata_v1_partitions(resp: &[u8], topic: &str) -> Result<Vec<i32>, String> {
    let mut pos = 0;
    for _ in 0..array_len(resp, &mut pos)? {
        read_be_i32(resp, &mut pos)?; // node_id
        read_kstr(resp, &mut pos)?; // host
        read_be_i32(resp, &mut pos)?; // port
        read_kstr(resp, &mut pos)?; // rack
    }
    read_be_i32(resp, &mut pos)?; // controller_id
    for _ in 0..array_len(resp, &mut pos)? {
        let topic_err = read_be_i16(resp, &mut pos)?;
        let name = read_kstr(resp, &mut pos)?.to_string();
        if pos >= resp.len() {
            return Err(String::from("truncated kafka metadata"));
        }
        pos += 1; // is_internal
        let mut partitions = Vec::new();
        for _ in 0..array_len(resp, &mut pos)? {
            read_be_i16(resp, &mut pos)?; // partition error: surfaced by Fetch itself
            partitions.push(read_be_i32(resp, &mut pos)?);
            read_be_i32(resp, &mut pos)?; // leader
            for _ in 0..2 {
                for _ in 0..array_len(resp, &mut pos)? {
                    read_be_i32(resp, &mut pos)?; // replicas, then isr
                }
            }
        }
        if name == topic {
            if topic_err != 0 {
                return Err(format!("kafka metadata topic error_code={topic_err}"));
            }
            if partitions.is_empty() {
                return Err(String::from("kafka metadata returned 0 partitions"));
            }
            partitions.sort_unstable();
            return Ok(partitions);
        }
    }
    Err(String::from("kafka metadata did not return the requested topic"))
}

fn parse_list_offsets_v1(resp: &[u8]) -> Result<i64, String> {
    let mut pos = 0;
    if array_len(resp, &mut pos)? == 0 {
        return Err(String::from("kafka ListOffsets returned 0 topics"));
    }
    read_kstr(resp, &mut pos)?;
    if array_len(resp, &mut pos)? == 0 {
        return Err(String::from("kafka ListOffsets returned 0 partitions"));
    }
    read_be_i32(resp, &mut pos)?;
    let err = read_be_i16(resp, &mut pos)?;
    if err != 0 {
        return Err(format!("kafka ListOffsets error_code={err}"));
    }
    read_be_i64(resp, &mut pos)?; // timestamp
    read_be_i64(resp, &mut pos)
}

impl KafkaOauthSession {
    /// Connects over TLS and authenticates with `token`.
    pub async fn connect(cfg: &KafkaBrokerConfig, token: &str) -> Result<Self, String> {
        if !cfg.use_tls {
            return Err(String::from("kafka OAUTHBEARER requires TLS"));
        }
        Self::authenticate(KafkaWireClient::connect(cfg).await?, token).await
    }

    async fn authenticate(mut client: KafkaWireClient, token: &str) -> Result<Self, String> {
        // 0x01 separates OAUTHBEARER fields, so a token carrying control bytes could inject one.
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(String::from("kafka OAUTHBEARER token is empty or malformed"));
        }
        let versions = parse_api_versions(&client.roundtrip(API_VERSIONS, 0, &[]).await?)?;
        // Handshake v1 is what makes the broker expect framed SaslAuthenticate requests.
        let handshake = negotiate(&versions, API_SASL_HANDSHAKE, &[1])?;
        let authenticate = negotiate(&versions, API_SASL_AUTHENTICATE, &[1, 0])?;
        let mut body = Vec::new();
        push_kstr(&mut body, "OAUTHBEARER")?;
        let resp = client.roundtrip(API_SASL_HANDSHAKE, handshake, &body).await?;
        let err = read_be_i16(&resp, &mut 0)?;
        if err != 0 {
            return Err(format!("kafka SASL handshake rejected OAUTHBEARER error_code={err}"));
        }
        let mut body = Vec::new();
        push_kbytes(&mut body, format!("n,,\u{1}auth=Bearer {token}\u{1}\u{1}").as_bytes())?;
        parse_sasl_authenticate(
            &client.roundtrip(API_SASL_AUTHENTICATE, authenticate, &body).await?,
        )?;
        Ok(Self { client, versions })
    }

    /// Partition ids of `topic`; topics are never auto-created by this client.
    pub async fn partitions(&mut self, topic: &str) -> Result<Vec<i32>, String> {
        let version = negotiate(&self.versions, API_METADATA, &[1])?;
        let mut body = Vec::new();
        body.extend_from_slice(&1_i32.to_be_bytes());
        push_kstr(&mut body, topic)?;
        let resp = self.client.roundtrip(API_METADATA, version, &body).await?;
        parse_metadata_v1_partitions(&resp, topic)
    }

    /// Resolves [`OFFSET_EARLIEST`], [`OFFSET_LATEST`], or a timestamp to an offset.
    pub async fn list_offset(&mut self, topic: &str, partition: i32, time_ms: i64) -> Result<i64, String> {
        let version = negotiate(&self.versions, API_LIST_OFFSETS, &[1])?;
        let mut body = Vec::new();
        body.extend_from_slice(&(-1_i32).to_be_bytes());
        body.extend_from_slice(&1_i32.to_be_bytes());
        push_kstr(&mut body, topic)?;
        body.extend_from_slice(&1_i32.to_be_bytes());
        body.extend_from_slice(&partition.to_be_bytes());
        body.extend_from_slice(&time_ms.to_be_bytes());
        parse_list_offsets_v1(&self.client.roundtrip(API_LIST_OFFSETS, version, &body).await?)
    }

    /// Fetches one bounded batch, waiting up to `max_wait_ms` (capped at 10s) for new records.
    pub async fn fetch(
        &mut self,
        topic: &str,
        partition: i32,
        offset: i64,
        max_wait_ms: i32,
    ) -> Result<KafkaFetchBatch, String> {
        const MAX_BYTES: i32 = 1024 * 1024;
        let version = negotiate(&self.versions, API_FETCH, &[4])?;
        let mut body = Vec::new();
        body.extend_from_slice(&(-1_i32).to_be_bytes());
        body.extend_from_slice(&max_wait_ms.clamp(0, 10_000).to_be_bytes());
        body.extend_from_slice(&1_i32.to_be_bytes());
        body.extend_from_slice(&MAX_BYTES.to_be_bytes());
        body.push(0);
        body.extend_from_slice(&1_i32.to_be_bytes());
        push_kstr(&mut body, topic)?;
        body.extend_from_slice(&1_i32.to_be_bytes());
        body.extend_from_slice(&partition.to_be_bytes());
        body.extend_from_slice(&offset.to_be_bytes());
        body.extend_from_slice(&MAX_BYTES.to_be_bytes());
        parse_fetch_v4_response(&self.client.roundtrip(API_FETCH, version, &body).await?, offset)
    }

    /// `true` when the session runs over TLS.
    #[must_use]
    pub fn is_tls(&self) -> bool {
        matches!(self.client.stream, KafkaStream::Tls(_))
    }
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
