Fixed

- **Relay, scripthash, local-origin, and unbroadcast rows stay in lockstep
  with the mempool graph for single-tx commits, trims, evictions, and
  removals.** Single-tx commits, trims, block removals, reorg admits and
  evictions, rule rechecks, and rollbacks update side tables and publish
  announcements before releasing `MempoolHub::inner`, with
  `persist_unbroadcast`, fee-flow metering, and orphan promotion running after
  the lock drops. Tentative pair/package commits still leave `r.replaced` rows
  until `publish_in_lock` so a failed pair/package restores victims with their
  `local_origin`, `unbroadcast`, and relay rows intact (PR #3 commits pairs and
  packages atomically in one lock). `publish_in_lock` skips any txid that is
  back in the graph, so a returning transaction cannot lose its rows to an
  earlier removal's cleanup.
- **Unbroadcast is recorded under the commit write lock.**
  `sendrawtransaction`, `submitpackage`, and `-blocksonly` peer admits pass
  `AdmitUnbroadcast::Record` so the mark is present before publication, and
  `GETDATA` clears it under the same pool read lock (`take_servable_tx_or_busy`,
  persisting off the reactor). Non-unbroadcast admits clear any stale mark
  for that txid. Removes `Unbroadcast::early` and the post-publish note latch.
