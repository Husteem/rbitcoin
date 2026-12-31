/***********************************************************************
 * Copyright (c) 2026 libsecp521r1 contributors                        *
 * Distributed under the MIT software license, see the accompanying    *
 * file COPYING or https://www.opensource.org/licenses/mit-license.php.*
 ***********************************************************************/

/* Minimal RFC 8439 ChaCha20 block function (20 rounds) used as the local
 * deterministic CSPRNG for bip-schnorr-secp521r1 BatchVerify 128-bit randomizers. */

#ifndef P521_CHACHA20_H
#define P521_CHACHA20_H

#include <stdint.h>

static uint32_t p521_chacha_rotl32(uint32_t x, unsigned int n) {
    return (x << n) | (x >> (32U - n));
}

static uint32_t p521_chacha_load32_le(const unsigned char *p) {
    return ((uint32_t)p[0])
         | ((uint32_t)p[1] << 8)
         | ((uint32_t)p[2] << 16)
         | ((uint32_t)p[3] << 24);
}

static void p521_chacha_store32_le(unsigned char *p, uint32_t v) {
    p[0] = (unsigned char)(v & 0xffU);
    p[1] = (unsigned char)((v >> 8) & 0xffU);
    p[2] = (unsigned char)((v >> 16) & 0xffU);
    p[3] = (unsigned char)((v >> 24) & 0xffU);
}

#define P521_CHACHA_QR(x, a, b, c, d) do { \
    (x)[a] += (x)[b]; (x)[d] ^= (x)[a]; (x)[d] = p521_chacha_rotl32((x)[d], 16U); \
    (x)[c] += (x)[d]; (x)[b] ^= (x)[c]; (x)[b] = p521_chacha_rotl32((x)[b], 12U); \
    (x)[a] += (x)[b]; (x)[d] ^= (x)[a]; (x)[d] = p521_chacha_rotl32((x)[d], 8U);  \
    (x)[c] += (x)[d]; (x)[b] ^= (x)[c]; (x)[b] = p521_chacha_rotl32((x)[b], 7U);  \
} while (0)

static void p521_chacha20_block(unsigned char out64[64],
                                const unsigned char key32[32],
                                uint32_t counter,
                                const unsigned char nonce12[12]) {
    uint32_t st[16], x[16];
    int i;

    st[0] = 0x61707865UL; /* "expa" */
    st[1] = 0x3320646eUL; /* "nd 3" */
    st[2] = 0x79622d32UL; /* "2-by" */
    st[3] = 0x6b206574UL; /* "te k" */
    for (i = 0; i < 8; i++) {
        st[4 + i] = p521_chacha_load32_le(key32 + i * 4);
    }
    st[12] = counter;
    for (i = 0; i < 3; i++) {
        st[13 + i] = p521_chacha_load32_le(nonce12 + i * 4);
    }

    for (i = 0; i < 16; i++) {
        x[i] = st[i];
    }
    for (i = 0; i < 10; i++) {
        P521_CHACHA_QR(x, 0, 4,  8, 12);
        P521_CHACHA_QR(x, 1, 5,  9, 13);
        P521_CHACHA_QR(x, 2, 6, 10, 14);
        P521_CHACHA_QR(x, 3, 7, 11, 15);
        P521_CHACHA_QR(x, 0, 5, 10, 15);
        P521_CHACHA_QR(x, 1, 6, 11, 12);
        P521_CHACHA_QR(x, 2, 7,  8, 13);
        P521_CHACHA_QR(x, 3, 4,  9, 14);
    }
    for (i = 0; i < 16; i++) {
        p521_chacha_store32_le(out64 + i * 4, x[i] + st[i]);
    }
}

#undef P521_CHACHA_QR

#endif /* P521_CHACHA20_H */
