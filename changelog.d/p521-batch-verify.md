Added

- **P-521 Schnorr batch verification.** `rbitcoin-p521` now exposes `Pubkey`,
  `verify_parsed`, `BatchItem`, and `verify_batch` backed by
  `secp521r1_schnorrsig_verify_batch` with a lazy thread-local 512 KiB scratch
  arena (allocated only for batches of 3 or more, falling back cleanly to single
  verifies if borrowed re-entrantly; allocation failure on the static context's
  default callback aborts in C). Script execution queues parsed P-521 checks
  across inputs and across each claimed script-pool chunk, flushing in bounded
  64-signature slices so fallback work on an invalid input is capped at 64
  signatures, with deterministic per-signature fallback preserving exact
  `P521_SIG txid=... vin=...` attribution among queued signatures and
  synchronous/`Internal` error precedence.
