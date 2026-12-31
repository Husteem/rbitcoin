//! `bcs-harness` takes the draft deployments' flag names (`P2MR`,
//! `TAPSCRIPT_C2`, renamed to `WAYSTONE` in the next PR) and verifies
//! Waystone spends through the harness binary.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use bitcoin::absolute::LockTime;
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::hex::DisplayHex;
use bitcoin::transaction::Version;
use bitcoin::{Amount, OutPoint, Script, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Witness};
use rbitcoin_consensus::script::p2mr::WAYSCRIPT_LEAF;
use rbitcoin_consensus::script::p2tr::{tapleaf_hash, TAPSCRIPT_LEAF};
use serde_json::{json, Value};

fn p2mr_req(id: usize, leaf: u8, script: &[u8], init: &[Vec<u8>], flags: &[&str]) -> Value {
    let lh = tapleaf_hash(leaf, Script::from_bytes(script));
    let mut spk = vec![0x52, 0x20];
    spk.extend_from_slice(lh.as_byte_array());
    let mut items = init.to_vec();
    items.push(script.to_vec());
    items.push(vec![leaf]);
    let tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::null(),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::from_slice(&items),
        }],
        output: vec![TxOut {
            value: Amount::from_sat(1000),
            script_pubkey: ScriptBuf::from(vec![0x51]),
        }],
    };
    json!({
        "id": id,
        "op": "script_verify",
        "tx": serialize(&tx).to_lower_hex_string(),
        "index": 0,
        "spent_outputs": [{"amount": 2000, "script_pubkey": spk.to_lower_hex_string()}],
        "flags": flags,
    })
}

#[test]
fn bcs_harness_verifies_waystone_spends_under_draft_flag_names() {
    let base = ["P2SH", "WITNESS", "TAPROOT", "P2MR", "TAPSCRIPT_C2"];
    let cases = [
        // Undefined P2MR leaf 0xc0 succeeds even with OP_0.
        (
            "p2mr/0xc0-undefined",
            p2mr_req(0, TAPSCRIPT_LEAF, &[0x00], &[], &base),
            true,
        ),
        // Undefined odd P2MR leaf 0xc3 succeeds even with OP_0.
        (
            "p2mr/0xc3-undefined",
            p2mr_req(1, 0xc3, &[0x00], &[], &base),
            true,
        ),
        // Wayscript 0xc2 executes OP_0 and fails.
        (
            "wayscript/op-0-fails",
            p2mr_req(2, WAYSCRIPT_LEAF, &[0x00], &[], &base),
            false,
        ),
        // Unknown key type 0x04 passes with any non-empty sig.
        (
            "wayscript/unknown-key",
            p2mr_req(
                3,
                WAYSCRIPT_LEAF,
                &[0x02, 0x04, 0xaa, 0xac],
                &[vec![0x01]],
                &base,
            ),
            true,
        ),
        // Reading a 521-byte element with OP_DUP fails in Wayscript.
        (
            "wayscript/large-dup-fails",
            p2mr_req(4, WAYSCRIPT_LEAF, &[0x76], &[vec![0x01; 521]], &base),
            false,
        ),
    ];

    let mut child = Command::new(env!("CARGO_BIN_EXE_bcs-harness"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn bcs-harness");
    let mut stdin = child.stdin.take().expect("stdin");
    let requests: Vec<Value> = cases.iter().map(|(_, req, _)| req.clone()).collect();
    let writer = std::thread::spawn(move || {
        for r in requests {
            writeln!(stdin, "{r}").expect("write request");
        }
    });
    let lines = BufReader::new(child.stdout.take().expect("stdout")).lines();
    let mut answered = 0;
    for (line, (comment, _, valid)) in lines.zip(&cases) {
        let resp: Value = serde_json::from_str(&line.expect("read")).expect("response json");
        assert_eq!(resp["ok"], true, "{comment}: {resp}");
        assert_eq!(resp["valid"], *valid, "{comment}: {resp}");
        answered += 1;
    }
    writer.join().expect("writer");
    assert!(child.wait().expect("bcs-harness exit").success());
    assert_eq!(answered, cases.len());
}
