Fixed

- **Malformed `waitfor*` requests fail before arming the HTTP wait.** The
  HTTP server now validates `waitforblock`, `waitforblockheight`, and
  `waitfornewblock` with the same parser as dispatch before it waits. An
  unknown named parameter on `waitfornewblock` previously slept the
  default 30-second timeout before dispatch rejected it, which made
  `rpc_regtest_from_genesis` take about 30 seconds in CI.
