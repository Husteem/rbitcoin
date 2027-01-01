Added

- **P-521 signatures in Wayscript are verified in batches.** Up to 64 are
  checked together, across inputs and transactions. If a batch fails, each
  signature is checked alone, so the error still names the input. This runs
  only where the `waystone` draft is on.
