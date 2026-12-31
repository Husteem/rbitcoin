//! Shared vectors for P2MR (BIP 360) and leaf version 0xc2
//! (bip-tapscript-c2), from the reference branch of Bitcoin Core
//! (`tests/fixtures/README.md` has the commit).
//!
//! Each entry is one input spend, in Core's `script_assets_test.json` shape,
//! plus `requires`: the deployments whose rules the spend exercises. Core
//! checks that an invalid entry fails the same way with only those active,
//! so the entries whose `requires` we implement can run here with the flags
//! of the others dropped. An entry must accept or reject as the file says,
//! and a reject must carry the error mapped from Core's message.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bitcoin::consensus::deserialize;
use bitcoin::hashes::Hash;
use bitcoin::hex::FromHex;
use bitcoin::{Amount, ScriptBuf, Transaction, TxOut, Witness};
use rbitcoin_consensus::block::{
    JobPrevouts, JobTx, PinParts, ScriptCheckJob, ScriptVerifyFlags, SharedPrevout,
};
use rbitcoin_consensus::error::ConsensusError;
use rbitcoin_consensus::script::crypto::TapSpentHashes;
use rbitcoin_consensus::script::verify_input;
use serde_json::Value;

/// The deployments this tree and its reference branch implement.
const IMPLEMENTED: &[&str] = &["P2MR", "TAPSCRIPT_C2"];

/// Core `ScriptErrorString` → our script error, for every error an entry
/// this tree runs can expect. A Core error may map to more than one of ours:
/// Core's PUSH_SIZE covers both an oversized witness item and an oversized push.
const ERRORS: &[(&str, &str)] = &[
    ("Invalid Schnorr signature", "tapscript CHECKSIG failed"),
    (
        "Invalid Schnorr signature size",
        "tapscript CHECKSIG failed",
    ),
    (
        "OP_IF/NOTIF argument must be minimal in tapscript",
        "MINIMALIF",
    ),
    (
        "OP_CHECKMULTISIG(VERIFY) is not available in tapscript",
        "CHECKMULTISIG disabled in tapscript",
    ),
    ("Invalid P-521 signature hash type", "P521_SIG_HASHTYPE"),
    ("Invalid P-521 signature size", "P521_SIG_SIZE"),
    ("Invalid P-521 signature", "P521_SIG"),
    (
        "Invalid Taproot control block size",
        "TAPROOT_WRONG_CONTROL_SIZE",
    ),
    (
        "Script evaluated without error but finished with a false/empty top stack element",
        "script false",
    ),
    (
        "The lowest bit of the first byte of a P2MR control block must be set",
        "P2MR_CONTROL_BIT",
    ),
    ("Stack size limit exceeded", "stack size"),
    (
        "Stack size must be exactly one after execution",
        "cleanstack",
    ),
    ("Push value size limit exceeded", "PUSH_SIZE"),
    ("Push value size limit exceeded", "push too large"),
    ("Witness program hash mismatch", "WITNESS_PROGRAM_MISMATCH"),
    ("Empty public key in tapscript", "tapscript empty pubkey"),
    (
        "Witness program was passed an empty witness",
        "WITNESS_PROGRAM_WITNESS_EMPTY",
    ),
    (
        "Operation not valid with the current stack size",
        "stack empty",
    ),
    (
        "Script number overflowed or is non-minimally encoded",
        "scriptnum overflow",
    ),
    (
        "Invalid SHRINCS signature hash type",
        "SHRINCS_SIG_HASHTYPE",
    ),
    ("Invalid SHRINCS signature size", "SHRINCS_SIG_SIZE"),
    ("Invalid SHRINCS signature", "SHRINCS_SIG"),
    (
        "Too much signature validation relative to witness weight",
        "tapscript validation weight",
    ),
    (
        "Script failed an OP_CHECKSIGVERIFY operation",
        "CHECKSIGVERIFY empty",
    ),
];

fn hex(s: &str) -> Vec<u8> {
    Vec::<u8>::from_hex(s).expect("fixture hex")
}

fn flags(names: &str) -> ScriptVerifyFlags {
    let mut f = ScriptVerifyFlags::buried(false, false, false, false, false);
    f.null_dummy = false;
    f.witness_active = false;
    for name in names.split(',') {
        match name {
            "P2SH" => f.bip16_active = true,
            "DERSIG" => f.bip66_active = true,
            "CHECKLOCKTIMEVERIFY" => f.bip65_active = true,
            "CHECKSEQUENCEVERIFY" => f.bip112_active = true,
            "WITNESS" => f.witness_active = true,
            "NULLDUMMY" => f.null_dummy = true,
            "TAPROOT" => f.taproot_active = true,
            "P2MR" => f.p2mr_active = true,
            "TAPSCRIPT_C2" => f.tapscript_c2_active = true,
            n => panic!("unknown flag {n}"),
        }
    }
    f
}

fn entries() -> Vec<Value> {
    let text = include_str!("../fixtures/pq_script_assets/pq_script_assets.json");
    serde_json::from_str(text).expect("fixture json")
}

/// The entry's transaction with `spend` (its `success` or `failure`) in the
/// spending input, the outputs it spends, and the spending input's index.
fn spend_tx(entry: &Value, spend: &Value) -> (Transaction, Vec<TxOut>, usize) {
    let mut tx: Transaction =
        deserialize(&hex(entry["tx"].as_str().expect("tx"))).expect("fixture tx");
    let prevouts: Vec<TxOut> = entry["prevouts"]
        .as_array()
        .expect("prevouts")
        .iter()
        .map(|p| deserialize(&hex(p.as_str().expect("prevout"))).expect("fixture prevout"))
        .collect();
    let index = entry["index"].as_u64().expect("index") as usize;
    tx.input[index].script_sig =
        ScriptBuf::from(hex(spend["scriptSig"].as_str().expect("scriptSig")));
    tx.input[index].witness = Witness::from_slice(
        &spend["witness"]
            .as_array()
            .expect("witness")
            .iter()
            .map(|w| hex(w.as_str().expect("witness item")))
            .collect::<Vec<_>>(),
    );
    (tx, prevouts, index)
}

/// Verify input `index` of `job` alone, as Core's asset test does: the other
/// inputs of an entry carry no witness.
fn verify_entry_input(job: &ScriptCheckJob, index: usize) -> Result<(), ConsensusError> {
    let i = job.inputs().nth(index).expect("entry index");
    let (value, script) = job.prevout_parts(i)?;
    verify_input(
        job,
        i,
        &job.tx,
        &mut None,
        job.pre()?,
        &TapSpentHashes::default(),
        Amount::from_sat(value),
        script,
    )
}

struct Outcome {
    ran: usize,
    rejected: usize,
}

/// Run each entry whose `requires` we implement under the flags
/// `flags_for(entry flags, requires)` gives, skipping it on `None`.
fn run_entries(flags_for: impl Fn(&str, &[&str]) -> Option<ScriptVerifyFlags>) -> Outcome {
    let entries = entries();
    let mut outcome = Outcome {
        ran: 0,
        rejected: 0,
    };
    for entry in &entries {
        let requires: Vec<&str> = entry["requires"]
            .as_array()
            .expect("requires")
            .iter()
            .map(|r| r.as_str().expect("requires name"))
            .collect();
        if !requires.iter().all(|r| IMPLEMENTED.contains(r)) {
            continue;
        }
        let Some(job_flags) = flags_for(entry["flags"].as_str().expect("flags"), &requires) else {
            continue;
        };
        let comment = entry["comment"].as_str().expect("comment");
        // Skip only the obsolete 132-byte-sig Hashstone P-521 rows (131/132/133B
        // witness items); non-signature P-521 rows still run.
        let lower = comment.to_ascii_lowercase();
        let is_obsolete_p521 = (lower.contains("p521") || lower.contains("p-521"))
            && ["success", "failure"].iter().any(|k| {
                entry.get(k).is_some_and(|s| {
                    s["witness"].as_array().is_some_and(|ws| {
                        ws.iter().any(|w| {
                            let n = w.as_str().expect("witness hex").len() / 2;
                            (131..=133).contains(&n)
                        })
                    })
                })
            });
        if is_obsolete_p521 {
            continue;
        }
        let (spend, expected) = match entry.get("success") {
            Some(spend) => (spend, None),
            None => {
                let core = entry["error"].as_str().expect("error");
                let ours: Vec<&str> = ERRORS
                    .iter()
                    .filter(|(c, _)| core == *c)
                    .map(|(_, o)| *o)
                    .collect();
                assert!(
                    !ours.is_empty(),
                    "{comment}: no mapping for Core error {core:?}"
                );
                (&entry["failure"], Some(ours))
            }
        };
        let (tx, prevouts, index) = spend_tx(entry, spend);
        let job = ScriptCheckJob::try_new(prevouts, tx, job_flags).expect("job");
        let got = verify_entry_input(&job, index);
        match (expected, got) {
            (None, Ok(())) => {}
            (None, Err(e)) => panic!("{comment}: valid spend rejected: {e:?}"),
            (Some(want), Ok(())) => panic!("{comment}: invalid spend accepted, want {want:?}"),
            // The verifier appends ` txid=… vin=…` to the reason.
            (Some(want), Err(ConsensusError::Script(got)))
                if want.contains(&got.split(" txid=").next().unwrap_or_default()) =>
            {
                outcome.rejected += 1;
            }
            (Some(want), Err(e)) => panic!("{comment}: want {want:?}, got {e:?}"),
        }
        outcome.ran += 1;
    }
    outcome
}

/// Every entry whose deployments we implement matches Core, and the filter
/// leaves both valid and invalid spends to run.
#[test]
fn pq_script_assets_match_core() {
    let outcome = run_entries(|names, _| Some(flags(names)));
    assert!(outcome.rejected > 0, "no invalid entry ran");
    assert!(outcome.ran > outcome.rejected, "no valid entry ran");
}

/// Where hashstone has a height, the mempool applies the drafts at every
/// height: rbitcoin relays unknown witness versions and leaf versions, so
/// enforcing them only tightens what it admits, and on regtest, where blocks
/// enforce them, it must. Each entry with its deployments active gets the
/// same answer there.
#[test]
fn pq_script_assets_unconfirmed_flags_enforce_the_drafts() {
    let outcome = run_entries(|names, requires| {
        let active: Vec<&str> = names.split(',').collect();
        requires
            .iter()
            .all(|r| active.contains(r))
            .then(|| ScriptVerifyFlags::unconfirmed(true))
    });
    assert!(outcome.rejected > 0, "no invalid entry ran");
    let off = ScriptVerifyFlags::unconfirmed(false);
    assert!(
        !off.p2mr_active && !off.tapscript_c2_active,
        "no hashstone height leaves both drafts off"
    );
}

/// A prevout pin that answers its first lookup and then reports the vout
/// missing, so the spend's own lookup succeeds and the sighash's fails.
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

/// A sighash that fails on a broken prevout pin is an internal error under a
/// SHRINCS signature (P-521 is covered in `p521_bip_schnorr_131b_in_tapscript_c2`),
/// not a hash-type reject.
#[test]
fn shrincs_sighash_keeps_internal_errors() {
    let entries = entries();
    for comment in [
        "p2mr/secp: secp256k1 key, valid signature",
        "p2mr/shrincs: SHRINCS key, stateful signature",
    ] {
        let entry = entries
            .iter()
            .find(|e| e["comment"] == comment)
            .expect("fixture entry");
        let (tx, mut prevouts, _) = spend_tx(entry, &entry["success"]);
        assert_eq!(prevouts.len(), 1, "{comment}: one input");
        let pin = PinOnce {
            out: prevouts.remove(0),
            calls: AtomicUsize::new(0),
        };
        let job = ScriptCheckJob::try_from_parts(
            tx.compute_txid().to_byte_array(),
            JobPrevouts::Shared(vec![SharedPrevout::Pinned {
                outs: Arc::new(pin),
                vout: 0,
            }]),
            JobTx::owned(tx),
            flags(entry["flags"].as_str().expect("flags")),
        )
        .expect("job");
        let got = rbitcoin_consensus::script::verify_job_all_inputs(&job);
        assert!(
            matches!(got, Err(ConsensusError::Internal(_))),
            "{comment}: want an internal error, got {got:?}"
        );
    }
}

/// Real 131-byte `bip-schnorr-secp521r1` P-521 spend through `C2Key::P521`
/// (replaces the skipped 132-byte Hashstone fixture rows until Waystone lands).
#[test]
fn p521_bip_schnorr_131b_in_tapscript_c2() {
    use bitcoin::absolute::LockTime;
    use bitcoin::sighash::TapSighashType;
    use bitcoin::transaction::Version;
    use bitcoin::{OutPoint, Sequence};
    use rbitcoin_consensus::script::p2tr::{tapleaf_hash, TAPSCRIPT_C2_LEAF};

    let mut sk = [0u8; 66];
    sk[65] = 7;
    let pk = rbitcoin_p521::pubkey_from_seckey(&sk).expect("pk");
    let mut script_bytes = vec![rbitcoin_p521::P521_PUBKEY_LEN as u8];
    script_bytes.extend_from_slice(&pk);
    script_bytes.push(0xac); // OP_CHECKSIG
    let script = ScriptBuf::from(script_bytes);
    let leaf_hash = tapleaf_hash(TAPSCRIPT_C2_LEAF, script.as_script());
    let mut spk = vec![0x52, 0x20]; // OP_2 <32-byte P2MR root>
    spk.extend_from_slice(leaf_hash.as_byte_array());
    let prevout = TxOut {
        value: Amount::from_sat(100_000),
        script_pubkey: ScriptBuf::from(spk),
    };
    let control = vec![TAPSCRIPT_C2_LEAF | 1];
    let make_tx = |sig: Vec<u8>| Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![bitcoin::TxIn {
            previous_output: OutPoint::null(),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::from_slice(&[sig, script.to_bytes(), control.clone()]),
        }],
        output: vec![TxOut {
            value: Amount::from_sat(90_000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    let job_flags = ScriptVerifyFlags::unconfirmed(true);
    let sighash_for = |ty: TapSighashType| {
        let dummy_tx = make_tx(vec![0; rbitcoin_p521::P521_SIG_LEN]);
        let dummy_job =
            ScriptCheckJob::try_new(vec![prevout.clone()], dummy_tx, job_flags).unwrap();
        let spent = TapSpentHashes::default();
        let exec = rbitcoin_consensus::script::crypto::TapscriptExecData::new(
            &dummy_job,
            dummy_job.inputs().next().unwrap(),
            &spent,
            leaf_hash,
            prevout.value.to_sat(),
            prevout.script_pubkey.as_bytes(),
            None,
        );
        exec.signature_hash(ty, u32::MAX, 0x04).unwrap()
    };
    let sig = rbitcoin_p521::sign(&sk, &sighash_for(TapSighashType::Default), None).expect("sign");
    let sig_all =
        rbitcoin_p521::sign(&sk, &sighash_for(TapSighashType::All), None).expect("sign all");
    let mut sig_all_vec = sig_all.to_vec();
    sig_all_vec.push(TapSighashType::All as u8);

    let run = |s: Vec<u8>| {
        let job = ScriptCheckJob::try_new(vec![prevout.clone()], make_tx(s), job_flags).unwrap();
        verify_entry_input(&job, 0)
    };
    let expect_err = |res: Result<(), ConsensusError>, want: &str| match res {
        Err(ConsensusError::Script(m)) => {
            assert_eq!(m.split(" txid=").next().unwrap_or_default(), want);
        }
        other => panic!("expected script error {want:?}, got {other:?}"),
    };
    run(sig.to_vec()).expect("valid 131-byte P-521 signature");
    run(sig_all_vec).expect("valid 132-byte P-521 SIGHASH_ALL signature");

    let mut bad_sig = sig.to_vec();
    bad_sig[130] ^= 1;
    expect_err(run(bad_sig), "P521_SIG");

    let mut bad_size = sig.to_vec();
    bad_size.extend_from_slice(&[0x01, 0x01]);
    expect_err(run(bad_size), "P521_SIG_SIZE");

    let mut bad_ht = sig.to_vec();
    bad_ht.push(0x00);
    expect_err(run(bad_ht), "P521_SIG_HASHTYPE");

    // 3 checks at weight 201 cost 603; budget = 50 + serialized witness len.
    let mut budget_script = Vec::new();
    for i in 0..3 {
        if i < 2 {
            budget_script.push(0x76); // OP_DUP
        }
        budget_script.push(rbitcoin_p521::P521_PUBKEY_LEN as u8);
        budget_script.extend_from_slice(&pk);
        budget_script.push(if i < 2 { 0xad } else { 0xac }); // CHECKSIGVERIFY / CHECKSIG
    }
    let b_script = ScriptBuf::from(budget_script);
    let b_leaf = tapleaf_hash(TAPSCRIPT_C2_LEAF, b_script.as_script());
    let mut b_spk = vec![0x52, 0x20];
    b_spk.extend_from_slice(b_leaf.as_byte_array());
    let b_prev = TxOut {
        value: Amount::from_sat(100_000),
        script_pubkey: ScriptBuf::from(b_spk),
    };
    let b_make_tx = |s: Vec<u8>, pad: Option<Vec<u8>>| {
        let mut items = vec![s, b_script.to_bytes(), control.clone()];
        if let Some(p) = pad {
            items.push(p);
        }
        Transaction {
            version: Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![bitcoin::TxIn {
                previous_output: OutPoint::null(),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::MAX,
                witness: Witness::from_slice(&items),
            }],
            output: vec![TxOut {
                value: Amount::from_sat(90_000),
                script_pubkey: ScriptBuf::from(vec![0x51]),
            }],
        }
    };
    // Exact fit: base witness is 1 + (1+131) + (3+208) + (1+1) = 346; with 207B
    // annex (2B prefix + 205B = 207B) total is 553, + 50 offset = 603 == 3*201.
    let annex_len_for = |target_ser: usize| -> Vec<u8> {
        let base_len =
            bitcoin::consensus::encode::serialize(&b_make_tx(vec![0; 131], None).input[0].witness)
                .len();
        let need = target_ser - base_len;
        let payload = if need - 1 < 253 { need - 1 } else { need - 3 };
        let mut a = vec![0x50; payload];
        a[0] = 0x50;
        a
    };
    let b_run = |target_ser: usize| {
        let annex = annex_len_for(target_ser);
        let dummy = b_make_tx(vec![0; 131], Some(annex.clone()));
        assert_eq!(
            bitcoin::consensus::encode::serialize(&dummy.input[0].witness).len(),
            target_ser
        );
        let dummy_job = ScriptCheckJob::try_new(vec![b_prev.clone()], dummy, job_flags).unwrap();
        let spent = TapSpentHashes::default();
        let exec = rbitcoin_consensus::script::crypto::TapscriptExecData::new(
            &dummy_job,
            dummy_job.inputs().next().unwrap(),
            &spent,
            b_leaf,
            b_prev.value.to_sat(),
            b_prev.script_pubkey.as_bytes(),
            Some(&annex),
        );
        let sh = exec
            .signature_hash(TapSighashType::Default, u32::MAX, 0x04)
            .unwrap();
        let s = rbitcoin_p521::sign(&sk, &sh, None).unwrap();
        let job = ScriptCheckJob::try_new(
            vec![b_prev.clone()],
            b_make_tx(s.to_vec(), Some(annex)),
            job_flags,
        )
        .unwrap();
        verify_entry_input(&job, 0)
    };
    b_run(553).expect("budget == 0 passes");
    expect_err(b_run(552), "tapscript validation weight");

    let tx = make_tx(sig.to_vec());
    let pin = PinOnce {
        out: prevout,
        calls: AtomicUsize::new(0),
    };
    let job = ScriptCheckJob::try_from_parts(
        tx.compute_txid().to_byte_array(),
        JobPrevouts::Shared(vec![SharedPrevout::Pinned {
            outs: Arc::new(pin),
            vout: 0,
        }]),
        JobTx::owned(tx),
        job_flags,
    )
    .expect("job");
    assert!(matches!(
        rbitcoin_consensus::script::verify_job_all_inputs(&job),
        Err(ConsensusError::Internal(_))
    ));
}
