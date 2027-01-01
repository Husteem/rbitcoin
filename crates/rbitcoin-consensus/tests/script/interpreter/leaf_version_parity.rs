//! Parity and divergence checks between BIP342 (`0xc0` in P2TR) and
//! Wayscript (`0xc2` in P2MR, `bip-wayscript`). Everything outside Wayscript's
//! explicit deltas runs identically; unknown leaf versions in either output
//! type succeed without running the script.

use std::collections::HashSet;

use bitcoin::absolute::LockTime;
use bitcoin::consensus::encode::serialize;
use bitcoin::hashes::Hash;
use bitcoin::key::TapTweak;
use bitcoin::script::Script;
use bitcoin::secp256k1::{Keypair, Message, Secp256k1, SecretKey};
use bitcoin::sighash::{Annex, Prevouts, SighashCache, TapSighashType};
use bitcoin::taproot::TapNodeHash;
use bitcoin::{Amount, OutPoint, ScriptBuf, Sequence, Transaction, TxOut, Witness};
use rbitcoin_consensus::block::{ScriptCheckJob, ScriptVerifyFlags};
use rbitcoin_consensus::script::crypto::TapSpentHashes;
use rbitcoin_consensus::script::interpreter::*;
use rbitcoin_consensus::script::p2mr::WAYSCRIPT_LEAF;
use rbitcoin_consensus::script::p2tr::{tapleaf_hash, TAPSCRIPT_LEAF};
use rbitcoin_consensus::script::stack_item::StackItem;
use rbitcoin_consensus::script::verify_input;
use rbitcoin_consensus::testutil::{op_true_out, tx_in_out, tx_out, tx_v2};

fn spending_tx() -> Transaction {
    let mut tx = tx_v2(
        vec![tx_in_out(OutPoint::null(), Sequence(100))],
        vec![op_true_out(1)],
    );
    tx.input[0].previous_output.vout = 0;
    tx.lock_time = LockTime::from_consensus(100);
    tx
}

#[derive(Debug, PartialEq)]
struct Trace {
    result: Result<bool, String>,
    stack: Vec<Vec<u8>>,
    weight_left: i64,
    codeseparator_pos: u32,
}

fn trace(tx: &Transaction, version: SigVersion, script: &[u8], init: &[Vec<u8>]) -> Trace {
    let script = Script::from_bytes(script);
    let ctx = EvalContext::new(tx, 0, Amount::from_sat(1), script, version);
    ctx.validation_weight_left.set(120);
    let mut stack = init.iter().map(|i| StackItem::borrowed(i)).collect();
    let result = eval_script(script, &mut stack, &ctx).map_err(|e| e.to_string());
    Trace {
        result,
        stack: stack.iter().map(|i| i.to_vec()).collect(),
        weight_left: ctx.validation_weight_left.get(),
        codeseparator_pos: ctx.codeseparator_pos.get(),
    }
}

fn same_trace(tx: &Transaction, script: &[u8], init: &[Vec<u8>]) -> Trace {
    let c0 = trace(tx, SigVersion::TapScript, script, init);
    let c2 = trace(tx, SigVersion::Wayscript, script, init);
    assert_eq!(c0, c2, "script {script:02x?} on {init:02x?}");
    c0
}

#[test]
fn every_opcode_runs_the_same_in_both_leaf_versions() {
    let tx = spending_tx();
    let kinds: [fn(u8) -> Vec<u8>; 6] = [
        |i| vec![7 - i],
        |_| vec![1],
        |_| vec![],
        |i| vec![0x81 + i],
        |i| vec![i; 32],
        |i| vec![i; 520],
    ];
    let mut never_ran = Vec::new();
    for op in 0..=u8::MAX {
        // Signature opcodes diverge intentionally in Wayscript (key-type prefix
        // byte and cost model); covered by wayscript_key_type_prefix_differs_from_tapscript.
        if matches!(op, 0xac | 0xad | 0xba) {
            continue;
        }
        let script: &[u8] = match op {
            0x63 | 0x64 => &[op, 0x51, 0x67, 0x52, 0x68],
            0x6c => &[0x6b, op],
            0x67 | 0x68 => &[0x51, 0x63, op, 0x68][..if op == 0x67 { 4 } else { 3 }],
            _ => &[op],
        };
        let mut ran = false;
        for kind in kinds {
            for depth in 0..8 {
                let init: Vec<_> = (0..depth).map(kind).collect();
                ran |= same_trace(&tx, script, &init).result.is_ok();
            }
        }
        same_trace(&tx, &[0x00, 0x63, op, 0x68], &[]);
        if !ran {
            never_ran.push(op);
        }
    }
    let mut expected: Vec<u8> = (0x01..=0x4e).collect();
    expected.extend([0x65, 0x66, 0x6a, 0xae, 0xaf, 0xff]);
    assert_eq!(never_ran, expected);
}

#[test]
fn timelocks_run_the_same_in_both_leaf_versions() {
    const TIME: u32 = 1 << 22;
    const DISABLED: u32 = 1 << 31;
    let lock_times = [100, 500_000_100];
    let sequences = [100, TIME | 100, DISABLED | 100, u32::MAX];
    let mut operands = vec![vec![], vec![0x81], vec![0, 0, 0, 0, 0, 1]];
    for limit in lock_times.into_iter().chain(sequences) {
        for v in [
            limit.saturating_sub(1),
            limit,
            limit.saturating_add(1),
            limit | DISABLED,
        ] {
            let mut bytes = v.to_le_bytes().to_vec();
            while bytes.last() == Some(&0) {
                bytes.pop();
            }
            if bytes.last().is_some_and(|b| b & 0x80 != 0) {
                bytes.push(0);
            }
            operands.push(bytes);
        }
    }
    for lock_time in lock_times {
        for sequence in sequences {
            let mut tx = spending_tx();
            tx.lock_time = LockTime::from_consensus(lock_time);
            tx.input[0].sequence = Sequence(sequence);
            for op in [0xb1, 0xb2] {
                for operand in &operands {
                    same_trace(&tx, &[op], std::slice::from_ref(operand));
                }
            }
        }
    }
}

#[test]
fn stack_and_script_limits_are_the_same_in_both_leaf_versions() {
    let tx = spending_tx();
    let ones = |n| vec![vec![1]; n];
    assert!(same_trace(&tx, &[0x61], &ones(1000)).result.is_ok());
    assert!(same_trace(&tx, &[0x61], &ones(1001)).result.is_err());
    assert!(same_trace(&tx, &[0x51], &ones(999)).result.is_ok());
    assert!(same_trace(&tx, &[0x51], &ones(1000)).result.is_err());
    assert!(same_trace(&tx, &[0x6b, 0x51], &ones(1000)).result.is_err());
    assert!(same_trace(&tx, &[0x61; 10_001], &[]).result.is_ok());
    for script in [&[0x50][..], &[0x50, 0x05, 0x01]] {
        for init in [ones(1001), vec![vec![1; 6001]]] {
            assert_eq!(same_trace(&tx, script, &init).result, Ok(false));
        }
    }
    assert!(same_trace(&tx, &[0x05, 0x50], &[]).result.is_err());
}

/// Wayscript uses an explicit key-type prefix byte and costs 0 for unknown
/// types, whereas BIP342 dispatches by length (32) and costs 50 for any
/// non-empty signature.
#[test]
fn wayscript_key_type_prefix_differs_from_tapscript() {
    let tx = spending_tx();
    for op in [0xac, 0xad, 0xba] {
        // Unknown key type 0x04 with non-empty sig costs 0 in Wayscript, 50 in BIP342.
        let mut init = vec![vec![1], vec![0x04; 10]];
        if op == 0xba {
            init.insert(1, vec![1]);
        }
        let c0 = trace(&tx, SigVersion::TapScript, &[op], &init);
        let ws = trace(&tx, SigVersion::Wayscript, &[op], &init);
        assert_eq!(c0.weight_left, 70);
        assert_eq!(ws.weight_left, 120);
        assert!(c0.result.is_ok() && ws.result.is_ok());
        // Empty pubkey fails in both without costing weight.
        let mut empty_pk = vec![vec![1], vec![]];
        if op == 0xba {
            empty_pk.insert(1, vec![1]);
        }
        assert!(trace(&tx, SigVersion::TapScript, &[op], &empty_pk)
            .result
            .is_err());
        assert!(trace(&tx, SigVersion::Wayscript, &[op], &empty_pk)
            .result
            .is_err());
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    P2tr,
    P2mr,
}

fn output(kind: Kind, leaf: u8, script: &[u8]) -> (TxOut, Vec<u8>) {
    let root = tapleaf_hash(leaf, Script::from_bytes(script));
    let (version, program, control) = match kind {
        Kind::P2mr => (0x52, root.to_byte_array(), vec![leaf]),
        Kind::P2tr => {
            let internal = key().x_only_public_key().0;
            let (output, parity) =
                internal.tap_tweak(&Secp256k1::new(), Some(TapNodeHash::from(root)));
            let mut control = vec![leaf | parity.to_u8()];
            control.extend(internal.serialize());
            (0x51, output.to_x_only_public_key().serialize(), control)
        }
    };
    let spk = [&[version, 0x20][..], &program].concat();
    (tx_out(1000, ScriptBuf::from(spk)), control)
}

fn spend(
    mut tx: Transaction,
    (kind, leaf, script): (Kind, u8, &[u8]),
    init: &[Vec<u8>],
    annex: Option<&[u8]>,
) -> Result<(), String> {
    let (spent, control) = output(kind, leaf, script);
    tx.input[0].witness = witness(script, init, control, annex);
    let mut flags = ScriptVerifyFlags::buried(true, true, true, true, true);
    flags.p2mr_active = true;
    flags.tapscript_c2_active = true;
    let job = ScriptCheckJob::try_new(vec![spent], tx, flags).expect("job");
    let index = job.inputs().next().expect("one input");
    let (value, spk) = job.prevout_parts(index).expect("prevout");
    verify_input(
        &job,
        index,
        &job.tx,
        &mut None,
        job.pre().expect("precompute"),
        &TapSpentHashes::default(),
        Amount::from_sat(value),
        spk,
    )
    .map_err(|e| e.to_string())
}

fn witness(script: &[u8], init: &[Vec<u8>], control: Vec<u8>, annex: Option<&[u8]>) -> Witness {
    let mut items = init.to_vec();
    items.push(script.to_vec());
    items.push(control);
    items.extend(annex.map(<[u8]>::to_vec));
    Witness::from_slice(&items)
}

fn key() -> Keypair {
    Keypair::from_secret_key(&Secp256k1::new(), &SecretKey::from_slice(&[7; 32]).unwrap())
}

fn sign_bip342(
    (kind, leaf, script): (Kind, u8, &[u8]),
    codeseparator: u32,
    ty: TapSighashType,
    annex: Option<&[u8]>,
) -> Vec<u8> {
    let sighash = SighashCache::new(&spending_tx())
        .taproot_signature_hash(
            0,
            &Prevouts::All(&[output(kind, leaf, script).0]),
            annex.map(|a| Annex::new(a).unwrap()),
            Some((
                tapleaf_hash(leaf, Script::from_bytes(script)),
                codeseparator,
            )),
            ty,
        )
        .expect("sighash");
    let msg = Message::from_digest(sighash.to_byte_array());
    let sig = Secp256k1::new().sign_schnorr_no_aux_rand(&msg, &key());
    let mut sig = sig.as_ref().to_vec();
    if ty != TapSighashType::Default {
        sig.push(ty as u8);
    }
    sig
}

fn sign_wayscript(
    script: &[u8],
    pubkey: &[u8],
    codeseparator: u32,
    ty: TapSighashType,
    annex: Option<&[u8]>,
) -> Vec<u8> {
    let (spent, control) = output(Kind::P2mr, WAYSCRIPT_LEAF, script);
    let tx = spending_tx();
    let mut flags = ScriptVerifyFlags::buried(true, true, true, true, true);
    flags.p2mr_active = true;
    flags.tapscript_c2_active = true;
    let mut tx_with_wit = tx.clone();
    tx_with_wit.input[0].witness = witness(script, &[], control.clone(), annex);
    let job = ScriptCheckJob::try_new(vec![spent.clone()], tx_with_wit, flags).expect("job");
    let lh = tapleaf_hash(WAYSCRIPT_LEAF, Script::from_bytes(script));
    let lph = rbitcoin_consensus::script::crypto::leaf_path_hash(lh, &control[1..]);
    let tap_spent = TapSpentHashes::default();
    let exec = rbitcoin_consensus::script::crypto::TapscriptExecData::new_wayscript(
        &job,
        job.inputs().next().unwrap(),
        &tap_spent,
        lh,
        lph,
        spent.value.to_sat(),
        spent.script_pubkey.as_bytes(),
        annex,
    );
    let sh = exec
        .wayscript_signature_hash(ty, codeseparator, pubkey)
        .expect("wayscript sighash");
    let msg = Message::from_digest(sh);
    let mut sig = Secp256k1::new()
        .sign_schnorr_no_aux_rand(&msg, &key())
        .as_ref()
        .to_vec();
    sig.push(ty as u8);
    sig
}

/// P2TR runs only 0xc0 (0xc2 is unknown); P2MR runs only 0xc2 (0xc0 and 0xc3
/// are unknown and succeed without executing).
#[test]
fn spends_end_the_same_in_active_leaves_and_skip_undefined_leaves() {
    type Case<'a> = (&'a [u8], &'a [Vec<u8>], Option<&'a str>);
    let cases: [Case<'_>; 9] = [
        (&[0x51], &[], None),
        (&[0x61], &[vec![0, 1]], None),
        (&[0x61], &[vec![0x80, 0]], None),
        (&[0x61], &[], Some("cleanstack")),
        (&[0x51], &[vec![1]], Some("cleanstack")),
        (&[0x61], &[vec![]], Some("script false")),
        (&[0x61], &[vec![0, 0x80]], Some("script false")),
        (&[0x50], &[], None),
        (&[0x50], &[vec![], vec![]], None),
    ];
    let mut p2tr_controls = HashSet::new();
    for (script, init, error) in cases {
        for pad in 0..4 {
            let script = [&vec![0x61; pad][..], script].concat();
            let c0 = spend(
                spending_tx(),
                (Kind::P2tr, TAPSCRIPT_LEAF, &script),
                init,
                None,
            );
            let ws = spend(
                spending_tx(),
                (Kind::P2mr, WAYSCRIPT_LEAF, &script),
                init,
                None,
            );
            if error.is_some() {
                p2tr_controls.insert(output(Kind::P2tr, TAPSCRIPT_LEAF, &script).1[0]);
            }
            assert_eq!(c0, ws, "{script:02x?} {init:02x?}");
            match (c0, error) {
                (Ok(()), None) => {}
                (Err(e), Some(error)) if e.contains(error) => {}
                (got, _) => panic!("{script:02x?} {init:02x?}: {got:?}, not {error:?}"),
            }
            // Undefined leaves always succeed.
            assert!(spend(
                spending_tx(),
                (Kind::P2tr, WAYSCRIPT_LEAF, &script),
                init,
                None
            )
            .is_ok());
            assert!(spend(
                spending_tx(),
                (Kind::P2mr, TAPSCRIPT_LEAF, &script),
                init,
                None
            )
            .is_ok());
            assert!(spend(
                spending_tx(),
                (Kind::P2mr, WAYSCRIPT_LEAF | 1, &script),
                init,
                None
            )
            .is_ok());
        }
    }
    assert_eq!(p2tr_controls, HashSet::from([0xc0, 0xc1]));
}

#[test]
fn bip340_signatures_check_in_bip342_and_wayscript() {
    let types = [
        TapSighashType::All,
        TapSighashType::None,
        TapSighashType::Single,
        TapSighashType::AllPlusAnyoneCanPay,
        TapSighashType::NonePlusAnyoneCanPay,
        TapSighashType::SinglePlusAnyoneCanPay,
    ];
    let cases: [(&[u8], &[u8], u32); 5] = [
        (&[], &[0xac], u32::MAX),
        (&[], &[0xad, 0x51], u32::MAX),
        (&[0x52], &[0xba, 0x53, 0x87], u32::MAX),
        (&[0x61, 0xab], &[0xac], 1),
        (&[0x00, 0x63, 0xab, 0x68], &[0xac], u32::MAX),
    ];
    let mut way_pk = vec![WAY_KEY_SECP256K1];
    way_pk.extend(key().x_only_public_key().0.serialize());
    for (before, after, codeseparator) in cases {
        let mut s_c0 = before.to_vec();
        s_c0.push(0x20);
        s_c0.extend(key().x_only_public_key().0.serialize());
        s_c0.extend(after);

        let mut s_ws = before.to_vec();
        s_ws.push(way_pk.len() as u8);
        s_ws.extend(&way_pk);
        s_ws.extend(after);

        for ty in types {
            for annex in [None, Some(&[0x50, 0x01][..])] {
                let sig_c0 = sign_bip342(
                    (Kind::P2tr, TAPSCRIPT_LEAF, &s_c0),
                    codeseparator,
                    ty,
                    annex,
                );
                let sig_ws = sign_wayscript(&s_ws, &way_pk, codeseparator, ty, annex);
                assert_eq!(
                    spend(
                        spending_tx(),
                        (Kind::P2tr, TAPSCRIPT_LEAF, &s_c0),
                        std::slice::from_ref(&sig_c0),
                        annex
                    ),
                    Ok(())
                );
                assert_eq!(
                    spend(
                        spending_tx(),
                        (Kind::P2mr, WAYSCRIPT_LEAF, &s_ws),
                        std::slice::from_ref(&sig_ws),
                        annex
                    ),
                    Ok(())
                );
                // Cross-leaf replay fails.
                assert!(spend(
                    spending_tx(),
                    (Kind::P2mr, WAYSCRIPT_LEAF, &s_ws),
                    &[sig_c0],
                    annex
                )
                .is_err());
                assert!(spend(
                    spending_tx(),
                    (Kind::P2tr, TAPSCRIPT_LEAF, &s_c0),
                    &[sig_ws],
                    annex
                )
                .is_err());
            }
        }
    }
}

/// Thirteen BIP340 checks cost 650: BIP342 needs 600 witness bytes (+50 offset),
/// Wayscript needs 650 witness bytes (no +50 offset).
#[test]
fn bip340_check_budget_omits_offset_in_wayscript() {
    let mut s_c0 = vec![0x7c, 0x75, 0x20];
    s_c0.extend(key().x_only_public_key().0.serialize());
    s_c0.extend([0x6e, 0xad].repeat(12));
    s_c0.push(0xac);

    let mut way_pk = vec![WAY_KEY_SECP256K1];
    way_pk.extend(key().x_only_public_key().0.serialize());
    let mut s_ws = vec![0x7c, 0x75, way_pk.len() as u8];
    s_ws.extend(&way_pk);
    s_ws.extend([0x6e, 0xad].repeat(12));
    s_ws.push(0xac);

    for annex in [None, Some(&[0x50; 40][..])] {
        let control_c0 = output(Kind::P2tr, TAPSCRIPT_LEAF, &s_c0).1;
        let sig_c0 = sign_bip342(
            (Kind::P2tr, TAPSCRIPT_LEAF, &s_c0),
            u32::MAX,
            TapSighashType::Default,
            annex,
        );
        let run_c0 = |size: usize| {
            let init = (0..size)
                .map(|pad| vec![vec![0; pad], sig_c0.clone()])
                .find(|init| {
                    serialize(&witness(&s_c0, init, control_c0.clone(), annex)).len() == size
                })
                .expect("padding for c0 size");
            spend(
                spending_tx(),
                (Kind::P2tr, TAPSCRIPT_LEAF, &s_c0),
                &init,
                annex,
            )
        };
        assert_eq!(run_c0(600), Ok(()));
        assert!(run_c0(599)
            .unwrap_err()
            .contains("tapscript validation weight"));

        let control_ws = output(Kind::P2mr, WAYSCRIPT_LEAF, &s_ws).1;
        let sig_ws = sign_wayscript(&s_ws, &way_pk, u32::MAX, TapSighashType::All, annex);
        let run_ws = |size: usize| {
            let init = (0..size)
                .map(|pad| vec![vec![0; pad], sig_ws.clone()])
                .find(|init| {
                    serialize(&witness(&s_ws, init, control_ws.clone(), annex)).len() == size
                })
                .expect("padding for wayscript size");
            spend(
                spending_tx(),
                (Kind::P2mr, WAYSCRIPT_LEAF, &s_ws),
                &init,
                annex,
            )
        };
        assert_eq!(run_ws(650), Ok(()));
        assert!(run_ws(649)
            .unwrap_err()
            .contains("tapscript validation weight"));
    }
}
