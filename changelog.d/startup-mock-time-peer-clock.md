Fixed

- **`--mock-time` at start now sets the peer and mempool clocks, as
  `setmocktime` does.** It used to set only the chain clock. Peer sessions
  and the mempool kept the wall clock until the first `setmocktime` call, so
  `getpeerinfo` `conntime`, `getmempoolentry` `time`, ping and handshake
  timers, and the daily self-announce ran on real time. A later
  `setmocktime` then measured its jump from the wrong starting second.
  `--mock-time` applies on every network, unlike `setmocktime`, which is
  regtest only. Off regtest a fixed mock time now also stops peer timers:
  bans do not expire, and handshake and headers-sync timeouts do not fire.
