//! Pure-Rust script / signature verification.
//!
//! Verification is a pure function of `(tx, input_index, prevout TxOut)`.
//! Prevouts are resolved by connect (wave / light UTXO create_fk /
//! same-block) — not a full coins cache.

#[doc(hidden)]
pub mod classify;
#[doc(hidden)]
pub mod interpreter;
#[doc(hidden)]
pub mod nested;
#[doc(hidden)]
pub mod p2mr;
#[doc(hidden)]
pub mod p2pkh;
#[doc(hidden)]
pub mod p2tr;
#[doc(hidden)]
pub mod p2wpkh;
#[doc(hidden)]
pub mod p2wsh;
#[doc(hidden)]
pub mod stack_item;

#[cfg(feature = "corpus")]
pub mod core_script;

use bitcoin::hashes::Hash;
use bitcoin::{Amount, Transaction};

use crate::block::ScriptCheckJob;
use crate::error::ConsensusError;
use classify::ScriptKind;

pub use classify::is_anyone_can_spend;

/// Flush threshold for queued P-521 Schnorr signatures (matches libsecp521r1's
/// 512 KiB scratch arena = 128 Strauss points).
pub(crate) const P521_BATCH_FLUSH: usize = 64;

struct P521Queued {
    job_idx: usize,
    input_index: crate::block::InputIndex,
    sig: [u8; rbitcoin_p521::P521_SIG_LEN],
    pubkey: rbitcoin_p521::Pubkey,
    msg: [u8; 32],
}

/// Per-chunk or per-job queue of parsed P-521 Schnorr verifications.
///
/// Allocates nothing when no Wayscript P-521 signature is encountered.
pub(crate) struct P521Batch {
    items: Vec<P521Queued>,
    /// Last `job_idx` that already had a P-521 fault recorded under `keep_faults`
    /// (prevents duplicate faults for one job across mid-job flushes).
    last_fault_job: Option<usize>,
}

impl Default for P521Batch {
    fn default() -> Self {
        Self::new()
    }
}

impl P521Batch {
    pub(crate) const fn new() -> Self {
        Self {
            items: Vec::new(),
            last_fault_job: None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    fn truncate(&mut self, mark: usize) {
        self.items.truncate(mark);
    }

    fn push(
        &mut self,
        job_idx: usize,
        input_index: crate::block::InputIndex,
        sig: [u8; rbitcoin_p521::P521_SIG_LEN],
        pubkey: rbitcoin_p521::Pubkey,
        msg: [u8; 32],
    ) {
        self.items.push(P521Queued {
            job_idx,
            input_index,
            sig,
            pubkey,
            msg,
        });
    }

    /// Verify all queued P-521 signatures in bounded `P521_BATCH_FLUSH`-sized
    /// slices, falling back to single verifies only within the failing slice so
    /// a single invalid input cannot trigger an unbounded fallback scan. Error
    /// attribution matches submission order among queued signatures;
    /// synchronous `Script` and `Internal` errors on the same job (or a later
    /// job in the chunk when `keep_faults` is false) take precedence.
    ///
    /// Returns `Ok(true)` only under `keep_faults` when `current_job` itself
    /// failed (caller can skip remaining inputs of that job without recording
    /// a second fault).
    fn flush(
        &mut self,
        jobs: &[ScriptCheckJob],
        base_idx: usize,
        current_job: usize,
        keep_faults: bool,
        chunk_faults: &mut Vec<(usize, ConsensusError)>,
    ) -> Result<bool, ConsensusError> {
        if self.items.is_empty() {
            return Ok(false);
        }
        let drained = std::mem::take(&mut self.items);
        let mut batch_items = Vec::with_capacity(drained.len().min(P521_BATCH_FLUSH));
        let mut current_failed = false;
        for slice in drained.chunks(P521_BATCH_FLUSH) {
            batch_items.clear();
            batch_items.extend(slice.iter().map(|e| rbitcoin_p521::BatchItem {
                sig: &e.sig,
                pubkey: &e.pubkey,
                msg: &e.msg,
            }));
            if rbitcoin_p521::verify_batch(&batch_items) {
                continue;
            }
            for entry in slice {
                if !rbitcoin_p521::verify_parsed(&entry.sig, &entry.pubkey, &entry.msg) {
                    let err = annotate_script_err(
                        ConsensusError::Script("P521_SIG".into()),
                        &jobs[entry.job_idx - base_idx],
                        entry.input_index,
                    );
                    if !keep_faults {
                        return Err(err);
                    }
                    if self.last_fault_job != Some(entry.job_idx) {
                        self.last_fault_job = Some(entry.job_idx);
                        chunk_faults.push((entry.job_idx, err));
                    }
                    if entry.job_idx == current_job {
                        current_failed = true;
                    }
                }
            }
        }
        Ok(current_failed)
    }
}

/// Verify every input of a script job, or succeed when every input is pure
/// anyone-can-spend.
///
/// Pure anyone-can-spend is empty `scriptSig`, empty witness, and an
/// `OP_TRUE` scriptPubKey on every input. `OP_TRUE` alone still runs.
/// A later non-pure input skips leading pure inputs (they always pass) and
/// verifies from the first non-pure input onward.
///
/// One shared [`bitcoin::sighash::SighashCache`] per tx for typed paths (P2WPKH /
/// nested). P2TR hashes borrowed prevout scripts. Interpreter paths own a cache for the script eval so
/// multi-CHECKSIG (multisig) reuses midstate. Signet-heavy path is 1-input txs —
/// that case avoids the multi-input loop overhead.
///
/// Each input's amount and script are resolved once and passed down. The
/// BIP341 spent-output hash still walks every input when a taproot signature
/// commits to them.
///
/// On failure, [`ConsensusError::Script`] messages are annotated with `txid=` and
/// `vin=` so IBD logs name the failing spend (batch-first height alone is not enough).
pub fn verify_job_all_inputs(job: &ScriptCheckJob) -> Result<(), ConsensusError> {
    let batch = std::cell::RefCell::new(P521Batch::new());
    let jobs = std::slice::from_ref(job);
    let mut faults = Vec::new();
    verify_job_inputs_batched(job, jobs, 0, 0, &batch, false, &mut faults)?;
    let _ = batch.borrow_mut().flush(jobs, 0, 0, false, &mut faults)?;
    Ok(())
}

/// Verify a contiguous chunk of script jobs sharing one `P521Batch` so P-521
/// Schnorr signatures across jobs batch together up to `P521_BATCH_FLUSH`.
///
/// Under `keep_faults`, warn-and-apply faults are pushed into `chunk_faults`
/// (at most one fault per failing job) and verification continues; stop-class
/// errors (such as `ConsensusError::Internal`) stop immediately and are returned.
pub fn verify_script_chunk(
    jobs: &[ScriptCheckJob],
    base_idx: usize,
    failed: &std::sync::atomic::AtomicBool,
    keep_faults: bool,
    chunk_faults: &mut Vec<(usize, ConsensusError)>,
) -> Result<(), ConsensusError> {
    let batch = std::cell::RefCell::new(P521Batch::new());
    for (offset, job) in jobs.iter().enumerate() {
        if failed.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        let job_idx = base_idx + offset;
        match verify_job_inputs_batched(
            job,
            jobs,
            base_idx,
            job_idx,
            &batch,
            keep_faults,
            chunk_faults,
        ) {
            Ok(()) => {}
            Err(e) if keep_faults && crate::is_warn_and_apply(&e) => {
                chunk_faults.push((job_idx, e));
            }
            Err(e) => return Err(e),
        }
    }
    let last_job = base_idx + jobs.len().saturating_sub(1);
    let _ = batch
        .borrow_mut()
        .flush(jobs, base_idx, last_job, keep_faults, chunk_faults)?;
    Ok(())
}

/// Empty scriptSig, empty witness, and `OP_TRUE` scriptPubKey.
fn pure_anyone_can_spend(tx: &Transaction, index: crate::block::InputIndex, script: &[u8]) -> bool {
    let vin = &tx.input[index.get()];
    vin.script_sig.is_empty()
        && vin.witness.is_empty()
        && is_anyone_can_spend(bitcoin::script::Script::from_bytes(script))
}

/// Legacy jobs keep the static base row. A segwit job uses the stored row,
/// or fills one when the job has none.
fn midstate_row(job: &ScriptCheckJob) -> Result<&crate::TxScriptPrecompute, ConsensusError> {
    if job.skips_segwit_midstates() {
        Ok(interpreter::base_sig_precompute())
    } else {
        job.pre()
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_job_inputs_batched(
    job: &ScriptCheckJob,
    jobs: &[ScriptCheckJob],
    base_idx: usize,
    job_idx: usize,
    batch: &std::cell::RefCell<P521Batch>,
    keep_faults: bool,
    chunk_faults: &mut Vec<(usize, ConsensusError)>,
) -> Result<(), ConsensusError> {
    // JobTx may be shared wire Arc — always take &Transaction (not &JobTx).
    let tx: &Transaction = &job.tx;
    let mut inputs = job.inputs();
    let Some(first) = inputs.next() else {
        return Ok(());
    };
    let (value0, script0) = job.prevout_parts(first)?;
    let mut start_idx = 0usize;
    let mut first_loaded = Some((first, value0, script0));
    if pure_anyone_can_spend(tx, first, script0) {
        let mut found = None;
        for (offset, ii) in inputs.enumerate() {
            let (value, script) = job.prevout_parts(ii)?;
            if !pure_anyone_can_spend(tx, ii, script) {
                found = Some((offset + 1, ii, value, script));
                break;
            }
        }
        let Some((off, ii, val, spk)) = found else {
            return Ok(());
        };
        start_idx = off;
        first_loaded = Some((ii, val, spk));
    }
    let mut mark = batch.borrow().len();
    let mut cache = None;
    let pre = midstate_row(job)?;
    let tap_spent = crypto::TapSpentHashes::default();
    let res = (|| -> Result<(), ConsensusError> {
        let (first_ii, first_val, first_spk) = first_loaded.take().expect("loaded");
        verify_input_batched(
            job,
            first_ii,
            tx,
            &mut cache,
            pre,
            &tap_spent,
            Amount::from_sat(first_val),
            first_spk,
            Some((batch, job_idx)),
        )
        .map_err(|e| annotate_script_err(e, job, first_ii))?;
        if batch.borrow().len() >= P521_BATCH_FLUSH {
            if batch
                .borrow_mut()
                .flush(jobs, base_idx, job_idx, keep_faults, chunk_faults)?
            {
                return Ok(());
            }
            mark = 0;
        }
        for ii in job.inputs().skip(start_idx + 1) {
            let (value, script) = job.prevout_parts(ii)?;
            verify_input_batched(
                job,
                ii,
                tx,
                &mut cache,
                pre,
                &tap_spent,
                Amount::from_sat(value),
                script,
                Some((batch, job_idx)),
            )
            .map_err(|e| annotate_script_err(e, job, ii))?;
            if batch.borrow().len() >= P521_BATCH_FLUSH {
                if batch
                    .borrow_mut()
                    .flush(jobs, base_idx, job_idx, keep_faults, chunk_faults)?
                {
                    return Ok(());
                }
                mark = 0;
            }
        }
        Ok(())
    })();
    if res.is_err() {
        // Drop any P-521 sigs queued by this job before returning its sync error
        // (so an Internal or sync Script error is never masked or double-counted).
        batch.borrow_mut().truncate(mark);
    }
    res
}

/// Append `txid=… vin=…` to script errors for operator diagnosis.
#[doc(hidden)]
pub fn annotate_script_err(
    err: ConsensusError,
    job: &ScriptCheckJob,
    input_index: crate::block::InputIndex,
) -> ConsensusError {
    match err {
        ConsensusError::Script(msg) if !msg.contains("txid=") => {
            let txid = if job.txid != [0u8; 32] {
                bitcoin::Txid::from_byte_array(job.txid)
            } else {
                job.tx.compute_txid()
            };
            ConsensusError::Script(format!("{msg} txid={txid} vin={}", input_index.get()))
        }
        other => other,
    }
}

/// The failing input that [`annotate_script_err`] put at the end of `msg`.
pub fn script_err_input(msg: &str) -> Option<usize> {
    msg.rsplit_once(" vin=")?.1.parse().ok()
}

#[inline]
#[doc(hidden)]
pub fn sighash_cache<'a, 't>(
    cache: &'a mut Option<bitcoin::sighash::SighashCache<&'t Transaction>>,
    tx: &'t Transaction,
) -> &'a mut bitcoin::sighash::SighashCache<&'t Transaction> {
    cache.get_or_insert_with(|| bitcoin::sighash::SighashCache::new(tx))
}

/// Verify one input: native witness programs first, then legacy kind dispatch.
///
/// Layout (one classify, no dual typed/bare routes for the same program):
/// 1. If `witness_active` and spk is a BIP141 program → typed/unknown-version path
///    (malleation / wrong length / discourage / ACS). Never interpret as a bare script.
/// 2. Else classify once → P2PKH / P2SH / bare. Pre-segwit (`!witness_active`),
///    v0/v1 program templates fall through to the bare interpreter.
#[allow(clippy::too_many_arguments)] // spent output is passed in; verify does not resolve it again
pub fn verify_input<'a>(
    job: &ScriptCheckJob,
    input_index: crate::block::InputIndex,
    tx: &'a Transaction,
    cache: &mut Option<bitcoin::sighash::SighashCache<&'a Transaction>>,
    pre: &crate::TxScriptPrecompute,
    tap_spent: &crypto::TapSpentHashes,
    amount: Amount,
    script: &[u8],
) -> Result<(), ConsensusError> {
    verify_input_batched(
        job,
        input_index,
        tx,
        cache,
        pre,
        tap_spent,
        amount,
        script,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn verify_input_batched<'a, 'b>(
    job: &'b ScriptCheckJob,
    input_index: crate::block::InputIndex,
    tx: &'a Transaction,
    cache: &mut Option<bitcoin::sighash::SighashCache<&'a Transaction>>,
    pre: &crate::TxScriptPrecompute,
    tap_spent: &'b crypto::TapSpentHashes,
    amount: Amount,
    script: &'b [u8],
    p521_batch: Option<(&'b std::cell::RefCell<P521Batch>, usize)>,
) -> Result<(), ConsensusError>
where
    'a: 'b,
{
    let spk = bitcoin::script::Script::from_bytes(script);
    let input = &tx.input[input_index.get()];
    let has_witness = !input.witness.is_empty();

    if job.witness_active {
        if let Some((version, program)) = classify::witness_program(spk) {
            return verify_native_witness(
                job,
                input_index,
                tx,
                pre,
                tap_spent,
                version,
                program,
                amount,
                script,
                p521_batch,
            );
        }
    }

    let kind = classify::classify(spk);
    if job.witness_active && has_witness && !(matches!(kind, ScriptKind::P2sh) && job.bip16_active)
    {
        return Err(ConsensusError::Script("WITNESS_UNEXPECTED".into()));
    }

    match kind {
        ScriptKind::P2pkh(spk) => {
            if needs_interpreted_ecdsa(job) {
                return verify_bare(job, input_index, tx, amount, script);
            }
            // Fast path: exact `<sig> <pubkey>` scriptSig. Historical mainnet has
            // non-standard P2PKH scriptSigs that still leave a valid stack for
            // scriptPubKey (e.g. height 218596: "p2pkh scriptSig len"). Fall back
            // only for scriptSig *shape* errors (not DER/ECDSA), so bip66 failure
            // codes stay.
            match p2pkh::verify(job, input_index, tx, sighash_cache(cache, tx), spk) {
                Ok(()) => Ok(()),
                Err(e) if p2pkh_scriptsig_shape_error(&e) => {
                    verify_bare(job, input_index, tx, amount, script)
                }
                Err(e) => Err(e),
            }
        }
        ScriptKind::P2sh => {
            // Pre-BIP16: HASH160/EQUAL is a bare script (push data, hash, equal) —
            // do **not** treat the last push as a redeemScript. Mainnet 170060.
            if !job.bip16_active {
                return verify_bare(job, input_index, tx, amount, script);
            }
            let stack = nested::p2sh_script_sig_stack(job, input_index, tx, amount)?;
            if let Some(res) = nested::try_p2sh_nested_segwit(
                job,
                input_index,
                tx,
                sighash_cache(cache, tx),
                pre,
                &stack,
                amount,
                script,
            ) {
                return res;
            }
            if job.witness_active && has_witness {
                return Err(ConsensusError::Script("WITNESS_UNEXPECTED".into()));
            }
            nested::verify_p2sh_legacy(job, input_index, tx, stack, amount, script)
        }
        ScriptKind::Bare | ScriptKind::P2wpkh | ScriptKind::P2wsh | ScriptKind::P2tr => {
            verify_bare(job, input_index, tx, amount, script)
        }
    }
}

/// Core `IsPayToAnchor`: witness v1 program `Ns`.
#[doc(hidden)]
pub const PAY_TO_ANCHOR_PROGRAM: [u8; 2] = rbitcoin_primitives::P2A_PROGRAM;

/// BIP141 native witness program (any version). `scriptSig` must be empty.
///
/// Policy: a v1 32-byte program before Taproot and pay-to-anchor succeed
/// without DISCOURAGE_UPGRADABLE_WITNESS_PROGRAM, as in Core.
#[inline]
#[allow(clippy::too_many_arguments)]
fn verify_native_witness<'a, 'b>(
    job: &'b ScriptCheckJob,
    input_index: crate::block::InputIndex,
    tx: &'a Transaction,
    pre: &crate::TxScriptPrecompute,
    tap_spent: &'b crypto::TapSpentHashes,
    version: u8,
    program: &'b [u8],
    amount: Amount,
    script: &'b [u8],
    p521_batch: Option<(&'b std::cell::RefCell<P521Batch>, usize)>,
) -> Result<(), ConsensusError>
where
    'a: 'b,
{
    if !tx.input[input_index.get()].script_sig.is_empty() {
        return Err(ConsensusError::Script("WITNESS_MALLEATED".into()));
    }
    // Core runs the scriptPubKey first. A false program is EVAL_FALSE for every
    // version, including unknown ones, before anyone-can-spend success.
    if !bitcoin::script::read_scriptbool(program) {
        return Err(ConsensusError::Script("EVAL_FALSE".into()));
    }
    match (version, classify::program_len(program)) {
        (0, classify::ProgramLen::N20(keyhash)) if needs_interpreted_ecdsa(job) => {
            p2wpkh::verify_interpreted(job, input_index, tx, keyhash, amount)
        }
        (0, classify::ProgramLen::N20(keyhash)) => {
            p2wpkh::verify(job, input_index, tx, pre, keyhash, script, amount)
        }
        (0, classify::ProgramLen::N32(scripthash)) => {
            p2wsh::verify_with_scripthash(job, input_index, tx, scripthash, amount)
        }
        (0, classify::ProgramLen::Other(_)) => Err(ConsensusError::Script(
            "WITNESS_PROGRAM_WRONG_LENGTH".into(),
        )),
        (1, classify::ProgramLen::N32(output_key)) if job.taproot_active => {
            p2tr::verify(job, input_index, tx, tap_spent, amount, output_key, script)
        }
        (1, classify::ProgramLen::N32(_)) => Ok(()),
        (2, classify::ProgramLen::N32(root)) if job.waystone_active => p2mr::verify(
            job,
            input_index,
            tx,
            tap_spent,
            amount,
            root,
            script,
            p521_batch,
        ),
        (1, classify::ProgramLen::Other(prog)) if prog == PAY_TO_ANCHOR_PROGRAM => Ok(()),
        _ => {
            if job.discourage_upgradable_witness {
                return Err(ConsensusError::Script(
                    "DISCOURAGE_UPGRADABLE_WITNESS_PROGRAM".into(),
                ));
            }
            Ok(())
        }
    }
}

/// LOW_S / STRICTENC / NULLFAIL are interpreter policy. The typed P2PKH and
/// P2WPKH paths do not apply them, so those jobs use the interpreter.
#[doc(hidden)]
pub fn needs_interpreted_ecdsa(job: &ScriptCheckJob) -> bool {
    job.low_s || job.strictenc || job.nullfail
}

/// True when the P2PKH fast path failed because scriptSig is not exactly two
/// data pushes (still may be valid under the full interpreter).
#[doc(hidden)]
pub fn p2pkh_scriptsig_shape_error(err: &ConsensusError) -> bool {
    match err {
        ConsensusError::Script(msg) => {
            msg == "p2pkh scriptSig len"
                || msg == "p2pkh scriptSig"
                || msg == "p2pkh scriptSig op"
                || msg == "p2pkh scriptSig unexpected op"
        }
        _ => false,
    }
}

#[doc(hidden)]
pub fn verify_bare(
    job: &ScriptCheckJob,
    input_index: crate::block::InputIndex,
    tx: &Transaction,
    amount: Amount,
    script: &[u8],
) -> Result<(), ConsensusError> {
    // Fully run scriptSig, then scriptPubKey, sharing one stack. scriptSig is
    // not push-only in consensus for bare spends (SIGPUSHONLY is policy / BIP16-P2SH
    // only). Mainnet block 163685 has bare spends whose scriptSig runs
    // `OP_CODESEPARATOR` + `OP_CHECKMULTISIG` (sig left of codesep; pubkey script
    // after), then a pre-BIP65 `OP_NOP2`/`CLTV`+`DROP` scriptPubKey.
    let input = &tx.input[input_index.get()];
    let mut stack = Vec::new();
    let ss = input.script_sig.as_script();
    if !ss.as_bytes().is_empty() {
        let ctx_sig = interpreter::EvalContext::from_job(
            job,
            tx,
            input_index,
            amount,
            ss,
            interpreter::SigVersion::Base,
        )?;
        let _ = interpreter::eval_script(ss, &mut stack, &ctx_sig)?;
    }
    let spk = bitcoin::script::Script::from_bytes(script);
    let ctx = interpreter::EvalContext::from_job(
        job,
        tx,
        input_index,
        amount,
        spk,
        interpreter::SigVersion::Base,
    )?;
    // Base `eval_script` returns `Ok(true)` or `Err`. `Ok(false)` is tapscript
    // OP_SUCCESS, which this sigversion does not produce, so the top check always runs.
    interpreter::eval_script(spk, &mut stack, &ctx)?;
    if job.cleanstack {
        interpreter::require_clean_true(&stack)?;
    } else {
        interpreter::require_true_top(&stack)?;
    }
    Ok(())
}

/// Shared ECDSA / secp helpers for typed paths.
#[doc(hidden)]
pub mod crypto {
    use bitcoin::hashes::Hash;
    use bitcoin::secp256k1::{ecdsa, Message, PublicKey, Secp256k1, VerifyOnly};
    use rbitcoin_primitives::sha256::Sha256Engine;
    use std::sync::OnceLock;

    use crate::error::ConsensusError;
    use crate::tx_precompute::enc;

    thread_local! {
        pub static SECP: Secp256k1<VerifyOnly> = Secp256k1::verification_only();
    }

    #[cfg(debug_assertions)]
    thread_local! {
        /// Legacy signature hashes this thread computed.
        static LEGACY_HASHES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn legacy_hashes() -> u64 {
        LEGACY_HASHES.get()
    }

    /// Parse DER signature + **raw** sighash type byte (as `u32`).
    ///
    /// Important: do **not** run the type through `EcdsaSighashType::from_consensus`
    /// before legacy `SignatureHash`. That maps `0 → SIGHASH_ALL(1)`, but mainnet
    /// has historical spends signed with hashtype **0** (block 110300 and others).
    /// Core hashes with the raw byte; we must too. (**RB-002** in
    /// `docs/rust-bitcoin-limitations.md`.)
    ///
    /// Matches Bitcoin Core:
    /// - Always parse with **lax** DER (`ecdsa_signature_parse_der_lax`). Never prefer
    ///   strict `from_der` first: for some pre-BIP66 encodings (e.g. high-bit S without
    ///   `0x00` pad, mainnet block 140493) libsecp `from_der` returns `Ok` with a
    ///   **wrong** (R,S) while `from_der_lax` recovers the OpenSSL-era values that
    ///   actually verify. (**RB-004**.)
    /// - When `strict_der` (BIP66 / `SCRIPT_VERIFY_DERSIG`), enforce
    ///   [`is_valid_signature_encoding`] on the full push (DER + hashtype) *before*
    ///   the lax parse — same split as Core's `CheckSignatureEncoding` + lax verify.
    pub fn parse_der_sig(
        sig_raw: &[u8],
        strict_der: bool,
    ) -> Result<(ecdsa::Signature, u32), ConsensusError> {
        if sig_raw.is_empty() {
            return Err(ConsensusError::Script("empty sig".into()));
        }
        if strict_der && !is_valid_signature_encoding(sig_raw) {
            return Err(ConsensusError::Script("der sig".into()));
        }
        let (&sighash_byte, der) = sig_raw
            .split_last()
            .ok_or_else(|| ConsensusError::Script("der sig".into()))?;
        let sighash_ty = u32::from(sighash_byte);
        let sig = ecdsa::Signature::from_der_lax(der)
            .map_err(|_| ConsensusError::Script("der sig".into()))?;
        Ok((sig, sighash_ty))
    }

    /// BIP66 strict DER signature encoding.
    ///
    /// `sig` is the full scriptSig push including the trailing hashtype byte.
    /// Rejects non-minimal integer encodings (high-bit without `0x00` pad, excess
    /// leading zeros). Used only when BIP66 is active; pre-BIP66 relies on lax parse.
    pub fn is_valid_signature_encoding(sig: &[u8]) -> bool {
        // Format: 0x30 [total-length] 0x02 [R-length] [R] 0x02 [S-length] [S] [sighash]
        // Minimum: 0x30 0x06 0x02 0x01 0x00 0x02 0x01 0x00 [ht] → 9 bytes
        // Maximum: 73 bytes (with 33-byte R/S and hashtype)
        if sig.len() < 9 || sig.len() > 73 {
            return false;
        }
        if sig[0] != 0x30 {
            return false;
        }
        // Length byte covers everything after it except hashtype.
        if sig[1] as usize != sig.len().wrapping_sub(3) {
            return false;
        }
        if sig[2] != 0x02 {
            return false;
        }
        let len_r = sig[3] as usize;
        if len_r == 0 {
            return false;
        }
        if 5 + len_r >= sig.len() {
            return false;
        }
        if sig[4 + len_r] != 0x02 {
            return false;
        }
        let len_s = sig[5 + len_r] as usize;
        if len_s == 0 {
            return false;
        }
        if len_r + len_s + 7 != sig.len() {
            return false;
        }
        if sig[4] & 0x80 != 0 {
            return false;
        }
        if len_r > 1 && sig[4] == 0x00 && (sig[5] & 0x80) == 0 {
            return false;
        }
        let s0 = 6 + len_r;
        if sig[s0] & 0x80 != 0 {
            return false;
        }
        if len_s > 1 && sig[s0] == 0x00 && (sig[s0 + 1] & 0x80) == 0 {
            return false;
        }
        true
    }

    pub fn parse_pubkey(raw: &[u8]) -> Result<PublicKey, ConsensusError> {
        PublicKey::from_slice(raw).map_err(|_| ConsensusError::Script("pubkey".into()))
    }

    /// True when S ≤ n/2 (already low).
    ///
    /// Compares compact form before/after libsecp `normalize_s` (this crate's
    /// `normalize_s` returns `()`, not a bool).
    pub fn is_low_der_s(sig: &ecdsa::Signature) -> bool {
        let before = sig.serialize_compact();
        let mut n = *sig;
        n.normalize_s();
        before == n.serialize_compact()
    }

    /// Base hashtype in {ALL,NONE,SINGLE}, optional ACP.
    pub fn is_defined_hashtype(sig_raw: &[u8]) -> bool {
        if sig_raw.is_empty() {
            return false;
        }
        let ht = sig_raw[sig_raw.len() - 1];
        let base = ht & !0x80; // strip SIGHASH_ANYONECANPAY
        (1..=3).contains(&base) // ALL=1 NONE=2 SINGLE=3
    }

    /// STRICTENC: 02/03+32 or 04+64. Hybrid 06/07 keys are rejected.
    pub fn is_compressed_or_uncompressed_pubkey(pk: &[u8]) -> bool {
        match pk.first() {
            Some(0x02 | 0x03) if pk.len() == 33 => true,
            Some(0x04) if pk.len() == 65 => true,
            _ => false,
        }
    }

    /// WITNESS_PUBKEYTYPE: 02/03 + 32 bytes only.
    pub fn is_compressed_pubkey(pk: &[u8]) -> bool {
        matches!(pk.first(), Some(0x02 | 0x03)) && pk.len() == 33
    }

    /// BIP143 signature hash with **raw** `nHashType` (last byte of the sig push).
    ///
    /// `script_code` is the BIP143 scriptCode (for P2WPKH: the
    /// `OP_DUP OP_HASH160 <keyhash> OP_EQUALVERIFY OP_CHECKSIG` template; for
    /// P2WSH: the witness script).
    pub fn bip143_signature_hash(
        tx: &bitcoin::Transaction,
        input_index: crate::block::InputIndex,
        script_code: &bitcoin::Script,
        amount: bitcoin::Amount,
        raw_ty: u32,
        pre: &crate::TxScriptPrecompute,
    ) -> Result<[u8; 32], ConsensusError> {
        use bitcoin::sighash::EcdsaSighashType;

        use EcdsaSighashType::*;
        let mapped = EcdsaSighashType::from_consensus(raw_ty);
        // `split_anyonecanpay_flag` is crate-private in rust-bitcoin 0.32.
        let anyone_can_pay = matches!(
            mapped,
            AllPlusAnyoneCanPay | NonePlusAnyoneCanPay | SinglePlusAnyoneCanPay
        );
        let base = match mapped {
            None | NonePlusAnyoneCanPay => None,
            Single | SinglePlusAnyoneCanPay => Single,
            _ => All,
        };
        let zero = [0u8; 32];

        let hash_prevouts: [u8; 32] = if !anyone_can_pay {
            pre.hash_prevouts()
        } else {
            zero
        };

        let hash_sequence: [u8; 32] = if !anyone_can_pay && base != Single && base != None {
            pre.hash_sequence()
        } else {
            zero
        };

        let hash_outputs: [u8; 32] = if base != Single && base != None {
            pre.hash_outputs()
        } else if base == Single && input_index.get() < tx.output.len() {
            let mut eng = Sha256Engine::new();
            enc(&mut eng, &tx.output[input_index.get()]);
            eng.finish_double()
        } else {
            zero
        };

        let mut eng = Sha256Engine::new();
        enc(&mut eng, &tx.version);
        eng.input(&hash_prevouts);
        eng.input(&hash_sequence);
        {
            let txin = &tx.input[input_index.get()];
            enc(&mut eng, &txin.previous_output);
            enc(&mut eng, script_code);
            enc(&mut eng, &amount);
            enc(&mut eng, &txin.sequence);
        }
        eng.input(&hash_outputs);
        enc(&mut eng, &tx.lock_time);
        // Core: raw nHashType as uint32 LE — not the normalized enum value.
        eng.input(&raw_ty.to_le_bytes());
        Ok(eng.finish_double())
    }

    /// P2WPKH BIP143 hash: `script_pubkey` is native spk **or** nested redeem (`00 14 <20>`).
    ///
    /// The scriptCode `OP_DUP OP_HASH160 <keyhash> OP_EQUALVERIFY OP_CHECKSIG`
    /// is built on the stack and hashed by [`bip143_signature_hash`].
    pub fn bip143_p2wpkh_signature_hash(
        tx: &bitcoin::Transaction,
        input_index: crate::block::InputIndex,
        script_pubkey: &bitcoin::Script,
        amount: bitcoin::Amount,
        raw_ty: u32,
        pre: &crate::TxScriptPrecompute,
    ) -> Result<[u8; 32], ConsensusError> {
        use rbitcoin_primitives::{P2PKH_PREFIX, P2PKH_SUFFIX};
        if !script_pubkey.is_p2wpkh() {
            return Err(ConsensusError::Script("bip143 not p2wpkh".into()));
        }
        let mut script_code = [0u8; 25];
        script_code[..3].copy_from_slice(&P2PKH_PREFIX);
        script_code[3..23].copy_from_slice(&script_pubkey.as_bytes()[2..]);
        script_code[23..].copy_from_slice(&P2PKH_SUFFIX);
        bip143_signature_hash(
            tx,
            input_index,
            bitcoin::Script::from_bytes(&script_code),
            amount,
            raw_ty,
            pre,
        )
    }

    /// P2WSH / WitnessV0 BIP143 using [`crate::TxPrecompute`] midstates.
    pub fn bip143_p2wsh_signature_hash(
        tx: &bitcoin::Transaction,
        input_index: crate::block::InputIndex,
        witness_script: &bitcoin::Script,
        amount: bitcoin::Amount,
        raw_ty: u32,
        pre: &crate::TxScriptPrecompute,
    ) -> Result<[u8; 32], ConsensusError> {
        bip143_signature_hash(tx, input_index, witness_script, amount, raw_ty, pre)
    }

    /// Core `PrecomputedTransactionData` spent-output half: BIP341
    /// `sha_amounts` and `sha_scriptpubkeys`, plus `bip-wayscript`
    /// `sha_annexes`. One per tx, filled lazily by the first signature check
    /// that commits to them.
    ///
    /// Hashes borrowed script bytes from the job. Does not build `TxOut`.
    #[derive(Default)]
    pub struct TapSpentHashes {
        spent: std::cell::OnceCell<[[u8; 32]; 2]>,
        sha_annexes: std::cell::OnceCell<[u8; 32]>,
    }

    /// True when `spk` is a P2MR output (`OP_2 <32-byte program>`).
    #[doc(hidden)]
    pub fn is_p2mr_spk(spk: &[u8]) -> bool {
        spk.len() == 34
            && spk[0] == rbitcoin_primitives::OP_PUSHNUM_2
            && spk[1] == rbitcoin_primitives::OP_PUSHBYTES_32
    }

    impl TapSpentHashes {
        #[doc(hidden)]
        pub fn get(
            &self,
            job: &crate::block::ScriptCheckJob,
        ) -> Result<[[u8; 32]; 2], ConsensusError> {
            if let Some(hashes) = self.spent.get() {
                return Ok(*hashes);
            }
            let mut failed: Option<ConsensusError> = None;
            let mut spent = job.pre()?.clone();
            let ok = spent.finish_spent_parts(job.inputs(), |i| match job.prevout_parts(i) {
                Ok((value, script)) => Some((value as i64, script)),
                Err(e) => {
                    failed = Some(e);
                    None
                }
            });
            if !ok {
                // `failed` is set whenever the callback returns `None`.
                return Err(
                    failed.unwrap_or(ConsensusError::Script("tapscript sighash prevouts".into()))
                );
            }
            let hashes = [
                spent.sha_amounts.expect("finish_spent set amounts"),
                spent.sha_scriptpubkeys.expect("finish_spent set scripts"),
            ];
            Ok(*self.spent.get_or_init(|| hashes))
        }

        /// `bip-wayscript` `sha_annexes`: SHA256 over every input's annex
        /// (`compact_size(len) || annex` for P2MR inputs with an annex, `0x00`
        /// otherwise). Cached once per transaction.
        #[doc(hidden)]
        pub fn sha_annexes(
            &self,
            job: &crate::block::ScriptCheckJob,
        ) -> Result<[u8; 32], ConsensusError> {
            if let Some(hash) = self.sha_annexes.get() {
                return Ok(*hash);
            }
            use bitcoin::consensus::encode::VarInt;
            let mut eng = Sha256Engine::new();
            for i in job.inputs() {
                let (_, spk) = job.prevout_parts(i)?;
                if is_p2mr_spk(spk) {
                    if let Some(annex) = super::p2tr::bip341_annex(&job.tx.input[i.get()].witness) {
                        enc(&mut eng, &VarInt(annex.len() as u64));
                        eng.input(annex);
                        continue;
                    }
                }
                eng.input(&[0u8]);
            }
            let hash = eng.finish();
            Ok(*self.sha_annexes.get_or_init(|| hash))
        }
    }

    /// `bip-wayscript` `leaf_path_hash`: `hash_TapLeafPath(tapleaf_hash || merkle_path)`.
    #[doc(hidden)]
    pub fn leaf_path_hash(tapleaf_hash: bitcoin::TapLeafHash, merkle_path: &[u8]) -> [u8; 32] {
        static TAP_LEAF_PATH: OnceLock<Sha256Engine> = OnceLock::new();
        let mut eng = tagged_engine(&TAP_LEAF_PATH, b"TapLeafPath");
        eng.input(tapleaf_hash.as_byte_array());
        eng.input(merkle_path);
        eng.finish()
    }

    /// `bip-wayscript` sequential hybrid combiner: `hash_TapCombine(msg || sig)`.
    #[doc(hidden)]
    pub fn tap_combine(msg: &[u8; 32], sig: &[u8]) -> [u8; 32] {
        static TAP_COMBINE: OnceLock<Sha256Engine> = OnceLock::new();
        let mut eng = tagged_engine(&TAP_COMBINE, b"TapCombine");
        eng.input(msg);
        eng.input(sig);
        eng.finish()
    }

    /// SHA256 of `compact_size(annex) || annex` (BIP341, annex includes `0x50`).
    pub fn annex_hash(annex: &[u8]) -> [u8; 32] {
        use bitcoin::consensus::encode::VarInt;

        let mut eng = Sha256Engine::new();
        enc(&mut eng, &VarInt(annex.len() as u64));
        eng.input(annex);
        eng.finish()
    }

    /// BIP341 signature hash. `leaf` is `None` on the key path (ext flag 0)
    /// and `Some((tapleaf, codesep))` on the script path (ext flag 1).
    ///
    /// Prevout scripts are borrowed from `job`. This does not allocate `TxOut`.
    #[allow(clippy::too_many_arguments)] // spent output is passed in; ANYONECANPAY does not resolve it again
    pub fn tap_signature_hash(
        job: &crate::block::ScriptCheckJob,
        input_index: crate::block::InputIndex,
        hash_type: bitcoin::sighash::TapSighashType,
        spent: &TapSpentHashes,
        annex_hash: Option<[u8; 32]>,
        leaf: Option<(bitcoin::TapLeafHash, u32, u8)>,
        single_output_hash: &std::cell::OnceCell<Option<[u8; 32]>>,
        spent_value: u64,
        spent_script: &[u8],
    ) -> Result<[u8; 32], ConsensusError> {
        const SIGHASH_ALL: u8 = 0x01;
        const SIGHASH_SINGLE: u8 = 0x03;
        const SIGHASH_ANYONECANPAY: u8 = 0x80;

        let tx = &*job.tx;
        let txin = &tx.input[input_index.get()];
        let pre = job.pre()?;
        let hash_type = hash_type as u8;
        let output_type = match hash_type {
            0 => SIGHASH_ALL,
            ty => ty & 0x03,
        };
        let anyone_can_pay = hash_type & SIGHASH_ANYONECANPAY != 0;
        let ext_flag = u8::from(leaf.is_some());

        static TAP_SIGHASH: OnceLock<Sha256Engine> = OnceLock::new();
        let mut eng = tagged_engine(&TAP_SIGHASH, b"TapSighash");
        eng.input(&[0, hash_type]);
        enc(&mut eng, &tx.version);
        enc(&mut eng, &tx.lock_time);
        if !anyone_can_pay {
            let [sha_amounts, sha_scriptpubkeys] = spent.get(job)?;
            eng.input(&pre.sha_prevouts);
            eng.input(&sha_amounts);
            eng.input(&sha_scriptpubkeys);
            eng.input(&pre.sha_sequences);
        }
        if output_type == SIGHASH_ALL {
            eng.input(&pre.sha_outputs);
        }
        eng.input(&[(ext_flag << 1) + u8::from(annex_hash.is_some())]);
        if anyone_can_pay {
            enc(&mut eng, &txin.previous_output);
            enc(&mut eng, &spent_value);
            enc(&mut eng, bitcoin::Script::from_bytes(spent_script));
            enc(&mut eng, &txin.sequence);
        } else {
            eng.input(&(input_index.get() as u32).to_le_bytes());
        }
        if let Some(annex_hash) = &annex_hash {
            eng.input(annex_hash);
        }
        if output_type == SIGHASH_SINGLE {
            let output_hash = single_output_hash.get_or_init(|| {
                tx.output.get(input_index.get()).map(|out| {
                    let mut out_eng = Sha256Engine::new();
                    enc(&mut out_eng, out);
                    out_eng.finish()
                })
            });
            let output_hash = output_hash
                .ok_or_else(|| ConsensusError::Script("tapscript sighash single".into()))?;
            eng.input(&output_hash);
        }
        if let Some((tapleaf_hash, codeseparator_pos, key_version)) = leaf {
            eng.input(tapleaf_hash.as_byte_array());
            eng.input(&[key_version]);
            eng.input(&codeseparator_pos.to_le_bytes());
        }
        Ok(eng.finish())
    }

    /// `bip-wayscript` epoch-`0x01` signature message hash.
    #[allow(clippy::too_many_arguments)] // matches tap_signature_hash shape without allocating a wrapper
    pub fn wayscript_signature_hash(
        job: &crate::block::ScriptCheckJob,
        input_index: crate::block::InputIndex,
        hash_type: bitcoin::sighash::TapSighashType,
        spent: &TapSpentHashes,
        annex_hash: Option<[u8; 32]>,
        leaf_path_hash: [u8; 32],
        pubkey: &[u8],
        codeseparator_pos: u32,
        single_output_hash: &std::cell::OnceCell<Option<[u8; 32]>>,
        spent_value: u64,
        spent_script: &[u8],
    ) -> Result<[u8; 32], ConsensusError> {
        const SIGHASH_ALL: u8 = 0x01;
        const SIGHASH_SINGLE: u8 = 0x03;
        const SIGHASH_ANYONECANPAY: u8 = 0x80;

        let hash_type = hash_type as u8;
        let output_type = hash_type & 0x03;
        let anyone_can_pay = hash_type & SIGHASH_ANYONECANPAY != 0;
        if hash_type == 0 || !matches!(output_type, 1..=3) {
            return Err(ConsensusError::Script("WAYSCRIPT_SIG_HASHTYPE".into()));
        }
        let tx = &*job.tx;
        let txin = &tx.input[input_index.get()];
        let pre = job.pre()?;

        static TAP_SIGHASH: OnceLock<Sha256Engine> = OnceLock::new();
        let mut eng = tagged_engine(&TAP_SIGHASH, b"TapSighash");
        eng.input(&[0x01, hash_type]);
        enc(&mut eng, &tx.version);
        enc(&mut eng, &tx.lock_time);
        if !anyone_can_pay {
            let [sha_amounts, sha_scriptpubkeys] = spent.get(job)?;
            let sha_annexes = spent.sha_annexes(job)?;
            eng.input(&pre.sha_prevouts);
            eng.input(&sha_amounts);
            eng.input(&sha_scriptpubkeys);
            eng.input(&pre.sha_sequences);
            eng.input(&sha_annexes);
        }
        if output_type == SIGHASH_ALL {
            eng.input(&pre.sha_outputs);
        }
        eng.input(&[2 + u8::from(annex_hash.is_some())]);
        if anyone_can_pay {
            enc(&mut eng, &txin.previous_output);
            enc(&mut eng, &spent_value);
            enc(&mut eng, bitcoin::Script::from_bytes(spent_script));
            enc(&mut eng, &txin.sequence);
            if let Some(annex_hash) = &annex_hash {
                eng.input(annex_hash);
            }
        } else {
            eng.input(&(input_index.get() as u32).to_le_bytes());
        }
        if output_type == SIGHASH_SINGLE {
            let output_hash = single_output_hash.get_or_init(|| {
                tx.output.get(input_index.get()).map(|out| {
                    let mut out_eng = Sha256Engine::new();
                    enc(&mut out_eng, out);
                    out_eng.finish()
                })
            });
            let output_hash = output_hash
                .ok_or_else(|| ConsensusError::Script("WAYSCRIPT_SIG_HASHTYPE".into()))?;
            eng.input(&output_hash);
        }
        eng.input(&leaf_path_hash);
        eng.input(pubkey);
        eng.input(&codeseparator_pos.to_le_bytes());
        Ok(eng.finish())
    }

    /// Core `ScriptExecutionData` for one tapscript or Wayscript spend: the
    /// sighash inputs that do not change between its signature opcodes.
    ///
    /// CPU trade: the tapleaf/path and annex hashes come in once per
    /// script-path input, the SIGHASH_SINGLE output hash is filled on first
    /// use, and the spent-output/annex hashes once per tx through
    /// [`TapSpentHashes`].
    pub struct TapscriptExecData<'a> {
        job: &'a crate::block::ScriptCheckJob,
        input_index: crate::block::InputIndex,
        spent: &'a TapSpentHashes,
        tapleaf_hash: bitcoin::TapLeafHash,
        leaf_path_hash: Option<[u8; 32]>,
        spent_value: u64,
        spent_script: &'a [u8],
        annex_hash: Option<[u8; 32]>,
        single_output_hash: std::cell::OnceCell<Option<[u8; 32]>>,
    }

    impl<'a> TapscriptExecData<'a> {
        /// `annex` is the BIP341 annex including its `0x50` tag. `spent`
        /// belongs to `job`'s transaction. `spent_script` is that input's
        /// scriptPubKey.
        pub fn new(
            job: &'a crate::block::ScriptCheckJob,
            input_index: crate::block::InputIndex,
            spent: &'a TapSpentHashes,
            tapleaf_hash: bitcoin::TapLeafHash,
            spent_value: u64,
            spent_script: &'a [u8],
            annex: Option<&[u8]>,
        ) -> Self {
            Self {
                job,
                input_index,
                spent,
                tapleaf_hash,
                leaf_path_hash: None,
                spent_value,
                spent_script,
                annex_hash: annex.map(annex_hash),
                single_output_hash: std::cell::OnceCell::new(),
            }
        }

        /// Construct execution data for a Wayscript (`0xc2`) P2MR spend.
        #[allow(clippy::too_many_arguments)] // matches `new` plus `leaf_path_hash`
        pub fn new_wayscript(
            job: &'a crate::block::ScriptCheckJob,
            input_index: crate::block::InputIndex,
            spent: &'a TapSpentHashes,
            tapleaf_hash: bitcoin::TapLeafHash,
            leaf_path_hash: [u8; 32],
            spent_value: u64,
            spent_script: &'a [u8],
            annex: Option<&[u8]>,
        ) -> Self {
            let mut exec = Self::new(
                job,
                input_index,
                spent,
                tapleaf_hash,
                spent_value,
                spent_script,
                annex,
            );
            exec.leaf_path_hash = Some(leaf_path_hash);
            exec
        }

        /// BIP341 signature message hash with BIP342 extension (Core
        /// `SignatureHashSchnorr`, `SigVersion::TAPSCRIPT`).
        pub fn signature_hash(
            &self,
            hash_type: bitcoin::sighash::TapSighashType,
            codeseparator_pos: u32,
            key_version: u8,
        ) -> Result<[u8; 32], ConsensusError> {
            tap_signature_hash(
                self.job,
                self.input_index,
                hash_type,
                self.spent,
                self.annex_hash,
                Some((self.tapleaf_hash, codeseparator_pos, key_version)),
                &self.single_output_hash,
                self.spent_value,
                self.spent_script,
            )
        }

        /// `bip-wayscript` epoch-`0x01` signature message hash.
        pub fn wayscript_signature_hash(
            &self,
            hash_type: bitcoin::sighash::TapSighashType,
            codeseparator_pos: u32,
            pubkey: &[u8],
        ) -> Result<[u8; 32], ConsensusError> {
            let leaf_path_hash = self.leaf_path_hash.ok_or(ConsensusError::Internal(
                "wayscript spend without leaf path hash",
            ))?;
            wayscript_signature_hash(
                self.job,
                self.input_index,
                hash_type,
                self.spent,
                self.annex_hash,
                leaf_path_hash,
                pubkey,
                codeseparator_pos,
                &self.single_output_hash,
                self.spent_value,
                self.spent_script,
            )
        }
    }

    /// Verify ECDSA under **Bitcoin consensus** rules.
    ///
    /// libsecp256k1 rejects high-S signatures, but high-S has never been a
    /// consensus failure on Bitcoin (BIP146 unactivated). Bitcoin Core normalizes
    /// S before verify (`ecdsa_signature_normalize`) — we do the same so early
    /// mainnet P2PK spends (e.g. block 183) accept.
    pub fn verify_ecdsa(msg_bytes: [u8; 32], sig: &ecdsa::Signature, pubkey: &PublicKey) -> bool {
        let msg = Message::from_digest(msg_bytes);
        let mut normalized = *sig;
        normalized.normalize_s();
        SECP.with(|secp| secp.verify_ecdsa(&msg, &normalized, pubkey).is_ok())
    }

    pub fn hash160(data: &[u8]) -> [u8; 20] {
        use bitcoin::hashes::ripemd160;
        let sha = rbitcoin_primitives::sha256::sha256(data);
        *ripemd160::Hash::hash(&sha).as_byte_array()
    }

    pub fn sha256(data: &[u8]) -> [u8; 32] {
        rbitcoin_primitives::sha256::sha256(data)
    }

    /// Legacy signature hash of one input. `SIGHASH_SINGLE` with no output
    /// at the input's index hashes to one, as in Core. `None` when the
    /// input index is out of range.
    pub(crate) fn legacy_signature_hash(
        cache: &bitcoin::sighash::SighashCache<&bitcoin::Transaction>,
        input_index: usize,
        script_code: &bitcoin::Script,
        raw_ty: u32,
    ) -> Option<[u8; 32]> {
        #[cfg(debug_assertions)]
        LEGACY_HASHES.set(LEGACY_HASHES.get() + 1);
        let mut eng = bitcoin::io::FromStd::new(Sha256Engine::new());
        let single_bug = cache
            .legacy_encode_signing_data_to(&mut eng, input_index, script_code, raw_ty)
            .is_sighash_single_bug()
            .ok()?;
        if single_bug {
            let mut one = [0u8; 32];
            one[0] = 1;
            return Some(one);
        }
        Some(eng.into_inner().finish_double())
    }

    /// An engine for a BIP340 tagged hash, with `SHA256(tag) || SHA256(tag)`
    /// already hashed. `cell` keeps that state for one tag.
    pub(crate) fn tagged_engine(cell: &'static OnceLock<Sha256Engine>, tag: &[u8]) -> Sha256Engine {
        cell.get_or_init(|| {
            let tag_hash = rbitcoin_primitives::sha256::sha256(tag);
            let mut eng = Sha256Engine::new();
            eng.input(&tag_hash);
            eng.input(&tag_hash);
            eng
        })
        .clone()
    }

    pub fn sha1(data: &[u8]) -> [u8; 20] {
        use bitcoin_hashes::Hash as _;
        *bitcoin_hashes::sha1::Hash::hash(data).as_byte_array()
    }
}
