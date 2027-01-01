//! P-521 Schnorr signature verification (`bip-schnorr-secp521r1`), from the
//! libsecp521r1 C library vendored under `libsecp521r1/` (see `README.md`).
//!
//! This crate is the one place that calls it.

use std::cell::RefCell;
use std::ffi::{c_int, c_uchar, c_uint};
use std::ptr;
use std::sync::Once;

/// P-521 public key length: typed `packed66` (byte 0 in `0x08..=0x0b`, then
/// the low 520 bits of `x`).
pub const P521_PUBKEY_LEN: usize = 66;
/// P-521 Schnorr signature length: typed header byte (0x18..=0x1f), 65 bytes
/// of `x(R)`, and 65 bytes of `s`.
#[doc(hidden)]
pub const P521_SIG_LEN: usize = 131;

/// `SECP521R1_CONTEXT_NONE`: builds `ecmult_gen_ctx` for signing and keygen.
const SECP521R1_CONTEXT_NONE: c_uint = 1;
/// `SECP521R1_EC_PACKED`: 66-byte typed `(x, y-parity)` encoding.
const SECP521R1_EC_PACKED: c_uint = (1 << 1) | (1 << 9);
/// Scratch-space budget for P-521 batch verification (covers 64-sig batches =
/// 128 Strauss points).
const BATCH_SCRATCH_BYTES: usize = 512 * 1024;

/// `secp521r1_pubkey` (`secp521r1.h`): opaque bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct P521Pubkey {
    data: [c_uchar; 132],
}

/// Parsed, validated secp521r1 public key (66-byte typed `packed66`).
#[derive(Clone, Copy)]
pub struct Pubkey(P521Pubkey);

impl Pubkey {
    /// Parse a 66-byte typed `packed66` secp521r1 public key.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        selftest();
        // Only the 66-byte typed packed66 key: the C parser also takes SEC1
        // compressed and uncompressed keys, which are not P-521 Wayscript keys,
        // so the length passed is the constant, never the caller's.
        if bytes.len() != P521_PUBKEY_LEN {
            return None;
        }
        let mut pk = P521Pubkey { data: [0; 132] };
        // SAFETY: `bytes` is 66 bytes, `pk` is a valid out-parameter, and the
        // static context supports parsing.
        let ok = unsafe {
            secp521r1_ec_pubkey_parse(
                secp521r1_context_static,
                &mut pk,
                bytes.as_ptr(),
                P521_PUBKEY_LEN,
            ) == 1
        };
        ok.then_some(Self(pk))
    }
}

/// One entry in a [`verify_batch`] call.
#[derive(Clone, Copy)]
pub struct BatchItem<'a> {
    pub sig: &'a [u8; P521_SIG_LEN],
    pub pubkey: &'a Pubkey,
    pub msg: &'a [u8],
}

/// `secp521r1_keypair` (`secp521r1_extrakeys.h`): opaque bytes.
#[repr(C)]
struct P521Keypair {
    data: [c_uchar; 198],
}

/// `secp521r1_scratch_space`: opaque scratch arena for batch verification.
#[repr(C)]
struct P521ScratchSpace {
    _data: (),
    _marker: std::marker::PhantomData<(*mut u8, std::marker::PhantomPinned)>,
}

/// Owns a thread-local `secp521r1_scratch_space` destroyed on thread exit.
struct ScratchGuard(*mut P521ScratchSpace);

impl Drop for ScratchGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `secp521r1_scratch_space_create` on
        // `secp521r1_context_static` and is destroyed once.
        unsafe { secp521r1_scratch_space_destroy(secp521r1_context_static, self.0) };
    }
}

/// `secp521r1_context`: only ever behind a pointer. Opaque as the
/// Rustonomicon advises: neither `Send`, `Sync` nor `Unpin`.
#[repr(C)]
struct P521Context {
    _data: (),
    _marker: std::marker::PhantomData<(*mut u8, std::marker::PhantomPinned)>,
}

/// Owns a heap-allocated `secp521r1_context` for test keygen/signing.
struct SignContext(*mut P521Context);

impl Drop for SignContext {
    fn drop(&mut self) {
        // SAFETY: `self.0` is non-null (asserted at creation), came from
        // `secp521r1_context_create`, and is destroyed once.
        unsafe { secp521r1_context_destroy(self.0) };
    }
}

fn wipe_bytes(buf: &mut [u8]) {
    for b in buf {
        // SAFETY: `b` is a valid exclusive reference inside `buf`.
        unsafe { ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

extern "C" {
    static secp521r1_context_static: *const P521Context;
    fn secp521r1_selftest();
    fn secp521r1_context_create(flags: c_uint) -> *mut P521Context;
    fn secp521r1_context_destroy(ctx: *mut P521Context);
    fn secp521r1_scratch_space_create(
        ctx: *const P521Context,
        size: usize,
    ) -> *mut P521ScratchSpace;
    fn secp521r1_scratch_space_destroy(ctx: *const P521Context, scratch: *mut P521ScratchSpace);
    fn secp521r1_ec_pubkey_parse(
        ctx: *const P521Context,
        pubkey: *mut P521Pubkey,
        input: *const c_uchar,
        inputlen: usize,
    ) -> c_int;
    fn secp521r1_ec_pubkey_serialize(
        ctx: *const P521Context,
        output: *mut c_uchar,
        outputlen: *mut usize,
        pubkey: *const P521Pubkey,
        flags: c_uint,
    ) -> c_int;
    fn secp521r1_ec_seckey_parse_typed(
        ctx: *const P521Context,
        seckey66: *mut c_uchar,
        input66: *const c_uchar,
    ) -> c_int;
    fn secp521r1_keypair_create(
        ctx: *const P521Context,
        keypair: *mut P521Keypair,
        seckey66: *const c_uchar,
    ) -> c_int;
    fn secp521r1_keypair_pub(
        ctx: *const P521Context,
        pubkey: *mut P521Pubkey,
        keypair: *const P521Keypair,
    ) -> c_int;
    fn secp521r1_schnorrsig_sign(
        ctx: *const P521Context,
        sig131: *mut c_uchar,
        msg: *const c_uchar,
        msglen: usize,
        keypair: *const P521Keypair,
        aux_rand32: *const c_uchar,
    ) -> c_int;
    fn secp521r1_schnorrsig_verify(
        ctx: *const P521Context,
        sig131: *const c_uchar,
        msg: *const c_uchar,
        msglen: usize,
        pubkey: *const P521Pubkey,
    ) -> c_int;
    fn secp521r1_schnorrsig_verify_batch(
        ctx: *const P521Context,
        scratch: *mut P521ScratchSpace,
        sigs131: *const *const c_uchar,
        msgs: *const *const c_uchar,
        msglens: *const usize,
        pubkeys: *const *const P521Pubkey,
        n_sigs: usize,
    ) -> c_int;
}

/// Runs the library's self test once, as it asks before its static context
/// is used. A failure aborts in C.
fn selftest() {
    static SELFTEST: Once = Once::new();
    SELFTEST.call_once(|| {
        // SAFETY: the self test takes no arguments and touches no Rust memory.
        unsafe { secp521r1_selftest() }
    });
}

fn with_sign_ctx<R>(f: impl FnOnce(*const P521Context) -> R) -> R {
    selftest();
    thread_local! {
        static SIGN_CTX: SignContext = {
            // SAFETY: creates a standalone context with `ecmult_gen_ctx` built for signing.
            let ctx = unsafe { secp521r1_context_create(SECP521R1_CONTEXT_NONE) };
            assert!(!ctx.is_null(), "secp521r1_context_create returned null");
            SignContext(ctx)
        };
    }
    SIGN_CTX.with(|ctx| f(ctx.0))
}

/// Verify a 131-byte P-521 Schnorr signature against an already-parsed
/// [`Pubkey`] over `msg`. Thread-safe.
#[must_use]
pub fn verify_parsed(sig: &[u8], pubkey: &Pubkey, msg: &[u8]) -> bool {
    selftest();
    if sig.len() != P521_SIG_LEN {
        return false;
    }
    // SAFETY: `sig` is 131 bytes; `pubkey` was parsed by `secp521r1_ec_pubkey_parse`;
    // `msg` is valid for `msg.len()` bytes; the static context supports verification.
    unsafe {
        secp521r1_schnorrsig_verify(
            secp521r1_context_static,
            sig.as_ptr(),
            msg.as_ptr(),
            msg.len(),
            &pubkey.0,
        ) == 1
    }
}

/// Verify a P-521 Schnorr signature (66-byte typed `packed66` key, 131-byte
/// signature) over `msg`. False for any other sizes, a key that is not a
/// curve point, or an invalid signature. Thread-safe.
#[must_use]
pub fn verify(sig: &[u8], pubkey: &[u8], msg: &[u8]) -> bool {
    Pubkey::parse(pubkey).is_some_and(|pk| verify_parsed(sig, &pk, msg))
}

/// Batch-verify P-521 Schnorr signatures. Returns `true` iff every item is
/// valid (`true` for empty slice). Uses a lazy thread-local 512 KiB scratch
/// space when `items.len() >= 3` (2-sig Strauss setup is slower than two single
/// verifies); falls back cleanly to single verifies if the scratch space is
/// borrowed re-entrantly (allocation failure on the static context's default
/// callback aborts in C). Thread-safe.
#[must_use]
pub fn verify_batch(items: &[BatchItem<'_>]) -> bool {
    match items {
        [] => true,
        [one] => verify_parsed(one.sig, one.pubkey, one.msg),
        [a, b] => verify_parsed(a.sig, a.pubkey, a.msg) && verify_parsed(b.sig, b.pubkey, b.msg),
        _ => {
            selftest();
            let n = items.len();
            let mut sigs = Vec::with_capacity(n);
            let mut msgs = Vec::with_capacity(n);
            let mut msglens = Vec::with_capacity(n);
            let mut pubkeys = Vec::with_capacity(n);
            for item in items {
                sigs.push(item.sig.as_ptr());
                msgs.push(item.msg.as_ptr());
                msglens.push(item.msg.len());
                pubkeys.push(&item.pubkey.0 as *const P521Pubkey);
            }
            thread_local! {
                static SCRATCH: RefCell<Option<ScratchGuard>> = const { RefCell::new(None) };
            }
            let call = |scratch: *mut P521ScratchSpace| {
                // SAFETY: all four pointer arrays have length `n` and point to
                // live buffers inside `items`; `scratch` is either null (C falls
                // back to single verifies) or uniquely borrowed on this thread.
                unsafe {
                    secp521r1_schnorrsig_verify_batch(
                        secp521r1_context_static,
                        scratch,
                        sigs.as_ptr(),
                        msgs.as_ptr(),
                        msglens.as_ptr(),
                        pubkeys.as_ptr(),
                        n,
                    ) == 1
                }
            };
            SCRATCH.with(|cell| {
                let Ok(mut slot) = cell.try_borrow_mut() else {
                    return call(ptr::null_mut());
                };
                if slot.is_none() {
                    // SAFETY: static context is initialized (selftest already ran).
                    let created = unsafe {
                        secp521r1_scratch_space_create(
                            secp521r1_context_static,
                            BATCH_SCRATCH_BYTES,
                        )
                    };
                    if !created.is_null() {
                        *slot = Some(ScratchGuard(created));
                    }
                }
                let scratch_ptr = slot.as_ref().map_or(ptr::null_mut(), |g| g.0);
                call(scratch_ptr)
            })
        }
    }
}

/// True when `pubkey` is a valid 66-byte typed `packed66` secp521r1 point.
#[doc(hidden)]
#[must_use]
pub fn is_valid_pubkey(pubkey: &[u8]) -> bool {
    Pubkey::parse(pubkey).is_some()
}

/// Parse a 66-byte typed secret key (byte 0 in `{0x10, 0x14}`) into raw
/// 66-byte big-endian form (`1 <= d < n`).
#[doc(hidden)]
#[must_use]
pub fn parse_typed_seckey(typed: &[u8; 66]) -> Option<[u8; 66]> {
    selftest();
    let mut raw = [0u8; 66];
    // SAFETY: `raw` and `typed` are distinct 66-byte buffers; the static
    // context supports secret-key validation/parsing.
    let ok = unsafe {
        secp521r1_ec_seckey_parse_typed(secp521r1_context_static, raw.as_mut_ptr(), typed.as_ptr())
            == 1
    };
    ok.then_some(raw)
}

/// Derive the 66-byte typed `packed66` public key for a raw 66-byte big-endian
/// secret key (`1 <= d < n`). Intended for tests.
#[doc(hidden)]
#[must_use]
pub fn pubkey_from_seckey(seckey: &[u8; 66]) -> Option<[u8; P521_PUBKEY_LEN]> {
    with_sign_ctx(|ctx| {
        let mut kp = P521Keypair { data: [0; 198] };
        let mut pk = P521Pubkey { data: [0; 132] };
        let mut out = [0u8; P521_PUBKEY_LEN];
        let mut outlen = P521_PUBKEY_LEN;
        // SAFETY: `ctx` has `ecmult_gen_ctx` built; `kp`, `pk`, `out`, and
        // `outlen` are valid non-aliasing buffers matching the C contract.
        let ok = unsafe {
            secp521r1_keypair_create(ctx, &mut kp, seckey.as_ptr()) == 1
                && secp521r1_keypair_pub(ctx, &mut pk, &kp) == 1
                && secp521r1_ec_pubkey_serialize(
                    ctx,
                    out.as_mut_ptr(),
                    &mut outlen,
                    &pk,
                    SECP521R1_EC_PACKED,
                ) == 1
                && outlen == P521_PUBKEY_LEN
        };
        wipe_bytes(&mut kp.data);
        ok.then_some(out)
    })
}

/// Create a 131-byte `bip-schnorr-secp521r1` signature using default `xSHA256`
/// nonce derivation. `seckey` is a raw 66-byte big-endian scalar (`1 <= d < n`).
/// `aux_rand` of `None` uses 32 zero bytes per the spec. Intended for tests.
#[doc(hidden)]
#[must_use]
pub fn sign(
    seckey: &[u8; 66],
    msg: &[u8],
    aux_rand: Option<&[u8; 32]>,
) -> Option<[u8; P521_SIG_LEN]> {
    with_sign_ctx(|ctx| {
        let mut kp = P521Keypair { data: [0; 198] };
        let mut sig = [0u8; P521_SIG_LEN];
        let aux_ptr = aux_rand.map_or(ptr::null(), |a| a.as_ptr());
        // SAFETY: `ctx` has `ecmult_gen_ctx` built; `sig` is 131 bytes; `msg`
        // is valid for `msg.len()` bytes; `aux_ptr` is either null (32 zeros)
        // or points to 32 bytes; `kp` is a valid non-aliasing keypair.
        let ok = unsafe {
            secp521r1_keypair_create(ctx, &mut kp, seckey.as_ptr()) == 1
                && secp521r1_schnorrsig_sign(
                    ctx,
                    sig.as_mut_ptr(),
                    msg.as_ptr(),
                    msg.len(),
                    &kp,
                    aux_ptr,
                ) == 1
        };
        wipe_bytes(&mut kp.data);
        ok.then_some(sig)
    })
}
