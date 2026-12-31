//! Electrum checkpoint proofs (`cp_height`): the merkle branch of one
//! best-chain block hash in the tree of block hashes `0..=cp_height`, and
//! that tree's root.
//!
//! The tree is built like a block's: an unpaired node pairs with itself.
//! Roots of whole [`HEADER_SEGMENT`] runs of hashes are kept, so a warm proof
//! reads the run that holds its leaf and the partial run at the end, at most
//! two runs. ElectrumX keeps the same middle level (`MerkleCache`).

use crate::{Query, QueryError};
use rbitcoin_primitives::merkle::merkle_parent_level;
use rbitcoin_primitives::{merkle_branch, merkle_root_from_txids, Height};
use rbitcoin_store::StoreError;
use std::sync::{Mutex, MutexGuard, PoisonError};

const SEGMENT_DEPTH: u32 = 10;

/// Block hashes under one kept root.
pub const HEADER_SEGMENT: u32 = 1 << SEGMENT_DEPTH;

const MOVED: StoreError = StoreError::Stale("chain moved under a checkpoint proof");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderProof {
    /// Siblings from the leaf up, deepest first, internal byte order.
    pub branch: Vec<[u8; 32]>,
    pub root: [u8; 32],
}

/// Root of one whole segment and its last block hash. A later read that still
/// finds that hash at the segment end has the same hashes below it.
#[derive(Clone, Copy)]
struct Segment {
    root: [u8; 32],
    last: [u8; 32],
}

/// Kept segment roots, oldest first. A copy is stored only by a proof whose
/// chain held still from its first read to its last, so every copy comes
/// from one chain and a check of its top end covers the roots below.
#[derive(Default)]
pub struct HeaderMerkleCache {
    segments: Mutex<Vec<Segment>>,
    /// Held by the proof building missing roots, so a cold cache after a
    /// restart is read from the store once and not once per client.
    build: Mutex<()>,
}

type Read<'r> = dyn FnMut(u32, u32) -> Result<Vec<[u8; 32]>, QueryError> + 'r;

impl HeaderMerkleCache {
    /// Proof that `leaf` is hash `index` in the tree of the first `len`
    /// hashes: its branch and the root. `read(start, count)` returns `count`
    /// hashes from `start`, read in height order.
    ///
    /// A reorg replaces hashes from the top down, so the last hash reading
    /// the same before and after means every hash read in between came from
    /// one chain. That misses a reorg that puts the same blocks back on top
    /// while the proof runs (an invalidate undone by reconsider).
    /// [`StoreError::Stale`] when it moved, or when `leaf` is no longer at
    /// `index`.
    #[doc(hidden)]
    pub fn proof(
        &self,
        len: u32,
        index: u32,
        leaf: [u8; 32],
        mut read: impl FnMut(u32, u32) -> Result<Vec<[u8; 32]>, QueryError>,
    ) -> Result<HeaderProof, QueryError> {
        if index >= len {
            return Err(StoreError::NotFound);
        }
        let read: &mut Read<'_> = &mut read;
        let before = hash_at(read, len - 1)?;
        let mut building = None;
        let (proof, kept) = if len <= HEADER_SEGMENT {
            (plain_proof(len, index, leaf, read)?, Vec::new())
        } else {
            let whole = len / HEADER_SEGMENT;
            let kept = self.segments_for(whole, &mut building, read)?;
            let proof = segment_proof(&kept[..whole as usize], len, index, leaf, read)?;
            (proof, kept)
        };
        if hash_at(read, len - 1)? != before {
            return Err(MOVED);
        }
        if building.is_some() {
            *self.segments.lock().unwrap_or_else(PoisonError::into_inner) = kept;
        }
        Ok(proof)
    }

    /// Kept roots checked against the chain and built up to `whole`. Before
    /// building it takes the build lock into `building`, held until the
    /// caller stores, and looks again: another proof may have built them.
    /// Only the holder stores, so the roots it read are still the kept ones.
    fn segments_for<'a>(
        &'a self,
        whole: u32,
        building: &mut Option<MutexGuard<'a, ()>>,
        read: &mut Read<'_>,
    ) -> Result<Vec<Segment>, QueryError> {
        loop {
            let mut kept = self
                .segments
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            drop_moved(&mut kept, whole, read)?;
            if kept.len() as u32 >= whole || building.is_some() {
                while (kept.len() as u32) < whole {
                    let segment = build_segment(kept.len() as u32, read)?;
                    kept.push(segment);
                }
                return Ok(kept);
            }
            *building = Some(self.build.lock().unwrap_or_else(PoisonError::into_inner));
        }
    }
}

fn hash_at(read: &mut Read<'_>, height: u32) -> Result<[u8; 32], QueryError> {
    read(height, 1)?
        .first()
        .copied()
        .ok_or(StoreError::NotFound)
}

/// The tree of the first `len` hashes, all read; `len` is one segment or less.
fn plain_proof(
    len: u32,
    index: u32,
    leaf: [u8; 32],
    read: &mut Read<'_>,
) -> Result<HeaderProof, QueryError> {
    let leaves = read(0, len)?;
    if leaves.get(index as usize) != Some(&leaf) {
        return Err(MOVED);
    }
    Ok(HeaderProof {
        branch: merkle_branch(&leaves, index as usize),
        root: merkle_root_from_txids(&leaves),
    })
}

/// The tree of the first `len` hashes from the roots of its whole segments
/// (`kept`), the segment holding `index`, and the partial one at the end.
fn segment_proof(
    kept: &[Segment],
    len: u32,
    index: u32,
    leaf: [u8; 32],
    read: &mut Read<'_>,
) -> Result<HeaderProof, QueryError> {
    let whole = len / HEADER_SEGMENT;
    let mut level: Vec<[u8; 32]> = kept.iter().map(|s| s.root).collect();
    let at = index / HEADER_SEGMENT;
    let start = at * HEADER_SEGMENT;
    let leaves = read(start, (len - start).min(HEADER_SEGMENT))?;
    if leaves.get((index - start) as usize) != Some(&leaf) {
        return Err(MOVED);
    }
    let (mut branch, leaf_root) = subtree(&leaves, index - start);
    let tail = whole * HEADER_SEGMENT;
    if tail < len {
        let root = if at == whole {
            leaf_root
        } else {
            subtree(&read(tail, len - tail)?, 0).1
        };
        level.push(root);
    }
    branch.extend(merkle_branch(&level, at as usize));
    Ok(HeaderProof {
        branch,
        root: merkle_root_from_txids(&level),
    })
}

/// Drops kept roots from the first one, among the `whole` this proof uses,
/// whose last hash is no longer at its height. Checks from the top: an end
/// still in place has every hash below it in place.
fn drop_moved(kept: &mut Vec<Segment>, whole: u32, read: &mut Read<'_>) -> Result<(), QueryError> {
    let used = kept.len().min(whole as usize);
    let mut valid = used;
    while valid > 0 {
        let end = valid as u32 * HEADER_SEGMENT - 1;
        if hash_at(read, end)? == kept[valid - 1].last {
            break;
        }
        valid -= 1;
    }
    if valid < used {
        kept.truncate(valid);
    }
    Ok(())
}

/// Root of whole segment `k`, built only if its end reads the same before
/// and after the hashes below it (see [`HeaderMerkleCache::proof`]).
fn build_segment(k: u32, read: &mut Read<'_>) -> Result<Segment, QueryError> {
    let start = k * HEADER_SEGMENT;
    let before = hash_at(read, start + HEADER_SEGMENT - 1)?;
    let leaves = read(start, HEADER_SEGMENT)?;
    let last = leaves.last().copied().ok_or(StoreError::NotFound)?;
    if last != before {
        return Err(MOVED);
    }
    Ok(Segment {
        root: subtree(&leaves, 0).1,
        last,
    })
}

/// Branch of `index` and the root of `leaves` as one segment of the full
/// tree: [`SEGMENT_DEPTH`] levels, an unpaired node paired with itself, even
/// when a short tail reaches one node sooner.
fn subtree(leaves: &[[u8; 32]], mut index: u32) -> (Vec<[u8; 32]>, [u8; 32]) {
    let mut level = leaves.to_vec();
    let mut branch = Vec::with_capacity(SEGMENT_DEPTH as usize);
    for _ in 0..SEGMENT_DEPTH {
        branch.push(level[(index as usize ^ 1).min(level.len() - 1)]);
        level = merkle_parent_level(level);
        index /= 2;
    }
    (branch, level[0])
}

impl Query {
    /// Checkpoint proof that `leaf` is the best-chain block hash at `height`,
    /// in the tree of block hashes `0..=cp_height`. [`StoreError::Stale`]
    /// when a reorg moved either while the proof was read.
    pub fn header_merkle_proof(
        &self,
        cp_height: Height,
        height: Height,
        leaf: [u8; 32],
    ) -> Result<HeaderProof, QueryError> {
        let len = cp_height.0.checked_add(1).ok_or(StoreError::NotFound)?;
        self.header_merkle
            .proof(len, height.0, leaf, |start, count| {
                (start..start + count)
                    .map(|h| {
                        self.header_at_height(Height(h))?
                            .map(|(_, rec)| rec.hash)
                            .ok_or(StoreError::NotFound)
                    })
                    .collect()
            })
    }
}
