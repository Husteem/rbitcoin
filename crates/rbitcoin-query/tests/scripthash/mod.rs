mod history_filter_tests;
mod page_walk;

use rbitcoin_primitives::Fk;
use rbitcoin_query::testutil::{sh_join_slot_over_16mib, tiny_query_labeled, FixtureChain};
use rbitcoin_query::TxApply;
use rbitcoin_store::{HeaderRecord, InputRecord, OutputRecord, TxRecord};

/// Esplora last-bulk cap is 16 MiB. The fixture is one out over that cap.
/// `/` vs `*` and `-` vs `+` on the spender count miss it.
#[test]
fn sh_join_slot_over_16mib_packed_bytes() {
    let slot = sh_join_slot_over_16mib();
    assert_eq!(slot.packed_bytes(), 16 * 1024 * 1024 + 8);
}

fn one_coinbase() -> TxApply {
    let mut txid = [0u8; 32];
    txid[0] = 1;
    txid[31] = 0xcb;
    TxApply {
        tx: TxRecord {
            txid,
            version: 1,
            locktime: 0,
            input_count: 1,
            output_count: 1,
        },
        inputs: vec![InputRecord {
            prev_txid: [0u8; 32],
            parent: rbitcoin_store::InputParent::Coinbase,
            sequence: u32::MAX,
            script_sig: vec![0x01],
            witness: vec![],
        }],
        outputs: vec![OutputRecord::unspent(50 * 100_000_000, vec![0x51])],
    }
}

/// The body is already stored and prune is on. An empty recommit must stay
/// Ok. `&&` vs `||` in `commit_class_a_only` notes that empty block against
/// the stored transaction list.
#[test]
fn empty_recommit_with_prune_skips_seqsigwit_note() {
    let (_dir, q) = tiny_query_labeled("empty-recommit-prune");
    let header = HeaderRecord {
        prev_fk: Fk::NULL,
        version: 1,
        timestamp: 1,
        bits: 1,
        nonce: 1,
        merkle_root: [1u8; 32],
        hash: [3u8; 32],
        size: 0,
        weight: 0,
    };
    let fk = q
        .commit_class_a_only(&header, &[one_coinbase()])
        .expect("first class A body");
    assert!(q.store().header_txs.has_body(fk).expect("body read"));
    q.set_prune_seqsigwit(true).expect("prune on");
    q.commit_class_a_only(&header, &[])
        .expect("empty recommit stays ok");
}
