// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The stream in which the untrusted content of an image reaches the isolated reader.
//!
//! The side that may use the network writes it, and the side that unpacks the content only reads it. So the
//! reader needs no file, no address and no credential, and nothing of the image is stored on a disk.
//!
//! Each item is one line of JSON. Content follows in parts, each with its length in front; a part of length
//! zero ends it, and [`BROKEN`] says that the rest could not be fetched.

use analyzer_edb::CoverageLimit;
use analyzer_sca::osv::Sha256;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read, Write};

use crate::loader::{
    is_safe_oci_digest, load_docker_save_tar_bytes, non_empty_layer_commands, parse_image_config, LoadedImageBundle,
    LoadedImageManifest, ReferrerArtifact, MAX_IMAGE_ARCHIVE_BYTES,
};
use crate::unpack::{read_layer, Budget};

const BROKEN: u32 = u32::MAX;
const PART_BYTES: usize = 256 * 1024;
const MAX_LINE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "item", rename_all = "snake_case")]
pub(crate) enum Item {
    /// `digest` is what a registry returned for the asked name.
    Start { source_kind: String, target: String, #[serde(default)] digest: String },
    Limit { code: String, detail: String },
    /// An archive of `docker save`, with its content.
    Archive { label: String },
    /// An image, with its configuration as content.
    Image { image_ref: String, digest: String, platform: String, referrers: Vec<ReferrerArtifact> },
    /// The next layer of the last image, with its content.
    Layer { digest: String },
    /// What the build tool recorded about the build of the last image, as content.
    Statement,
    End,
}

/// Writes the stream.
pub struct Feed<W: Write> {
    out: W,
}

impl<W: Write> Feed<W> {
    pub(crate) fn new(out: W) -> Self {
        Self { out }
    }

    pub(crate) fn item(&mut self, item: &Item) -> io::Result<()> {
        serde_json::to_writer(&mut self.out, item)?;
        self.out.write_all(b"\n")
    }

    pub(crate) fn limit(&mut self, code: &str, detail: String) -> io::Result<()> {
        self.item(&Item::Limit { code: code.to_owned(), detail })
    }

    /// Writes what `content` gives, at most `max` bytes. An error of the source is told to the reader.
    pub(crate) fn content(&mut self, content: &mut dyn Read, max: u64) -> io::Result<Result<(), String>> {
        let mut part = vec![0; PART_BYTES];
        let mut sent = 0_u64;
        loop {
            let read = match content.read(&mut part) {
                Ok(read) if sent + read as u64 <= max => read,
                Ok(_) => {
                    self.out.write_all(&BROKEN.to_le_bytes())?;
                    return Ok(Err(format!("larger than {} MB", max / 1024 / 1024)));
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    self.out.write_all(&BROKEN.to_le_bytes())?;
                    return Ok(Err(error.to_string()));
                }
            };
            sent += read as u64;
            self.out.write_all(&(read as u32).to_le_bytes())?;
            if read == 0 {
                return Ok(Ok(()));
            }
            self.out.write_all(&part[..read])?;
        }
    }

    pub(crate) fn end(&mut self) -> io::Result<()> {
        self.item(&Item::End)?;
        self.out.flush()
    }
}

/// The content of one item, with its digest.
struct Content<'a, R> {
    source: &'a mut R,
    left: usize,
    done: bool,
    digest: Sha256,
}

impl<'a, R: Read> Content<'a, R> {
    fn new(source: &'a mut R) -> Self {
        Self { source, left: 0, done: false, digest: Sha256::new() }
    }

    /// Skips what nobody read, and says whether the content is complete and has the digest `wanted`.
    fn finish(mut self, wanted: &str) -> Result<(), String> {
        while !self.done {
            io::copy(&mut self, &mut io::sink()).map_err(|e| e.to_string())?;
        }
        let digest = self.digest.finish();
        match wanted.strip_prefix("sha256:") {
            Some(hex) if !hex.eq_ignore_ascii_case(&digest) => Err(String::from("the content does not have its digest")),
            _ => Ok(()),
        }
    }
}

impl<R: Read> Read for Content<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.done || out.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = [0; 4];
            self.source.read_exact(&mut size)?;
            let size = u32::from_le_bytes(size);
            self.done = size == 0 || size == BROKEN;
            if size == BROKEN {
                return Err(io::Error::other("the content could not be fetched"));
            }
            if size as usize > PART_BYTES {
                self.done = true;
                return Err(io::Error::new(io::ErrorKind::InvalidData, "a damaged stream"));
            }
            if size == 0 {
                return Ok(0);
            }
            self.left = size as usize;
        }
        let want = self.left.min(out.len());
        let read = self.source.read(&mut out[..want])?;
        if read == 0 {
            self.done = true;
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= read;
        self.digest.update(&out[..read]);
        Ok(read)
    }
}

/// Reads the whole stream and unpacks the images in it. This is the only place that touches their content.
pub fn read_feed(source: &mut impl BufRead) -> Result<LoadedImageBundle, String> {
    let mut bundle = LoadedImageBundle::default();
    let mut budget = Budget::default();
    let mut commands: Vec<String> = Vec::new();
    loop {
        let mut line = Vec::new();
        source.by_ref().take(MAX_LINE_BYTES).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
        let item = serde_json::from_slice(&line).map_err(|_| String::from("the image stream ended early"))?;
        match item {
            Item::Start { source_kind, target, digest } => (bundle.source_kind, bundle.target, bundle.digest) = (source_kind, target, digest),
            Item::Limit { code, detail } => bundle.coverage_limits.push(CoverageLimit { code, detail }),
            Item::End => return Ok(bundle),
            Item::Archive { label } => {
                let mut content = Content::new(source);
                let mut data = Vec::new();
                content.by_ref().take(MAX_IMAGE_ARCHIVE_BYTES).read_to_end(&mut data).map_err(|e| e.to_string())?;
                content.finish("")?;
                let archive = load_docker_save_tar_bytes(&label, &data)?;
                bundle.manifests.extend(archive.manifests);
                bundle.coverage_limits.extend(archive.coverage_limits);
            }
            Item::Image { image_ref, digest, platform, referrers } => {
                let mut content = Content::new(source);
                let mut data = Vec::new();
                let read = content.by_ref().take(MAX_CONFIG_BYTES).read_to_end(&mut data).map_err(|e| e.to_string());
                if let Err(reason) = content.finish("").and(read) {
                    bundle.coverage_limits.push(CoverageLimit { code: String::from("image.config_unread"), detail: reason });
                }
                let config = parse_image_config(&data);
                commands = non_empty_layer_commands(&config.history);
                budget = Budget::default();
                let named = !config.os.is_empty() && !config.architecture.is_empty();
                let platform = if named { format!("{}/{}", config.os, config.architecture) } else { platform };
                bundle.manifests.push(LoadedImageManifest { image_ref, digest, platform, config, layers: Vec::new(), referrers });
            }
            Item::Statement => {
                let mut content = Content::new(source);
                let mut data = Vec::new();
                let read = content.by_ref().take(MAX_CONFIG_BYTES).read_to_end(&mut data).map_err(|e| e.to_string());
                // Without this record only the link to the source is missing.
                if content.finish("").and(read).is_ok() {
                    if let (Some(image), Ok(statement)) = (bundle.manifests.last_mut(), serde_json::from_slice(&data)) {
                        image.referrers.push(ReferrerArtifact {
                            digest: String::new(),
                            artifact_type: String::from("application/vnd.in-toto+json"),
                            media_type: String::from("application/vnd.in-toto+json"),
                            annotations: std::collections::BTreeMap::new(),
                            payload_json: Some(statement),
                        });
                    }
                }
            }
            Item::Layer { digest } => {
                let Some(image) = bundle.manifests.last_mut() else {
                    return Err(String::from("a layer without an image"));
                };
                let index = image.layers.len();
                let command = commands.get(index).cloned().unwrap_or_default();
                let mut content = Content::new(source);
                let mut layer = read_layer(index, digest.clone(), command, &mut content, &mut budget, &mut bundle.coverage_limits);
                if let Err(reason) = content.finish(if is_safe_oci_digest(&digest) { &digest } else { "" }) {
                    // Content that is not what the registry promised says nothing about the image.
                    (layer.entries, layer.whiteouts, layer.opaque_dirs) = (Vec::new(), Vec::new(), Vec::new());
                    let code = String::from("image.registry_layer_fetch_failed");
                    bundle.coverage_limits.push(CoverageLimit { code, detail: format!("{digest}: {reason}") });
                }
                image.layers.push(layer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unpack::tests::{gzip, tar};

    fn stream(digest: &str, layer: &[u8], cut: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut feed = Feed::new(&mut out);
        let image = Item::Image { image_ref: String::from("a"), digest: String::new(), platform: String::from("linux/amd64"), referrers: Vec::new() };
        let write = |feed: &mut Feed<&mut Vec<u8>>| -> io::Result<()> {
            feed.item(&image)?;
            feed.content(&mut &b"{}"[..], 100)?.map_err(io::Error::other)?;
            feed.item(&Item::Layer { digest: digest.to_owned() })?;
            let _ = feed.content(&mut &layer[..], cut as u64)?;
            feed.end()
        };
        assert!(write(&mut feed).is_ok());
        out
    }

    #[test]
    fn only_content_with_its_digest_counts() {
        let data = gzip(&tar(&[("etc/os-release", b'0', "", b"ID=debian\n")]));
        let digest = format!("sha256:{}", analyzer_sca::osv::sha256_hex_bytes(&data));
        let read = |stream: Vec<u8>| read_feed(&mut &stream[..]).unwrap_or_default();
        let good = read(stream(&digest, &data, usize::MAX));
        assert_eq!((good.manifests[0].layers[0].entries.len(), good.coverage_limits.len()), (1, 0));
        let other = read(stream(&format!("sha256:{}", "0".repeat(64)), &data, usize::MAX));
        assert_eq!((other.manifests[0].layers[0].entries.len(), other.coverage_limits.len()), (0, 1));
        let cut = read(stream(&digest, &data, 10));
        assert_eq!(cut.manifests[0].layers[0].entries.len(), 0);
        assert!(!cut.coverage_limits.is_empty());
        let mut early = stream(&digest, &data, usize::MAX);
        early.truncate(early.len() - 4);
        assert!(read_feed(&mut &early[..]).is_err(), "a stream without its end is not a result");
    }
}
