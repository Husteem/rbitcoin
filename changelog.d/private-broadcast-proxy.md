Fixed

- **A SOCKS proxy that accepts and never answers no longer stops isolated
  broadcast.** The dial had no time limit, so no later local transaction was
  sent until a restart (#2829).
- **Isolated broadcast no longer picks a banned or discouraged address** (#2829).
- **`--proxy-randomize=0` works with a SOCKS proxy that has no login**, such as
  `ssh -D`. The node offers no username, as Core does. Isolated broadcast still
  needs a proxy that accepts one (#2829).
- **An `out` grant of `--net-permission` reaches only outbound peers you named**
  with `--connect` or `addnode`, as in Core. It also reached peers the address
  book chose (#2829).
- **The inbound handshake timeout logs the phase that timed out** (#2829).
