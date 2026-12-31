/***********************************************************************
 * Copyright (c) 2013, 2014 Pieter Wuille                              *
 * Distributed under the MIT software license, see the accompanying    *
 * file COPYING or https://www.opensource.org/licenses/mit-license.php.*
 ***********************************************************************/

#ifndef P521_ECKEY_H
#define P521_ECKEY_H

#include <stddef.h>

#include "group.h"
#include "scalar.h"
#include "ecmult.h"
#include "ecmult_const.h"
#include "ecmult_gen.h"

/* Parse typed 66-byte packed (x, y-parity) pubkey.
 * Byte 0 MUST be 0x08..0x0B (0000 10 [y_0:1] [x_520:0]); remaining 520 bits are x < p.
 * Accepts x = 0 (0x08/0x0A || 0x00^65); rejects 0x00^66. */
static int p521_eckey_pubkey_parse_packed(p521_ge *elem, const unsigned char *pub66);

/* Serialize point to typed 66-byte packed encoding (0x08..0x0B). */
static int p521_eckey_pubkey_serialize_packed(p521_ge *elem, unsigned char *pub66);

/* Parse 66-byte packed, 67-byte SEC1 compressed, or 133-byte SEC1 uncompressed/hybrid pubkey. */
static int p521_eckey_pubkey_parse(p521_ge *elem, const unsigned char *pub, size_t size);

/* Serialize point to 66-byte packed (mode=0), 67-byte SEC1 compressed (mode=1),
 * or 133-byte SEC1 uncompressed (mode=2). */
static int p521_eckey_pubkey_serialize(p521_ge *elem, unsigned char *pub, size_t *size, unsigned int mode);

static int p521_eckey_privkey_tweak_add(p521_scalar *key, const p521_scalar *tweak);
static int p521_eckey_pubkey_tweak_add(p521_ge *key, const p521_scalar *tweak);
static int p521_eckey_privkey_tweak_mul(p521_scalar *key, const p521_scalar *tweak);
static void p521_eckey_pubkey_tweak_mul(p521_ge *key, const p521_scalar *tweak, const p521_ecmult_const_blind *blind);

#endif /* P521_ECKEY_H */
