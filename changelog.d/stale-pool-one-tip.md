Changed

- **Mempool RPCs refuse a pool that catch-up has not stripped yet.** After a
  restart that has to catch up, the saved mempool can hold transactions that
  are already mined. `getmempoolentry`, `getmempoolinfo`,
  `getmempoolancestors`, `getmempooldescendants`, `getmempoolcluster`,
  `getmempoolfeeratediagram` and `gettxspendingprevout` now return `-10` until
  the pool has been checked, as `getrawmempool` already did (#2356).

Fixed

- **`getrawtransaction` and REST `/tx` give a mined transaction its block
  during catch-up.** They named it as a mempool transaction (#2356).
- **`getblockchaininfo` describes one block.** A block that connected during
  the call could pair one height with the next block's hash (#2828).
- **`submitpackage` no longer says "mempool full" for a transaction it
  accepted** when another thread was using the pool (#2828).
