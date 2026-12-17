//! Neighborhood pins for the shared regtest chain fixture.

use bitcoin::block::BlockHash;
use bitcoin::hashes::Hash;
use bitcoin::{Network, Target};
use rbitcoin_consensus::ChainParams;
use rbitcoin_test::open_mature_regtest_with_spend;
use rbitcoin_test::TestDatadir;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn regtest_but(edit: impl FnOnce(&mut ChainParams)) -> ChainParams {
    let mut params = ChainParams::regtest();
    edit(&mut params);
    params
}

fn open_panics(params: &ChainParams) -> bool {
    let dir = TestDatadir::new().unwrap();
    catch_unwind(AssertUnwindSafe(|| {
        open_mature_regtest_with_spend(dir.store_path(), params)
    }))
    .is_err()
}

#[test]
fn plain_regtest_spend_lands_at_height_102() {
    let dir = TestDatadir::new().unwrap();
    let (_query, chain) = open_mature_regtest_with_spend(dir.store_path(), &ChainParams::regtest());
    assert_eq!(chain.spend_height, 102, "spend is the block after maturity");
    assert_eq!(chain.tip_height(), 102, "tip is the spend block");
    assert_eq!(chain.blocks.len(), 103, "genesis through the spend block");
}

#[test]
fn a_mainnet_pow_limit_is_not_the_plain_pad() {
    let params = regtest_but(|params| {
        params.pow_limit = Target::MAX_ATTAINABLE_MAINNET;
    });
    assert!(
        open_panics(&params),
        "regtest headers miss a mainnet proof-of-work limit"
    );
}

#[test]
fn a_different_genesis_hash_is_not_the_plain_pad() {
    let params = regtest_but(|params| {
        params.genesis_hash = BlockHash::from_byte_array([0x11; 32]);
    });
    assert!(
        open_panics(&params),
        "the mined genesis hash is not the param hash"
    );
}

#[test]
fn a_mainnet_network_keeps_regtest_heights_and_is_not_the_plain_pad() {
    let params = regtest_but(|params| {
        params.network = Network::Bitcoin;
        params.csv_height_overlay = Some(1);
        params.segwit_height_overlay = Some(0);
        params.subsidy_halving_overlay = Some(150);
    });
    assert!(
        open_panics(&params),
        "mainnet genesis bits do not match the regtest genesis header"
    );
}

#[test]
fn a_one_block_subsidy_interval_is_not_the_plain_pad() {
    let params = regtest_but(|params| params.overlay_subsidy_halving_interval(1));
    assert!(
        open_panics(&params),
        "a 50 BTC coinbase misses the halved subsidy"
    );
}
