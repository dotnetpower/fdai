// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type Seen = Vec<(i16, i16, Vec<u8>)>;

/// Scripted broker: answers each request with the next body and records `(key, version, body)`.
async fn broker(replies: Vec<Vec<u8>>) -> Result<(String, tokio::task::JoinHandle<Seen>), String> {
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?.to_string();
    let task = tokio::spawn(async move {
        let mut seen = Vec::new();
        let Ok((mut s, _)) = listener.accept().await else { return seen };
        for reply in replies {
            let mut lb = [0_u8; 4];
            if s.read_exact(&mut lb).await.is_err() {
                break;
            }
            let mut req = vec![0_u8; i32::from_be_bytes(lb) as usize];
            if s.read_exact(&mut req).await.is_err() {
                break;
            }
            let client_len = usize::from(u16::from_be_bytes([req[8], req[9]]));
            seen.push((
                i16::from_be_bytes([req[0], req[1]]),
                i16::from_be_bytes([req[2], req[3]]),
                req[10 + client_len..].to_vec(),
            ));
            let mut out = ((reply.len() + 4) as i32).to_be_bytes().to_vec();
            out.extend_from_slice(&req[4..8]);
            out.extend_from_slice(&reply);
            if s.write_all(&out).await.is_err() {
                break;
            }
        }
        seen
    });
    Ok((addr, task))
}

fn cfg(addr: String, use_tls: bool) -> KafkaBrokerConfig {
    KafkaBrokerConfig { broker_addr: addr, client_id: String::from("t"), dlq_topic: String::new(), use_tls }
}

fn versions(entries: &[(i16, i16, i16)]) -> Vec<u8> {
    let mut b = 0_i16.to_be_bytes().to_vec();
    b.extend_from_slice(&(entries.len() as i32).to_be_bytes());
    for (k, lo, hi) in entries {
        for v in [k, lo, hi] {
            b.extend_from_slice(&v.to_be_bytes());
        }
    }
    b
}

const ALL: &[(i16, i16, i16)] = &[(1, 4, 11), (2, 1, 5), (3, 0, 7), (17, 0, 1), (18, 0, 3), (36, 0, 1)];

fn sasl_ok() -> Vec<u8> {
    let mut b = vec![0, 0, 0xff, 0xff];
    b.extend_from_slice(&0_i32.to_be_bytes());
    b
}

fn metadata(topic: &str, err: i16, partitions: &[i32]) -> Result<Vec<u8>, String> {
    let mut b = 1_i32.to_be_bytes().to_vec();
    b.extend_from_slice(&0_i32.to_be_bytes());
    push_kstr(&mut b, "broker.example.invalid")?;
    b.extend_from_slice(&9093_i32.to_be_bytes());
    b.extend_from_slice(&(-1_i16).to_be_bytes());
    b.extend_from_slice(&0_i32.to_be_bytes());
    b.extend_from_slice(&1_i32.to_be_bytes());
    b.extend_from_slice(&err.to_be_bytes());
    push_kstr(&mut b, topic)?;
    b.push(0);
    b.extend_from_slice(&(partitions.len() as i32).to_be_bytes());
    for p in partitions {
        b.extend_from_slice(&0_i16.to_be_bytes());
        b.extend_from_slice(&p.to_be_bytes());
        b.extend_from_slice(&0_i32.to_be_bytes());
        for _ in 0..2 {
            b.extend_from_slice(&1_i32.to_be_bytes());
            b.extend_from_slice(&0_i32.to_be_bytes());
        }
    }
    Ok(b)
}

async fn session(mut tail: Vec<Vec<u8>>) -> Result<(KafkaOauthSession, tokio::task::JoinHandle<Seen>), String> {
    let mut replies = vec![versions(ALL), vec![0, 0, 0, 0, 0, 0], sasl_ok()];
    replies.append(&mut tail);
    let (addr, task) = broker(replies).await?;
    let client = KafkaWireClient::connect(&cfg(addr, false)).await?;
    Ok((KafkaOauthSession::authenticate(client, "tok.en").await?, task))
}

#[tokio::test]
async fn oauth_session_authenticates_then_reads_metadata_offsets_and_records() -> Result<(), String> {
    let mut offsets = 1_i32.to_be_bytes().to_vec();
    push_kstr(&mut offsets, "alerts")?;
    offsets.extend_from_slice(&1_i32.to_be_bytes());
    offsets.extend_from_slice(&0_i32.to_be_bytes());
    offsets.extend_from_slice(&0_i16.to_be_bytes());
    offsets.extend_from_slice(&(-1_i64).to_be_bytes());
    offsets.extend_from_slice(&42_i64.to_be_bytes());
    let mut fetch = 0_i32.to_be_bytes().to_vec();
    fetch.extend_from_slice(&0_i32.to_be_bytes());

    let (mut s, task) = session(vec![metadata("alerts", 0, &[1, 0])?, offsets, fetch]).await?;
    assert_eq!(s.partitions("alerts").await?, vec![0, 1]);
    assert_eq!(s.list_offset("alerts", 0, OFFSET_LATEST).await?, 42);
    let batch = s.fetch("alerts", 0, 42, 10).await?;
    assert!(batch.records.is_empty());
    assert_eq!(batch.next_offset, 42);

    let seen = task.await.map_err(|e| e.to_string())?;
    let calls: Vec<(i16, i16)> = seen.iter().map(|(k, v, _)| (*k, *v)).collect();
    assert_eq!(calls, vec![(18, 0), (17, 1), (36, 1), (3, 1), (2, 1), (1, 4)]);
    assert_eq!(&seen[2].2[4..], b"n,,\x01auth=Bearer tok.en\x01\x01");
    Ok(())
}

#[tokio::test]
async fn rejected_authentication_reports_reason_without_the_token() -> Result<(), String> {
    let mut denied = 58_i16.to_be_bytes().to_vec();
    push_kstr(&mut denied, "unauthorized\n")?;
    let (addr, _task) = broker(vec![versions(ALL), vec![0; 6], denied]).await?;
    let client = KafkaWireClient::connect(&cfg(addr, false)).await?;
    let err = KafkaOauthSession::authenticate(client, "s3cret").await.err().unwrap_or_default();
    assert!(err.contains("error_code=58: unauthorized"), "{err}");
    assert!(!err.contains("s3cret") && !err.contains('\n'));
    Ok(())
}

#[tokio::test]
async fn plaintext_malformed_token_and_unsupported_versions_fail_closed() -> Result<(), String> {
    let plain = KafkaOauthSession::connect(&cfg(String::from("127.0.0.1:1"), false), "t").await;
    assert!(plain.err().unwrap_or_default().contains("requires TLS"));

    for bad in ["", "a\u{1}b", "a b"] {
        let (addr, _task) = broker(vec![]).await?;
        let client = KafkaWireClient::connect(&cfg(addr, false)).await?;
        let err = KafkaOauthSession::authenticate(client, bad).await.err().unwrap_or_default();
        assert!(err.contains("empty or malformed"), "{err}");
    }

    let (addr, _task) = broker(vec![versions(&[(17, 0, 0), (36, 0, 1)])]).await?;
    let client = KafkaWireClient::connect(&cfg(addr, false)).await?;
    let err = KafkaOauthSession::authenticate(client, "t").await.err().unwrap_or_default();
    assert!(err.contains("api_key=17 supports versions 0..=0"), "{err}");
    Ok(())
}

#[test]
fn metadata_errors_missing_topic_and_truncation_are_errors() -> Result<(), String> {
    assert!(parse_metadata_v1_partitions(&metadata("alerts", 3, &[])?, "alerts").is_err());
    assert!(parse_metadata_v1_partitions(&metadata("alerts", 0, &[])?, "alerts").is_err());
    assert!(parse_metadata_v1_partitions(&metadata("other", 0, &[0])?, "alerts").is_err());
    let full = metadata("alerts", 0, &[0, 1])?;
    for cut in 0..full.len() {
        assert!(parse_metadata_v1_partitions(&full[..cut], "alerts").is_err(), "cut {cut}");
    }
    Ok(())
}
