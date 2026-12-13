//! While catch-up holds the chain, only the IBD engine connects blocks.

use bitcoin::Block;
use rbitcoin_net::chain::{tiny_regtest_hub_labeled, AcceptOutcome, ChainHub};
use rbitcoin_net::error::NetError;

fn child(hub: &ChainHub, height: u32) -> Block {
    let tip = hub.tip_header().expect("tip header");
    rbitcoin_consensus::mine_empty_regtest(tip.block_hash(), tip.time + 1, height)
}

#[test]
fn catch_up_lease_refuses_tip_connects_until_dropped() {
    let (_dir, hub) = tiny_regtest_hub_labeled("lease-refuse");
    let lease = hub.begin_catch_up();
    // IBD connects genesis itself after taking the lease.
    hub.ensure_genesis().unwrap();
    let b1 = child(&hub, 1);

    let refused = |r: Result<AcceptOutcome, NetError>| {
        assert!(
            matches!(r, Err(NetError::CatchUpOwnsChain)),
            "catch-up owns the chain: {r:?}"
        );
    };
    refused(hub.accept_block(b1.clone()));
    refused(hub.accept_received_block(b1.clone()));
    refused(hub.accept_branch(&[std::sync::Arc::new(b1.clone())]));
    assert_eq!(hub.tip_height(), Some(0));

    drop(lease);
    assert!(matches!(
        hub.accept_block(b1),
        Ok(AcceptOutcome::Accepted { height: 1 })
    ));
}

#[test]
fn catch_up_lease_keeps_the_engine_rewind() {
    let (_dir, hub) = tiny_regtest_hub_labeled("lease-rewind");
    hub.ensure_genesis().unwrap();
    let b1 = child(&hub, 1);
    let b1_hash = b1.block_hash();
    hub.accept_block(b1).unwrap();

    let _lease = hub.begin_catch_up();
    assert!(hub.try_rewind_to_height_at(0, (1, b1_hash)).unwrap());
    assert_eq!(hub.tip_height(), Some(0));
}
