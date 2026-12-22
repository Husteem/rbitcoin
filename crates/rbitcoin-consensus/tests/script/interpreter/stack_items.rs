use bitcoin::script::Script;
use bitcoin::{Amount, OutPoint};
use rbitcoin_consensus::script::interpreter::*;

/// Every opcode that copies or moves an item leaves the pushed bytes where
/// the script has them: the stack holds the address of the push, not a copy.
#[test]
fn stack_opcodes_do_not_copy_pushed_bytes() {
    const PUSH: usize = 520;
    let tx = rbitcoin_consensus::testutil::tx_v2(
        vec![rbitcoin_consensus::testutil::tx_in_out_max(OutPoint::null())],
        vec![rbitcoin_consensus::testutil::op_true_out(1)],
    );
    let cases: [(&str, &[u8], usize); 15] = [
        ("push", &[], 6),
        ("TOALT FROMALT", &[0x6b, 0x6c], 6),
        ("2DUP", &[0x6e], 8),
        ("3DUP", &[0x6f], 9),
        ("2OVER", &[0x70], 8),
        ("2ROT", &[0x71], 6),
        ("2SWAP", &[0x72], 6),
        ("IFDUP", &[0x73], 7),
        ("DUP", &[0x76], 7),
        ("NIP", &[0x77], 5),
        ("OVER", &[0x78], 7),
        ("PICK", &[0x55, 0x79], 7),
        ("ROLL", &[0x55, 0x7a], 6),
        ("ROT SWAP", &[0x7b, 0x7c], 6),
        ("TUCK", &[0x7d], 7),
    ];
    for (name, ops, depth) in cases {
        let mut bytes = Vec::new();
        for fill in 1..=6u8 {
            bytes.extend([0x4d, 0x08, 0x02]);
            bytes.extend([fill; PUSH]);
        }
        bytes.extend(ops);
        let script = Script::from_bytes(&bytes);
        let ctx = EvalContext::new(&tx, 0, Amount::from_sat(1), script, SigVersion::TapScript);
        let mut stack = Vec::new();
        eval_script(script, &mut stack, &ctx).expect(name);
        assert_eq!(stack.len(), depth, "{name}");
        for item in &stack {
            let push = (usize::from(item[0]) - 1) * (3 + PUSH) + 3;
            assert_eq!(item.len(), PUSH, "{name}");
            assert_eq!(item.as_ptr(), bytes[push..].as_ptr(), "{name}: copied");
        }
    }
}
