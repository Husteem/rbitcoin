//! P2MR (`bip-waystone` draft): a 32-byte witness v2 program is the Merkle
//! root of a script tree with no key path. The first byte of the control block
//! is the full leaf version. Only leaf version `0xc2` (`bip-wayscript`) is
//! defined; every other leaf version succeeds after the Merkle proof passes.

use bitcoin::hashes::Hash;
use bitcoin::script::Script;
use bitcoin::{Amount, Transaction};

use super::crypto;
use super::interpreter::{self, EvalContext, SigVersion};
use super::p2tr::{bip341_annex, merkle_root, tapleaf_hash, CONTROL_MAX_NODES, CONTROL_NODE};
use super::stack_item::StackItem;
use crate::block::ScriptCheckJob;
use crate::error::ConsensusError;

/// The full leaf-version byte.
const CONTROL_BASE: usize = 1;
/// The leaf version of `bip-wayscript` (draft).
#[doc(hidden)]
pub const WAYSCRIPT_LEAF: u8 = 0xc2;

/// Core `VerifyWitnessProgram`, witness v2 with a 32-byte program.
#[allow(clippy::too_many_arguments)] // carries optional per-chunk P-521 batch collector
pub(crate) fn verify<'a>(
    job: &'a ScriptCheckJob,
    input_index: crate::block::InputIndex,
    tx: &'a Transaction,
    tap_spent: &'a crypto::TapSpentHashes,
    amount: Amount,
    root: &[u8; 32],
    spk: &'a [u8],
    p521_batch: Option<(&'a std::cell::RefCell<super::P521Batch>, usize)>,
) -> Result<(), ConsensusError> {
    let witness = &tx.input[input_index.get()].witness;
    if witness.is_empty() {
        return Err(ConsensusError::Script(
            "WITNESS_PROGRAM_WITNESS_EMPTY".into(),
        ));
    }
    let annex = bip341_annex(witness);
    let mut items: Vec<&[u8]> = witness.iter().collect();
    if annex.is_some() {
        items.pop();
    }
    let (Some(control), Some(script)) = (items.pop(), items.pop()) else {
        return Err(ConsensusError::Script("WITNESS_PROGRAM_MISMATCH".into()));
    };
    let path_len = control.len().wrapping_sub(CONTROL_BASE);
    if control.len() < CONTROL_BASE
        || !path_len.is_multiple_of(CONTROL_NODE)
        || path_len / CONTROL_NODE > CONTROL_MAX_NODES
    {
        return Err(ConsensusError::Script("TAPROOT_WRONG_CONTROL_SIZE".into()));
    }
    let leaf = control[0];
    let merkle_path = &control[CONTROL_BASE..];
    let script = Script::from_bytes(script);
    let tapleaf_hash = tapleaf_hash(leaf, script);
    if merkle_root(tapleaf_hash, merkle_path).as_byte_array() != root {
        return Err(ConsensusError::Script("WITNESS_PROGRAM_MISMATCH".into()));
    }
    if leaf != WAYSCRIPT_LEAF || !job.waystone_active {
        return Ok(());
    }
    let leaf_path_hash = crypto::leaf_path_hash(tapleaf_hash, merkle_path);
    let exec = crypto::TapscriptExecData::new_wayscript(
        job,
        input_index,
        tap_spent,
        tapleaf_hash,
        leaf_path_hash,
        amount.to_sat(),
        spk,
        annex,
    );
    let ctx = EvalContext::from_job(job, tx, input_index, amount, script, SigVersion::Wayscript)?
        .with_tapscript(exec)
        .with_p521_batch(p521_batch);
    let mut stack = items.iter().copied().map(StackItem::borrowed).collect();
    if interpreter::eval_script(script, &mut stack, &ctx)? {
        interpreter::require_clean_true(&stack)?;
    }
    Ok(())
}
