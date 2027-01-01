# rbitcoin-p521

P-521 Schnorr verification for the Waystone / Wayscript drafts
(`bip-schnorr-secp521r1`). It wraps the libsecp521r1 C library, as
`secp256k1-sys` wraps libsecp256k1.

- `libsecp521r1/` is a copy of the files the units in `c/` include, taken
  from [rbitcoin-org/libsecp521r1](https://github.com/rbitcoin-org/libsecp521r1)
  at `56913fb3918f76b78fba62f985042bd6512042ce`. Nothing in it is edited. Most
  of its size is the two generated `precomputed_ecmult*.c` tables.
- `c/` builds the library and its two precomputed tables as portable C, no
  assembly.
- `build.rs` compiles with the extrakeys and schnorrsig modules and
  `ECMULT_WINDOW_SIZE=13`.
- `tests/fixtures/test-vectors.csv` and `tests/fixtures/point-test-vectors.csv`
  are `bip-schnorr-secp521r1/{test-vectors,point-test-vectors}.csv` from
  [BitcoinWaystone/bips](https://github.com/BitcoinWaystone/bips) PR #3
  (`bips-secp521r1`, `4e6529a7`), copied unchanged via `libsecp521r1`.

To move the pin: check out the new libsecp521r1 commit, copy the closure
that `cc -MM -DECMULT_WINDOW_SIZE=13 -DENABLE_MODULE_EXTRAKEYS
-DENABLE_MODULE_SCHNORRSIG -DSECP521R1_STATIC -Ilibsecp521r1/p521/src
-Ilibsecp521r1/src -Ilibsecp521r1/p521/include c/*.c` lists, once as it is
and once each with `-DUSE_FORCE_WIDEMUL_INT128_STRUCT` (the 64-bit MSVC
path) and `-DUSE_FORCE_WIDEMUL_INT64` (32-bit targets), plus `COPYING`.
