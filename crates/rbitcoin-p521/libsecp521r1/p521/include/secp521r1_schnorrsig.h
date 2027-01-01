#ifndef SECP521R1_SCHNORRSIG_H
#define SECP521R1_SCHNORRSIG_H

#include "secp521r1.h"
#include "secp521r1_extrakeys.h"

#ifdef __cplusplus
extern "C" {
#endif

/* bip-schnorr-secp521r1 Schnorr & Adaptor Signatures for secp521r1 (131 bytes):
 *   byte 0:      0001 1 [s_520:2] [y_R:1] [x_R_520:0]  (0x18..0x1F)
 *   bytes 1..65: x(R)[1..65]
 *   bytes 66..130: s[1..65]
 *
 * Uses full (x, y) points (zero x-only parity negation), tagged SHA-256
 * 256-bit challenge e ("secp521r1-schnorr/challenge"), and default xSHA256
 * nonce/mask derivation with optional cSHAKE128 and block-padded SHAKE128
 * cXOFs via secp521r1_schnorrsig_sign_custom. */
#define SECP521R1_SCHNORRSIG_BYTES 131

/* Hardened nonce generation callback for bip-schnorr-secp521r1 Schnorr signing.
 *
 * Returns: 1 on success, 0 on failure.
 * Out:     nonce66: 66-byte big-endian nonce (top 7 bits must be zero; value
 *                   must satisfy 1 <= k < n).
 * In:      msg:     message bytes (may be NULL iff msglen == 0).
 *          msglen:  message length in bytes.
 *          key66:   raw 66-byte big-endian secret key d (NOT typed 0x10/0x14).
 *          pk66:    66-byte typed public key P (byte 0 in 0x08..0x0B).
 *          algo:    protocol algorithm tag (may be NULL if algolen == 0).
 *          algolen: length of algo in bytes.
 *          data:    arbitrary caller pointer (for built-in cXOF nonce
 *                   functions, optional 32-byte aux_rand32 or NULL for zeros). */
typedef int (*secp521r1_nonce_function_hardened)(
    unsigned char *nonce66,
    const unsigned char *msg,
    size_t msglen,
    const unsigned char *key66,
    const unsigned char *pk66,
    const unsigned char *algo,
    size_t algolen,
    void *data
);

/* Built-in cXOF nonce derivation functions. */
SECP521R1_API extern const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_xsha256;
SECP521R1_API extern const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_cshake128;
SECP521R1_API extern const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_shake128;

typedef struct {
    unsigned char magic[4];
    secp521r1_nonce_function_hardened noncefp;
    void *ndata;
} secp521r1_schnorrsig_extraparams;

#define SECP521R1_SCHNORRSIG_EXTRAPARAMS_INIT { { 0x97, 0x3b, 0x52, 0x10 }, NULL, NULL }

/* Create a 131-byte Schnorr signature using default xSHA256.
 * aux_rand32 may be NULL (treated as 32 zero bytes for deterministic signing);
 * passing 32 bytes of fresh randomness is recommended for side-channel and
 * differential fault-attack hardening. Fails if msglen >= 2^32 - 132. */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_schnorrsig_sign(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    const unsigned char *aux_rand32
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(5);

/* Create a 131-byte Schnorr signature with customizable cXOF/nonce hook.
 * If extraparams is NULL or extraparams->noncefp is NULL, defaults to
 * secp521r1_nonce_function_schnorr_xsha256. */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_schnorrsig_sign_custom(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    const secp521r1_schnorrsig_extraparams *extraparams
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(5);

/* Verify a 131-byte Schnorr signature (<= 261 doublings via split-G,
 * single dynamic table for P, zero field square roots). */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_schnorrsig_verify(
    const secp521r1_context *ctx,
    const unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_pubkey *pubkey
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(5);

/* Batch-verify n_sigs 131-byte Schnorr signatures per the bip-schnorr-secp521r1
 * BatchVerify construction (SHA-256 transcript seed + RFC 8439 ChaCha20
 * 128-bit randomizers in 0..2^128-1, split-G Strauss multi-scalar
 * multiplication with short scalars +a_i and +(a_i * e_i) on negated points
 * -R_i and -P_i).
 *
 * Security note: Batch acceptance is probabilistic — an invalid batch is
 * accepted with probability at most 2^-128 (including the 2^-128 case a_i == 0,
 * where header/s-range/R-on-curve checks still run). Because the seed is
 * deterministic, offline seed grinding has ~2^128 cost (matching
 * bip-schnorr-secp521r1's 128-bit classical target).
 *
 * Arrays sigs131/msgs/msglens/pubkeys may be NULL only when n_sigs == 0;
 * msgs[i] may be NULL only when msglens[i] == 0.
 *
 * Returns: 1 if verification succeeds (n_sigs == 0 returns 1), 0 otherwise.
 * If scratch is NULL or too small, falls back cleanly to individual verification. */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_schnorrsig_verify_batch(
    const secp521r1_context *ctx,
    secp521r1_scratch_space *scratch,
    const unsigned char * const *sigs131,
    const unsigned char * const *msgs,
    const size_t *msglens,
    const secp521r1_pubkey * const *pubkeys,
    size_t n_sigs
) SECP521R1_ARG_NONNULL(1);

/* Create a 131-byte Schnorr adaptor pre-signature encrypted under adaptor_point T. */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_adaptor_presign(
    const secp521r1_context *ctx,
    unsigned char *presig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    const secp521r1_pubkey *adaptor_point,
    const unsigned char *aux_rand32
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(5) SECP521R1_ARG_NONNULL(6);

/* Verify a 131-byte Schnorr adaptor pre-signature against (pubkey, adaptor_point). */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_adaptor_preverify(
    const secp521r1_context *ctx,
    const unsigned char *presig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_pubkey *pubkey,
    const secp521r1_pubkey *adaptor_point
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(5) SECP521R1_ARG_NONNULL(6);

/* Complete a 131-byte pre-signature using the 66-byte raw adaptor secret t (s = z + t mod n).
 * sig131 may alias presig131. */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_adaptor_adapt(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *presig131,
    const unsigned char *adaptor_secret66
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(3) SECP521R1_ARG_NONNULL(4);

/* Extract the 66-byte raw adaptor secret t = (s - z) mod n from a completed 131-byte
 * signature and pre-signature, verifying that t * G == adaptor_point (if non-NULL). */
SECP521R1_API SECP521R1_WARN_UNUSED_RESULT int secp521r1_adaptor_extract(
    const secp521r1_context *ctx,
    unsigned char *adaptor_secret66,
    const unsigned char *sig131,
    const unsigned char *presig131,
    const secp521r1_pubkey *adaptor_point
) SECP521R1_ARG_NONNULL(1) SECP521R1_ARG_NONNULL(2) SECP521R1_ARG_NONNULL(3) SECP521R1_ARG_NONNULL(4);

#ifdef __cplusplus
}
#endif

#endif /* SECP521R1_SCHNORRSIG_H */
