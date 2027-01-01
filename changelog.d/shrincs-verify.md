Added

- **SHRINCS signature verification.** The node checks a stateful (FXMSS + WOTS+C) or stateless (SLH-DSA, 2^40 budget) SHRINCS signature against a 48-byte public key, following BIP 363 (`bitcoin/bips#2407` at `19e39029`, commit `c2072dd`; stateful leaf index up to four bytes). Scripts reach it only where the `waystone` draft is on, through a typed `0x40` (or hybrid) key in a Wayscript `0xc2` P2MR leaf.
