Added

- **P-521 Schnorr batch verification.** `rbitcoin-p521` now exposes `Pubkey`,
  `verify_parsed`, `BatchItem`, and `verify_batch` backed by
  `secp521r1_schnorrsig_verify_batch` with a lazy thread-local 512 KiB scratch
  arena (allocated only for batches of 2 or more, falling back cleanly to single
  verifies if unavailable). Script execution queues parsed P-521 checks across
  inputs and across each claimed script-pool chunk (flushing at 64 signatures
  and at chunk end), with deterministic per-signature fallback preserving exact
  `P521_SIG txid=... vin=...` attribution and synchronous/`Internal` error
  precedence.
