Fixed

- **Script numbers encode the whole 64-bit range.** `scriptnum_encode`
  panicked on the lowest 64-bit value. It now returns the nine bytes
  Bitcoin Core's `CScriptNum::serialize` returns. No script reaches that
  value: arithmetic operands are at most four bytes.
