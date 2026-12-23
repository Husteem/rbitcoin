Fixed

- **A health client that never reads its answers is disconnected.** A client
  could pipeline probes, read nothing, and hold one of the 64 health
  connections for good. The health listener now uses the same connection code
  as RPC and Esplora, with a 5 s write deadline.
