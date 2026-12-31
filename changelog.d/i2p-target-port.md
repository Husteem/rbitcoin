Changed

- **An I2P `--connect` or `--trust-peer` address takes port 0 or no port.**
  0.10 ignored the port, so `connect=<name>.b32.i2p:8333` worked. I2P SAM 3.1
  has no ports and, like Core, this version does not dial another one. The
  node now refuses such an address at start and says to write `:0`. An address
  with no port, which was refused, works.
