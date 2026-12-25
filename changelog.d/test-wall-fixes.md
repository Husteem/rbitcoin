Fixed

- **Wrong-type or unknown `waitfor*` parameters and request envelopes
  fail before arming the HTTP wait.** The HTTP server now validates the
  JSON-RPC envelope and parses `waitforblock`, `waitforblockheight`, and
  `waitfornewblock` with the same parser as dispatch before it waits. An
  unknown named parameter on `waitfornewblock` previously slept the
  default 30-second timeout before dispatch rejected it, which made
  `rpc_regtest_from_genesis` take about 30 seconds in CI.
- **Late-winner header replies reuse precomputed chain hashes.** The
  `header_walk` simulated reply helper caches each chain's block hashes for
  one serve loop instead of rehashing the full chain on every reply, and
  the main test's winning chain stops at the 4,000 headers it uses.
