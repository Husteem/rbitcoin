//! Checkpoint proofs over best-chain block hashes (Electrum `cp_height`).

use bitcoin::hashes::Hash;
use rbitcoin_consensus::{ChainParams, Milestone};
use rbitcoin_primitives::{
    display_hash_hex, merkle_branch, merkle_root_from_txids, parse_display_hash32, Height,
};
use rbitcoin_query::header_merkle::{HeaderMerkleCache, HeaderProof, HEADER_SEGMENT};
use rbitcoin_query::{accept_and_connect_block, pad_empty_from, Query, QueryError};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

fn whole_tree(leaves: &[[u8; 32]], index: u32) -> HeaderProof {
    HeaderProof {
        branch: merkle_branch(leaves, index as usize),
        root: merkle_root_from_txids(leaves),
    }
}

fn source<'a>(
    leaves: &'a [[u8; 32]],
    reads: &'a Cell<usize>,
) -> impl FnMut(u32, u32) -> Result<Vec<[u8; 32]>, QueryError> + 'a {
    move |start, count| {
        reads.set(reads.get() + count as usize);
        let end = start as usize + count as usize;
        leaves
            .get(start as usize..end)
            .map(<[_]>::to_vec)
            .ok_or(QueryError::NotFound)
    }
}

fn leaf(seed: u8, i: u32) -> [u8; 32] {
    let mut eng = rbitcoin_primitives::sha256::Sha256Engine::new();
    eng.input(&[seed]);
    eng.input(&i.to_le_bytes());
    eng.finish_double()
}

/// The protocol's example: mainnet height 5 against checkpoint 8.
#[test]
fn proof_matches_the_protocol_example() {
    let leaves: Vec<[u8; 32]> = [
        "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f",
        "00000000839a8e6886ab5951d76f411475428afc90947ee320161bbf18eb6048",
        "000000006a625f06636b8bb6ac7b960a8d03705d1ace08b1a19da3fdcc99ddbd",
        "0000000082b5015589a3fdf2d4baff403e6f0be035a5d9742c1cae6295464449",
        "000000004ebadb55ee9096c9a2f8880e09da59c0d68b1c228da88e48844a1485",
        "000000009b7262315dbf071787ad3656097b892abffd1f95a1a022f896f533fc",
        "000000003031a0e73735690c5a1ff2a4be82553b2a12b776fbd3a215dc8f778d",
        "0000000071966c2b1d065fd446b1e485b2c9d9594acd2007ccbd5441cfc89444",
        "00000000408c48f847aa786c2268fc3e6ec2af68e8468a34a28c61b7f1de0dc6",
    ]
    .iter()
    .map(|h| parse_display_hash32(h).unwrap())
    .collect();
    let reads = Cell::new(0);
    let proof = HeaderMerkleCache::default()
        .proof(9, 5, leaves[5], source(&leaves, &reads))
        .unwrap();
    let branch: Vec<String> = proof.branch.iter().map(|h| display_hash_hex(*h)).collect();
    assert_eq!(
        branch,
        [
            "000000004ebadb55ee9096c9a2f8880e09da59c0d68b1c228da88e48844a1485",
            "96cbbc84783888e4cc971ae8acf86dd3c1a419370336bb3c634c97695a8c5ac9",
            "965ac94082cebbcffe458075651e9cc33ce703ab0115c72d9e8b1a9906b2b636",
            "89e5daa6950b895190716dd26054432b564ccdc2868188ba1da76de8e1dc7591",
        ]
    );
    assert_eq!(
        display_hash_hex(proof.root),
        "e347b1c43fd9b5415bf0d92708db8284b78daf4d0e24f9c3405f45feb85e25db"
    );
}

/// Kept segment roots give the whole tree's branch and root at every size,
/// including segment edges, and a warm proof reads at most two segments.
#[test]
fn segments_agree_with_the_whole_tree() {
    let seg = HEADER_SEGMENT;
    let n = 3 * seg + 5;
    let leaves: Vec<[u8; 32]> = (0..n).map(|i| leaf(1, i)).collect();
    let cache = HeaderMerkleCache::default();
    let reads = Cell::new(0);
    let cases = [
        (2, 1),
        (seg, seg - 1),
        (seg + 1, 0),
        (seg + 1, seg),
        (2 * seg - 1, seg + 3),
        (2 * seg, 7),
        (2 * seg, seg + 7),
        (2 * seg + 1, 2 * seg),
        (n, n - 1),
        (n, seg - 1),
        (seg + 2, seg + 1),
        (n - 3, 2 * seg + 9),
    ];
    for (len, index) in cases {
        let proof = cache
            .proof(len, index, leaves[index as usize], source(&leaves, &reads))
            .unwrap();
        assert_eq!(
            proof,
            whole_tree(&leaves[..len as usize], index),
            "len {len} index {index}"
        );
    }
    assert_warm(&cache, &leaves, n, 5);
}

/// A warm proof reads the leaf's segment, the tail, and three single hashes.
fn assert_warm(cache: &HeaderMerkleCache, leaves: &[[u8; 32]], len: u32, index: u32) {
    let reads = Cell::new(0);
    cache
        .proof(len, index, leaves[index as usize], source(leaves, &reads))
        .unwrap();
    assert!(
        reads.get() <= 2 * HEADER_SEGMENT as usize + 3,
        "warm proof read {} hashes",
        reads.get()
    );
}

/// A new branch from height `fork` up replaces the kept segments it reaches.
#[test]
fn a_reorg_below_a_kept_segment_rebuilds_it() {
    let seg = HEADER_SEGMENT;
    let n = 2 * seg + 40;
    let old: Vec<[u8; 32]> = (0..n).map(|i| leaf(1, i)).collect();
    let cache = HeaderMerkleCache::default();
    let reads = Cell::new(0);
    cache.proof(n, 3, old[3], source(&old, &reads)).unwrap();
    for fork in [2 * seg - 1, seg - 1, 2 * seg + 10] {
        let new: Vec<[u8; 32]> = (0..n)
            .map(|i| {
                if i < fork {
                    old[i as usize]
                } else {
                    leaf(2, i)
                }
            })
            .collect();
        for index in [0, fork.saturating_sub(1), n - 1] {
            let proof = cache
                .proof(n, index, new[index as usize], source(&new, &reads))
                .unwrap();
            assert_eq!(proof, whole_tree(&new, index), "fork {fork} index {index}");
        }
        assert_warm(&cache, &new, n, 5);
        cache.proof(n, 3, old[3], source(&old, &reads)).unwrap();
    }
}

/// Answers the `n`th read (1-based) from `pick(n, start, count)`.
fn scripted<'a>(
    pick: impl Fn(u32, u32, u32) -> Vec<[u8; 32]> + 'a,
) -> impl FnMut(u32, u32) -> Result<Vec<[u8; 32]>, QueryError> + 'a {
    let mut n = 0;
    move |start, count| {
        n += 1;
        Ok(pick(n, start, count))
    }
}

/// A reorg during the reads, or a leaf no longer at its height, is refused,
/// and a segment read across one is not kept.
#[test]
fn a_proof_read_across_a_reorg_is_refused() {
    let seg = HEADER_SEGMENT;
    let n = seg + 40;
    let fork = seg - 30;
    let old: Vec<[u8; 32]> = (0..n).map(|i| leaf(1, i)).collect();
    let new: Vec<[u8; 32]> = (0..n)
        .map(|i| {
            if i < fork {
                old[i as usize]
            } else {
                leaf(2, i)
            }
        })
        .collect();
    let slice = |v: &[[u8; 32]], start: u32, count: u32| {
        v[start as usize..(start + count) as usize].to_vec()
    };
    let stale = |r: Result<HeaderProof, QueryError>| {
        assert!(matches!(r, Err(QueryError::Stale(_))), "{r:?}");
    };
    let reads = Cell::new(0);
    let turned: Vec<[u8; 32]> = (0..n)
        .map(|i| if i < 3 { old[i as usize] } else { leaf(3, i) })
        .collect();
    for len in [9, n] {
        let cache = HeaderMerkleCache::default();
        stale(cache.proof(len, 5, old[6], source(&old, &reads)));
        // The first read, the tree's last hash, is still the old chain.
        stale(cache.proof(
            len,
            5,
            turned[5],
            scripted(|i, start, count| slice(if i == 1 { &old } else { &turned }, start, count)),
        ));
    }

    // Read 2 is segment 0's end before its hashes, read 3 the hashes, which
    // a reorg reaching up through the segment turned over halfway.
    let cache = HeaderMerkleCache::default();
    let mixed: Vec<[u8; 32]> = (0..seg)
        .map(|i| {
            if i < seg - 10 {
                old[i as usize]
            } else {
                new[i as usize]
            }
        })
        .collect();
    stale(cache.proof(
        n,
        5,
        new[5],
        scripted(|i, start, count| match i {
            2 => slice(&old, start, count),
            3 => mixed.clone(),
            _ => slice(&new, start, count),
        }),
    ));
    let proof = cache.proof(n, 5, new[5], source(&new, &reads)).unwrap();
    assert_eq!(proof, whole_tree(&new, 5));
}

fn chain_hashes(q: &Query, last: u32) -> Vec<[u8; 32]> {
    (0..=last)
        .map(|h| {
            q.wire_header_at_height(Height(h))
                .unwrap()
                .block_hash()
                .to_byte_array()
        })
        .collect()
}

/// Proofs from the store follow the best chain across a reorg that reaches
/// below the end of a kept segment.
#[test]
fn store_proofs_follow_a_reorg() {
    let seg = HEADER_SEGMENT;
    let tip = seg + 6;
    let (_dir, q) = rbitcoin_query::testutil::tiny_query_labeled("header-merkle");
    let params = ChainParams::regtest();
    let genesis = rbitcoin_consensus::testutil::regtest_genesis();
    accept_and_connect_block(&q, &params, Height::GENESIS, &genesis, Milestone::NONE).unwrap();
    pad_empty_from(
        &q,
        &params,
        genesis.block_hash(),
        genesis.header.time,
        1,
        tip,
        0,
    );
    let hashes = chain_hashes(&q, tip);
    for (cp, height) in [(tip, 2), (tip, tip), (seg - 1, 9), (seg, seg)] {
        let proof = q
            .header_merkle_proof(Height(cp), Height(height), hashes[height as usize])
            .unwrap();
        assert_eq!(
            proof,
            whole_tree(&hashes[..=cp as usize], height),
            "{cp} {height}"
        );
    }

    let fork = seg - 4;
    while q.tip_height() > Some(Height(fork)) {
        q.disconnect_tip().unwrap();
    }
    let base = q.wire_header_at_height(Height(fork)).unwrap();
    pad_empty_from(
        &q,
        &params,
        base.block_hash(),
        base.time + 1,
        fork + 1,
        tip,
        0,
    );
    let moved = chain_hashes(&q, tip);
    assert_ne!(moved[seg as usize - 1], hashes[seg as usize - 1]);
    for height in [2, fork, tip] {
        let proof = q
            .header_merkle_proof(Height(tip), Height(height), moved[height as usize])
            .unwrap();
        assert_eq!(proof, whole_tree(&moved, height), "after reorg, {height}");
    }
}

/// A proof refused because the chain moved keeps none of the roots it built:
/// an old root kept beside a new one would pass the top-end check later.
#[test]
fn a_refused_proof_keeps_nothing() {
    let seg = HEADER_SEGMENT;
    let n = 2 * seg + 40;
    let old: Vec<[u8; 32]> = (0..n).map(|i| leaf(1, i)).collect();
    let new: Vec<[u8; 32]> = (0..n)
        .map(|i| if i < 500 { old[i as usize] } else { leaf(2, i) })
        .collect();
    let cache = HeaderMerkleCache::default();
    let reads = Cell::new(0);
    cache
        .proof(seg + 5, 3, old[3], source(&old, &reads))
        .unwrap();
    // Reads 1 and 2 (the tree's end, segment 0's end) see the old chain,
    // then a reorg from 500 finishes.
    let r = cache.proof(
        n,
        5,
        new[5],
        scripted(|i, start, count| {
            let v = if i <= 2 { &old } else { &new };
            v[start as usize..(start + count) as usize].to_vec()
        }),
    );
    assert!(matches!(r, Err(QueryError::Stale(_))), "{r:?}");
    let proof = cache.proof(n, 5, new[5], source(&new, &reads)).unwrap();
    assert_eq!(proof, whole_tree(&new, 5));
}

/// Two cold proofs at once build the kept roots once: the second waits for
/// the first and reads only its own runs.
#[test]
fn concurrent_cold_proofs_build_once() {
    let seg = HEADER_SEGMENT;
    let n = 3 * seg + 5;
    let leaves: Vec<[u8; 32]> = (0..n).map(|i| leaf(1, i)).collect();
    let cache = HeaderMerkleCache::default();
    let total = AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let rx = std::sync::Mutex::new(rx);
    let take = |start: u32, count: u32| {
        total.fetch_add(count as usize, Ordering::SeqCst);
        Ok(leaves[start as usize..(start + count) as usize].to_vec())
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut waited = false;
            let r = cache.proof(n, 5, leaves[5], |start, count| {
                if count == seg && !waited {
                    waited = true;
                    rx.lock().unwrap().recv().unwrap();
                }
                take(start, count)
            });
            assert_eq!(r.unwrap(), whole_tree(&leaves, 5));
        });
        s.spawn(|| {
            let mut told = false;
            let r = cache.proof(n, 7, leaves[7], |start, count| {
                if !told {
                    told = true;
                    tx.send(()).unwrap();
                }
                take(start, count)
            });
            assert_eq!(r.unwrap(), whole_tree(&leaves, 7));
        });
    });
    let read = total.load(Ordering::SeqCst);
    assert!(read < 6 * seg as usize, "{read} hashes read: built twice");
}

/// A proof that read the kept roots before a reorg and finishes after it
/// leaves the roots another proof rebuilt meanwhile.
#[test]
fn a_warm_proof_does_not_put_old_roots_back() {
    let seg = HEADER_SEGMENT;
    let (old_len, new_len) = (3 * seg + 5, 2 * seg + 5);
    let fork = seg + 10;
    let old: Vec<[u8; 32]> = (0..old_len).map(|i| leaf(1, i)).collect();
    let new: Vec<[u8; 32]> = (0..new_len)
        .map(|i| {
            if i < fork {
                old[i as usize]
            } else {
                leaf(2, i)
            }
        })
        .collect();
    let cache = HeaderMerkleCache::default();
    let reads = Cell::new(0);
    cache
        .proof(old_len, 3, old[3], source(&old, &reads))
        .unwrap();

    // Read 2 is the first after the warm proof copied the kept roots.
    let warm = cache.proof(
        seg + 5,
        3,
        old[3],
        scripted(|i, start, count| {
            if i == 2 {
                cache
                    .proof(new_len, 3, new[3], source(&new, &reads))
                    .unwrap();
            }
            new[start as usize..(start + count) as usize].to_vec()
        }),
    );
    assert_eq!(warm.unwrap(), whole_tree(&new[..seg as usize + 5], 3));
    assert_warm(&cache, &new, new_len, 5);
}
