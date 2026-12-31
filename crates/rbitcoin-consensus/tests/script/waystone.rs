//! Comprehensive tests for `bip-waystone` (P2MR) and `bip-wayscript` (`0xc2`).
//!
//! No upstream Waystone/Wayscript JSON vectors exist yet, so these tests build
//! real transactions and signatures for all 7 defined key types (`0x01`, `0x02`,
//! `0x03`, `0x40`, `0x41`, `0x42`, `0x43`), unknown types, epoch-`0x01` sighash
//! rules, validation-weight boundaries, Merkle path / annex commitments, and the
//! large-element read/copy prohibition matrix.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Keypair, Message, Secp256k1, SecretKey};
use bitcoin::sighash::TapSighashType;
use bitcoin::taproot::TapLeafHash;
use bitcoin::transaction::Version;
use bitcoin::{Amount, OutPoint, Script, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Witness};
use rbitcoin_consensus::block::{
    JobPrevouts, JobTx, PinParts, ScriptCheckJob, ScriptVerifyFlags, SharedPrevout,
};
use rbitcoin_consensus::error::ConsensusError;
use rbitcoin_consensus::script::crypto::{leaf_path_hash, tap_combine, TapSpentHashes};
use rbitcoin_consensus::script::interpreter::{
    WAYSCRIPT_P521_VALIDATION_WEIGHT, WAYSCRIPT_SHRINCS_CONTEXT, WAY_KEY_SECP256K1,
    WAY_KEY_SECP521R1, WAY_KEY_SHRINCS,
};
use rbitcoin_consensus::script::p2mr::WAYSCRIPT_LEAF;
use rbitcoin_consensus::script::p2tr::{merkle_root, tapleaf_hash, TAPSCRIPT_LEAF};
use rbitcoin_consensus::script::verify_input;
use rbitcoin_primitives::sha256::Sha256Engine;

const WAY_KEY_ALL_HYBRID: u8 = WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1 | WAY_KEY_SHRINCS;

fn waystone_flags() -> ScriptVerifyFlags {
    ScriptVerifyFlags::unconfirmed(true)
}

fn secp_keypair() -> Keypair {
    Keypair::from_secret_key(&Secp256k1::new(), &SecretKey::from_slice(&[9; 32]).unwrap())
}

fn p521_seckey(tag: u8) -> [u8; 66] {
    let mut sk = [0u8; 66];
    sk[65] = tag;
    sk
}

/// Minimal BIP 363 stateful SHRINCS signer at depth 1 (`leaf_height = 254`,
/// 548-byte signatures) so Wayscript tests exercise real `0x40`/`0x41`/`0x42`/`0x43`
/// signatures against the shipped verifier.
struct TestShrincs {
    pk_seed: [u8; 16],
    sl_root: [u8; 16],
    sf_root: [u8; 16],
    leaf1_pk: [u8; 16],
    sk_seed: u8,
}

impl TestShrincs {
    fn new(sk_seed: u8) -> Self {
        let pk_seed = [sk_seed.wrapping_add(1); 16];
        let sl_root = [sk_seed.wrapping_add(2); 16];
        let s = Self {
            pk_seed,
            sl_root,
            sf_root: [0; 16],
            leaf1_pk: [0; 16],
            sk_seed,
        };
        let leaf0_pk = s.wots_pk(0);
        let leaf1_pk = s.wots_pk(1);
        let parent_addr = Self::address(255, 0, 18, [0; 3]);
        let sf_root = s.tweak_hash(&[&parent_addr, &leaf0_pk, &leaf1_pk]);
        Self {
            sf_root,
            leaf1_pk,
            ..s
        }
    }

    fn pubkey(&self) -> [u8; 48] {
        let mut pk = [0u8; 48];
        pk[..16].copy_from_slice(&self.pk_seed);
        pk[16..32].copy_from_slice(&self.sl_root);
        pk[32..].copy_from_slice(&self.sf_root);
        pk
    }

    fn address(height: u8, index: u64, kind: u8, words: [u32; 3]) -> [u8; 22] {
        let mut out = [0u8; 22];
        out[0] = height;
        out[1..9].copy_from_slice(&index.to_be_bytes());
        out[9] = kind;
        out[10..14].copy_from_slice(&words[0].to_be_bytes());
        out[14..18].copy_from_slice(&words[1].to_be_bytes());
        out[18..22].copy_from_slice(&words[2].to_be_bytes());
        out
    }

    fn sha256(parts: &[&[u8]]) -> [u8; 32] {
        let mut eng = Sha256Engine::new();
        for p in parts {
            eng.input(p);
        }
        eng.finish()
    }

    fn tweak_hash(&self, parts: &[&[u8]]) -> [u8; 16] {
        let mut eng = Sha256Engine::new();
        eng.input(&self.pk_seed);
        eng.input(&[0u8; 64 - 16]);
        for p in parts {
            eng.input(p);
        }
        let mut out = [0u8; 16];
        out.copy_from_slice(&eng.finish()[..16]);
        out
    }

    fn chain_sk(&self, leaf_index: u64, chain: u32) -> [u8; 16] {
        let h = Self::sha256(&[
            &[self.sk_seed],
            &leaf_index.to_be_bytes(),
            &chain.to_be_bytes(),
        ]);
        let mut out = [0u8; 16];
        out.copy_from_slice(&h[..16]);
        out
    }

    fn wots_pk(&self, leaf_index: u64) -> [u8; 16] {
        let mut tips = Vec::with_capacity(32 * 16);
        for chain in 0..32u32 {
            let mut link = self.chain_sk(leaf_index, chain);
            for step in 0..15u32 {
                let addr = Self::address(254, leaf_index, 16, [0, chain, step]);
                link = self.tweak_hash(&[&addr, &link]);
            }
            tips.extend_from_slice(&link);
        }
        let pk_addr = Self::address(254, leaf_index, 17, [0; 3]);
        self.tweak_hash(&[&pk_addr, &tips])
    }

    fn nibbles(bytes: &[u8; 16]) -> [u32; 32] {
        let mut out = [0u32; 32];
        for (i, &b) in bytes.iter().enumerate() {
            out[2 * i] = u32::from(b >> 4);
            out[2 * i + 1] = u32::from(b & 0x0f);
        }
        out
    }

    fn sign(&self, msg: &[u8; 32], ctx: &[u8]) -> Vec<u8> {
        let leaf_height: u8 = 254;
        let leaf_index: u64 = 0;
        let r_full = Self::sha256(&[&[self.sk_seed, 0xaa], msg]);
        let r = &r_full[..16];
        let mut leaf = [0u8; 9];
        leaf[0] = leaf_height;
        leaf[1..].copy_from_slice(&leaf_index.to_be_bytes());
        let ctx_len = [ctx.len() as u8];
        let inner = Self::sha256(&[
            r,
            &self.pk_seed,
            &self.sf_root,
            &leaf,
            &[0],
            &ctx_len,
            ctx,
            &self.sl_root,
            msg,
        ]);
        let digest = Self::sha256(&[r, &self.pk_seed, &inner, &leaf]);
        let grind = Self::address(leaf_height, leaf_index, 22, [0; 3]);
        let (counter, indexes) = (0u16..)
            .find_map(|c| {
                let c_be = c.to_be_bytes();
                let mapped = self.tweak_hash(&[&grind[..10], &digest, &[0; 8], &c_be]);
                let idx = Self::nibbles(&mapped);
                (idx.iter().sum::<u32>() == 240).then_some((c_be, idx))
            })
            .expect("WOTS+C counter");
        let mut sig = Vec::with_capacity(548);
        sig.push(leaf_height);
        sig.extend_from_slice(r);
        sig.push(leaf_index as u8);
        sig.extend_from_slice(&counter);
        for (chain, &steps) in indexes.iter().enumerate() {
            let mut link = self.chain_sk(leaf_index, chain as u32);
            for step in 0..steps {
                let addr = Self::address(leaf_height, leaf_index, 16, [0, chain as u32, step]);
                link = self.tweak_hash(&[&addr, &link]);
            }
            sig.extend_from_slice(&link);
        }
        sig.extend_from_slice(&self.leaf1_pk);
        assert_eq!(sig.len(), 548);
        sig
    }
}

fn push_bytes(script: &mut Vec<u8>, data: &[u8]) {
    if data.is_empty() {
        script.push(0x00);
    } else if data.len() <= 75 {
        script.push(data.len() as u8);
        script.extend_from_slice(data);
    } else if data.len() <= 255 {
        script.push(0x4c);
        script.push(data.len() as u8);
        script.extend_from_slice(data);
    } else {
        script.push(0x4d);
        script.extend_from_slice(&(data.len() as u16).to_le_bytes());
        script.extend_from_slice(data);
    }
}

fn p2mr_spk_from_root(root: [u8; 32]) -> ScriptBuf {
    let mut spk = vec![0x52, 0x20];
    spk.extend_from_slice(&root);
    ScriptBuf::from(spk)
}

fn p2mr_single_leaf(leaf: u8, script: &[u8]) -> (TxOut, Vec<u8>, TapLeafHash) {
    let lh = tapleaf_hash(leaf, Script::from_bytes(script));
    let out = TxOut {
        value: Amount::from_sat(100_000),
        script_pubkey: p2mr_spk_from_root(lh.to_byte_array()),
    };
    (out, vec![leaf], lh)
}

fn make_tx(witness: Witness, n_outputs: usize) -> Transaction {
    Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::null(),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness,
        }],
        output: (0..n_outputs)
            .map(|i| TxOut {
                value: Amount::from_sat(10_000 + i as u64),
                script_pubkey: ScriptBuf::from(vec![0x51]),
            })
            .collect(),
    }
}

fn verify_one(tx: Transaction, prevouts: Vec<TxOut>, index: usize) -> Result<(), ConsensusError> {
    let job = ScriptCheckJob::try_new(prevouts, tx, waystone_flags()).expect("job");
    let i = job.inputs().nth(index).expect("input index");
    let (value, spk) = job.prevout_parts(i).expect("prevout");
    verify_input(
        &job,
        i,
        &job.tx,
        &mut None,
        job.pre().expect("precompute"),
        &TapSpentHashes::default(),
        Amount::from_sat(value),
        spk,
    )
}

fn assert_script_err(res: Result<(), ConsensusError>, want: &str) {
    match res {
        Err(ConsensusError::Script(m)) => {
            assert_eq!(m.split(" txid=").next().unwrap_or_default(), want, "{m}");
        }
        other => panic!("expected script error {want:?}, got {other:?}"),
    }
}

#[allow(clippy::too_many_arguments)]
fn wayscript_sighash(
    tx: &Transaction,
    prevouts: &[TxOut],
    input_index: usize,
    leaf_hash: TapLeafHash,
    merkle_path: &[u8],
    pubkey: &[u8],
    hash_type: TapSighashType,
    codesep_pos: u32,
    annex: Option<&[u8]>,
) -> [u8; 32] {
    let job = ScriptCheckJob::try_new(prevouts.to_vec(), tx.clone(), waystone_flags()).unwrap();
    let spent = TapSpentHashes::default();
    let idx = job.inputs().nth(input_index).unwrap();
    let lph = leaf_path_hash(leaf_hash, merkle_path);
    let exec = rbitcoin_consensus::script::crypto::TapscriptExecData::new_wayscript(
        &job,
        idx,
        &spent,
        leaf_hash,
        lph,
        prevouts[input_index].value.to_sat(),
        prevouts[input_index].script_pubkey.as_bytes(),
        annex,
    );
    exec.wayscript_signature_hash(hash_type, codesep_pos, pubkey)
        .expect("wayscript sighash")
}

fn build_key(key_type: u8, kp256: &Keypair, p521_sk: &[u8; 66], shrincs: &TestShrincs) -> Vec<u8> {
    let mut pk = vec![key_type];
    if key_type & WAY_KEY_SECP256K1 != 0 {
        pk.extend_from_slice(&kp256.x_only_public_key().0.serialize());
    }
    if key_type & WAY_KEY_SECP521R1 != 0 {
        pk.extend_from_slice(&rbitcoin_p521::pubkey_from_seckey(p521_sk).unwrap());
    }
    if key_type & WAY_KEY_SHRINCS != 0 {
        pk.extend_from_slice(&shrincs.pubkey());
    }
    pk
}

fn sign_key(
    key_type: u8,
    mut msg: [u8; 32],
    ht: TapSighashType,
    kp256: &Keypair,
    p521_sk: &[u8; 66],
    shrincs: &TestShrincs,
) -> Vec<u8> {
    let mut sig = Vec::new();
    let mut rem = usize::from(key_type & WAY_KEY_SECP256K1 != 0)
        + usize::from(key_type & WAY_KEY_SECP521R1 != 0)
        + usize::from(key_type & WAY_KEY_SHRINCS != 0);
    if key_type & WAY_KEY_SECP256K1 != 0 {
        let s = Secp256k1::new()
            .sign_schnorr_no_aux_rand(&Message::from_digest(msg), kp256)
            .as_ref()
            .to_vec();
        sig.extend_from_slice(&s);
        rem -= 1;
        if rem > 0 {
            msg = tap_combine(&msg, &s);
        }
    }
    if key_type & WAY_KEY_SECP521R1 != 0 {
        let s = rbitcoin_p521::sign(p521_sk, &msg, None).unwrap();
        sig.extend_from_slice(&s);
        rem -= 1;
        if rem > 0 {
            msg = tap_combine(&msg, &s);
        }
    }
    if key_type & WAY_KEY_SHRINCS != 0 {
        let s = shrincs.sign(&msg, WAYSCRIPT_SHRINCS_CONTEXT);
        sig.extend_from_slice(&s);
    }
    sig.push(ht as u8);
    sig
}

#[test]
fn all_seven_defined_key_types_and_hybrids_verify_and_reject_tampering() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(7);
    let shrincs = TestShrincs::new(13);

    for key_type in [
        WAY_KEY_SECP256K1,
        WAY_KEY_SECP521R1,
        WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1,
        WAY_KEY_SHRINCS,
        WAY_KEY_SECP256K1 | WAY_KEY_SHRINCS,
        WAY_KEY_SECP521R1 | WAY_KEY_SHRINCS,
        WAY_KEY_ALL_HYBRID,
    ] {
        let pk = build_key(key_type, &kp256, &p521_sk, &shrincs);
        let mut script = Vec::new();
        push_bytes(&mut script, &pk);
        script.push(0xac); // OP_CHECKSIG
        let (out, control, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
        let base_tx = make_tx(Witness::new(), 1);
        let msg = wayscript_sighash(
            &base_tx,
            std::slice::from_ref(&out),
            0,
            lh,
            &[],
            &pk,
            TapSighashType::All,
            u32::MAX,
            None,
        );
        let sig = sign_key(
            key_type,
            msg,
            TapSighashType::All,
            &kp256,
            &p521_sk,
            &shrincs,
        );
        let tx = make_tx(
            Witness::from_slice(&[sig.clone(), script.clone(), control.clone()]),
            1,
        );
        verify_one(tx, vec![out.clone()], 0)
            .unwrap_or_else(|e| panic!("key type {key_type:#x} failed: {e}"));

        // Flip each component's last signature byte and verify rejection.
        let mut off = 0usize;
        if key_type & WAY_KEY_SECP256K1 != 0 {
            let mut bad = sig.clone();
            bad[off + 63] ^= 1;
            let tx = make_tx(
                Witness::from_slice(&[bad, script.clone(), control.clone()]),
                1,
            );
            assert_script_err(
                verify_one(tx, vec![out.clone()], 0),
                "tapscript CHECKSIG failed",
            );
            off += 64;
        }
        if key_type & WAY_KEY_SECP521R1 != 0 {
            let mut bad = sig.clone();
            bad[off + 130] ^= 1;
            let tx = make_tx(
                Witness::from_slice(&[bad, script.clone(), control.clone()]),
                1,
            );
            assert_script_err(verify_one(tx, vec![out.clone()], 0), "P521_SIG");
            off += 131;
        }
        if key_type & WAY_KEY_SHRINCS != 0 {
            let mut bad = sig.clone();
            let last = bad.len() - 2;
            bad[last] ^= 1;
            assert!(last >= off);
            let tx = make_tx(
                Witness::from_slice(&[bad, script.clone(), control.clone()]),
                1,
            );
            assert_script_err(verify_one(tx, vec![out.clone()], 0), "SHRINCS_SIG");
        }
    }
}

#[test]
fn wayscript_rejects_omitted_or_zero_hash_type_and_bad_sizes_and_allows_unknown_types() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(3);
    let shrincs = TestShrincs::new(21);

    // Standalone 0x01 secp256k1 requires explicit hash type byte (0x00 and omitted fail).
    let pk = build_key(WAY_KEY_SECP256K1, &kp256, &p521_sk, &shrincs);
    let mut script = Vec::new();
    push_bytes(&mut script, &pk);
    script.push(0xac);
    let (out, control, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    let base_tx = make_tx(Witness::new(), 1);
    let msg_all = wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh,
        &[],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let raw_all = sign_key(
        WAY_KEY_SECP256K1,
        msg_all,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    // Omitted hash type byte (64 bytes).
    let tx = make_tx(
        Witness::from_slice(&[raw_all[..64].to_vec(), script.clone(), control.clone()]),
        1,
    );
    assert!(verify_one(tx, vec![out.clone()], 0).is_err());
    // Explicit 0x00.
    let mut zero_ht = raw_all[..64].to_vec();
    zero_ht.push(0x00);
    let tx = make_tx(
        Witness::from_slice(&[zero_ht, script.clone(), control.clone()]),
        1,
    );
    assert_script_err(
        verify_one(tx, vec![out.clone()], 0),
        "WAYSCRIPT_SIG_HASHTYPE",
    );
    // SIGHASH_SINGLE with no matching output.
    let mut single_sig = raw_all[..64].to_vec();
    single_sig.push(TapSighashType::Single as u8);
    let tx = make_tx(
        Witness::from_slice(&[single_sig, script.clone(), control.clone()]),
        0,
    );
    assert_script_err(
        verify_one(tx, vec![out.clone()], 0),
        "WAYSCRIPT_SIG_HASHTYPE",
    );
    // Extra byte on fixed-size key type.
    let mut long_sig = raw_all.clone();
    long_sig.push(TapSighashType::All as u8);
    let tx = make_tx(
        Witness::from_slice(&[long_sig, script.clone(), control.clone()]),
        1,
    );
    assert_script_err(verify_one(tx, vec![out.clone()], 0), "WAYSCRIPT_SIG_SIZE");
    // Short malformed SHRINCS hybrid sig must fail cleanly without underflow.
    let hyb_pk = build_key(WAY_KEY_ALL_HYBRID, &kp256, &p521_sk, &shrincs);
    let mut hyb_script = Vec::new();
    push_bytes(&mut hyb_script, &hyb_pk);
    hyb_script.push(0xac);
    let (h_out, h_control, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &hyb_script);
    let tx = make_tx(Witness::from_slice(&[vec![0x01], hyb_script, h_control]), 1);
    assert_script_err(verify_one(tx, vec![h_out], 0), "WAYSCRIPT_SIG_SIZE");

    // Wrong key_data length for defined type fails on non-empty sig, passes on empty sig.
    let mut bad_pk = vec![WAY_KEY_SECP256K1; 10];
    bad_pk[0] = WAY_KEY_SECP256K1;
    let mut bad_pk_script = Vec::new();
    push_bytes(&mut bad_pk_script, &bad_pk);
    bad_pk_script.push(0xac);
    let (bp_out, bp_control, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &bad_pk_script);
    let tx = make_tx(
        Witness::from_slice(&[vec![0x01; 65], bad_pk_script.clone(), bp_control.clone()]),
        1,
    );
    assert_script_err(
        verify_one(tx, vec![bp_out.clone()], 0),
        "WAYSCRIPT_PUBKEY_SIZE",
    );
    let tx_empty = make_tx(Witness::from_slice(&[vec![], bad_pk_script, bp_control]), 1);
    assert_script_err(verify_one(tx_empty, vec![bp_out], 0), "script false");

    // Unknown key types (0x00, 0x04, 0x05, 0x80) pass with any non-empty sig and cost 0.
    for unk in [0x00u8, 0x04, 0x05, 0x80] {
        let mut s = vec![0x02, unk, 0xaa];
        s.push(0xac);
        let (u_out, u_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s);
        let tx = make_tx(Witness::from_slice(&[vec![0xff], s, u_ctrl]), 1);
        verify_one(tx, vec![u_out], 0).unwrap_or_else(|e| panic!("unknown {unk:#x}: {e}"));
    }

    // Two hybrid keys sharing their first component key cannot swap the first component sig.
    let pk_a = build_key(
        WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let pk_b = build_key(
        WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1,
        &kp256,
        &p521_seckey(8),
        &shrincs,
    );
    let mut s_ab = Vec::new();
    push_bytes(&mut s_ab, &pk_b);
    s_ab.push(0xac);
    let (ab_out, ab_ctrl, ab_lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s_ab);
    let msg_a = wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&ab_out),
        0,
        ab_lh,
        &[],
        &pk_a,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let msg_b = wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&ab_out),
        0,
        ab_lh,
        &[],
        &pk_b,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    assert_ne!(msg_a, msg_b);
    let sig_a = sign_key(
        WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1,
        msg_a,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let mut forged = sig_a[..64].to_vec();
    let msg_b2 = tap_combine(&msg_b, &forged);
    forged.extend_from_slice(&rbitcoin_p521::sign(&p521_seckey(8), &msg_b2, None).unwrap());
    forged.push(TapSighashType::All as u8);
    let tx = make_tx(Witness::from_slice(&[forged, s_ab, ab_ctrl]), 1);
    assert_script_err(verify_one(tx, vec![ab_out], 0), "tapscript CHECKSIG failed");
}

#[test]
fn leaf_path_hash_binds_depth_and_sha_annexes_binds_only_p2mr_inputs() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(5);
    let shrincs = TestShrincs::new(31);
    let pk = build_key(WAY_KEY_SECP256K1, &kp256, &p521_sk, &shrincs);
    let mut script = Vec::new();
    push_bytes(&mut script, &pk);
    script.push(0xac);
    let lh = tapleaf_hash(WAYSCRIPT_LEAF, Script::from_bytes(&script));
    let sib = [0x44u8; 32];
    // Tree with `lh` at depth 1 (left) and depth 2 (right->left).
    let branch_d2 = merkle_root(lh, &sib).to_byte_array();
    let root = merkle_root(lh, &branch_d2).to_byte_array();
    let out = TxOut {
        value: Amount::from_sat(100_000),
        script_pubkey: p2mr_spk_from_root(root),
    };
    let mut path_d1 = vec![WAYSCRIPT_LEAF];
    path_d1.extend_from_slice(&branch_d2);
    let mut path_d2 = vec![WAYSCRIPT_LEAF];
    path_d2.extend_from_slice(&sib);
    path_d2.extend_from_slice(lh.as_byte_array());

    let base_tx = make_tx(Witness::new(), 1);
    let msg_d1 = wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh,
        &path_d1[1..],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let sig_d1 = sign_key(
        WAY_KEY_SECP256K1,
        msg_d1,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    verify_one(
        make_tx(
            Witness::from_slice(&[sig_d1.clone(), script.clone(), path_d1]),
            1,
        ),
        vec![out.clone()],
        0,
    )
    .expect("depth 1 valid");
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[sig_d1, script.clone(), path_d2]), 1),
            vec![out.clone()],
            0,
        ),
        "tapscript CHECKSIG failed",
    );

    // Multi-input annex test: input 0 is Wayscript P2MR, input 1 is undefined P2MR (0xc3),
    // input 2 is P2A, input 3 is P2TR.
    let (in0_out, in0_ctrl, in0_lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    let (in1_out, in1_ctrl, _) = p2mr_single_leaf(0xc3, &[0x00]); // undefined leaf
    let p2a_out = TxOut {
        value: Amount::from_sat(1000),
        script_pubkey: ScriptBuf::from(rbitcoin_primitives::P2A_SCRIPT.to_vec()),
    };
    let p2tr_out = TxOut {
        value: Amount::from_sat(1000),
        script_pubkey: ScriptBuf::from([&[0x51, 0x20][..], &[0x22; 32]].concat()),
    };
    let prevouts = vec![in0_out, in1_out, p2a_out, p2tr_out];
    let mk_multi = |annex1: Option<&[u8]>, p2a_wit: &[u8], p2tr_wit: &[u8]| {
        let mut w1 = vec![vec![0x00], in1_ctrl.clone()];
        if let Some(a) = annex1 {
            w1.push(a.to_vec());
        }
        Transaction {
            version: Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![
                TxIn {
                    previous_output: OutPoint::null(),
                    script_sig: ScriptBuf::new(),
                    sequence: Sequence::MAX,
                    witness: Witness::new(),
                },
                TxIn {
                    previous_output: OutPoint::null(),
                    script_sig: ScriptBuf::new(),
                    sequence: Sequence::MAX,
                    witness: Witness::from_slice(&w1),
                },
                TxIn {
                    previous_output: OutPoint::null(),
                    script_sig: ScriptBuf::new(),
                    sequence: Sequence::MAX,
                    witness: Witness::from_slice(&[vec![], p2a_wit.to_vec()]),
                },
                TxIn {
                    previous_output: OutPoint::null(),
                    script_sig: ScriptBuf::new(),
                    sequence: Sequence::MAX,
                    witness: Witness::from_slice(&[vec![], p2tr_wit.to_vec()]),
                },
            ],
            output: vec![TxOut {
                value: Amount::from_sat(50_000),
                script_pubkey: ScriptBuf::from(vec![0x51]),
            }],
        }
    };
    let tx_no_annex = mk_multi(None, &[0x50], &[0x50]);
    let tx_single_50 = mk_multi(Some(&[0x50]), &[0x50], &[0x50]);
    let tx_other_non_p2mr = mk_multi(None, &[0x50, 0x99], &[0x50, 0x88]);

    let sh_all_none = wayscript_sighash(
        &tx_no_annex,
        &prevouts,
        0,
        in0_lh,
        &[],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let sh_all_50 = wayscript_sighash(
        &tx_single_50,
        &prevouts,
        0,
        in0_lh,
        &[],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let sh_all_other = wayscript_sighash(
        &tx_other_non_p2mr,
        &prevouts,
        0,
        in0_lh,
        &[],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    // Changing another P2MR input's annex (even undefined 0xc3, single byte 0x50) changes SIGHASH_ALL.
    assert_ne!(sh_all_none, sh_all_50);
    // Changing P2A or P2TR annex-looking witness items does NOT change SIGHASH_ALL.
    assert_eq!(sh_all_none, sh_all_other);

    // With ANYONECANPAY, another P2MR input's annex does NOT change the sighash.
    let sh_acp_none = wayscript_sighash(
        &tx_no_annex,
        &prevouts,
        0,
        in0_lh,
        &[],
        &pk,
        TapSighashType::AllPlusAnyoneCanPay,
        u32::MAX,
        None,
    );
    let sh_acp_50 = wayscript_sighash(
        &tx_single_50,
        &prevouts,
        0,
        in0_lh,
        &[],
        &pk,
        TapSighashType::AllPlusAnyoneCanPay,
        u32::MAX,
        None,
    );
    assert_eq!(sh_acp_none, sh_acp_50);
    let sig_acp = sign_key(
        WAY_KEY_SECP256K1,
        sh_acp_none,
        TapSighashType::AllPlusAnyoneCanPay,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let mut tx_acp_run = tx_single_50;
    tx_acp_run.input[0].witness = Witness::from_slice(&[sig_acp, script, in0_ctrl]);
    verify_one(tx_acp_run, prevouts, 0).expect("ACP ignores other P2MR input annex");
}

#[test]
fn large_element_matrix_enforces_read_and_copy_ban_and_push_cap() {
    let run = |script: &[u8], init: Vec<Vec<u8>>| {
        let (out, ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, script);
        let mut items = init;
        items.push(script.to_vec());
        items.push(ctrl);
        verify_one(make_tx(Witness::from_slice(&items), 1), vec![out], 0)
    };
    let large = vec![0x01u8; 521];
    let large_falsy = vec![0x00u8; 521];
    let small = vec![0x01u8];

    // Script push > 520 fails even inside an unexecuted branch.
    let mut unexec_push = vec![0x00, 0x63];
    push_bytes(&mut unexec_push, &large);
    unexec_push.extend_from_slice(&[0x68, 0x51]);
    assert_script_err(run(&unexec_push, vec![]), "push too large");

    // 6000-byte initial witness element passes final cleanstack truth check; 6001 fails.
    run(&[0x61], vec![vec![0x01; 6000]]).expect("6000B cleanstack");
    assert_script_err(run(&[0x61], vec![vec![0x01; 6001]]), "PUSH_SIZE");

    // Allowed ops on large elements.
    run(&[0x75, 0x51], vec![large.clone()]).expect("OP_DROP");
    run(&[0x6d, 0x51], vec![large.clone(), large.clone()]).expect("OP_2DROP");
    run(&[0x77], vec![large.clone(), small.clone()]).expect("OP_NIP");
    run(&[0x7c, 0x75], vec![large.clone(), small.clone()]).expect("OP_SWAP");
    run(
        &[0x72, 0x6d, 0x75],
        vec![large.clone(), large.clone(), small.clone(), small.clone()],
    )
    .expect("OP_2SWAP");
    run(
        &[0x7b, 0x75, 0x75],
        vec![large.clone(), small.clone(), small.clone()],
    )
    .expect("OP_ROT");
    run(
        &[0x71, 0x6d, 0x6d, 0x6d, 0x51],
        vec![
            large.clone(),
            large.clone(),
            small.clone(),
            small.clone(),
            small.clone(),
            small.clone(),
        ],
    )
    .expect("OP_2ROT");
    run(&[0x6b, 0x6c, 0x75, 0x51], vec![large.clone()]).expect("TOALT/FROMALT");
    run(&[0x74, 0x7c, 0x75], vec![large.clone()]).expect("OP_DEPTH");
    run(&[0x82, 0x7c, 0x75], vec![large.clone()]).expect("OP_SIZE");
    run(&[0x51, 0x7a, 0x75], vec![large.clone(), small.clone()]).expect("OP_ROLL");
    // Partial ops where the LARGE item is in an allowed position.
    run(&[0x7d, 0x75, 0x75], vec![large.clone(), small.clone()]).expect("OP_TUCK small top");
    run(&[0x78, 0x75, 0x75], vec![small.clone(), large.clone()]).expect("OP_OVER large top");
    run(
        &[0x70, 0x6d, 0x6d, 0x6d, 0x51],
        vec![small.clone(), small.clone(), large.clone(), large.clone()],
    )
    .expect("OP_2OVER large top two");

    // Disallowed ops on large elements.
    type BannedCase<'a> = (&'a str, &'a [u8], Vec<Vec<u8>>);
    let banned: [BannedCase<'_>; 17] = [
        ("OP_VERIFY", &[0x69], vec![large.clone()]),
        ("OP_DUP", &[0x76], vec![large.clone()]),
        ("OP_2DUP", &[0x6e], vec![small.clone(), large.clone()]),
        (
            "OP_3DUP",
            &[0x6f],
            vec![large.clone(), small.clone(), small.clone()],
        ),
        ("OP_IFDUP true", &[0x73], vec![large.clone()]),
        ("OP_IFDUP false", &[0x73], vec![large_falsy]),
        (
            "OP_TUCK large top",
            &[0x7d],
            vec![small.clone(), large.clone()],
        ),
        (
            "OP_OVER large 2nd",
            &[0x78],
            vec![large.clone(), small.clone()],
        ),
        (
            "OP_2OVER large 3rd",
            &[0x70],
            vec![small.clone(), large.clone(), small.clone(), small.clone()],
        ),
        (
            "OP_2OVER large 4th",
            &[0x70],
            vec![large.clone(), small.clone(), small.clone(), small.clone()],
        ),
        ("OP_PICK large", &[0x00, 0x79], vec![large.clone()]),
        ("OP_EQUAL", &[0x87], vec![large.clone(), small.clone()]),
        ("OP_EQUALVERIFY", &[0x88], vec![small, large.clone()]),
        ("OP_RIPEMD160", &[0xa6], vec![large.clone()]),
        ("OP_SHA1", &[0xa7], vec![large.clone()]),
        ("OP_SHA256", &[0xa8], vec![large.clone()]),
        ("OP_HASH160", &[0xa9], vec![large.clone()]),
    ];
    for (name, script, init) in banned {
        assert_script_err(run(script, init), "WAYSCRIPT_LARGE_ELEMENT");
        let _ = name;
    }
    assert_script_err(run(&[0xaa], vec![large.clone()]), "WAYSCRIPT_LARGE_ELEMENT");
    assert_script_err(run(&[0x63, 0x51, 0x68], vec![large]), "MINIMALIF");
}

struct PinOnce {
    out: TxOut,
    calls: AtomicUsize,
}

impl PinParts for PinOnce {
    fn parts(&self, _vout: u32) -> Option<(u64, &[u8])> {
        (self.calls.fetch_add(1, Ordering::Relaxed) == 0)
            .then(|| (self.out.value.to_sat(), self.out.script_pubkey.as_bytes()))
    }
}

#[test]
fn wayscript_preserves_internal_errors_from_prevout_lookup() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(11);
    let shrincs = TestShrincs::new(41);
    let pk = build_key(WAY_KEY_SECP521R1, &kp256, &p521_sk, &shrincs);
    let mut script = Vec::new();
    push_bytes(&mut script, &pk);
    script.push(0xac);
    let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    let base_tx = make_tx(Witness::new(), 1);
    let msg = wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh,
        &[],
        &pk,
        TapSighashType::All,
        u32::MAX,
        None,
    );
    let sig = sign_key(
        WAY_KEY_SECP521R1,
        msg,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let tx = make_tx(Witness::from_slice(&[sig, script, ctrl]), 1);
    let pin = PinOnce {
        out,
        calls: AtomicUsize::new(0),
    };
    let job = ScriptCheckJob::try_from_parts(
        tx.compute_txid().to_byte_array(),
        JobPrevouts::Shared(vec![SharedPrevout::Pinned {
            outs: Arc::new(pin),
            vout: 0,
        }]),
        JobTx::owned(tx),
        waystone_flags(),
    )
    .expect("job");
    assert!(matches!(
        rbitcoin_consensus::script::verify_job_all_inputs(&job),
        Err(ConsensusError::Internal(_))
    ));
}

#[test]
fn wayscript_p521_weight_is_131_with_no_offset() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(17);
    let shrincs = TestShrincs::new(51);
    let pk = build_key(WAY_KEY_SECP521R1, &kp256, &p521_sk, &shrincs);
    let mut script = Vec::new();
    for i in 0..3 {
        if i < 2 {
            script.push(0x76); // OP_DUP (allowed on 132B sig)
        }
        push_bytes(&mut script, &pk);
        script.push(if i < 2 { 0xad } else { 0xac });
    }
    let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    let need_witness = (3 * WAYSCRIPT_P521_VALIDATION_WEIGHT) as usize; // 393
    let base_len = bitcoin::consensus::encode::serialize(&Witness::from_slice(&[
        vec![0u8; 132],
        script.clone(),
        ctrl.clone(),
    ]))
    .len();
    assert!(base_len <= need_witness, "{base_len} <= {need_witness}");
    // Pad the witness with a 0x50-prefixed annex to hit exact serialized lengths.
    let run_at = |target: usize| {
        let annex_total = target - base_len;
        let annex = vec![0x50u8; annex_total - 1];
        let mut tx = make_tx(
            Witness::from_slice(&[vec![0u8; 132], script.clone(), ctrl.clone(), annex.clone()]),
            1,
        );
        let msg = wayscript_sighash(
            &tx,
            std::slice::from_ref(&out),
            0,
            lh,
            &[],
            &pk,
            TapSighashType::All,
            u32::MAX,
            Some(&annex),
        );
        let sig = sign_key(
            WAY_KEY_SECP521R1,
            msg,
            TapSighashType::All,
            &kp256,
            &p521_sk,
            &shrincs,
        );
        tx.input[0].witness = Witness::from_slice(&[sig, script.clone(), ctrl.clone(), annex]);
        assert_eq!(
            bitcoin::consensus::encode::serialize(&tx.input[0].witness).len(),
            target
        );
        verify_one(tx, vec![out.clone()], 0)
    };
    run_at(need_witness).expect("exact budget 393 passes");
    assert_script_err(run_at(need_witness - 1), "tapscript validation weight");
}

#[test]
fn p2mr_and_p2tr_leaf_versions_are_isolated() {
    let script = [0x00]; // OP_0 -> script false if executed
    let (p2mr_c0, ctrl_c0, _) = p2mr_single_leaf(TAPSCRIPT_LEAF, &script);
    verify_one(
        make_tx(Witness::from_slice(&[vec![], script.to_vec(), ctrl_c0]), 1),
        vec![p2mr_c0],
        0,
    )
    .expect("P2MR 0xc0 is undefined");

    let (p2mr_c3, ctrl_c3, _) = p2mr_single_leaf(0xc3, &script);
    verify_one(
        make_tx(Witness::from_slice(&[vec![], script.to_vec(), ctrl_c3]), 1),
        vec![p2mr_c3],
        0,
    )
    .expect("P2MR 0xc3 (odd) is undefined");

    let (p2mr_c2, ctrl_c2, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[script.to_vec(), ctrl_c2]), 1),
            vec![p2mr_c2],
            0,
        ),
        "script false",
    );
}
