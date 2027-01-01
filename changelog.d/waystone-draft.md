Added

- **Waystone draft on regtest: P2MR (`bip-waystone`) and Wayscript
  (`bip-wayscript`, leaf version `0xc2`).** One deployment, `waystone`, turns
  on both. Confirm enforces it from regtest height 1, moved by
  `test_activation_height=waystone@H`, which other networks but mainnet also
  take. `getdeploymentinfo` lists it as a buried deployment where it has a
  height. Where `waystone` has a height, the mempool applies the rules at every
  height, which only tightens what it admits. Networks without a `waystone`
  height leave the draft off in confirm and mempool.
  A default regtest node can therefore reject a block that Bitcoin Core
  accepts, if it spends a 32-byte witness v2 output.
  - **P2MR (`bip-waystone`).** A 32-byte witness v2 program is the Merkle root
    of a script tree with no key path. The first byte of the control block is
    the full leaf version; only `0xc2` runs (`bip-wayscript`), and every other
    leaf version (including `0xc0` and odd bytes) succeeds after Merkle
    verification.
  - **Wayscript (`bip-wayscript`, leaf version `0xc2`).** Applies only to P2MR
    leaves (`0xc2` in P2TR is an unknown leaf). Uses typed public keys
    (`0x01` secp256k1 32B/64B/cost 50, `0x02` secp521r1 66B/131B/cost 131,
    `0x40` SHRINCS 48B/variable/sig-size cost with context `bitcoin0`, plus
    hybrids `0x03`/`0x41`/`0x42`/`0x43` chained via `TapCombine`), explicit
    sighash type in `{0x01..=0x03, 0x81..=0x83}`, epoch-`0x01` sighash with
    `sha_annexes` (non-ACP, all P2MR inputs regardless of leaf version),
    ACP-only `sha_annex`, `TapLeafPath`, and raw pubkey commitment. Validation
    weight budget equals the serialized witness size (no `+50` offset).
    Script pushes remain capped at 520 bytes; initial witness elements may be
    up to 6,000 bytes, and elements over 520 bytes cannot be read or copied
    outside `OP_SIZE` and signature opcodes.
  - Leaf version `0xc0` in Taproot is unchanged.
  - P-521 verification uses the `libsecp521r1` C library (commit `56913fb391`),
    vendored in the new `rbitcoin-p521` crate.
