Fixed

- **Wrong-type or unknown `waitfor*` parameters and request envelopes
  fail before arming the HTTP wait.** The HTTP server now validates the
  JSON-RPC envelope and parses `waitforblock`, `waitforblockheight`, and
  `waitfornewblock` with the same parser as dispatch before it waits. An
  unknown named parameter on `waitfornewblock` previously slept the
  default 30-second timeout before dispatch rejected it, which made
  `rpc_regtest_from_genesis` take about 30 seconds in CI.
- **The late header-winner tests split into parallel scenarios over one
  shared fixture.** The `header_walk` journeys that exercise a chain
  winning in a later window now run as separate tests, and the simulated
  headers reply helper takes precomputed hashes so each reply no longer
  rehashes the full chain.
