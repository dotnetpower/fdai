// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Roaring-style 64K-chunk sparse compressed bitset for `u32` IDs (`#![forbid(unsafe_code)]`).
//!
//! Splits each `u32` value into `(high: u16, low: u16)`. Each 64K chunk automatically switches
//! between a sorted `Vec<u16>` (Array container, <= 4096 elements) and a dense `Box<[u64; 1024]>`
//! (Bitset container, 8 KiB) for O(1) bit operations and ultra-fast `Forward ∩ Backward` Stage-1
//! reachability pruning on 500k+ node graphs.

use std::collections::BTreeMap;

const ARRAY_TO_BITSET_THRESHOLD: usize = 4096;
const BITSET_WORDS: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Chunk {
    Array(Vec<u16>),
    Bitset(Box<[u64; BITSET_WORDS]>),
}

impl Chunk {
    fn insert(&mut self, low: u16) -> bool {
        match self {
            Self::Array(arr) => match arr.binary_search(&low) {
                Ok(_) => false,
                Err(pos) => {
                    arr.insert(pos, low);
                    if arr.len() > ARRAY_TO_BITSET_THRESHOLD {
                        let mut bits = Box::new([0_u64; BITSET_WORDS]);
                        for &v in arr.iter() {
                            bits[usize::from(v >> 6)] |= 1_u64 << (v & 63);
                        }
                        *self = Self::Bitset(bits);
                    }
                    true
                }
            },
            Self::Bitset(bits) => {
                let idx = usize::from(low >> 6);
                let mask = 1_u64 << (low & 63);
                let prev = bits[idx];
                bits[idx] = prev | mask;
                (prev & mask) == 0
            }
        }
    }

    fn contains(&self, low: u16) -> bool {
        match self {
            Self::Array(arr) => arr.binary_search(&low).is_ok(),
            Self::Bitset(bits) => (bits[usize::from(low >> 6)] & (1_u64 << (low & 63))) != 0,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Array(arr) => arr.len(),
            Self::Bitset(bits) => bits.iter().map(|w| w.count_ones() as usize).sum(),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn intersect(&self, other: &Self) -> Option<Self> {
        match (self, other) {
            (Self::Array(a), Self::Array(b)) => {
                let mut out = Vec::with_capacity(a.len().min(b.len()));
                let (mut i, mut j) = (0, 0);
                while i < a.len() && j < b.len() {
                    if a[i] == b[j] {
                        out.push(a[i]);
                        i += 1;
                        j += 1;
                    } else if a[i] < b[j] {
                        i += 1;
                    } else {
                        j += 1;
                    }
                }
                (!out.is_empty()).then_some(Self::Array(out))
            }
            (Self::Array(arr), Self::Bitset(bits)) | (Self::Bitset(bits), Self::Array(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for &v in arr {
                    if (bits[usize::from(v >> 6)] & (1_u64 << (v & 63))) != 0 {
                        out.push(v);
                    }
                }
                (!out.is_empty()).then_some(Self::Array(out))
            }
            (Self::Bitset(a), Self::Bitset(b)) => {
                let mut out = Box::new([0_u64; BITSET_WORDS]);
                let mut count = 0_usize;
                for i in 0..BITSET_WORDS {
                    let w = a[i] & b[i];
                    out[i] = w;
                    count += w.count_ones() as usize;
                }
                if count == 0 {
                    None
                } else if count <= ARRAY_TO_BITSET_THRESHOLD {
                    let mut arr = Vec::with_capacity(count);
                    for (wi, &word) in out.iter().enumerate() {
                        let mut w = word;
                        while w != 0 {
                            let tz = w.trailing_zeros() as usize;
                            arr.push((wi * 64 + tz) as u16);
                            w &= w - 1;
                        }
                    }
                    Some(Self::Array(arr))
                } else {
                    Some(Self::Bitset(out))
                }
            }
        }
    }

    fn union_with(&mut self, other: &Self) {
        match (self, other) {
            (Self::Bitset(a), Self::Bitset(b)) => {
                for i in 0..BITSET_WORDS {
                    a[i] |= b[i];
                }
            }
            (Self::Bitset(a), Self::Array(b)) => {
                for &v in b {
                    a[usize::from(v >> 6)] |= 1_u64 << (v & 63);
                }
            }
            (this @ Self::Array(_), Self::Bitset(b)) => {
                let mut bits = b.clone();
                if let Self::Array(a) = this {
                    for &v in a.iter() {
                        bits[usize::from(v >> 6)] |= 1_u64 << (v & 63);
                    }
                }
                *this = Self::Bitset(bits);
            }
            (this @ Self::Array(_), Self::Array(b)) => {
                let mut merged = Vec::new();
                if let Self::Array(a) = this {
                    merged.reserve(a.len() + b.len());
                    let (mut i, mut j) = (0, 0);
                    while i < a.len() && j < b.len() {
                        if a[i] == b[j] {
                            merged.push(a[i]);
                            i += 1;
                            j += 1;
                        } else if a[i] < b[j] {
                            merged.push(a[i]);
                            i += 1;
                        } else {
                            merged.push(b[j]);
                            j += 1;
                        }
                    }
                    merged.extend_from_slice(&a[i..]);
                    merged.extend_from_slice(&b[j..]);
                }
                if merged.len() > ARRAY_TO_BITSET_THRESHOLD {
                    let mut bits = Box::new([0_u64; BITSET_WORDS]);
                    for v in merged {
                        bits[usize::from(v >> 6)] |= 1_u64 << (v & 63);
                    }
                    *this = Self::Bitset(bits);
                } else {
                    *this = Self::Array(merged);
                }
            }
        }
    }

    fn push_values(&self, high: u16, out: &mut Vec<u32>) {
        let prefix = u32::from(high) << 16;
        match self {
            Self::Array(arr) => {
                for &low in arr {
                    out.push(prefix | u32::from(low));
                }
            }
            Self::Bitset(bits) => {
                for (wi, &word) in bits.iter().enumerate() {
                    let mut w = word;
                    while w != 0 {
                        let tz = w.trailing_zeros();
                        out.push(prefix | ((wi as u32) * 64 + tz));
                        w &= w - 1;
                    }
                }
            }
        }
    }

    fn estimated_bytes(&self) -> usize {
        match self {
            Self::Array(a) => a.capacity() * 2 + 24,
            Self::Bitset(_) => BITSET_WORDS * 8 + 8,
        }
    }
}

/// Roaring-style sparse compressed bitset over `u32`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SparseBitset {
    chunks: BTreeMap<u16, Chunk>,
}

impl SparseBitset {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, value: u32) -> bool {
        let high = (value >> 16) as u16;
        let low = (value & 0xFFFF) as u16;
        self.chunks
            .entry(high)
            .or_insert_with(|| Chunk::Array(Vec::new()))
            .insert(low)
    }

    #[must_use]
    pub fn contains(&self, value: u32) -> bool {
        let high = (value >> 16) as u16;
        let low = (value & 0xFFFF) as u16;
        self.chunks.get(&high).is_some_and(|c| c.contains(low))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.chunks.values().map(Chunk::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chunks.values().all(Chunk::is_empty)
    }

    #[must_use]
    pub fn intersect(&self, other: &Self) -> Self {
        let mut out = BTreeMap::new();
        let (small, large) = if self.chunks.len() <= other.chunks.len() {
            (&self.chunks, &other.chunks)
        } else {
            (&other.chunks, &self.chunks)
        };
        for (&high, chunk_a) in small {
            if let Some(chunk_b) = large.get(&high) {
                if let Some(inter) = chunk_a.intersect(chunk_b) {
                    out.insert(high, inter);
                }
            }
        }
        Self { chunks: out }
    }

    pub fn union_with(&mut self, other: &Self) {
        for (&high, chunk_b) in &other.chunks {
            match self.chunks.get_mut(&high) {
                Some(chunk_a) => chunk_a.union_with(chunk_b),
                None => {
                    self.chunks.insert(high, chunk_b.clone());
                }
            }
        }
    }

    #[must_use]
    pub fn to_vec(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.len());
        for (&high, chunk) in &self.chunks {
            chunk.push_values(high, &mut out);
        }
        out
    }

    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        self.chunks
            .values()
            .map(|c| c.estimated_bytes() + 32)
            .sum()
    }

    /// Alias reporting heap memory footprint estimate across all Roaring chunks.
    #[must_use]
    pub fn memory_bytes_estimate(&self) -> usize {
        self.estimated_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_union_promotes_to_bitset_and_reports_memory() {
        let mut a = SparseBitset::new();
        let mut b = SparseBitset::new();
        for i in 0..3000_u32 {
            a.insert(i * 2);
            b.insert(i * 2 + 1);
        }
        a.union_with(&b);
        assert_eq!(a.len(), 6000);
        assert!(a.memory_bytes_estimate() >= BITSET_WORDS * 8);
        assert!(a.contains(0) && a.contains(5999));
    }
}
