Fixed

- **A reorg no longer leaves a huge mempool cluster.** A transaction that
  returned from a disconnected block joined every chain built on it into one
  cluster, past the 64-transaction limit. One of 6,301 transactions made
  `invalidateblock` and the next `getblocktemplate` take over 7 s each. The
  joined clusters are now trimmed once after the block, as Core does: the
  best chunks by modified fee stay. Dropping many locally sent transactions
  at once also writes the unbroadcast file once, not once each (#2352).
- **Lower cluster limits apply to a saved mempool.** A restart with a lower
  `--limit-cluster-count` or `--limit-cluster-size` kept saved clusters over
  them. They are now trimmed at start: a transaction that does not fit is
  dropped with what spends it, and a lighter one beside it stays (#2366).
