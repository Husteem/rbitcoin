Fixed

- **A health client that never reads its answers is disconnected.** A client
  could pipeline probes, read nothing, and hold one of the 64 health
  connections for good. Health now follows the RPC and Esplora write rule: a
  write may stall for 5 s, and a response's total stall may not exceed 5 s plus
  its written bytes at 16 KiB/s.
