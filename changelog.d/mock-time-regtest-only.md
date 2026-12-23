Changed

- **`--mock-time` (`mock_time=`) is regtest only.** Other networks refuse to
  start with it, as `setmocktime` already refuses off regtest. Core accepts
  `-mocktime` on any chain, but here it also fixes the peer and mempool
  clocks. Off regtest that would stop peer timers, drop a saved ban that had
  not expired on wall time, expire restored mempool entries early when set in
  the future, and leave new transactions short of the announce delay, with no
  RPC to move it. The future-tip startup error now names `--mock-time` only
  for regtest.
