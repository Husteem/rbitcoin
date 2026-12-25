Fixed

- **Electrum wallets hear when a pending payment is dropped or changes.** A
  watched address is told at the next block when its unconfirmed transaction
  expired, lost to a double spend in a block or was dropped from a full
  mempool, and when that transaction's unconfirmed parent confirmed. It is
  told at once when a replacement drops a transaction that spent its coin.
  Before, the wallet kept the old state until something else touched the
  address.
