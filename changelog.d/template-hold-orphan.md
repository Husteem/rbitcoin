Fixed

- **A block connect no longer deadlocks with a template request when an orphan is parked.** Template sampling waits asynchronously when a connect, disconnect or reorg owns the stripped tip instead of blocking `rbtc-off-pool`. Orphans of confirmed block transactions are claimed under one mempool write lock on the connect thread and promoted after the template hold drops, removing one off-pool round trip per block transaction.
