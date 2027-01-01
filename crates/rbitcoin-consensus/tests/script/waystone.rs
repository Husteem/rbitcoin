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
    WAYSCRIPT_P521_VALIDATION_WEIGHT, WAY_KEY_SECP256K1, WAY_KEY_SECP521R1, WAY_KEY_SHRINCS,
};
use rbitcoin_consensus::script::p2mr::WAYSCRIPT_LEAF;
use rbitcoin_consensus::script::p2tr::{merkle_root, tapleaf_hash, TAPSCRIPT_LEAF};
use rbitcoin_consensus::script::verify_input;
use rbitcoin_primitives::sha256::Sha256Engine;

const WAY_KEY_ALL_HYBRID: u8 = WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1 | WAY_KEY_SHRINCS;
const REF_SHRINCS_CTX: &[u8] = b"bitcoin0";

/// Independent literal-byte tagged hash using plain SHA-256 (does not call
/// production `leaf_path_hash`, `tap_combine`, or `wayscript_signature_hash`).
fn ref_tagged_hash(tag: &str, msg: &[u8]) -> [u8; 32] {
    let mut t = Sha256Engine::new();
    t.input(tag.as_bytes());
    let tag_hash = t.finish();
    let mut h = Sha256Engine::new();
    h.input(&tag_hash);
    h.input(&tag_hash);
    h.input(msg);
    h.finish()
}

fn ref_compact_size(n: usize) -> Vec<u8> {
    if n < 0xfd {
        vec![n as u8]
    } else if n <= 0xffff {
        let mut v = vec![0xfd];
        v.extend_from_slice(&(n as u16).to_le_bytes());
        v
    } else if n <= 0xffff_ffff {
        let mut v = vec![0xfe];
        v.extend_from_slice(&(n as u32).to_le_bytes());
        v
    } else {
        let mut v = vec![0xff];
        v.extend_from_slice(&(n as u64).to_le_bytes());
        v
    }
}

fn ref_sha256(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256Engine::new();
    h.input(bytes);
    h.finish()
}

fn ref_leaf_path_hash(lh: [u8; 32], merkle_path: &[u8]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(32 + merkle_path.len());
    buf.extend_from_slice(&lh);
    buf.extend_from_slice(merkle_path);
    ref_tagged_hash("TapLeafPath", &buf)
}

fn ref_tap_combine(msg: &[u8; 32], sig: &[u8]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(32 + sig.len());
    buf.extend_from_slice(msg);
    buf.extend_from_slice(sig);
    ref_tagged_hash("TapCombine", &buf)
}

fn ref_is_p2mr_spk(spk: &[u8]) -> bool {
    spk.len() == 34 && spk[0] == 0x52 && spk[1] == 0x20
}

fn ref_annex(wit: &Witness) -> Option<&[u8]> {
    if wit.len() >= 2 {
        let last = wit.last()?;
        if last.first() == Some(&0x50) {
            return Some(last);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn ref_wayscript_sighash(
    tx: &Transaction,
    prevouts: &[TxOut],
    input_index: usize,
    leaf_hash: [u8; 32],
    merkle_path: &[u8],
    pubkey: &[u8],
    hash_type: u8,
    codesep_pos: u32,
    own_annex: Option<&[u8]>,
) -> [u8; 32] {
    let acp = hash_type & 0x80 != 0;
    let base_type = hash_type & 0x03;
    let mut msg = Vec::new();
    // Epoch 0x01 + explicit hash_type.
    msg.push(0x01);
    msg.push(hash_type);
    // nVersion, nLockTime.
    msg.extend_from_slice(&tx.version.0.to_le_bytes());
    msg.extend_from_slice(&tx.lock_time.to_consensus_u32().to_le_bytes());
    if !acp {
        let mut prevs = Vec::new();
        let mut amts = Vec::new();
        let mut spks = Vec::new();
        let mut seqs = Vec::new();
        let mut annexes = Vec::new();
        for (i, inp) in tx.input.iter().enumerate() {
            prevs.extend_from_slice(inp.previous_output.txid.as_byte_array());
            prevs.extend_from_slice(&inp.previous_output.vout.to_le_bytes());
            amts.extend_from_slice(&prevouts[i].value.to_sat().to_le_bytes());
            let spk = prevouts[i].script_pubkey.as_bytes();
            spks.extend_from_slice(&ref_compact_size(spk.len()));
            spks.extend_from_slice(spk);
            seqs.extend_from_slice(&inp.sequence.0.to_le_bytes());
            if ref_is_p2mr_spk(spk) {
                let a = if i == input_index {
                    own_annex
                } else {
                    ref_annex(&inp.witness)
                };
                if let Some(bytes) = a {
                    annexes.extend_from_slice(&ref_compact_size(bytes.len()));
                    annexes.extend_from_slice(bytes);
                } else {
                    annexes.push(0x00);
                }
            } else {
                annexes.push(0x00);
            }
        }
        msg.extend_from_slice(&ref_sha256(&prevs));
        msg.extend_from_slice(&ref_sha256(&amts));
        msg.extend_from_slice(&ref_sha256(&spks));
        msg.extend_from_slice(&ref_sha256(&seqs));
        msg.extend_from_slice(&ref_sha256(&annexes));
    }
    if base_type != 0x02 && base_type != 0x03 {
        let mut outs = Vec::new();
        for o in &tx.output {
            outs.extend_from_slice(&o.value.to_sat().to_le_bytes());
            let spk = o.script_pubkey.as_bytes();
            outs.extend_from_slice(&ref_compact_size(spk.len()));
            outs.extend_from_slice(spk);
        }
        msg.extend_from_slice(&ref_sha256(&outs));
    }
    // spend_type = 2 + annex_present.
    msg.push(2 + u8::from(own_annex.is_some()));
    if acp {
        let inp = &tx.input[input_index];
        let prev = &prevouts[input_index];
        msg.extend_from_slice(inp.previous_output.txid.as_byte_array());
        msg.extend_from_slice(&inp.previous_output.vout.to_le_bytes());
        msg.extend_from_slice(&prev.value.to_sat().to_le_bytes());
        let spk = prev.script_pubkey.as_bytes();
        msg.extend_from_slice(&ref_compact_size(spk.len()));
        msg.extend_from_slice(spk);
        msg.extend_from_slice(&inp.sequence.0.to_le_bytes());
        if let Some(a) = own_annex {
            let mut abuf = ref_compact_size(a.len());
            abuf.extend_from_slice(a);
            msg.extend_from_slice(&ref_sha256(&abuf));
        }
    } else {
        msg.extend_from_slice(&(input_index as u32).to_le_bytes());
    }
    if base_type == 0x03 {
        let o = &tx.output[input_index];
        let mut obuf = Vec::new();
        obuf.extend_from_slice(&o.value.to_sat().to_le_bytes());
        let spk = o.script_pubkey.as_bytes();
        obuf.extend_from_slice(&ref_compact_size(spk.len()));
        obuf.extend_from_slice(spk);
        msg.extend_from_slice(&ref_sha256(&obuf));
    }
    // Extension: leaf_path_hash, raw pubkey (no length prefix), codesep_pos.
    msg.extend_from_slice(&ref_leaf_path_hash(leaf_hash, merkle_path));
    msg.extend_from_slice(pubkey);
    msg.extend_from_slice(&codesep_pos.to_le_bytes());
    ref_tagged_hash("TapSighash", &msg)
}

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
            msg = ref_tap_combine(&msg, &s);
        }
    }
    if key_type & WAY_KEY_SECP521R1 != 0 {
        let s = rbitcoin_p521::sign(p521_sk, &msg, None).unwrap();
        sig.extend_from_slice(&s);
        rem -= 1;
        if rem > 0 {
            msg = ref_tap_combine(&msg, &s);
        }
    }
    if key_type & WAY_KEY_SHRINCS != 0 {
        let s = shrincs.sign(&msg, REF_SHRINCS_CTX);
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
        let msg = ref_wayscript_sighash(
            &base_tx,
            std::slice::from_ref(&out),
            0,
            lh.to_byte_array(),
            &[],
            &pk,
            TapSighashType::All as u8,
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
    let msg_all = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::All as u8,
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
    let msg_a = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&ab_out),
        0,
        ab_lh.to_byte_array(),
        &[],
        &pk_a,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let msg_b = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&ab_out),
        0,
        ab_lh.to_byte_array(),
        &[],
        &pk_b,
        TapSighashType::All as u8,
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
    let msg_b2 = ref_tap_combine(&msg_b, &forged);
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
    let msg_d1 = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh.to_byte_array(),
        &path_d1[1..],
        &pk,
        TapSighashType::All as u8,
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

    let sh_all_none = ref_wayscript_sighash(
        &tx_no_annex,
        &prevouts,
        0,
        in0_lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let sh_all_50 = ref_wayscript_sighash(
        &tx_single_50,
        &prevouts,
        0,
        in0_lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let sh_all_other = ref_wayscript_sighash(
        &tx_other_non_p2mr,
        &prevouts,
        0,
        in0_lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    // Changing another P2MR input's annex (even undefined 0xc3, single byte 0x50) changes SIGHASH_ALL.
    assert_ne!(sh_all_none, sh_all_50);
    // Changing P2A or P2TR annex-looking witness items does NOT change SIGHASH_ALL.
    assert_eq!(sh_all_none, sh_all_other);

    // Pin the production verifier on all four SIGHASH_ALL combinations.
    let sig_all_none = sign_key(
        WAY_KEY_SECP256K1,
        sh_all_none,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let sig_all_50 = sign_key(
        WAY_KEY_SECP256K1,
        sh_all_50,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    let mut tx_run = tx_no_annex.clone();
    tx_run.input[0].witness =
        Witness::from_slice(&[sig_all_none.clone(), script.clone(), in0_ctrl.clone()]);
    verify_one(tx_run, prevouts.clone(), 0).expect("SIGHASH_ALL without other annex");

    let mut tx_run = tx_other_non_p2mr;
    tx_run.input[0].witness =
        Witness::from_slice(&[sig_all_none.clone(), script.clone(), in0_ctrl.clone()]);
    verify_one(tx_run, prevouts.clone(), 0).expect("P2A/P2TR contribute 0x00 to sha_annexes");

    let mut tx_run = tx_single_50.clone();
    tx_run.input[0].witness = Witness::from_slice(&[sig_all_50, script.clone(), in0_ctrl.clone()]);
    verify_one(tx_run, prevouts.clone(), 0)
        .expect("SIGHASH_ALL commits undefined 0xc3 P2MR 1-byte annex");

    let mut tx_run = tx_single_50.clone();
    tx_run.input[0].witness =
        Witness::from_slice(&[sig_all_none, script.clone(), in0_ctrl.clone()]);
    assert_script_err(
        verify_one(tx_run, prevouts.clone(), 0),
        "tapscript CHECKSIG failed",
    );

    // With ANYONECANPAY, another P2MR input's annex does NOT change the sighash.
    let sh_acp_none = ref_wayscript_sighash(
        &tx_no_annex,
        &prevouts,
        0,
        in0_lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::AllPlusAnyoneCanPay as u8,
        u32::MAX,
        None,
    );
    let sh_acp_50 = ref_wayscript_sighash(
        &tx_single_50,
        &prevouts,
        0,
        in0_lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::AllPlusAnyoneCanPay as u8,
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

    // Disallowed ops on large elements: pin every individual operand position.
    type BannedCase<'a> = (&'a str, &'a [u8], Vec<Vec<u8>>);
    let banned: Vec<BannedCase<'_>> = vec![
        ("OP_VERIFY", &[0x69], vec![large.clone()]),
        ("OP_DUP", &[0x76], vec![large.clone()]),
        (
            "OP_2DUP large top",
            &[0x6e],
            vec![small.clone(), large.clone()],
        ),
        (
            "OP_2DUP large 2nd",
            &[0x6e],
            vec![large.clone(), small.clone()],
        ),
        (
            "OP_3DUP large top",
            &[0x6f],
            vec![small.clone(), small.clone(), large.clone()],
        ),
        (
            "OP_3DUP large 2nd",
            &[0x6f],
            vec![small.clone(), large.clone(), small.clone()],
        ),
        (
            "OP_3DUP large 3rd",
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
        ("OP_PICK large item", &[0x00, 0x79], vec![large.clone()]),
        (
            "OP_EQUAL large top",
            &[0x87],
            vec![small.clone(), large.clone()],
        ),
        (
            "OP_EQUAL large bottom",
            &[0x87],
            vec![large.clone(), small.clone()],
        ),
        (
            "OP_EQUALVERIFY large top",
            &[0x88],
            vec![small.clone(), large.clone()],
        ),
        (
            "OP_EQUALVERIFY large bottom",
            &[0x88],
            vec![large.clone(), small.clone()],
        ),
        ("OP_RIPEMD160", &[0xa6], vec![large.clone()]),
        ("OP_SHA1", &[0xa7], vec![large.clone()]),
        ("OP_SHA256", &[0xa8], vec![large.clone()]),
        ("OP_HASH160", &[0xa9], vec![large.clone()]),
        ("OP_HASH256", &[0xaa], vec![large.clone()]),
    ];
    for (name, script, init) in banned {
        match run(script, init) {
            Err(ConsensusError::Script(m)) => {
                assert_eq!(
                    m.split(" txid=").next().unwrap_or_default(),
                    "WAYSCRIPT_LARGE_ELEMENT",
                    "{name}: {m}"
                );
            }
            other => panic!("{name}: expected WAYSCRIPT_LARGE_ELEMENT, got {other:?}"),
        }
    }
    assert_script_err(run(&[0x63, 0x51, 0x68], vec![large.clone()]), "MINIMALIF");
    assert_script_err(run(&[0x64, 0x51, 0x68], vec![large.clone()]), "MINIMALIF");
    // Scriptnum-decoded operands reject >4B (or >5B for CLTV/CSV) even without reject_large.
    for (name, script, init) in [
        (
            "OP_PICK large n",
            &[0x79][..],
            vec![small.clone(), large.clone()],
        ),
        (
            "OP_ROLL large n",
            &[0x7a][..],
            vec![small.clone(), large.clone()],
        ),
        ("OP_1ADD", &[0x8b][..], vec![large.clone()]),
        (
            "OP_ADD top",
            &[0x93][..],
            vec![small.clone(), large.clone()],
        ),
        ("OP_ADD bottom", &[0x93][..], vec![large.clone(), small]),
        ("OP_CLTV", &[0xb1][..], vec![large.clone()]),
        ("OP_CSV", &[0xb2][..], vec![large]),
    ] {
        match run(script, init) {
            Err(ConsensusError::Script(m)) => {
                assert_eq!(
                    m.split(" txid=").next().unwrap_or_default(),
                    "scriptnum overflow",
                    "{name}: {m}"
                );
            }
            other => panic!("{name}: expected scriptnum overflow, got {other:?}"),
        }
    }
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
    let msg = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&out),
        0,
        lh.to_byte_array(),
        &[],
        &pk,
        TapSighashType::All as u8,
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
        let msg = ref_wayscript_sighash(
            &tx,
            std::slice::from_ref(&out),
            0,
            lh.to_byte_array(),
            &[],
            &pk,
            TapSighashType::All as u8,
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

#[test]
fn independent_sighash_reference_covers_all_hash_types_annexes_and_codesep() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(23);
    let shrincs = TestShrincs::new(61);
    let pk = build_key(WAY_KEY_SECP256K1, &kp256, &p521_sk, &shrincs);
    // Start with OP_CODESEPARATOR (0xab) so codesep_pos == 0 (non-default).
    let mut script = vec![0xab];
    push_bytes(&mut script, &pk);
    script.push(0xac);
    let lh = tapleaf_hash(WAYSCRIPT_LEAF, Script::from_bytes(&script));
    let sib0 = [0x11u8; 32];
    let sib1 = [0x22u8; 32];
    let mut control = vec![WAYSCRIPT_LEAF];
    control.extend_from_slice(&sib0);
    control.extend_from_slice(&sib1);
    let merkle_path = &control[1..];
    let root = merkle_root(lh, merkle_path).to_byte_array();

    let in0_out = TxOut {
        value: Amount::from_sat(50_000),
        script_pubkey: p2mr_spk_from_root(root),
    };
    let in1_out = TxOut {
        value: Amount::from_sat(70_000),
        script_pubkey: p2mr_spk_from_root(root),
    };
    let prevouts = vec![in0_out, in1_out];
    let long_annex = {
        let mut a = vec![0x50u8; 255]; // >=253B -> 3-byte CompactSize 0xfd ff 00
        a[254] = 0x7e;
        a
    };
    let other_annex = vec![0x50u8, 0xaa, 0xbb];

    let hash_types = [
        TapSighashType::All,
        TapSighashType::None,
        TapSighashType::Single,
        TapSighashType::AllPlusAnyoneCanPay,
        TapSighashType::NonePlusAnyoneCanPay,
        TapSighashType::SinglePlusAnyoneCanPay,
    ];
    for ht in hash_types {
        for own_annex in [None, Some(long_annex.as_slice())] {
            let mut tx = Transaction {
                version: Version::TWO,
                lock_time: LockTime::from_consensus(42),
                input: vec![
                    TxIn {
                        previous_output: OutPoint::new(
                            bitcoin::Txid::from_byte_array([0x10; 32]),
                            0,
                        ),
                        script_sig: ScriptBuf::new(),
                        sequence: Sequence::from_consensus(0xffff_fffe),
                        witness: Witness::from_slice(&[
                            vec![0x00],
                            control.clone(),
                            other_annex.clone(),
                        ]),
                    },
                    TxIn {
                        previous_output: OutPoint::new(
                            bitcoin::Txid::from_byte_array([0x20; 32]),
                            3,
                        ),
                        script_sig: ScriptBuf::new(),
                        sequence: Sequence::from_consensus(0xffff_fffd),
                        witness: Witness::new(),
                    },
                ],
                output: vec![
                    TxOut {
                        value: Amount::from_sat(10_000),
                        script_pubkey: ScriptBuf::from(vec![0x51]),
                    },
                    TxOut {
                        value: Amount::from_sat(20_000),
                        script_pubkey: ScriptBuf::from(vec![0x52]),
                    },
                ],
            };
            let mut wit = vec![vec![0u8; 65], script.clone(), control.clone()];
            if let Some(a) = own_annex {
                wit.push(a.to_vec());
            }
            tx.input[1].witness = Witness::from_slice(&wit);
            // Sign input index 1 using ONLY the independent literal-byte reference.
            let ref_msg = ref_wayscript_sighash(
                &tx,
                &prevouts,
                1,
                lh.to_byte_array(),
                merkle_path,
                &pk,
                ht as u8,
                0,
                own_annex,
            );
            let prod_msg =
                wayscript_sighash(&tx, &prevouts, 1, lh, merkle_path, &pk, ht, 0, own_annex);
            assert_eq!(ref_msg, prod_msg, "ht={ht:?} annex={}", own_annex.is_some());
            let sig = sign_key(WAY_KEY_SECP256K1, ref_msg, ht, &kp256, &p521_sk, &shrincs);
            wit[0] = sig;
            tx.input[1].witness = Witness::from_slice(&wit);
            verify_one(tx, prevouts.clone(), 1)
                .unwrap_or_else(|e| panic!("ht={ht:?} annex={}: {e}", own_annex.is_some()));
        }
    }
    // Pin tag helpers directly against the independent implementation.
    assert_eq!(
        leaf_path_hash(lh, merkle_path),
        ref_leaf_path_hash(lh.to_byte_array(), merkle_path)
    );
    assert_eq!(
        tap_combine(&[0x33; 32], &[0x44; 64]),
        ref_tap_combine(&[0x33; 32], &[0x44; 64])
    );
}

#[test]
fn hybrid_and_shrincs_validation_weight_boundaries_are_exact() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(29);
    let shrincs = TestShrincs::new(71);

    // Build a script checking `key_type` plus `pad_checks` extra BIP340 checks
    // (reusing one witness 65B sig via OP_DUP) so total cost exceeds base witness size.
    let run_budget = |key_type: u8, component_cost: usize, pad_checks: usize| {
        let target_pk = build_key(key_type, &kp256, &p521_sk, &shrincs);
        let pad_pk = build_key(WAY_KEY_SECP256K1, &kp256, &p521_sk, &shrincs);
        let mut script = Vec::new();
        for i in 0..pad_checks {
            if i + 1 < pad_checks {
                script.push(0x76); // OP_DUP
            }
            push_bytes(&mut script, &pad_pk);
            script.push(0xad); // OP_CHECKSIGVERIFY
        }
        push_bytes(&mut script, &target_pk);
        script.push(0xac); // OP_CHECKSIG
        let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
        let need_witness = component_cost + pad_checks * 50;
        let dummy_target_len = match key_type {
            0x03 => 64 + 131 + 1,
            0x40 => 548 + 1,
            0x43 => 64 + 131 + 548 + 1,
            _ => unreachable!(),
        };
        let mut dummy_wit = vec![vec![0u8; dummy_target_len]];
        if pad_checks > 0 {
            dummy_wit.push(vec![0u8; 65]);
        }
        dummy_wit.push(script.clone());
        dummy_wit.push(ctrl.clone());
        let base_len =
            bitcoin::consensus::encode::serialize(&Witness::from_slice(&dummy_wit)).len();
        assert!(
            base_len + 2 <= need_witness,
            "key_type={key_type:#x} base_len={base_len} need={need_witness}"
        );

        let run_at = |target_len: usize| {
            let annex_total = target_len - base_len;
            let annex_len = if annex_total <= 253 {
                annex_total - 1
            } else {
                annex_total - 3
            };
            let annex = vec![0x50u8; annex_len];
            let mut items = vec![vec![0u8; dummy_target_len]];
            if pad_checks > 0 {
                items.push(vec![0u8; 65]);
            }
            items.push(script.clone());
            items.push(ctrl.clone());
            items.push(annex.clone());
            let mut tx = make_tx(Witness::from_slice(&items), 1);
            let target_msg = ref_wayscript_sighash(
                &tx,
                std::slice::from_ref(&out),
                0,
                lh.to_byte_array(),
                &[],
                &target_pk,
                TapSighashType::All as u8,
                u32::MAX,
                Some(&annex),
            );
            let target_sig = sign_key(
                key_type,
                target_msg,
                TapSighashType::All,
                &kp256,
                &p521_sk,
                &shrincs,
            );
            assert_eq!(target_sig.len(), dummy_target_len);
            let mut real_items = vec![target_sig];
            if pad_checks > 0 {
                let pad_msg = ref_wayscript_sighash(
                    &tx,
                    std::slice::from_ref(&out),
                    0,
                    lh.to_byte_array(),
                    &[],
                    &pad_pk,
                    TapSighashType::All as u8,
                    u32::MAX,
                    Some(&annex),
                );
                let pad_sig = sign_key(
                    WAY_KEY_SECP256K1,
                    pad_msg,
                    TapSighashType::All,
                    &kp256,
                    &p521_sk,
                    &shrincs,
                );
                real_items.push(pad_sig);
            }
            real_items.push(script.clone());
            real_items.push(ctrl.clone());
            real_items.push(annex);
            tx.input[0].witness = Witness::from_slice(&real_items);
            assert_eq!(
                bitcoin::consensus::encode::serialize(&tx.input[0].witness).len(),
                target_len,
                "key_type={key_type:#x}"
            );
            verify_one(tx, vec![out.clone()], 0)
        };
        run_at(need_witness)
            .unwrap_or_else(|e| panic!("key_type={key_type:#x} exact={need_witness}: {e}"));
        assert_script_err(run_at(need_witness - 1), "tapscript validation weight");
    };

    run_budget(WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1, 181, 17);
    run_budget(WAY_KEY_SHRINCS, 548, 13);
    run_budget(WAY_KEY_ALL_HYBRID, 729, 21);
}

#[test]
fn shrincs_stateless_cost_opcodes_and_empty_pubkey_order() {
    let kp256 = secp_keypair();
    let p521_sk = p521_seckey(31);
    let shrincs = TestShrincs::new(73);
    let sh_pk = build_key(WAY_KEY_SHRINCS, &kp256, &p521_sk, &shrincs);
    let pad_pk = build_key(WAY_KEY_SECP256K1, &kp256, &p521_sk, &shrincs);

    // Stateless SHRINCS (0xff, 5777B): exact budget 5777 reaches SHRINCS_SIG; 5776 fails weight.
    let pad_checks = 13usize;
    let mut script = Vec::new();
    for i in 0..pad_checks {
        if i + 1 < pad_checks {
            script.push(0x76);
        }
        push_bytes(&mut script, &pad_pk);
        script.push(0xad);
    }
    push_bytes(&mut script, &sh_pk);
    script.push(0xac);
    let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    let mut stateless_sig = vec![0xffu8; 5777];
    stateless_sig.push(TapSighashType::All as u8);
    let base_len = bitcoin::consensus::encode::serialize(&Witness::from_slice(&[
        stateless_sig.clone(),
        vec![0u8; 65],
        script.clone(),
        ctrl.clone(),
    ]))
    .len();
    let need_stateless = 5777 + pad_checks * 50;
    assert!(
        base_len + 3 <= need_stateless,
        "{base_len} vs {need_stateless}"
    );
    let run_stateless = |target_len: usize| {
        let annex_total = target_len - base_len;
        let annex_len = if annex_total <= 253 {
            annex_total - 1
        } else {
            annex_total - 3
        };
        let annex = vec![0x50u8; annex_len];
        let mut tx = make_tx(
            Witness::from_slice(&[
                stateless_sig.clone(),
                vec![0u8; 65],
                script.clone(),
                ctrl.clone(),
                annex.clone(),
            ]),
            1,
        );
        let pad_msg = ref_wayscript_sighash(
            &tx,
            std::slice::from_ref(&out),
            0,
            lh.to_byte_array(),
            &[],
            &pad_pk,
            TapSighashType::All as u8,
            u32::MAX,
            Some(&annex),
        );
        let pad_sig = sign_key(
            WAY_KEY_SECP256K1,
            pad_msg,
            TapSighashType::All,
            &kp256,
            &p521_sk,
            &shrincs,
        );
        tx.input[0].witness = Witness::from_slice(&[
            stateless_sig.clone(),
            pad_sig,
            script.clone(),
            ctrl.clone(),
            annex,
        ]);
        assert_eq!(
            bitcoin::consensus::encode::serialize(&tx.input[0].witness).len(),
            target_len
        );
        verify_one(tx, vec![out.clone()], 0)
    };
    assert_script_err(run_stateless(need_stateless), "SHRINCS_SIG");
    assert_script_err(
        run_stateless(need_stateless - 1),
        "tapscript validation weight",
    );

    // SHRINCS through OP_CHECKSIGVERIFY and OP_CHECKSIGADD (empty and valid sigs).
    let mut csv_script = Vec::new();
    push_bytes(&mut csv_script, &sh_pk);
    csv_script.extend_from_slice(&[0xad, 0x51]); // OP_CHECKSIGVERIFY OP_1
    let (csv_out, csv_ctrl, csv_lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &csv_script);
    let base_tx = make_tx(Witness::new(), 1);
    let csv_msg = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&csv_out),
        0,
        csv_lh.to_byte_array(),
        &[],
        &sh_pk,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let csv_sig = sign_key(
        WAY_KEY_SHRINCS,
        csv_msg,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    verify_one(
        make_tx(
            Witness::from_slice(&[csv_sig, csv_script.clone(), csv_ctrl.clone()]),
            1,
        ),
        vec![csv_out.clone()],
        0,
    )
    .expect("SHRINCS CHECKSIGVERIFY valid");
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[vec![], csv_script, csv_ctrl]), 1),
            vec![csv_out],
            0,
        ),
        "CHECKSIGVERIFY empty",
    );

    let mut csa_script = vec![0x51]; // count = 1
    push_bytes(&mut csa_script, &sh_pk);
    csa_script.push(0xba); // OP_CHECKSIGADD
    let (csa_out, csa_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &csa_script);
    let mut csa_eq2 = csa_script.clone();
    csa_eq2.extend_from_slice(&[0x52, 0x87]); // OP_2 OP_EQUAL
    let (csa2_out, csa2_ctrl, csa2_lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &csa_eq2);
    let csa2_msg = ref_wayscript_sighash(
        &base_tx,
        std::slice::from_ref(&csa2_out),
        0,
        csa2_lh.to_byte_array(),
        &[],
        &sh_pk,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let csa2_sig = sign_key(
        WAY_KEY_SHRINCS,
        csa2_msg,
        TapSighashType::All,
        &kp256,
        &p521_sk,
        &shrincs,
    );
    verify_one(
        make_tx(Witness::from_slice(&[csa2_sig, csa_eq2, csa2_ctrl]), 1),
        vec![csa2_out],
        0,
    )
    .expect("SHRINCS CHECKSIGADD valid increments 1 -> 2");
    verify_one(
        make_tx(Witness::from_slice(&[vec![], csa_script, csa_ctrl]), 1),
        vec![csa_out],
        0,
    )
    .expect("SHRINCS CHECKSIGADD empty leaves count=1");

    // bip-wayscript step 1: empty pubkey fails even when sig is empty.
    for (name, s) in [
        ("CHECKSIG([], [])", vec![0x00u8, 0x00, 0xac]),
        ("CHECKSIGADD([], 0, [])", vec![0x00u8, 0x00, 0x00, 0xba]),
    ] {
        let (ep_out, ep_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s);
        match verify_one(
            make_tx(Witness::from_slice(&[s, ep_ctrl]), 1),
            vec![ep_out],
            0,
        ) {
            Err(ConsensusError::Script(m)) => {
                assert_eq!(
                    m.split(" txid=").next().unwrap_or_default(),
                    "tapscript empty pubkey",
                    "{name}: {m}"
                );
            }
            other => panic!("{name}: expected tapscript empty pubkey, got {other:?}"),
        }
    }
}

#[test]
fn p2mr_witness_shape_and_control_length_limits() {
    let script = [0x51u8]; // OP_1
    let lh = tapleaf_hash(WAYSCRIPT_LEAF, Script::from_bytes(&script));

    // 0 nodes succeeds.
    let (out0, ctrl0, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
    verify_one(
        make_tx(Witness::from_slice(&[script.to_vec(), ctrl0]), 1),
        vec![out0.clone()],
        0,
    )
    .expect("0 merkle nodes");

    // 128 nodes succeeds.
    let mut ctrl128 = vec![WAYSCRIPT_LEAF];
    for i in 0..128u8 {
        ctrl128.extend_from_slice(&[i.wrapping_add(1); 32]);
    }
    let root128 = merkle_root(lh, &ctrl128[1..]).to_byte_array();
    let out128 = TxOut {
        value: Amount::from_sat(100_000),
        script_pubkey: p2mr_spk_from_root(root128),
    };
    verify_one(
        make_tx(Witness::from_slice(&[script.to_vec(), ctrl128.clone()]), 1),
        vec![out128],
        0,
    )
    .expect("128 merkle nodes");

    // 129 nodes fails TAPROOT_WRONG_CONTROL_SIZE.
    let mut ctrl129 = ctrl128;
    ctrl129.extend_from_slice(&[0x99; 32]);
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[script.to_vec(), ctrl129]), 1),
            vec![out0.clone()],
            0,
        ),
        "TAPROOT_WRONG_CONTROL_SIZE",
    );

    // Empty control block and 1 + 32*m + 1 control lengths fail TAPROOT_WRONG_CONTROL_SIZE.
    for bad_ctrl in [vec![], vec![WAYSCRIPT_LEAF, 0x00], vec![WAYSCRIPT_LEAF; 34]] {
        assert_script_err(
            verify_one(
                make_tx(Witness::from_slice(&[script.to_vec(), bad_ctrl]), 1),
                vec![out0.clone()],
                0,
            ),
            "TAPROOT_WRONG_CONTROL_SIZE",
        );
    }

    // Empty witness, 1-element witness, and 2-element witness ending in 0x50 annex.
    assert_script_err(
        verify_one(make_tx(Witness::new(), 1), vec![out0.clone()], 0),
        "WITNESS_PROGRAM_WITNESS_EMPTY",
    );
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[script.to_vec()]), 1),
            vec![out0.clone()],
            0,
        ),
        "WITNESS_PROGRAM_MISMATCH",
    );
    assert_script_err(
        verify_one(
            make_tx(Witness::from_slice(&[script.to_vec(), vec![0x50, 0x01]]), 1),
            vec![out0],
            0,
        ),
        "WITNESS_PROGRAM_MISMATCH",
    );
}

fn make_p521_tx(n: usize, tag_base: u8, bad_vin: Option<usize>) -> (ScriptCheckJob, bitcoin::Txid) {
    let kp256 = secp_keypair();
    let shrincs = TestShrincs::new(91);
    let mut prevouts = Vec::with_capacity(n);
    let mut inputs = Vec::with_capacity(n);
    let mut meta = Vec::with_capacity(n);
    for i in 0..n {
        let mut sk = p521_seckey(tag_base.wrapping_add((i as u8).saturating_add(1)));
        sk[64] = (i >> 8) as u8;
        let pk = build_key(WAY_KEY_SECP521R1, &kp256, &sk, &shrincs);
        let mut script = Vec::new();
        push_bytes(&mut script, &pk);
        script.push(0xac);
        let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
        prevouts.push(out);
        inputs.push(TxIn {
            previous_output: OutPoint::new(
                bitcoin::Txid::from_byte_array([tag_base.wrapping_add(1); 32]),
                i as u32,
            ),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        });
        meta.push((sk, pk, script, ctrl, lh));
    }
    let mut tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: inputs,
        output: vec![TxOut {
            value: Amount::from_sat(10_000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    for (i, (sk, pk, script, ctrl, lh)) in meta.into_iter().enumerate() {
        let msg = ref_wayscript_sighash(
            &tx,
            &prevouts,
            i,
            lh.to_byte_array(),
            &[],
            &pk,
            TapSighashType::All as u8,
            u32::MAX,
            None,
        );
        let mut sig = sign_key(
            WAY_KEY_SECP521R1,
            msg,
            TapSighashType::All,
            &kp256,
            &sk,
            &shrincs,
        );
        if bad_vin == Some(i) {
            sig[130] ^= 1;
        }
        tx.input[i].witness = Witness::from_slice(&[sig, script, ctrl]);
    }
    let txid = tx.compute_txid();
    let job = ScriptCheckJob::try_new(prevouts, tx, waystone_flags()).expect("job");
    (job, txid)
}

#[test]
fn p521_batch_single_tx_and_hybrids() {
    use rbitcoin_consensus::block::verify_one_script_job;

    let kp256 = secp_keypair();
    let shrincs = TestShrincs::new(91);

    // Single-tx batching across sizes 1, 2, 10, 70 (past the 64-sig flush threshold).
    for n in [1usize, 2, 10, 70] {
        let (job, _) = make_p521_tx(n, 0x10, None);
        verify_one_script_job(&job).unwrap_or_else(|e| panic!("valid n={n}: {e}"));
    }
    for (n, bad) in [
        (10usize, 0usize),
        (10, 5),
        (10, 9),
        (70, 0),
        (70, 64),
        (70, 69),
    ] {
        let (job, txid) = make_p521_tx(n, 0x20, Some(bad));
        match verify_one_script_job(&job) {
            Err(ConsensusError::Script(m)) => {
                assert_eq!(
                    m,
                    format!("P521_SIG txid={txid} vin={bad}"),
                    "n={n} bad={bad}"
                );
            }
            other => panic!("n={n} bad={bad}: expected P521_SIG, got {other:?}"),
        }
    }

    // Hybrid 0x03, 0x42, 0x43 through batched verifier: valid, bad P-521, bad SHRINCS, bad pubkey.
    for key_type in [
        WAY_KEY_SECP256K1 | WAY_KEY_SECP521R1,
        WAY_KEY_SECP521R1 | WAY_KEY_SHRINCS,
        WAY_KEY_ALL_HYBRID,
    ] {
        let sk = p521_seckey(43);
        let pk = build_key(key_type, &kp256, &sk, &shrincs);
        let mut script = Vec::new();
        push_bytes(&mut script, &pk);
        script.push(0xac);
        let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &script);
        let base_tx = make_tx(Witness::new(), 1);
        let msg = ref_wayscript_sighash(
            &base_tx,
            std::slice::from_ref(&out),
            0,
            lh.to_byte_array(),
            &[],
            &pk,
            TapSighashType::All as u8,
            u32::MAX,
            None,
        );
        let sig = sign_key(key_type, msg, TapSighashType::All, &kp256, &sk, &shrincs);
        let tx = make_tx(
            Witness::from_slice(&[sig.clone(), script.clone(), ctrl.clone()]),
            1,
        );
        let job = ScriptCheckJob::try_new(vec![out.clone()], tx, waystone_flags()).unwrap();
        verify_one_script_job(&job).unwrap_or_else(|e| panic!("batched hybrid {key_type:#x}: {e}"));

        // Corrupt P-521 component without re-signing SHRINCS: on 0x03 this
        // fails at flush with P521_SIG; on 0x42/0x43, TapCombine chains the
        // corrupted P-521 bytes into the synchronous SHRINCS check, so it
        // rejects immediately with SHRINCS_SIG.
        let p521_off = if key_type & WAY_KEY_SECP256K1 != 0 {
            64
        } else {
            0
        };
        let mut bad_p521 = sig.clone();
        bad_p521[p521_off + 130] ^= 1;
        let tx = make_tx(
            Witness::from_slice(&[bad_p521.clone(), script.clone(), ctrl.clone()]),
            1,
        );
        let job = ScriptCheckJob::try_new(vec![out.clone()], tx, waystone_flags()).unwrap();
        let want = if key_type & WAY_KEY_SHRINCS != 0 {
            "SHRINCS_SIG"
        } else {
            "P521_SIG"
        };
        assert_script_err(verify_one_script_job(&job), want);

        if key_type & WAY_KEY_SHRINCS != 0 {
            // Re-sign SHRINCS over the corrupted P-521 component: a valid
            // SHRINCS signature must NOT bypass deferred P-521 verification.
            let m_p521 = if key_type & WAY_KEY_SECP256K1 != 0 {
                ref_tap_combine(&msg, &sig[..64])
            } else {
                msg
            };
            let m_sh = ref_tap_combine(&m_p521, &bad_p521[p521_off..p521_off + 131]);
            let mut valid_sh_bad_p521 = bad_p521[..p521_off + 131].to_vec();
            valid_sh_bad_p521.extend_from_slice(&shrincs.sign(&m_sh, REF_SHRINCS_CTX));
            valid_sh_bad_p521.push(TapSighashType::All as u8);
            let tx = make_tx(
                Witness::from_slice(&[valid_sh_bad_p521, script.clone(), ctrl.clone()]),
                1,
            );
            let job = ScriptCheckJob::try_new(vec![out.clone()], tx, waystone_flags()).unwrap();
            assert_script_err(verify_one_script_job(&job), "P521_SIG");

            // Corrupt SHRINCS component with valid P-521 component.
            let mut bad_sh = sig.clone();
            let last = bad_sh.len() - 2;
            bad_sh[last] ^= 1;
            let tx = make_tx(Witness::from_slice(&[bad_sh, script, ctrl]), 1);
            let job = ScriptCheckJob::try_new(vec![out], tx, waystone_flags()).unwrap();
            assert_script_err(verify_one_script_job(&job), "SHRINCS_SIG");
        }

        // Invalid P-521 pubkey fails fast with P521_SIG (re-sign 0x01 for bad_pk
        // so execution reaches the 0x02 pubkey parse).
        let pk_p521_off = if key_type & WAY_KEY_SECP256K1 != 0 {
            32
        } else {
            0
        };
        let mut bad_pk = pk;
        bad_pk[1 + pk_p521_off] = 0x00; // invalid typed packed66 header
        let mut bad_script = Vec::new();
        push_bytes(&mut bad_script, &bad_pk);
        bad_script.push(0xac);
        let (bp_out, bp_ctrl, bp_lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &bad_script);
        let bp_msg = ref_wayscript_sighash(
            &base_tx,
            std::slice::from_ref(&bp_out),
            0,
            bp_lh.to_byte_array(),
            &[],
            &bad_pk,
            TapSighashType::All as u8,
            u32::MAX,
            None,
        );
        let mut bp_sig = sig;
        if key_type & WAY_KEY_SECP256K1 != 0 {
            let s256 =
                Secp256k1::new().sign_schnorr_no_aux_rand(&Message::from_digest(bp_msg), &kp256);
            bp_sig[..64].copy_from_slice(s256.as_ref());
        }
        let tx = make_tx(Witness::from_slice(&[bp_sig, bad_script, bp_ctrl]), 1);
        let job = ScriptCheckJob::try_new(vec![bp_out], tx, waystone_flags()).unwrap();
        assert_script_err(verify_one_script_job(&job), "P521_SIG");
    }
}

#[test]
fn p521_batch_chunk_keep_faults_and_error_precedence() {
    use rbitcoin_consensus::block::verify_script_chunk;

    // verify_script_chunk: 32 valid jobs; 1 bad P-521 among 31 valid;
    // keep_faults with 2 bad P-521 + 1 sync bad + 29 valid (exact 3 faults, no dups).
    let valid_chunk: Vec<ScriptCheckJob> =
        (0..32).map(|i| make_p521_tx(1, i as u8, None).0).collect();
    let failed = std::sync::atomic::AtomicBool::new(false);
    let mut faults = Vec::new();
    verify_script_chunk(&valid_chunk, 0, &failed, false, &mut faults).expect("chunk 32 valid");
    assert!(faults.is_empty());

    let mut one_bad_chunk: Vec<ScriptCheckJob> =
        (0..32).map(|i| make_p521_tx(1, i as u8, None).0).collect();
    let (bad_job, bad_txid) = make_p521_tx(1, 0x80, Some(0));
    one_bad_chunk[17] = bad_job;
    match verify_script_chunk(&one_bad_chunk, 100, &failed, false, &mut faults) {
        Err(ConsensusError::Script(m)) => {
            assert_eq!(m, format!("P521_SIG txid={bad_txid} vin=0"));
        }
        other => panic!("expected P521_SIG for chunk job 17, got {other:?}"),
    }

    let mut mixed: Vec<ScriptCheckJob> =
        (0..32).map(|i| make_p521_tx(1, i as u8, None).0).collect();
    let (bad_a, txid_a) = make_p521_tx(1, 0x90, Some(0));
    let (bad_b, txid_b) = make_p521_tx(1, 0x91, Some(0));
    let (sync_out, sync_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x00]); // OP_0 -> script false
    let sync_tx = make_tx(Witness::from_slice(&[vec![0x00], sync_ctrl]), 1);
    let sync_bad = ScriptCheckJob::try_new(vec![sync_out], sync_tx, waystone_flags()).unwrap();
    mixed[3] = bad_a;
    mixed[12] = sync_bad;
    mixed[25] = bad_b;
    let mut kept = Vec::new();
    verify_script_chunk(&mixed, 10, &failed, true, &mut kept).expect("keep_faults continues");
    kept.sort_by_key(|(idx, _)| *idx);
    assert_eq!(kept.len(), 3, "expected exactly 3 faults: {kept:?}");
    assert_eq!(kept[0].0, 13);
    assert!(
        matches!(&kept[0].1, ConsensusError::Script(m) if m == &format!("P521_SIG txid={txid_a} vin=0"))
    );
    assert_eq!(kept[1].0, 22);
    assert!(matches!(&kept[1].1, ConsensusError::Script(m) if m.starts_with("script false")));
    assert_eq!(kept[2].0, 35);
    assert!(
        matches!(&kept[2].1, ConsensusError::Script(m) if m == &format!("P521_SIG txid={txid_b} vin=0"))
    );
}

#[test]
fn p521_batch_error_precedence_and_mid_job_flush() {
    use rbitcoin_consensus::block::{verify_one_script_job, verify_script_chunk};

    let kp256 = secp_keypair();
    let shrincs = TestShrincs::new(91);
    let failed = std::sync::atomic::AtomicBool::new(false);

    // Error precedence: PinOnce Internal error on input 1 after queued invalid P-521 sig on input 0
    // must still return Internal(_), never P521_SIG.
    let sk0 = p521_seckey(57);
    let pk0 = build_key(WAY_KEY_SECP521R1, &kp256, &sk0, &shrincs);
    let mut s0 = Vec::new();
    push_bytes(&mut s0, &pk0);
    s0.push(0xac);
    let (out0, ctrl0, lh0) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s0);
    let (out1, ctrl1, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x51]);
    let prevouts = vec![out0.clone(), out1.clone()];
    let mut tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![
            TxIn {
                previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0x77; 32]), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::new(),
            },
            TxIn {
                previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0x78; 32]), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::from_slice(&[vec![0x51], ctrl1]),
            },
        ],
        output: vec![TxOut {
            value: Amount::from_sat(10_000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    let msg0 = ref_wayscript_sighash(
        &tx,
        &prevouts,
        0,
        lh0.to_byte_array(),
        &[],
        &pk0,
        TapSighashType::All as u8,
        u32::MAX,
        None,
    );
    let mut bad_sig0 = sign_key(
        WAY_KEY_SECP521R1,
        msg0,
        TapSighashType::All,
        &kp256,
        &sk0,
        &shrincs,
    );
    bad_sig0[130] ^= 1;
    tx.input[0].witness = Witness::from_slice(&[bad_sig0, s0, ctrl0]);
    struct PinAlways(TxOut);
    impl PinParts for PinAlways {
        fn parts(&self, _vout: u32) -> Option<(u64, &[u8])> {
            Some((self.0.value.to_sat(), self.0.script_pubkey.as_bytes()))
        }
    }
    let pin1 = PinOnce {
        out: out1,
        calls: AtomicUsize::new(0),
    };
    let int_job = ScriptCheckJob::try_from_parts(
        tx.compute_txid().to_byte_array(),
        JobPrevouts::Shared(vec![
            SharedPrevout::Pinned {
                outs: Arc::new(PinAlways(out0)),
                vout: 0,
            },
            SharedPrevout::Pinned {
                outs: Arc::new(pin1),
                vout: 0,
            },
        ]),
        JobTx::owned(tx),
        waystone_flags(),
    )
    .expect("int job");
    assert!(matches!(
        verify_one_script_job(&int_job),
        Err(ConsensusError::Internal(_))
    ));

    // Empty-batch regression: chunk with zero P-521 jobs passes cleanly.
    let (ok_out, ok_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x51]);
    let ok_job = ScriptCheckJob::try_new(
        vec![ok_out],
        make_tx(Witness::from_slice(&[vec![0x51], ok_ctrl]), 1),
        waystone_flags(),
    )
    .unwrap();
    let mut empty_faults = Vec::new();
    verify_script_chunk(&[ok_job], 0, &failed, false, &mut empty_faults)
        .expect("empty P-521 batch");
    assert!(empty_faults.is_empty());

    // Mid-job flush `mark = 0` regression under `keep_faults = true`:
    // Job 0 queues 63 valid P-521 sigs (so Job 1 starts with mark = 63).
    // Job 1 input 0 is valid P-521 (triggers flush at 64, clears batch, resets mark = 0),
    // input 1 is invalid P-521 (queued at index 0), input 2 is synchronous OP_0.
    // Truncation MUST drop input 1 so Job 1 records exactly 1 fault (`script false`).
    let (job0, _) = make_p521_tx(63, 0x30, None);
    let mut j1_prevs = Vec::with_capacity(3);
    let mut j1_inputs = Vec::with_capacity(3);
    let mut j1_meta = Vec::new();
    for i in 0..2 {
        let sk = p521_seckey(0xc0 + i);
        let pk = build_key(WAY_KEY_SECP521R1, &kp256, &sk, &shrincs);
        let mut s = Vec::new();
        push_bytes(&mut s, &pk);
        s.push(0xac);
        let (out, ctrl, lh) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s);
        j1_prevs.push(out);
        j1_inputs.push(TxIn {
            previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0xcd; 32]), i as u32),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        });
        j1_meta.push((sk, pk, s, ctrl, lh));
    }
    let (j1_sync_out, j1_sync_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x00]);
    j1_prevs.push(j1_sync_out);
    j1_inputs.push(TxIn {
        previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0xcd; 32]), 2),
        script_sig: ScriptBuf::new(),
        sequence: Sequence::MAX,
        witness: Witness::from_slice(&[vec![0x00], j1_sync_ctrl]),
    });
    let mut j1_tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: j1_inputs,
        output: vec![TxOut {
            value: Amount::from_sat(10_000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    for (i, (sk, pk, s, ctrl, lh)) in j1_meta.into_iter().enumerate() {
        let msg = ref_wayscript_sighash(
            &j1_tx,
            &j1_prevs,
            i,
            lh.to_byte_array(),
            &[],
            &pk,
            TapSighashType::All as u8,
            u32::MAX,
            None,
        );
        let mut sig = sign_key(
            WAY_KEY_SECP521R1,
            msg,
            TapSighashType::All,
            &kp256,
            &sk,
            &shrincs,
        );
        if i == 1 {
            sig[130] ^= 1;
        }
        j1_tx.input[i].witness = Witness::from_slice(&[sig, s, ctrl]);
    }
    let job1 = ScriptCheckJob::try_new(j1_prevs, j1_tx, waystone_flags()).unwrap();
    let mut mid_faults = Vec::new();
    verify_script_chunk(&[job0, job1], 0, &failed, true, &mut mid_faults)
        .expect("keep_faults mid-job flush");
    assert_eq!(
        mid_faults.len(),
        1,
        "stale mark leaked post-flush bad P-521 sig: {mid_faults:?}"
    );
    assert_eq!(mid_faults[0].0, 1);
    assert!(
        matches!(&mid_faults[0].1, ConsensusError::Script(m) if m.starts_with("script false")),
        "{mid_faults:?}"
    );

    // `last_fault_job` + `current_failed` mid-job flush test: 70-input job with
    // bad P-521 sigs at inputs 0 and 1, and a synchronous OP_0 failure at input 69,
    // under `keep_faults = true` must record exactly 1 fault (at vin=0).
    let (multi_job, _) = make_p521_tx(70, 0x40, None);
    let mut multi_tx = (*multi_job.tx).clone();
    let mut multi_prevs: Vec<TxOut> = (0..70)
        .map(|i| {
            let ii = multi_job.inputs().nth(i).unwrap();
            let (v, s) = multi_job.prevout_parts(ii).unwrap();
            TxOut {
                value: Amount::from_sat(v),
                script_pubkey: ScriptBuf::from(s.to_vec()),
            }
        })
        .collect();
    for bad_vin in [0usize, 1] {
        let mut items: Vec<Vec<u8>> = multi_tx.input[bad_vin]
            .witness
            .iter()
            .map(|b| b.to_vec())
            .collect();
        items[0][130] ^= 1;
        multi_tx.input[bad_vin].witness = Witness::from_slice(&items);
    }
    let (sync69_out, sync69_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x00]);
    multi_prevs[69] = sync69_out;
    multi_tx.input[69].witness = Witness::from_slice(&[vec![0x00], sync69_ctrl]);
    let multi_txid = multi_tx.compute_txid();
    let multi_bad_job = ScriptCheckJob::try_new(multi_prevs, multi_tx, waystone_flags()).unwrap();
    let mut multi_faults = Vec::new();
    verify_script_chunk(&[multi_bad_job], 5, &failed, true, &mut multi_faults)
        .expect("keep_faults 70-input multi-bad");
    assert_eq!(multi_faults.len(), 1, "expected 1 fault: {multi_faults:?}");
    assert_eq!(multi_faults[0].0, 5);
    assert!(
        matches!(&multi_faults[0].1, ConsensusError::Script(m) if m == &format!("P521_SIG txid={multi_txid} vin=0")),
        "{multi_faults:?}"
    );

    // Multi-slice `chunks(64)` flush test: single input with 70 P-521 checks
    // where checks 0..69 pass and check 69 (in the second slice) fails.
    let sk70 = p521_seckey(0x55);
    let pk70 = build_key(WAY_KEY_SECP521R1, &kp256, &sk70, &shrincs);
    let mut s70 = Vec::with_capacity(2 * 70 + 2);
    for _ in 0..69 {
        s70.push(0x6e); // OP_2DUP
        s70.push(0xad); // OP_CHECKSIGVERIFY
    }
    s70.push(0x6d); // OP_2DROP (drop good pair)
    s70.push(0xac); // OP_CHECKSIG (on bad pair)
    let (out70, ctrl70, lh70) = p2mr_single_leaf(WAYSCRIPT_LEAF, &s70);
    let base70_wit = Witness::from_slice(&[
        vec![0u8; 132],
        pk70.clone(),
        vec![0u8; 132],
        pk70.clone(),
        s70.clone(),
        ctrl70.clone(),
    ]);
    let annex_total = (70 * WAYSCRIPT_P521_VALIDATION_WEIGHT as usize) - base70_wit.size();
    let annex70 = vec![0x50u8; annex_total - 3]; // >=253B -> 3-byte CompactSize
    let tx70_dummy = make_tx(
        Witness::from_slice(&[
            vec![0u8; 132],
            pk70.clone(),
            vec![0u8; 132],
            pk70.clone(),
            s70.clone(),
            ctrl70.clone(),
            annex70.clone(),
        ]),
        1,
    );
    let msg70 = ref_wayscript_sighash(
        &tx70_dummy,
        std::slice::from_ref(&out70),
        0,
        lh70.to_byte_array(),
        &[],
        &pk70,
        TapSighashType::All as u8,
        u32::MAX,
        Some(&annex70),
    );
    let good70 = sign_key(
        WAY_KEY_SECP521R1,
        msg70,
        TapSighashType::All,
        &kp256,
        &sk70,
        &shrincs,
    );
    let mut bad70 = good70.clone();
    bad70[130] ^= 1;
    let tx70 = make_tx(
        Witness::from_slice(&[bad70, pk70.clone(), good70, pk70, s70, ctrl70, annex70]),
        1,
    );
    let txid70 = tx70.compute_txid();
    let job70 = ScriptCheckJob::try_new(vec![out70], tx70, waystone_flags()).unwrap();
    match verify_one_script_job(&job70) {
        Err(ConsensusError::Script(m)) => {
            assert_eq!(m, format!("P521_SIG txid={txid70} vin=0"));
        }
        other => panic!("expected P521_SIG on multi-slice 70-check input, got {other:?}"),
    }

    // Leading pure anyone-can-spend skip test: `[OP_TRUE, valid, invalid]`.
    let op_true_out = TxOut {
        value: Amount::from_sat(1000),
        script_pubkey: ScriptBuf::from(vec![0x51]),
    };
    let (v_out, v_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x51]);
    let (bad_out, bad_ctrl, _) = p2mr_single_leaf(WAYSCRIPT_LEAF, &[0x00]);
    let skip_tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![
            TxIn {
                previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0xe1; 32]), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::new(),
            },
            TxIn {
                previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0xe2; 32]), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::from_slice(&[vec![0x51], v_ctrl]),
            },
            TxIn {
                previous_output: OutPoint::new(bitcoin::Txid::from_byte_array([0xe3; 32]), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::from_slice(&[vec![0x00], bad_ctrl]),
            },
        ],
        output: vec![TxOut {
            value: Amount::from_sat(1000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    let skip_txid = skip_tx.compute_txid();
    let skip_job =
        ScriptCheckJob::try_new(vec![op_true_out, v_out, bad_out], skip_tx, waystone_flags())
            .unwrap();
    match verify_one_script_job(&skip_job) {
        Err(ConsensusError::Script(m)) => {
            assert_eq!(m, format!("script false txid={skip_txid} vin=2"));
        }
        other => panic!("expected script false on vin=2, got {other:?}"),
    }
}
