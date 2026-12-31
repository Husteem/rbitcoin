/***********************************************************************
 * Copyright (c) 2018-2020 Andrew Poelstra, Jonas Nick                 *
 * Copyright (c) 2026 libsecp521r1 contributors                        *
 * Distributed under the MIT software license, see the accompanying    *
 * file COPYING or https://www.opensource.org/licenses/mit-license.php.*
 ***********************************************************************/

#ifndef SECP521R1_MODULE_SCHNORRSIG_MAIN_H
#define SECP521R1_MODULE_SCHNORRSIG_MAIN_H

#include "../../../include/secp521r1_schnorrsig.h"

/* bip-schnorr-secp521r1 precomputed SHA-256 midstates
 * after hashing two copies of SHA256(tag). */
static const uint32_t p521_schnorr_midstate_aux[8] = {
    0x824dede1UL, 0x9f3353d1UL, 0x1500ffd9UL, 0x14b00ed8UL,
    0x430138a1UL, 0x7d3e6128UL, 0x83914cb7UL, 0xb6e1a997UL
};
static const uint32_t p521_schnorr_midstate_nonce[8] = {
    0x04c6f763UL, 0x959e1aebUL, 0x9dc34240UL, 0x21a2f1efUL,
    0xd48b9f8cUL, 0x96d03ff2UL, 0x0ef3d270UL, 0x02291f28UL
};

static const unsigned char p521_schnorrsig_extraparams_magic[4] = { 0x97, 0x3b, 0x52, 0x10 };
static const unsigned char p521_schnorr_tag_aux[]   = "secp521r1-schnorr/aux";
static const unsigned char p521_schnorr_tag_nonce[] = "secp521r1-schnorr/nonce";
static const unsigned char p521_schnorr_zero32[32]  = { 0 };

/* Compute 66 bytes of xSHA256_tag(in1 || in2 || in3):
 *   z = be32(total_len) || in1 || in2 || in3   (requires total_len < 2^32)
 *   v_i = hash_tag(z || be32(i)) for i = 0, 1, 2; returns (v_0 || v_1 || v_2)[0:66]. */
static int p521_xsha256_66(const secp256k1_hash_ctx *hash_ctx, unsigned char *out66,
                           const uint32_t midstate[8],
                           const unsigned char *in1, size_t len1,
                           const unsigned char *in2, size_t len2,
                           const unsigned char *in3, size_t len3) {
    secp256k1_sha256 base_st, st;
    unsigned char len_be[4], ctr_be[4], blk[32];
    uint32_t ctr;
    size_t total;

    if (len1 > (size_t)0xffffffffUL || len2 > (size_t)0xffffffffUL - len1) {
        return 0;
    }
    total = len1 + len2;
    if (len3 > (size_t)0xffffffffUL - total) {
        return 0;
    }
    total += len3;

    secp256k1_write_be32(len_be, (uint32_t)total);
    secp256k1_sha256_initialize_midstate(&base_st, 64, midstate);
    secp256k1_sha256_write(hash_ctx, &base_st, len_be, 4);
    if (len1 > 0) secp256k1_sha256_write(hash_ctx, &base_st, in1, len1);
    if (len2 > 0) secp256k1_sha256_write(hash_ctx, &base_st, in2, len2);
    if (len3 > 0) secp256k1_sha256_write(hash_ctx, &base_st, in3, len3);

    for (ctr = 0; ctr < 3; ctr++) {
        st = base_st;
        secp256k1_write_be32(ctr_be, ctr);
        secp256k1_sha256_write(hash_ctx, &st, ctr_be, 4);
        secp256k1_sha256_finalize(hash_ctx, &st, blk);
        if (ctr < 2) {
            memcpy(out66 + ctr * 32, blk, 32);
        } else {
            memcpy(out66 + 64, blk, 2);
        }
    }
    secp256k1_sha256_clear(&base_st);
    secp256k1_sha256_clear(&st);
    secp256k1_memclear_explicit(blk, sizeof(blk));
    return 1;
}

static int p521_nonce_function_schnorr_xsha256_impl(
    unsigned char *nonce66,
    const unsigned char *msg,
    size_t msglen,
    const unsigned char *key66,
    const unsigned char *pk66,
    const unsigned char *algo,
    size_t algolen,
    void *data
) {
    secp256k1_hash_ctx hctx;
    const unsigned char *aux = (data != NULL) ? (const unsigned char *)data : p521_schnorr_zero32;
    unsigned char mask[66], t[66];
    int i, ok;

    (void)algo;
    (void)algolen;
    secp256k1_hash_ctx_init(&hctx);

    ok = p521_xsha256_66(&hctx, mask, p521_schnorr_midstate_aux, aux, 32, pk66, 66, NULL, 0);
    if (ok) {
        for (i = 0; i < 66; i++) {
            t[i] = (unsigned char)(key66[i] ^ mask[i]);
        }
        ok = p521_xsha256_66(&hctx, nonce66, p521_schnorr_midstate_nonce, t, 66, pk66, 66, msg, msglen);
    }
    if (ok) {
        nonce66[0] &= 0x01U; /* mod 2^521 (no mod n reduction) */
    } else {
        memset(nonce66, 0, 66);
    }
    secp256k1_memclear_explicit(mask, sizeof(mask));
    secp256k1_memclear_explicit(t, sizeof(t));
    return ok;
}

static int p521_nonce_function_schnorr_cshake128_impl(
    unsigned char *nonce66,
    const unsigned char *msg,
    size_t msglen,
    const unsigned char *key66,
    const unsigned char *pk66,
    const unsigned char *algo,
    size_t algolen,
    void *data
) {
    const unsigned char *aux = (data != NULL) ? (const unsigned char *)data : p521_schnorr_zero32;
    unsigned char mask[66], t[66];
    p521_shake128 st;
    int i;

    (void)algo;
    (void)algolen;

    p521_cshake128_init(&st, p521_schnorr_tag_aux, sizeof(p521_schnorr_tag_aux) - 1);
    p521_shake128_write(&st, aux, 32);
    p521_shake128_write(&st, pk66, 66);
    p521_shake128_finalize(&st);
    p521_shake128_squeeze(&st, mask, 66);
    p521_shake128_clear(&st);

    for (i = 0; i < 66; i++) {
        t[i] = (unsigned char)(key66[i] ^ mask[i]);
    }

    p521_cshake128_init(&st, p521_schnorr_tag_nonce, sizeof(p521_schnorr_tag_nonce) - 1);
    p521_shake128_write(&st, t, 66);
    p521_shake128_write(&st, pk66, 66);
    if (msglen > 0) {
        p521_shake128_write(&st, msg, msglen);
    }
    p521_shake128_finalize(&st);
    p521_shake128_squeeze(&st, nonce66, 66);
    p521_shake128_clear(&st);

    nonce66[0] &= 0x01U; /* mod 2^521 (no mod n reduction) */
    secp256k1_memclear_explicit(mask, sizeof(mask));
    secp256k1_memclear_explicit(t, sizeof(t));
    return 1;
}

static int p521_nonce_function_schnorr_shake128_impl(
    unsigned char *nonce66,
    const unsigned char *msg,
    size_t msglen,
    const unsigned char *key66,
    const unsigned char *pk66,
    const unsigned char *algo,
    size_t algolen,
    void *data
) {
    const unsigned char *aux = (data != NULL) ? (const unsigned char *)data : p521_schnorr_zero32;
    unsigned char mask[66], t[66];
    p521_shake128 st;
    int i, ok;

    (void)algo;
    (void)algolen;

    ok = p521_shake128_padded_init(&st, p521_schnorr_tag_aux, sizeof(p521_schnorr_tag_aux) - 1);
    if (!ok) {
        memset(nonce66, 0, 66);
        return 0;
    }
    p521_shake128_write(&st, aux, 32);
    p521_shake128_write(&st, pk66, 66);
    p521_shake128_finalize(&st);
    p521_shake128_squeeze(&st, mask, 66);
    p521_shake128_clear(&st);

    for (i = 0; i < 66; i++) {
        t[i] = (unsigned char)(key66[i] ^ mask[i]);
    }

    ok = p521_shake128_padded_init(&st, p521_schnorr_tag_nonce, sizeof(p521_schnorr_tag_nonce) - 1);
    if (!ok) {
        secp256k1_memclear_explicit(mask, sizeof(mask));
        secp256k1_memclear_explicit(t, sizeof(t));
        memset(nonce66, 0, 66);
        return 0;
    }
    p521_shake128_write(&st, t, 66);
    p521_shake128_write(&st, pk66, 66);
    if (msglen > 0) {
        p521_shake128_write(&st, msg, msglen);
    }
    p521_shake128_finalize(&st);
    p521_shake128_squeeze(&st, nonce66, 66);
    p521_shake128_clear(&st);

    nonce66[0] &= 0x01U; /* mod 2^521 (no mod n reduction) */
    secp256k1_memclear_explicit(mask, sizeof(mask));
    secp256k1_memclear_explicit(t, sizeof(t));
    return 1;
}

const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_xsha256 = p521_nonce_function_schnorr_xsha256_impl;
const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_cshake128 = p521_nonce_function_schnorr_cshake128_impl;
const secp521r1_nonce_function_hardened secp521r1_nonce_function_schnorr_shake128 = p521_nonce_function_schnorr_shake128_impl;

static int p521_schnorr_unpack_sig_fields(unsigned char *r_enc66, p521_fe *rx, int *y_r_odd, p521_scalar *s, const unsigned char *sig131) {
    unsigned char x_buf[66], s_buf[66];
    int overflow = 0;

    if ((sig131[0] & 0xf8U) != 0x18U) {
        return 0;
    }
    x_buf[0] = sig131[0] & 0x01U;
    memcpy(x_buf + 1, sig131 + 1, 65);
    if (!p521_fe_set_bytes_limit(rx, x_buf)) {
        return 0;
    }
    *y_r_odd = (sig131[0] >> 1) & 1;

    s_buf[0] = (unsigned char)((sig131[0] >> 2) & 0x01U);
    memcpy(s_buf + 1, sig131 + 66, 65);
    p521_scalar_set_b66(s, s_buf, &overflow);
    if (overflow) {
        return 0;
    }

    r_enc66[0] = sig131[0] & 0x0bU;
    memcpy(r_enc66 + 1, sig131 + 1, 65);
    return 1;
}

static int p521_schnorrsig_sign_internal(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    secp521r1_nonce_function_hardened noncefp,
    void *ndata
) {
    static const unsigned char algo_tag[] = "secp521r1-schnorr";
    p521_scalar sk, k, e, s;
    p521_ge pk, R;
    p521_gej Rj;
    unsigned char sk_raw[66], pk_enc[66], r_enc[66], s_raw[66], nonce_buf[66], sig_buf[131];
    int ret = 1;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(sig131 != NULL);
    if (!p521_ecmult_gen_context_is_built(&ctx->ecmult_gen_ctx) ||
        (msg == NULL && msglen != 0) ||
        keypair == NULL) {
        memset(sig131, 0, 131);
    }
    ARG_CHECK(p521_ecmult_gen_context_is_built(&ctx->ecmult_gen_ctx));
    ARG_CHECK(msg != NULL || msglen == 0);
    ARG_CHECK(keypair != NULL);

    if (noncefp == NULL) {
        noncefp = secp521r1_nonce_function_schnorr_xsha256;
    }
    if (!secp521r1_keypair_load(ctx, &sk, &pk, keypair)) {
        memset(sig131, 0, 131);
        return 0;
    }

    p521_scalar_get_b66(sk_raw, &sk);
    p521_eckey_pubkey_serialize_packed(&pk, pk_enc);

    ret = noncefp(nonce_buf, msg, msglen, sk_raw, pk_enc, algo_tag, sizeof(algo_tag) - 1, ndata);
    secp521r1_declassify(ctx, &ret, sizeof(ret));
    if (ret) {
        ret = p521_scalar_set_b66_seckey(&k, nonce_buf);
        secp521r1_declassify(ctx, &ret, sizeof(ret));
    }
    if (ret) {
        p521_ecmult_gen(&ctx->ecmult_gen_ctx, &Rj, &k);
        p521_ge_set_gej(&R, &Rj);
        secp521r1_declassify(ctx, &R, sizeof(R));
        p521_eckey_pubkey_serialize_packed(&R, r_enc);
        p521_schnorr_challenge(&ctx->hash_ctx, &e, r_enc, pk_enc, msg, msglen);
        p521_scalar_mul(&s, &e, &sk);
        p521_scalar_add(&s, &s, &k);
        p521_scalar_get_b66(s_raw, &s);
        /* Stage candidate locally so caller memory never sees an unverified signature. */
        p521_schnorr_pack_sig(sig_buf, r_enc, s_raw);
        secp256k1_memclear_explicit(r_enc, sizeof(r_enc));
        secp256k1_memclear_explicit(s_raw, sizeof(s_raw));
        secp521r1_declassify(ctx, sig_buf, 131);

        /* Fault-attack countermeasure: verify produced signature before returning! */
        {
            secp521r1_pubkey pk_pub;
            secp521r1_pubkey_save(&pk_pub, &pk);
            secp521r1_declassify(ctx, &pk_pub, sizeof(pk_pub));
            ret = secp521r1_schnorrsig_verify(ctx, sig_buf, msg, msglen, &pk_pub);
        }
        if (ret) {
            memcpy(sig131, sig_buf, 131);
        }
    }
    if (!ret) {
        memset(sig131, 0, 131);
    }

    p521_scalar_clear(&sk);
    p521_scalar_clear(&k);
    p521_scalar_clear(&e);
    p521_scalar_clear(&s);
    p521_gej_clear(&Rj);
    p521_ge_clear(&R);
    p521_ge_clear(&pk);
    secp256k1_memclear_explicit(sk_raw, sizeof(sk_raw));
    secp256k1_memclear_explicit(nonce_buf, sizeof(nonce_buf));
    secp256k1_memclear_explicit(pk_enc, sizeof(pk_enc));
    secp256k1_memclear_explicit(r_enc, sizeof(r_enc));
    secp256k1_memclear_explicit(s_raw, sizeof(s_raw));
    secp256k1_memclear_explicit(sig_buf, sizeof(sig_buf));
    return ret;
}

int secp521r1_schnorrsig_sign(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    const unsigned char *aux_rand32
) {
    return p521_schnorrsig_sign_internal(ctx, sig131, msg, msglen, keypair,
                                          secp521r1_nonce_function_schnorr_xsha256,
                                          (void *)aux_rand32);
}

int secp521r1_schnorrsig_sign_custom(
    const secp521r1_context *ctx,
    unsigned char *sig131,
    const unsigned char *msg,
    size_t msglen,
    const secp521r1_keypair *keypair,
    const secp521r1_schnorrsig_extraparams *extraparams
) {
    secp521r1_nonce_function_hardened noncefp = NULL;
    void *ndata = NULL;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(sig131 != NULL);
    if (extraparams != NULL) {
        if (memcmp(extraparams->magic, p521_schnorrsig_extraparams_magic, sizeof(p521_schnorrsig_extraparams_magic)) != 0) {
            memset(sig131, 0, 131);
        }
        ARG_CHECK(memcmp(extraparams->magic, p521_schnorrsig_extraparams_magic, sizeof(p521_schnorrsig_extraparams_magic)) == 0);
        noncefp = extraparams->noncefp;
        ndata = extraparams->ndata;
    }
    return p521_schnorrsig_sign_internal(ctx, sig131, msg, msglen, keypair, noncefp, ndata);
}

int secp521r1_schnorrsig_verify(const secp521r1_context *ctx, const unsigned char *sig131, const unsigned char *msg, size_t msglen, const secp521r1_pubkey *pubkey) {
    p521_ge P, neg_P;
    p521_gej Q;
    p521_fe rx, zinv, zi2, zi3, ry;
    p521_scalar s, e;
    unsigned char pk_enc[66], r_enc[66];
    int y_r_odd = 0;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(sig131 != NULL);
    ARG_CHECK(msg != NULL || msglen == 0);
    ARG_CHECK(pubkey != NULL);

    if (!p521_schnorr_unpack_sig_fields(r_enc, &rx, &y_r_odd, &s, sig131)) {
        return 0;
    }
    if (!secp521r1_pubkey_load(ctx, &P, pubkey)) {
        return 0;
    }
    if (!p521_eckey_pubkey_serialize_packed(&P, pk_enc)) {
        return 0;
    }

    p521_schnorr_challenge(&ctx->hash_ctx, &e, r_enc, pk_enc, msg, msglen);

    /* Q = s*G - e*P in <= 261 doublings with ZERO Half-GCD and ZERO fe_sqrt(R).
     * Since Q lies on the curve, Q != O && x(Q) == rx && y_parity(Q) == y_r_odd
     * is exact equivalence with valid R and s*G == R + e*P. */
    p521_ge_neg(&neg_P, &P);
    p521_ecmult_short_a(&Q, &neg_P, &e, &s);
    if (p521_gej_is_infinity(&Q) || !p521_gej_eq_x_var(&rx, &Q)) {
        return 0;
    }
    p521_fe_inv_var(&zinv, &Q.z);
    p521_fe_sqr(&zi2, &zinv);
    p521_fe_mul(&zi3, &zi2, &zinv);
    p521_fe_mul(&ry, &Q.y, &zi3);
    p521_fe_normalize_var(&ry);
    return p521_fe_is_odd(&ry) == y_r_odd;
}

typedef struct {
    const secp521r1_context *ctx;
    const unsigned char * const *sigs131;
    const unsigned char * const *msgs;
    const size_t *msglens;
    const secp521r1_pubkey * const *pubkeys;
    unsigned char seed32[32];
    unsigned char blk64[64];
    uint32_t cached_ctr;
    int has_blk;
    p521_scalar next_sc;
    p521_ge next_pt;
} p521_schnorrsig_batch_data;

static void p521_schnorrsig_batch_randomizer(p521_scalar *a, p521_schnorrsig_batch_data *d, size_t i) {
    static const unsigned char zero12[12] = { 0 };
    unsigned char buf[66];
    uint32_t ctr;
    size_t lane;

    if (i == 0) {
        p521_scalar_set_int(a, 1);
        return;
    }
    ctr = (uint32_t)((i - 1) >> 2);
    lane = ((i - 1) & 3U) * 16U;
    if (!d->has_blk || d->cached_ctr != ctr) {
        p521_chacha20_block(d->blk64, d->seed32, ctr, zero12);
        d->cached_ctr = ctr;
        d->has_blk = 1;
    }
    memset(buf, 0, 50);
    memcpy(buf + 50, d->blk64 + lane, 16);
#ifdef EXHAUSTIVE_TEST_ORDER
    p521_scalar_set_b66_wide(a, buf);
#else
    {
        int ov = 0;
        p521_scalar_set_b66(a, buf, &ov);
        VERIFY_CHECK(!ov);
    }
#endif
}

static int p521_schnorrsig_batch_cb(p521_scalar *sc, p521_ge *pt, size_t idx, void *data) {
    p521_schnorrsig_batch_data *d = (p521_schnorrsig_batch_data *)data;
    size_t i = idx >> 1;

    if ((idx & 1U) == 0) {
        unsigned char r_enc[66], pk_enc[66];
        p521_fe rx;
        int y_r_odd = 0;
        p521_scalar s_unused, e, a, ae;
        p521_ge R, P;

        if (!p521_schnorr_unpack_sig_fields(r_enc, &rx, &y_r_odd, &s_unused, d->sigs131[i])) {
            return 0;
        }
        if (!p521_eckey_pubkey_parse_packed(&R, r_enc)) {
            return 0;
        }
        if (!secp521r1_pubkey_load(d->ctx, &P, d->pubkeys[i])) {
            return 0;
        }
        if (!p521_eckey_pubkey_serialize_packed(&P, pk_enc)) {
            return 0;
        }

        p521_schnorr_challenge(&d->ctx->hash_ctx, &e, r_enc, pk_enc, d->msgs[i], d->msglens[i]);
        p521_schnorrsig_batch_randomizer(&a, d, i);
        p521_scalar_mul(&ae, &a, &e);

        /* Negate points (-R_i, -P_i) so scalars +a_i (<= 128-bit) and
         * +(a_i * e_i) (<= 384-bit) stay short instead of flipping to 521 bits. */
        p521_ge_neg(pt, &R);
        *sc = a;
        p521_ge_neg(&d->next_pt, &P);
        d->next_sc = ae;
        return 1;
    }

    *sc = d->next_sc;
    *pt = d->next_pt;
    return 1;
}

int secp521r1_schnorrsig_verify_batch(
    const secp521r1_context *ctx,
    secp521r1_scratch_space *scratch,
    const unsigned char * const *sigs131,
    const unsigned char * const *msgs,
    const size_t *msglens,
    const secp521r1_pubkey * const *pubkeys,
    size_t n_sigs
) {
    p521_schnorrsig_batch_data d;
    secp256k1_sha256 sha;
    p521_scalar s_acc;
    p521_gej acc;
    size_t i;

    VERIFY_CHECK(ctx != NULL);
    if (n_sigs == 0) {
        return 1;
    }
    ARG_CHECK(sigs131 != NULL);
    ARG_CHECK(msgs != NULL);
    ARG_CHECK(msglens != NULL);
    ARG_CHECK(pubkeys != NULL);
    if (n_sigs == 1) {
        ARG_CHECK(sigs131[0] != NULL);
        ARG_CHECK(pubkeys[0] != NULL);
        ARG_CHECK(msgs[0] != NULL || msglens[0] == 0);
        return secp521r1_schnorrsig_verify(ctx, sigs131[0], msgs[0], msglens[0], pubkeys[0]);
    }
    for (i = 0; i < n_sigs; i++) {
        ARG_CHECK(sigs131[i] != NULL);
        ARG_CHECK(pubkeys[i] != NULL);
        ARG_CHECK(msgs[i] != NULL || msglens[i] == 0);
    }

    if (n_sigs > ((size_t)-1) / 2) {
        return 0;
    }
#if SIZE_MAX > 0xffffffffUL
    if ((n_sigs - 1) > ((size_t)0xffffffffUL << 2) + 3U) {
        return 0;
    }
#endif
    if (scratch == NULL || p521_strauss_max_points(&ctx->error_callback, scratch) < 4) {
        for (i = 0; i < n_sigs; i++) {
            if (!secp521r1_schnorrsig_verify(ctx, sigs131[i], msgs[i], msglens[i], pubkeys[i])) {
                return 0;
            }
        }
        return 1;
    }

    /* Pass 1: SHA-256 transcript seed over pk_i || sig_i || be64(len(m_i)) || m_i. */
    secp256k1_sha256_initialize(&sha);
    for (i = 0; i < n_sigs; i++) {
        p521_ge P;
        unsigned char pk_enc[66], len_be[8];
        if (!secp521r1_pubkey_load(ctx, &P, pubkeys[i]) ||
            !p521_eckey_pubkey_serialize_packed(&P, pk_enc)) {
            return 0;
        }
        secp256k1_write_be64(len_be, (uint64_t)msglens[i]);
        secp256k1_sha256_write(&ctx->hash_ctx, &sha, pk_enc, 66);
        secp256k1_sha256_write(&ctx->hash_ctx, &sha, sigs131[i], 131);
        secp256k1_sha256_write(&ctx->hash_ctx, &sha, len_be, 8);
        if (msglens[i] > 0) {
            secp256k1_sha256_write(&ctx->hash_ctx, &sha, msgs[i], msglens[i]);
        }
    }
    secp256k1_sha256_finalize(&ctx->hash_ctx, &sha, d.seed32);
    secp256k1_sha256_clear(&sha);

    d.ctx = ctx;
    d.sigs131 = sigs131;
    d.msgs = msgs;
    d.msglens = msglens;
    d.pubkeys = pubkeys;
    d.cached_ctr = 0;
    d.has_blk = 0;

    /* Pass 2: validate headers & s_i < n and accumulate s_acc = s_0 + sum a_i * s_i. */
    p521_scalar_set_int(&s_acc, 0);
    for (i = 0; i < n_sigs; i++) {
        unsigned char s_buf[66];
        p521_scalar s_i, a_i, term;
        int overflow = 0;

        if ((sigs131[i][0] & 0xf8U) != 0x18U) {
            return 0;
        }
        memset(s_buf, 0, sizeof(s_buf));
        s_buf[0] = (unsigned char)((sigs131[i][0] >> 2) & 0x01U);
        memcpy(s_buf + 1, sigs131[i] + 66, 65);
        p521_scalar_set_b66(&s_i, s_buf, &overflow);
        if (overflow) {
            return 0;
        }
        if (i == 0) {
            s_acc = s_i;
        } else {
            p521_schnorrsig_batch_randomizer(&a_i, &d, i);
            p521_scalar_mul(&term, &a_i, &s_i);
            p521_scalar_add(&s_acc, &s_acc, &term);
        }
    }

    /* Reset block cache so Pass 3 streams cleanly from ctr = 0. */
    d.cached_ctr = 0;
    d.has_blk = 0;

    /* Pass 3: s_acc * G - sum a_i * R_i - sum (a_i * e_i) * P_i == O. */
    if (!p521_ecmult_multi_var(&ctx->error_callback, scratch, &acc, &s_acc,
                               p521_schnorrsig_batch_cb, &d, 2 * n_sigs)) {
        return 0;
    }
    return p521_gej_is_infinity(&acc);
}

int secp521r1_adaptor_presign(const secp521r1_context *ctx, unsigned char *presig131, const unsigned char *msg, size_t msglen, const secp521r1_keypair *keypair, const secp521r1_pubkey *adaptor_point, const unsigned char *aux_rand32) {
    p521_scalar sk, k, e, z;
    p521_ge pk, T, R;
    p521_gej Rj;
    unsigned char sk_raw[66], pk_enc[66], t_enc[66], r_enc[66], z_raw[66], mask[66], masked[66], nonce_buf[66], presig_buf[131];
    p521_shake256 st;
    int i, ret = 1;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(p521_ecmult_gen_context_is_built(&ctx->ecmult_gen_ctx));
    ARG_CHECK(presig131 != NULL);
    ARG_CHECK(msg != NULL || msglen == 0);
    ARG_CHECK(keypair != NULL);
    ARG_CHECK(adaptor_point != NULL);

    if (!secp521r1_keypair_load(ctx, &sk, &pk, keypair) ||
        !secp521r1_pubkey_load(ctx, &T, adaptor_point)) {
        memset(presig131, 0, 131);
        p521_scalar_clear(&sk);
        return 0;
    }

    p521_scalar_get_b66(sk_raw, &sk);
    p521_eckey_pubkey_serialize_packed(&pk, pk_enc);
    p521_eckey_pubkey_serialize_packed(&T, t_enc);
    {
        int xok = p521_xsha256_66(&ctx->hash_ctx, mask, p521_schnorr_midstate_aux,
                                   aux_rand32 != NULL ? aux_rand32 : p521_schnorr_zero32, 32,
                                   pk_enc, 66, NULL, 0);
        VERIFY_CHECK(xok);
        (void)xok;
    }
    for (i = 0; i < 66; i++) {
        masked[i] = (unsigned char)(sk_raw[i] ^ mask[i]);
    }

    p521_shake256_v4_init(&st, "schnorr/adaptor/nonce", 21, 66);
    p521_shake256_v4_write_frame(&st, masked, 66);
    p521_shake256_v4_write_frame(&st, pk_enc, 66);
    p521_shake256_v4_write_frame(&st, t_enc, 66);
    p521_shake256_v4_write_frame(&st, msg, msglen);
    p521_shake256_v4_finish(&st, nonce_buf, 66);
    nonce_buf[0] &= 0x01U;

#ifdef EXHAUSTIVE_TEST_ORDER
    p521_scalar_set_b66_wide(&k, nonce_buf);
    ret = !p521_scalar_is_zero(&k);
#else
    ret = p521_scalar_set_b66_seckey(&k, nonce_buf);
#endif
    secp521r1_declassify(ctx, &ret, sizeof(ret));
    if (ret) {
        p521_ecmult_gen(&ctx->ecmult_gen_ctx, &Rj, &k);
        p521_gej_add_ge(&Rj, &Rj, &T); /* R = k*G + T */
        ret = !p521_gej_is_infinity(&Rj);
        secp521r1_declassify(ctx, &ret, sizeof(ret));
    }
    if (ret) {
        p521_ge_set_gej(&R, &Rj);
        secp521r1_declassify(ctx, &R, sizeof(R));
        if (p521_ge_eq_var(&R, &T)) {
            ret = 0;
        }
    }
    if (ret) {
        p521_eckey_pubkey_serialize_packed(&R, r_enc);
        p521_schnorr_challenge(&ctx->hash_ctx, &e, r_enc, pk_enc, msg, msglen);
        p521_scalar_mul(&z, &e, &sk);
        p521_scalar_add(&z, &z, &k);
        p521_scalar_get_b66(z_raw, &z);
        /* Stage candidate locally so caller memory never sees an unverified pre-signature. */
        p521_schnorr_pack_sig(presig_buf, r_enc, z_raw);
        secp256k1_memclear_explicit(z_raw, sizeof(z_raw));
        secp521r1_declassify(ctx, presig_buf, 131);
        {
            secp521r1_pubkey pk_pub;
            secp521r1_pubkey_save(&pk_pub, &pk);
            secp521r1_declassify(ctx, &pk_pub, sizeof(pk_pub));
            ret = secp521r1_adaptor_preverify(ctx, presig_buf, msg, msglen, &pk_pub, adaptor_point);
        }
        if (ret) {
            memcpy(presig131, presig_buf, 131);
        }
    }
    if (!ret) {
        memset(presig131, 0, 131);
    }

    p521_scalar_clear(&sk);
    p521_scalar_clear(&k);
    p521_scalar_clear(&e);
    p521_scalar_clear(&z);
    p521_gej_clear(&Rj);
    p521_ge_clear(&R);
    p521_ge_clear(&pk);
    p521_ge_clear(&T);
    secp256k1_memclear_explicit(sk_raw, sizeof(sk_raw));
    secp256k1_memclear_explicit(mask, sizeof(mask));
    secp256k1_memclear_explicit(masked, sizeof(masked));
    secp256k1_memclear_explicit(nonce_buf, sizeof(nonce_buf));
    secp256k1_memclear_explicit(pk_enc, sizeof(pk_enc));
    secp256k1_memclear_explicit(t_enc, sizeof(t_enc));
    secp256k1_memclear_explicit(r_enc, sizeof(r_enc));
    secp256k1_memclear_explicit(z_raw, sizeof(z_raw));
    secp256k1_memclear_explicit(presig_buf, sizeof(presig_buf));
    return ret;
}

int secp521r1_adaptor_preverify(const secp521r1_context *ctx, const unsigned char *presig131, const unsigned char *msg, size_t msglen, const secp521r1_pubkey *pubkey, const secp521r1_pubkey *adaptor_point) {
    p521_ge R, P, T, neg_T, R_minus_T;
    p521_gej Rj;
    p521_fe rx_unused;
    p521_scalar z, e;
    unsigned char pk_enc[66], r_enc[66];
    int y_r_odd_unused = 0;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(presig131 != NULL);
    ARG_CHECK(msg != NULL || msglen == 0);
    ARG_CHECK(pubkey != NULL);
    ARG_CHECK(adaptor_point != NULL);

    if (!p521_schnorr_unpack_sig_fields(r_enc, &rx_unused, &y_r_odd_unused, &z, presig131)) {
        return 0;
    }
    if (!p521_eckey_pubkey_parse_packed(&R, r_enc)) {
        return 0;
    }
    if (!secp521r1_pubkey_load(ctx, &P, pubkey) ||
        !secp521r1_pubkey_load(ctx, &T, adaptor_point)) {
        return 0;
    }
    /* Compute R - T; rejects R == T (result is infinity). */
    p521_ge_neg(&neg_T, &T);
    p521_gej_set_ge(&Rj, &R);
    p521_gej_add_ge_var(&Rj, &Rj, &neg_T, NULL);
    if (p521_gej_is_infinity(&Rj)) {
        return 0;
    }
    p521_ge_set_gej_var(&R_minus_T, &Rj);

    if (!p521_eckey_pubkey_serialize_packed(&P, pk_enc)) {
        return 0;
    }
    p521_schnorr_challenge(&ctx->hash_ctx, &e, r_enc, pk_enc, msg, msglen);
    return p521_schnorr_verify_short_e(&R_minus_T, &P, &e, &z);
}

int secp521r1_adaptor_adapt(const secp521r1_context *ctx, unsigned char *sig131, const unsigned char *presig131, const unsigned char *adaptor_secret66) {
    p521_scalar z, t, s;
    p521_ge R;
    unsigned char r_enc[66], z_buf[66], s_buf[66];
    int overflow = 0;
    int valid;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(sig131 != NULL);
    ARG_CHECK(presig131 != NULL);
    ARG_CHECK(adaptor_secret66 != NULL);

    if ((presig131[0] & 0xf8U) != 0x18U) {
        memset(sig131, 0, 131);
        return 0;
    }
    r_enc[0] = presig131[0] & 0x0bU;
    memcpy(r_enc + 1, presig131 + 1, 65);
    /* Validate public nonce commitment R as a well-formed typed point. */
    if (!p521_eckey_pubkey_parse_packed(&R, r_enc)) {
        memset(sig131, 0, 131);
        return 0;
    }
    p521_ge_clear(&R);

    z_buf[0] = (unsigned char)((presig131[0] >> 2) & 0x01U);
    memcpy(z_buf + 1, presig131 + 66, 65);
    p521_scalar_set_b66(&z, z_buf, &overflow);
    valid = (int)(!overflow) & p521_scalar_set_b66_seckey(&t, adaptor_secret66);
    /* In bip-schnorr-secp521r1 Schnorr, 0 <= s < n (including s == 0) is valid. */
    p521_scalar_add(&s, &z, &t);
    p521_scalar_get_b66(s_buf, &s);

    sig131[0] = (unsigned char)(0x18U | ((s_buf[0] & 0x01U) << 2) | (r_enc[0] & 0x03U));
    memmove(sig131 + 1, presig131 + 1, 65);
    memcpy(sig131 + 66, s_buf + 1, 65);
    secp256k1_memczero(sig131, 131, !valid);

    p521_scalar_clear(&z);
    p521_scalar_clear(&t);
    p521_scalar_clear(&s);
    secp256k1_memclear_explicit(z_buf, sizeof(z_buf));
    secp256k1_memclear_explicit(s_buf, sizeof(s_buf));
    return valid;
}

int secp521r1_adaptor_extract(const secp521r1_context *ctx, unsigned char *adaptor_secret66, const unsigned char *sig131, const unsigned char *presig131, const secp521r1_pubkey *adaptor_point) {
    p521_scalar s, z, t;
    p521_ge T, R;
    unsigned char s_buf[66], z_buf[66];
    int ov1 = 0, ov2 = 0;
    int ok, r_eq;
    unsigned char diff;
    size_t i;

    VERIFY_CHECK(ctx != NULL);
    ARG_CHECK(adaptor_secret66 != NULL);
    memset(adaptor_secret66, 0, 66);
    ARG_CHECK(sig131 != NULL);
    ARG_CHECK(presig131 != NULL);
    if (adaptor_point != NULL) {
        ARG_CHECK(p521_ecmult_gen_context_is_built(&ctx->ecmult_gen_ctx));
        if (!secp521r1_pubkey_load(ctx, &T, adaptor_point)) {
            return 0;
        }
    }

    /* Headers must be 0x18..0x1F and nonce commitments R must match (constant time). */
    diff = (unsigned char)(((sig131[0] & 0xf8U) ^ 0x18U) |
                           ((presig131[0] & 0xf8U) ^ 0x18U) |
                           ((sig131[0] ^ presig131[0]) & 0x03U));
    for (i = 1; i < 66; i++) {
        diff |= (unsigned char)(sig131[i] ^ presig131[i]);
    }
    r_eq = (diff == 0);
    secp521r1_declassify(ctx, &r_eq, sizeof(r_eq));
    if (!r_eq) {
        return 0;
    }
    /* Matched nonce commitment R is public; declassify a local copy before
     * variable-time typed point parsing (sqrt). */
    {
        unsigned char r_enc[66];
        int r_ok;
        r_enc[0] = (unsigned char)(presig131[0] & 0x0bU);
        memcpy(r_enc + 1, presig131 + 1, 65);
        secp521r1_declassify(ctx, r_enc, 66);
        r_ok = p521_eckey_pubkey_parse_packed(&R, r_enc);
        p521_ge_clear(&R);
        secp256k1_memclear_explicit(r_enc, sizeof(r_enc));
        if (!r_ok) {
            return 0;
        }
    }
    s_buf[0] = (unsigned char)((sig131[0] >> 2) & 0x01U);
    memcpy(s_buf + 1, sig131 + 66, 65);
    z_buf[0] = (unsigned char)((presig131[0] >> 2) & 0x01U);
    memcpy(z_buf + 1, presig131 + 66, 65);
    p521_scalar_set_b66(&s, s_buf, &ov1);
    p521_scalar_set_b66(&z, z_buf, &ov2);
    p521_scalar_negate(&z, &z);
    p521_scalar_add(&t, &s, &z);
    ok = (int)(!ov1) & (int)(!ov2) & (int)(!p521_scalar_is_zero(&t));

    if (adaptor_point != NULL) {
        p521_ge check_T;
        p521_gej check_Tj;
        p521_scalar t_eff = t;
        /* Constant-time multiplication of secret t (never leaks t via timing/cache!). */
        p521_scalar_cmov(&t_eff, &p521_scalar_one, !ok);
        p521_ecmult_gen(&ctx->ecmult_gen_ctx, &check_Tj, &t_eff);
        p521_ge_set_gej(&check_T, &check_Tj);
        p521_fe_normalize(&check_T.x);
        p521_fe_normalize(&check_T.y);
        p521_fe_normalize(&T.x);
        p521_fe_normalize(&T.y);
        ok &= p521_fe_equal(&check_T.x, &T.x) & p521_fe_equal(&check_T.y, &T.y);
        p521_scalar_clear(&t_eff);
        p521_gej_clear(&check_Tj);
        p521_ge_clear(&check_T);
        p521_ge_clear(&T);
    }

    p521_scalar_get_b66(adaptor_secret66, &t);
    secp256k1_memczero(adaptor_secret66, 66, !ok);
    secp521r1_declassify(ctx, &ok, sizeof(ok));

    p521_scalar_clear(&s);
    p521_scalar_clear(&z);
    p521_scalar_clear(&t);
    secp256k1_memclear_explicit(s_buf, sizeof(s_buf));
    secp256k1_memclear_explicit(z_buf, sizeof(z_buf));
    return ok;
}

#endif /* SECP521R1_MODULE_SCHNORRSIG_MAIN_H */
